//! What an expansion reports of itself while it runs ([`crate::progress`]).

use super::Ctx;
use crate::budget::{Budget, Counts};
use crate::progress::{asked, record, FIRST_COUNT, NAMED};
use std::cmp::Reverse;
use std::collections::BTreeMap;

impl Ctx<'_> {
    /// Schedule the next sample or progress record at the first count due.
    pub(super) fn begin_counts(&mut self) {
        if let Some(budget) = self.file.budget() {
            self.count_at = budget.next(0);
            if budget.sample("expand", self.instances[0].call) {
                self.count_at = 0;
            }
        }
        if asked() {
            self.progress_at = FIRST_COUNT;
            self.count_at = self.count_at.min(FIRST_COUNT);
            let retained = self.compiled.map_or(0, |names| names.len());
            let body = usize::from(!self.app_root);
            let counts = [("shared_body", body), ("retained", retained)];
            record("expand", &self.path[0], &counts, "");
        }
    }

    /// Report how large the finished expansion is.
    pub(super) fn end_counts(&self) {
        if let Some(budget) = self.file.budget().filter(|b| b.tracks_memory()) {
            let over = budget.check("expand", self.instances[0].call, self.sites, || {
                Some(self.components())
            });
            if self.app_root && !over {
                budget.components(self.components());
            }
        }
        if self.progress_at != usize::MAX {
            self.write_counts("expanded");
        }
    }

    /// Report the size so far and what repeats the most. The doubled interval keeps the
    /// passes over the instances proportional to the expansion.
    #[cold]
    #[inline(never)]
    pub(super) fn count(&mut self, span: crate::Span) -> bool {
        if self.sites >= self.progress_at {
            self.progress_at = self.sites.saturating_mul(2);
            self.write_counts("expanding");
        }
        self.count_at = self.progress_at;
        if let Some(budget) = self.file.budget() {
            self.count_at = self.count_at.min(budget.next(self.sites));
            if budget.check("expand", span, self.sites, || Some(self.components())) {
                self.count_at = 0;
                return true;
            }
        }
        false
    }

    fn uses(&self) -> (BTreeMap<&str, usize>, usize) {
        let mut uses = BTreeMap::<&str, usize>::new();
        let mut places = 0;
        for (at, instance) in self.instances.iter().enumerate() {
            let times = self.times.get(at).copied().unwrap_or(1);
            places += times;
            if at > 0 {
                *uses.entry(&instance.component).or_default() += times;
            }
        }
        (uses, places)
    }

    fn components(&self) -> Counts {
        let (uses, _) = self.uses();
        Budget::top(uses.into_iter().map(|(name, n)| {
            let declared = self
                .component_index
                .get(name)
                .map_or(name, |&i| self.file.components[i].declared_name());
            (declared.to_owned(), n)
        }))
    }

    fn write_counts(&self, event: &str) {
        let (uses, places) = self.uses();
        let components = most(uses, |name| format!("\"name\":\"{name}\",\"instances\""));
        let copied = self.copies.copied().map(|(at, copies)| {
            let place = (at.source_id, at.line, at.col);
            (place, copies)
        });
        let fills = most(copied, |(source, line, col)| {
            format!("\"source_id\":{source},\"line\":{line},\"col\":{col},\"copies\"")
        });
        let held = self.sites - self.repeated;
        let counts = [("sites", self.sites), ("held", held), ("instances", places)];
        let rest = format!(",\"components\":[{components}],\"fills\":[{fills}]");
        record(event, &self.path[0], &counts, &rest);
    }
}

/// The entries with the highest counts as JSON objects, each ending in its count.
fn most<K: Ord>(counts: impl IntoIterator<Item = (K, usize)>, key: impl Fn(K) -> String) -> String {
    let mut counts: Vec<_> = counts.into_iter().map(|(k, n)| (Reverse(n), k)).collect();
    counts.sort_unstable();
    counts.truncate(NAMED);
    let object = |(Reverse(n), k)| format!("{{{}:{n}}}", key(k));
    counts.into_iter().map(object).collect::<Vec<_>>().join(",")
}
