//! From an app's directory to its checked plan, for each kind of build.

use super::*;
use crate::diagnostic;

/// Publication choices for comparing the deferred and full session paths.
#[derive(Clone, Copy)]
pub enum ColdEntries {
    Automatic,
    Full,
    /// Exercise the deferred emitter independently of the production admission rule.
    CompareDeferred,
}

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
    prepare_for(
        options,
        census,
        None,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        checked,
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
    checked: Option<&Compiled>,
    mut session: Option<&mut contract::CompileSession>,
    resolve: &mut ResolveInput,
) -> Result<Prepared, Vec<Diagnostic>> {
    use diagnostic::{refusal, IO};
    let app = options.app.canonicalize().map_err(|e| {
        vec![refusal(
            IO,
            format!("Cannot open app: {e}"),
            "Pass an existing app directory",
        )]
    })?;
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
    let (source, layout_warnings) = if let Some(source) = checked {
        (source, Vec::new())
    } else {
        let entry = app.join("app.contract");
        let compiling = census.edit_only.then(edit_timing::start).flatten();
        let (source, warnings) = compile_publication_warned(&entry, census, session.as_deref_mut())
            .map_err(|errors| {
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
        (&*local.insert(source), warnings)
    };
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
    if let Some(unpruned) = (source.1.unpruned()).or_else(|| publishes.then(settles)?) {
        let outer_fit = census.embed.is_some();
        let jobs = census.jobs.clone();
        let assets = census.asset_cache.clone();
        let mut check = |unpruned| {
            let mut census = census::Census::default();
            census.check_only = true;
            census.dev_previews = true;
            census.jobs = jobs.clone();
            // Files that the last build published need no new check.
            census.asset_cache.clone_from(&assets);
            census.outer_fit = outer_fit;
            prepare_for(
                options,
                &mut census,
                None,
                cold_entries,
                drawing_transport,
                Some(unpruned),
                None,
                &mut lookup,
            )
        };
        if let Err(errors) = check(unpruned) {
            if source.1.unpruned().is_none() {
                return Err(errors);
            }
            // The page can depend on state that its emitted plan has outside the condition.
            let mut lifted = unpruned.clone();
            bindings::lift_constant_arms(&mut lifted.0);
            check(&lifted).map_err(|_| errors)?;
        }
    }
    let mut router_cache = plan::RouterCache::default();
    let mut faces = assets::Faces::new(
        !(census.check_only || options.development),
        census.jobs.clone(),
    );
    let mut prepare = |census: &mut census::Census, entries| {
        prepare_inner(
            options,
            census,
            &mut router_cache,
            &mut faces,
            recording,
            entries,
            drawing_transport,
            &app,
            source,
            &mut lookup,
        )
    };
    let mut result = prepare(census, cold_entries);
    // A shell with no large route views keeps the ordinary cached script, byte for byte.
    let unsplit_shell = result.is_ok() && census.shell_codec.is_some() && census.regions.is_none();
    if unsplit_shell
        || census.literal_regions
            && (result.is_err() || census.regions.is_none() || !census.refusals.is_empty())
    {
        // The deferred draft has no publication effects. Re-emit through the
        // full session with a fresh census so a refusal cannot change its bytes.
        let previous = std::mem::take(census);
        let reason = if let Some(((site, _, _), refusal)) = previous.refusals.first_key_value() {
            format!("{} ({site})", refusal.message)
        } else if let Err(refusal) = &result {
            refusal.message.clone()
        } else {
            "The navigation bindings emitted no cold activation".into()
        };
        census.check_only = previous.check_only;
        census.dev_previews = previous.dev_previews;
        census.jobs = previous.jobs;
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
        result = prepare(census, entries);
        if let (Ok(prepared), false) = (&mut result, unsplit_shell) {
            prepared.warnings.push(Diagnostic::new(
                diagnostic::REGION_FALLBACK,
                format!("The full route session is published because the cold emission was refused. {reason}"),
            ));
        }
    }
    match (result, census.refusals.is_empty()) {
        (Ok(mut prepared), true) => {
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
                    let streams = streams.map(|(name, _)| name.to_string()).collect();
                    (Box::new(plan), auth, streams)
                });
            }
            Ok(prepared)
        }
        (Err(d), true) => {
            let mut errors = std::mem::take(&mut census.additional_refusals);
            errors.push(*d);
            Err(errors)
        }
        (result, false) => {
            let (plan, map) = source;
            // A refusal names a handler by its row in the lowered plan.
            let mut plan = plan.clone();
            crate::events::omit_inert(&mut plan);
            let mut errors = census.diagnostics(&plan::Plan::new(&plan), map, &app);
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
    crate::events::omit_inert(plan);
    grouped::neutral(plan);
    Ok(())
}
