//! Core-product selection, Swift compilation, and atomic `.app` assembly for macOS (`LLP 1252` D1).

#[path = "compatibility.rs"]
mod compatibility;
#[path = "prebuilt.rs"]
mod prebuilt;
#[path = "build_signing.rs"]
mod signing;
pub use crate::bundle_plan::{comparison_plan, decode as decode_bundled_plan};

use signing::MacSigner;
#[path = "widgets.rs"]
mod widgets;
pub const STORE_SIGNING: &str = "Use --profile app-store with --release, --sign-identity, --installer-identity and --provisioning-profile for a Mac App Store package.";
pub const HOST_PACK_ERROR: &str = "macOS host pack: ";
#[path = "build_plan.rs"]
mod plan;
use plan::configured;
pub use plan::{record_signing_plan, require_no_helper, store_grant_refusal};
#[path = "publish.rs"]
mod publish;
#[path = "symbols.rs"]
pub(crate) mod symbols;
use publish::{copy_dir_recursive, directory_bytes};

pub use crate::links::emit_links;
use crate::package::{self, run_tool, MacosPackage, ReleaseOptions};
pub use crate::select::{
    macos_target_triple, select_for_plan, swift_defines, swift_target_triple, SelectedPlan,
};
use crate::{plist::render_plan_plist, select, MacosAppConfig, MacosBuildOptions, MacosProduct};
use exact_apple_tool::{
    build::{
        account_origin::{Account, ACCOUNT_SIGNING_REMEDY},
        app_code, build_macos_world_archive as build_world, build_target_core_archive,
        build_target_origin_archive_with_options as build_origin, clipboard, compile_macos_release,
        core_archive_recipe, delivery, draws_with_gpu, link_swift_product,
        native_views::{local, reuse},
        origin_flags,
        prebuilt::compile_clock_object,
        uniform_archive, EmbeddedSwift,
    },
    reject_if, root, run_swift, sdk_tool, strings,
};
use exact_diag::{ids, Diagnostic, Range};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Swift files linked into every app, development host and signed window exercise.
pub const HOST_SOURCES: &[&str] = &[
    "App.swift",
    "Snapshot.swift",
    "../../../apple/scene/SceneReads.swift",
    "../../../apple/swift/FittingWidth.swift",
    "SessionView.swift",
    "Applier.swift",
    "Placement.swift",
    "ViewRecycling.swift",
    "Text.swift",
    "IdentifiedView.swift",
    "AccessibilityRoles.swift",
    "Borders.swift",
    "Controls.swift",
    "Input.swift",
    "WindowHit.swift",
];

/// Compile `app_dir/app.contract`, returning either an ordinary plan or a local-first Origin
/// collection envelope (`apps/notes/fixtures/local`, `LLP 1172.026.006`).
pub fn compile_app_or_origin(app_dir: &Path) -> Result<(Plan, Vec<u8>, Option<Vec<u8>>), String> {
    let (plan, _, envelope, _) =
        compile_mapped_app(None, app_dir, None).map_err(|e| e.to_string())?;
    let bytes = plan.encode();
    Ok((plan, bytes, envelope))
}

fn compile_mapped_app(
    preview: Option<&str>,
    app_dir: &Path,
    inputs: Option<&mut Vec<PathBuf>>,
) -> Result<(Plan, contract::SourceMap, Option<Vec<u8>>, Option<Account>), BuildError> {
    let entry = app_dir.join("app.contract");
    reject_if!(!entry.is_file() => BuildError::Admission(format!(
        "missing {}; run `exact build macos` in a Contract app directory",
        entry.display()
    )));
    let mut session = contract::CompileSession::new();
    let compile = |session: &mut contract::CompileSession| match preview {
        Some(name) => session.compile_dev_preview(&entry, "macos", name),
        None => session.compile_path_ported_for_target(&entry, "macos"),
    };
    let result = if let Some(inputs) = inputs {
        let (result, paths) = session.observe_source_paths(compile);
        inputs.extend(paths);
        result
    } else {
        compile(&mut session)
    };
    match result.map_err(|errors| {
        let findings = errors
            .into_iter()
            .map(|e| {
                if let Some(finding) = e.module_finding() {
                    return finding;
                }
                let mut finding = Diagnostic::new(ids::CHECK_FINDING, e.to_string());
                finding.range = e.file.as_deref().and_then(|file| {
                    let name = file.strip_prefix(app_dir).ok()?;
                    let text = fs::read_to_string(file).ok()?;
                    let (start, end) = contract::edits::span_byte_range(&text, e.span)?;
                    Some(Range::in_text(name.to_string_lossy(), &text, start, end))
                });
                finding
            })
            .collect();
        BuildError::Source(findings)
    })? {
        contract::PortCompiled::Ordinary(mut plan, map) => {
            crate::admit::select_scroll_views(&mut plan, &map);
            Ok((plan, map, None, None))
        }
        contract::PortCompiled::Collection(coll) => {
            let account = crate::admit::collection_product(&coll);
            let plan = coll.plan.into_plan();
            match account {
                Ok(account) => Ok((plan, coll.map, Some(coll.envelope), account)),
                Err(message) => {
                    let refusal = crate::admit::keyed("host.macos.collection", message);
                    Err(presentation(plan, coll.map, vec![refusal]))
                }
            }
        }
    }
}

/// Compile `app_dir/app.contract` (resolving sibling `.forma` / `.contract` files via `contract`).
pub fn compile_app_plan(app_dir: &Path) -> Result<(Plan, Vec<u8>), String> {
    let (plan, bytes, _) = compile_app_or_origin(app_dir)?;
    Ok((plan, bytes))
}

// Keep the operation in errors from the shared Apple tool, including its full diagnostic.
macro_rules! apple_tool {
    ($action:literal => $call:expr) => {
        $call.map_err(|e| format!("{}: {e}", $action))?
    };
}

#[path = "build_dev.rs"]
mod dev;
use dev::preview_links;
pub use dev::{
    build_dev_generation_observing, build_dev_launch, build_dev_selection, build_or_stamp_dev_host,
    build_or_stamp_dev_host_generation, dev_host_cache_key, preview_recipe_args, Preview,
};

pub(super) fn resolve(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|e| format!("resolve {}: {e}", path.display()))
}

/// Where an app's build goes when nobody names a folder, beside its compilers' caches.
///
/// A variant is written beside it and compiles in the same place.
const DEFAULT_OUT: &str = ".exact/build/macos";

// Clang records module paths in its cache. An alias of the same directory
// can otherwise import a module twice when rebuilding the bridging header.
fn compiler_work_dir(output: &Path) -> Result<PathBuf, String> {
    let work = output.join("work");
    fs::create_dir_all(&work).map_err(|e| format!("create {}: {e}", work.display()))?;
    let path = resolve(&work)?;
    reject_if!(path.to_str().is_none() =>
        "choose a build directory with a UTF-8 path");
    Ok(path)
}

fn compile_clock(
    work_dir: &Path,
    minimum_os: &str,
    reuse_host: bool,
) -> Result<(String, String, PathBuf), String> {
    let sdk = apple_tool!("locate macOS SDK" =>
        sdk_tool("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])));
    let swift_triple = swift_target_triple(minimum_os);
    let clock_o = apple_tool!("compile macOS Clock.c" =>
        compile_clock_object("macosx", &swift_triple, &sdk, work_dir, reuse_host));
    Ok((sdk, swift_triple, clock_o))
}

fn path_args(paths: impl IntoIterator<Item = PathBuf>) -> impl Iterator<Item = String> {
    paths.into_iter().map(|p| p.display().to_string())
}

fn code_of<'a>(
    app: &'a Path,
    config: &'a MacosAppConfig,
    manifest: &'a serde_json::Value,
    plan: Option<&'a exact_plan::Plan>,
    out: &Path,
) -> Result<Option<app_code::Build<'a>>, String> {
    if !config.app_code {
        return Ok(None);
    }
    let work = out.join("app-code");
    // Cargo runs in another folder.
    let work = fs::create_dir_all(&work).and_then(|()| work.canonicalize());
    let work = work.map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Some(app_code::Build {
        app,
        manifest,
        work,
        target: macos_target_triple(),
        minimum: &config.minimum_os,
        plan,
    }))
}

pub(crate) fn bundle_app_code(
    code: Option<app_code::Build<'_>>,
    bundle: &Path,
    inputs: Option<&mut Vec<PathBuf>>,
) -> Result<(), String> {
    let Some(code) = code else {
        return Ok(());
    };
    let files = code.bundle(bundle)?;
    if let Some(inputs) = inputs {
        inputs.extend(files);
    }
    Ok(())
}
fn stage_mcp_relay(
    config: &MacosAppConfig,
    driver: &[String],
    contents: &Path,
    work: &Path,
    release: bool,
) -> Result<Option<PathBuf>, String> {
    if !config.mcp_relay {
        return Ok(None);
    }
    let helper = contents.join(package::MCP_RELAY);
    fs::create_dir(helper.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut args = driver.to_vec();
    args.extend(strings(&["-swift-version", "5", "-Osize"]));
    if release {
        args.push("-g".into());
    }
    args.extend(path_args([root().join("host/macos/swift/McpRelay.swift")]));
    args.push("-o".into());
    args.push(helper.display().to_string());
    apple_tool!("compile macOS MCP relay" => run_swift(&args, work));
    Ok(Some(helper))
}

#[path = "swift_inputs.rs"]
mod swift_inputs;
use swift_inputs::{frameworks, host_sources, swift_imports};

#[path = "swift_job.rs"]
mod swift_job;
use swift_job::{development_flags, swift_driver, swift_job_flags, write_host_headers};

/// Select the AppKit presenters for a host that links a native session.
/// Use this target's scene headers. UIKit can omit tables that AppKit reads.
pub fn embedded_swift(app: &Path, plan: &Plan, out: &Path) -> Result<EmbeddedSwift, String> {
    embedded_swift_mapped(app, plan, None, out)
}

/// Supply the app's source map to validate file drag grants.
pub fn embedded_swift_mapped(
    app: &Path,
    plan: &Plan,
    map: Option<&contract::SourceMap>,
    out: &Path,
) -> Result<EmbeddedSwift, String> {
    reject_if!(exact_core_plan::native_tables::root_before_unload(plan) != Ok(false)
        || exact_core_plan::calls_command(plan, "cancelClose") =>
        "Remove beforeunload and cancelClose() from the embedded session. They require a standalone app.");
    EmbeddedSwift::check_inputs(app, plan)?;
    if let Some((_, message)) = delivery::check_mac(plan, app, false) {
        return Err(message);
    }
    let config = MacosAppConfig::load(app)?;
    reject_if!(config.picture_cache.is_some() =>
        "Remove host.macos.pictureCache or build a standalone app. An embedded session supplies its own transport.");
    config.validate_workspace(plan)?;
    reject_if!(config.workspace.as_ref().is_some_and(|w| w.save_button.is_some()) =>
        "An embedded session owns its app calls. Remove host.macos.workspace.saveButton or build a standalone app so the Mac can track the save.");
    reject_if!(config.worker_engine || config.store || !config.store_sources.is_empty() =>
        "Set host.macos.workerEngine to false and remove host.macos.store when the app owns its session.");
    let selected =
        crate::select::select_host(plan, &config, true, crate::select::Session::Embedded);
    reject_if!(selected.tier2 => "An embedded session needs the native text scene.");
    exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
        .admit_appkit(plan)?
        .require_supported()?;
    if app.join("app.ts").is_file() {
        if exact_core_plan::has_app_sources(plan) {
            let widgets = exact_apple_tool::mac_widgets::select(app, plan)?;
            crate::calls::compile_mapped(
                plan,
                app,
                map,
                &config,
                crate::select::Session::Embedded,
                true,
                widgets.as_ref(),
            )
            .map_err(|e| e.message)?;
        }
    } else if app.join("app.ibc").is_file() {
        EmbeddedSwift::read_bytecode(&app.join("app.ibc"), plan)?;
    }
    let documents = crate::reader::documents(plan, app, false)?;
    let mut resources = EmbeddedSwift::bundle_resources(plan, map, documents)?;
    if exact_apple_stamp::vectors::needed(plan) {
        resources.insert(
            "vectors.bin".into(),
            exact_apple_stamp::vectors::bake_appkit(plan).map_err(|e| e.to_string())?,
        );
    }
    EmbeddedSwift::generate(out, |out| {
        let mut sources = host_sources(&selected, out, false);
        sources.extend(crate::launch::sources(app, &config.launch)?);

        let delegate = sources
            .iter_mut()
            .find(|path| path.ends_with("App.swift"))
            .ok_or("missing AppKit delegate")?;
        *delegate = exact_apple_tool::build::embedded_delegate(delegate, out)?;
        write_host_headers(out, &selected, emit_links(&selected), false)?;
        Ok(EmbeddedSwift {
            resources,
            sources,
            rustflags: selected.archive_plan.embedded_rustflags(),
            defines: crate::select::swift_conditions(&selected)
                .map(str::to_owned)
                .collect(),
        })
    })
}

#[cfg(all(test, unix))]
#[path = "account_tests.rs"]
mod account_tests;
#[cfg(test)]
#[path = "dev_host_tests.rs"]
mod dev_host_tests;
#[cfg(all(test, unix))]
#[path = "embedded_tests.rs"]
mod embedded_tests;
#[cfg(all(test, unix))]
#[path = "build_store_tests.rs"]
mod store_tests;
#[cfg(all(test, unix))]
#[path = "build_tests.rs"]
mod tests;

/// Build an atomic native macOS `.app` bundle for the Contract app at `app_dir`.
pub fn build_app(app_dir: &Path, options: &MacosBuildOptions) -> Result<MacosProduct, String> {
    build_artifacts(app_dir, options, &ReleaseOptions::default())
        .map(|(product, _)| product)
        .map_err(|e| e.to_string())
}

include!("presentation.rs");

pub(super) const HELPER_SIGNING: &str = "host.macos.resources with a helper requires exact build macos --release --profile direct without --unsigned";

fn compile_presented_app(
    app_dir: &Path,
    inputs: Option<&mut Vec<PathBuf>>,
    release: bool,
) -> Result<PresentedApp, BuildError> {
    compile_presentation(app_dir, inputs, release, None)
}

fn compile_presentation(
    app_dir: &Path,
    inputs: Option<&mut Vec<PathBuf>>,
    release: bool,
    preview: Option<&str>,
) -> Result<PresentedApp, BuildError> {
    let resources = crate::resources::plan(app_dir, release).map_err(BuildError::Admission)?;
    let mut inputs = inputs;
    let (plan, map, envelope, account) =
        compile_mapped_app(preview, app_dir, inputs.as_deref_mut())?;
    let manifest = contract::Manifest::read(app_dir)?;
    if preview.is_some() {
        let actor = manifest.data_actor();
        if !actor.is_empty() {
            let (full, sites, origin, full_account) = compile_mapped_app(None, app_dir, inputs)?;
            let config = MacosAppConfig::load_mapped(app_dir, Some(&sites))?;
            let provider = crate::calls::compile_mapped(
                &full,
                app_dir,
                Some(&sites),
                &config,
                crate::select::Session::product(origin.is_some(), full_account.is_some()),
                release,
                None,
            )?;
            exact_apple_tool::build::actor::check_sample(
                "macos",
                &plan,
                &actor,
                &app_code::sources(app_dir, exact_apple_tool::build::app_code::Host::Macos)?,
                provider.ibc.as_deref(),
            )
            .map_err(BuildError::Admission)?;
        }
    }
    if let Some((full, sites)) = map.unpruned() {
        crate::admit::check_build_plan(
            full,
            app_dir,
            sites,
            envelope.is_some(),
            account.is_some(),
            release,
        )
        .map_err(|errors| presentation(full.clone(), sites.clone(), errors))?;
    }
    let (refusals, _) = crate::admit::plan_refusals(
        &plan,
        app_dir,
        Some(&map),
        envelope.is_some(),
        account.is_some(),
        release,
    );
    reject_if!(!refusals.is_empty() => presentation(plan, map, refusals));
    let used = manifest.check_assets(app_dir, "macos", &plan);
    used.map_err(BuildError::Admission)?;
    let packages =
        local::macos_mapped(&plan, app_dir, Some(&map)).map_err(BuildError::Admission)?;
    crate::admit::check_widget_account(&packages, account.is_some())
        .map_err(BuildError::Admission)?;
    let (plan_bytes, plan_digest) = crate::bundle_plan::encode(&plan, envelope.as_deref());
    Ok(PresentedApp {
        packages,
        map,
        resources,
        plan_bytes,
        plan_digest,
        plan,
        origin_envelope: envelope,
        account,
    })
}

impl From<crate::MacosAdmissionRefusal> for BuildError {
    fn from(refusal: crate::MacosAdmissionRefusal) -> Self {
        let mut finding = Diagnostic::new(ids::CHECK_FINDING, refusal.message);
        finding.range = refusal.range;
        finding.actual = refusal.key;
        Self::Source(vec![finding])
    }
}

impl From<String> for BuildError {
    fn from(message: String) -> Self {
        Self::Tool(message)
    }
}

pub(super) fn mapped_manifest(
    dir: &Path,
    map: Option<&contract::SourceMap>,
) -> Result<contract::Manifest, String> {
    match map.and_then(|m| m.admitted_manifest()) {
        Some((manifest, _)) => Ok(manifest.clone()),
        None => contract::Manifest::read(dir),
    }
}

/// The manifest and its event streams, as this kind of product can use them.
fn admit_manifest(
    manifest: contract::Manifest,
    plan: &Plan,
    standalone: bool,
    account: bool,
    use_pack: bool,
    release: bool,
) -> Result<(contract::Manifest, String), String> {
    manifest.admit_data_actor(!use_pack, true)?;
    let streams =
        exact_apple_tool::build::streams::rows(&manifest, plan, standalone, account, !release)?;
    Ok((manifest, streams))
}

/// Compile and check all requested products in one private generation.
pub fn build_artifacts(
    app_dir: &Path,
    options: &MacosBuildOptions,
    release: &ReleaseOptions<'_>,
) -> Result<(MacosProduct, Option<MacosPackage>), BuildError> {
    build_with_notary_defaults(app_dir, options.clone(), &mut release.clone(), Ok(None))
}

/// Resolve environment credentials after admission, recording only the credentials actually used.
pub fn build_with_notary_defaults(
    app_dir: &Path,
    options: MacosBuildOptions,
    release: &mut ReleaseOptions<'_>,
    defaults: Result<Option<package::Notary>, &'static str>,
) -> Result<(MacosProduct, Option<MacosPackage>), BuildError> {
    reject_if!(!options.release && (release.dmg || release.notary.is_some()) =>
        "packaging requires a macOS release");
    signing::check_inputs(&options, release)?;
    reject_if!(!cfg!(target_os = "macos") =>
        "building a native macOS .app requires macOS with the Xcode macOS SDK");
    let app_dir = resolve(app_dir)?;
    let config = configured(&app_dir, &options)?;
    let use_pack = release.host_pack.is_some() || release.export_host_pack;
    plan::admit_helpers(&app_dir, &options, use_pack)?;
    let compiled = compile_presented_app(&app_dir, None, options.release)?;
    plan::check_signing(&options, &compiled.packages, compiled.account.is_some())?;
    build_compiled(
        &app_dir,
        config,
        &options,
        compiled,
        release,
        Product::App(defaults),
        None,
        None,
    )
}

/// Compare the generated parser arms with the shipped plan. An update that
/// needs only the general length reader can use the bootstrap alone.
fn check_update_styles(
    installed: &std::collections::BTreeSet<String>,
    bootstrap: &Path,
    plan: &Plan,
) -> Result<(), String> {
    use exact_core_plan::AdmissionSite;

    let (links, host) = contract::target_links("macos", plan);
    links.admit_update::<true, { u32::MAX }>(host, plan)?;
    let lengths = installed.contains("host.macos.v1.core.any_expression");
    let mut required = std::collections::BTreeMap::new();
    exact_core_link::each_appkit_style(plan, lengths, &mut |id, key| {
        required.entry(key.to_owned()).or_insert(id);
    })?;
    if required.is_empty() {
        return Ok(());
    }
    let name = delivery::mac_plan_name(installed);
    let own = fs::read(bootstrap.with_file_name(name)).map_err(|e| {
        format!("Cannot check Mac styles ({e}). Supply the shipped .app or keep {name} beside delivery.json.")
    })?;
    if !installed.contains(&delivery::mac_plan_binding(name, &own)) {
        return Err(format!(
            "Use {name} and delivery.json from the same shipped Mac app."
        ));
    }
    let shipped = if name == "origin.plan" {
        use exact_plan::collection::{Admission, CollectionPlan};
        CollectionPlan::decode(&own, Admission::Open)
            .map_err(|e| e.to_string())?
            .into_plan()
    } else {
        crate::bundle_plan::decode(&own)?
    };
    exact_core_link::each_appkit_style(&shipped, false, &mut |_, key| {
        required.remove(key);
    })?;
    if let Some(id) = required.values().min() {
        let location = AdmissionSite::Binding(*id)
            .style_location(plan)
            .unwrap_or_else(|| format!("binding {}", id.0));
        return Err(format!("The installed Mac app cannot read {location}. Keep the shipped value or ship a new executable."));
    }
    Ok(())
}

/// A push needs the release's resources, even for an app with a signed helper or App Group.
/// Keep the unsigned bundle private and discard it after reading the update.
pub fn update_candidate(
    app: &Path,
    bootstrap: &Path,
    installed: &std::collections::BTreeSet<String>,
) -> Result<(tempfile::TempDir, PathBuf), BuildError> {
    reject_if!(!cfg!(target_os = "macos") =>
        "build the update on macOS with the Xcode macOS SDK");
    let app = resolve(app)?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let options = MacosBuildOptions {
        release: true,
        unsigned: true,
        out_dir: Some(temp.path().to_owned()),
        ..Default::default()
    };
    let config = configured(&app, &options)?;
    let compiled = compile_presented_app(&app, None, true)?;
    check_update_styles(installed, bootstrap, &compiled.plan)?;
    let mut release = ReleaseOptions {
        shares_caches: true,
        ..Default::default()
    };
    let (product, _) = build_compiled(
        &app,
        config,
        &options,
        compiled,
        &mut release,
        Product::Update,
        None,
        None,
    )?;
    Ok((temp, product.bundle.join("Contents/Resources")))
}

enum Product {
    App(Result<Option<package::Notary>, &'static str>),
    Development(Option<u64>),
    Update,
}

fn select_session(
    app: &PresentedApp,
    config: &mut MacosAppConfig,
    release: bool,
    dir: &Path,
    manifest: &serde_json::Value,
) -> Result<SelectedPlan, String> {
    let services = config
        .app_code
        .then(|| app_code::services_for_plan(dir, manifest, &app.plan, macos_target_triple()))
        .transpose()?
        .unwrap_or_default();
    // The display callback and refresh handler both enter Session directly.
    // A list worker owns a different session type on its engine thread.
    if services.streams || services.refresh {
        config.worker_engine = false;
    }
    let mut selected = app.select(config, release);
    selected.archive_plan.app_services = services;
    Ok(selected)
}

pub(crate) fn finish_session(selected: &mut SelectedPlan, worlds: bool, updates: bool) {
    selected.archive_plan.mac_updates = updates;
    // An update can start reading the version or build number of the installed app.
    selected.archive_plan.bundle_version |= updates && selected.origin;
    selected.worlds = worlds;
    selected.archive_plan.worlds = worlds;
    selected.no_std = selected.archive_plan.uses_no_std();
    selected.styled_measure = !selected.no_std;
    // A world supplies its own links. A signed update can replace the label.
    selected.archive_plan.text_root &= selected.no_std && !updates;
}

fn build_compiled(
    app_dir: &Path,
    mut config: MacosAppConfig,
    options: &MacosBuildOptions,
    compiled: PresentedApp,
    release: &mut ReleaseOptions<'_>,
    product: Product,
    mut decision: Option<(&Path, serde_json::Value)>,
    mut inputs: Option<&mut Vec<PathBuf>>,
) -> Result<(MacosProduct, Option<MacosPackage>), BuildError> {
    let mut compiled = compiled;
    let plan = &compiled.plan;
    let declared_helper = compiled.resources.helper();
    let origin = compiled.origin_envelope.as_deref();
    let documents =
        crate::reader::documents(plan, app_dir, origin.is_some()).map_err(BuildError::Admission)?;
    #[cfg(target_os = "macos")]
    if !options.release {
        compiled
            .packages
            .prepare_editor(app_dir, local::Target::Macos)?;
    }
    let use_pack = release.host_pack.is_some() || release.export_host_pack;
    let standalone = !use_pack && origin.is_none();
    let admitted = config.workspace_columns(plan);
    if let Err(refusal) =
        admitted.and_then(|_| config.admit_document(plan, origin.is_some(), use_pack))
    {
        return Err(presentation(compiled.plan, compiled.map, vec![refusal]));
    }
    let launch_sources = crate::launch::sources(app_dir, &config.launch)?;
    let (manifest, streams) = admit_manifest(
        mapped_manifest(app_dir, Some(&compiled.map))?,
        plan,
        standalone,
        !use_pack && compiled.account.is_some(),
        use_pack,
        options.release,
    )?;
    local::check_apple_client(plan, &manifest.json, &config.bundle_id)
        .map_err(BuildError::Admission)?;
    let widget_group = widgets::group(&manifest, &compiled.packages, &config.bundle_id);
    let groups = plan::app_groups(&manifest, widget_group.as_deref());
    let is_update = matches!(product, Product::Update);
    let dev_host = matches!(product, Product::Development(_));
    if !is_update {
        plan::check_groups(
            &groups,
            widget_group.as_deref(),
            options,
            &compiled.packages,
        )?;
    }
    let crate::calls::Provider {
        ibc,
        queries,
        uses_app_code,
    } = crate::calls::compile_mapped(
        plan,
        app_dir,
        Some(&compiled.map),
        &config,
        crate::select::Session::product(origin.is_some(), compiled.account.is_some()),
        options.release,
        compiled.packages.declared_widgets(),
    )?;
    config.app_code &= uses_app_code;
    if plan::app_store(options) {
        plan::store_category(&mut config, &manifest)
            .map_err(|reason| BuildError::Admission(reason.into()))?;
        plan::sandbox(
            &mut compiled.packages,
            plan,
            &config,
            &manifest,
            ibc.as_deref(),
            compiled.account.is_some() || !streams.is_empty(),
        );
    }
    // Only a release that takes signed updates pays for them.
    config.any_expression = manifest.updates_use_any_expression("macos")?
        && options.release
        && contract::delivery_file(app_dir).is_file();
    let mut selected = select_session(
        &compiled,
        &mut config,
        options.release,
        app_dir,
        &manifest.json,
    )?;
    let live = queries.is_some();
    if live {
        reject_if!(use_pack => BuildError::Admission(exact_apple_tool::build::queries::MAC_STANDALONE.into()));
        selected.archive_plan.ibex_carrier = false;
        selected.archive_plan.queries = queries;
    }
    if config.app_code {
        reject_if!(use_pack => BuildError::Admission(app_code::standalone(app_code::file_name_in(app_dir))));
        selected.archive_plan.ibex_carrier &= ibc.is_some();
        selected.archive_plan.app_direct = exact_apple_tool::build::app_direct(ibc.as_deref());
    }
    compiled
        .packages
        .select_mac_streams(&mut selected.archive_plan);
    let packages = &compiled.packages;
    selected.archive_plan.quick = !options.release && !release.export_host_pack;
    selected.archive_plan.app_http = (compiled.account.is_none()
        && exact_apple_tool::build::app_http(ibc.as_deref()))
        || (config.app_code && app_code::sends(&manifest.json));
    selected.archive_plan.app_upload = exact_apple_tool::build::app_upload(ibc.as_deref());
    selected.archive_plan.app_download = exact_apple_tool::build::app_download(ibc.as_deref());
    selected.archive_plan.app_secrets = exact_apple_tool::build::app_secrets(ibc.as_deref());
    selected.archive_plan.data_actor = manifest.data_actor();
    selected.archive_plan.app_socket =
        exact_apple_tool::build::app_socket(ibc.as_deref(), &selected.archive_plan.data_actor);
    selected.archive_plan.event_streams = streams;
    if config.store {
        selected.archive_plan.mac_store = Some(app_dir.join("store.rs"));
        selected.archive_plan.mac_store_package =
            crate::calls::store_package(app_dir, &config, use_pack)?;
    }
    let standalone = !selected.origin && selected.captured.is_some();
    crate::admit::check_list_strip(plan, standalone).map_err(|r| r.message)?;
    let mut out_dir = options
        .out_dir
        .clone()
        .unwrap_or_else(|| app_dir.join(contract::for_variant(DEFAULT_OUT)));
    compiled.resources.check_output(&out_dir)?;
    // Keep build caches outside the disposable generation.
    let (mut output, mut work_dir, _lock) = publish::locked_work(out_dir.clone())?;
    let generation = match product {
        Product::Development(id) => id,
        _ => None,
    };
    if let Some(id) = generation {
        out_dir = out_dir.join(format!("app-gen-{id}"));
        fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    }

    // A build that is stopped leaves its stage. In `work`, nobody takes it for the product.
    let stage = package::private_stage(&work_dir, ".mac-build-")?;
    // `exact build` compiles an app in one place, whatever folder it writes the product to.
    let caches = app_dir.join(DEFAULT_OUT);
    let mut _caches_lock = None;
    if release.shares_caches && compiler_work_dir(&caches).is_ok_and(|work| work != work_dir) {
        let (root, work, lock) = publish::locked_work(caches)?;
        (output, work_dir, _caches_lock) = (root, work, Some(lock));
    }
    let stage_root = stage.path();
    let exec_name = config.executable_name();
    let stage_bundle = stage_root.join(format!("{exec_name}.app"));
    let published = |file: &Path| out_dir.join(file.file_name().unwrap());
    // `exact dev macos` signs for this Mac, without the entitlements that need a profile.
    let external = options.unsigned && (packages.needs_profile() || plan::provisioned(&groups));
    let entitlements = if external {
        // Refuse before compiling native code. Publication checks again in case of a later edit.
        let file = publish::signing_input(&stage_bundle);
        publish::check_signing_input(published(&file), true)?;
        file
    } else if !options.provisioning_profiles.is_empty() {
        stage_root.join("SignedEntitlements.plist")
    } else {
        work_dir.join("ModuleEntitlements.plist")
    };
    let contents_dir = stage_bundle.join("Contents");
    let signed = !options.unsigned;
    let identity = package::identity(options.signing_identity.as_deref());
    let hardened_runtime = signed && identity.is_some();
    let capture = plan::app_store(options)
        || !config.swift_entitlements.is_empty()
        || hardened_runtime
            && (!options.provisioning_profiles.is_empty()
                || !packages.entitlements.is_empty()
                || !groups.is_empty());
    if capture || external {
        fs::write(
            &entitlements,
            crate::plist::module_entitlements_with_extra(
                packages,
                &config.bundle_id,
                !options.release,
                &groups,
                &config.swift_entitlements,
            ),
        )
        .map_err(|e| e.to_string())?;
    }
    let widget = widgets::entitlements(
        packages,
        &contents_dir,
        &config,
        &groups,
        widget_group.as_deref(),
        stage_root,
        options,
    )?;
    let mut signer = MacSigner::prepare(
        options,
        &config.bundle_id,
        &entitlements,
        &contents_dir,
        widget
            .as_deref()
            .filter(|_| options.provisioning_profiles.len() == 2),
        exact_apple_tool::sign::development_driver,
    )?;
    if let Product::App(defaults) = product {
        signing::resolve_notary(&mut signer, options, release, defaults)?;
    }
    let mut delivery_header = String::new();
    let mut delivery_sources = Vec::new();
    let delivery_json = plan::admit_updates(
        app_dir,
        (&mut delivery_header, &mut delivery_sources),
        packages,
        selected.origin,
        use_pack,
        draws_with_gpu(&manifest, plan),
    )
    .map_err(BuildError::Admission)?;
    let pack_dir = stage_root.join(prebuilt::DIRECTORY);
    let mut given = exact_apple_tool::build::given_to_surfaces(plan, &compiled.map);
    let world_archive = if selected.origin {
        None
    } else {
        given.read_shaders(plan, app_dir, standalone)?;
        let world = apple_tool!("build macOS Metal world archive" =>
        build_world(
            app_dir, &given, macos_target_triple(), &work_dir,
            options.release, packages, config.app_code,
        ));
        if let Some((archive, rows)) = world {
            if let Some(folders) =
                exact_apple_tool::build::capture_folders(plan, &manifest.json, &rows)?
            {
                selected.world_selector += &exact_apple_tool::build::capture_links(&folders, true);
            }
            selected.archive_plan.world_models =
                exact_apple_tool::build::check_model_calls(app_dir, plan, &rows, "macos")?;
            selected.surfaces = exact_apple_tool::build::has_drawer(&rows);
            selected.world_selector += &exact_apple_tool::build::drawn_selector(&rows);
            Some(archive)
        } else {
            None
        }
    };
    finish_session(
        &mut selected,
        world_archive.is_some(),
        delivery_json.is_some(),
    );
    let ordinary_core = !selected.origin && !selected.worlds && delivery_json.is_none();
    if !ordinary_core
        || use_pack
        || generation.is_some()
        || !selected.archive_plan.event_streams.is_empty()
    {
        selected.worker_engine = false;
        selected.archive_plan.mac_split_resize = false;
        selected.archive_plan.worker_haptics = false;
    }
    // Origin, stores, worlds and signed updates can supply app-specific host inputs.
    let local_dev = !options.release
        && selected.picture_cache.is_none()
        && packages.declared_widgets().is_none()
        && ordinary_core
        && manifest.data_actor().is_empty()
        && selected.archive_plan.event_streams.is_empty();
    let reuse_host = local_dev
        && !live
        && !config.store
        && launch_sources.is_empty()
        && packages.can_reuse_host();
    // An edit to the plan leaves the archive and Swift of such a host as they are.
    let mut own = selected.clone();
    let dynamic = local_dev && !live && !use_pack && selected.widen(&config);
    let share = local_dev
        && !use_pack
        && packages.shares_compiler_work()
        && (dynamic || (config.store && !packages.selected()));
    let framed = dynamic || compiled.framed();
    let ibex = dynamic || (compiled.account.is_none() && ibc.is_some());
    let (mut links_h, mut links_swift) =
        crate::links::emit_with_updates(&selected, delivery_json.is_some(), ibex, framed);
    if compiled.map.preview_launch().is_some() {
        preview_links(&mut links_swift, &selected);
    }
    if delivery_json.is_some() && selected.origin && ibex {
        links_swift += &app_code::delivery_sources(
            selected.archive_plan.app_code,
            app_dir,
            app_code::Host::Macos,
        )?;
    }
    links_h.push_str(&delivery_header);
    widgets::app_links(packages, widget_group.as_deref(), &mut links_swift);

    let (mut layers, mut links_source, mut _template) = (None, None, None);
    let origin_archive = if let Some(envelope) = origin {
        let (archive, header, swift) = apple_tool!("build macOS Origin staticlib" =>
            build_origin(&work_dir, envelope, selected.clock, &selected.archive_plan));
        links_h.push_str(&header);
        links_swift.push_str("\n// Origin link registry\n");
        links_swift.push_str(&swift.replace("import AppKit\n", ""));
        Some(archive)
    } else {
        // A refusal depends on what the app uses, not on what a widened host has.
        let used = if dynamic { &mut own } else { &mut selected };
        match used.core_links(plan) {
            Ok(links) => links_source = (!dynamic).then_some(links),
            Err(refusal) => return Err(presentation(compiled.plan, compiled.map, vec![refusal])),
        }
        let fixed_ibc = ibc.as_deref().filter(|_| options.release && !use_pack);
        if let Some(links) = &mut links_source {
            exact_apple_tool::build::select_code(links, delivery_json.is_some(), fixed_ibc);
        }
        if share {
            let recipe = prebuilt::recipe_args(&selected, links_source.as_deref())?;
            let key = recipe.join(" ") + &config.minimum_os;
            layers = publish::native_workspace(&root(), &output, &key);
            // Use the archive that the shared host has compiled, and hold it until the app is linked.
            let host = select::dynamic_dev_selection(&config.minimum_os);
            if let Some(shared) = &mut layers {
                if dynamic && recipe == prebuilt::recipe_args(&host, None)? {
                    let (_, work, lock) = publish::template_workspace(&root(), &output)?;
                    (shared.core, _template) = (work, Some(lock));
                }
            }
        }
        if layers.is_some() {
            if let Some(package) = &mut selected.archive_plan.mac_store_package {
                package.local_target(&work_dir);
            }
        }
        None
    };

    let local_work = work_dir;
    let (work_dir, cache, core) = match &layers {
        Some(shared) => (&shared.imports, &shared.cache, &shared.core),
        None => (&local_work, &local_work, &local_work),
    };
    if let Some((_, report)) = &mut decision {
        report["native_cache"] = match &layers {
            Some(shared) => serde_json::json!({
                "scope": "shared", "core_slot": shared.core.file_name().and_then(|s| s.to_str()),
            }),
            None => serde_json::json!({"scope": "local"}),
        };
    }

    // 2. Write matching Scene.h / Scene.swift, Links.h / Links.swift, and Bridge.h.
    let ws = root();
    let update = delivery_json.as_ref().map(|_| {
        delivery::target_archive(
            &selected.archive_plan,
            ibex,
            selected.vectors || selected.template_icons,
        )
    });
    let update_archive = apple_tool!("build Mac update archive" => update.transpose());
    write_host_headers(work_dir, &selected, (links_h, links_swift), false)?;

    // 3. Compile Clock.c and link the Swift AppKit presenter against the single Rust archive.
    let (sdk, swift_triple, clock_o) = compile_clock(work_dir, &config.minimum_os, reuse_host)?;

    let macos_dir = contents_dir.join("MacOS");
    let resources_dir = contents_dir.join("Resources");
    fs::create_dir_all(&macos_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&resources_dir).map_err(|e| e.to_string())?;

    let stage_exec = macos_dir.join(&exec_name);
    if selected.webview {
        crate::reader::bundle(&documents, &resources_dir)?;
    }
    let mut swift_sources = host_sources(
        &selected,
        work_dir,
        selected.account.is_none() && (ibex || config.store || live || config.app_code),
    );
    if selected.account.is_some()
        && !selected.archive_plan.data_actor.is_empty()
        && exact_apple_tool::build::app_http(ibc.as_deref())
    {
        swift_sources.push(ws.join("apple/account-origin/swift/ActorHTTP.swift"));
    }
    swift_sources.extend(launch_sources);
    swift_sources.extend(delivery_sources);
    let driver = swift_driver(&swift_triple, &sdk);
    let code = code_of(app_dir, &config, &manifest.json, Some(plan), &local_work)?;
    widgets::embed(
        packages,
        &contents_dir,
        &config,
        widget_group.as_deref(),
        &sdk,
        (work_dir, stage_root),
        options,
        code.as_ref(),
    )?;
    if widget_group.is_some() {
        swift_sources.push(ws.join("apple/widgets/Values.swift"));
    }
    let helper = stage_mcp_relay(&config, &driver, &contents_dir, work_dir, options.release)?;
    let binary =
        compiled
            .resources
            .stage_binary(&local_work, &selected.archive_plan, &contents_dir)?;
    let help = apple_tool!("query macOS Swift compiler" =>
        sdk_tool("xcrun", &strings(&["--sdk", "macosx", "swiftc", "-help-hidden"])));
    let mut clipboard_args = Vec::new();
    let mut clipboard_links = Vec::new();
    if selected.archive_plan.clipboard_writer {
        apple_tool!("compile macOS clipboard adapter" =>
            clipboard::attach(work_dir, &sdk, &swift_triple, work_dir,
                &mut clipboard_args, reuse_host.then_some(&mut clipboard_links)));
        swift_sources.push(ws.join("apple/clipboard/ClipboardCommands.swift"));
    }
    let ctx = local::Build {
        out: work_dir,
        cache,
        resources: &resources_dir,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: &swift_triple,
        has_exact_modules: selected.archive_plan.clipboard_writer,
    };
    let cache_help = reuse_host.then_some(help.as_str());
    let mut attach =
        || packages.attach_swift(&ctx, &mut swift_sources, cache_help, options.release);
    let why = decision
        .as_ref()
        .and_then(|(_, report)| compatibility::first_compile(report, core));
    if let Some(why) = why {
        eprintln!("{why}");
    }
    let build = || match origin_archive {
        Some(archive) => Ok(archive),
        None => prebuilt::archive(
            core,
            stage_root,
            &selected,
            links_source.as_deref(),
            release,
        ),
    };
    let warm = layers.is_some() && compatibility::compiled(core);
    let (archive, package_links) = if warm {
        std::thread::scope(|scope| {
            let rust = scope.spawn(build);
            let swift = attach();
            let archive = rust.join().map_err(|_| "macOS archive build panicked")??;
            Ok::<_, String>((archive, swift?))
        })?
    } else {
        // The first archive takes minutes. An error in the app's Swift takes seconds.
        let swift = attach()?;
        (build()?, swift)
    };
    let uniform_archive = apple_tool!("build the uniform renderer" => selected.uniform
        .then(|| {
            let plan = &selected.archive_plan;
            let recipe = match origin {
                Some(_) => origin_flags(plan).into_iter().map(String::from).collect(),
                None => core_archive_recipe("out", plan, Some("links.rs"))?,
            };
            uniform_archive(&plan.target, &recipe, &config.minimum_os, options.release, &local_work)
        })
        .transpose());
    let mut swift_args = driver.clone();
    swift_args.extend_from_slice(&clipboard_args);
    swift_args.extend(swift_imports(work_dir));
    swift_args.extend(swift_job_flags(work_dir, options.release, &help));
    swift_args.extend(swift_defines(&selected));
    if delivery_json.is_some() && selected.archive_plan.update_refusals {
        swift_args.extend(strings(&["-D", "EXACT_UPDATE_REFUSALS"]));
    }
    if reuse_host {
        let object = apple_tool!("compile macOS Swift development host" =>
            reuse::host_object(work_dir, &swift_args, &swift_sources));
        if layers.is_some() {
            let copy = tempfile::NamedTempFile::new_in(&local_work).map_err(|e| e.to_string())?;
            fs::copy(&object, copy.path()).map_err(|e| e.to_string())?;
            copy.persist(local_work.join("ExactHost.o"))
                .map_err(|e| e.to_string())?;
        }
        swift_args = driver.clone();
        swift_args.push(object.display().to_string());
    } else {
        swift_args.extend(path_args(swift_sources));
    }
    if options.release {
        let link = apple_tool!("compile macOS Swift release object" =>
            compile_macos_release(packages, !config.launch.is_empty(), options.unsigned,
                work_dir, swift_args, &package_links));
        swift_args = driver;
        swift_args.extend(clipboard_args);
        swift_args.extend(link);
    }
    swift_args.extend(frameworks(&selected));
    swift_args.extend(strings(&["-Xlinker", "-dead_strip"]));
    for (enabled, symbol) in [
        (selected.worlds, "_exact_snapshot_admits_canvas"),
        (
            selected.origin && selected.account.is_none(),
            "_exact_apple_origin_start",
        ),
    ] {
        if enabled {
            swift_args.extend(strings(&["-Xlinker", "-u", "-Xlinker", symbol]));
        }
    }
    swift_args.extend(clipboard_links);
    swift_args.extend(package_links);
    swift_args.extend(path_args([clock_o, archive]));
    if let Some(code) = code.as_ref().filter(|_| options.release) {
        let linked = code.objects_with_assets(true)?;
        swift_args.extend(path_args(linked.objects));
        swift_args.extend(linked.link_flags);
        code.stage_assets(
            &linked.resource_bundles,
            &linked.frameworks,
            &stage_bundle,
            &swift_triple,
            &mut swift_args,
        )?;
    }
    let archives = update_archive.into_iter().chain(world_archive);
    swift_args.extend(path_args(archives.chain(uniform_archive)));
    swift_args.extend(strings(&["-o", stage_exec.to_str().unwrap()]));
    apple_tool!("compile/link macOS Swift host" =>
        link_swift_product(&mut swift_args, work_dir, &stage_exec, selected.worlds));

    let compiler_work = work_dir.clone();
    drop(layers);
    let dsym_archive = if options.release && !is_update {
        Some(symbols::archive(
            &stage_root,
            &stage_exec,
            &format!("{exec_name}-{}", &compiled.plan_digest[..12]),
            helper.as_deref(),
            binary.as_deref(),
        )?)
    } else {
        None
    };

    compiled.stage(app_dir, &contents_dir, &config)?;
    if selected.archive_plan.development
        && ((dev_host && !selected.origin) || compiled.map.requires_segments())
        && !selected.worker_engine
        && compiled.map.preview_launch().is_none()
    {
        compiled.stage_sites(&contents_dir)?;
    }
    given.omit_shader_sources(&contents_dir.join("Resources"))?;
    let vectors = match exact_apple_stamp::vectors::needed(plan) {
        true => fs::read(resources_dir.join("vectors.bin")).map_err(|e| e.to_string())?,
        false => delivery::NO_VECTORS.to_vec(),
    };
    let app_code_digest = if selected.archive_plan.app_code {
        app_code::delivery_digest(
            app_dir,
            exact_apple_tool::build::app_code::Host::Macos,
            plan,
            &manifest.json,
        )?
    } else {
        None
    };
    if let Some(bytes) = &ibc {
        fs::write(resources_dir.join("app.ibc"), bytes).map_err(|e| e.to_string())?;
    }
    let (plan_name, bytes) = match origin {
        Some(envelope) => ("origin.plan", envelope),
        None => ("plan.bin", compiled.plan_bytes.as_slice()),
    };
    let delivery_json = crate::links::updates::record_host(
        delivery_json,
        &selected,
        &resources_dir,
        (plan, bytes),
        &vectors,
        is_update,
        app_code_digest.as_deref(),
    )?;
    apple_tool!("write Mac update manifest" =>
        delivery::record(&resources_dir, delivery_json.as_deref(), plan_name,
            bytes, ibc.as_deref(), None, is_update.then_some(plan)));
    if signed {
        let child = declared_helper.map(|path| contents_dir.join(path));
        signer.sign(
            &stage_bundle,
            &config.bundle_id,
            child.as_deref(),
            capture.then_some(&entitlements),
            widget.as_deref(),
            &groups,
            |cmd, op| package::checked(cmd, op).map(|_| ()),
        )?;
    }
    if !options.release {
        bundle_app_code(code, &stage_bundle, inputs.as_deref_mut())?;
    }
    if let Some(profile) = release.notary.as_ref() {
        package::notarize(&stage_bundle, profile).map_err(BuildError::Signing)?;
    }
    let executable_bytes = fs::metadata(&stage_exec).map_err(|e| e.to_string())?.len();
    let bundle_bytes = directory_bytes(&stage_bundle).map_err(|e| e.to_string())?;
    let plist = external.then_some(entitlements.as_path());
    let mut product = MacosProduct {
        bundle: stage_bundle,
        executable: stage_exec,
        identifier: config.bundle_id,
        catalogue: selected.archive_plan.catalogue,
        piece: selected.archive_plan.piece,
        no_std: selected.no_std,
        signed,
        hardened_runtime,
        entitlements_path: plist.map(published),
        dsym_archive,
        compiler_work,
        executable_bytes,
        bundle_bytes,
        plan_digest: compiled.plan_digest,
    };
    let mut image = release
        .dmg
        .then(|| {
            package::stage_image(
                &product,
                stage_root,
                signer.identity.as_deref(),
                release.notary.as_ref(),
            )
        })
        .transpose()?;
    let dmg = image.as_ref().map(|pkg| pkg.dmg.as_path());
    let installer = release
        .installer_identity
        .map(|id| package::stage_installer(&product.bundle, id, package::checked))
        .transpose()
        .map_err(BuildError::Signing)?;
    let pack = release.export_host_pack.then_some(pack_dir.as_path());
    let outputs = [
        plist,
        product.dsym_archive.as_deref(),
        dmg,
        pack,
        installer.as_deref(),
    ];
    let mut artifacts = vec![(product.bundle.as_path(), out_dir.as_path())];
    for file in outputs.into_iter().flatten() {
        artifacts.push((file, &out_dir));
    }
    let record;
    if let Some((cache, report)) = decision {
        record = compatibility::record(stage_root, report, "dedicated", &product.plan_digest)?;
        artifacts.push((&record, cache));
    }
    publish::publish(stage, &artifacts)?;
    product.bundle = published(&product.bundle);
    product.executable = product.bundle.join("Contents/MacOS").join(exec_name);
    product.dsym_archive = product.dsym_archive.as_deref().map(published);
    if let Some(package) = &mut image {
        package.dmg = published(&package.dmg);
        package.dsym_archive.clone_from(&product.dsym_archive);
    }
    Ok((product, image))
}
