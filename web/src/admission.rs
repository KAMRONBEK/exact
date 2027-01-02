#[path = "auth.rs"]
pub(crate) mod auth;
#[path = "clock.rs"]
pub(crate) mod clock;

use crate::plan::Plan;
use exact_diag::Diagnostic;
use std::path::Path;

use crate::{
    diagnostic::{input_error, refusal, unsupported, STATIC},
    provenance,
};

/// Check the browser test hint against the compiled app, without publishing routes.
pub fn test_sources_build(app: &Path, plan: &exact_plan::Plan, map: &contract::SourceMap) -> bool {
    use crate::app_data::{self, Input};

    let Some((manifest, _)) = map.admitted_manifest() else {
        return false;
    };
    if !manifest.declared
        || (!app.join("app.ts").is_file() && !crate::app_data::code::has_app_rs(app))
    {
        return false;
    }
    let Ok(root) = app.canonicalize() else {
        return false;
    };
    let mut resolve = |path: &Path| path.canonicalize();
    let mut compiled = plan.clone();
    let manifest = &manifest.json;
    match app_data::specialize(
        &mut compiled,
        map,
        &root,
        manifest,
        true,
        true,
        true,
        None,
        None,
        &mut resolve,
        None,
    ) {
        Ok(Some(Input::TypeScript(inputs, module))) => {
            // Local imports have already been checked against their generated interfaces.
            module.checked_by_bundler()
                || matches!(
                    app_data::types::check(&root, plan, map, &inputs, None, None),
                    Ok(None)
                )
        }
        Ok(Some(Input::AppCode {
            ts_inputs,
            ts_sources,
            direct,
            module,
            ..
        })) => {
            ts_inputs.is_empty()
                || module.checked_by_bundler()
                || matches!(
                    app_data::types::check(
                        &root,
                        plan,
                        map,
                        &ts_inputs,
                        Some(&ts_sources),
                        direct.as_ref(),
                    ),
                    Ok(None)
                )
        }
        Ok(Some(Input::Owned(_))) => crate::modules::Modules::init(
            manifest,
            &mut Plan::new(&compiled),
            map,
            &root,
            &mut Default::default(),
            &mut Default::default(),
            &mut resolve,
        )
        .is_ok(),
        _ => false,
    }
}

/// Check a saved or unsaved Contract entry with the web publisher.
pub fn check_source(entry: &Path, source: &str) -> Vec<Diagnostic> {
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(entry, source);
    check_session(entry, &mut session)
}

/// Run web admission against the editor's entry and imported buffers. The development page keeps
/// parts that a release leaves out, so it can refuse an app that a release accepts.
pub fn check_session(entry: &Path, session: &mut contract::CompileSession) -> Vec<Diagnostic> {
    check_session_with_jobs(entry, session, &Default::default())
}

/// Limit concurrent work for both checks, counting the caller.
pub fn check_session_with_jobs(
    entry: &Path,
    session: &mut contract::CompileSession,
    jobs: &crate::CheckJobs,
) -> Vec<Diagnostic> {
    let refused = |finding: &Diagnostic| finding.severity == exact_diag::Severity::Error;
    let mut app_code = crate::app_data::code::Cache::default();
    let mut findings = check_build(entry, session, false, jobs, &mut app_code);
    if !findings.iter().any(refused) {
        findings.extend(
            check_build(entry, session, true, jobs, &mut app_code)
                .into_iter()
                .filter(refused),
        );
    }
    findings
}

/// The findings of a build with these options, without its output. The steps that a check skips,
/// such as whether each route in `web_routes.separate` loads alone, are left to the build.
pub fn check_options(options: &crate::Build) -> Vec<Diagnostic> {
    let mut census = crate::census::Census::default();
    census.check_only = true;
    census.offline = true;
    match crate::prepare_checked(options, &mut census, None) {
        Ok(prepared) => prepared.warnings,
        Err(errors) => errors,
    }
}

/// Compile for one of the two checks. They compile differently, so neither can take the plan that
/// the session keeps of the other, and in a large app it is as large as the one checked here.
fn compile_checked(
    session: &mut contract::CompileSession,
    entry: &Path,
    development: bool,
) -> Result<crate::build_prepare::Compiled, Vec<contract::CompileError>> {
    let compiled = session.compile_path_mapped_with_omissions(entry, development);
    session.forget_plan();
    compiled
}

fn check_build(
    entry: &Path,
    session: &mut contract::CompileSession,
    development: bool,
    jobs: &crate::CheckJobs,
    app_code: &mut crate::app_data::code::Cache,
) -> Vec<Diagnostic> {
    let app = entry.parent().unwrap_or(Path::new("."));
    // The publisher uses a canonical root. The overlay itself may not exist on disk.
    let root = app.canonicalize().unwrap_or_else(|_| app.to_owned());
    let path = entry.file_name().map(|name| root.join(name));
    let entry = path.as_deref().unwrap_or(entry);
    let compiled = match compile_checked(session, entry, development) {
        Ok(compiled) => compiled,
        Err(errors) => {
            return errors
                .into_iter()
                .map(|e| crate::diagnostic::compiler_refusal(e, entry, &root, Some(session)))
                .collect()
        }
    };
    let options = crate::Build {
        app: root.clone(),
        out: Default::default(),
        development,
        fragment: None,
    };
    let mut census = crate::census::Census::default();
    census.check_only = true;
    // Reuse request preparation on the release publication, including editor overlays.
    if !development
        && compiled
            .0
            .routes
            .iter()
            .any(|r| r.render == exact_plan::RenderPolicy::Request)
    {
        census.prepare_requests = Some(Default::default());
    }
    census.dev_previews = true;
    census.jobs = jobs.clone();
    census.app_code = Some(std::mem::take(app_code));
    let mut installed = None;
    let prepared = crate::build_prepare::prepare_mapped(
        &options,
        &mut census,
        Some(&compiled),
        &mut installed,
    );
    let map = installed.as_ref().unwrap_or(&compiled.1);
    *app_code = census.app_code.unwrap_or_default();
    let mut findings = match prepared {
        Err(errors) => errors,
        Ok(prepared) => prepared
            .warnings
            .into_iter()
            .filter(|w| {
                w.id == crate::app_data::types::SKIPPED.name
                    || w.id == crate::diagnostic::SHARE_TARGET.name
                    || w.id == crate::diagnostic::MOTION_IGNORED.name
                    || w.id == crate::diagnostic::REPEATED_SHEET.name
                    || w.id == crate::diagnostic::CANVAS_KEYBOARD.name
                    || w.id == crate::diagnostic::BUTTON_STYLE.name
                    || w.id == crate::diagnostic::SHAKE_OFF.name
                    || w.id == crate::diagnostic::KEPT_OFF.name
            })
            .collect(),
    };
    if exact_core_plan::host_facts::reads_frames(&compiled.0) {
        let note = Diagnostic::new(
            exact_diag::ids::CHECK_WARNING,
            contract::frame_counts_note("web"),
        );
        findings.push(note.actual(exact_plan::FRAMES));
    }
    let manifest = compiled.1.admitted_manifest();
    if manifest.is_some_and(|(manifest, _)| manifest.json["multiTouchWorlds"].get(0).is_some()) {
        let message = "`multiTouchWorlds` in app.json has no effect on web. Set `multiTouch: true` in the game's page.mjs for the web.";
        let warning = Diagnostic::new(exact_diag::ids::CHECK_WARNING, message);
        findings.push(warning.actual("multiTouchWorlds"));
    }
    let refused = |finding: &Diagnostic| finding.severity == exact_diag::Severity::Error;
    if !findings.iter().any(refused) {
        findings.extend(inert_notes(&compiled.0, map, &root));
    }
    if findings.is_empty() {
        return findings;
    }

    // Published provenance includes the app directory. The check API returns
    // paths within the app, including sources supplied by an editor overlay.
    let parent = root.parent().unwrap_or(&root);
    let sources: std::collections::BTreeMap<_, _> = map
        .compiled_sources()
        .filter_map(|(file, _)| {
            Some((
                file.strip_prefix(parent).ok()?,
                file.strip_prefix(&root).ok()?,
            ))
        })
        .collect();
    for range in findings.iter_mut().flat_map(|f| {
        f.range
            .iter_mut()
            .chain(f.related.iter_mut().map(|r| &mut r.range))
    }) {
        if let Some(relative) = sources.get(Path::new(&range.file)) {
            range.file = relative.to_string_lossy().into_owned();
        }
    }
    findings
}

/// The elements whose native scroll drag handlers the page leaves out.
fn inert_notes(plan: &exact_plan::Plan, map: &contract::SourceMap, app: &Path) -> Vec<Diagnostic> {
    let mut notes = Vec::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        let handlers = &plan.handlers[node.handlers.start as usize..][..node.handlers.len as usize];
        for h in handlers {
            let message = match h.event {
                exact_plan::EventKind::Scrolldragstart => "The web does not send `scrolldragstart`, so this action never runs there. Use `scroll` for movement and `scrollend` when it stops. Only Android, standalone iOS apps and macOS report the start of a drag.",
                exact_plan::EventKind::Scrolldragend => "The web does not send `scrolldragend`, so this action never runs there. Use `scrollend` when movement stops, including momentum. Only Android, standalone iOS apps and macOS report release or cancellation.",
                _ => continue,
            };
            let mut note = Diagnostic::new(exact_diag::ids::CHECK_WARNING, message);
            note.range = crate::provenance::range(map, site, app).ok();
            notes.push(note);
        }
    }
    notes
}

enum Source<'a> {
    Node(usize),
    Declaration(&'a str),
}

pub(crate) fn authored_account(manifest: &serde_json::Value) -> Result<(), Box<Diagnostic>> {
    if let Some((message, fix)) = contract::Manifest::web_account_refusal(manifest) {
        return Err(unsupported(message, fix));
    }
    Ok(())
}

pub(crate) fn authored_data(manifest: &serde_json::Value) -> Result<(), Box<Diagnostic>> {
    if let Some(words) = manifest["data"].as_array() {
        for word in words.iter().filter_map(serde_json::Value::as_str) {
            crate::projection::props::data_name(word)
                .map_err(input_error("Rename the word in app.json and Contract"))?;
        }
    }
    Ok(())
}

pub(crate) fn snapshot_data(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    route: &str,
    map: &contract::SourceMap,
    app: &Path,
) -> Result<(), Box<Diagnostic>> {
    use crate::projection::props;

    let mut selected = Plan::new(plan);
    selected.facts.route_arms = Some(crate::regions::selection(plan, runner)).into();
    for (site, node) in plan.nodes.iter().enumerate() {
        if !crate::regions::included(&selected, node.parent, node.arm) {
            continue;
        }
        for binding in crate::plan::bindings(plan, &node).filter(props::dataset) {
            let diagnostic = |why: String| {
                let mut diagnostic = refusal(
                    STATIC,
                    why,
                    format!("Make the value constant here or remove {route:?} from web.url_states"),
                );
                diagnostic.range = provenance::range(map, site, app).ok();
                Box::new(diagnostic)
            };
            let words =
                crate::expr::dataset::snapshot_words(plan, binding.expr).map_err(|why| {
                    diagnostic(format!(
                        "Data attributes on snapshot route {route:?}: {why}"
                    ))
                })?;
            if !words.is_empty() {
                let words = words
                    .iter()
                    .map(|word| format!("{word:?}"))
                    .collect::<Vec<_>>();
                return Err(diagnostic(format!(
                    "{} on snapshot route {route:?} must be constant",
                    words.join(", "),
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn omit_native_hatch_props(plan: &mut exact_plan::Plan) {
    use crate::projection::props;
    use exact_kernel_style::PropId;
    use exact_plan::BindingKind;

    if plan.hatches.is_empty() {
        return;
    }
    let mut omitted = Vec::new();
    for node in plan.nodes.iter() {
        let hatch = crate::plan::bindings(plan, &node).find(props::hatch);
        if let Some(hatch) = hatch.filter(|h| {
            crate::plan::literal_string(plan, h.expr)
                .is_some_and(|word| !plan.handles_hatch(word, "web"))
        }) {
            for id in node.bindings.iter() {
                let binding = plan.binding(id);
                if binding.kind == BindingKind::Prop && binding.id == PropId::NativeViewProps as u16
                {
                    omitted.push((id, hatch));
                }
            }
        }
    }
    for (id, hatch) in omitted {
        // Keep binding indices stable for the source map and the other rows on the node.
        plan.bindings.to_mut()[id.0 as usize] = hatch;
    }
}

fn can_paint_progressive_blur(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_kernel_style::PropId;
    let Some(material) = crate::plan::first_prop(plan, node, PropId::BackgroundMaterial) else {
        return false;
    };
    if let Some(value) = crate::bindings::fixed_value(plan, material.expr) {
        return value.as_str() == Some("progressive-blur");
    }
    let mut scope = crate::expr::Scope::at_arm(plan, node.arm).typed_choices();
    scope.validate_only = true;
    let mut blur = false;
    // Leave an unbounded material to the material writer's own diagnostic.
    let values = crate::expr::finite(plan, material.expr, &scope, &mut |value| {
        blur |= value.as_str() == Some("progressive-blur");
        Ok(String::new())
    });
    values.is_err() || blur
}

fn authored_nodes(
    plan: &Plan,
    manifest: &serde_json::Value,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) {
    use crate::plan::{first_prop, scalar_literal};
    use crate::projection::props;
    use exact_kernel_style::{NodeType, PropId};
    let ids = crate::expr::Scope::proof_scan();
    let mut returns = None;
    for (site, node) in plan.view_nodes() {
        if exact_core_plan::native_tables::is_audio(plan, &node) {
            for (id, name) in [
                (PropId::StartTime, "startTime"),
                (PropId::EndTime, "endTime"),
            ] {
                if let Some(binding) = first_prop(plan, &node, id) {
                    let mut diagnostic = refusal(
                        STATIC,
                        format!("Audio `{name}` requires a standalone iOS app."),
                        format!("Remove `{name}` from the audio"),
                    );
                    diagnostic.range =
                        provenance::binding(map, site, &binding, app).map(|(_, range)| range);
                    census.record_refusal(format!("node:{site}:{name}"), diagnostic);
                }
            }
        }
        if let Some(binding) = first_prop(plan, &node, PropId::NavigationDetent) {
            if !exact_core_plan::native_tables::names_known_stops(plan, &node, &binding) {
                let mut diagnostic = refusal(
                    STATIC,
                    "`navigationDetent` names a height that the sheet’s route does not declare.",
                    "In every branch, name one or more heights of the route’s `detents`, spelled as there and each once",
                );
                diagnostic.range =
                    provenance::binding(map, site, &binding, app).map(|(_, range)| range);
                census.record_refusal(format!("node:{site}:navigationDetent"), diagnostic);
            }
        }
        if node.node_type == NodeType::TextInput as u8 {
            if let Err(why) = props::password_type(plan, site) {
                let mut diagnostic = refusal(
                    crate::diagnostic::INPUT,
                    why,
                    r#"Use a constant type or choose between "text" and "password""#,
                );
                diagnostic.range = first_prop(plan, &node, PropId::Type)
                    .and_then(|b| provenance::binding(map, site, &b, app).map(|(_, range)| range))
                    .or_else(|| provenance::range(map, site, app).ok());
                census.record_refusal(format!("node:{site}"), diagnostic);
            }
        }
        if node.node_type == NodeType::List as u8
            && first_prop(plan, &node, PropId::Virtualized)
                .and_then(|b| scalar_literal(plan, b.expr))
                == Some(exact_plan::Value::Bool(true))
            && crate::css_sheet::fixed_ancestors(plan).contains(&exact_plan::NodesId(site as u32))
        {
            let mut diagnostic = refusal(
                crate::diagnostic::INPUT,
                "A virtualized row moves with its window. Put the fixed box outside the `list`.",
                "Move the box beside the virtualized list",
            );
            diagnostic.range = provenance::range(map, site, app).ok();
            census.record_refusal(format!("node:{site}"), diagnostic);
        }
        if let Some([why, fix]) =
            crate::swipes::refusal(plan, exact_plan::NodesId(site as u32), &node)
        {
            let mut diagnostic = refusal(STATIC, why, fix);
            diagnostic.range = provenance::range(map, site, app).ok();
            census.record_refusal(format!("node:{site}"), diagnostic);
        }
        if let Some(why) = crate::list_window::end_refusal(plan, exact_plan::NodesId(site as u32)) {
            let mut diagnostic = refusal(
                crate::diagnostic::INPUT,
                why,
                "Use a `list virtualized=true` with a height, or with `flex=1 min-height=0`, and one keyed row",
            );
            diagnostic.range = provenance::range(map, site, app).ok();
            census.record_refusal(format!("node:{site}"), diagnostic);
        }
        for index in node.bindings.iter() {
            let binding = plan.binding(index);
            if crate::grouped::is_prop(&binding, PropId::ReturnPresses)
                && !returns
                    .get_or_insert_with(|| crate::press_keys::return_targets(plan))
                    .contains(&site)
            {
                let mut diagnostic = refusal(
                    STATIC,
                    "`-exact-return-presses` needs a control that Return activates on the web",
                    "Remove `-exact-return-presses` or put it on a container with a button or link",
                );
                diagnostic.range =
                    provenance::binding(map, site, &binding, app).map(|(_, range)| range);
                census.record_refusal(format!("binding:{}", index.0), diagnostic);
            }
            if crate::grouped::is_prop(&binding, PropId::Id)
                && props::idref::reserved_alert_id(plan, &ids, node.arm, binding.expr)
            {
                census.record_refusal(
                    format!("binding:{}", index.0),
                    refusal(
                        STATIC,
                        format!(
                            "An id beginning with `{}` is reserved for alert titles and messages",
                            props::idref::ALERT_PREFIX
                        ),
                        "Choose a different prefix for the id and its references",
                    ),
                );
            }
            if crate::grouped::is_prop(&binding, PropId::ProgressiveBlurRadius)
                && !can_paint_progressive_blur(plan, &node)
            {
                census.record_refusal(
                    format!("binding:{}", index.0),
                    refusal(
                        STATIC,
                        r#"progressiveBlurRadius needs backgroundMaterial="progressive-blur" on the same box"#,
                        "Set the material or remove progressiveBlurRadius",
                    ),
                );
            }
            if crate::grouped::is_prop(&binding, PropId::SharedElement) {
                if let Some([why, fix]) =
                    crate::routes::slide::shared_refusal(plan, exact_plan::NodesId(site as u32))
                {
                    census
                        .record_refusal(format!("binding:{}", index.0), refusal(STATIC, why, fix));
                }
            }
            if !props::hatch(&binding) {
                continue;
            }
            let word = crate::plan::literal_string(plan, binding.expr);
            let (message, fix) = match word {
                Some(word) if plan.handles_hatch(word, "web") => {
                    let hosts = manifest["hatches"]
                        .get(word)
                        .and_then(serde_json::Value::as_array)
                        .map(|rows| {
                            rows.iter()
                                .filter_map(serde_json::Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_else(|| "all app hosts, including web".into());
                    (
                        format!("Hatch {word:?} declares adapters for {hosts}; the static web publisher has no web adapter"),
                        "Remove web from this hatch's manifest hosts to publish the authored element, or use a web host with its adapter",
                    )
                }
                Some(_) => continue,
                None => (
                    "A hatch needs its literal manifest word".into(),
                    "Use a manifest hatch word as a literal",
                ),
            };
            let mut diagnostic = refusal(STATIC, message, fix);
            diagnostic.range = provenance::range(map, site, app).ok();
            census.record_refusal(format!("node:{site}"), diagnostic);
        }
    }
}

pub(crate) fn admit(
    plan: &Plan,
    manifest: &serde_json::Value,
    map: &contract::SourceMap,
    app: &Path,
    snapshot: bool,
    turn_candidate: bool,
    census: &mut crate::census::Census,
) -> Result<(), Box<Diagnostic>> {
    let standalone = !snapshot && census.fragment.is_none() && census.embed.is_none();
    if !standalone && map.language_documents() {
        return Err(refusal(
            STATIC,
            "`lang=` needs standalone documents without snapshots",
            "Remove `lang=` or publish without fragments, embeds or web.snapshots",
        )
        .into());
    }
    authored_nodes(plan, manifest, map, app, census);
    crate::head::admit(plan, map, app, census);
    crate::projection::styles::control_paint(plan, census)
        .map_err(|(site, why)| reject(&why, Some(Source::Node(site)), map, app))?;
    if let Err((name, why)) =
        crate::resource::sources::viewport_admit(plan, census.fragment.is_some())
    {
        let mut diagnostic = reject(&why, Some(Source::Declaration(plan.str(name))), map, app);
        diagnostic.message = why;
        return Err(diagnostic.into());
    }
    let live = crate::resource::live(plan, snapshot);
    if !live && (snapshot || !turn_candidate) {
        admit_static(plan, map, app, census)?;
    }
    for (site, node) in plan.view_nodes() {
        let Some(surface) = node.surface else {
            continue;
        };
        let why = match crate::projection::nodes::undrawn(plan, &node) {
            Some(why) => why,
            None if snapshot || census.fragment.is_some() => {
                let name = plan.str(plan.surface(surface).name);
                format!("surface {name:?} needs a live standalone document")
            }
            None => continue,
        };
        let mut diagnostic = refusal(
            STATIC,
            why,
            "Give the surface a drawer or remove its canvas",
        );
        diagnostic.range = provenance::range(map, site, app).ok();
        census.record_refusal(format!("node:{site}"), diagnostic);
    }
    if !standalone && crate::commands::selected(plan).locale {
        return Err(refusal(
            STATIC,
            "setLocale needs a live standalone document",
            "Remove setLocale or publish a standalone page without snapshots",
        )
        .into());
    }
    let mut delivery = None;
    let mut unsupplied_record = None;
    if live {
        for row in &plan.resources {
            let source = plan.str(row.source);
            if crate::resource::sources::bypasses_request(plan, row)
                || crate::modules::resource(plan, row)
                || plan.fetch_named(source).is_some()
            {
                continue;
            }
            let name = plan.str(row.name);
            if source == exact_plan_analysis::delivery::SOURCE {
                delivery.get_or_insert(name);
                continue;
            }
            if source == exact_plan_analysis::surface_record::SOURCE {
                unsupplied_record.get_or_insert(name);
                continue;
            }
            let repair = exact_core_plan::lists::repair_for(&format!("resource.{source}"));
            let mut diagnostic = refusal(
                STATIC,
                format!("`{name}` reads `{source}`, which the web does not provide"),
                match repair {
                    Some(repair) => format!("Remove the resource `{name}`. {repair}"),
                    None => format!("Remove the resource `{name}`"),
                },
            );
            diagnostic.range = provenance::declared(map, name, app).ok().flatten();
            census.record_refusal("plan:resource", diagnostic);
        }
    }
    let requirements = [
        (
            !standalone && crate::commands::selected(plan).root_font,
            "setRootFontSize on a live standalone document",
        ),
        (
            !standalone && crate::commands::selected(plan).scheme,
            "setScheme on a live standalone document",
        ),
        (
            clock::requirement(plan, snapshot).is_some(),
            clock::requirement(plan, snapshot).unwrap_or("a timer"),
        ),
        (!plan.sequences.is_empty(), "a sequence clock"),
        (
            !plan.module_events.is_empty() && !plan.facts.modules.enabled(),
            "a module event",
        ),
        (
            !plan.faces.is_empty() && census.fragment.is_some(),
            "a standalone document or an --embed module for its fonts",
        ),
        (
            !plan.keyframes.is_empty() && census.fragment.is_some(),
            "standalone document scope for CSS keyframes",
        ),
    ];
    for (needed, requirement) in requirements {
        if needed {
            let d = reject(requirement, None, map, app);
            census.record_refusal("plan:requirement", d);
        }
    }
    let host_record = delivery.map(|name| (
        name,
        format!("The web target cannot publish this `exactDelivery()` shape or lifetime for resource `{name}`"),
        format!("Remove `{name}` or use a fixed record with version, buildNumber, production or staged"),
    )).or_else(|| unsupplied_record.map(|name| (
        name,
        format!("Nothing in this app supplies the `exactSurface` record for resource `{name}`"),
        "For a game, declare the canvas surface in app.json \"worlds\". For a page with no canvas, declared worlds or account sign-in, add modules/web/index.mjs with \"modules\": [\"app-sources\"] and publish a live standalone document".into(),
    )));
    if let Some((name, message, fix)) = host_record {
        let mut diagnostic = refusal(STATIC, message, fix);
        match provenance::declared(map, name, app) {
            Ok(range) => diagnostic.range = range,
            Err(error) => diagnostic.message.push_str(&format!(". {error}")),
        }
        return Err(diagnostic.into());
    }
    if crate::routes::enabled(plan) && !snapshot {
        crate::routes::admit(plan)
    } else {
        crate::url_inputs::admit(plan, map, app, snapshot)
    }
}

/// These features can update a route without navigation.
pub(crate) fn live(plan: &Plan) -> bool {
    clock::enabled(plan)
        || crate::live_reads::enabled(plan)
        || !plan.conditional_mutations().is_empty()
        || auth::declared(plan)
        || crate::texts::enabled(plan)
        || crate::commands::selected(plan).locale
}

pub(crate) fn account_sources(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    manifest: &serde_json::Value,
) -> Result<(), Box<Diagnostic>> {
    // Without an account operation the page carries no account runtime and sends no cookie.
    let Some(name) = plan.account_call() else {
        return Ok(());
    };
    if matches!(contract::web_auth(manifest), Ok(Some(_))) {
        // The runtime sets the login generation itself, on requests whose answers it can check
        // (LLP 1172.009 E5).
        if plan.fetches.iter().any(|f| {
            plan.fetch_parts(f.headers)
                .any(|(name, _)| name.eq_ignore_ascii_case("Exact-Login"))
        }) {
            return Err(unsupported(
                "the `Exact-Login` header is reserved: `auth.web` sets it on every request to the account origin",
                "Remove the `Exact-Login` header from the source",
            ));
        }
        if manifest
            .get("event_streams")
            .and_then(serde_json::Value::as_object)
            .is_some_and(|streams| !streams.is_empty())
        {
            return Err(unsupported(
                "`event_streams` cannot confirm `Exact-Login`, which `auth.web` requires of every answer",
                "Remove `event_streams`, or read the same data through a declared HTTP source",
            ));
        }
        return Ok(());
    }
    let range = plan
        .resources
        .iter()
        .find(|r| plan.str(r.source) == name)
        .and_then(|r| {
            provenance::declared(map, plan.str(r.name), app)
                .ok()
                .flatten()
        });
    Err(account_refusal(&format!("`{name}`"), range).into())
}

pub(crate) fn account_refusal(name: &str, range: Option<exact_diag::Range>) -> Diagnostic {
    let mut diagnostic = refusal(
        STATIC,
        format!("{name}: account sign-in is not yet supported on the web target"),
        contract::WEB_FIX,
    );
    diagnostic.range = range;
    diagnostic
}

/// Whether a loop repeats a site that answers events or changes with the state. On a route with its
/// own local actions, only what those write changes.
pub(crate) fn repeats_active(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    let active = || {
        !node.handlers.is_empty()
            || crate::plan::bindings(plan, node).any(|b| {
                !crate::projection::props::fixed_markup(plan, node, &b)
                    && crate::active::reads_changing_state(plan, b.expr)
                    && (!plan.facts.local_actions || crate::active::depends_on_route(plan, b.expr))
            })
    };
    plan.repeated(node.arm) && active() && !crate::bindings::dead_length_site(plan, node)
}

pub(crate) fn admit_static(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) -> Result<(), Box<Diagnostic>> {
    let routed = plan.router.map(|_| plan.unselected());
    for (site, node) in plan.view_nodes() {
        if plan.facts.route_arms.is_some() && !crate::regions::emitted_node(plan, &node) {
            continue;
        }
        if let Some(probe) = &routed {
            crate::bindings::styles::static_route_lengths(probe, &node, census);
        }
        if repeats_active(plan, &node) {
            let d = refusal(
                crate::diagnostic::REPEATED,
                format!("Node {site} is an active site inside a repeated region"),
                "Move the active site outside the loop, or add per-instance active lowering",
            )
            .range(provenance::range(map, site, app).map_err(|e| reject(&e, None, map, app))?);
            census.record_refusal(format!("node:{site}"), d);
        }
    }
    if crate::active::changing_regions(plan) {
        let d = reject("mutable region structure", None, map, app);
        census.record_refusal("plan:region", d);
    }
    for resource in &plan.resources {
        if crate::active::resource_inputs(plan, resource)
            .any(|code| crate::active::depends(plan, code))
        {
            let d = reject(
                "a resource with writable inputs",
                Some(Source::Declaration(plan.str(resource.name))),
                map,
                app,
            );
            census.record_refusal("plan:resource", d);
        }
    }
    Ok(())
}

fn reject(
    requirement: &str,
    source: Option<Source<'_>>,
    map: &contract::SourceMap,
    app: &Path,
) -> Diagnostic {
    let (owner, range) = match source {
        Some(Source::Node(node)) => (
            format!("Node {node}"),
            provenance::range(map, node, app).map(Some),
        ),
        Some(Source::Declaration(name)) => (
            format!("Declaration {name}"),
            provenance::declared(map, name, app),
        ),
        None => ("Plan".into(), Ok(None)),
    };
    let mut d = refusal(STATIC, format!("{owner} needs {requirement}"),
        "Remove the named requirement, or build this route with an emitter that supports active regions")
        .expected("A route whose complete state settles at build time")
        .actual(requirement);
    match range {
        Ok(range) => d.range = range,
        Err(e) => d.message.push_str(&format!("; {e}")),
    }
    d
}

#[cfg(test)]
#[path = "../tests/support/hatch-plan.rs"]
mod hatch_plan_tests;

#[cfg(test)]
#[path = "labelled_by_tests.rs"]
mod labelled_by;

#[test]
fn mounted_reports_publish_for_beforeunload() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    let source = r#"component App:
  collect:
    saving: bool = any
  action before:
    if saving:
      preventDefault()
  view:
    column beforeunload=before:
      Editor()
component Editor:
  report:
    saving = true
  view:
    text "Draft"
"#;
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"name":"Editor","id":"org.example.editor"},"lang":"en"}"#,
    )
    .unwrap();
    std::fs::write(&entry, source).unwrap();
    let findings = check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");
}

#[cfg(test)]
const PRUNED_CARD: &str = r#"component App:
  view:
    column:
      Card(busy=false)
component Card(busy: bool):
  view:
    column:
      if busy:
        text "Wait"
      else:
        text "Ready"
"#;

#[test]
fn a_large_check_releases_pages_before_preparing_each_plan() {
    let (_dir, options) = crate::regressions_tests::fixture(PRUNED_CARD);
    let entry = options.app.join("app.contract").canonicalize().unwrap();
    let mut session = contract::CompileSession::new();
    let compiled = compile_checked(&mut session, &entry, options.development).unwrap();
    assert!(compiled.1.unpruned().is_some());
    for large in [false, true] {
        let mut census = crate::census::Census::default();
        census.check_only = true;
        std::rc::Rc::get_mut(&mut census.publication_work)
            .unwrap()
            .large_plan = large;
        crate::prepare_checked(&options, &mut census, Some(&compiled)).unwrap();
        let steps = census.publication_work.preparation.borrow();
        if large {
            assert_eq!(*steps, ["release", "check", "release", "prepare"]);
        } else {
            assert_eq!(*steps, ["check", "prepare"]);
        }
    }
}

/// The session's copy of a plan would stand beside the one that the check projects. Counted in
/// plans, because the memory of a small app says nothing.
#[test]
fn a_check_holds_no_plan_in_its_session() {
    let (_dir, options) = crate::regressions_tests::fixture(PRUNED_CARD);
    let entry = options.app.join("app.contract").canonicalize().unwrap();
    for development in [false, true] {
        let mut session = contract::CompileSession::new();
        let compiled = compile_checked(&mut session, &entry, development).unwrap();
        assert!(compiled.1.unpruned().is_some());
        assert_eq!(session.kept_plans(), 0);
        // A compile that keeps its plans is refused here.
        session
            .compile_path_mapped_with_omissions(&entry, development)
            .unwrap();
        assert_eq!(session.kept_plans(), 2);
        assert!(check_session(&entry, &mut session).is_empty());
        assert_eq!(session.kept_plans(), 0);
    }
}
