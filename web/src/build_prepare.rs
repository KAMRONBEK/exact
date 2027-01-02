//! From an app's directory to its checked plan, for each kind of build.

use super::*;
use crate::diagnostic;
use crate::provisional::Findings;

#[derive(Clone, Debug)]
pub struct Build {
    pub app: PathBuf,
    pub out: PathBuf,
    pub development: bool,
    /// The id of an existing mount element. The fragment never emits that id.
    pub fragment: Option<String>,
}

#[derive(Default)]
pub(crate) struct Prepared {
    pub(crate) server: Option<Box<request::Server>>,
    pub(crate) regions: Option<serde_json::Value>,
    pub(crate) head_policies: Option<serde_json::Value>,
    pub(crate) previews: Option<Box<preview::Deployment>>,
    pub(crate) permissions_policy: Option<String>,
    pub(crate) local_workers: bool,
    pub(crate) reader_policies: Option<(serde_json::Value, Option<String>, bool)>,
    /// Authored statuses of a publication without a route table, which would carry them.
    pub(crate) statuses: BTreeMap<String, u16>,
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// The encoded plan that `files` were emitted from.
    pub(crate) plan: Vec<u8>,
    pub(crate) assets: assets::Cache,
    pub(crate) inputs_sha256: String,
    pub(crate) app_data_wasm_sha256: Option<String>,
    pub(crate) app_source_maps: Option<app_data::esm::PrivateMaps>,
    pub(crate) closure: serde_json::Value,
    pub(crate) control_needs: BTreeMap<String, control::Needs>,
    pub(crate) static_route_reasons: BTreeMap<String, native_route::Reason>,
    pub(crate) route_loading: Option<route_loading::Loading>,
    pub(crate) long_list_hints: BTreeMap<String, list_hint::Hint>,
    pub(crate) warnings: Vec<Diagnostic>,
    pub(crate) layout_warnings: Vec<String>,
    pub(crate) receipt: Option<build_record::Receipt>,
    pub(crate) enumerated_urls: Vec<String>,
    pub(crate) lowering_witness: Option<witness::LoweringWitness>,
}

/// Publication choices for comparing the deferred and full session paths.
#[derive(Clone, Copy)]
pub enum ColdEntries {
    Automatic,
    Full,
    /// Exercise the deferred emitter independently of the production admission rule.
    CompareDeferred,
}

/// A plan with more nodes than this returns freed memory to the system between its parts.
pub(crate) const LARGE_PLAN: usize = 16_384;

pub(crate) fn finish_edit(
    start: Option<std::time::Instant>,
    stage: &str,
    work: impl FnOnce() -> serde_json::Value,
) {
    if start.is_some() {
        edit_timing::finish(start, stage, work());
    }
}

pub(crate) fn prepare(options: &Build) -> Result<Prepared, Vec<Diagnostic>> {
    prepare_recorded(options, &mut census::Census::default())
}

pub(crate) fn prepare_recorded(
    options: &Build,
    census: &mut census::Census,
) -> Result<Prepared, Vec<Diagnostic>> {
    prepare_checked(options, census, None)
}

pub(crate) type ResolveInput<'a> = dyn FnMut(&Path) -> std::io::Result<PathBuf> + 'a;
pub(crate) type Compiled = (exact_plan::Plan, contract::SourceMap);

pub(crate) fn prepare_checked(
    options: &Build,
    census: &mut census::Census,
    checked: Option<&Compiled>,
) -> Result<Prepared, Vec<Diagnostic>> {
    prepare_mapped(options, census, checked, &mut None)
}

/// A check also needs the publication's installed paths for warnings and errors.
pub(crate) fn prepare_mapped(
    options: &Build,
    census: &mut census::Census,
    checked: Option<&Compiled>,
    installed: &mut Option<contract::SourceMap>,
) -> Result<Prepared, Vec<Diagnostic>> {
    prepare_for(
        options,
        census,
        None,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        checked.map(|compiled| (compiled, installed)),
        None,
        &mut Path::canonicalize,
    )
}

pub(crate) fn prepare_for(
    options: &Build,
    census: &mut census::Census,
    recording: Option<&build_record::Recording<'_>>,
    cold_entries: ColdEntries,
    drawing_transport: drawing::Transport,
    checked: Option<(&Compiled, &mut Option<contract::SourceMap>)>,
    mut session: Option<&mut contract::CompileSession>,
    resolve: &mut ResolveInput,
) -> Result<Prepared, Vec<Diagnostic>> {
    use diagnostic::{refusal, IO};
    // Receipts, source maps and the addresses of files hold paths as text.
    let utf8 = |place: &str, path: &Path| match path.to_str() {
        Some(_) => Ok(()),
        None => Err(vec![refusal(
            diagnostic::USAGE,
            format!("The {place} path is not UTF-8: {}", path.display()),
            "Rename the folder in the path that has other bytes, or choose another path",
        )]),
    };
    utf8("app", &options.app)?;
    utf8("output", &options.out)?;
    let app = options.app.canonicalize().map_err(|e| {
        vec![refusal(
            IO,
            format!("Cannot open app: {e}"),
            "Pass an existing app directory",
        )]
    })?;
    utf8("app", &app)?;
    if options
        .fragment
        .as_ref()
        .is_some_and(|root| !static_pages::valid_root(root))
    {
        return Err(vec![refusal(
            diagnostic::USAGE,
            "The fragment root must be an element id using letters, digits, _ or -",
            "Pass an id beginning with an ASCII letter or _",
        )]);
    }
    // The deferred and full emitters and their diagnostics need the same source revision.
    census.development = options.development;
    let mut local = None;
    let mut local_map = None;
    let mut original = None;
    let mut kept = 0;
    let (source, installed, layout_warnings) = if let Some((source, installed)) = checked {
        (source, installed, Vec::new())
    } else {
        let entry = app.join("app.contract");
        let compiling = census.edit_only.then(edit_timing::start).flatten();
        let compiled = compile_publication_warned(&entry, census, session.as_deref_mut());
        if let Some(session) = session.as_deref_mut().or(census.compile_session.as_mut()) {
            kept = session.trim_for_web_publication();
        }
        let (mut source, warnings) = compiled.map_err(|errors| {
            let session = session.as_deref().or(census.compile_session.as_ref());
            errors
                .into_iter()
                .map(|e| diagnostic::compiler_refusal(e, &entry, &app, session))
                .collect::<Vec<_>>()
        })?;
        finish_edit(
            compiling,
            "compile source",
            || json!({"nodes":source.0.nodes.len(),"bindings":source.0.bindings.len()}),
        );
        original = source.1.take_unpruned();
        (&*local.insert(source), &mut local_map, warnings)
    };
    let check_only = census.check_only;
    let mut lookup = |path: &Path| {
        if let Some(session) = &mut session {
            session.record_input_lookup(path);
        }
        resolve(path)
    };
    // Check references in arms excluded by the caller's arguments before emitting the pruned plan,
    // and likewise in what the publisher leaves out once it knows the release's own answers.
    let settles = || {
        let (admitted, _) = source.1.admitted_manifest()?;
        let mut plan = source.0.clone();
        lower_plan(&mut plan, admitted, true).ok()?;
        known_values::decides(&plan).then_some(source)
    };
    let publishes = !options.development && !census.check_only;
    let full = original.as_deref().or_else(|| source.1.unpruned());
    let large = !census.unpublished && census.large_plan(full.unwrap_or(source).0.nodes.len());
    #[cfg(test)]
    let record = |step| census.publication_work.preparation.borrow_mut().push(step);
    let release = || {
        if large {
            exact_op::memory::release();
            #[cfg(test)]
            record("release");
        }
    };
    if let Some(unpruned) = full.or_else(|| publishes.then(settles)?) {
        // Checking the omitted arms can itself project the entire site.
        release();
        let outer_fit = census.embed.is_some();
        let jobs = census.jobs.clone();
        let assets = census.asset_cache.clone();
        let mut check = |unpruned, findings: Option<Findings>| {
            let mut census = census::Census::default();
            census.check_only = true;
            census.unpublished = true;
            census.dev_previews = true;
            census.jobs = jobs.clone();
            // Files that the last build published need no new check.
            census.asset_cache.clone_from(&assets);
            census.outer_fit = outer_fit;
            if let Some(findings) = findings {
                census.findings = std::sync::Arc::new(findings);
            }
            let checked = prepare_for(
                options,
                &mut census,
                None,
                cold_entries,
                drawing_transport,
                Some((unpruned, &mut *installed)),
                None,
                &mut lookup,
            );
            (checked.map(drop), census)
        };
        // Only slots and derives owned by an arm can move on a second check.
        let plan = &unpruned.0;
        let may_retry = full.is_some()
            && (plan.slots.iter().any(|s| s.owner.is_some())
                || plan.derives.iter().any(|d| d.owner.is_some()));
        let findings = (may_retry || jobs.progress || jobs.listen.is_some())
            .then(|| Findings::new(&jobs, may_retry));
        #[cfg(test)]
        record("check");
        let (checked, first) = check(unpruned, findings);
        if let Err(errors) = checked {
            if !may_retry {
                return Err(errors);
            }
            // The page can depend on state that its emitted plan has outside the condition.
            let mut lifted = unpruned.clone();
            if !bindings::lift_constant_arms(&mut lifted.0) {
                return Err(errors);
            }
            if let Some(listen) = &jobs.listen {
                listen(Provisional::Again(errors.len()));
            }
            let (documents, whole, passed) = first.findings.recheck();
            drop(first);
            let rechecking =
                contract_syntax::progress::phase_for(jobs.progress, "web_recheck", || {
                    [
                        ("findings", errors.len()),
                        ("documents", documents.len()),
                        ("whole", usize::from(whole)),
                    ]
                });
            let again = Findings::again(documents, whole, passed);
            let cleared = check(&lifted, Some(again)).0.is_ok();
            rechecking.end(|| [("cleared", usize::from(cleared))]);
            if !cleared {
                return Err(errors);
            }
            if let Some(listen) = &jobs.listen {
                listen(Provisional::Cleared);
            }
        }
        *installed = None;
    }
    drop(original);
    release();
    if !check_only {
        publication_memory(source.0.nodes.len(), kept);
    }
    if !census.unpublished && (census.jobs.progress || census.jobs.listen.is_some()) {
        census.findings = std::sync::Arc::new(Findings::new(&census.jobs, false));
    }
    #[cfg(test)]
    record("prepare");
    let mut prepared = prepare_plan(
        options,
        census,
        recording,
        cold_entries,
        drawing_transport,
        source,
        installed,
        &app,
        &mut lookup,
    )
    .inspect_err(|errors| census.findings.complete(errors))?;
    prepared.layout_warnings = layout_warnings;
    if census.edit_only && !prepared.assets.is_empty() {
        census.asset_cache = Some(std::sync::Arc::new(prepared.assets.clone()));
    }
    if census.test_hooks && census.session_selection {
        census.test_plan = local.map(|(mut plan, map)| {
            let (manifest, _) = map.admitted_manifest().expect("a published manifest");
            admission::auth::lower(&mut plan, &manifest.json);
            let auth = contract::web_auth(&manifest.json).ok().flatten();
            let streams = map.event_streams().into_iter().flatten();
            let mut streams: Vec<_> = streams.map(|(name, _)| name.to_string()).collect();
            if let Ok(compiled) = map.compiled_streams("wasm32-unknown-unknown") {
                streams.extend(
                    plan.resources
                        .iter()
                        .filter(|r| compiled.contains(plan.str(r.source)))
                        .map(|r| plan.str(r.name).to_owned()),
                );
                if map.imports_module_stream() {
                    streams.extend(compiled.into_iter().filter(|name| name.contains('/')));
                }
            }
            (Box::new(plan), auth, streams, map.module_aliases().to_vec())
        });
    }
    Ok(prepared)
}

fn prepare_plan(
    options: &Build,
    census: &mut census::Census,
    recording: Option<&build_record::Recording<'_>>,
    cold_entries: ColdEntries,
    drawing_transport: drawing::Transport,
    source: &Compiled,
    installed: &mut Option<contract::SourceMap>,
    app: &Path,
    lookup: &mut ResolveInput,
) -> Result<Prepared, Vec<Diagnostic>> {
    let check_only = census.check_only;
    let progress = census.jobs.progress;
    let begin = || {
        contract_syntax::progress::phase_for(progress, "web_prepare", || {
            [
                ("nodes", source.0.nodes.len()),
                ("check_only", usize::from(check_only)),
            ]
        })
    };
    let preparing = begin();
    // Admission, emission and refusal ranges must use the same installed names.
    let (plan, map) = source;
    let reading = census.edit_only.then(edit_timing::start).flatten();
    let manifest = build_inputs::admit(options, census, map, reading).map_err(|d| vec![*d])?;
    let mut publication = build_inputs::Publication::new(map);
    // Report source refusals before an invalid install, as for an in-app package.
    let links = publication
        .installed_sources(app, map)
        .map(|published| *installed = published);
    let map = installed.as_ref().unwrap_or(map);
    admission::account_sources(plan, map, app, &manifest.0.json).map_err(|d| vec![*d])?;
    let addresses = address_check::diagnostics(plan, map, app)
        .map_err(diagnostic::input_error(
            "Repair the plan expression or URL template",
        ))
        .map_err(|d| vec![*d])?;
    if !addresses.is_empty() {
        return Err(addresses);
    }
    links.map_err(|d| vec![*d])?;
    let mut router_cache = plan::RouterCache::default();
    let mut faces = assets::Faces::new(
        !(census.check_only || options.development),
        census.jobs.clone(),
    );
    let mut prepare = |census: &mut census::Census, entries, preparing| {
        prepare_inner(
            options,
            census,
            &mut router_cache,
            &mut faces,
            recording,
            entries,
            drawing_transport,
            app,
            plan,
            map,
            manifest,
            &publication,
            lookup,
            preparing,
        )
    };
    let mut result = prepare(census, cold_entries, preparing);
    // A shell with no large route views keeps the ordinary cached script, byte for byte.
    let unsplit_shell = result.is_ok() && census.shell_codec.is_some() && census.regions.is_none();
    if unsplit_shell
        || census.literal_regions
            && (result.is_err() || census.regions.is_none() || !census.refusals.is_empty())
    {
        // The deferred draft has no publication effects. Re-emit through the
        // full session with a fresh census so a refusal cannot change its bytes.
        let reason = if let Some(((site, _, _), refusal)) = census.refusals.first_key_value() {
            format!("{} ({site})", refusal.message)
        } else if let Err(refusal) = &result {
            refusal.message.clone()
        } else {
            "The navigation bindings emitted no cold activation".into()
        };
        let entries = reset_for_retry(census, unsplit_shell, cold_entries);
        drop(result);
        result = prepare(census, entries, begin());
        if let (Ok(prepared), false) = (&mut result, unsplit_shell) {
            prepared.warnings.push(Diagnostic::new(
                diagnostic::REGION_FALLBACK,
                format!("The full route session is published because the cold emission was refused. {reason}"),
            ));
        }
    }
    if result.is_err() {
        census.findings.require_site();
    }
    match (result, census.refusals.is_empty()) {
        (Ok(prepared), true) => Ok(prepared),
        (Err(d), true) => Err(vec![*d]),
        (result, false) => {
            // A refusal names a handler by its row in the lowered plan.
            let mut plan = plan.clone();
            plan::omit_inert(&mut plan);
            let mut errors = census.diagnostics(&plan::Plan::new(&plan), map, app);
            if let Err(d) = result {
                errors.push(*d);
            }
            errors.sort_by(|a, b| {
                (&a.id, &a.message, &a.actual).cmp(&(&b.id, &b.message, &b.actual))
            });
            // Each element that uses a line reports what is wrong with it.
            let mut told = std::collections::BTreeSet::new();
            errors.retain(|d| {
                let place = d.range.as_ref();
                place.is_none_or(|at| {
                    told.insert((d.id.clone(), d.message.clone(), at.file.clone(), at.start))
                })
            });
            Err(errors)
        }
    }
}

fn publication_memory(nodes: usize, kept: usize) {
    use contract_syntax::progress;
    if progress::asked() {
        let mut fields = format!(r#""boundary":"web_publish","nodes":{nodes},"kept":{kept}"#);
        if let Some((live, footprint)) = exact_op::memory::usage() {
            fields.push_str(&format!(
                r#","live_bytes":{live},"footprint_bytes":{footprint}"#
            ));
        }
        progress::write(&fields);
    }
}

// Drop the draft's projection and inspector before emitting the full session.
fn reset_for_retry(
    census: &mut census::Census,
    unsplit_shell: bool,
    cold_entries: ColdEntries,
) -> ColdEntries {
    let previous = std::mem::take(census);
    census.title = previous.title;
    census.lang = previous.lang;
    census.edit_scheme = previous.edit_scheme;
    census.check_only = previous.check_only;
    census.unpublished = previous.unpublished;
    census.dev_previews = previous.dev_previews;
    census.jobs = previous.jobs;
    census.findings = previous.findings;
    census.findings.restart();
    census.offline = previous.offline;
    census.surfaces = previous.surfaces;
    census.outer_fit = previous.outer_fit;
    census.prepare_requests = previous.prepare_requests;
    census.asset_cache = previous.asset_cache;
    census.app_bundle = previous.app_bundle;
    census.app_code = previous.app_code;
    census.dev_site = previous.dev_site;
    census.agent_manifest = previous.agent_manifest;
    census.test_hooks = previous.test_hooks;
    census.session_selection = previous.session_selection;
    census.compile_session = previous.compile_session;
    #[cfg(test)]
    {
        census.omit = previous.omit;
        census.first_expression_refusal = previous.first_expression_refusal;
        census.seed_release_omissions = previous.seed_release_omissions;
        census.publication_work = previous.publication_work;
        census.scan_route_patterns = previous.scan_route_patterns;
    }
    let mut entries = ColdEntries::Full;
    if unsplit_shell && previous.dev_split {
        // The next builds of the session print the shell as `cold_entries` says and can take
        // this site (LLP 1243.001 D5), but not the draft.
        entries = cold_entries;
        if let Some(site) = &mut census.dev_site {
            site.forget();
        }
    }
    entries
}

pub(crate) fn lower_plan(
    plan: &mut exact_plan::Plan,
    manifest: &contract::Manifest,
    production: bool,
) -> Result<(), Box<Diagnostic>> {
    crate::web_persist::lower(plan);
    admission::auth::lower(plan, &manifest.json);
    app_data::delivery(plan, manifest, production)?;
    admission::authored_data(&manifest.json)?;
    admission::omit_native_hatch_props(plan);
    plan::omit_inert(plan);
    grouped::neutral(plan);
    Ok(())
}
