//! Watch, build and update iOS Simulator bundles.
use super::{dev_cache, InputWatch, IosRunner, SourceTarget, DEV_SESSION};
use crate::ops::release;
use exact_apple_stamp::{
    host_manifest::{HostPackManifest, HostPartPin, HOST_MANIFEST_REL_PATH},
    plist::declared_bundle_id,
    stamp::{assemble_selection, StampRequest, StampResult, Tools},
    SdkTarget,
};
use exact_apple_tool::{
    build::{actor, app_code, dev_host, module_pack, resident::InteractiveHost},
    sign, Result,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) fn observe(inputs: &mut InputWatch, ios: &mut IosRunner) {
    let entry = ios.app.join("app.contract");
    let (built, mut paths) = ios
        .compiler
        .get_or_insert_with(Default::default)
        .observe_source_paths(|session| match &ios.preview {
            Some(name) => session.compile_dev_preview(&entry, "ios", name),
            None => session.compile_path_ported_for_target(&entry, "ios"),
        });
    paths.extend_from_slice(&ios.code_files);
    paths.extend(app_code::c_headers_ios(&ios.app));
    if let Ok(product) = &built {
        let plan = match product {
            contract::PortCompiled::Ordinary(plan, _) => plan,
            contract::PortCompiled::Collection(app) => app.plan.plan(),
        };
        inputs.draws_ios_canvas(exact_apple_tool::selection::app_drawers_requested(
            plan, &ios.app, false,
        ));
    }
    inputs.observe(SourceTarget::Ios, paths, built.is_ok());
}

/// The roster and the simulator archive both build the app's drawing crate.
pub(super) fn drawing_inputs(app: &Path) -> std::result::Result<BTreeSet<PathBuf>, String> {
    use exact_engine_carrier::{drawing_module, query_inputs, Supply};
    let (data, package, _) = drawing_module(app)?;
    query_inputs(
        &data,
        &package,
        &contract::root::checkout(),
        Supply::Checkout,
    )
}

/// The identifier under which this host installs the app. An app linked whole keeps its own.
pub(super) fn bundle_id(app: &Path, host: &InteractiveHost) -> Option<String> {
    if !matches!(host, InteractiveHost::Standalone(_)) {
        return stamped_bundle_id(app);
    }
    let manifest = contract::Manifest::read(app).ok()?;
    declared_bundle_id(&manifest).map(str::to_owned)
}

fn stamped_bundle_id(app: &Path) -> Option<String> {
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(app.join("app.json")).ok()?).ok()?;
    contract::apply_variant(&mut value).ok()?;
    let id = value
        .pointer("/app/id")
        .or_else(|| value.get("id"))?
        .as_str()?;
    Some(format!("org.exact.skeleton.{id}.development.{DEV_SESSION}"))
}

type InstalledPack = (PathBuf, Option<String>, Option<HostPartPin>);

#[derive(Default)]
pub(super) struct Modules {
    pub(super) installed: Option<InstalledPack>,
    checkout_pack: Option<PathBuf>,
    executable: module_pack::SimulatorLink,
    preview_id: Option<String>,
    staged: Option<Box<StagedPreview>>,
}

// Simulator entitlements bind the executable to the identifier it was linked for.
struct StagedPreview {
    id: String,
    executable: module_pack::SimulatorLink,
}

pub(super) struct Linked {
    pub bundle: PathBuf,
    pub identifier: String,
    pub setup: Option<(String, String)>,
}

impl Modules {
    fn installed_pack(&mut self, app: &Path) -> Result<InstalledPack> {
        if let Some(pack) = &self.installed {
            return Ok(pack.clone());
        }
        let pack = release::installed_host_pack(app, SdkTarget::Simulator, |_| {})?;
        self.installed = Some(pack.clone());
        Ok(pack)
    }

    pub(super) fn split_presenter(&mut self, app: &Path) -> Result<bool> {
        let (pack, _, _) = self.installed_pack(app)?;
        let manifest = HostPackManifest::load_metadata_only(&pack.join(HOST_MANIFEST_REL_PATH))
            .map_err(|e| e.to_string())?;
        Ok(manifest
            .select_template(SdkTarget::Simulator)
            .map_err(|e| e.to_string())?
            .split_presenter)
    }

    /// The bundle for a host that is made for the app, and its identifier.
    pub fn build(
        &mut self,
        host: &InteractiveHost,
        app: &Path,
        out: &Path,
        preview: Option<&str>,
        stage: bool,
    ) -> Result<Linked> {
        if matches!(host, InteractiveHost::Standalone(_)) {
            let product = actor::link_interactive(app, &standalone(app))?;
            return Ok(Linked {
                bundle: product.bundle,
                identifier: product.identifier,
                setup: None,
            });
        }
        let new_id = || format!("org.exact.preview.{}", super::run_id());
        let id = if stage {
            let staged = self.staged.get_or_insert_with(|| {
                Box::new(StagedPreview {
                    id: new_id(),
                    executable: module_pack::SimulatorLink::default(),
                })
            });
            staged.id.clone()
        } else if preview.is_some() {
            self.preview_id.clone().unwrap_or_else(new_id)
        } else {
            bundle_id(app, host).ok_or("Set app.id in app.json for the simulator build.")?
        };
        let result = self.stamp(app, &id, out, preview)?;
        Ok(Linked {
            bundle: result.product.bundle,
            identifier: result.product.identifier,
            setup: result.preview_setup,
        })
    }

    pub(super) fn installed_preview(&mut self, sim: &str, id: &str, success: bool) {
        if self.preview_id.as_deref() == Some(id) {
            return;
        }
        if success {
            if let Some(old) = self.preview_id.replace(id.into()) {
                Self::uninstall(sim, &old);
                if let Some(staged) = &mut self.staged {
                    staged.id = old;
                    std::mem::swap(&mut self.executable, &mut staged.executable);
                }
            }
        } else {
            Self::uninstall(sim, id);
        }
    }

    pub(super) fn close_preview(&mut self, sim: &str) {
        self.staged = None;
        if let Some(id) = self.preview_id.take() {
            Self::uninstall(sim, &id);
        }
    }

    fn uninstall(sim: &str, id: &str) {
        if let Err(why) = exact_apple_tool::simulator::simctl(&["uninstall", sim, id]) {
            eprintln!("exact dev (iOS): could not uninstall preview {id}: {why}");
        }
    }

    fn stamp(
        &mut self,
        app: &Path,
        id: &str,
        out: &Path,
        preview: Option<&str>,
    ) -> Result<StampResult> {
        let sdk = SdkTarget::Simulator;
        let (pack, commit, pin) = if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
            self.installed_pack(app)?
        } else {
            // One run keeps its pack. Another run may take it away after an edit of the checkout.
            let kept = self.checkout_pack.take().filter(|pack| pack.is_dir());
            let pack = kept.map_or_else(
                || {
                    dev_host::checkout_selection(app, preview.is_some(), || {
                        module_pack::check_selection(app, preview)?;
                        eprintln!(
                            "exact dev (iOS): preparing the simulator module SDK from source..."
                        );
                        Ok(())
                    })
                },
                Ok,
            )?;
            self.checkout_pack = Some(pack.clone());
            (pack, None, None)
        };
        let executable = self
            .staged
            .as_ref()
            .filter(|staged| staged.id == id)
            .map_or(&self.executable, |staged| &staged.executable);
        assemble_selection(
            &StampRequest {
                app_dir: app,
                host_pack_dir: &pack,
                out_dir: out,
                sdk,
                host_target: release::current_target(),
                host_env: exact_apple_tool::build::resident::simulator_environment(),
                expected_commit: commit.as_deref(),
                allow_unpinned_host_pack: false,
                bundle_id_override: Some(id),
                version_override: None,
                build_number_override: None,
                part_pin: pin.as_ref(),
            },
            Tools {
                link: Some(&|input| executable.link(input)),
                icons: Some(module_pack::stamp_icons),
                prepare_signer: Some(&|_| sign::simulator(true)),
                archive: false,
            },
            preview,
        )
        .map_err(|e| e.to_string().into())
    }
}

/// The executable is signed again for every plan. Compare the host build key
/// and every resource outside the publication and its signature.
pub(super) fn resources(bundle: &Path) -> std::io::Result<Vec<(PathBuf, String)>> {
    resource_files(bundle, Path::new("Hello"), false)
}

// Standalone builds overwrite the same directory. Keep the link token and
// resource digests from launch. Only the HTTP client can replace bytecode.
pub(super) fn edit_key(bundle: &Path, live: bool) -> Option<String> {
    if !bundle.join(actor::EDIT_LINK).is_file() {
        return None;
    }
    let mut files = resource_files(bundle, Path::new(bundle.file_stem()?), false).ok()?;
    if live {
        files.retain(|(name, _)| name != Path::new("app.ibc"));
    }
    Some(exact_toolchain::digest(format!("{files:?}").as_bytes()))
}

// The server can finish before the native build. Authorize exactly the bytes
// that passed the running executable's link and resource checks.
pub(super) fn authorize_live(dir: &Path, bundle: &Path, origin: &str) -> Result<()> {
    let digest =
        |name| std::fs::read(bundle.join(name)).map(|bytes| exact_toolchain::digest(&bytes));
    let ibc = bytecode(bundle)?.map(|bytes| exact_toolchain::digest(&bytes));
    let approval = serde_json::json!({
        "origin": origin, "plan": digest("hello.plan")?, "sites": digest("hello.sites")?, "ibc": ibc
    });
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, &approval)?;
    file.persist(dir.join("live.json"))
        .map_err(|err| err.error)?;
    Ok(())
}

fn bytecode(bundle: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(bundle.join("app.ibc")) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        read => read.map(Some),
    }
}

pub(super) fn publish_linked(dir: &Path, bundle: &Path, live: Option<&str>) -> Result<()> {
    if let Some(origin) = live {
        return authorize_live(dir, bundle, origin);
    }
    send_edit(dir, &edit(bundle, false)?)
}

// The cohort records the unsigned executable and plan. Signing changes the executable
// even when only preview.json and the source positions changed.
pub(super) fn setup_digest(bundle: &Path) -> Option<String> {
    let resources = resource_files(bundle, Path::new(bundle.file_stem()?), true).ok()?;
    Some(exact_toolchain::digest(format!("{resources:?}").as_bytes()))
}

fn resource_files(
    bundle: &Path,
    executable: &Path,
    include_cohort: bool,
) -> std::io::Result<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    for path in exact_engine_carrier::contents(bundle) {
        let name = path.strip_prefix(bundle).unwrap();
        if path.is_file()
            && name != executable
            && (include_cohort || name != Path::new("exact-cohort.json"))
            && !matches!(
                name.to_str(),
                Some(
                    "hello.plan"
                        | "hello.sites"
                        | "hello.selections"
                        | "preview.json"
                        | "_CodeSignature/CodeResources"
                        | "embedded.mobileprovision"
                )
            )
        {
            files.push((
                name.to_owned(),
                exact_toolchain::digest(&std::fs::read(path)?),
            ));
        }
    }
    Ok(files)
}

#[derive(Clone, Copy)]
pub(super) struct Bundle<'a> {
    path: &'a Path,
    key: &'a str,
}

pub(super) fn bundle(p: &super::Publication) -> Option<Bundle<'_>> {
    Some(Bundle {
        path: &p.bundle,
        key: &p.build().publication.as_ref()?.cache_key,
    })
}

/// Whether `app.rs` or `app.ts` changed between two generations of the same host, so the running
/// simulator process must restart instead of applying the screen plan in place.
pub(super) fn needs_restart(current: Option<Bundle<'_>>, next: Option<Bundle<'_>>) -> bool {
    let (Some(current), Some(next)) = (current, next) else {
        return false;
    };
    if current.key != next.key {
        return false;
    }
    [app_code::IOS_BUNDLED, "app.ibc"].iter().any(|name| {
        std::fs::read(current.path.join(name)).ok() != std::fs::read(next.path.join(name)).ok()
    })
}

/// What `app.rs` was compiled from in the last build, for the host that this run keeps or for an
/// app that was linked `whole`.
pub(super) fn code_files(app: &Path, run_root: &Path, whole: bool) -> Vec<PathBuf> {
    let Some(manifest) = app_code::file(app, exact_library_build::Host::Ios)
        .and_then(|_| contract::Manifest::read(app).ok())
    else {
        return Vec::new();
    };
    let work = if whole {
        standalone(app)
    } else {
        run_root.to_owned()
    };
    let mut build = app_code::Build::for_simulator(app, &manifest.json, work.join("app-code"));
    let minimum = exact_apple_stamp::plist::minimum_os(&manifest, Some(build.minimum));
    let minimum = minimum.unwrap_or_default();
    if whole {
        build.minimum = &minimum;
    }
    build.files()
}

/// Unlike the folder of a run, this one stays. The next build reads its last link there.
fn standalone(app: &Path) -> PathBuf {
    dev_cache(app, "dev-ios").join("standalone")
}

/// Puts the library into an installed app. The running app keeps the file that it has open.
pub(super) fn replace_dylib(compiled: &Path, bundle: &Path) -> Result<()> {
    let target = bundle.join(app_code::IOS_BUNDLED);
    let parent = target.parent().ok_or("missing Frameworks folder")?;
    std::fs::create_dir_all(parent)?;
    let staged = parent.join(format!("AppCode.dylib.tmp.{}", std::process::id()));
    let replaced = std::fs::copy(compiled, &staged).and_then(|_| std::fs::rename(&staged, &target));
    if replaced.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    Ok(replaced?)
}

#[derive(serde::Deserialize, Debug)]
pub(super) struct LiveReport {
    pid: u32,
    pub applied: Option<String>,
    pub refused: Option<String>,
    reason: Option<String>,
}

impl IosRunner {
    pub(super) fn report_live(&mut self) -> Option<LiveReport> {
        self.edit_key.as_ref()?;
        let dir = self.listener.as_ref()?.path();
        let path = dir.join("live.json.status");
        if !path.is_file() {
            return None;
        }
        // Claim one complete report. A newer one can arrive while we read it.
        let claimed = dir.join("reported");
        std::fs::rename(path, &claimed).ok()?;
        let report: LiveReport =
            serde_json::from_reader(std::fs::File::open(claimed).ok()?).ok()?;
        let pid = report.pid;
        if self.launched_pid != Some(pid) {
            // An external launch can resume this installation.
            if !super::pid_alive(pid) {
                return None;
            }
            self.launched_pid = Some(pid);
            if self.logs_enabled {
                if let Err(why) = self.restart_logs() {
                    eprintln!("exact dev (iOS): {why}");
                }
            }
        }
        if report.applied.is_none() && report.refused.is_none() {
            return None;
        }
        let shown = report.applied.as_deref().unwrap_or("the installed bundle");
        if let Some(id) = &report.refused {
            let why = report
                .reason
                .as_deref()
                .unwrap_or("could not open the current page");
            eprintln!("exact dev (iOS): refused revision {id} ({why}). Still showing {shown}. Retrying [pid {pid}]");
        } else {
            eprintln!("exact dev (iOS): applied revision {shown} [pid {pid}]");
        }
        Some(report)
    }
}

pub(super) fn saved_url(dir: &Path) -> Option<String> {
    launch_url(&std::fs::read_to_string(dir.join("url")).ok()?)
}

/// A running socket host can answer even before it has presented the page.
#[cfg(unix)]
pub(super) fn current_url(dir: &Path) -> Option<String> {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        time::Duration,
    };
    let mut socket = UnixStream::connect(dir.join("edit")).ok()?;
    let timeout = Some(Duration::from_secs(2));
    socket.set_read_timeout(timeout).ok()?;
    socket.set_write_timeout(timeout).ok()?;
    socket.write_all(&0u32.to_be_bytes()).ok()?;
    let mut reply = String::new();
    BufReader::new(socket).read_line(&mut reply).ok()?;
    launch_url(serde_json::from_str::<serde_json::Value>(&reply).ok()?["url"].as_str()?)
}

fn launch_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('/') {
        Some(format!("exact3://{raw}"))
    } else if raw.contains("://") {
        Some(raw.to_owned())
    } else {
        Some(format!("exact3:///{raw}"))
    }
}

#[cfg(not(unix))]
pub(super) fn current_url(_: &Path) -> Option<String> {
    None
}

pub(super) fn publish(
    dir: &Path,
    current: Option<Bundle<'_>>,
    next: Option<Bundle<'_>>,
    running: &mut Option<String>,
    built: Option<String>,
) -> Result<()> {
    let (Some(current), Some(next)) = (current, next) else {
        return Err("This edit needs a different host.".into());
    };
    if current.key != next.key || resources(current.path)? != resources(next.path)? {
        return Err("The host or its resources changed.".into());
    }
    // The running app reads source positions and styles from the tables of its own plan.
    let save = edit(next.path, true)?;
    send_edit(dir, &save)?;
    if next.path.join("preview.json").is_file() {
        publish_display(dir, &std::fs::read(next.path.join("preview.json"))?)?;
    }
    *running = built;
    Ok(())
}

pub(super) fn publish_display(dir: &Path, display: &[u8]) -> Result<()> {
    preview(dir, &serde_json::from_slice(display)?)?;
    Ok(())
}

pub(super) fn edit(bundle: &Path, selections: bool) -> Result<Vec<u8>> {
    let mut save = Vec::new();
    for name in ["hello.plan", "hello.sites"]
        .into_iter()
        .chain(selections.then_some("hello.selections"))
    {
        let part = std::fs::read(bundle.join(name))?;
        if name == "hello.plan" && part.len() > 2_097_152 {
            return Err("The plan exceeds the 2 MiB live edit limit.".into());
        }
        append(&mut save, &part)?;
    }
    Ok(save)
}

fn append(save: &mut Vec<u8>, part: &[u8]) -> Result<()> {
    if save.len() + part.len() + 4 >= 1 << 24 {
        return Err("The save exceeds the 16 MiB live edit limit.".into());
    }
    save.extend((part.len() as u32).to_be_bytes());
    save.extend(part);
    Ok(())
}

/// The plan, source table and bytecode of a save, for a host that opens them as one revision. An
/// app without `app.ts` sends an empty bytecode.
pub(super) fn revision(bundle: &Path) -> Result<Vec<u8>> {
    let mut save = Vec::new();
    for name in ["hello.plan", "hello.sites"] {
        append(&mut save, &std::fs::read(bundle.join(name))?)?;
    }
    append(&mut save, &bytecode(bundle)?.unwrap_or_default())?;
    Ok(save)
}

#[cfg(unix)]
pub(super) fn exchange(dir: &Path, bytes: &[u8], binary: bool) -> Result<Vec<u8>> {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        time::Duration,
    };
    // simctl returns a PID before UIKit has opened the first scene.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let mut socket = loop {
        match UnixStream::connect(dir.join("edit")) {
            Ok(socket) => break socket,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && std::time::Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    };
    let timeout = Some(Duration::from_secs(10));
    socket.set_read_timeout(timeout)?;
    socket.set_write_timeout(timeout)?;
    if binary {
        socket.write_all(&(bytes.len() as u32).to_be_bytes())?;
    }
    socket.write_all(bytes)?;
    let mut reply = String::new();
    BufReader::new(socket).read_line(&mut reply)?;
    if !reply.ends_with('\n') {
        return Err(
            "The development host closed the connection before completing its reply.".into(),
        );
    }
    Ok(reply.into_bytes())
}

fn send_edit(dir: &Path, bytes: &[u8]) -> Result<()> {
    applied(&exchange(dir, bytes, true)?)
}

/// Both development hosts accept a display record on the launcher's private socket.
pub(super) fn preview(dir: &Path, display: &serde_json::Value) -> Result<serde_json::Value> {
    let mut message = serde_json::to_vec(&serde_json::json!({"preview": display}))?;
    message.push(b'\n');
    let reply = exchange(dir, &message, false)?;
    applied(&reply)?;
    Ok(serde_json::from_slice(&reply)?)
}

pub(super) fn applied(reply: &[u8]) -> Result<()> {
    let result: serde_json::Value = serde_json::from_slice(reply)?;
    if result["applied"] != true {
        let reason = result["reason"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("The running session kept its frame.");
        return Err(format!("{reason} This edit requires a rebuild.").into());
    }
    Ok(())
}

#[cfg(not(unix))]
fn exchange(_: &Path, _: &[u8], _: bool) -> Result<Vec<u8>> {
    Err("Simulator edits require macOS.".into())
}

#[cfg(unix)]
#[test]
fn ios_publish_changes_the_running_build_only_after_a_complete_reply() {
    use std::{
        fs,
        io::{Read, Write},
        os::unix::net::UnixListener,
    };

    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let dir = temp.path();
    let listener = UnixListener::bind(dir.join("edit")).unwrap();
    let base = dir.join("base");
    let next = dir.join("next");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&next).unwrap();
    let plan = next.join("hello.plan");
    let mut running = Some("first".to_owned());
    let save = |running: &mut Option<String>, key, name: &str| {
        publish(
            dir,
            Some(Bundle {
                path: &base,
                key: "core",
            }),
            Some(Bundle { path: &next, key }),
            running,
            Some(name.to_owned()),
        )
    };
    assert!(save(&mut running, "other", "second")
        .unwrap_err()
        .to_string()
        .contains("host"));
    fs::write(next.join("image"), "changed").unwrap();
    assert!(save(&mut running, "core", "second")
        .unwrap_err()
        .to_string()
        .contains("resources"));
    fs::write(base.join("image"), "changed").unwrap();
    fs::File::create(&plan).unwrap().set_len(2_097_153).unwrap();
    assert!(save(&mut running, "core", "second")
        .unwrap_err()
        .to_string()
        .contains("2 MiB"));
    fs::write(next.join("hello.sites"), "sites").unwrap();
    fs::write(next.join("hello.selections"), "").unwrap();
    for (name, reply, success) in [
        ("second", "{\"applied\":true}", false),
        ("second", "{\"applied\":false}\n", false),
        (
            "second",
            "{\"applied\":false,\"reason\":\"program changed\"}\n",
            false,
        ),
        ("second", "{\"applied\":true}\n", true),
        ("first", "{\"applied\":true}\n", true),
    ] {
        fs::write(&plan, name).unwrap();
        let previous = running.clone();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                let (mut client, _) = listener.accept().unwrap();
                let mut save = Vec::new();
                for part in [name, "sites", ""] {
                    save.extend((part.len() as u32).to_be_bytes());
                    save.extend(part.as_bytes());
                }
                let mut frame = vec![0; 4 + save.len()];
                client.read_exact(&mut frame).unwrap();
                assert_eq!(frame[..4], (save.len() as u32).to_be_bytes());
                assert_eq!(frame[4..], save);
                client.write_all(reply.as_bytes()).unwrap();
            });
            save(&mut running, "core", name)
        });
        assert_eq!(result.is_ok(), success);
        if reply.contains("reason") {
            assert!(result.unwrap_err().to_string().contains("program changed"));
        }
        assert_eq!(
            running,
            if success {
                Some(name.to_owned())
            } else {
                previous
            }
        );
    }
}

#[cfg(unix)]
#[test]
fn ios_app_code_restart_reads_the_running_url_over_the_edit_socket() {
    use std::{
        fs,
        io::{Read, Write},
        os::unix::net::{UnixListener, UnixStream},
    };

    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let dir = temp.path();
    let base = dir.join("base");
    let next = dir.join("next");
    fs::create_dir_all(base.join("Frameworks")).unwrap();
    fs::create_dir_all(next.join("Frameworks")).unwrap();
    fs::write(base.join(app_code::IOS_BUNDLED), b"v1").unwrap();
    fs::write(next.join(app_code::IOS_BUNDLED), b"v1").unwrap();
    let b = Bundle {
        path: &base,
        key: "core",
    };
    let n = Bundle {
        path: &next,
        key: "core",
    };
    assert!(!needs_restart(Some(b), Some(n)));
    fs::write(next.join(app_code::IOS_BUNDLED), b"v2").unwrap();
    assert!(needs_restart(Some(b), Some(n)));

    let listener = UnixListener::bind(dir.join("edit")).unwrap();
    let url = std::thread::scope(|scope| {
        scope.spawn(|| {
            let (mut client, _) = listener.accept().unwrap();
            let mut header = [0u8; 4];
            client.read_exact(&mut header).unwrap();
            assert_eq!(header, [0, 0, 0, 0]);
            client
                .write_all(b"{\"url\":\"/notes/42?from=https://a.example\"}\n")
                .unwrap();
        });
        let url = current_url(dir);
        // Lets `accept` return if the call above found no socket.
        drop(UnixStream::connect(dir.join("edit")));
        url
    });
    assert_eq!(
        url.as_deref(),
        Some("exact3:///notes/42?from=https://a.example")
    );

    let dylib = dir.join("compiled.dylib");
    fs::write(&dylib, b"new-bytes").unwrap();
    replace_dylib(&dylib, &base).unwrap();
    assert_eq!(
        fs::read(base.join(app_code::IOS_BUNDLED)).unwrap(),
        b"new-bytes"
    );
}

#[test]
fn ios_preview_reopens_when_only_the_date_changes() {
    let bundle = tempfile::tempdir().unwrap();
    let date = bundle.path().join("preview.now");
    std::fs::write(&date, "1799999999999").unwrap();
    let before = resources(bundle.path()).unwrap();
    std::fs::write(date, "1800000000000").unwrap();
    assert_ne!(before, resources(bundle.path()).unwrap());
}

#[test]
fn ios_watch_keeps_an_import_until_the_selected_preview_builds_again() {
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap();
    fs::create_dir(app.join(".parts")).unwrap();
    let row = app.join(".parts/row.contract");
    let sample = "component Row:\n  view:\n    text \"Original\"\npreview \"Sample\":\n  Row()\n";
    fs::write(&row, sample).unwrap();
    let entry = app.join("app.contract");
    let root = "component App:\n  view:\n    text \"Root\"\n";
    fs::write(
        &entry,
        format!("use Row from \"./.parts/row.contract\"\n{root}"),
    )
    .unwrap();
    let mut watch = InputWatch::new(&app);
    let mut ios = IosRunner::new(app.clone());
    ios.preview = Some("Sample".into());
    let mut poll = |manual| {
        let mut rebuilt = false;
        watch.rebuild(manual, |inputs| {
            rebuilt = true;
            observe(inputs, &mut ios);
        });
        rebuilt
    };
    assert!(poll(true));
    fs::write(&row, sample.replace("Original", "Updated")).unwrap();
    assert!(poll(false));
    fs::write(&entry, root).unwrap();
    assert!(poll(false));
    fs::write(&row, sample).unwrap();
    assert!(poll(false));
    fs::write(
        &entry,
        format!("{root}preview \"Sample\":\n  text \"Local\"\n"),
    )
    .unwrap();
    assert!(poll(false));
    fs::write(&row, sample.replace("Original", "Unused")).unwrap();
    assert!(!poll(false));
    let stats = ios.compiler.as_ref().unwrap().cache_stats();
    assert_eq!(stats, Default::default());
}

#[test]
fn linked_saves_authorize_only_complete_revisions_and_keep_native_inputs_in_the_key() {
    use std::fs;
    let bundle = tempfile::tempdir().unwrap();
    let bundle = bundle.path();
    let listener = tempfile::tempdir().unwrap();
    let dir = listener.path();
    let write = |file: &str, data: &str| fs::write(bundle.join(file), data).unwrap();
    let origin = "http://127.0.0.1:8765";
    assert_eq!(edit_key(bundle, true), None);
    write(actor::EDIT_LINK, "first");
    write("hello.plan", "plan");
    write("hello.sites", "sites");
    let key = edit_key(bundle, true).unwrap();
    let socket_key = edit_key(bundle, false).unwrap();
    publish_linked(dir, bundle, Some(origin)).unwrap();
    let path = dir.join("live.json");
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
    assert!(read()["ibc"].is_null());
    let previous = fs::File::open(&path).unwrap();
    let phone = |ibc: &[u8]| {
        let parts = [b"plan", &b"sites"[..], ibc];
        parts.map(|part| [&(part.len() as u32).to_be_bytes(), part].concat())
    };
    assert_eq!(revision(bundle).unwrap(), phone(b"").concat());
    write("app.ibc", "code");
    assert_eq!(edit_key(bundle, true).unwrap(), key);
    assert_eq!(revision(bundle).unwrap(), phone(b"code").concat());
    assert_ne!(edit_key(bundle, false).unwrap(), socket_key);
    publish_linked(dir, bundle, Some(origin)).unwrap();
    assert!(serde_json::from_reader::<_, serde_json::Value>(previous).unwrap()["ibc"].is_null());
    let approval = serde_json::json!({
        "origin": origin,
        "plan": exact_toolchain::digest(b"plan"),
        "sites": exact_toolchain::digest(b"sites"),
        "ibc": exact_toolchain::digest(b"code"),
    });
    assert_eq!(read(), approval);
    assert_eq!(current_url(dir), None);
    write(actor::EDIT_LINK, "second");
    assert_ne!(edit_key(bundle, true).unwrap(), key);
    fs::remove_file(bundle.join("hello.sites")).unwrap();
    assert!(publish_linked(dir, bundle, Some(origin)).is_err());
    assert_eq!(read(), approval);
}
