//! Explicit session-owned Contract compiler context (`LLP 1243.003` D1–D4, `P12`).
//!
//! Owns overlays (`contract_overlays`, `design_overlay`), optional [`WorkspacePolicy`],
//! Forma design-server retention state ([`crate::Kept`]), and a [`SessionCache`] for parsed
//! files, reference summaries, designs, static data and the last ordinary plan.
//!
//! Multiple [`CompileSession`] instances may run concurrently on separate threads with
//! conflicting overlays and policies without cross-talk or process-wide/thread-local state.

use crate::build_advice::Advised;
use crate::cache::{CacheStats, SessionCache};
use crate::cx::{contract_key, design_key, CompileCx};
use crate::edits::{display_for_target, CheckReport};
use crate::forma_params::AppParams;
use crate::lowered::CheckedSelection;
use crate::retained::{Check, Retained, Stop};
use crate::symbols::PartialSymbols;
use crate::workspace_policy::{diagnostic_source, ActivePolicy};
use crate::{
    CompileError, GraphBase, Kept, PortCompiled, PreflightDiagnostic, SourceGraph, SourceMap,
    WorkspacePolicy,
};
use contract_syntax::UndecidedPlatform;
use exact_plan::Plan;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Explicit session-owned compiler state (`LLP 1243.003` D1–D4, `P12`).
#[derive(Default)]
pub struct CompileSession {
    observed_paths: Option<Vec<PathBuf>>,
    contract_overlays: BTreeMap<PathBuf, Arc<str>>,
    design_overlay: Option<(PathBuf, Arc<str>)>,
    workspace_policy: Option<WorkspacePolicy>,
    retained: Option<Kept>,
    pub(crate) cache: SessionCache,
    /// The target whose files a call reads when it names none.
    target: Option<String>,
    /// What the last call selected, if it was a language check for a target.
    checked: Option<CheckedSelection>,
    /// Whether an admission gives what its target refuses in the program without the arms of other
    /// platforms, even if the target takes the whole program.
    pub refuse_whole: bool,
    /// Whether an admission since this was cleared took the whole program instead.
    pub took_whole: bool,
    target_warnings: Vec<CompileError>,
    /// Number the elements of a web client shell so that an element added to one view leaves the
    /// numbers of the other views alone, for a page that keeps the views it has loaded.
    pub spaced_views: bool,
    /// The program runs without a host.
    hostless: bool,
    authored_test: bool,
}

impl CompileSession {
    /// Collect the input paths visited during this build, including unsuccessful lookups.
    /// Development hosts watch the returned paths alongside their ordinary directory walk.
    pub fn observe_source_paths<T>(
        &mut self,
        compile: impl FnOnce(&mut Self) -> T,
    ) -> (T, Vec<PathBuf>) {
        let outer = self.observed_paths.replace(Vec::new());
        let result = compile(self);
        let mut paths = std::mem::replace(&mut self.observed_paths, outer).unwrap_or_default();
        paths.sort_unstable();
        paths.dedup();
        if let Some(outer) = &mut self.observed_paths {
            outer.extend_from_slice(&paths);
        }
        (result, paths)
    }

    /// Include a disk lookup made by the host while it builds from this session.
    /// Keep the authored path so creating a missing file or retargeting a symlink is observable.
    pub fn record_input_lookup(&mut self, path: &Path) {
        if let Some(paths) = &mut self.observed_paths {
            paths.push(path.to_owned());
        }
    }

    /// Creates an empty compiler session with no overlays, no workspace policy, and an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a session that reads the sources of a page for `target` (LLP 1091). Without a
    /// target, the program runs without a host: each `by platform` import reads the file it
    /// names, and `exactPage().platform` answers `"web"` on every machine.
    pub fn for_target(target: Option<&str>) -> Self {
        Self {
            target: target.map(str::to_owned),
            hostless: target.is_none(),
            ..Self::default()
        }
    }

    /// Creates a [`for_target`](Self::for_target) session for authored tests, which can answer
    /// the calls of Exact packages.
    pub fn for_test(target: Option<&str>) -> Self {
        Self {
            authored_test: true,
            hostless: true,
            ..Self::for_target(target)
        }
    }

    /// Creates a compiler session governed by an explicit [`WorkspacePolicy`] (`LLP 1238.001`).
    pub fn with_workspace_policy(policy: WorkspacePolicy) -> Self {
        Self {
            workspace_policy: Some(policy),
            ..Self::default()
        }
    }

    /// Sets or replaces the active [`WorkspacePolicy`] for this session.
    pub fn set_workspace_policy(&mut self, policy: Option<WorkspacePolicy>) {
        self.workspace_policy = policy;
    }

    /// Returns the session's active [`WorkspacePolicy`], if any.
    pub fn workspace_policy(&self) -> Option<&WorkspacePolicy> {
        self.workspace_policy.as_ref()
    }

    /// Installs or updates an in-memory `.contract` overlay for `path`.
    pub fn set_contract_overlay(&mut self, path: impl Into<PathBuf>, text: impl Into<Arc<str>>) {
        let raw = path.into();
        let canon = contract_key(&raw);
        let text: Arc<str> = text.into();
        if canon != raw {
            self.contract_overlays.insert(raw, text.clone());
        }
        self.contract_overlays.insert(canon, text);
    }

    /// Replaces all `.contract` overlays for this session.
    pub fn set_contract_overlays<I, P, S>(&mut self, overlays: I)
    where
        I: IntoIterator<Item = (P, S)>,
        P: Into<PathBuf>,
        S: Into<Arc<str>>,
    {
        self.contract_overlays.clear();
        for (path, text) in overlays {
            self.set_contract_overlay(path, text);
        }
    }

    /// Clears all `.contract` overlays.
    pub fn clear_contract_overlays(&mut self) {
        self.contract_overlays.clear();
    }

    /// Sets or clears the in-memory `.forma` design overlay for `path`.
    pub fn set_design_overlay(&mut self, overlay: Option<(PathBuf, Arc<str>)>) {
        self.design_overlay = overlay.map(|(p, t)| (design_key(&p), t));
    }

    /// Returns the current `.forma` design overlay text for `path`, if set.
    pub fn design_overlay(&self, path: &Path) -> Option<&str> {
        let key = design_key(path);
        let (held, text) = self.design_overlay.as_ref()?;
        (*held == key).then_some(text.as_ref())
    }

    /// Returns the current `.contract` overlay text for `path`, if set.
    pub fn contract_overlay(&self, path: &Path) -> Option<&str> {
        let key = contract_key(path);
        self.contract_overlays
            .get(&key)
            .or_else(|| self.contract_overlays.get(path))
            .map(Arc::as_ref)
    }

    /// Parse a `.forma` design through this session's content-addressed `ParsedDesignCache`.
    pub fn parse_design(
        &mut self,
        text: &str,
    ) -> Result<Arc<exact_forma::Design>, Vec<exact_forma::Diagnostic>> {
        self.cache.parse_design(text)
    }

    /// Cache statistics for this session.
    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    /// Reset cache counters (keeps cached entries intact).
    pub fn reset_cache_stats(&mut self) {
        self.cache.reset_stats();
    }

    /// Clear the front-end caches and the last lowered plan.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Retained design-server program cache (`Kept`).
    pub fn retained(&self) -> Option<&Kept> {
        self.retained.as_ref()
    }

    /// Mutable access to retained design-server program cache (`Kept`).
    pub fn retained_mut(&mut self) -> &mut Option<Kept> {
        &mut self.retained
    }

    /// Run `f` with a fresh [`CompileCx`] referencing this session's overlays, policy, and cache.
    pub(crate) fn with_cx<R>(&mut self, f: impl FnOnce(&mut CompileCx<'_>) -> R) -> R {
        let mut cx = CompileCx {
            contract_overlays: self.contract_overlays.clone(),
            design_overlay: self.design_overlay.clone(),
            preview: None,
            as_written: false,
            design_app: None,
            policy: self
                .workspace_policy
                .as_ref()
                .map(ActivePolicy::from_policy),
            cache: Some(&mut self.cache),
            retention: None,
            authored_test: self.authored_test,
            hostless: self.hostless,
            spaced_views: self.spaced_views,
            verification_entry: None,
            page_target: self.target.clone(),
            publishing: false,
            selected: None,
            selected_ready: None,
            #[cfg(test)]
            overlapped: 0,
            #[cfg(test)]
            serial: false,
            checked: None,
            refuse_whole: self.refuse_whole,
            took_whole: false,
            target_warnings: Vec::new(),
            signatures: None,
            diagnostic_sources: None,
            observed_paths: self.observed_paths.as_mut(),
        };
        let result = f(&mut cx);
        self.design_overlay = cx.design_overlay;
        self.checked = cx.checked;
        self.took_whole |= cx.took_whole;
        self.target_warnings.append(&mut cx.target_warnings);
        result
    }

    /// Run `f` as the call that follows a language check: a program the check selected from the
    /// same sources needs no second check.
    fn with_checked_cx<R>(&mut self, f: impl FnOnce(&mut CompileCx<'_>) -> R) -> R {
        let checked = self.checked.take();
        self.with_cx(|cx| {
            cx.checked = checked;
            f(cx)
        })
    }

    /// Compile the Contract program at `path` inside this session, reusing cached inputs and plans.
    pub fn compile_path(&mut self, path: &Path) -> Result<Plan, CompileError> {
        self.with_cx(|cx| crate::compile_path_in(cx, path))
    }

    /// [`compile_path_mapped`](Self::compile_path_mapped) with the declaration sites that
    /// verification reads. A test session for a target refuses what that one does.
    pub fn compile_path_for_verification(
        &mut self,
        path: &Path,
    ) -> Result<(Plan, SourceMap), CompileError> {
        let compiled = self.with_cx(|cx| crate::compile_path_for_verification_in(cx, path))?;
        self.supported(compiled)
    }

    /// Compile with the origin collection port and sites captured as `capture`.
    pub fn compile_path_captured(
        &mut self,
        path: &Path,
        capture: contract_lower::CaptureSites,
    ) -> Result<PortCompiled, CompileError> {
        let target = self.target.clone();
        self.with_cx(|cx| crate::collection::ported_in(cx, path, capture, target.as_deref()))
            .map_err(crate::first)
    }

    /// Compile the Contract program at `path` with all diagnostics inside this session.
    pub fn compile_path_all(
        &mut self,
        path: &Path,
        mapped: bool,
    ) -> Result<(Plan, Option<SourceMap>), Vec<CompileError>> {
        self.with_cx(|cx| crate::compile_path_all_in(cx, path, mapped))
    }

    /// Compile the Contract program at `path` with source provenance inside this session. A test
    /// session for a target also refuses what the target's host cannot run.
    pub fn compile_path_mapped(&mut self, path: &Path) -> Result<(Plan, SourceMap), CompileError> {
        let compiled = self.with_cx(|cx| crate::compile_path_mapped_in(cx, path))?;
        self.supported(compiled)
    }

    fn supported(&self, (plan, map): (Plan, SourceMap)) -> Result<(Plan, SourceMap), CompileError> {
        if let Some(target) = self.target.as_deref().filter(|_| self.authored_test) {
            map.check_host_support(target, &plan)
                .map_err(crate::first)?;
        }
        Ok((plan, map))
    }

    /// Compile for web publication inside this session, reusing cached inputs and plans.
    pub fn compile_path_mapped_with_omissions(
        &mut self,
        path: &Path,
        development_provenance: bool,
    ) -> Result<(Plan, SourceMap), Vec<CompileError>> {
        self.with_checked_cx(|cx| {
            crate::map::compile_path_mapped_with_omissions_in(cx, path, development_provenance)
        })
    }

    /// Run host preflight against the package's collection capability. A target refusal
    /// may name an import the host-neutral check accepted without a diagnostic.
    pub fn check_target(
        &mut self,
        path: &Path,
        target: Option<&str>,
        files: &mut BTreeMap<String, String>,
    ) -> Result<PortCompiled, Vec<CompileError>> {
        self.with_checked_cx(|cx| {
            cx.diagnostic_sources = Some(BTreeMap::new());
            let mut compiled = crate::collection::compile_in(
                cx,
                path,
                contract_lower::CaptureSites::Admission,
                true,
                target,
            );
            if target.is_none() {
                compiled = compiled.and_then(crate::collection::check_preview);
            }
            if let Err(errors) = &compiled {
                let mut sources = cx.diagnostic_sources.take().unwrap();
                let paths = errors.iter().flat_map(|error| {
                    let related = error.related.iter().filter_map(|r| r.file.as_deref());
                    error.file.as_deref().into_iter().chain(related)
                });
                for path in paths {
                    let name = path.to_string_lossy();
                    // The graph keeps its Contract sources, so a Contract file it lacks was
                    // refused and stays unread. The report can hold an unsaved text.
                    let refused = path.extension().is_some_and(|e| e == "contract");
                    let text = match sources.remove(path) {
                        Some(text) => Some(text.to_string()),
                        None if refused || files.contains_key(name.as_ref()) => None,
                        None => diagnostic_source(cx.policy.as_mut(), path, None),
                    };
                    if let Some(text) = text {
                        files.insert(name.into_owned(), text);
                    }
                }
            }
            // Presenter checks need every authored control and its own locations.
            compiled.map(|app| match app {
                PortCompiled::Ordinary(plan, map) => {
                    let (plan, map) = map.into_admission(plan);
                    PortCompiled::Ordinary(plan, map)
                }
                _ => app,
            })
        })
    }

    /// Compile for web publication inside this session while also collecting lowering warnings.
    pub fn compile_path_mapped_with_omissions_and_warnings(
        &mut self,
        path: &Path,
        development_provenance: bool,
        warnings: &mut Vec<CompileError>,
    ) -> Result<(Plan, SourceMap), Vec<CompileError>> {
        self.with_checked_cx(|cx| {
            crate::map::compile_path_mapped_with_omissions_warned_in(
                cx,
                path,
                development_provenance,
                Some(warnings),
            )
        })
    }

    /// Compile one named sample through native admission without caching it as the app.
    pub fn compile_dev_preview(
        &mut self,
        path: &Path,
        target: &str,
        name: &str,
    ) -> Result<PortCompiled, Vec<CompileError>> {
        self.with_cx(|cx| {
            cx.preview = Some(name.to_owned());
            cx.cache = None;
            crate::collection::ported_in(
                cx,
                path,
                contract_lower::CaptureSites::Admission,
                Some(target),
            )
        })
    }

    /// Compile a ported target with the authored locations used by native preflight.
    pub fn compile_path_ported_for_target(
        &mut self,
        path: &Path,
        target: &str,
    ) -> Result<PortCompiled, Vec<CompileError>> {
        self.with_cx(|cx| {
            crate::collection::ported_in(
                cx,
                path,
                contract_lower::CaptureSites::Admission,
                Some(target),
            )
        })
    }

    /// Compile a host-neutral publication with source sites for preview admission.
    pub fn compile_path_ported(&mut self, path: &Path) -> Result<PortCompiled, Vec<CompileError>> {
        self.with_cx(|cx| {
            crate::collection::ported_in(cx, path, contract_lower::CaptureSites::Admission, None)
        })
    }

    /// Compile for `contract build` with offline preflight inside this session.
    pub fn compile_path_for_build(
        &mut self,
        path: &Path,
        profile: contract_lower::Profile,
        target: Option<&str>,
    ) -> Result<Advised, Vec<PreflightDiagnostic>> {
        let purpose = crate::build_advice::Purpose::Build(target, None);
        self.with_cx(|cx| crate::build_advice::compile_in(cx, path, true, profile, purpose))
    }

    /// Build the source graph for `path` inside this session.
    pub fn source_graph(&mut self, path: &Path) -> SourceGraph {
        self.source_graph_base(path)
            .map_or_else(|refused| refused, |base| base.tail())
    }

    /// Build the Contract half of the source graph inside this session.
    pub fn source_graph_base(&mut self, path: &Path) -> Result<GraphBase, SourceGraph> {
        self.with_cx(|cx| crate::source_graph_base_in(cx, path))
    }

    /// Compute the app's Forma component params inside this session.
    pub fn params_of(&mut self, app_contract: &Path) -> AppParams {
        self.with_cx(|cx| crate::forma_params::params_of_in(cx, app_contract))
    }

    /// Check and publish a token edit inside this session (updating any staged design overlay).
    pub fn edit_design_token(
        &mut self,
        app: &Path,
        name: &str,
        value: &str,
        publish: impl FnOnce(Plan, SourceMap) -> Result<(), String>,
    ) -> Result<exact_forma::FileEdit, String> {
        let target = self.target.clone();
        self.edit_design_token_for_target(app, name, value, target.as_deref(), false, publish)
    }

    /// Recompile with the platform used for the current design.
    pub fn edit_design_token_for_target(
        &mut self,
        app: &Path,
        name: &str,
        value: &str,
        target: Option<&str>,
        verification: bool,
        publish: impl FnOnce(Plan, SourceMap) -> Result<(), String>,
    ) -> Result<exact_forma::FileEdit, String> {
        self.with_cx(|cx| {
            cx.page_target = target.map(str::to_owned);
            cx.verification_entry = verification.then(|| app.to_owned());
            crate::forma_params::edit_design_token_in(cx, app, name, value, publish)
        })
    }

    /// Run a design-server retention build inside this session.
    pub fn retention_build(&mut self, path: &Path, offered: Option<Kept>) -> Retained {
        self.with_cx(|cx| crate::retained::retention_build_in(cx, path, offered))
    }

    /// Run a design-server incremental write check inside this session.
    pub fn check_path_reusing(
        &mut self,
        path: &Path,
        kept: &mut Option<Kept>,
        stop: Stop,
    ) -> Check {
        self.with_cx(|cx| crate::retained::check_path_reusing_in(cx, path, kept, stop))
    }

    /// Query `symbols_json` inside this session.
    pub fn symbols_json(
        &mut self,
        path: &Path,
        name: Option<&str>,
    ) -> Result<String, PartialSymbols> {
        self.with_cx(|cx| crate::symbols::symbols_in(cx, path, name, false))
    }

    /// Query `editor_symbols_json` inside this session.
    pub fn editor_symbols_json(
        &mut self,
        path: &Path,
        name: Option<&str>,
    ) -> Result<String, PartialSymbols> {
        self.with_cx(|cx| crate::symbols::symbols_in(cx, path, name, true))
    }

    /// Render a source excerpt for `error`, reading any overlaid text held by this session.
    pub fn excerpt(&self, error: &CompileError) -> String {
        crate::excerpt::excerpt_with(error, |p| self.contract_overlay(p).map(str::to_owned))
    }

    /// One diagnostic in several places, as `same` gathers them: the first with its excerpt, then
    /// where the others are.
    pub fn said(&self, places: &[impl std::borrow::Borrow<CompileError>]) -> String {
        let [first, others @ ..] = places else {
            return String::new();
        };
        let first = first.borrow();
        let mut text = format!("{first}{}", self.excerpt(first));
        for (i, other) in others.iter().map(|e| e.borrow()).enumerate() {
            text.push_str(if i == 0 { "\n  also at " } else { ", " });
            if let Some(file) = &other.file {
                text.push_str(&format!("{}:", file.display()));
            }
            text.push_str(&other.span.to_string());
        }
        text
    }

    /// Check `src` at `path` under this session's workspace policy, overlays, and Layer 1 cache
    /// (`LLP 1238.001`, `LLP 1243.003` D3).
    pub fn check_path_source(&mut self, path: &Path, src: &str) -> CheckReport {
        let target = self.target.clone();
        self.check_path_source_for_target(path, src, target.as_deref())
    }

    /// Check the same page answers as the target's subsequent admission.
    pub fn check_path_source_for_target(
        &mut self,
        path: &Path,
        src: &str,
        host: Option<&str>,
    ) -> CheckReport {
        self.target_warnings.clear();
        self.with_cx(|cx| {
            cx.page_target = host.map(str::to_owned);
            crate::edits::check_path_source_in(cx, path, src)
        })
    }

    /// Why each condition on the platform that `host` cannot decide keeps its alternatives
    /// (LLP 1258.003 D4). A file is named by its full path.
    pub fn undecided_platform(
        &mut self,
        path: &Path,
        host: &str,
    ) -> Result<Vec<UndecidedPlatform<exact_diag::Range>>, Vec<CompileError>> {
        self.with_cx(|cx| {
            cx.page_target = Some(host.to_owned());
            let root = crate::app_root(path)?;
            let entry = crate::sources::read_entry_source(cx, &root, path).map_err(|e| vec![e])?;
            let (file, sources) = crate::sources::load_in(cx, path, &entry.text, &root)?;
            let program = sources.selected.as_deref().unwrap_or(&file);
            let known = &exact_plan::page::PLATFORMS;
            let found = contract_syntax::undecided_platform(program, host, known);
            let place = |span: contract_syntax::Span| {
                let file = sources.path(span).to_string_lossy().into_owned();
                let text = &sources.texts[span.source_id as usize];
                crate::edits::diagnostic_ranges(file, text)(span)
            };
            let found = found.into_iter().filter_map(|undecided| {
                Some(UndecidedPlatform {
                    condition: place(undecided.condition)?,
                    input: place(undecided.input)?,
                    reason: undecided.reason,
                    advice: undecided.advice,
                    kept: undecided.kept.into_iter().filter_map(place).collect(),
                })
            });
            Ok(found.collect())
        })
    }

    /// Add to `report` what only the target of the admission that followed it warns about. A check
    /// compiles an app that compares the platform for no host (LLP 1258.003 D4).
    pub fn add_target_warnings(&mut self, path: &Path, report: &mut CheckReport) {
        let entry = contract_key(path);
        for error in std::mem::take(&mut self.target_warnings) {
            // The admission can write the path of a file in another way than the check. The span
            // identifies the file too.
            let same = |known: &CompileError| {
                (known.span, &known.id, &known.message) == (error.span, &error.id, &error.message)
            };
            if report.diagnostics.iter().any(|known| same(&known.error)) {
                continue;
            }
            self.add_error(path, &entry, report, error);
        }
    }

    /// Add to `report` what an admission after it refused.
    pub fn add_target_errors(
        &mut self,
        path: &Path,
        report: &mut CheckReport,
        errors: Vec<CompileError>,
    ) {
        report.ok = false;
        let entry = contract_key(path);
        for error in errors {
            self.add_error(path, &entry, report, error);
        }
    }

    fn add_error(
        &mut self,
        path: &Path,
        entry: &Path,
        report: &mut CheckReport,
        mut error: CompileError,
    ) {
        let file = error.file.as_deref().unwrap_or(path);
        let shown = display_for_target(&report.file, entry, file);
        if !report.files.contains_key(&shown) {
            let text = self.with_cx(|cx| {
                let held = cx.contract_text(file);
                held.or_else(|| diagnostic_source(cx.policy.as_mut(), file, None))
            });
            report.files.insert(shown.clone(), text.unwrap_or_default());
        }
        error.file = Some(Path::new(&shown).into());
        report.diagnostics.push(error.into());
    }

    /// Run `check_path_source` with a temporary per-call overlay map merged on top of the
    /// session's overlays, leaving the session's overlays unchanged afterward.
    pub fn check_path_source_with_overlays(
        &mut self,
        path: &Path,
        src: &str,
        extra_overlays: &[(PathBuf, String)],
    ) -> CheckReport {
        if extra_overlays.is_empty() {
            return self.check_path_source(path, src);
        }
        let saved = self.contract_overlays.clone();
        for (p, t) in extra_overlays {
            self.set_contract_overlay(p.clone(), t.as_str());
        }
        let report = self.check_path_source(path, src);
        self.contract_overlays = saved;
        report
    }
}
