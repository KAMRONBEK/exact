//! Build-time native evaluation of compiled app code for static
//! web pages (`render=build`, `web.url_states`) (LLP 1279).

use super::{code, fold, resource_steps, rust_plan::known_at_entry};
use crate::{active, diagnostic, plan as web_plan, provenance};
use exact_data_seam::{request::Answer, DataError, DataSource, Store, Target};
use exact_diag::Diagnostic;
use exact_library_build::{build_host_libraries, Language};
use exact_library_session::{
    bake::{check_clock_reads, BakeError, Evaluator},
    load_dynamic_entry_named,
};
use exact_plan::{builder::PlanBuilder, Opcode, Plan, RenderPolicy, Value};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

struct NativeBakeSource<'a> {
    plan: &'a Plan,
    selected: &'a [bool],
    evaluator: RefCell<Evaluator>,
    answers: RefCell<BTreeMap<(String, Vec<u8>), Value>>,
    error: RefCell<Option<BakeError>>,
}

impl<'a> NativeBakeSource<'a> {
    fn new(plan: &'a Plan, selected: &'a [bool], evaluator: Evaluator) -> Self {
        Self {
            plan,
            selected,
            evaluator: RefCell::new(evaluator),
            answers: RefCell::new(BTreeMap::new()),
            error: RefCell::new(None),
        }
    }

    fn finish(self) -> Result<(), BakeError> {
        if let Some(err) = self.error.into_inner() {
            return Err(err);
        }
        self.evaluator.into_inner().finish()
    }
}

impl DataSource for NativeBakeSource<'_> {
    fn answer_for(
        &mut self,
        target: Target,
        _: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        let Target::Resource(index) = target else {
            return Err(DataError::DeferredAtBake {
                message: format!("{source} runs at launch"),
                warning: false,
            });
        };
        if self.selected.get(index) != Some(&true) {
            return Err(DataError::DeferredAtBake {
                message: format!("{source} has runtime inputs"),
                warning: false,
            });
        }
        self.query(source, args).map(Answer::Now)
    }

    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        if let Some(err) = self.error.borrow().as_ref() {
            return Err(DataError::Unavailable(err.to_string()));
        }
        if !self.evaluator.borrow().offers(source) {
            return Err(DataError::UnknownSource(source.to_owned()));
        }
        let key = (source.to_owned(), Value::list(args.to_vec()).to_bytes());
        if let Some(cached) = self.answers.borrow().get(&key) {
            return Ok(cached.clone());
        }
        match self.evaluator.borrow_mut().evaluate(source, args) {
            Ok(value) => {
                if let Some(sig) = self
                    .plan
                    .sources
                    .iter()
                    .find(|row| self.plan.str(row.name) == source)
                {
                    if !value.conforms(self.plan, sig.ty) {
                        let msg = exact_plan::mismatch(self.plan, &value, sig.ty);
                        *self.error.borrow_mut() = Some(BakeError::Failed {
                            source: source.to_owned(),
                            code: Some("E_TYPE".into()),
                            message: msg.clone(),
                        });
                        return Err(DataError::Interface(msg));
                    }
                }
                self.answers.borrow_mut().insert(key, value.clone());
                Ok(value)
            }
            Err(err) => {
                let msg = err.to_string();
                *self.error.borrow_mut() = Some(err);
                Err(DataError::Interface(msg))
            }
        }
    }
}

/// Returns which resource rows calling `sources` have fixed publication arguments, no refresh,
/// and no dependency on any mutated slot.
fn fixable_resources(
    compiled: &Plan,
    reads: &[exact_plan::bytecode::Instruction],
    sources: &BTreeSet<&str>,
) -> Vec<bool> {
    let view = web_plan::Plan::new(compiled);
    let refreshing: BTreeSet<usize> = reads
        .iter()
        .filter(|step| step.op == Opcode::Refresh)
        .map(|step| step.args[0] as usize)
        .chain(
            compiled
                .mutation_refreshes
                .iter()
                .map(|row| row.resource.0 as usize),
        )
        .chain(
            compiled
                .resources
                .iter()
                .filter_map(|row| row.placeholder.map(|id| id.0 as usize)),
        )
        .collect();
    let bytes = compiled.code_bytes();
    let writes: BTreeSet<u32> = exact_plan::bytecode::instructions(&bytes)
        .filter_map(Result::ok)
        .filter(|step| step.op == Opcode::StoreSlot)
        .map(|step| step.args[0] as u32)
        .chain(compiled.mutations.iter().map(|row| row.slot.0))
        .collect();

    compiled
        .resources
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let source = compiled.str(row.source);
            sources.contains(source)
                && compiled
                    .pagination(exact_plan::ResourcesId(i as u32))
                    .is_none()
                && !refreshing.contains(&i)
                && known_at_entry(&view, row)
                && !active::resource_inputs(&view, row)
                    .any(|body| !active::access(&view, body, Opcode::LoadSlot).is_disjoint(&writes))
        })
        .collect()
}

fn route_reached_ids(plan: &web_plan::Plan, url: &str) -> BTreeSet<u32> {
    let Ok(runner) = plan.boot(url) else {
        return BTreeSet::new();
    };
    let arms = if plan.router.is_some() {
        Some(crate::regions::selection(plan, &runner))
    } else {
        None
    };
    crate::page_data::reached_resource_ids(plan, arms)
}

enum EvalOutcome {
    Folded(Plan),
    Impure(BakeError),
    Error(String, Option<String>),
}

fn evaluate_and_fold(
    compiled: &Plan,
    app: &Path,
    langs: &[Language],
    reads: &[exact_plan::bytecode::Instruction],
    mut selected: Vec<bool>,
    resolve: &mut crate::ResolveInput,
) -> EvalOutcome {
    let plans = if langs.iter().any(|l| l.needs_plans()) {
        match contract::app_code_plans(app, Some(compiled), None) {
            Ok(plans) => {
                for file in &plans.contract_files {
                    let _ = resolve(file);
                }
                Some(plans)
            }
            Err(why) => return EvalOutcome::Error(why, None),
        }
    } else {
        None
    };
    let root = code::exact_root();
    let built_all = match build_host_libraries(app, &root, plans.as_ref()) {
        Ok(built) => built,
        Err(why) => return EvalOutcome::Error(why, None),
    };
    let mut entries = Vec::with_capacity(built_all.len());
    for built in &built_all {
        for file in &built.files {
            let _ = resolve(file);
        }
        if let Err(err) = check_clock_reads(built.language.id(), app, &built.files) {
            return EvalOutcome::Impure(err);
        }
        match load_dynamic_entry_named(&built.library, built.language.entry_symbol()) {
            Ok(entry) => entries.push(entry),
            Err(why) => return EvalOutcome::Error(why, None),
        }
    }
    let evaluator = match Evaluator::new_all(&entries, compiled) {
        Ok(eval) => eval,
        Err(err) => return EvalOutcome::Error(err.to_string(), err.source().map(str::to_owned)),
    };

    let all_app_selected = compiled
        .resources
        .iter()
        .enumerate()
        .all(|(i, row)| !super::app_source(compiled, compiled.str(row.source)) || selected[i]);
    let mut source = NativeBakeSource::new(compiled, &selected, evaluator);
    struct RefSource<'a, 'b>(&'a mut NativeBakeSource<'b>);
    impl DataSource for RefSource<'_, '_> {
        fn answer_for(
            &mut self,
            target: Target,
            store: &mut Store,
            source: &str,
            args: &[Value],
        ) -> Result<Answer, DataError> {
            self.0.answer_for(target, store, source, args)
        }
        fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
            self.0.query(source, args)
        }
    }
    let baked = if all_app_selected {
        contract::bake(compiled.clone(), RefSource(&mut source))
    } else {
        contract::bake_selected(compiled.clone(), RefSource(&mut source))
    };
    let finished = source.finish();
    if let Err(err) = finished {
        if err.is_impure() {
            return EvalOutcome::Impure(err);
        }
        return EvalOutcome::Error(err.to_string(), err.source().map(str::to_owned));
    }
    let baked = match baked {
        Ok(plan) => plan,
        Err(cause) => {
            return EvalOutcome::Error(
                format!("Build-time evaluation cannot settle ({cause:?})"),
                None,
            );
        }
    };
    for (i, flag) in selected.iter_mut().enumerate() {
        if *flag {
            let row = &baked.resources[i];
            if row.initial.len == 0 || row.initial_args.len == 0 {
                *flag = false;
            }
        }
    }
    if !selected.iter().any(|&f| f) {
        return EvalOutcome::Folded(compiled.clone());
    }
    let folded = match fold(PlanBuilder::from_plan(baked), reads, &selected) {
        Ok(plan) => plan,
        Err(why) => return EvalOutcome::Error(why, None),
    };
    EvalOutcome::Folded(folded)
}

/// Evaluates and folds build-time compiled app code answers on the build host for static web
/// (`render=build` routes, `web.url_states` snapshots).
#[allow(clippy::too_many_arguments)]
pub(super) fn specialize_build_time(
    compiled: &mut Plan,
    map: &contract::SourceMap,
    app: &Path,
    manifest: &serde_json::Value,
    langs: &[Language],
    source_owners: &BTreeMap<String, Language>,
    ts_sources: &[String],
    ts_uses_direct: bool,
    resolve: &mut crate::ResolveInput,
) -> Result<(), Box<Diagnostic>> {
    let files_label = if langs.is_empty() {
        "app.rs".to_owned()
    } else {
        langs
            .iter()
            .map(|l| l.file_name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let owner_of = |source: &str| {
        source_owners
            .get(source)
            .map_or(files_label.as_str(), |l| l.file_name())
    };
    let refuse = |source: Option<&str>, message: String, fix: &str| {
        let mut d = diagnostic::refusal(diagnostic::STATIC, message, fix);
        if let Some(src) = source {
            let at = compiled
                .resources
                .iter()
                .find(|row| compiled.str(row.source) == src)
                .map_or(src, |row| compiled.str(row.name));
            d.range = provenance::declared(map, at, app).ok().flatten();
        }
        Box::new(d)
    };

    // Keep the refusal for app.ts sources importing `exact:app` on build-time routes/snapshots.
    if ts_uses_direct && !ts_sources.is_empty() {
        code::check_build_time_rendering(compiled, manifest, ts_sources, &files_label).map_err(
            |why| {
                refuse(
                    None,
                    why,
                    "Use client rendering for pages that call direct app.ts functions",
                )
            },
        )?;
    }
    if source_owners.is_empty() {
        return Ok(());
    }

    let reads =
        resource_steps(compiled).map_err(|why| refuse(None, why, "Check resource declarations"))?;
    let rust_set: BTreeSet<&str> = source_owners.keys().map(String::as_str).collect();
    let fixable = fixable_resources(compiled, &reads, &rust_set);
    let view = web_plan::Plan::new(compiled);

    // The pages that read each resource as they are built, as the app names them.
    let mut readers = BTreeMap::<u32, BTreeSet<String>>::new();

    for (index, route) in compiled.routes.iter().enumerate() {
        if route.render != RenderPolicy::Build {
            continue;
        }
        let pattern = compiled.str(route.pattern);
        let pages = compiled.str(route.pages);
        let page = format!("`{}`", if route.notfound { "notfound" } else { pattern });
        if !pages.is_empty() && pages != exact_plan::STATIC_PAGES {
            return Err(refuse(
                None,
                format!(
                    "Route `{pattern}` renders at build time with dynamic pages and cannot run {files_label}; render the route on the client or use static pages."
                ),
                "Render the route on the client or use static pages",
            ));
        }
        for guard in compiled
            .route_guards
            .iter()
            .filter(|g| g.route.0 as usize == index)
        {
            for res_idx in compiled.route_guard_resources(guard) {
                let source = compiled.str(compiled.resources[res_idx as usize].source);
                if rust_set.contains(source) {
                    if !fixable[res_idx as usize] {
                        let owner = owner_of(source);
                        return Err(refuse(
                            Some(source),
                            format!(
                                "Route `{pattern}` renders at build time and its guard reads `{source}` from {owner} with runtime inputs or clock; render the route on the client or remove `{source}` from build-time route guards."
                            ),
                            "Use fixed inputs for build-time route guards or render the route on the client",
                        ));
                    }
                    readers.entry(res_idx).or_default().insert(page.clone());
                }
            }
        }
        let urls: Vec<String> = if route.notfound {
            vec![crate::routes::unmatched_address(&view)]
        } else if crate::static_pages::is_static_pages_route(&view, route) {
            crate::static_pages::expand_route_documents(&view, route)
                .ok()
                .map(|docs| docs.into_iter().map(|(url, _)| url).collect())
                .filter(|v: &Vec<_>| !v.is_empty())
                .unwrap_or_else(|| vec![crate::routes::requests::sample(pattern)])
        } else {
            vec![crate::routes::requests::sample(pattern)]
        };
        for url in urls {
            for res_idx in route_reached_ids(&view, &url) {
                let source = compiled.str(compiled.resources[res_idx as usize].source);
                if rust_set.contains(source) {
                    readers.entry(res_idx).or_default().insert(page.clone());
                }
            }
        }
    }

    if let Some(urls) = manifest
        .pointer("/web/url_states")
        .and_then(serde_json::Value::as_array)
    {
        for url in urls.iter().filter_map(serde_json::Value::as_str) {
            for res_idx in route_reached_ids(&view, url) {
                let source = compiled.str(compiled.resources[res_idx as usize].source);
                if rust_set.contains(source) {
                    if !fixable[res_idx as usize] {
                        let owner = owner_of(source);
                        return Err(refuse(
                            Some(source),
                            format!(
                                "Snapshot route `{url}` renders at build time and reads `{source}` from {owner}, whose arguments, refresh, or clock are not fixed at build time; remove `{url}` from web.url_states or give `{source}` fixed build-time arguments."
                            ),
                            "Use fixed build-time arguments without clock reads or remove the URL from web.url_states",
                        ));
                    }
                    let page = format!("`{url}` of web.url_states");
                    readers.entry(res_idx).or_default().insert(page);
                }
            }
        }
    }

    let mut selected = vec![false; compiled.resources.len()];
    readers.retain(|&id, _| fixable[id as usize]);
    for &id in readers.keys() {
        selected[id as usize] = true;
    }
    if !selected.contains(&true) {
        return Ok(());
    }

    match evaluate_and_fold(compiled, app, langs, &reads, selected, resolve) {
        EvalOutcome::Folded(folded) => {
            *compiled = folded;
            Ok(())
        }
        EvalOutcome::Impure(err) => {
            let src = err.source().map(str::to_owned);
            // A clock read names no source, so it can be behind any of them.
            let reached = |id: u32| compiled.str(compiled.resources[id as usize].source);
            let pages: BTreeSet<&str> = readers
                .iter()
                .filter(|(&id, _)| src.as_deref().is_none_or(|s| s == reached(id)))
                .flat_map(|(_, pages)| pages.iter().map(String::as_str))
                .collect();
            let pages = pages.into_iter().collect::<Vec<_>>().join(", ");
            Err(refuse(
                src.as_deref(),
                format!(
                    "Cannot fix compiled app code at build time: {err}. These pages are built ahead and read it: {pages}. Write `render=client` on each of these routes, `notfound` too, and take a URL out of `web.url_states`; or keep these sources pure."
                ),
                "Remove HTTP requests, system clock reads, and cross-call state from build-time sources, or render the route on the client",
            ))
        }
        EvalOutcome::Error(why, src) => Err(Box::new(diagnostic::refusal(
            diagnostic::APP_CODE,
            match src {
                Some(ref s) => format!("App source {s}: {why}"),
                None => why,
            },
            "Fix the error in compiled app code",
        ))),
    }
}

/// Returns which names in `rust_sources` are still referenced by a runtime resource or `Send`
/// mutation in `compiled` after build-time folding.
pub(super) fn remaining_sources(
    compiled: &Plan,
    rust_sources: &[String],
    has_ts: bool,
) -> Vec<String> {
    let mut used: BTreeSet<&str> = compiled
        .resources
        .iter()
        .map(|row| compiled.str(row.source))
        .collect();
    let bytes = compiled.code_bytes();
    for step in exact_plan::bytecode::instructions(&bytes).flatten() {
        if step.op == Opcode::Send {
            used.insert(compiled.str(exact_plan::StrId(step.args[1] as u32)));
        }
    }
    rust_sources
        .iter()
        // Imports used only by app.ts have no resource or Send instruction.
        .filter(|name| used.contains(name.as_str()) || has_ts && name.contains('/'))
        .cloned()
        .collect()
}
