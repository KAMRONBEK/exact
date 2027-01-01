//! Public build entrypoints and publication wrappers for `exact-static-web`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use exact_op::{Envelope, Outcome, Receipt};
use serde_json::json;

use crate::{
    app_data, build_record, census, control, drawing, list_hint, output, prepare_for, Build,
    ColdEntries, Compiled, Measure,
};

/// Run publication preparation, collecting its refusals without writing output.
pub fn check(options: &Build) -> Vec<exact_diag::Diagnostic> {
    crate::prepare(options).err().unwrap_or_default()
}

pub fn build(options: &Build) -> Envelope {
    build_recorded(options, None)
}

/// Build without measuring Brotli-11 sizes (`Measure::RawOnly`), for `exact dev`
/// and human-readable `--dev` CLI runs (`LLP 1243.001` D1).
pub fn build_unmeasured(options: &Build) -> Envelope {
    build_recorded_with_measure(options, None, Measure::RawOnly)
}

/// Publish a development page with the state reader and app source interceptor.
pub fn build_with_test_hooks(options: &Build) -> Envelope {
    build_recorded_with_test_hooks(options, None, Measure::RawOnly)
}

pub fn build_recorded_with_test_hooks(
    options: &Build,
    recording: Option<&build_record::Recording<'_>>,
    measure: Measure,
) -> Envelope {
    if !options.development {
        return crate::usage("--test-hooks needs --dev");
    }
    if options.fragment.is_some() {
        return crate::usage("--test-hooks needs a standalone page. Remove --fragment");
    }
    let mut census = census::Census::default();
    census.test_hooks = true;
    build_for(
        options,
        recording,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        measure,
        &mut census,
    )
}

/// Only the publisher owns these files, under one run on one filesystem.
#[derive(Default)]
pub struct DevSession {
    compiler: contract::CompileSession,
    cache: DevCache,
}

#[derive(Default)]
struct DevCache {
    assets: std::sync::Arc<crate::assets::Cache>,
    app_bundle: exact_js_ts_build::AppBundleCache,
    app_code: crate::app_data::code::Cache,
    site: crate::module_edit::Cache,
    /// The last client shell had no view worth a file of its own, so the next build does not try
    /// to split it first.
    whole_shell: bool,
    split: crate::regions::kept::Kept,
    surfaces: Option<crate::world::Compile>,
}

impl DevSession {
    /// A session whose builds compile the types under `surfaces` in `app.json`.
    pub fn with_surfaces(compile: crate::world::Compile) -> Self {
        let mut session = Self::default();
        session.cache.surfaces = Some(compile);
        session
    }

    #[cfg(test)]
    pub(crate) fn bundle_builds(&self) -> usize {
        self.cache.app_bundle.builds()
    }

    #[cfg(test)]
    pub(crate) fn sites_reused(&self) -> usize {
        self.cache.site.reused
    }

    #[cfg(test)]
    pub(crate) fn app_code_builds(&self) -> usize {
        self.cache.app_code.builds()
    }

    /// Publish into a new generation when the watcher reports exactly one changed input.
    /// The caller supplies the site of the last successful observed build.
    pub fn publish_translation(
        &mut self,
        old: &Path,
        out: &Path,
        path: &Path,
    ) -> Option<(String, Vec<PathBuf>)> {
        let tag = path.file_stem()?.to_str()?;
        let (_, paths) = self.publish_translation_files(old, out, path)?;
        Some((tag.into(), paths))
    }

    /// Return the languages whose published messages changed, including any that
    /// borrow an edited base message, and the inputs to keep watching.
    pub fn publish_translation_files(
        &mut self,
        old: &Path,
        out: &Path,
        path: &Path,
    ) -> Option<(Vec<String>, Vec<PathBuf>)> {
        if std::env::var_os("EXACT_EMIT_PLAN").is_some() {
            return None;
        }
        let mut edit = self.cache.site.translation.take()?;
        let tags = edit.publish(old, out, path, &self.cache.assets)?;
        let paths = edit.paths.clone();
        self.cache.site.translation = Some(edit);
        Some((tags, paths))
    }

    /// Call this when the last build is not published. The next edit then needs a whole build.
    pub fn forget_translation(&mut self) {
        self.cache.site.translation = None;
    }

    #[cfg(test)]
    pub(crate) fn publication_work(&self) -> (usize, usize) {
        (self.cache.site.compilations, self.cache.site.projections)
    }

    /// Report the actual lookups of this generation even when publication fails.
    pub fn build_observed(&mut self, options: &Build) -> (Envelope, Vec<PathBuf>) {
        self.cache.site.translation = None;
        let result = self.compiler.observe_source_paths(|session| {
            build_cached(options, session, Measure::RawOnly, Some(&mut self.cache))
        });
        if result.0.exit_code != 0 {
            self.cache.site.translation = None;
        }
        if let Some(edit) = &mut self.cache.site.translation {
            edit.paths.clone_from(&result.1);
        }
        result
    }
}

pub fn build_dev(options: &Build, dev: &mut DevSession) -> Envelope {
    build_cached(
        options,
        &mut dev.compiler,
        Measure::RawOnly,
        Some(&mut dev.cache),
    )
}

#[cfg(test)]
pub(crate) fn build_dev_with_census(
    options: &Build,
    dev: &mut DevSession,
    census: &mut census::Census,
) -> Envelope {
    build_cached_in(
        options,
        &mut dev.compiler,
        Measure::RawOnly,
        Some(&mut dev.cache),
        census,
    )
}

/// Build inside an explicit [`contract::CompileSession`] so `exact dev` reuses Layer 1
/// parsed-file, design, and static-data caches across rebuilds (`LLP 1243.003` D2/D3).
pub fn build_in_session(
    options: &Build,
    session: &mut contract::CompileSession,
    measure: Measure,
) -> Envelope {
    build_cached(options, session, measure, None)
}

fn build_cached(
    options: &Build,
    session: &mut contract::CompileSession,
    measure: Measure,
    cache: Option<&mut DevCache>,
) -> Envelope {
    let mut census = census::Census::default();
    build_cached_in(options, session, measure, cache, &mut census)
}

fn build_cached_in(
    options: &Build,
    session: &mut contract::CompileSession,
    measure: Measure,
    mut cache: Option<&mut DevCache>,
    census: &mut census::Census,
) -> Envelope {
    // All builds of the session number the elements alike, also those of a shell that stays whole.
    session.spaced_views = options.development && cache.is_some();
    if let Some(cache) = &mut cache {
        census.dev_previews = true;
        census.dev_split = options.development && !cache.whole_shell;
        census.kept_split = (census.dev_split).then(|| std::mem::take(&mut cache.split));
        census.asset_cache = Some(std::mem::take(&mut cache.assets));
        census.app_bundle = Some(std::mem::take(&mut cache.app_bundle));
        census.app_code = Some(std::mem::take(&mut cache.app_code));
        // Only a development build may keep its documents (LLP 1243.001 D5).
        census.dev_site = (options.development).then(|| std::mem::take(&mut cache.site));
        census.surfaces = crate::world::Compiler::new(cache.surfaces);
    }
    let start = Instant::now();
    let prepared = prepare_for(
        options,
        census,
        None,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        None,
        Some(session),
        &mut |path| {
            // Most of the names that a resolver looks up have no file.
            path.symlink_metadata()?;
            path.canonicalize()
        },
    );
    let result = publish(options, census, measure, start, prepared);
    if let Some(cache) = cache {
        cache.split = census.kept_split.take().unwrap_or_default();
        cache.app_code = census.app_code.take().unwrap_or_default();
        cache.site = census.dev_site.take().unwrap_or_default();
        cache.app_bundle = census.app_bundle.take().unwrap_or_default();
        if result.exit_code == 0 {
            cache.whole_shell = !census.dev_split;
            cache.assets = census.asset_cache.take().unwrap_or_default();
        }
    }
    result
}

/// Build a recorded publication with explicit measurement policy (`LLP 1243.001` D1).
pub fn build_recorded_with_measure(
    options: &Build,
    recording: Option<&build_record::Recording<'_>>,
    measure: Measure,
) -> Envelope {
    build_for(
        options,
        recording,
        ColdEntries::Automatic,
        drawing::Transport::Worker,
        measure,
        &mut Default::default(),
    )
}

pub fn build_with_cold_entries(options: &Build, cold_entries: ColdEntries) -> Envelope {
    build_for(
        options,
        None,
        cold_entries,
        drawing::Transport::Worker,
        Measure::ExactBrotli,
        &mut Default::default(),
    )
}

pub fn build_recorded(
    options: &Build,
    recording: Option<&build_record::Recording<'_>>,
) -> Envelope {
    build_recorded_with_measure(options, recording, Measure::ExactBrotli)
}

/// Builds the page-thread comparison publication for the drawer lab.
#[doc(hidden)]
pub fn build_with_page_drawer_for_lab(options: &Build) -> Envelope {
    build_for(
        options,
        None,
        ColdEntries::Automatic,
        drawing::Transport::PageTrial,
        Measure::ExactBrotli,
        &mut Default::default(),
    )
}

pub(crate) fn build_for(
    options: &Build,
    recording: Option<&build_record::Recording<'_>>,
    cold_entries: ColdEntries,
    drawing_transport: drawing::Transport,
    measure: Measure,
    census: &mut census::Census,
) -> Envelope {
    let start = Instant::now();
    census.offline = true;
    census.surfaces = crate::world::Compiler::new(recording.and_then(|r| r.surfaces));
    let prepared = prepare_for(
        options,
        census,
        recording,
        cold_entries,
        drawing_transport,
        None,
        None,
        &mut Path::canonicalize,
    );
    publish(options, census, measure, start, prepared)
}

fn publish(
    options: &Build,
    census: &mut census::Census,
    measure: Measure,
    start: Instant,
    prepared: Result<crate::Prepared, Vec<exact_diag::Diagnostic>>,
) -> Envelope {
    let (outcome, hash, wasm) = match prepared {
        Ok(mut prepared) => {
            let sites = census.dev_site.as_ref().and_then(|_| {
                prepared
                    .files
                    .keys()
                    .find(|path| path.starts_with("regions/") && path.ends_with(".sites.json"))
                    .cloned()
            });
            #[cfg(test)]
            crate::unbound_tests::check(&prepared.files);
            let packing = contract_syntax::progress::phase("web_assets", || {
                [
                    ("files", prepared.files.len()),
                    ("assets", prepared.assets.len()),
                ]
            });
            let server = prepared
                .server
                .map(|server| server.archive(census, &prepared.plan))
                .transpose();
            let published = server.and_then(|server| {
                output::emit_plan(&options.out, &prepared.plan)?;
                output::publish_recorded(
                    &options.out,
                    prepared.files,
                    prepared.receipt,
                    &mut prepared.assets,
                    measure,
                    server,
                )
            });
            match published {
                Ok(mut outcome) => {
                    packing.end(|| {
                        [
                            ("files", outcome.artifacts.len()),
                            (
                                "bytes",
                                outcome.artifacts.iter().map(|a| a.bytes as usize).sum(),
                            ),
                        ]
                    });
                    if census.asset_cache.is_some() || census.paint.is_some() {
                        census.asset_cache = Some(std::sync::Arc::new(prepared.assets));
                    }
                    outcome.result["closure"] = prepared.closure;
                    if let Some(maps) = prepared.app_source_maps {
                        outcome.result["app_source_maps"] =
                            serde_json::Value::Object(maps.into_iter().collect());
                    }
                    for warning in &prepared.warnings {
                        if warning.id == crate::app_data::types::SKIPPED.name {
                            outcome
                                .text
                                .push_str(&format!("\nwarning: {}", warning.message));
                        }
                    }
                    outcome.findings = prepared.warnings;
                    if !prepared.control_needs.is_empty() {
                        outcome.text += &control::large_presses::notes(
                            prepared.control_needs.iter().filter_map(|(file, needs)| {
                                Some((file.as_str(), needs.early_presses.as_ref()?))
                            }),
                        );
                        outcome.text +=
                            &control::admission::notes(prepared.control_needs.iter().filter_map(
                                |(file, needs)| Some((file.as_str(), needs.early_input.as_ref()?)),
                            ));
                        outcome.result["control_needs"] = json!(prepared.control_needs);
                    }
                    if !prepared.layout_warnings.is_empty() {
                        for warning in &prepared.layout_warnings {
                            outcome.text.push_str(&format!("\nwarning: {warning}"));
                        }
                        outcome.result["layout_warnings"] = json!(prepared.layout_warnings);
                    }
                    if !prepared.static_route_reasons.is_empty() {
                        outcome.result["static_route_reasons"] =
                            json!(prepared.static_route_reasons);
                    }
                    if let Some(loading) = &prepared.route_loading {
                        let carried: Vec<&str> = loading.carried().collect();
                        if !carried.is_empty() {
                            outcome.text.push_str(&format!(
                                "\nOther pages carry the views of: {}. See route_loading in --json",
                                carried.join(", ")
                            ));
                        }
                        outcome.result["route_loading"] = json!(loading);
                    }
                    list_hint::attach(&mut outcome.result, &prepared.long_list_hints);
                    if let Some(sites) = sites {
                        outcome.result["development_sites"] = sites.into();
                    }
                    if let Some(regions) = prepared.regions {
                        outcome.result["regions"] = regions;
                    }
                    if let Some(policies) = prepared.head_policies {
                        outcome.result["head_policies"] = policies;
                    }
                    if let Some(policy) = prepared.permissions_policy {
                        outcome.result["permissions_policy"] = policy.into();
                    }
                    if prepared.local_workers {
                        outcome.result["local_workers"] = true.into();
                    }
                    if let Some((policies, worker, reader_wasm)) = prepared.reader_policies {
                        if let Some(name) = worker {
                            outcome.result["reader_worker"] = name.into();
                            outcome.result["reader_wasm"] = reader_wasm.into();
                        }
                        outcome.result["reader_policies"] = policies;
                    }
                    if let Some(previews) = prepared.previews {
                        previews.record(&mut outcome.result);
                    }
                    if !prepared.statuses.is_empty() {
                        outcome.result["statuses"] = json!(prepared.statuses);
                    }
                    if !prepared.enumerated_urls.is_empty() {
                        outcome.result["enumerated_urls"] = json!(prepared.enumerated_urls);
                    }
                    if let Some(witness) = prepared.lowering_witness {
                        outcome.result["lowering_witness"] = json!(witness);
                    }
                    (
                        outcome,
                        Some(prepared.inputs_sha256),
                        prepared.app_data_wasm_sha256,
                    )
                }
                Err(d) => (
                    Outcome::refused(vec![*d]),
                    Some(prepared.inputs_sha256),
                    None,
                ),
            }
        }
        Err(d) => (Outcome::refused(d), None, None),
    };
    let mut outcome = outcome;
    if outcome
        .findings
        .iter()
        .any(|d| d.severity == exact_diag::Severity::Error)
    {
        let mut counts = BTreeMap::<&str, usize>::new();
        for finding in &outcome.findings {
            *counts.entry(&finding.id).or_default() += 1;
        }
        outcome.text = counts
            .into_iter()
            .map(|(name, count)| format!("{name}: {count}"))
            .collect::<Vec<_>>()
            .join("; ");
    }
    let absent = control::admission::absent();
    control::admission::mark(&mut outcome.text, &mut outcome.result, absent);
    let mut input = json!({
        "app": options.app.to_string_lossy(), "out": options.out.to_string_lossy(), "dev": options.development,
        "fragment": options.fragment, "inputs_sha256": hash,
    });
    if let Some(digest) = wasm {
        input[app_data::WASM_DIGEST] = json!(digest);
    }
    Envelope::new(
        Some("build"),
        outcome,
        Receipt {
            tool: "exact-static-web".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            argv: Vec::new(),
            input,
            elapsed_ms: start.elapsed().as_millis() as u64,
        },
        false,
    )
}

#[cfg(test)]
pub(super) fn compile_publication(
    entry: &Path,
    census: &mut census::Census,
) -> Result<(exact_plan::Plan, contract::SourceMap), Vec<contract::CompileError>> {
    compile_publication_warned(entry, census, None).map(|(source, _)| source)
}

pub(super) fn compile_publication_warned(
    entry: &Path,
    census: &mut census::Census,
    session: Option<&mut contract::CompileSession>,
) -> Result<(Compiled, Vec<String>), Vec<contract::CompileError>> {
    let development = census.development;
    #[cfg(test)]
    let development = development || census.seed_release_omissions;
    #[cfg(test)]
    if let Some(cache) = &mut census.dev_site {
        cache.compilations += 1;
    }
    let mut lowered_warnings = Vec::new();
    let source = match session.or(census.compile_session.as_mut()) {
        Some(session) => session.compile_path_mapped_with_omissions_and_warnings(
            entry,
            development,
            &mut lowered_warnings,
        )?,
        None => contract::compile_path_mapped_with_omissions_and_warnings(
            entry,
            development,
            &mut lowered_warnings,
        )?,
    };
    let file = entry
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("app.contract");
    let (layout, others): (Vec<_>, Vec<_>) = lowered_warnings.into_iter().partition(|w| {
        matches!(
            w.id.as_str(),
            "lower-width-padding" | "lower-visible-ellipsis"
        )
    });
    let mut layout_warnings: Vec<_> = layout
        .into_iter()
        .map(|w| {
            format!(
                "{file}:{}:{}: [{}] {}",
                w.span.line, w.span.col, w.id, w.message
            )
        })
        .collect();
    if !others.is_empty() {
        let (n, s) = (others.len(), if others.len() == 1 { "" } else { "s" });
        layout_warnings.push(format!(
            "run `exact check web` to read {n} compiler warning{s}"
        ));
    }
    #[cfg(test)]
    {
        census.omitted_records += source.1.omitted_style_record_count();
    }
    Ok((source, layout_warnings))
}

#[cfg(test)]
#[path = "build_entry_tests.rs"]
mod tests;
