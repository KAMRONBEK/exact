//! The development host: its cache key, its stamped generations and the display of a preview.
use super::*;

/// Compute the cache invalidation key for `ExactDevHost.app` (`LLP 1258.002` D2).
pub fn dev_host_cache_key(minimum_os: &str, swift_dir: &Path) -> Result<String, String> {
    host_key(minimum_os, swift_dir, |path| fs::read(path))
}

pub(super) fn host_key(
    minimum_os: &str,
    swift_dir: &Path,
    read: impl Fn(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<String, String> {
    let mut hash = Sha256::new();
    for field in [
        env!("CARGO_PKG_VERSION"),
        option_env!("EXACT_SOURCE_REVISION").unwrap_or_default(),
        minimum_os,
        macos_target_triple(),
    ] {
        hash.update(field);
        hash.update([0]);
    }
    // Generated links reflect fragments embedded when the builder was compiled.
    // Read the files listed below on each key calculation to detect live edits.
    let (header, swift) = emit_links(&select::dynamic_dev_selection(minimum_os));
    hash.update(header);
    hash.update([0]);
    hash.update(swift);
    let apple = root().join("apple");
    for source in [
        "swift/Clock.c",
        "swift/FittingWidth.swift",
        "swift/LinkOffer.swift",
        "url-result/URLPolicy.swift",
        "motion/SavedLinkFile.swift",
        "scene/SceneReads.swift",
        "scene/MenuImage.swift",
        "scene/MenuLabels.swift",
        "scene/MenuPicture.swift",
        "controls/SwitchWidth.swift",
        "scene/Suggestions.swift",
        "scene/TokenSuggestions.swift",
        "include/Clock.h",
        "include/Session.h",
        "transport/Carrier.h",
        "transport/Carrier.swift",
        "transport/RequestProof.swift",
        "transport/CarrierProtocol.swift",
        "transport/ReplyProtocol.swift",
        "vectors/swift/VectorRecord.swift",
        "vectors/swift/VectorDashes.swift",
        "vectors/swift/VectorLoops.swift",
        "image-pipeline/ExactAppFiles.swift",
        "native-views/AppWorker.swift",
        "native-views/HttpSender.swift",
        "native-views/LibraryHttp.swift",
        "native-views/LibraryHttpTransfers.swift",
        "native-views/LibrarySockets.swift",
        "native-views/LibraryServices.swift",
        "native-views/StreamFramePacer.swift",
        "native-views/WorkerStreamFrames.swift",
        "native-views/HttpUpload.swift",
        "native-views/HttpDownload.swift",
        "video/AudioPlayer.swift",
        "video/VideoResolution.swift",
        "sound/SoundPlayer.swift",
        "sound/SoundCommands.swift",
        "clipboard/ClipboardCommands.swift",
        "../modules/apple-runtime/ExactModules.swift",
        "../modules/packages/clipboard/swift/ExactClipboard.swift",
        "../modules/packages/clipboard/swift/Sanitizer.swift",
    ] {
        let path = apple.join(source);
        let bytes = read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    if swift_dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(swift_dir)
            .map_err(|e| format!("read {}: {e}", swift_dir.display()))?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        entries.retain(|p| {
            p.extension().is_some_and(|ext| ext == "swift") && !p.ends_with("McpRelay.swift")
        });
        entries.sort();
        for path in entries {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                hash.update(name);
                hash.update([0]);
            }
            hash.update(fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?);
            hash.update([0]);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Stage a fresh stamped candidate `.app` bundle (without clobbering any running generation)
/// for `app_dir` (`LLP 1258.002` D2). When `generation` is `Some(n)`, stamps into
/// `<cache_dir>/ExactDevHost.app.gen-<n>` using a private staging directory so
/// the previous running app and its bundle remain untouched until the new candidate launches.
/// When `generation` is `None`, stages atomically into `<cache_dir>/ExactDevHost.app`.
pub fn build_or_stamp_dev_host_generation(
    app_dir: &Path,
    cache_dir: &Path,
    generation: Option<u64>,
) -> Result<MacosProduct, String> {
    build_dev_generation_observing(app_dir, cache_dir, generation, None).map_err(|e| e.to_string())
}

/// Stamp a development generation with the foreground launcher's input observer.
pub fn build_dev_generation_observing(
    app_dir: &Path,
    cache_dir: &Path,
    generation: Option<u64>,
    inputs: Option<&mut Vec<PathBuf>>,
) -> Result<MacosProduct, BuildError> {
    build_dev_selection(app_dir, cache_dir, generation, inputs, None)
}

/// Stage the selected sample or the full app for a development launch.
pub fn build_dev_selection(
    app_dir: &Path,
    cache_dir: &Path,
    generation: Option<u64>,
    inputs: Option<&mut Vec<PathBuf>>,
    preview: Option<&str>,
) -> Result<MacosProduct, BuildError> {
    build_dev_launch(app_dir, cache_dir, generation, inputs, preview).map(|(product, _)| product)
}

/// A display edit changes the source table but can leave the running program intact.
/// Keep both in the launcher's private directory outside the signed Mac bundle.
pub struct Preview {
    pub launch: contract::previews::PreviewLaunch,
    pub setup_location: Option<String>,
    pub sites: Vec<u8>,
}

impl Preview {
    fn of(compiled: &PresentedApp) -> Result<Option<Self>, BuildError> {
        let Some(launch) = compiled.map.preview_launch() else {
            return Ok(None);
        };
        let sites = compiled.development_sites()?;
        Ok(Some(Self {
            launch: launch.clone(),
            setup_location: compiled.map.preview_setup_location(),
            sites,
        }))
    }

    /// Reuse the signed host only for saves confined to the selected Contract sources.
    pub fn edit(
        app: &Path,
        name: &str,
        changed: &std::collections::BTreeSet<PathBuf>,
        plan: &str,
        setup: Option<&str>,
        inputs: &mut Vec<PathBuf>,
    ) -> Option<Self> {
        if changed.is_empty()
            || changed.iter().any(|p| {
                p.extension().is_none_or(|ext| ext != "contract") || p.ends_with("module.contract")
            })
        {
            return None;
        }
        let compiled =
            compile_presentation(&resolve(app).ok()?, Some(inputs), false, Some(name)).ok()?;
        if compiled.plan_digest != plan
            || compiled.map.preview_setup() != setup
            || !changed.iter().all(|p| {
                compiled
                    .map
                    .compiled_sources()
                    .any(|(source, _)| source == p)
            })
        {
            return None;
        }
        Self::of(&compiled).ok()?
    }
}

const PREVIEW: &str = concat!(
    include_str!("../../../apple/preview/PreviewDisplay.swift"),
    include_str!("../swift/Preview.swift")
);

pub(super) fn preview_links(swift: &mut String, selected: &SelectedPlan) {
    swift.push_str(PREVIEW);
    if selected.system_scheme {
        swift.push_str(
            r#"
@MainActor func previewPreferences(_ view: NSView, _ reading: inout SchemeReading) {
  guard let display = (view.superview as? PreviewFrame)?.display else { return }
  if let scheme = display.scheme { reading.dark = scheme == "dark" }
  reading.display = display.motion(reading.display)
}
"#,
        );
    }
}

/// Return the settings from the same compilation that produced this generation.
pub fn build_dev_launch(
    app_dir: &Path,
    cache_dir: &Path,
    generation: Option<u64>,
    mut inputs: Option<&mut Vec<PathBuf>>,
    preview: Option<&str>,
) -> Result<(MacosProduct, Option<Preview>), BuildError> {
    reject_if!(!cfg!(target_os = "macos") =>
        "building a native macOS dev host requires macOS with the Xcode macOS SDK");
    let app_dir = resolve(app_dir)?;

    let compiled = compile_presentation(&app_dir, inputs.as_deref_mut(), false, preview)?;
    let preview = Preview::of(&compiled)?;
    let mut config = MacosAppConfig::load_mapped(&app_dir, Some(&compiled.map))?;
    if config.app_code {
        if let Some(inputs) = inputs.as_deref_mut() {
            inputs.extend(app_code::c_headers(
                &app_dir,
                macos_target_triple(),
                &config.minimum_os,
            ));
        }
    }
    config.check_containers(&app_dir)?;
    let options = MacosBuildOptions::default();
    plan::check_widget_signing(&options, &compiled.packages)?;
    reject_if!(compiled.packages.refuses_dev_host() => BuildError::ExternalSigning);
    let manifest = mapped_manifest(&app_dir, Some(&compiled.map))?;
    let widget_group = widgets::group(&manifest, &compiled.packages, &config.bundle_id);
    plan::check_groups(
        &plan::app_groups(&manifest, widget_group.as_deref()),
        widget_group.as_deref(),
        &options,
        &compiled.packages,
    )?;
    crate::admit::warn_unsaved(&compiled.plan, generation);
    let (compatible, mut report) = compatibility::requirements(
        &compiled,
        &config,
        &app_dir,
        draws_with_gpu(&manifest, &compiled.plan),
    );
    if !compatible {
        config.validate()?;
        let options = MacosBuildOptions {
            out_dir: Some(cache_dir.to_path_buf()),
            ..Default::default()
        };
        let (product, _) = build_compiled(
            &app_dir,
            config,
            &options,
            compiled,
            &mut ReleaseOptions::default(),
            Product::Development(generation),
            Some((cache_dir, report)),
            inputs.as_deref_mut(),
        )?;
        return Ok((product, preview));
    }
    if let Err(refusals) = crate::admit::development(&compiled.plan) {
        return Err(presentation(compiled.plan, compiled.map, refusals));
    }
    let ibc = crate::calls::compile_mapped(
        &compiled.plan,
        &app_dir,
        Some(&compiled.map),
        &config,
        crate::select::Session::App,
        false,
        None,
    )?
    .ibc;

    fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
    let ws = root();
    let swift_dir = ws.join("host/macos/swift");
    let (templates, work_dir, lock) = publish::template_workspace(&ws, cache_dir)?;
    let template = if preview.is_some() {
        ".preview-template"
    } else {
        ".dynamic-template"
    };
    let current = templates.join(template);
    let template_bundle = current.join("ExactDevHost.template.app");
    let template_exec = template_bundle.join("Contents/MacOS/ExactDevHost");
    config.name = "ExactDevHost".to_owned();
    let name = match generation {
        Some(id) => format!("ExactDevHost.app.gen-{id}"),
        None => "ExactDevHost.app".to_owned(),
    };
    let target_bundle = cache_dir.join(&name);
    let code = code_of(
        &app_dir,
        &config,
        &manifest.json,
        Some(&compiled.plan),
        cache_dir,
    )?;
    let prepare = || {
        let stage = package::private_stage(cache_dir, ".stage-dev-")?;
        let candidate_bundle = stage.path().join(&name);
        let contents = candidate_bundle.join("Contents");
        let binaries = contents.join("MacOS");
        fs::create_dir_all(&binaries).map_err(|e| e.to_string())?;
        // Compile `AppCode.dylib` alongside staging and signing the host bundle; copy it in only
        // after `codesign` so the signed host stays byte-identical across `app.rs` edits.
        std::thread::scope(|scope| {
            let compiled_code = code.as_ref().map(|c| scope.spawn(|| c.compile_bundle()));
            // Rust's macOS copy clones on APFS and falls back to a regular copy.
            fs::copy(&template_exec, binaries.join("ExactDevHost")).map_err(|e| e.to_string())?;
            fs::create_dir_all(contents.join("Resources")).map_err(|e| e.to_string())?;
            compiled.stage(&app_dir, &contents, &config)?;
            if preview.is_none() {
                compiled.stage_sites(&contents)?;
            }
            let resources = contents.join("Resources");
            if let Some(bytes) = &ibc {
                fs::write(resources.join("app.ibc"), bytes).map_err(|e| e.to_string())?;
            }
            let sounds = serde_json::json!(exact_apple_tool::build::sounds::files(&compiled.plan));
            fs::write(resources.join("sounds.json"), sounds.to_string())
                .map_err(|e| e.to_string())?;
            run_tool!("codesign", "--force", "--sign", "-", &candidate_bundle =>
                "codesign failed on dev host")?;
            let code_files = match (code.as_ref(), compiled_code) {
                (Some(c), Some(job)) => {
                    let built = job.join().map_err(|_| "app code build panicked")??;
                    c.copy_built(&built, &candidate_bundle)?;
                    built.files
                }
                _ => Vec::new(),
            };
            Ok::<_, String>((stage, candidate_bundle, code_files))
        })
    };
    // The candidate is private until both validation and signing pass.
    // Discard it if the template needs replacement.
    #[cfg(target_os = "macos")]
    let started = std::time::SystemTime::now();
    #[cfg(target_os = "macos")]
    let snapshot =
        |key: &str| compatibility::snapshot(&work_dir, &template_exec, &current, key, started);
    #[cfg(not(target_os = "macos"))]
    let snapshot = |_: &str| None::<(String, serde_json::Value)>;
    let valid = fs::read_to_string(current.join(".validated")).ok();
    let (host_key, cached, provisional) = std::thread::scope(|scope| {
        let pending = valid
            .as_ref()
            .filter(|_| template_exec.is_file())
            .map(|_| scope.spawn(prepare));
        let mut key = dev_host_cache_key(&config.minimum_os, &swift_dir)?;
        if preview.is_some() {
            key.push_str(&format!("{:x}", Sha256::digest(PREVIEW)));
        }
        let cached = valid.and_then(|old| snapshot(&key).filter(|(now, _)| *now == old));
        let staged = pending
            .map(|job| job.join())
            .transpose()
            .map_err(|_| "Mac staging panicked")?;
        Ok::<_, String>((key, cached, staged))
    })?;
    let (manifest, reused) = if let Some((_, manifest)) = cached {
        report["validation"] = "snapshot".into();
        (manifest, true)
    } else {
        report["validation"] = "full".into();
        let dynamic_selected = select::dynamic_dev_selection(&config.minimum_os);
        let (archive, manifest) = std::thread::scope(|scope| {
            let native = scope.spawn(|| compatibility::manifest(&host_key, &report));
            #[cfg(target_os = "macos")]
            compatibility::prepare_archive(&work_dir, &current, &ws)?;
            let archive = apple_tool!("build dynamic macOS core archive" =>
                build_target_core_archive(&work_dir, &dynamic_selected.archive_plan, None));
            let mut manifest = native
                .join()
                .map_err(|_| "macOS toolchain check panicked")??;
            let path = archive.strip_prefix(&work_dir).map_err(|e| e.to_string())?;
            manifest["archive_path"] = serde_json::json!(path);
            manifest["archive"] = prebuilt::digest(&archive)?.into();
            Ok::<_, String>((archive, manifest))
        })?;
        let mismatch = compatibility::mismatch(&current, &template_exec, &manifest);
        if let Some(reason) = mismatch {
            report["reason"] = reason.into();
            let mut links = emit_links(&dynamic_selected);
            if preview.is_some() {
                preview_links(&mut links.1, &dynamic_selected);
            }
            write_host_headers(&work_dir, &dynamic_selected, links, true)?;
            let (sdk, swift_triple, clock_o) = compile_clock(&work_dir, &config.minimum_os, false)?;
            let stage = package::private_stage(&templates, ".stage-dev-")?;
            let staged = stage.path().join(template);
            let stage_app = staged.join("ExactDevHost.template.app");
            let stage_macos = stage_app.join("Contents/MacOS");
            fs::create_dir_all(&stage_macos).map_err(|e| e.to_string())?;
            let stage_exec = stage_macos.join("ExactDevHost");
            let mut args = swift_driver(&swift_triple, &sdk);
            apple_tool!("compile macOS clipboard adapter" =>
                clipboard::attach(&work_dir, &sdk, &swift_triple, &work_dir, &mut args, None));
            args.extend(swift_imports(&work_dir));
            args.extend(development_flags());
            args.extend(swift_defines(&dynamic_selected));
            args.extend(frameworks(&dynamic_selected));
            let sources = host_sources(&dynamic_selected, &work_dir, true);
            args.extend(path_args(sources));
            args.extend(path_args([
                ws.join("apple/clipboard/ClipboardCommands.swift")
            ]));
            args.extend(path_args([clock_o, archive]));
            args.extend(strings(&["-o", stage_exec.to_str().unwrap()]));
            apple_tool!("compile macOS dev host" => run_swift(&args, &work_dir));

            compatibility::seal(&staged, &stage_exec, &manifest)?;
            publish::publish(stage, &[(&staged, &templates)]).map_err(|e| e.to_string())?;
        }
        if let Some((key, _)) = snapshot(&host_key) {
            let _ = fs::write(current.join(".validated"), key);
        }
        let reused = mismatch.is_none();
        (manifest, reused)
    };
    report["manifest"] = manifest;

    let (stage, candidate_bundle, code_files) = match provisional {
        Some(result) if reused => result?,
        _ => prepare()?,
    };
    if let Some(inputs) = inputs {
        inputs.extend(code_files);
    }
    let executable = "Contents/MacOS/ExactDevHost";
    let executable_bytes = fs::metadata(candidate_bundle.join(executable))
        .map_err(|e| e.to_string())?
        .len();
    let bundle_bytes = directory_bytes(&candidate_bundle).map_err(|e| e.to_string())?;
    let action = if reused { "reused" } else { "rebuilt" };
    let record = compatibility::record(stage.path(), report, action, &compiled.plan_digest)?;
    publish::publish(
        stage,
        &[(&candidate_bundle, cache_dir), (&record, cache_dir)],
    )
    .map_err(|e| e.to_string())?;
    drop(lock);
    let host_exec = target_bundle.join(executable);
    Ok((
        MacosProduct {
            bundle: target_bundle,
            executable: host_exec,
            identifier: config.bundle_id,
            catalogue: "rust-vectors-admission-images".to_owned(),
            piece: "inputs".to_owned(),
            no_std: false,
            signed: true,
            hardened_runtime: false,
            entitlements_path: None,
            dsym_archive: None,
            compiler_work: work_dir,
            executable_bytes,
            bundle_bytes,
            plan_digest: compiled.plan_digest,
        },
        preview,
    ))
}

/// Build or reuse a cached stampable dynamic-core macOS dev host (`LLP 1252` D1.3, `LLP 1258.002` D2),
/// then stamp `plan.bin`, `vectors.bin`, `font-stacks.json`, and `assets/` atomically into
/// `<cache_dir>/ExactDevHost.app`.
pub fn build_or_stamp_dev_host(app_dir: &Path, cache_dir: &Path) -> Result<MacosProduct, String> {
    build_or_stamp_dev_host_generation(app_dir, cache_dir, None)
}

/// Expose the underlying Cargo command line for unit tests verifying single-archive selection.
pub fn preview_recipe_args(
    plan: &Plan,
    config: &MacosAppConfig,
    release: bool,
) -> Result<(SelectedPlan, Vec<String>), String> {
    let selected = select_for_plan(plan, config, release);
    let args = core_archive_recipe("out", &selected.archive_plan, Some("links.rs"))
        .map_err(|e| format!("{e:?}"))?;
    Ok((selected, args))
}

#[test]
fn dev_preview_without_fieldbook_workspace_or_store() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.json"),
        include_str!("../../../apps/fieldbook/app.json"),
    )
    .unwrap();
    fs::write(
        dir.join("app.contract"),
        concat!(
            include_str!("../../../apps/fieldbook/app.contract"),
            "\npreview \"Add\":\n  FolderIcon(name=\"plus\", size=15)\n"
        ),
    )
    .unwrap();
    let compiled = compile_presentation(dir, None, false, Some("Add")).unwrap();
    let config = MacosAppConfig::load_mapped(dir, Some(&compiled.map)).unwrap();
    assert!(config.workspace.is_none() && !config.store && config.store_sources.is_empty());
    assert_eq!(config.window.width, 1160.);
}

#[test]
fn dev_preview_checks_source_ownership_and_omits_unused_bytecode() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let write = |file: &str, text: &str| fs::write(dir.join(file), text).unwrap();
    let manifest = serde_json::json!({
        "app":{"id":"org.example.rows","name":"Rows"},
        "modules":["app-sources"],
        "dataActor":{"scope":"session-reset","sources":["label"]}
    });
    write("app.json", &manifest.to_string());
    let source = r#"component App:
  resource value = label() as shape string
  view:
    text value

preview "Row":
  text "Sample"

preview "Live":
  App()
"#;
    write("app.contract", source);
    let preview = |name| compile_presentation(dir, None, false, Some(name));
    let refusal = || preview("Row").err().expect("expected refusal");
    write("app.ts", "export function label() { return 1; }");
    let stale = refusal();
    assert!(matches!(stale, BuildError::Source(_)), "{stale}");
    write(
        "app.ts",
        r#"import { read } from "exact:secrets";
export const grants = "secret.keep vault.key biometry-current-set";
export async function label() { return await read("vault.key") === null ? "" : "kept" }"#,
    );
    let policy = refusal().to_string();
    assert!(
        policy.contains("biometry-current-set") && policy.to_lowercase().contains("macos"),
        "{policy}"
    );
    write("app.ts", "export function label() { return 'item'; }");
    let live = preview("Live").err().unwrap().to_string();
    assert!(live.contains("session actor for `label`"), "{live}");
    let mut mixed = manifest.clone();
    mixed["host"] = serde_json::json!({"macos":{"store":true,"storeSources":["saved"]}});
    write("app.json", &mixed.to_string());
    write("store.rs", "// store\n");
    let with_store = source.replace(
        "  view:\n    text value",
        "  resource other = saved() as shape string\n  view:\n    column:\n      text value\n      text other",
    );
    write("app.contract", &with_store);
    let row = preview("Row").unwrap();
    let config = MacosAppConfig::load_mapped(dir, Some(&row.map)).unwrap();
    let sample = crate::calls::compile_mapped(
        &row.plan,
        dir,
        Some(&row.map),
        &config,
        crate::select::Session::App,
        false,
        None,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    assert!(sample.ibc.is_none());
    write("app.json", &manifest.to_string());
    write("app.contract", source);
    write("app.rs", "struct App;\nexact_app::export!(App: label);\n");
    let overlap = refusal().to_string();
    assert!(
        overlap.contains("app.rs and app.ts both answer `label`"),
        "{overlap}"
    );
}

#[test]
fn shared_swift_changes_invalidate_the_development_host() {
    let selected = select::dynamic_dev_selection("14.0");
    let dir = tempfile::tempdir().unwrap();
    let key = |change: Option<&Path>| {
        host_key("14.0", dir.path(), |path| {
            let mut bytes = fs::read(path)?;
            if Some(path) == change {
                bytes.push(b' ');
            }
            Ok(bytes)
        })
        .unwrap()
    };
    let baseline = key(None);
    assert_eq!(baseline, key(None));
    let apple = root().join("apple");
    let shared = host_sources(&selected, dir.path(), true)
        .into_iter()
        .filter(|path| path.starts_with(&apple));
    for path in shared {
        assert_ne!(baseline, key(Some(&path)), "{}", path.display());
    }
}
