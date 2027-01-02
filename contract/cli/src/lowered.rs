//! The one path a source takes from its loaded file to its plan, for every target: the
//! ordinary compile, and the development session's, whose target carries the origin
//! collection port. Both run every check; they differ only in the lowering call and in the
//! shape of the result ([`LoweredPlan`]).

use super::*;
use crate::cx::CompileCx;
use contract_lower::{ComponentTier, DeclaredView, LowerOptions, LoweredPlan};
use contract_syntax::{progress, ModuleKind, Span};
use exact_module_schema::local::{bind_provider, clipboard};
use exact_plan::collection::{Admission, CollectionPlan, SERVED_PAGED_DIGEST};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) mod costs;
pub(crate) mod host_checks;
mod loaded;
mod selected;
pub(crate) use host_checks::word;
use host_checks::{alternates, multiple_selects, selection_actions, serving_origin, sidebar_tabs};
use loaded::compile_loaded_once;
use selected::declare_inferred_types;
pub(crate) use selected::{compile_loaded_lowered, infer_selected_types, CheckedSelection};

type FinalizeAccount<'a> = dyn FnMut(&mut Plan) -> Result<(), contract_lower::LowerError> + 'a;

type TypedHoles = std::collections::BTreeMap<(u32, u32, u32, u32), contract_types::HoleInfo>;

#[derive(Default)]
pub(crate) struct CheckedDiagnostics {
    pub(crate) holes: TypedHoles,
    pub(crate) texts: BTreeMap<PathBuf, std::sync::Arc<str>>,
}

/// Compile one source text with the fixed sRGB palette used by native hosts.
pub fn compile_native(src: &str) -> Result<Plan, CompileError> {
    let mut plan = compile(src)?;
    contract_lower::native_palette(&mut plan);
    Ok(plan)
}

pub(crate) fn compile_path_warned(
    path: &Path,
    src: &str,
    capture: CaptureSites,
    surfaces: bool,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
) -> Result<(Plan, Option<SourceMap>), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    compile_path_warned_in(&mut cx, path, src, capture, surfaces, profile, warned)
}

pub(crate) fn compile_path_warned_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    capture: CaptureSites,
    surfaces: bool,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
) -> Result<(Plan, Option<SourceMap>), Vec<CompileError>> {
    compile_path_lowered(
        cx,
        path,
        src,
        capture,
        surfaces,
        profile,
        warned,
        PathMode::Compile(ComponentTier::Frames),
    )
    .map(ordinary)
}

pub(crate) fn check_path_with_holes(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    warnings: &mut Vec<CompileError>,
) -> (Result<(), Vec<CompileError>>, CheckedDiagnostics) {
    let mut checked = CheckedDiagnostics::default();
    // Render diagnostics need the sites from lowering, but no development map.
    let res = compile_path_lowered(
        cx,
        path,
        src,
        CaptureSites::Mapped,
        false,
        contract_lower::Profile::Web,
        Some(warnings),
        PathMode::Check(&mut checked),
    );
    (res.map(|_| ()), checked)
}

pub(crate) fn compile_path_warned_inline(
    path: &Path,
    src: &str,
    capture: CaptureSites,
    surfaces: bool,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
) -> Result<(Plan, Option<SourceMap>), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    if matches!(capture, CaptureSites::Publication { .. }) {
        cx.page_target = Some("web".into());
    }
    compile_path_lowered(
        &mut cx,
        path,
        src,
        capture,
        surfaces,
        profile,
        warned,
        PathMode::Compile(ComponentTier::Inline),
    )
    .map(ordinary)
}

/// Whether an authored test can answer this operation of an Exact package. Contract compiles
/// `writeText` to a command, which a session runs itself.
pub fn answers_in_tests(package: &str, operation: &str, request: &str) -> bool {
    package.starts_with("@exact/")
        && (package, operation) != (clipboard::PACKAGE_ID, clipboard::WRITE_TEXT)
        && request.starts_with("schema:")
}

/// No package runs without a host, so its calls wait on the session's call carrier.
/// Unit commands need a private mutation to receive a test reply.
/// `selected` is the program without the arms of other platforms, when there are any.
fn carry_package_calls(file: &mut File, selected: Option<&mut File>) {
    let selected = selected.into_iter().flat_map(|file| &mut file.modules);
    for m in file.modules.iter_mut().chain(selected) {
        if answers_in_tests(&m.package, &m.declared, &m.request)
            && !matches!(m.kind, ModuleKind::Event | ModuleKind::Surface)
        {
            bind_provider(m);
        }
    }
}

enum PathMode<'a> {
    Compile(ComponentTier),
    Check(&'a mut CheckedDiagnostics),
}

#[allow(clippy::too_many_arguments)]
fn compile_path_lowered(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    capture: CaptureSites,
    surfaces: bool,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
    mut mode: PathMode<'_>,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    costs::begin()?;
    let app_root = app_root(path)?;
    // A file's syntax refusals do not stop the passes after it: they check
    // what parsed, and the refusals lead what they report (`Refused::join`).
    let mut refused = sources::Refused::default();
    let (loaded, mut sources) =
        sources::load_partial_with_sources(cx, path, src, &app_root, &mut refused, None);
    if let PathMode::Check(checked) = &mut mode {
        if let Some(edits) = &mut cx.signatures {
            edits.capture(&sources);
        }
        checked.texts.extend(
            sources
                .paths()
                .iter()
                .cloned()
                .zip(sources.texts.iter().cloned()),
        );
    }
    let mut own = Vec::new();
    let compiled = loaded.and_then(|mut file| {
        let hostless = cx.hostless || capture == CaptureSites::Verification;
        if hostless && file.collections().is_empty() {
            carry_package_calls(&mut file, sources.selected.as_deref_mut());
        }
        let warned = warned.is_some().then_some(&mut own);
        // A language check runs before the selected host admits collections and streams.
        let (tier, checking, holes) = match mode {
            PathMode::Compile(tier) => (tier, false, None),
            PathMode::Check(checked) => (ComponentTier::Frames, true, Some(&mut checked.holes)),
        };
        let host = cx.page_target.clone();
        if checking
            && host.as_deref() == Some("web")
            && (file.collections().len() > 1
                || file
                    .collections()
                    .iter()
                    .all(|d| d.partition.is_none() && d.served.is_none()))
        {
            select_browser_collections(&mut file, &mut sources);
        }
        sources.allow_web_options = checking || cx.authored_test && host.as_deref() == Some("web");
        let target = (capture, surfaces, profile, checking, tier, host.as_deref());
        compile_loaded_lowered(
            cx,
            path,
            &app_root,
            file,
            sources,
            target,
            Outputs {
                warned,
                holes,
                whole: None,
            },
            &mut refused,
        )
    });
    // A warning about a program some of which was refused may be about what
    // is missing: none is said until the syntax is whole.
    if let Some(warned) = warned.filter(|_| refused.errors.is_empty()) {
        warned.extend(own);
    }
    refused.join(compiled)
}

fn select_browser_collections(file: &mut File, sources: &mut sources::Sources) {
    file.select_browser_collections();
    if let Some(selected) = sources.selected.as_deref_mut() {
        selected.select_browser_collections();
    }
}

/// Compile an admitted publication using the same loader as the build CLI.
pub(crate) fn compile_publication(
    path: &Path,
    app: Option<&Path>,
    capture: CaptureSites,
    port: bool,
    target: Option<&str>,
    warned: Option<&mut Vec<CompileError>>,
    captured: Option<CapturedManifest<'_>>,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    compile_publication_in(&mut cx, path, app, capture, port, target, warned, captured)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_publication_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    app: Option<&Path>,
    capture: CaptureSites,
    port: bool,
    target: Option<&str>,
    warned: Option<&mut Vec<CompileError>>,
    captured: Option<CapturedManifest<'_>>,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    costs::begin()?;
    let source_dir = app_root(path)?;
    let root = match app {
        Some(app) => app.canonicalize().map_err(|error| {
            let mut diagnostic = sources::name_error(
                "contract-use-unreadable",
                format!("{}: {error}", app.display()),
                Span::default(),
            );
            diagnostic.file = Some(app.into());
            vec![diagnostic]
        })?,
        None => source_dir.clone(),
    };
    let written_inside = app.is_some_and(|app| {
        std::path::absolute(path).ok().is_some_and(|path| {
            let path = crate::resolve::lexical(&path);
            path.starts_with(&root)
                || std::path::absolute(app)
                    .ok()
                    .is_some_and(|app| path.starts_with(crate::resolve::lexical(&app)))
        })
    });
    let boundary = if source_dir.starts_with(&root) || written_inside {
        &root
    } else {
        &source_dir
    };
    let source = sources::read_entry_source(cx, boundary, path).map_err(|error| vec![error])?;
    let mut refused = sources::Refused::default();
    let loaded = sources::load_admitted(
        cx,
        path,
        &source,
        boundary,
        &root,
        &source_dir.join("app.ts"),
        &mut refused,
        target,
        captured,
    )
    .map_err(|errors| {
        errors
            .into_iter()
            .map(PreflightDiagnostic::compile_error)
            .collect::<Vec<_>>()
    })?;
    let mut own = Vec::new();
    let collect = warned.is_some().then_some(&mut own);
    let compiled = loaded.and_then(|(mut file, mut sources)| {
        // Preflight refuses the package calls that any other target cannot run beside a collection.
        if cx.hostless && matches!(target, None | Some("web")) {
            carry_package_calls(&mut file, sources.selected.as_deref_mut());
        }
        if let Some(snapshot) = &mut cx.diagnostic_sources {
            snapshot.extend(
                sources
                    .paths()
                    .iter()
                    .cloned()
                    .zip(sources.texts.iter().cloned()),
            );
        }
        sources.allow_web_options = target == Some("web");
        let browser = !port && sources.allow_web_options && !file.collections().is_empty();
        if browser {
            select_browser_collections(&mut file, &mut sources);
        }
        // All shipping targets (`CoreEngine` on Apple/Android/Desktop and `exact-static-web`)
        // execute Format-6 `FRAMES_FORMAT_DIGEST` framed components natively (`LLP 1243.002` D2/D3).
        // Collection-port builds still keep components inline inside `CollectionPlan` (via
        // `origin.is_some()`), while ordinary apps on the ported path use the same `Frames` tier
        // as `compile_path_mapped`.
        let tier = ComponentTier::Frames;
        let options = (
            capture,
            true,
            contract_lower::Profile::Web,
            port || browser,
            tier,
            target,
        );
        cx.publishing = true;
        let compiled = compile_loaded_lowered(
            cx,
            path,
            &root,
            file,
            sources,
            options,
            Outputs {
                warned: collect,
                ..Default::default()
            },
            &mut refused,
        );
        cx.publishing = false;
        compiled
    });
    if let Some(warned) = warned.filter(|_| refused.errors.is_empty()) {
        warned.extend(own);
    }
    refused.join(compiled)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_loaded(
    path: &Path,
    app_root: &Path,
    file: File,
    sources: sources::Sources,
    capture: CaptureSites,
    surfaces: bool,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
) -> Result<(Plan, Option<SourceMap>), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    let host = sources.watch_entry.then_some("watchos");
    cx.page_target = host.map(str::to_owned);
    let mut refused = sources::Refused::default();
    let target = (
        capture,
        surfaces,
        profile,
        false,
        ComponentTier::Frames,
        host,
    );
    let compiled = compile_loaded_lowered(
        &mut cx,
        path,
        app_root,
        file,
        sources,
        target,
        Outputs {
            warned,
            ..Default::default()
        },
        &mut refused,
    )
    .map(ordinary);
    refused.join(compiled)
}

/// Compiles a loaded file into a `Plan`, enabling the collection port when `allow_collections` is
/// true so `exact_types` generation covers collection-bearing apps across every host.
pub(crate) fn compile_loaded_plan(
    path: &Path,
    app_root: &Path,
    file: File,
    sources: sources::Sources,
    target: Option<&str>,
    allow_collections: bool,
) -> Result<Plan, Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    cx.page_target = target.map(str::to_owned);
    let mut refused = sources::Refused::default();
    let port = allow_collections && !file.collections().is_empty();
    let options = (
        CaptureSites::None,
        false,
        contract_lower::Profile::Web,
        port,
        ComponentTier::Frames,
        target,
    );
    let compiled = compile_loaded_lowered(
        &mut cx,
        path,
        app_root,
        file,
        sources,
        options,
        Outputs::default(),
        &mut refused,
    )
    .map(|(lowered, _)| match lowered {
        LoweredPlan::Ordinary(plan) => plan,
        LoweredPlan::Collection(coll, _) => coll.into_plan(),
    });
    refused.join(compiled)
}

/// Site capture, surface checks, profile, collection port, component tier and publication host.
type Target<'a> = (
    CaptureSites,
    bool,
    contract_lower::Profile,
    bool,
    ComponentTier,
    Option<&'a str>,
);

/// Read the whole program before the compiler drops its plan on the way to the target.
#[derive(Default)]
pub(crate) struct Outputs<'a, 'b> {
    pub(crate) warned: Option<&'a mut Vec<CompileError>>,
    pub(crate) holes: Option<&'a mut TypedHoles>,
    pub(crate) whole: Option<WholePlan<'b>>,
}

pub(crate) type WholePlan<'a> = &'a mut dyn FnMut(&Plan, &SourceMap);

/// The plan of a compile whose target has no collection port: such a compile refuses a
/// collection before lowering.
pub(super) fn ordinary<T>((lowered, rest): (LoweredPlan, T)) -> (Plan, T) {
    match lowered {
        LoweredPlan::Ordinary(plan) => (plan, rest),
        LoweredPlan::Collection(..) => unreachable!("a target without the port lowered one"),
    }
}

/// [`compile_file_output`], adding to `warned`, when given, the warnings of
/// a file the type checker accepts (LLP 1116 D6). After analysis succeeds,
/// warnings use lowering's typography and control decisions, even if lowering
/// refuses. An analysis failure uses the checked tree alone. A compile nobody
/// reads warnings from does not look for them.
pub(crate) fn compile_file_once(
    file: &File,
    asset_root: Option<&Path>,
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
    capture: CaptureSites,
    profile: contract_lower::Profile,
    warned: Option<&mut Vec<CompileError>>,
) -> Result<(Plan, Option<contract_lower::Sites>), Vec<CompileError>> {
    compile_file_lowered(
        file,
        (asset_root, None),
        strings,
        (capture, profile, false, ComponentTier::Frames),
        warned,
        None,
    )
    .map(ordinary)
}

pub(crate) fn compile_file_inline(
    file: &File,
    asset_root: Option<&Path>,
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
    capture: CaptureSites,
    profile: contract_lower::Profile,
) -> Result<(Plan, Option<contract_lower::Sites>), Vec<CompileError>> {
    compile_file_lowered(
        file,
        (asset_root, None),
        strings,
        (capture, profile, false, ComponentTier::Inline),
        None,
        None,
    )
    .map(ordinary)
}

/// [`compile_file_once`] for a target that carries the collection port when `port`: the
/// lowering call is the port's, and nothing else differs.
pub(crate) fn compile_file_lowered<'a>(
    file: &File,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
    target: (CaptureSites, contract_lower::Profile, bool, ComponentTier),
    warned: Option<&mut Vec<CompileError>>,
    finalize_account: Option<&'a mut FinalizeAccount<'a>>,
) -> Result<(LoweredPlan, Option<contract_lower::Sites>), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    let mut result = compile_file_lowered_with_holes(
        &mut cx,
        file,
        assets,
        strings,
        target,
        warned,
        finalize_account,
        None,
        (None, false),
        BTreeMap::new(),
        None,
    );
    // A file with a path gets these where its errors are resolved.
    if let Err(all) = &mut result {
        let lines = crate::store_lines::StoreLines::of(file);
        all.iter_mut().for_each(|e| lines.add_to(e));
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn compile_file_lowered_with_holes<'a>(
    cx: &mut CompileCx<'_>,
    file: &File,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
    target: (CaptureSites, contract_lower::Profile, bool, ComponentTier),
    mut warned: Option<&mut Vec<CompileError>>,
    mut finalize_account: Option<&'a mut FinalizeAccount<'a>>,
    mut holes_out: Option<&mut TypedHoles>,
    targets: (Option<&str>, bool),
    declared_views: BTreeMap<String, DeclaredView>,
    mut costs: Option<&mut costs::Report>,
) -> Result<(LoweredPlan, Option<contract_lower::Sites>), Vec<CompileError>> {
    contract_lower::FramingCensus::report_slot_expansion(file);
    // Each later try starts from what the build held before the first.
    let again = contract_syntax::inline::inlines_shared_calls(file) || has_keyed_call(file);
    let held = again.then(|| {
        (
            warned.as_ref().map_or(0, |w| w.len()),
            cx.observed_paths.as_ref().map_or(0, |p| p.len()),
            holes_out.as_deref().cloned(),
            cx.retention.clone(),
        )
    });
    let mut tried = false;
    let compile = |shared: &File| {
        let later = std::mem::replace(&mut tried, true);
        if let Some((warnings, paths, holes, retention)) = held.as_ref().filter(|_| later) {
            if let Some(warned) = &mut warned {
                warned.truncate(*warnings);
            }
            if let Some(observed) = &mut cx.observed_paths {
                observed.truncate(*paths);
            }
            if let (Some(out), Some(holes)) = (holes_out.as_deref_mut(), holes) {
                out.clone_from(holes);
            }
            cx.retention.clone_from(retention);
        }
        let designs = cx.retention.is_some();
        // A result is several kilobytes, and an unoptimized build gives each move its own room on
        // the stack.
        let mut once = |shared: &File| {
            Box::new(compile_file_as_shared(
                cx,
                (shared, file),
                assets,
                strings.clone(),
                target,
                warned.as_deref_mut(),
                finalize_account.as_mut().map(|f| &mut **f as _),
                holes_out.as_deref_mut(),
                targets,
                declared_views.clone(),
                costs.as_deref_mut(),
            ))
        };
        // The design server keeps what one compile checked for the next, so its calls are apart.
        let mut apart = std::borrow::Cow::Borrowed(shared);
        if designs {
            apart.to_mut().names.vnext_mut().expand_all_calls = true;
        }
        let mut result = loop {
            let result = once(&apart);
            let at = needs_calls_apart(&result).filter(|_| shared.excess().is_none());
            let Some(at) = at else {
                break result;
            };
            contract_syntax::inline::keep_calls_apart(apart.to_mut(), at);
        };
        if let Some(excess) = shared.excess() {
            return Err(vec![crate::budget::refusal(excess)]);
        }
        // No errors means that the build stopped where the design server asked.
        match result.as_mut() {
            Err(all) if !all.is_empty() => Err(std::mem::take(all)),
            _ => Ok(result),
        }
    };
    let result = or_keyed(file, compile).map_err(|all| crate::design_faults::first(file, all))?;
    *result
}

fn has_keyed_call(file: &File) -> bool {
    let mut views = file.components.iter().map(|c| &c.view);
    views.any(|view| contract_syntax::Node::walk(view).any(contract_syntax::Node::is_keyed_use))
}

/// Run `compile` on `file` through [`contract_syntax::inline::or_shared`]. A call with a key
/// cannot expand. If the file is refused because such a call lost its frame, compile it again
/// without the checks that keep other components inline for a value of their caller. If a call
/// still loses its frame, compile it as at first, for the errors and warnings of that compile.
pub(crate) fn or_keyed<T>(
    file: &File,
    mut compile: impl FnMut(&File) -> Result<T, Vec<CompileError>>,
) -> Result<T, Vec<CompileError>> {
    let lost = |all: &Vec<CompileError>| all.iter().any(|e| e.id == "lower-component-key");
    let result = contract_syntax::inline::or_shared(file, &mut compile);
    if !result.as_ref().is_err_and(lost) {
        return result;
    }
    let mut kept = file.clone();
    kept.names.vnext_mut().keep_keyed_calls = true;
    let result = contract_syntax::inline::or_shared(&kept, &mut compile);
    if !result.as_ref().is_err_and(lost) {
        return result;
    }
    contract_syntax::inline::or_shared(file, compile)
}

/// The refusal of a compile whose findings need calls expanded apart for the checks, with the
/// spans at which these differ. It leaves no warning, and is never shown.
const CALLS_APART: &str = "check-calls-apart";

fn needs_calls_apart<T>(result: &Result<T, Vec<CompileError>>) -> Option<BTreeSet<Span>> {
    let errors = result.as_ref().err()?;
    let apart = errors.iter().find(|e| e.id == CALLS_APART)?;
    Some(apart.related.iter().map(|r| r.span).collect())
}

/// One compile of `file`, which is `authored` with the calls shared that it says.
#[allow(clippy::too_many_arguments)]
fn compile_file_as_shared<'a>(
    cx: &mut CompileCx<'_>,
    (file, authored): (&File, &File),
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
    (capture, profile, port, tier): (CaptureSites, contract_lower::Profile, bool, ComponentTier),
    warned: Option<&mut Vec<CompileError>>,
    finalize_account: Option<&'a mut FinalizeAccount<'a>>,
    holes_out: Option<&mut TypedHoles>,
    (host, web_target): (Option<&str>, bool),
    declared_views: BTreeMap<String, DeclaredView>,
    costs: Option<&mut costs::Report>,
) -> Result<(LoweredPlan, Option<contract_lower::Sites>), Vec<CompileError>> {
    // Every arm of the whole program is checked, those for the web too.
    let web_target = web_target || cx.selected.is_some();
    let mapped = capture.is_mapped();
    // Each pass runs on what the one before it accepted, and reports all of
    // its own refusals.
    fn each<E: Into<CompileError>>(all: Vec<E>) -> Vec<CompileError> {
        all.into_iter().map(Into::into).collect()
    }
    // Lowering needs what types and analysis establish; when either refuses,
    // what it would find without them (tags, attribute names, literal values)
    // is reported in the same run.
    let with_lint = |mut all: Vec<CompileError>| {
        all.extend(
            contract_lower::lint_with_views(file, &declared_views)
                .into_iter()
                .map(CompileError::from),
        );
        all
    };
    contract_analyze::check_routes_root(file, true).map_err(CompileError::from)?;
    let web_mounted_references =
        host == Some("web") && manifest.is_some_and(|m| m["web_mounted_references"] == true);
    let spaced_views = cx.spaced_views
        && host == Some("web")
        && manifest.is_some_and(|m| m["web_routes"]["client_shell"] == true);
    let held = strings.clone();
    let verification = capture == CaptureSites::Verification;
    // Only ordinary plans can skip lowering. Other calls collect additional outputs
    // or finalize an account while lowering the collection port.
    let cache_key = (cx.cache.is_some()
        && costs.is_none()
        && file.budget().is_none()
        && !verification
        && holes_out.is_none()
        && !port
        && warned.is_none()
        && cx.retention.is_none())
    .then(|| crate::cache::LoweredKey {
        strings: held.clone(),
        asset_root: asset_root.map(Path::to_path_buf),
        manifest: manifest.cloned(),
        capture,
        profile,
        tier,
        host: host.map(str::to_owned),
        web_target,
        web_mounted_references,
        spaced_views,
        declared_views: declared_views.clone(),
    });
    if let Some(key) = &cache_key {
        if let Some(last) = cx
            .cache
            .as_deref_mut()
            .and_then(|c| c.reuse_lowered(authored, key))
        {
            let (plan, sites) = (last.plan.clone(), last.sites.clone());
            if let Some(paths) = &mut cx.observed_paths {
                paths.extend(last.icon_paths.iter().cloned());
            }
            return Ok((LoweredPlan::Ordinary(plan), sites));
        }
    }
    // The design server can reuse checked types while rebuilding the plan.
    let reused = if verification {
        None
    } else {
        cx.retention
            .as_mut()
            .and_then(|ret| ret.reuse(file, &held, mapped))
    };
    let paged;
    let mut checked = match reused {
        Some((types, expanded)) if !retained::verifying() => contract_types::Checked {
            file,
            types,
            expanded,
        },
        reused => {
            let fresh_result = if verification {
                contract_types::check_all_for_verification(
                    file,
                    contract_lower::tags::style,
                    strings,
                )
            } else {
                let (res, holes) = contract_types::check_all_with_holes(
                    file,
                    mapped,
                    contract_lower::tags::style,
                    strings,
                );
                if let Some(out) = holes_out {
                    for (sp, info) in holes {
                        out.insert((sp.source_id, sp.line, sp.col, sp.end_col), info);
                    }
                }
                res
            };
            if file.excess().is_some() {
                return Err(Vec::new());
            }
            let fresh = fresh_result.map_err(|all| {
                // Reused types where checking again refuses: stale.
                if reused.is_some() {
                    if let Some(ret) = cx.retention.as_mut() {
                        ret.refused_fresh();
                    }
                }
                let mut all = with_lint(symbols::authored_action_hints(file, all));
                // An app below the root is refused the state and routes that only a root has.
                all.extend(contract_lower::unshown_app(file).map(CompileError::from));
                all
            })?;
            if let Some((types, expanded)) = &reused {
                if let Some(ret) = cx.retention.as_mut() {
                    ret.verify((&fresh.types, &fresh.expanded), (types, expanded));
                }
            }
            fresh
        }
    };
    if let Some(edits) = &mut cx.signatures {
        edits.annotations =
            contract_lower::action_annotations(file, &checked.types, &checked.expanded);
    }
    if let Some(selected) = &mut cx.selected {
        declare_inferred_types(selected, &checked);
        if let Some(ready) = cx.selected_ready.take() {
            // Dropping the sender ends that thread's wait. Nothing receives when it could not start.
            // Under a budget the two would add their memory, and one could outlast a refusal.
            if file.budget().is_none() && selected::fits_beside(&checked.expanded) {
                let _ = ready.send(selected.clone());
            }
        }
    }
    if !port {
        contract_lower::check_collection_port(file).map_err(CompileError::from)?;
    }
    let phase = progress::phase("analyze", || []);
    let analysis = contract_analyze::check_all(&checked);
    drop(phase);
    let mut lower_warnings = Vec::new();
    let known = |host: Option<&str>| {
        let mut platforms = exact_plan::page::PLATFORMS.into_iter();
        platforms.find(|&p| Some(p) == host)
    };
    let platform = known(host);
    let named_host = known(host.or(cx.page_target.as_deref()));
    let mut lower_options = LowerOptions {
        shortcut_platform: platform,
        named_host,
        every_arm: cx.selected.is_some(),
        hostless: cx.hostless,
        android_target: host == Some("android"),
        ios_target: host == Some("ios"),
        web_target,
        web_mounted_references,
        spaced_views,
        reserved_routes: None,
        declared_views: declared_views.clone(),
        stop: cx.retention.as_ref().map(|r| r.stop),
        keep_design_scan: cx.retention.is_some(),
        offered_design_scan: cx.retention.as_mut().and_then(|r| r.offered_scan.take()),
        observe_icon_paths: cx.observed_paths.is_some() || cache_key.is_some(),
        capture_framing_census: costs.is_some(),
        costs: costs.as_ref().map(|report| report.output.clone()),
        record_reads: cache_key.is_some(),
        in_box: Default::default(),
    };
    let mut captured = contract_lower::LowerCapture::default();
    let shared = checked.expanded.shared_calls().clone();
    let result = match analysis {
        Ok(_) => {
            let schedules = contract_lower::declared_schedules(file);
            if !schedules.is_empty() {
                return Err(each(schedules));
            }
            let phase = progress::phase("evaluate", || []);
            vnext::eval_asserts(&checked)?;
            crate::assert_scenarios::eval_scenarios(&checked)?;
            let evaluated_pages = crate::route_pages::eval_route_pages(&checked)?;
            if let Some(map) = evaluated_pages {
                let mut with_pages = file.clone();
                with_pages.names.vnext_mut().route_static_pages = map;
                paged = with_pages;
                checked.file = &paged;
            }
            drop(phase);
            use contract_types::routes;
            let listed = checked.file;
            lower_options.reserved_routes = routes::listed_table(listed).filter(|table| {
                routes::shares_pages(table, |route, capture, value| {
                    routes::capture_admits(listed, route, capture, value)
                }) || routes::shared_urls(listed)
            });
            if let Some(table) = &lower_options.reserved_routes {
                routes::check_reserved_paths(file, table, &checked.expanded.root)
                    .map_err(CompileError::from)?;
            }
            // The design server keeps the checked view for its next compile.
            let program: contract_lower::Program<'_, '_> = if cx.retention.is_some() {
                (&checked).into()
            } else {
                (&mut checked).into()
            };
            contract_lower::lower_admitted_with_options(
                program,
                (asset_root, manifest),
                capture,
                profile,
                port,
                tier,
                warned.as_ref().map(|_| &mut lower_warnings),
                finalize_account,
                lower_options,
                Some(&mut captured),
            )
            .map_err(each)
            .and_then(|built| {
                let plan = match &built.0 {
                    LoweredPlan::Ordinary(p) => p,
                    LoweredPlan::Collection(p, _) => p.plan(),
                };
                crate::vnext::check_delays(plan, &captured.delays).map_err(each)?;
                for row in plan.resources.iter() {
                    if plan.str(row.source) != exact_plan_analysis::page::SOURCE {
                        continue;
                    }
                    let target = host.or(cx.page_target.as_deref());
                    if let Err(message) = bake::page_answer(plan, row.ty, target) {
                        let root = &checked.expanded.root;
                        let decl = root.resources.iter().find(|r| r.name == plan.str(row.name));
                        return Err(vec![contract_lower::LowerError {
                            id: "bake-page-field",
                            message,
                            span: decl.map_or(root.span, |r| r.span),
                        }
                        .into()]);
                    }
                }
                // A component nothing uses is not lowered; its literal values
                // are checked as the lint checks them (LLP 1156.005 D3).
                let unused = contract_lower::lint_unused_with_views(file, Some(&declared_views));
                match unused.is_empty() {
                    true => Ok(built),
                    false => Err(each(unused)),
                }
            })
        }
        Err(all) => {
            if warned.is_some() {
                lower_warnings = contract_lower::warnings(&checked, platform);
            }
            Err(with_lint(symbols::authored_action_hints(file, all)))
        }
    };
    // Each of these could be needed at other calls than the one it is at.
    let shared = captured.shared.take().unwrap_or(shared);
    let errors = result.as_ref().err().into_iter().flatten();
    let errors = errors.flat_map(|e| {
        let related = e.related.iter().map(|r| (r.span, &*r.note));
        related.chain([(e.span, &*e.message)])
    });
    let warnings = lower_warnings.iter().map(|e| (e.span, &*e.message));
    let at = shared.apart(errors.chain(warnings), result.is_err());
    if !at.is_empty() {
        let mut error = CompileError::from(contract_lower::LowerError {
            id: CALLS_APART,
            message: "These calls are checked apart.".into(),
            span: file.components[0].span,
        });
        let call = |span| RelatedLocation {
            span,
            file: None,
            note: String::new(),
        };
        error.related = at.into_iter().map(call).collect();
        return Err(vec![error]);
    }
    let calls = std::mem::take(&mut captured.unnamed_calls);
    let included = |mut error: CompileError| {
        if let (Some(element), Some(calls)) = (
            contract_lower::undescribed(&error.id),
            calls.get(&(error.span, error.message.clone())),
        ) {
            let call = |&span| RelatedLocation {
                span,
                file: None,
                note: format!("This call includes the {element}"),
            };
            error.related = calls.iter().map(call).collect();
        }
        error
    };
    let result = result.map_err(|errors| errors.into_iter().map(included).collect());
    if let Some(warned) = warned {
        warned.extend(
            lower_warnings
                .into_iter()
                .map(|e| included(CompileError::warning(e))),
        );
    }
    if let (Some(key), Ok((LoweredPlan::Ordinary(plan), sites))) = (cache_key, &result) {
        if let (Some(cache), Some(reads)) = (cx.cache.as_deref_mut(), captured.reads.take()) {
            cache.lowered = Some(Arc::new(crate::cache::Lowered {
                file: authored.clone(),
                key,
                reads,
                plan: plan.clone(),
                sites: sites.clone(),
                icon_paths: captured.icon_paths.clone(),
            }));
        }
    }
    if let Some(paths) = &mut cx.observed_paths {
        paths.append(&mut captured.icon_paths);
    }
    if let Some(report) = costs {
        if let Some(census) = captured.framing_census.take() {
            report.rows = census.into_cost_rows();
        }
    }
    if let Some(ret) = cx.retention.as_mut() {
        ret.capture = captured;
        ret.keep(file, &held, mapped, checked);
    }
    result
}
