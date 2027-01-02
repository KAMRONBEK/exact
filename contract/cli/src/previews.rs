//! Multi-file `preview` discovery and hostless layout + accessibility verification
//! (`LLP 1223.003` D3).
//!
//! Previews emit `0 B` into shipped `Plan` binaries (`P9`). Under `--verify`, each
//! `preview` block is compiled into a throwaway synthetic root component (with optional
//! `provide { ... }` bindings and synthesized noop action stubs for omitted action props),
//! booted on `crate::bake::BakedSession` with `Kernel::with_monospace()`, configured for
//! the preview's `(width, height)`, `scheme`, `text-scale`, `reduced-motion`, and
//! deterministic `now` clock, laid out via [`crate::lint_at`], and checked for
//! accessibility labels and overflows.

use crate::bake::{BakedSession, BootOptions, ViewId};
use crate::{CompileError, Strings};
use contract_lower::tags::style;
use contract_syntax::inline::visit_visible;
use contract_syntax::stores::preview_store;
use contract_syntax::{
    Action, Attr, Component, Expr, File, Node, Param, PreviewDecl, Span, TypeExpr,
};
use contract_types::{Ty, Types};
use exact_data_seam::{DataError, DataSource};
use exact_kernel_style::style_tree::{StyleNodeRef, StyleTree};
use exact_kernel_style::{Display, NodeType, PropId};
use exact_plan_analysis::viewport::{Preferences, Viewport};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// Inert `DataSource` for hostless preview verification: previews supply data through
/// props and `provide { ... }` rather than live host calls.
struct InertPreviewData;

impl DataSource for InertPreviewData {
    fn query(
        &mut self,
        source: &str,
        _args: &[exact_plan::Value],
    ) -> Result<exact_plan::Value, DataError> {
        Err(DataError::Unavailable(format!(
            "preview cannot query live data source `{source}`"
        )))
    }
}

/// Validated preview environment options.
#[derive(Debug, Clone)]
struct PreviewOptions {
    setup: Option<Box<(String, Span)>>,
    width: f32,
    height: f32,
    scheme: String,
    text_scale: f64,
    reduced_motion: bool,
    now: f64,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            setup: None,
            width: crate::LINT_VIEWPORT.0,
            height: crate::LINT_VIEWPORT.1,
            scheme: "light".to_string(),
            text_scale: 1.0,
            reduced_motion: false,
            now: 0.0,
        }
    }
}

impl PreviewOptions {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "width": self.width,
            "height": self.height,
            "scheme": self.scheme,
            "text-scale": self.text_scale,
            "reduced-motion": self.reduced_motion,
            "now": self.now,
        })
    }
}

/// Multi-file preview listing without executing layout (`contract previews <entry> --json`).
pub fn previews_path_json(
    path: &Path,
    filter: Option<&str>,
    stdin_src: Option<&str>,
) -> Result<serde_json::Value, Vec<CompileError>> {
    let (file, srcs, app_root) = load_multifile(path, stdin_src, None)?;
    let items: Vec<serde_json::Value> = file
        .previews()
        .iter()
        .filter(|p| filter.is_none_or(|f| p.name.contains(f)))
        .map(|p| {
            let mut opts = serde_json::Map::new();
            for o in &p.options {
                let v = match &o.value {
                    Expr::Str(s, _) => serde_json::Value::String(s.clone()),
                    Expr::Number(n, _) => serde_json::json!(n),
                    Expr::Bool(b, _) => serde_json::Value::Bool(*b),
                    other => serde_json::Value::String(format!("{other:?}")),
                };
                opts.insert(o.name.clone(), v);
            }
            let components: Vec<String> = Node::walk(&p.body)
                .filter_map(|n| match n {
                    Node::Use { name, .. } => Some(name.clone()),
                    _ => None,
                })
                .collect();
            let provides: Vec<String> = p.provides.iter().map(|b| b.name.clone()).collect();
            serde_json::json!({
                "name": p.name,
                "file": file_for_span(&srcs, &app_root, p.span),
                "line": p.span.line,
                "options": opts,
                "provides": provides,
                "components": components,
            })
        })
        .collect();
    Ok(serde_json::json!({ "previews": items }))
}

/// Multi-file hostless preview verification (`contract previews <entry> --verify --json`).
///
/// Returns `{ "previews": [...], "ok": bool }`; each preview reports deterministic
/// scene facts (`node_count`, `a11y_tree`, `overflows`) and any option/compile/layout/a11y
/// diagnostics.
pub fn verify_previews_path_json(
    path: &Path,
    filter: Option<&str>,
    stdin_src: Option<&str>,
) -> Result<serde_json::Value, Vec<CompileError>> {
    let mut samples = Samples::new();
    let (file, srcs, app_root) = load_multifile(path, stdin_src, Some(&mut samples))?;
    let strings = crate::strings::load(&app_root, path)?;
    let mut normalized_base = file.clone();
    let _ = contract_syntax::normalize_merged(&mut normalized_base);
    let base_types = preview_types(&normalized_base, strings.clone());
    let mut results = Vec::new();
    let mut all_ok = true;
    // Each preview sizes the components that it draws.
    let mut written = file.clone();
    if let Some(app) = written.names.vnext_mut().unsized_app.take() {
        written.components = app.components;
        written.names.vnext_mut().previews = app.previews;
    }

    for (at, p) in written.previews().iter().enumerate() {
        if let Some(f) = filter {
            if !p.name.contains(f) {
                continue;
            }
        }
        let item = verify_one_preview(
            || match samples.remove(&at) {
                Some(sample) => sample,
                None => {
                    let mut sample = build_preview_file((&file, &written), base_types.as_ref(), p);
                    crate::dials::preview(&file, &mut sample);
                    contract_syntax::normalize_merged(&mut sample).map_err(|e| vec![e.into()])?;
                    contract_types::stores::type_injects(&mut sample);
                    Ok(sample)
                }
            },
            strings.clone(),
            &srcs,
            &app_root,
            p,
        );
        if item["status"].as_str() != Some("ok") {
            all_ok = false;
        }
        results.push(item);
    }

    Ok(serde_json::json!({
        "previews": results,
        "ok": all_ok,
    }))
}

fn load_multifile(
    path: &Path,
    stdin_src: Option<&str>,
    samples: Option<&mut Samples>,
) -> Result<(File, crate::sources::Sources, std::path::PathBuf), Vec<CompileError>> {
    let src = match stdin_src {
        Some(s) => s.to_string(),
        None => std::fs::read_to_string(path).map_err(|e| {
            vec![CompileError {
                pass: "use",
                id: "contract-unreadable".into(),
                message: format!("{}: {e}", path.display()),
                span: Span::default(),
                file: Some(path.into()),
                related: Box::new([]),
            }]
        })?,
    };
    let app_root = crate::app_root(path)?;
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let overlays: Vec<(std::path::PathBuf, String)> = if stdin_src.is_some() {
        if canonical == path {
            vec![(path.to_path_buf(), src.clone())]
        } else {
            vec![(canonical, src.clone()), (path.to_path_buf(), src.clone())]
        }
    } else {
        Vec::new()
    };

    let mut cx = crate::cx::CompileCx::empty();
    // A screen's own file draws with the design of the app around it.
    cx.design_app = Some(app_root.join("app.contract")).filter(|app| app.is_file());
    for (p, t) in overlays {
        cx.contract_overlays.insert(p, Arc::<str>::from(t));
    }
    let mut refused = crate::sources::Refused::default();
    let (file, srcs) = crate::sources::load_partial_with_sources(
        &mut cx,
        path,
        &src,
        &app_root,
        &mut refused,
        samples,
    );
    let file = file?;
    if !refused.errors.is_empty() {
        return Err(refused.errors);
    }
    Ok((file, srcs, app_root))
}

fn file_for_span(srcs: &crate::sources::Sources, app_root: &Path, span: Span) -> String {
    srcs.paths()
        .get(span.source_id as usize)
        .map(|p| {
            p.strip_prefix(app_root)
                .map(|r| r.to_string_lossy().to_string())
                .unwrap_or_else(|_| p.to_string_lossy().to_string())
        })
        .unwrap_or_default()
}

/// A memory fixture runs in the selected Swift provider's process.
pub fn memory_setup(value: &str) -> Option<&str> {
    value.strip_suffix(":memory")
}

fn valid_setup(value: &str) -> bool {
    let value = memory_setup(value).unwrap_or(value);
    let Some((module, function)) = value.split_once('/') else {
        return false;
    };
    !module.is_empty()
        && module
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && function.starts_with(|c: char| c.is_ascii_alphabetic())
        && function
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn parse_preview_options<T>(
    p: &PreviewDecl,
    diagnostic: impl Fn(&str, &str, Span) -> T,
) -> (PreviewOptions, Vec<T>) {
    let mut opts = PreviewOptions::default();
    let mut diags = Vec::new();
    for attr in &p.options {
        match attr.name.as_str() {
            "setup" => match &attr.value {
                Expr::Str(s, _) if opts.setup.is_none() && valid_setup(s) => {
                    opts.setup = Some(Box::new((s.clone(), attr.span)))
                }
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "Give setup once as `setup=\"words/threeWords\"` for modules/words/previews/threeWords.swift.",
                    attr.span,
                )),
            },
            "width" => match &attr.value {
                Expr::Number(n, _) if n.is_finite() && *n > 0.0 => opts.width = *n as f32,
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `width` must be a finite positive number",
                    attr.span,
                )),
            },
            "height" => match &attr.value {
                Expr::Number(n, _) if n.is_finite() && *n > 0.0 => opts.height = *n as f32,
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `height` must be a finite positive number",
                    attr.span,
                )),
            },
            "scheme" => match &attr.value {
                Expr::Str(s, _) if matches!(s.as_str(), "light" | "dark") => {
                    opts.scheme = s.clone()
                }
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `scheme` must be `\"light\"` or `\"dark\"`",
                    attr.span,
                )),
            },
            "text-scale" => match &attr.value {
                Expr::Number(n, _) if n.is_finite() && *n > 0.0 => opts.text_scale = *n,
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `text-scale` must be a finite positive number",
                    attr.span,
                )),
            },
            "reduced-motion" => match &attr.value {
                Expr::Bool(b, _) => opts.reduced_motion = *b,
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `reduced-motion` must be a boolean (`true` or `false`)",
                    attr.span,
                )),
            },
            "now" => match &attr.value {
                Expr::Number(n, _) if exact_core_plan::live_time::instant(*n) => opts.now = *n,
                _ => diags.push(diagnostic(
                    "preview-invalid-option",
                    "preview option `now` must be Unix milliseconds in years 1 through 9999",
                    attr.span,
                )),
            },
            other => diags.push(diagnostic(
                "preview-unknown-option",
                &format!(
                    "unknown preview option `{other}`: expected `width`, `height`, `scheme`, `text-scale`, `reduced-motion`, `setup`, or `now`"
                ),
                attr.span,
            )),
        }
    }
    (opts, diags)
}

fn preview_diag(id: &str, message: &str, span: Span) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "message": message,
        "line": span.line,
        "col": span.col,
    })
}

fn verify_one_preview(
    sample: impl FnOnce() -> Result<File, Vec<CompileError>>,
    strings: Option<Arc<Strings>>,
    srcs: &crate::sources::Sources,
    app_root: &Path,
    p: &PreviewDecl,
) -> serde_json::Value {
    let file_str = file_for_span(srcs, app_root, p.span);
    let (opts, mut diags) = parse_preview_options(p, preview_diag);
    if !diags.is_empty() {
        return serde_json::json!({
            "name": p.name,
            "file": file_str,
            "line": p.span.line,
            "options": opts.to_json(),
            "status": "error",
            "diagnostics": diags,
            "node_count": 0,
            "a11y_tree": [],
            "overflows": [],
        });
    }

    let plan = sample()
        .map_err(|all| all.into_iter().map(|e| srcs.resolve(e)).collect())
        .and_then(|sample| compile_preview_plan(&sample, srcs, app_root, strings));
    let plan = match plan {
        Ok(plan) => plan,
        Err(errs) => {
            for e in errs {
                diags.push(serde_json::json!({
                    "id": e.id,
                    "message": e.message,
                    "line": e.span.line,
                    "col": e.span.col,
                }));
            }
            return serde_json::json!({
                "name": p.name,
                "file": file_str,
                "line": p.span.line,
                "options": opts.to_json(),
                "status": "error",
                "diagnostics": diags,
                "node_count": 0,
                "a11y_tree": [],
                "overflows": [],
            });
        }
    };

    let viewport = Viewport {
        preferences: Preferences {
            dark: opts.scheme == "dark",
            reduced_motion: opts.reduced_motion,
            ..Preferences::default()
        },
        ..Viewport::sized(opts.width as f64, opts.height as f64)
    };
    let mut runner = match BakedSession::boot(
        plan,
        InertPreviewData,
        BootOptions {
            viewport,
            url: "/".into(),
            ..BootOptions::default()
        },
    ) {
        Ok(r) => r,
        Err(e) => {
            diags.push(preview_diag(
                "preview-boot",
                &format!("preview failed to boot: {e:?}"),
                p.span,
            ));
            return serde_json::json!({
                "name": p.name,
                "file": file_str,
                "line": p.span.line,
                "options": opts.to_json(),
                "status": "error",
                "diagnostics": diags,
                "node_count": 0,
                "a11y_tree": [],
                "overflows": [],
            });
        }
    };

    if let Err(e) = runner.set_time(opts.now, 0.0) {
        diags.push(preview_diag(
            "preview-clock",
            &format!("failed to set deterministic preview clock: {e:?}"),
            p.span,
        ));
    }
    if (opts.text_scale - 1.0).abs() > f64::EPSILON {
        if let Err(e) = runner.set_root_font_size(16.0 * opts.text_scale) {
            diags.push(preview_diag(
                "preview-text-scale",
                &format!("failed to apply preview text-scale: {e:?}"),
                p.span,
            ));
        }
    }

    if let Some(line) = runner.journal().find(|l| l.contains(" trapped Trap(")) {
        diags.push(preview_diag("bake-binding-trap", line, p.span));
    }

    if let Err(err) = crate::lint_at(&mut runner, (opts.width, opts.height), true) {
        match err {
            crate::BakeError::Lint { id, message, .. } => {
                diags.push(preview_diag(id, &message, p.span));
            }
            other => {
                diags.push(preview_diag("preview-lint", &format!("{other:?}"), p.span));
            }
        }
    }

    let ids = runner.preorder_ids();
    let node_count = ids.len();
    let (a11y_tree, a11y_diags) = inspect_a11y(&runner, &ids, p.span);
    diags.extend(a11y_diags);
    let overflows = inspect_overflows(&runner, &ids, opts.width);

    let status = if diags.is_empty() { "ok" } else { "error" };
    serde_json::json!({
        "name": p.name,
        "file": file_str,
        "line": p.span.line,
        "options": opts.to_json(),
        "status": status,
        "diagnostics": diags,
        "node_count": node_count,
        "a11y_tree": a11y_tree,
        "overflows": overflows,
    })
}

/// Keep the app's providers and appearance. Only the app root owns these bindings.
pub(crate) fn isolate(manifest: &mut crate::Manifest) {
    if let Some(app) = manifest.json.as_object_mut() {
        for key in [
            "event_streams",
            "dataActor",
            "background_tasks",
            "quiet_push_when_shown",
            "notification_actions",
            "shortcuts",
            "intents",
        ] {
            app.remove(key);
        }
    }
    if let Some(mac) = manifest
        .json
        .pointer_mut("/host/macos")
        .and_then(|m| m.as_object_mut())
    {
        for key in [
            "workspace",
            "store",
            "storeSources",
            "mcpHttp",
            "mcpRelay",
            "document",
        ] {
            mac.remove(key);
        }
    }
}

/// The launcher keeps only explicit overrides. An omitted option follows the window,
/// even if the verifier supplies a deterministic default for it.
#[derive(Clone)]
pub struct PreviewLaunch {
    /// A Swift fixture relative to its module, and where the example names it.
    pub(crate) setup: Option<Box<(String, Span)>>,
    /// A fixed instant belongs to the launch. Changing it starts a new sample.
    pub now: Option<f64>,
    /// Validated overrides for the preview window.
    pub display: serde_json::Value,
}

impl PreviewLaunch {
    /// The Swift fixture, relative to its module.
    pub fn setup(&self) -> Option<&str> {
        self.setup.as_deref().map(|(name, _)| name.as_str())
    }
}

/// Select before platform pruning and sizing so only the sample sizes its children.
pub(crate) fn select(
    (file, written): (&File, Option<&File>),
    name: &str,
    strings: Option<Arc<Strings>>,
    target: Option<&str>,
    prepare: impl FnOnce(&mut File) -> Result<(), Vec<CompileError>>,
) -> Result<(File, Box<PreviewLaunch>), Vec<CompileError>> {
    use crate::sources::name_error;
    let mut matches = file.previews().iter().filter(|p| p.name == name);
    let Some(p) = matches.next() else {
        let names = file
            .previews()
            .iter()
            .map(|p| format!("{:?}", p.name))
            .collect::<Vec<_>>();
        let remedy = if names.is_empty() {
            "Declare a preview in the app or an imported file.".to_owned()
        } else {
            format!("Choose one of {}.", names.join(", "))
        };
        return Err(vec![name_error(
            "preview-name",
            format!("No preview named {name:?}. {remedy}"),
            file.previews()
                .first()
                .map(|p| p.span)
                .or_else(|| file.components.first().map(|c| c.span))
                .unwrap_or_default(),
        )]);
    };
    if let Some(other) = matches.next() {
        return Err(vec![name_error(
            "preview-name",
            format!("More than one preview is named {name:?}. Give each a unique name."),
            other.span,
        )]);
    }
    let (options, diagnostics) = parse_preview_options(p, |id, message, span| {
        name_error(id, message.to_owned(), span)
    });
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    if options.setup.is_some() && !matches!(target, Some("macos" | "ios")) {
        return Err(vec![name_error(
            "preview-invalid-option",
            "Swift preview setup requires exact dev ios --preview on a Simulator or exact dev macos --preview. Remove setup to use sample props on this host.".into(),
            p.span,
        )]);
    }
    let mut base = file.clone();
    prepare(&mut base)?;
    let types = preview_types(&base, strings);
    let mut display = options.to_json();
    display
        .as_object_mut()
        .unwrap()
        .retain(|key, _| key != "now" && p.options.iter().any(|option| option.name == *key));
    Ok((
        build_preview_file((&base, sample_source(file, written, p)), types.as_ref(), p),
        Box::new(PreviewLaunch {
            now: p
                .options
                .iter()
                .any(|option| option.name == "now")
                .then_some(options.now),
            setup: options.setup,
            display,
        }),
    ))
}

fn preview_types(base: &File, strings: Option<Arc<Strings>>) -> Option<Types> {
    contract_types::check_all(base, false, style, strings)
        .ok()
        .map(contract_lower::preview_types)
}

/// The previews that give a store, by their places in the file, each as an app of its own that is
/// ready to check.
pub(crate) type Samples = BTreeMap<usize, Result<File, Vec<CompileError>>>;

/// The program before its stores are lifted, if a preview gives one: the root of that preview
/// owns the store, and takes the members as any component does.
pub(crate) fn store_source(file: &File) -> Option<Box<File>> {
    let gives = file.previews().iter().any(|p| gives_store(file, p));
    gives.then(|| Box::new(file.clone()))
}

fn gives_store(file: &File, p: &PreviewDecl) -> bool {
    p.provides.iter().any(|b| preview_store(file, b).is_some())
}

/// What the sample of `p` is made from: `written`, which [`store_source`] kept, if it gives a store.
fn sample_source<'a>(file: &'a File, written: Option<&'a File>, p: &PreviewDecl) -> &'a File {
    written.filter(|w| gives_store(w, p)).unwrap_or(file)
}

/// Each preview of `written` that gives a store, which `prepare` takes through the passes of the
/// loader as it took the app, `file`.
pub(crate) fn samples(
    (file, written): (&File, &File),
    strings: Option<Arc<Strings>>,
    prepare: impl Fn(&mut File) -> Result<(), Vec<CompileError>>,
) -> Samples {
    let types = preview_types(file, strings);
    let previews = written.previews().iter().enumerate();
    previews
        .filter(|(_, p)| gives_store(written, p))
        .map(|(at, p)| {
            let mut sample = build_preview_file((file, written), types.as_ref(), p);
            let prepared = prepare(&mut sample);
            (at, prepared.map(|()| sample))
        })
        .collect()
}

/// Synthesize a throwaway root component (`__PreviewRoot`) wrapping `p.body` and `p.provides`,
/// supplying noop action stubs for any omitted `action(...)` props/injects and neutralizing
/// route-only `chrome` refusals. `base_file` answers for the types, and `written` has the
/// components with their calls' styles.
fn build_preview_file(
    (base_file, written): (&File, &File),
    base_types: Option<&Types>,
    p: &PreviewDecl,
) -> File {
    let mut synth = written.clone();
    synth.names.authored_root = Some(base_file.authored_root().span);
    let mut stub_actions: Vec<Action> = Vec::new();
    let mut provides = Vec::new();
    let mut owned = Vec::new();
    for binding in &p.provides {
        if let Some(used) = preview_store(written, binding) {
            owned.push(used);
        } else {
            provides.push(binding.clone());
        }
    }
    let values = provides.len();
    let mut body = p.body.clone();

    fill_omitted_action_props(
        base_file,
        base_types,
        &mut body,
        &mut stub_actions,
        &mut provides,
        &mut Vec::new(),
    );

    let authored = values..provides.len();
    // Bind stores after the fallback actions. Each expands to several bindings.
    provides.extend(owned.iter().map(|used| contract_syntax::Binding {
        name: used.alias.clone(),
        expr: Expr::Ident(used.alias.clone(), used.span),
        span: used.span,
    }));

    // A preview shows one page. In a component's own file `base_file` takes the component for the
    // root, so it cannot tell whether the component asks.
    provides.push(contract_syntax::Binding {
        name: visit_visible::VISIT_VISIBLE_INPUT.into(),
        expr: Expr::Bool(true, p.span),
        span: p.span,
    });

    let vn = synth.names.vnext_mut();
    vn.asserts.clear();
    vn.assert_scenarios.clear();
    vn.previews.clear();
    vn.app = None;
    vn.chrome.clear();
    vn.preview_fallbacks = authored;

    // Keep only components transitively referenced by `p.body` so the app's original
    // root (which may own `resource`s, `mutation`s, `task`s, and `routes`) does not fail
    // child-component rules when `__PreviewRoot` is inserted at index 0.
    let mut needed: BTreeSet<String> = BTreeSet::new();
    let mut worklist: Vec<String> = Node::walk(&body)
        .filter_map(|n| match n {
            Node::Use { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    while let Some(cname) = worklist.pop() {
        if !needed.insert(cname.clone()) {
            continue;
        }
        if let Some(c) = base_file.components.iter().find(|c| c.name == cname) {
            for n in Node::walk(&c.view) {
                if let Node::Use { name, .. } = n {
                    if !needed.contains(name) {
                        worklist.push(name.clone());
                    }
                }
            }
        }
    }
    synth
        .components
        .retain(|c| needed.contains(&c.name) || c.stores.declared);
    let routes = synth.routes.take();
    synth.tests.clear();
    synth.properties.clear();

    let root_resources = base_file
        .media_viewport()
        .map(|(_, r)| r.clone())
        .into_iter()
        .collect();

    let root = Component {
        name: "__PreviewRoot".to_string(),
        props: Vec::new(),
        binding: None,
        injects: Vec::new(),
        provides,
        exposes: Vec::new(),
        slot: false,
        unnamed_slot: false,
        states: Vec::new(),
        persist: Vec::new(),
        derives: Vec::new(),
        resources: root_resources,
        mutations: Vec::new(),
        actions: stub_actions,
        tasks: Vec::new(),
        sequences: Vec::new(),
        tools: Vec::new(),
        requires: Vec::new(),
        properties: Vec::new(),
        view: body,
        params: Default::default(),
        anatomy: Default::default(),
        members: Default::default(),
        stores: contract_syntax::stores::Stores {
            owned,
            ..Default::default()
        },
        span: p.span,
    };
    synth.components.insert(0, root);
    // Keep the previewed screen's router binding and split rules. The app's
    // shell, guards and other screens are outside this preview.
    if let Some(mut routes) = routes.filter(|_| {
        let calls = contract_syntax::scope::calls(&mut synth);
        ["splitCollapsed", "paneHidden", "showPane", "hidePane"]
            .iter()
            .any(|name| calls.contains(*name) && !synth.fns.iter().any(|f| f.name == *name))
    }) {
        routes.fields.clear();
        for row in &mut routes.rows {
            row.guard = None;
            row.fields.retain(|f| {
                matches!(
                    f.name.as_str(),
                    "width" | "minWidth" | "minPane" | "maxPane"
                )
            });
        }
        synth.routes = Some(routes);
    }
    synth
}

fn fill_omitted_action_props<'a>(
    base_file: &'a File,
    base_types: Option<&Types>,
    nodes: &mut [Node],
    stub_actions: &mut Vec<Action>,
    provides: &mut Vec<contract_syntax::Binding>,
    slots: &mut Vec<&'a contract_syntax::Binding>,
) {
    for node in nodes {
        let mut exposes = &[][..];
        if let Node::Use {
            name, args, span, ..
        } = node
        {
            if let Some(target_c) = base_file.components.iter().find(|c| c.name == *name) {
                exposes = &target_c.exposes;
                let target_t =
                    base_types.and_then(|t| t.components.iter().find(|c| c.name == *name));
                for (i, param) in target_c.props.iter().chain(&target_c.injects).enumerate() {
                    let ty = target_t.and_then(|t| t.props.get(i));
                    if !matches!(param.ty, Some(TypeExpr::Action(..)))
                        && !matches!(ty, Some(Ty::Action(_)))
                    {
                        continue;
                    }
                    let inject = i >= target_c.props.len();
                    let supplied = if inject {
                        slots.iter().any(|b| b.name == param.name)
                            || provides.iter().any(|b| b.name == param.name)
                            || param.name.contains('.')
                    } else {
                        args.iter().any(|a| a.name == param.name)
                    };
                    if supplied {
                        continue;
                    }
                    let stub = format!("__preview_noop_{}", stub_actions.len());
                    stub_actions.push(Action {
                        name: stub.clone(),
                        params: stub_params_for_action(param.ty.as_ref(), ty, *span),
                        requires: Vec::new(),
                        body: Vec::new(),
                        span: *span,
                    });
                    let value = Expr::Ident(stub, *span);
                    if inject {
                        provides.push(contract_syntax::Binding {
                            name: param.name.clone(),
                            expr: value,
                            span: *span,
                        });
                    } else {
                        args.push(Attr {
                            name: param.name.clone(),
                            value,
                            written: false,
                            span: *span,
                        });
                    }
                }
            }
        }
        for child in node.child_lists_mut().flatten() {
            let depth = slots.len();
            if !matches!(child, Node::Section { .. }) {
                slots.extend(exposes);
            }
            fill_omitted_action_props(
                base_file,
                base_types,
                std::slice::from_mut(child),
                stub_actions,
                provides,
                slots,
            );
            slots.truncate(depth);
        }
    }
}

fn stub_params_for_action(
    declared: Option<&TypeExpr>,
    inferred: Option<&Ty>,
    span: Span,
) -> Vec<Param> {
    if let Some(TypeExpr::Action(Some(tys), _)) = declared {
        return tys
            .iter()
            .enumerate()
            .map(|(i, ty)| Param {
                name: format!("_p{i}"),
                ty: Some(ty.clone()),
                span,
            })
            .collect();
    }
    if let Some(Ty::Action(Some(tys))) = inferred {
        return tys
            .iter()
            .enumerate()
            .filter_map(|(i, ty)| {
                contract_types::stores::written(ty, span).map(|te| Param {
                    name: format!("_p{i}"),
                    ty: Some(te),
                    span,
                })
            })
            .collect();
    }
    Vec::new()
}

fn compile_preview_plan(
    sample: &File,
    srcs: &crate::sources::Sources,
    app_root: &Path,
    strings: Option<Arc<Strings>>,
) -> Result<exact_plan::Plan, Vec<CompileError>> {
    crate::lowered::or_keyed(sample, |file| {
        let checked =
            contract_types::check_all(file, false, style, strings.clone()).map_err(|errs| {
                errs.into_iter()
                    .map(|e| srcs.resolve(CompileError::from(e)))
                    .collect::<Vec<_>>()
            })?;
        let analyzed = contract_analyze::check_all(&checked).map_err(|errs| {
            errs.into_iter()
                .map(|e| srcs.resolve(CompileError::from(e)))
                .collect::<Vec<_>>()
        })?;
        let (plan, _) = contract_lower::lower_all(
            &checked,
            &analyzed,
            Some(app_root),
            contract_lower::CaptureSites::None,
            contract_lower::Profile::Web,
            None,
        )
        .map_err(|errs| {
            errs.into_iter()
                .map(|e| srcs.resolve(CompileError::from(e)))
                .collect::<Vec<_>>()
        })?;
        Ok(plan)
    })
}

fn read_text_runs(tree: &StyleTree, id: ViewId) -> String {
    let mut out = String::new();
    let Some(node) = tree.node(id) else {
        return out;
    };
    if let Some(t) = node.props.str(PropId::Text) {
        out.push_str(t);
    }
    for child in node.children() {
        if tree
            .node(child)
            .is_some_and(|c| c.node_type == NodeType::Text)
        {
            out.push_str(&read_text_runs(tree, child));
        }
    }
    out
}

fn inspect_a11y(
    runner: &BakedSession,
    ids: &[ViewId],
    preview_span: Span,
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let tree_nodes = runner.tree();
    let mut tree = Vec::new();
    let mut diags = Vec::new();
    for &id in ids {
        let Some(node) = tree_nodes.node(id) else {
            continue;
        };
        if is_hidden(tree_nodes, node) {
            continue;
        }
        let frame = runner.frame(id);
        let role = node
            .props
            .str(PropId::AccessibilityRole)
            .map(str::to_string);
        let test_id = node.props.str(PropId::TestId).map(str::to_string);
        let explicit_label = node
            .props
            .str(PropId::AccessibilityLabel)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let text_label = match node.node_type {
            NodeType::Text => {
                let s = read_text_runs(tree_nodes, node.id);
                (!s.trim().is_empty()).then_some(s)
            }
            _ => {
                let s = collect_descendant_text(tree_nodes, node.id);
                (!s.trim().is_empty()).then_some(s)
            }
        };
        let label = explicit_label
            .clone()
            .or_else(|| {
                node.props
                    .str(PropId::Title)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
            })
            .or_else(|| {
                node.props
                    .str(PropId::Placeholder)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
            })
            .or(text_label);

        let interactive = matches!(node.node_type, NodeType::Pressable | NodeType::TextInput)
            || (node.node_type == NodeType::Control
                && matches!(
                    node.props.str(PropId::Type),
                    Some("button" | "checkbox" | "radio" | "range" | "switch" | "select")
                ))
            || matches!(
                role.as_deref(),
                Some("button" | "link" | "tab" | "radio" | "checkbox")
            );

        if interactive && label.is_none() {
            let at = test_id
                .as_deref()
                .map(|t| format!("`{}` testId=\"{t}\"", node.node_type.name()))
                .unwrap_or_else(|| format!("`{}` #{}", node.node_type.name(), node.id));
            diags.push(preview_diag(
                "preview-a11y-empty-label",
                &format!(
                    "{at} has no accessible label (no text, `aria-label`, or `a11y-merge=true` content)"
                ),
                preview_span,
            ));
        }

        if interactive
            || role.is_some()
            || explicit_label.is_some()
            || test_id.is_some()
            || node.node_type == NodeType::Text
        {
            tree.push(serde_json::json!({
                "type": node.node_type.name(),
                "role": role,
                "testId": test_id,
                "label": label,
                "frame": {
                    "x": round1(frame.x),
                    "y": round1(frame.y),
                    "w": round1(frame.width),
                    "h": round1(frame.height),
                },
            }));
        }
    }
    (tree, diags)
}

fn collect_descendant_text(tree: &StyleTree, id: ViewId) -> String {
    let mut parts = Vec::new();
    let mut stack = vec![id];
    while let Some(cur) = stack.pop() {
        let Some(node) = tree.node(cur) else {
            continue;
        };
        if cur != id && is_hidden(tree, node) {
            continue;
        }
        if node.node_type == NodeType::Text {
            let t = read_text_runs(tree, cur);
            if !t.trim().is_empty() {
                parts.push(t.trim().to_string());
            }
            continue;
        }
        if cur != id {
            if let Some(lbl) = node
                .props
                .str(PropId::AccessibilityLabel)
                .filter(|s| !s.trim().is_empty())
            {
                parts.push(lbl.trim().to_string());
                continue;
            }
        }
        let mut kids = node.children();
        kids.reverse();
        stack.extend(kids);
    }
    parts.join(" ")
}

fn inspect_overflows(
    runner: &BakedSession,
    ids: &[ViewId],
    viewport_width: f32,
) -> Vec<serde_json::Value> {
    let tree = runner.tree();
    let mut overflows = Vec::new();
    for &id in ids {
        let Some(node) = tree.node(id) else {
            continue;
        };
        if is_hidden(tree, node) || inside_scroll(tree, node) {
            continue;
        }
        let frame = runner.frame(id);
        let right = frame.x + frame.width;
        if right > viewport_width + 1.0 && frame.width > 0.0 {
            let test_id = node.props.str(PropId::TestId).map(str::to_string);
            overflows.push(serde_json::json!({
                "type": node.node_type.name(),
                "testId": test_id,
                "right": round1(right),
                "viewportWidth": round1(viewport_width),
            }));
        }
    }
    overflows
}

fn inside_scroll(tree: &StyleTree, node: StyleNodeRef<'_>) -> bool {
    let mut at = node.parent.and_then(|p| tree.node(p));
    while let Some(n) = at {
        if matches!(n.node_type, NodeType::ScrollView | NodeType::List) {
            return true;
        }
        at = n.parent.and_then(|p| tree.node(p));
    }
    false
}

fn is_hidden(tree: &StyleTree, node: StyleNodeRef<'_>) -> bool {
    let mut at = Some(node);
    while let Some(n) = at {
        if matches!(n.style.display, Display::None) {
            return true;
        }
        at = n.parent.and_then(|p| tree.node(p));
    }
    false
}

fn round1(v: f32) -> f64 {
    ((v as f64) * 10.0).round() / 10.0
}
