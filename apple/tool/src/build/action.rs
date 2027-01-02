//! What one build does with its product.
use super::*;

pub(super) enum BuildAction<'a> {
    Embed {
        compiled: Option<Box<(exact_plan::Plan, contract::SourceMap)>>,
        sdk: &'a str,
        out: &'a Path,
        swift: &'a mut EmbeddedSwift,
    },
    Compile,
    Link,
    LinkWithLaunchAudit(&'a Path),
    /// Link the product with a session archive of its own (LLP 1190 C8).
    LinkOwn(core_product::Own),
    LinkPath {
        core: bool,
        out: Option<&'a Path>,
    },
    LinkPathWithDsym {
        out: &'a Path,
        dsym: &'a Path,
    },
    SignPath {
        out: &'a Path,
        dsym: bool,
        prepare: &'a actor::Prepare<'a>,
    },
    LinkSigned {
        out: &'a Path,
        dsym: Option<&'a Path>,
        signer: Box<exact_apple_stamp::stamp::SignBundle>,
    },
    LinkInteractive(&'a Path),
    LinkPhone {
        out: &'a Path,
        /// Resolves the signer before the link. A save has none, and may not link again.
        ready: Option<&'a actor::Ready<'a>>,
    },
    LinkSimulatorApp,
    PhoneHost,
    /// Whether it is for this machine alone, after the directory that takes it.
    ModuleHost(&'a Path, bool),
    /// A local Simulator kit for a preview with Swift setup.
    ModulePreview(&'a Path),
    /// Link that product again, with the host's launch mark compiled in.
    LinkObserved(core_product::Own),
    LinkOrigin,
    LinkOriginProbe(origin_product::Probe<'a>),
    #[cfg(test)]
    OriginLinkSeed {
        origin: bool,
        out: &'a Path,
        edit: &'a origin_product_tests::LinkEdit<'a>,
    },
    /// Report the Swift that a build would compile, and stop there.
    #[cfg(test)]
    ListSwift(&'a BuildAction<'a>, &'a mut prebuilt_reader_tests::Linked),
    LinkImageFieldProbe,
    LinkScrollOnlyAutomationSeed,
    RecordSwift {
        selection: &'a mut String,
        archive: Option<&'a Path>,
    },
    PrepareAndLink(fn(bool) -> Result<PathBuf>),
}

impl BuildAction<'_> {
    pub(super) fn uses_app_id(&self) -> bool {
        matches!(
            self,
            Self::LinkInteractive(_)
                | Self::LinkPhone { .. }
                | Self::LinkPath { .. }
                | Self::LinkPathWithDsym { .. }
                | Self::SignPath { .. }
                | Self::LinkSimulatorApp
        )
    }

    /// Whether the app that is linked whole takes saves from `exact dev ios`.
    pub(super) fn takes_saves(&self) -> bool {
        matches!(self, Self::LinkInteractive(_)) || self.links_phone()
    }

    pub(super) fn links_phone(&self) -> bool {
        matches!(self, Self::LinkPhone { .. })
    }

    pub(super) fn dsym(&self) -> Option<&Path> {
        match self {
            Self::LinkPathWithDsym { dsym, .. } => Some(dsym),
            Self::LinkSigned { dsym, .. } => *dsym,
            _ => None,
        }
    }
}

/// Keep the platform delegate and its presenter helpers when the caller supplies main.
pub fn embedded_delegate(source: &Path, out: &Path) -> std::result::Result<PathBuf, String> {
    let app = fs::read_to_string(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    let (before, after) = app
        .split_once("\n@main\n")
        .ok_or_else(|| format!("expected a standalone @main line in {}", source.display()))?;
    let file = out.join("EmbeddedDelegate.swift");
    fs::write(&file, format!("{before}\n{after}"))
        .map_err(|e| format!("write {}: {e}", file.display()))?;
    Ok(file)
}

/// Files and Swift compilation conditions for an app that links its own session.
/// Include EmbeddedBridge.h from the host bridge with the target's output
/// and apple/include directories on the header search path.
#[derive(Debug, Default)]
pub struct EmbeddedSwift {
    /// Bundle files keyed by the path the presenter reads.
    pub resources: BTreeMap<String, Vec<u8>>,
    pub sources: Vec<PathBuf>,
    pub defines: Vec<String>,
    /// Pass these arguments to rustc for the session that writes this scene.
    pub rustflags: Vec<&'static str>,
}

impl EmbeddedSwift {
    /// Both targets leave the entry point and native providers to the host.
    pub fn check_inputs(app: &Path, plan: &exact_plan::Plan) -> std::result::Result<(), String> {
        let unsupported = [
            app_code::file(app, exact_library_build::Host::Ios)
                .map(|_| app_code::file_name_in(app)),
            contract::delivery_file(app)
                .is_file()
                .then_some("delivery.json"),
            exact_core_plan::clipboard_writer_required(plan).then_some("copyText or copyImage"),
            exact_module_schema::local::provider_ids(plan).next(),
        ];
        if let Some(feature) = unsupported.into_iter().flatten().next() {
            return Err(format!(
                "Embedded Swift cannot link {feature}. Remove it or build a standalone app."
            ));
        }
        Ok(())
    }

    /// A supplied module must answer the plan's calls even when the app owns the session.
    pub fn read_bytecode(
        path: &Path,
        plan: &exact_plan::Plan,
    ) -> std::result::Result<Vec<u8>, String> {
        let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        exact_js_ibex::IbexAppCarrier::verify_sending_and_keeping(plan, &bytes, &[]).map_err(
            |e| format!("Rebuild app.ibc or remove it to answer calls in the host. {e}"),
        )?;
        Ok(bytes)
    }

    pub(super) fn finish(
        &mut self,
        out: &Path,
        own: &core_product::Selected,
        hooks: &swift_hooks::SwiftHooks,
        flags: &swift_link::SwiftFlags,
        captured_inputs: Option<CapturedInputs>,
        mut sources: Vec<PathBuf>,
    ) -> Result<()> {
        own.mark(&mut sources);
        let mut bridge = swift_link::presenter_bridge(own, hooks, &mut sources);
        for (enabled, flag) in
            swift_link::bridge_flags(hooks, own.config.geometry_observers, flags.scene_admission)
        {
            if enabled {
                bridge += &format!("#define {} 1\n", &flag[1][2..]);
            }
        }
        bridge += "#include \"Session.h\"\n#include \"Links.h\"\n#include \"Clock.h\"\n";
        fs::write(out.join("EmbeddedBridge.h"), bridge)?;
        self.sources = sources;
        self.rustflags = own.config.embedded_rustflags();
        self.defines = selected(
            swift_link::host_defines(hooks, flags)
                .into_iter()
                .chain(swift_link::captured_defines(captured_inputs))
                .chain([
                    (flags.field_change, "FIELD_CHANGE"),
                    (swift_link::document_head(hooks, own), "DOCUMENT_HEAD"),
                ]),
        )
        .map(str::to_owned)
        .collect();
        Ok(())
    }

    pub fn bundle_resources(
        plan: &exact_plan::Plan,
        map: Option<&contract::SourceMap>,
        documents: Vec<(usize, String)>,
    ) -> std::result::Result<BTreeMap<String, Vec<u8>>, String> {
        use exact_apple_stamp::drag_files::{drag_reads, needs_drag_reads};
        let mut files = BTreeMap::new();
        for (key, body) in documents {
            files.insert(format!("WebViews/{key}.html"), body.into_bytes());
        }
        if needs_drag_reads(plan) {
            let map = map.ok_or("Use embedded_swift_mapped to check file drag grants.")?;
            let reads = drag_reads(plan, map)?;
            files.insert(
                "ExactDragReads.json".into(),
                serde_json::to_vec(&reads).map_err(|e| e.to_string())?,
            );
        }
        Ok(files)
    }

    /// Publish a new directory only after link generation succeeds. Library
    /// callers can also supply their own build directory with assets in place.
    pub fn generate<E: From<String>>(
        out: &Path,
        build: impl FnOnce(&Path) -> std::result::Result<Self, E>,
    ) -> std::result::Result<Self, E> {
        let io = |e: std::io::Error| format!("generate {}: {e}", out.display());
        let out = std::path::absolute(out).map_err(io)?;
        if out.is_dir() {
            return build(&out);
        }
        let parent = out
            .parent()
            .ok_or_else(|| "Choose a new output directory".to_string())?;
        fs::create_dir_all(parent).map_err(io)?;
        let stage = tempfile::tempdir_in(parent).map_err(io)?;
        let mut inputs = build(stage.path())?;
        for path in &mut inputs.sources {
            if let Ok(relative) = path.strip_prefix(stage.path()) {
                *path = out.join(relative);
            }
        }
        if out.symlink_metadata().is_ok() {
            return Err(format!("{} already exists", out.display()).into());
        }
        fs::rename(stage.path(), &out).map_err(io)?;
        Ok(inputs)
    }
}

/// Select UIKit presenters without an SDK. This skips SDK-specific sources and
/// version checks. If FoldHost.swift is selected, add [super::fold_sdk_source]
/// at link time. Prefer [embedded_swift_for_sdk] when the SDK path is known.
pub fn embedded_swift(
    app_dir: &Path,
    compiled: (exact_plan::Plan, contract::SourceMap),
    out: &Path,
) -> Result<EmbeddedSwift> {
    embedded_swift_for_sdk(app_dir, compiled, out, "")
}

/// Select the UIKit presenters for a checked plan and the SDK used to link it.
/// The caller owns the session, launch, appLinks, transport and final link.
/// With no app.ts or app.ibc, that session must answer app-source calls.
pub fn embedded_swift_for_sdk(
    app_dir: &Path,
    compiled: (exact_plan::Plan, contract::SourceMap),
    out: &Path,
    sdk: &str,
) -> Result<EmbeddedSwift> {
    EmbeddedSwift::check_inputs(app_dir, &compiled.0)?;
    if !sdk.is_empty() {
        super::paths::sdk_version(sdk)?;
    }
    EmbeddedSwift::generate(out, |out| {
        let mut swift = EmbeddedSwift::default();
        build_at(
            Options::release(false),
            ("embedded", &app_dir.join("app.contract")),
            false,
            false,
            None,
            BuildAction::Embed {
                compiled: Some(Box::new(compiled)),
                sdk,
                out,
                swift: &mut swift,
            },
            None,
        )?;
        Ok(swift)
    })
}

#[test]
fn embedded_host_selects_presenters_without_a_second_application() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let out = app.path().join("host");
    fs::write(
        &entry,
        r#"routes nav:
  home "/"
type Media = { prefersReducedResourceUsage: bool }
component App:
  resource m = exactViewport() as shape Media
  view:
    column:
      input aria-label="Title"
      image "symbol:book" alt=""
      text `${m.prefersReducedResourceUsage}`
"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    fs::create_dir_all(out.join("assets")).unwrap();
    fs::write(out.join("assets/host.txt"), "host").unwrap();
    let sdk = tempfile::tempdir().unwrap();
    fs::write(sdk.path().join("SDKSettings.json"), r#"{"Version":"27.0"}"#).unwrap();
    let swift = embedded_swift_for_sdk(
        app.path(),
        (plan, map.unwrap()),
        &out,
        sdk.path().to_str().unwrap(),
    )
    .unwrap();
    assert!(swift
        .sources
        .iter()
        .any(|p| p.ends_with("ResourceUsage.swift")));
    assert!(out.join("assets/host.txt").is_file());
    assert!(!out.join("hello.plan").exists());
    for flag in ["FIELD", "CAPTURED_SESSION", "CAPTURED_SHOWN"] {
        assert!(swift.defines.iter().any(|name| name == flag), "{flag}");
    }
    assert!(fs::read_to_string(out.join("Scene.swift"))
        .unwrap()
        .contains("colourscope"));
    assert!(swift.sources.contains(&out.join("Links.swift")));
    for file in &swift.sources {
        assert!(
            !fs::read_to_string(file).unwrap().contains("@main"),
            "{}",
            file.display()
        );
    }
    let links = fs::read_to_string(out.join("Links.swift")).unwrap();
    assert!(!links.contains("func appLinks("));
    assert!(links.contains("take_window_intent"));
    assert!(!links.contains("_in_app"));
    assert_eq!(
        links.matches("func exact_images_snapshot_source(").count(),
        1
    );
    assert!(out.join("Links.h").is_file());
    let bridge = fs::read_to_string(out.join("EmbeddedBridge.h")).unwrap();
    assert!(bridge.contains("#define IMAGES 1"));
}

#[test]
fn embedded_lifecycle_tracks_the_window_without_a_document_head() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    fs::write(
        &entry,
        "component App:\n  view:\n    column wakelock=\"screen\":\n      text \"A\"\n",
    )
    .unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    let swift = embedded_swift(app.path(), (plan, map.unwrap()), &app.path().join("out")).unwrap();
    assert!(swift.defines.iter().any(|s| s == "DOCUMENT_HEAD"));
}
