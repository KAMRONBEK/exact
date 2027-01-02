//! What a check knows before it ends: the findings so far, and the documents that a second check
//! has to project again (LLP 1243.001 D4).

use crate::census::{Census, Records, RefusalKey};
use crate::plan::Plan;
use exact_diag::Diagnostic;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What a check tells while it runs. A later step can still clear every finding.
pub enum Provisional<'a> {
    Finding(&'a Diagnostic),
    /// The check looks whether this many findings also hold where a constant condition is left out.
    Again(usize),
    Cleared,
}

pub type Listen = Arc<dyn Fn(Provisional<'_>) + Send + Sync>;

/// The findings of one projection of a plan. Its workers share them.
#[derive(Default)]
pub(crate) struct Findings {
    listen: Option<Listen>,
    progress: bool,
    pub(crate) may_retry: bool,
    again: Option<Again>,
    seen: Mutex<Seen>,
    projected: AtomicUsize,
}

#[derive(Default)]
struct Seen {
    sites: BTreeSet<RefusalKey>,
    /// Each element that uses a line reports what is wrong with it, and a reader wants it once.
    places: BTreeSet<(String, String, String, usize)>,
    /// The refused documents, with the number of their refusals.
    refused: BTreeMap<String, usize>,
    /// A step failed or needs the files of the complete site.
    needs_site: bool,
    passed: Accounted,
}

/// A second check wants only to know whether anything is still refused.
struct Again {
    files: Vec<String>,
    whole: bool,
    passed: Accounted,
    refused: AtomicBool,
}

/// Records of complete documents only. A refused document can lack its script, so it cannot answer
/// for a later check.
#[derive(Default)]
pub(crate) struct Accounted {
    emitted: Records,
    scripted: BTreeSet<usize>,
    local_sites: Vec<bool>,
    mixed: bool,
    local_turn: bool,
}

impl Accounted {
    pub(crate) fn take(census: &mut Census, sites: &mut Vec<bool>) -> Self {
        Self {
            emitted: std::mem::take(&mut census.emitted),
            scripted: std::mem::take(&mut census.scripted),
            local_sites: std::mem::take(sites),
            mixed: census.mixed,
            local_turn: census.local_turn,
        }
    }

    pub(crate) fn include(&mut self, other: &Self) {
        crate::activation_cache::include(&mut self.emitted, &other.emitted);
        self.scripted.extend(&other.scripted);
        self.mixed |= other.mixed;
        self.local_turn |= other.local_turn;
        if !other.local_sites.is_empty() {
            self.local_sites.resize(other.local_sites.len(), false);
            for (seen, selected) in self.local_sites.iter_mut().zip(&other.local_sites) {
                *seen |= *selected;
            }
        }
    }

    pub(crate) fn restore(self, census: &mut Census, sites: &mut Vec<bool>) {
        census.emitted = self.emitted;
        census.scripted = self.scripted;
        census.mixed = self.mixed;
        census.local_turn = self.local_turn;
        *sites = self.local_sites;
    }
}

impl Findings {
    pub(crate) fn new(jobs: &crate::CheckJobs, may_retry: bool) -> Self {
        Self {
            listen: jobs.listen.clone(),
            progress: jobs.progress,
            may_retry,
            ..Self::default()
        }
    }

    pub(crate) fn again(files: Vec<String>, whole: bool, passed: Accounted) -> Self {
        Self {
            again: Some(Again {
                files,
                whole,
                passed,
                refused: AtomicBool::new(false),
            }),
            ..Self::default()
        }
    }

    pub(crate) fn save(&self, passed: &Accounted) {
        self.seen().passed.include(passed);
    }

    /// A retry runs the same checks after projection as any other publication.
    pub(crate) fn account(&self, census: &mut Census, sites: &mut Vec<bool>) {
        if let Some(again) = &self.again {
            let mut checked = Accounted::take(census, sites);
            checked.include(&again.passed);
            checked.restore(census, sites);
        }
    }

    pub(crate) fn projected(&self) -> usize {
        self.projected.load(Relaxed)
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before the same plan is projected in another form. What was told stays told.
    pub(crate) fn restart(&self) {
        let mut seen = self.seen();
        seen.refused.clear();
        seen.needs_site = false;
        seen.passed = Accounted::default();
        self.projected.store(0, Relaxed);
        if let Some(again) = &self.again {
            again.refused.store(false, Relaxed);
        }
    }

    /// The documents to project, in the order to do it.
    pub(crate) fn select<'r>(
        &self,
        routes: &'r [(String, String)],
        drops_documents: bool,
    ) -> Cow<'r, [(String, String)]> {
        let Some(again) = &self.again else {
            return Cow::Borrowed(routes);
        };
        if again.files.is_empty() {
            return Cow::Borrowed(routes);
        }
        let order: BTreeMap<_, _> = again
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| (f, i))
            .collect();
        let mut docs = routes.to_vec();
        // Even a check that needs every file can stop at the first refusal.
        docs.sort_by_key(|(_, file)| order.get(file).copied().unwrap_or(usize::MAX));
        if drops_documents && !again.whole {
            docs.retain(|(_, file)| order.contains_key(file));
            if docs.len() != order.len() {
                return Cow::Borrowed(routes);
            }
        }
        Cow::Owned(docs)
    }

    /// Another thread has the answer of this second check.
    pub(crate) fn ended(&self) -> bool {
        (self.again.as_ref()).is_some_and(|again| again.refused.load(Relaxed))
    }

    /// Tell what was refused before the first document. A second check ends there.
    pub(crate) fn before_documents(
        &self,
        census: &Census,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &Path,
    ) -> Result<(), Box<Diagnostic>> {
        if !census.refusals.is_empty() {
            self.require_site();
            self.sites(census, plan, map, app, None);
            self.end_again(census, true)?;
        }
        Ok(())
    }

    /// Account for a projected document.
    pub(crate) fn document(
        &self,
        census: &Census,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &Path,
        (url, file): &(String, String),
    ) -> Result<(), Box<Diagnostic>> {
        self.projected.fetch_add(1, Relaxed);
        let refusals = census.refused - census.refused_before;
        if refusals > 0 {
            self.sites(census, plan, map, app, Some(url));
            if self.may_retry {
                self.seen().refused.insert(file.clone(), refusals);
            }
        }
        self.end_again(census, refusals > 0)
    }

    /// Account for a document whose projection failed.
    pub(crate) fn failed(&self, d: &Diagnostic, (url, file): &(String, String)) {
        if let Some(again) = &self.again {
            again.refused.store(true, Relaxed);
            return;
        }
        let mut seen = self.seen();
        if self.may_retry {
            seen.refused.insert(file.clone(), 1);
        }
        if self.heard() {
            self.tell(&mut seen, d, Some(url), false);
        }
    }

    fn end_again(&self, census: &Census, refused: bool) -> Result<(), Box<Diagnostic>> {
        let (Some(again), true) = (&self.again, refused) else {
            return Ok(());
        };
        again.refused.store(true, Relaxed);
        // Another worker can have refused the script of this document. It tells why.
        (census.refusals.values().next()).map_or(Ok(()), |refusal| Err(Box::new(refusal.clone())))
    }

    fn sites(
        &self,
        census: &Census,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &Path,
        url: Option<&str>,
    ) {
        if self.again.is_some() || !self.heard() {
            return;
        }
        let mut seen = self.seen();
        let new = (census.refusals.iter()).filter(|(key, _)| seen.sites.insert((*key).clone()));
        let new: BTreeMap<_, _> = new.map(|(k, d)| (k.clone(), d.clone())).collect();
        if new.is_empty() {
            return;
        }
        let new = Census {
            refusals: new,
            ..Census::default()
        };
        for d in new.diagnostics(plan, map, app) {
            self.tell(&mut seen, &d, url, false);
        }
    }

    fn heard(&self) -> bool {
        self.listen.is_some() || self.progress || contract_syntax::progress::asked()
    }

    fn tell(&self, seen: &mut Seen, d: &Diagnostic, url: Option<&str>, complete: bool) {
        let (file, start) = d.range.as_ref().map_or_else(
            || (d.actual.clone().unwrap_or_default(), usize::MAX),
            |at| (at.file.clone(), at.start),
        );
        let key = (d.id.clone(), d.message.clone(), file, start);
        // Without a range the final result keeps every occurrence. Match the one already
        // reported, then pass through any others with the same text.
        if complete && d.range.is_none() {
            if seen.places.remove(&key) {
                return;
            }
        } else if !seen.places.insert(key) {
            return;
        }
        if let Some(listen) = &self.listen {
            listen(Provisional::Finding(d));
        }
        if self.progress || contract_syntax::progress::asked() {
            let mut row = serde_json::json!({"finding": d.id, "message": d.message});
            if let Some(actual) = &d.actual {
                row["actual"] = actual.as_str().into();
            }
            if let Some(at) = &d.range {
                row["file"] = at.file.as_str().into();
                row["line"] = at.line.into();
                row["column"] = at.column.into();
            }
            if let Some(url) = url {
                row["page"] = url.into();
            }
            let row = row.to_string();
            contract_syntax::progress::write(&row[1..row.len() - 1]);
        }
    }

    pub(crate) fn require_site(&self) {
        if self.may_retry {
            self.seen().needs_site = true;
        }
    }

    /// Direct errors and refusals from later steps have no document callback.
    pub(crate) fn complete(&self, errors: &[Diagnostic]) {
        if self.again.is_none() && self.heard() {
            let mut seen = self.seen();
            for error in errors {
                self.tell(&mut seen, error, None, true);
            }
        }
    }

    /// A check that stopped early or needs the finished files must see the entire site.
    pub(crate) fn recheck(&self) -> (Vec<String>, bool, Accounted) {
        let mut seen = self.seen();
        let mut refused: Vec<_> = seen.refused.iter().collect();
        refused.sort_by_key(|(_, refusals)| std::cmp::Reverse(**refusals));
        let files: Vec<_> = refused.into_iter().map(|(file, _)| file.clone()).collect();
        let whole = seen.needs_site || files.is_empty() || files.len() >= self.projected();
        let passed = if whole {
            Accounted::default()
        } else {
            std::mem::take(&mut seen.passed)
        };
        (files, whole, passed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regressions_tests::fixture;

    #[test]
    fn a_rechecked_document_still_needs_a_published_image() {
        let (_dir, options) = fixture(
            r#"routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  state name = "red"
  view:
    main:
      if top(nav).name == "home":
        image(`assets/${name}.png`, alt="Computed")
      text top(nav).name
"#,
        );
        let check = |again| {
            let mut census = Census::default();
            census.check_only = true;
            census.unpublished = true;
            if again {
                census.findings = Arc::new(Findings::again(
                    vec!["index.html".into()],
                    false,
                    Accounted::default(),
                ));
            }
            let checked = crate::prepare_recorded(&options, &mut census);
            assert_eq!(census.findings.projected(), if again { 1 } else { 2 });
            checked
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|d| d.message)
                .collect::<Vec<_>>()
        };
        let full = check(false);
        assert!(
            full.iter().any(|d| d.contains("/assets/red.png")),
            "{full:?}"
        );
        assert_eq!(check(true), full);
    }

    /// Workers share the scripts that cannot be printed. Only the one that tried knows why.
    #[test]
    fn a_recheck_ends_at_a_script_that_another_worker_refused() {
        let (_dir, options) = fixture("component App:\n  view:\n    text \"x\"\n");
        let source = options.app.join("app.contract");
        let (raw, map) = contract::compile_path_mapped(&source).unwrap();
        let plan = Plan::new(&raw);
        let findings = Findings::again(Vec::new(), true, Accounted::default());
        let doc = ("/".into(), "index.html".into());
        let end = |census: &Census| findings.document(census, &plan, &map, &options.app, &doc);
        let mut census = Census::default();
        census.refused = 1;
        assert!(end(&census).is_ok());
        assert!(findings.ended());
        let why = Diagnostic::new(exact_diag::ids::CHECK_FINDING, "why");
        census.record_refusal("script", why);
        assert_eq!(end(&census).unwrap_err().message, "why");
    }

    #[test]
    fn a_recheck_keeps_both_classes_of_a_shared_binding() {
        let mut first = Census::default();
        first.record("shared".into(), "markup");
        let passed = Accounted::take(&mut first, &mut vec![true, false]);
        first.record("refused".into(), "script");
        let mut census = Census::default();
        census.record("shared".into(), "script");
        let findings = Findings::again(Vec::new(), false, passed);
        let mut sites = vec![false, true];
        findings.account(&mut census, &mut sites);
        assert_eq!(
            census.emitted["shared"].iter().collect::<Vec<_>>(),
            ["markup", "script"]
        );
        assert!(!census.emitted.contains_key("refused"));
        assert_eq!(sites, [true, true]);
    }

    #[test]
    fn selecting_one_data_page_leaves_other_route_guards_intact() {
        let raw = contract::compile(
            r#"source count() -> number:
  url "https://api.example/count"
routes nav:
  home "/" render=build
  shop "/shop" render=build
component App:
  resource total = count() as shape number else empty()
  view:
    main:
      if top(nav).name != "home":
        text `${total}`
"#,
        )
        .unwrap();
        let plan = Plan::new(&raw);
        let docs = [
            ("/".into(), "index.html".into()),
            ("/shop".into(), "shop/index.html".into()),
        ];
        let _ = crate::page_data::Selected::new(&plan, &docs[1..], docs.len());
        let views = crate::regions::route_views(&plan, &docs);
        assert_eq!(views[0].route_arm(0), Some(1));
        assert_eq!(views[1].route_arm(0), Some(0));
        assert_eq!(
            plan.facts.publication_work.copied_route_rows.get(),
            docs.len()
        );
    }

    #[test]
    fn two_errors_without_a_location_keep_their_count() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let mut findings = Findings::default();
        findings.listen = Some(Arc::new(move |_| {
            seen.fetch_add(1, Relaxed);
        }));
        let d = Diagnostic::new(exact_diag::ids::CHECK_FINDING, "same text");
        findings.failed(&d, &("/".into(), "index.html".into()));
        findings.complete(&[d.clone(), d]);
        assert_eq!(count.load(Relaxed), 2);
    }

    #[test]
    fn a_successful_retry_retires_the_notice() {
        let (_dir, options) = fixture(
            r#"component App:
  view:
    svg viewBox="0 0 24 24":
      if true:
        Dot()
component Dot:
  state inks = ["red", "blue"]
  view:
    circle r=3 fill=(first(inks) ?? "red")
"#,
        );
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = events.clone();
        let jobs = crate::CheckJobs {
            listen: Some(Arc::new(move |event| {
                heard.lock().unwrap().push(match event {
                    Provisional::Finding(_) => "finding",
                    Provisional::Again(_) => "again",
                    Provisional::Cleared => "cleared",
                });
            })),
            ..Default::default()
        };
        let mut session = contract::CompileSession::new();
        let errors =
            crate::check_session_with_jobs(&options.app.join("app.contract"), &mut session, &jobs);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(*events.lock().unwrap(), ["finding", "again", "cleared"]);
    }
}
