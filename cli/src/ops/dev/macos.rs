use super::*;

struct MacosCodeState {
    manifest: serde_json::Value,
    minimum: String,
    sources: Vec<String>,
    direct: Vec<(String, String)>,
    files: BTreeSet<PathBuf>,
}

struct PreviewKey {
    now: Option<f64>,
    plan: String,
    setup: Option<String>,
}

pub(super) struct MacosRunner {
    kotlin: app_code::KotlinNativeDevCompiler,
    pub(super) store: Option<preview::Store>,
    pub(super) data_dir: Option<PathBuf>,
    pub(super) sharing: Option<Sharing>,
    pub(super) listener: Option<tempfile::TempDir>,
    pub(super) preview: Option<String>,
    app: PathBuf,
    pub(super) cache_dir: PathBuf,
    pub(super) generation: u64,
    pub(super) current_bundle: Option<PathBuf>,
    current_executable: Option<PathBuf>,
    code: Option<MacosCodeState>,
    running: Option<MacosDigest>,
    preview_key: Option<Box<PreviewKey>>,
    pub(super) child: Option<Child>,
    pub(super) active: bool,
}

/// What a generation is, and apart from it the library of `app.rs`.
#[derive(PartialEq)]
struct MacosDigest {
    host: String,
    code: Option<String>,
}

impl MacosDigest {
    fn of(bundle: &Path) -> Option<Self> {
        let code = fs::read(bundle.join(app_code::BUNDLED)).ok();
        Some(Self {
            host: digest_without(bundle, Path::new(app_code::BUNDLED))?,
            code: code.map(|bytes| exact_toolchain::digest(&bytes)),
        })
    }
}

fn stage_preview(dir: &Path, preview: &build::Preview) -> Result<(), String> {
    let display = serde_json::to_vec(&preview.launch.display).map_err(|e| e.to_string())?;
    fs::write(dir.join("preview.json"), display)
        .and_then(|_| fs::write(dir.join("next.sites"), &preview.sites))
        .and_then(|_| fs::rename(dir.join("next.sites"), dir.join("app.sites")))
        .map_err(|e| e.to_string())
}

fn update_preview(dir: &Path, preview: &build::Preview) -> Result<(), BuildError> {
    stage_preview(dir, preview)?;
    ios::preview(dir, &preview.launch.display).map_err(|e| e.to_string())?;
    eprintln!("exact dev (macOS): updated the open preview");
    Ok(())
}

impl MacosRunner {
    pub(super) fn new(app: PathBuf) -> Self {
        let cache_dir = dev_cache(&app, "dev-macos");
        Self {
            app,
            cache_dir,
            sharing: None,
            listener: None,
            preview: None,
            store: None,
            data_dir: None,
            generation: 0,
            current_bundle: None,
            current_executable: None,
            kotlin: Default::default(),
            code: None,
            running: None,
            preview_key: None,
            child: None,
            active: false,
        }
    }

    pub(super) fn launch(&mut self, inputs: &mut InputWatch) -> Result<(), BuildError> {
        self.active = true;
        if self.sharing.is_some() && self.is_running() {
            self.share();
            return Ok(());
        }
        self.reload(inputs)
    }

    pub(super) fn is_running(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    pub(super) fn share(&mut self) {
        if let Some(sharing) = &mut self.sharing {
            sharing.opened(listener_socket(&self.listener));
        }
    }

    /// Non-destructive staged reload (`LLP 1258.002` D2, `P13`): stamp, sign, and launch the
    /// next generation bundle BEFORE terminating the running app or deleting the prior bundle.
    pub(super) fn reload(&mut self, inputs: &mut InputWatch) -> Result<(), BuildError> {
        self.rebuild(inputs, false)
    }

    pub(super) fn rebuild(
        &mut self,
        inputs: &mut InputWatch,
        reset: bool,
    ) -> Result<(), BuildError> {
        if !self.active {
            return Ok(());
        }
        if !reset {
            if let Some(result) = self
                .reload_preview(inputs)
                .or_else(|| self.reload_app_code(inputs))
            {
                return result;
            }
        }
        // Invalidate the shortcut before a full build in case a native edit fails.
        let open_preview = self.preview_key.take();
        eprintln!("exact dev (macOS): stamping and launching native AppKit host...");
        let next_gen = self.generation + 1;
        let mut paths = Vec::new();
        // Two launchers for the same app share a build cache.
        let generation = self.preview.as_ref().map_or(next_gen, |name| {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            (std::process::id(), name, next_gen).hash(&mut hash);
            hash.finish()
        });
        let product = build::build_dev_launch(
            &self.app,
            &self.cache_dir,
            Some(generation),
            Some(&mut paths),
            self.preview.as_deref(),
        );
        inputs.observe(SourceTarget::Macos, paths, product.is_ok());
        let (mut product, preview) = product?;
        if self.is_running() && inputs.superseded() {
            self.preview_key = open_preview;
            Self::prune_generation_bundle(&self.cache_dir, &product.bundle);
            return Ok(());
        }
        let candidate = preview::prepare(
            &self.app,
            preview.as_ref().and_then(|p| p.launch.setup()),
            self.store.as_ref(),
            reset,
            preview::Target::Mac {
                explicit_folder: self.data_dir.is_some(),
            },
        )
        .inspect_err(|_| Self::prune_generation_bundle(&self.cache_dir, &product.bundle))?;
        let key = preview.as_ref().map(|p| {
            Box::new(PreviewKey {
                now: p.launch.now,
                plan: product.plan_digest.clone(),
                setup: p.launch.setup().map(str::to_owned),
            })
        });
        let built = MacosDigest::of(&product.bundle);
        if !reset
            && candidate.is_none()
            && self.is_running()
            && built.is_some()
            && built == self.running
        {
            Self::prune_generation_bundle(&self.cache_dir, &product.bundle);
            if let (Some(preview), Some(dir)) = (&preview, &self.listener) {
                self.preview_key = key;
                return update_preview(dir.path(), preview);
            }
            eprintln!("exact dev (macOS): nothing in the app changed, so it keeps running");
            return Ok(());
        }
        let folder = self
            .data_dir
            .as_deref()
            .map(checked_directory)
            .transpose()
            .inspect_err(|_| Self::prune_generation_bundle(&self.cache_dir, &product.bundle))?;
        // macOS checks a program that it has not run yet for half a second. After an edit to
        // app.rs alone, the same program starts again beside the new library.
        if let (false, Some(running), Some(new)) = (reset, &self.running, &built) {
            let swaps = preview.is_none()
                && running.host == new.host
                && running.code.is_some()
                && new.code.is_some();
            let bundle = self.current_bundle.clone().filter(|_| swaps);
            if let Some(bundle) = bundle {
                let from = product.bundle.join(app_code::BUNDLED);
                fs::rename(&from, bundle.join(app_code::BUNDLED))
                    .map_err(|e| format!("{}: {e}", from.display()))?;
                Self::prune_generation_bundle(&self.cache_dir, &product.bundle);
                let program = product.executable.strip_prefix(&product.bundle);
                product.executable = bundle.join(program.expect("a program in its bundle"));
                product.bundle = bundle;
            }
        }
        self.spawn_and_swap(
            product.bundle,
            product.executable,
            (candidate, preview.as_ref()),
            folder,
            next_gen,
            built,
        )?;
        self.preview_key = key;
        self.code = self.snapshot_code_state();
        Ok(())
    }

    // A fresh link can change the executable even with identical Swift sources.
    fn reload_preview(&mut self, inputs: &mut InputWatch) -> Option<Result<(), BuildError>> {
        let name = self.preview.clone()?;
        if !self.is_running() {
            return None;
        }
        let key = self.preview_key.as_ref()?;
        let dir = self.listener.as_ref()?;
        let mut paths = Vec::new();
        let edit = build::Preview::edit(
            &self.app,
            &name,
            inputs.changed()?,
            &key.plan,
            key.setup.as_deref(),
            &mut paths,
        )?;
        if edit.launch.now != key.now {
            return None;
        }
        // Keep native dependencies observed by the last full build.
        inputs.observe(SourceTarget::Macos, paths, false);
        if inputs.superseded() {
            return Some(Ok(()));
        }
        Some(update_preview(dir.path(), &edit))
    }

    /// Rebuilds only `AppCode.dylib` when a save touches compiled app code alone, skipping
    /// bundle cloning, codesign, and hashing the host executable.
    fn reload_app_code(&mut self, inputs: &mut InputWatch) -> Option<Result<(), BuildError>> {
        if self.preview.is_some() || self.store.is_some() || !self.is_running() {
            return None;
        }
        let changed = inputs.changed()?;
        if changed.is_empty()
            || app_code::file(&self.app, exact_library_build::Host::Macos).is_none()
        {
            return None;
        }
        let state = self.code.as_ref()?;
        let norm = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if !changed.iter().all(|p| state.files.contains(&norm(p))) {
            return None;
        }
        match app_code::sources(&self.app, exact_library_build::Host::Macos) {
            Ok(sources) if sources == state.sources => {}
            Ok(_) => return None,
            Err(why) => return Some(Err(why.into())),
        }
        match direct_fingerprint(&self.app, exact_library_build::Host::Macos) {
            Ok(direct) if direct == state.direct => {}
            Ok(_) => return None,
            Err(why) => return Some(Err(why.into())),
        }
        let bundle = self.current_bundle.clone()?;
        let executable = self.current_executable.clone()?;
        let running = self.running.as_ref()?;
        let host = running.host.clone();
        let prev_code = running.code.clone()?;
        let target = format!("{}-apple-darwin", std::env::consts::ARCH);
        let work = self.cache_dir.join("app-code");
        let work = work.canonicalize().unwrap_or(work);
        let code_build = app_code::Build {
            app: &self.app,
            manifest: &state.manifest,
            work,
            target: &target,
            minimum: &state.minimum,
            plan: None,
        };
        let built = match code_build.compile_bundle_for_edit(Some(&mut self.kotlin)) {
            Ok(built) => built,
            Err(why) => return Some(Err(why.into())),
        };
        let new_code = match fs::read(&built.library) {
            Ok(bytes) => exact_toolchain::digest(&bytes),
            Err(_) => return None,
        };
        let files: BTreeSet<PathBuf> = built.files.iter().map(|p| norm(p)).collect();
        inputs.observe(SourceTarget::Macos, built.files, false);
        if let Some(state) = self.code.as_mut() {
            state.files = files;
        }
        if inputs.superseded() {
            return Some(Ok(()));
        }
        if new_code == prev_code {
            eprintln!("exact dev (macOS): nothing in the app changed, so it keeps running");
            return Some(Ok(()));
        }
        let dest = bundle.join(app_code::BUNDLED);
        let parent = dest.parent()?;
        let staged = parent.join(format!("AppCode.dylib.tmp.{}", std::process::id()));
        if let Err(e) = fs::copy(&built.library, &staged).and_then(|_| fs::rename(&staged, &dest)) {
            let _ = fs::remove_file(&staged);
            return Some(Err(format!("{}: {e}", dest.display()).into()));
        }
        let folder = match self.data_dir.as_deref().map(checked_directory).transpose() {
            Ok(folder) => folder,
            Err(e) => return Some(Err(e.into())),
        };
        let next_gen = self.generation + 1;
        let digest = Some(MacosDigest {
            host,
            code: Some(new_code),
        });
        Some(self.spawn_and_swap(bundle, executable, (None, None), folder, next_gen, digest))
    }

    fn snapshot_code_state(&self) -> Option<MacosCodeState> {
        self.running.as_ref()?.code.as_ref()?;
        app_code::file(&self.app, exact_library_build::Host::Macos)?;
        let manifest = contract::Manifest::read(&self.app)
            .map(|m| m.json)
            .unwrap_or(serde_json::Value::Null);
        let minimum = manifest
            .pointer("/host/macos/minimumOS")
            .and_then(|v| v.as_str())
            .unwrap_or("14.0")
            .to_owned();
        let sources = app_code::sources(&self.app, exact_library_build::Host::Macos).ok()?;
        let direct = direct_fingerprint(&self.app, exact_library_build::Host::Macos).ok()?;
        let target = format!("{}-apple-darwin", std::env::consts::ARCH);
        let work = self.cache_dir.join("app-code");
        let work = work.canonicalize().unwrap_or(work);
        let build = app_code::Build {
            app: &self.app,
            manifest: &manifest,
            work,
            target: &target,
            minimum: &minimum,
            plan: None,
        };
        let files = build
            .files()
            .into_iter()
            .map(|p| fs::canonicalize(&p).unwrap_or(p))
            .collect();
        Some(MacosCodeState {
            manifest,
            minimum,
            sources,
            direct,
            files,
        })
    }

    fn spawn_and_swap(
        &mut self,
        bundle: PathBuf,
        executable: PathBuf,
        (mut candidate, preview): (Option<preview::Store>, Option<&build::Preview>),
        folder: Option<PathBuf>,
        next_gen: u64,
        built: Option<MacosDigest>,
    ) -> Result<(), BuildError> {
        let handoff = preview::Handoff::stage(&mut candidate, self.store.as_ref())
            .inspect_err(|_| Self::prune_generation_bundle(&self.cache_dir, &bundle))?;
        let mut command = Command::new(&executable);
        #[cfg(test)]
        if preview.is_some() {
            command.arg("--exact-background");
        }
        command.env_remove(DATA_DIR);
        if let Some(store) = candidate.as_ref().or(self.store.as_ref()) {
            command.env(DATA_DIR, store.folder.path());
        } else if let Some(folder) = folder {
            command.env(DATA_DIR, folder);
        }
        let listener = make_listener(self.sharing.is_some() || preview.is_some())
            .map_err(|e| e.to_string())?;
        if let (Some(preview), Some(dir)) = (preview, &listener) {
            stage_preview(dir.path(), preview)?;
        }
        if let Some(socket) = listener_socket(&listener) {
            command.arg("--host-socket").arg(socket);
        }
        let mut child = match command
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if self.current_bundle.as_ref() != Some(&bundle) {
                    Self::prune_generation_bundle(&self.cache_dir, &bundle);
                }
                return Err(format!("launch {}: {e}", executable.display()).into());
            }
        };
        let pid = child.id();
        if let (Some(handoff), Some(store), Some(preview)) = (handoff, &mut candidate, preview) {
            if let Err(why) = handoff.finish(store) {
                let _ = child.kill();
                let _ = child.wait();
                Self::prune_generation_bundle(&self.cache_dir, &bundle);
                let location = preview.setup_location.as_deref().unwrap_or("app.contract");
                return Err(format!(
                    "{location}: Preview setup {}: {why}",
                    preview.launch.setup().unwrap()
                )
                .into());
            }
        }
        // New generation is live: now stop the old process and clean up its generation directory.
        let prev_child = self.child.replace(child);
        let prev_bundle = self.current_bundle.replace(bundle.clone());
        self.current_executable = Some(executable);
        self.listener = listener;
        self.share();
        self.generation = next_gen;
        self.running = built;
        if let Some(mut old) = prev_child {
            let _ = old.kill();
            let _ = old.wait();
        }
        if candidate.is_some() {
            self.store = candidate;
        }
        if let Some(old_bundle) = prev_bundle {
            if old_bundle != bundle {
                Self::prune_generation_bundle(&self.cache_dir, &old_bundle);
            }
        }
        eprintln!(
            "exact dev (macOS): running {} [pid {pid}]",
            bundle.display()
        );
        Ok(())
    }

    fn prune_generation_bundle(cache_dir: &Path, bundle: &Path) {
        if let Some(parent) = bundle.parent() {
            if parent != cache_dir
                && parent.parent() == Some(cache_dir)
                && parent
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("app-gen-"))
            {
                let _ = fs::remove_dir_all(parent);
                return;
            }
        }
        if bundle.parent() == Some(cache_dir)
            && bundle
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("ExactDevHost.app.gen-"))
        {
            let _ = fs::remove_dir_all(bundle);
        }
    }

    pub(super) fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for MacosRunner {
    fn drop(&mut self) {
        self.stop();
        if let (Some(_), Some(bundle)) = (&self.preview, &self.current_bundle) {
            Self::prune_generation_bundle(&self.cache_dir, bundle);
        }
    }
}

pub(super) fn report_macos_error(request: &Request, error: BuildError) {
    if matches!(
        error,
        BuildError::Source(_)
            | BuildError::Presentation(_)
            | BuildError::Tool(_)
            | BuildError::GroupIdentity(_)
            | BuildError::GroupProfile(_)
            | BuildError::ExternalSigning
    ) {
        for refusal in macos_refusals(request, error) {
            eprint!("{}", exact_diag::render(&refusal));
        }
    } else {
        eprintln!("exact dev (macOS): {error}");
    }
}

pub(super) fn macos_refusals(request: &Request, error: BuildError) -> Vec<Diagnostic> {
    let mut found = match error {
        BuildError::Source(findings) => findings,
        error @ (BuildError::Presentation(_)
        | BuildError::GroupProfile(_)
        | BuildError::GroupIdentity(_)
        | BuildError::ExternalSigning) => {
            crate::ops::release::macos_refusal(request, true, error).findings
        }
        BuildError::Tool(log) => {
            vec![crate::module_error(&request.cwd, &log, &request.argv)
                .unwrap_or_else(|| refused(log, None))]
        }
        error => vec![refused(error.to_string(), None)],
    };
    found.iter_mut().for_each(contract::budget::from_host);
    explain_shapes(&request.cwd, "macos", &mut found);
    found
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;

    /// Seed: without the question before the update, the open preview gets the first save.
    #[test]
    fn seeded_a_newer_save_keeps_the_open_preview() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().canonicalize().unwrap();
        let manifest = r#"{"app":{"id":"org.example.row","name":"Row"}}"#;
        fs::write(app.join("app.json"), manifest).unwrap();
        let entry = app.join("app.contract");
        let save = |width: u32| {
            let text = format!(
                "component App:\n  view:\n    text \"Row\"\n\npreview \"Row\"(width={width}, height=80):\n  App()\n"
            );
            fs::write(&entry, text).unwrap();
        };
        save(100);
        let mut session = contract::CompileSession::new();
        let compiled = session.compile_dev_preview(&entry, "macos", "Row").unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected one plan");
        };

        let listener = make_listener(true).unwrap();
        let shown = listener.as_ref().unwrap().path().join("preview.json");
        let socket = UnixListener::bind(listener_socket(&listener).unwrap()).unwrap();
        std::thread::spawn(move || {
            for mut client in socket.incoming().flatten() {
                let _ = BufReader::new(&client).read_line(&mut String::new());
                let _ = client.write_all(b"{\"applied\":true}\n");
            }
        });
        let mut mac = MacosRunner::new(app.clone());
        mac.preview = Some("Row".into());
        mac.preview_key = Some(Box::new(PreviewKey {
            now: None,
            plan: exact_toolchain::digest(&plan.encode()),
            setup: None,
        }));
        mac.listener = listener;
        mac.child = Some(Command::new("sleep").arg("60").spawn().unwrap());

        let mut inputs = InputWatch::new(&app);
        save(200);
        let mut updated = Vec::new();
        inputs.rebuild(false, |inputs| {
            if updated.is_empty() {
                save(300);
            }
            let result = mac.reload_preview(inputs);
            result.expect("an edit of the preview alone").unwrap();
            updated.push(shown.is_file());
        });
        assert_eq!(updated, [false, true]);
        assert!(fs::read_to_string(&shown).unwrap().contains("300"));
    }
}
