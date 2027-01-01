//! Stamp one cached host from a private copy of the app.
use super::*;
use exact_apple_stamp::classify::{self, ClassifyRequest, DevelopmentHost, Target};
use exact_core_plan::AdmissionSite;
use exact_diag::{Applicability, Diagnostic, Fix};
use publication::Output;
pub use publication::Publication;
use std::collections::BTreeSet;

#[derive(Debug)]
pub enum InteractiveHost {
    Resident,
    Modules,
    /// The checkout links the app whole, because of this refusal of the prebuilt hosts.
    Standalone(String),
}

/// Whether `exact dev ios` can link an app whole. An installed toolchain has no sources to link.
pub fn links_whole_apps() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none()
}

#[derive(Debug)]
pub struct InteractivePreview {
    pub host: InteractiveHost,
    pub uses_split: bool,
    pub reads_split: bool,
}

pub struct Resident;
impl Resident {
    /// Previews and Canvas hosts read their plan from the stamped bundle.
    pub fn live_server(preview: bool, draws: bool) -> Option<String> {
        if preview || draws {
            return None;
        }
        std::env::var("EXACT_IOS_LIVE_SERVER")
            .ok()
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
    }

    pub(crate) fn accepts_edits(plan: &exact_plan::Plan, bundle: &Path) -> bool {
        !super::has_shader(plan)
            && !publication::supports_multiple_scenes(plan)
            && !bundle.join("canvas-drawers.json").exists()
            && (!bundle.join("app.ibc").exists() || bundle.join(app_code::IOS_BUNDLED).exists())
    }

    pub fn app_sources(bytes: &[u8]) -> Result<Vec<String>> {
        crate::selection::app_sources(bytes)
    }
    pub fn check(session: &str, app: &Path) -> Result<()> {
        Self::validate(session, app)?;
        let (manifest, plan, map) = Self::source_plan(app, admit_manifest(app)?, None)?;
        app_code::check_ios(app, &plan, &manifest, false, false).map_err(Failure::check)?;
        check_swift(app, &manifest, &plan, &map, true)
    }
    pub(super) fn validate(session: &str, app: &Path) -> Result<()> {
        let valid = session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        reject_if!(session.is_empty() || session.len() > 40 || !valid =>
            "session id needs 1..40 ASCII letters, digits or hyphens".into());
        fs::metadata(app.join("app.contract"))?;
        Ok(())
    }
    pub fn preflight(session: &str, app: &Path) -> Result<Option<PathBuf>> {
        Self::validate(session, app)?;
        let (manifest, plan, map) = Self::source_plan(app, admit_manifest(app)?, None)?;
        app_code::check_ios(app, &plan, &manifest, false, false).map_err(Failure::check)?;
        check_swift(app, &manifest, &plan, &map, true)?;
        let (_, mut admission) = Self::admission(app, &manifest, &plan, &map, false)?;
        let names = exact_core_plan::app_sources(&plan);
        if names.is_empty() {
            admission.finish()?;
            return check_engine(app, &plan, &map).map(|()| None);
        }
        crate::raise_open_file_limit();
        let worker = exact_engine_carrier::built(app, &contract::root::checkout());
        if let Err(error) = &worker {
            let (id, names) = (&manifest.id, names.join(", "));
            let message =
                format!("open ios {id}: app sources {names} need a data carrier. {error}");
            admission.push(message.clone().into(), message);
        }
        admission.finish()?;
        check_engine(app, &plan, &map)?;
        Ok(worker.ok())
    }
    pub fn preflight_interactive(session: &str, app: &Path) -> Result<InteractivePreview> {
        Self::preflight_selection(session, app, None)
    }

    pub fn preflight_selection(
        session: &str,
        app: &Path,
        name: Option<&str>,
    ) -> Result<InteractivePreview> {
        Self::validate(session, app)?;
        let manifest = read_manifest(app)?;
        if name.is_none() && super::keeps_secrets(app) {
            super::check_secret_owner(&manifest).map_err(Failure::check)?;
        }
        let (manifest, plan, map) = Self::source_plan(app, manifest, name)?;
        let host = match Self::prebuilt_host(app, &manifest, &plan, &map, name) {
            Err(error)
                if name.is_none() && links_whole_apps() && runs_standalone(&plan, &map, app) =>
            {
                InteractiveHost::Standalone(error.to_string())
            }
            host => host?,
        };
        let uses_split =
            !plan.route_splits.is_empty() && !matches!(host, InteractiveHost::Standalone(_));
        Ok(InteractivePreview {
            host,
            uses_split,
            reads_split: plan.reads_split(),
        })
    }
    fn prebuilt_host(
        app: &Path,
        manifest: &contract::Manifest,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        preview: Option<&str>,
    ) -> Result<InteractiveHost> {
        let uses_app_code = preview.is_none() || exact_core_plan::has_app_sources(plan);
        check_manifest(manifest)?;
        let uniform = preview.is_none() && manifest.json["renderer"] == "uniform";
        reject_if!(uniform && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() =>
            Failure::check("The installed iOS host draws with UIKit’s views, and app.json sets `renderer` to `uniform`. Run exact dev ios from an Exact checkout on a Mac."));
        if uses_app_code {
            app_code::check_ios(app, plan, manifest, false, false).map_err(Failure::check)?;
        }
        reject_if!(links_whole_apps() && manifest.watch()?.is_some_and(|entry| entry.syncs()) =>
            Failure::check("watch.sync needs the phone app’s WatchConnectivity delegate. Run exact dev ios from an Exact checkout on a Mac."));
        reject_if!(exact_core_plan::has_app_sources(plan) && queries::package(app, manifest).is_some() =>
            Failure::check("Live queries from rust.module.package need the app’s Rust crate. Run from an Exact checkout on a Mac."));
        let host = match check_swift(app, manifest, plan, map, uses_app_code) {
            Ok(()) => {
                let (draws, admission) = Self::admission(app, manifest, plan, map, true)?;
                admission.finish()?;
                if draws {
                    if uses_app_code {
                        app_code::check_ios(app, plan, manifest, false, true)
                            .map_err(Failure::check)?;
                    }
                    check_canvas(plan)?;
                }
                InteractiveHost::Resident
            }
            Err(error @ Failure::ResidentSwift { .. }) => {
                reject_if!(preview.is_some() && map.preview_setup().is_none() =>
                    Failure::check("A Swift provider needs a preview with setup on the Simulator. Add setup=\"module/function\" or run exact dev ios without --preview to open the app."));
                reject_if!(uniform =>
                    Failure::check("The prebuilt host of an app with a Swift provider draws with UIKit’s views, and app.json sets `renderer` to `uniform`. Run exact dev ios from an Exact checkout on a Mac."));
                let modules =
                    cfg!(target_os = "macos") && simulator_plan(app, preview)?.module_link;
                reject_if!(!modules => error);
                InteractiveHost::Modules
            }
            Err(error) => return Err(error),
        };
        check_engine(app, plan, map)?;
        Ok(host)
    }
    fn source_plan(
        app: &Path,
        manifest: contract::Manifest,
        name: Option<&str>,
    ) -> Result<(contract::Manifest, exact_plan::Plan, contract::SourceMap)> {
        let id = &manifest.id;
        reject_if!(!id.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) =>
            "open ios: invalid app.id; repair ASCII labels in app.json".into());
        let entry = app.join("app.contract");
        let target = name.map_or(origin::Target::Resident, origin::Target::Preview);
        let (plan, map) =
            origin::compile(&entry, target, |errors| compile_failure(&entry, errors))?;
        let manifest = if name.is_some() {
            actor::check_preview(app, &manifest, &plan)?;
            preview_manifest(&map)?
        } else {
            manifest
        };
        Ok((manifest, plan, map))
    }
    /// Whether the app draws a canvas, and what its host cannot do.
    fn admission(
        app: &Path,
        manifest: &contract::Manifest,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        live: bool,
    ) -> Result<(bool, Admission)> {
        if let Some((name, _)) = exact_surface_build::shader::shader_canvases(plan).next() {
            return Err(Failure::check(format!(
                "The resident host cannot draw {name}. Build a standalone app with exact build ios --sdk simulator."
            )));
        }
        haptics::Patterns::for_plan(app, &manifest.json, plan)?;
        let mut admission = Admission::default();
        let canvas = crate::selection::resident_canvas(plan, app, None)?;
        let (canvas, _) = inspect(plan, map, app, canvas, &mut admission, live);
        reject_if!(!canvas.drawers.is_empty() && manifest.json["renderer"] == "uniform" =>
            Failure::check("The uniform renderer draws no iOS app with a canvas yet. Remove `renderer` from app.json."));
        Ok((!canvas.drawers.is_empty(), admission))
    }
    pub fn launch(session: &str, out: &Path, app: &Path) -> Result<Publication> {
        Self::launch_with(session, out, app, false, |_| Ok(()))
    }
    pub fn launch_live(session: &str, out: &Path, app: &Path) -> Result<Publication> {
        Self::launch_with(session, out, app, true, |_| Ok(()))
    }
    pub fn launch_with(
        session: &str,
        out: &Path,
        app: &Path,
        interactive: bool,
        stage: impl FnMut(&str) -> Result<()>,
    ) -> Result<Publication> {
        let mode = if interactive {
            prebuilt::Mode::Live(None)
        } else {
            prebuilt::Mode::Session
        };
        Self::stamp_selection(session, out, app, mode, stage)
    }

    pub fn launch_selection(
        session: &str,
        out: &Path,
        app: &Path,
        name: Option<&str>,
    ) -> Result<Publication> {
        Self::stamp_selection(session, out, app, prebuilt::Mode::Live(name), |_| Ok(()))
    }

    fn stamp_selection(
        session: &str,
        out: &Path,
        app: &Path,
        mode: prebuilt::Mode<'_>,
        stage: impl FnMut(&str) -> Result<()>,
    ) -> Result<Publication> {
        Self::validate(session, app)?;
        let output = Output::claim(out)?;
        let source = out.join("source/app.contract");
        if source.parent().unwrap().exists() {
            fs::remove_dir_all(source.parent().unwrap())?;
        }
        copy(app, source.parent().unwrap())?;
        prebuilt::stamp_with(session, || Ok(output), &source, app, mode, stage, None)
    }
}
/// Whether the app runs when the checkout links it whole. A collection needs its server, and no
/// iOS build sends the requests of an app that draws a canvas.
fn runs_standalone(plan: &exact_plan::Plan, map: &contract::SourceMap, app: &Path) -> bool {
    let draws = || {
        let canvas = crate::selection::resident_canvas(plan, app, None);
        canvas.map_or(true, |canvas| !canvas.drawers.is_empty())
    };
    map.collection_source().is_none()
        && crate::admit::admit_ios_plan(plan, app, false).is_ok()
        && (plan.fetches.is_empty() || !draws())
}

/// Why the prebuilt hosts stop at an app's sources. `exact check ios` warns with it.
pub fn unlinked_sources(plan: &exact_plan::Plan, app: &Path) -> Option<String> {
    let canvas = crate::selection::resident_canvas(plan, app, None).ok()?;
    return_if!(canvas.drawers.is_empty() => None);
    Some(check_canvas(plan).err()?.to_string())
}
/// The Canvas engine links neither the `app.ts` carrier nor the HTTP transport.
pub(super) fn check_canvas(plan: &exact_plan::Plan) -> Result<()> {
    let app = "in an app that draws a canvas";
    let build = crate::admit::STANDALONE_BUILD;
    reject_if!(exact_core_plan::has_app_sources(plan) =>
    Failure::environment(format!(
        "The prebuilt host of `exact dev ios` cannot run `app.ts` or a Rust crate {app}. A standalone app runs either. {build}"
    )));
    return_if!(plan.fetches.is_empty() => Ok(()));
    let name = plan.str(plan.source(plan.fetches[0].source).name);
    Err(Failure::environment(format!(
        "`exact dev ios` cannot send requests for HTTP source `{name}` {app}. Remove the canvas or the source."
    )))
}
fn resident_links() -> exact_core_plan::Links {
    let mut links = exact_core_link::apple_window(false, true)
        .with_clipboard_writer(true)
        .with_wakelock(true)
        .with_orientationlock(true);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_OBSERVER);
    links
}

/// Refuse a page that the host's engine would not start. The window could only show the names of
/// the missing constructs. The link options stated here have their own checks and messages.
fn check_engine(app: &Path, plan: &exact_plan::Plan, map: &contract::SourceMap) -> Result<()> {
    let links = resident_links();
    let mut sites = BTreeMap::<_, BTreeSet<_>>::new();
    let host = exact_core_plan::AdmissionHost::UIKit;
    let admission = links.admit_on(host, plan, |site, key| {
        sites.entry(key.to_owned()).or_default().insert(site);
    })?;
    return_if!(admission.missing.is_empty() => Ok(()));
    let refusal = |key: &String| {
        let message = if key == "command.restartSession" {
            "The prebuilt iOS development host cannot run `restartSession` because its listener stays attached to the original view.".to_owned()
        } else {
            format!("The iOS development host cannot run `{key}`.")
        };
        let build = ["exact", "build", "ios", "--sdk", "simulator"];
        let mut finding = Diagnostic::new(crate::failure::CHECK_FAILED, message)
            .lost("The app does not run in this host.")
            .fix(Fix::command(
                "Build a standalone app",
                Applicability::None,
                build,
            ));
        let ranges = sites.get(key).map(|ids| map.admission_ranges(plan, ids));
        finding.range = ranges.and_then(|ranges| ranges.into_iter().next());
        if let Some(range) = &mut finding.range {
            if let Ok(file) = Path::new(&range.file).strip_prefix(app) {
                range.file = file.display().to_string();
            }
        }
        finding
    };
    Err(Failure::DevelopmentHost(
        admission.missing.keys().map(refusal).collect(),
    ))
}
pub(super) fn copy(from: &Path, to: &Path) -> Result<()> {
    copy_dir(from, to, true)
}

pub(super) fn copy_dir(from: &Path, to: &Path, skip_exact: bool) -> Result<()> {
    let canonical_from = fs::canonicalize(from)?;
    let resolved_to = resolve_path(to)?;
    if let Ok(rel) = resolved_to.strip_prefix(&canonical_from) {
        let under_exact = skip_exact
            && rel
                .components()
                .next()
                .is_some_and(|component| component.as_os_str() == ".exact");
        reject_if!(!under_exact =>
            "cannot copy a directory into itself; choose an output directory outside the source");
    }
    copy_entries(from, to, skip_exact)
}

fn resolve_path(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::Prefix(prefix) => resolved.push(prefix.as_os_str()),
            std::path::Component::RootDir => resolved.push(component.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if resolved.exists() {
                    resolved = fs::canonicalize(&resolved)?;
                }
                resolved.pop();
            }
            std::path::Component::Normal(part) => {
                resolved.push(part);
                if resolved.exists() {
                    resolved = fs::canonicalize(&resolved)?;
                }
            }
        }
    }
    Ok(resolved)
}

fn copy_entries(from: &Path, to: &Path, skip_exact: bool) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        if skip_exact && name == ".exact" {
            continue;
        }
        let path = entry.path();
        let target = to.join(&name);
        if file_type.is_dir() {
            copy_entries(&path, &target, skip_exact)?;
        } else if file_type.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

pub(super) fn admit_manifest(app: &Path) -> Result<contract::Manifest> {
    let manifest = read_manifest(app)?;
    check_manifest(&manifest)?;
    Ok(manifest)
}

pub(super) fn compile_failure(entry: &Path, errors: Vec<contract::CompileError>) -> Failure {
    let findings = errors
        .into_iter()
        .map(|error| {
            let mut finding = crate::failure::check_failed(
                format!("[{}] {}", error.id, error.message),
                &["exact", "check", "ios"],
            );
            let file = error.file.as_deref().unwrap_or(entry);
            if let Ok(text) = fs::read_to_string(file) {
                finding.range = contract::edits::diagnostic_ranges(
                    file.display().to_string(),
                    &text,
                )(error.span);
            }
            finding
        })
        .collect();
    Failure::Admission(findings)
}

pub(super) fn preview_manifest(map: &contract::SourceMap) -> Result<contract::Manifest> {
    let (manifest, _) = map
        .admitted_manifest()
        .ok_or("missing manifest for the selected preview")?;
    Ok(manifest.clone())
}

pub(super) fn read_manifest(app: &Path) -> Result<contract::Manifest> {
    let manifest = contract::Manifest::read(app)?;
    if exact_apple_stamp::icons::has_alternates(&manifest.json) {
        exact_apple_stamp::icons::catalog(app, &manifest.json, false).map_err(Failure::check)?;
    }
    Ok(manifest)
}

/// Why a resident session refuses an app that draws with its own Rust.
pub(super) const DRAWS_IN_RUST: &str = "The resident iOS host cannot mount the `worlds` or `surfaces` of app.json. Remove them, or build a standalone app from the root of an Exact checkout with `cargo run --locked -p exact-apple-tool -- build simulator --app PATH/app.contract core`.";

/// What a host that is linked before it has seen the app cannot take from its manifest.
pub(super) fn check_manifest(manifest: &contract::Manifest) -> Result<()> {
    reject_if!(manifest.draws_in_rust() => Failure::check(DRAWS_IN_RUST));
    reject_if!(manifest.json.pointer("/host/ios/extensions").is_some() =>
        Failure::check("The resident host cannot embed host.ios.extensions. Run `exact build ios --sdk simulator` for a standalone app."));
    reject_if!(manifest.json.pointer("/host/ios/widgetBundle").is_some() =>
        Failure::check("The resident host cannot embed host.ios.widgetBundle. Run `exact build ios --sdk simulator` for a standalone app."));
    reject_if!(manifest.json.get("controls").is_some() =>
        Failure::check("The resident host cannot embed controls. Run `exact build ios --sdk simulator` for a standalone app."));
    reject_if!(exact_module_schema::local::requests_background_audio(&manifest.json) =>
        "The resident host cannot provide audio in host.ios.backgroundModes. Build a standalone app with a local/ audio provider or remove the mode.".into());
    reject_if!(manifest.json.get("share_target").is_some() =>
        Failure::check("The resident host cannot embed share_target. Run `exact build ios --sdk simulator` for a standalone app."));
    Ok(())
}

pub fn simulator_environment() -> classify::HostEnvironment {
    use crate::developer_dir::{has_sdk, selected};
    classify::HostEnvironment {
        has_xcode: has_sdk(&selected().0, "iPhoneSimulator"),
        ..Default::default()
    }
}

fn simulator_plan(app: &Path, preview: Option<&str>) -> Result<classify::PlanClassification> {
    use exact_apple_stamp::{host_manifest::HostPackManifest, SdkTarget};

    let sdk = SdkTarget::Simulator;
    classify::classify_selection(
        &ClassifyRequest {
            app_dir: app,
            sdk,
            overrides: Default::default(),
            host_target: Target::MacArm64,
            host_env: simulator_environment(),
            development_host: Some(DevelopmentHost {
                manifest: &HostPackManifest::default_for(sdk),
                part_pin: None,
            }),
            keeps_secrets: false,
        },
        preview,
    )
    .map_err(|e| Failure::finding(e.message, &["exact", "check", "ios"]))
}

pub(super) fn check_swift(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    uses_app_code: bool,
) -> Result<()> {
    use exact_apple_stamp::plist::{bundle_id_override, sanitize_bundle_stem};
    if manifest.json["renderer"] == "uniform" {
        if let Some(message) = crate::admit::uniform_stroke_refusal(plan) {
            return Err(Failure::check(message));
        }
    }
    reject_if!(exact_core_plan::host_facts::reads_frames(plan) =>
        Failure::check("`exactFrames()` needs a window counter. Build a standalone iOS app from source."));
    if uses_app_code {
        check_kept_secrets(app)?;
    }
    exact_apple_stamp::clipboard_writer(plan, &manifest.json).map_err(Failure::check)?;
    let packages = plan.package_extensions();
    if manifest.json.get("protocol_handlers").is_some()
        || packages.values().any(|id| id.starts_with("local/"))
    {
        let selected = native_views::local::ios(plan, app)?;
        if let Some(provider) = selected.first_ios_provider(app) {
            return Err(Failure::ResidentSwift {
                provider,
                bundle: format!("{}.app", sanitize_bundle_stem(&manifest.name)),
                identifier: bundle_id_override(manifest)
                    .unwrap_or(&manifest.id)
                    .to_owned(),
            });
        }
    }
    if let Some(setup) = map.preview_setup() {
        return Err(Failure::check(format!("Preview setup {setup} needs a Swift provider. Call the provider from this preview or omit setup.")));
    }
    reject_if!(exact_module_schema::local::requests_remote_notification(&manifest.json) =>
        Failure::check("The resident host cannot provide remote-notification in host.ios.backgroundModes. Build a standalone app with notifications.push or remove the mode."));
    let unused = classify::unused_local_packages(app, manifest, &packages, map.used_elsewhere());
    reject_loose_swift(app, app, unused)?;
    check_link_fields(app, manifest)
}

/// Neither prebuilt host, with or without the app's Swift, links a secret store.
fn check_kept_secrets(app: &Path) -> Result<()> {
    return_if!(!super::keeps_secrets(app) => Ok(()));
    Err(Failure::environment(format!(
        "The prebuilt host of `exact dev ios` cannot keep secrets for `exact:secrets`. {}",
        crate::admit::STANDALONE_BUILD
    )))
}

/// An app without its own Swift opens in a template, which cannot gain entitlement sections.
fn check_link_fields(app: &Path, manifest: &contract::Manifest) -> Result<()> {
    let field = classify::simulator_link_fields(manifest).next();
    let_or_return!(Some((field, _)) = field => Ok(()));
    let plan = simulator_plan(app, None)?;
    let command: &[&str] = if plan.module_link {
        &["exact", "build", "ios", "--sdk", "simulator"]
    } else {
        &[
            "exact-apple-tool",
            "build",
            "simulator",
            "--app",
            "./app.contract",
            "development",
            "core",
        ]
    };
    Err(Failure::finding(
        format!(
            "The resident host cannot embed host.ios.{field}. On macOS with Xcode, run `{}` from the app directory.",
            command.join(" ")
        ),
        command,
    ))
}

// Swift beside app.contract or in `modules` still requires a native extension.
fn reject_loose_swift(app: &Path, directory: &Path, unused: bool) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("app input is not UTF-8")?;
        if name.starts_with('.') || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            if directory != app || (name == "modules" && !unused) {
                reject_loose_swift(app, &path, unused)?;
            }
        } else if path.extension().and_then(|s| s.to_str()) == Some("swift") {
            if directory == app
                && (name == app_code::Language::Swift.file_name()
                    || app.join(app_code::Language::Swift.file_name()).is_file())
            {
                continue;
            }
            return Err(format!("prebuilt iOS development host cannot load app-owned Swift `{}`; supply a native development extension or remove that input", path.strip_prefix(app).map_err(|e| e.to_string())?.display()).into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Admission(Vec<(Failure, exact_diag::Diagnostic)>);

impl Admission {
    fn push(&mut self, original: Failure, located: String) {
        self.0.push((
            original,
            crate::failure::check_failed(located, &["exact", "open", "ios", "/"]),
        ));
    }

    fn finish(mut self) -> Result<()> {
        match self.0.len() {
            0 => Ok(()),
            1 => Err(self.0.pop().unwrap().0),
            _ => Err(Failure::Admission(
                self.0.into_iter().map(|(_, record)| record).collect(),
            )),
        }
    }
}

/// Run every plan admission check before selecting or linking a resident host.
pub(super) fn admit(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    source_app: &Path,
    data_app: &Path,
    worker_target: Option<&Path>,
    live: bool,
) -> Result<(crate::selection::CanvasSelection, Vec<u8>)> {
    let mut admission = Admission::default();
    let canvas = crate::selection::resident_canvas(plan, data_app, worker_target)?;
    let qualified = inspect(plan, map, source_app, canvas, &mut admission, live);
    admission.finish()?;
    Ok(qualified)
}

fn inspect(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    source_app: &Path,
    mut canvas: crate::selection::CanvasSelection,
    admission: &mut Admission,
    live: bool,
) -> (crate::selection::CanvasSelection, Vec<u8>) {
    let located = |site, finding: &str| {
        let message = finding.replace('\n', " ");
        if let Some((file, start)) = map.admission_source(plan, site) {
            let file = file.strip_prefix(source_app).unwrap_or(file);
            format!("{}:{}:{}: {message}", file.display(), start.line, start.col)
        } else {
            message
        }
    };
    let whole = |node| AdmissionSite::Node(exact_plan::NodesId(node as u32));
    if plan.has_kept_mutations() {
        let message = "The prebuilt iOS host cannot open a plan with keep. Run `exact dev ios` from a source checkout to build a host for this app, or run `exact build ios`.";
        admission.push(message.into(), message.into());
    }
    if let Err(error) = crate::admit::product_menus(plan) {
        let message = error.to_string();
        admission.push(error, message);
    }
    for refusal in crate::selection::kind_refusals(plan, true) {
        let message = refusal.message();
        for node in refusal.nodes {
            let error = Failure::finding(&message, &["exact", "check", "ios"]);
            admission.push(error, located(AdmissionSite::Node(node), &message));
        }
    }
    for refusal in exact_core_link::uikit_vertical_refusals(plan) {
        let message = format!("{}. {}", refusal.message, refusal.repair);
        for site in refusal.sites {
            let detail = located(site, &message);
            admission.push(detail.clone().into(), detail);
        }
    }
    let live_core = live && canvas.drawers.is_empty();
    if !live_core && exact_core_plan::clipboard_writer_required(plan) {
        let message = if canvas.drawers.is_empty() {
            "The socket-driven iOS simulator has no clipboard writer for copyText, writeText or copyImage. Run the app with `exact dev ios` or build a standalone UIKit app."
        } else {
            "The iOS Canvas host has no clipboard writer for copyText, writeText or copyImage. Remove the Canvas drawer to copy from a UIKit app."
        };
        admission.push(message.into(), message.into());
    }
    let checks = [
        sharing::command_refusal(plan, !canvas.drawers.is_empty(), false)
            .or_else(|| classify::unlinked_template(plan)),
        classify::unlinked_list_strip(plan),
        classify::unlinked_list_pins(plan),
        classify::unlinked_list_selection(plan),
        classify::unlinked_geometry(plan),
        classify::unlinked_wakelock(plan),
        classify::unlinked_brightness(plan),
        classify::unlinked_scene_capture(plan),
        // Only the host that a person runs links the player.
        classify::unlinked_sounds(plan).filter(|_| !live_core),
        classify::unlinked_audio(plan),
        classify::unlinked_video_policy(plan),
        classify::unlinked_video_seek(plan),
        classify::unlinked_video_events(plan),
        classify::unlinked_video_cuts(plan),
        classify::unlinked_video_start(plan),
        classify::unlinked_video_poster(plan),
        classify::unlinked_video_part(plan),
        classify::unlinked_video_picture(plan),
        classify::unlinked_orientationlock(plan),
        classify::unlinked_delivery(plan),
        classify::unlinked_split_reader(plan).filter(|_| !canvas.drawers.is_empty()),
        classify::unlinked_visible_visits(plan).filter(|_| !canvas.drawers.is_empty()),
        classify::unlinked_pane_choice(plan),
        classify::unlinked_inspector_width(plan),
        classify::unlinked_sidebar(plan),
        classify::unlinked_atom_faces(plan),
        classify::unlinked_reader(plan),
        classify::unlinked_editor_find(plan).filter(|_| canvas.drawers.is_empty()),
    ];
    for (_, message) in checks.into_iter().flatten() {
        admission.push(message.into(), message.into());
    }
    if exact_apple_stamp::gesture::needs_gesture_or_drag(plan)
        || (!canvas.drawers.is_empty() && exact_apple_stamp::gesture::needs_reorder(plan))
    {
        let feature = if canvas.drawers.is_empty() {
            "Gesture programs and drag handles"
        } else {
            "Gesture programs, drag handles and reorder lists"
        };
        let message = format!("{feature} require a per-app iOS gesture bridge. Build a standalone app with `exact-apple-tool build simulator core --app <path/to/app.contract>`.");
        admission.push(
            Failure::finding(&message, &["exact", "open", "ios", "/"]),
            message,
        );
    }
    for (site, message) in crate::admit::development_styles(plan, !canvas.drawers.is_empty()) {
        let message = located(site, &message);
        admission.push(message.clone().into(), message);
    }
    let canvas_original = canvas.single_refusal.take();
    for (node, message) in std::mem::take(&mut canvas.refusals) {
        let original = Failure::finding(
            canvas_original.as_deref().unwrap_or(&message),
            &["exact", "open", "ios", "/"],
        );
        admission.push(original, located(whole(node), &message));
    }
    if !canvas.drawers.is_empty() {
        for (node, row) in plan.nodes.iter().enumerate() {
            if row.node_type == exact_schema::NodeType::Svg as u8 {
                let message = crate::admit::CANVAS_SVG;
                admission.push(
                    message.into(),
                    located(whole(node), &format!("{message} (plan node {node})")),
                );
            }
        }
        for message in crate::admit::canvas_hosts(plan, true) {
            admission.push(message.clone().into(), message);
        }
    }
    let vector = exact_apple_stamp::vectors::bake(plan).unwrap_or_else(|error| {
        let message = format!("SVG bake refused: {error}");
        admission.push(error.into(), message);
        Vec::new()
    });
    (canvas, vector)
}

#[cfg(test)]
#[path = "resident_tests.rs"]
mod tests;
