//! What an expansion reports of itself while it runs ([`crate::progress`]).

use super::{Ctx, Expanded};
use crate::ast::Component;
use crate::budget::{Budget, Counts, Passed, MAX_EXPRESSIONS};
use crate::progress::{asked, record, FIRST_COUNT, NAMED};
use crate::{Args, Expr, Node, Span};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The fewest expressions of a value that a refusal for another limit names.
const NAMED_VALUE: u64 = 4_096;

/// The smallest size that is worth keeping for the next value that holds the same list.
const KEPT: u64 = 256;

/// Sizes of values that hold each other. A large list that several of them share is counted once
/// and its size added at each place.
#[derive(Default)]
pub(super) struct Sizes(HashMap<*const Expr, (Args, u64)>);

impl Sizes {
    /// The size of `e`. `read` gets each part that is counted, with its size.
    fn of(&mut self, e: &Expr, read: &mut impl FnMut(&Expr, u64)) -> u64 {
        let parts = match shared_list(e) {
            Some((base, list)) => {
                let base = self.sum(base, read);
                let size = match self.0.get(&list.as_ptr()) {
                    Some(&(_, size)) => size,
                    None => {
                        let size = self.sum(&**list, read);
                        if size >= KEPT {
                            // The list stays, so that no other can have its address.
                            self.0.insert(list.as_ptr(), (list.clone(), size));
                        }
                        size
                    }
                };
                base.saturating_add(size)
            }
            None => self.sum(e.operands(), read),
        };
        let size = parts.saturating_add(1);
        read(e, size);
        size
    }

    fn sum<'e>(
        &mut self,
        parts: impl IntoIterator<Item = &'e Expr>,
        read: &mut impl FnMut(&Expr, u64),
    ) -> u64 {
        (parts.into_iter()).fold(0, |sum, e| sum.saturating_add(self.of(e, read)))
    }
}

/// The operands of `e` that its copies share in a list, after the base of an update.
fn shared_list(e: &Expr) -> Option<(Option<&Expr>, &Args)> {
    match e {
        Expr::Call(_, list, _) | Expr::List(list, _) | Expr::EnumVariant { args: list, .. } => {
            Some((None, list))
        }
        Expr::RecordUpdate { base, fields, .. } => Some((Some(base), fields)),
        _ => None,
    }
}

impl Expanded {
    /// The size of the root for a record of [`crate::progress`].
    pub fn counts(&self) -> [(&'static str, usize); 3] {
        [
            ("nodes", Node::walk_once(&self.root.view).count()),
            ("instances", self.instances.len()),
            ("resources", self.root.resources.len()),
        ]
    }
}

/// One count for the whole branch, even when every fill has a different span.
pub(super) type Branches = BTreeMap<(usize, Span), Branch>;

#[derive(Default)]
pub(super) struct Branch {
    callers: usize,
    settled: usize,
    kept: usize,
}

impl Ctx<'_> {
    pub(super) fn count_branch(
        &mut self,
        index: usize,
        span: Span,
        arms: [&[Node]; 2],
        settled: bool,
        picked: bool,
    ) {
        let draws = |arm: &[Node]| {
            Node::walk(arm)
                .filter(|n| matches!(n, Node::Children { .. }))
                .take(2)
                .count()
                == 1
        };
        if !arms.into_iter().all(draws) {
            return;
        }
        self.add_branch(
            (index, span),
            &Branch {
                callers: 1,
                settled: usize::from(settled),
                kept: usize::from(!(picked || settled && self.mode.prunes())),
            },
        );
    }

    /// A repeated draw skips its inner calls. Keep their counts with the draw
    /// so that each place adds them, including inside another repeated draw.
    pub(super) fn add_branch(&mut self, key: (usize, Span), more: &Branch) {
        let add = |branches: &mut Branches| {
            let branch = branches.entry(key).or_default();
            branch.callers += more.callers;
            branch.settled += more.settled;
            branch.kept += more.kept;
        };
        add(&mut self.branches);
        for draw in &mut self.drawing {
            add(draw.branches.get_or_insert_default());
        }
    }

    fn write_branches(&self) -> String {
        let counts = self
            .branches
            .iter()
            .filter(|(_, b)| b.kept > 0)
            .map(|(&key, b)| (key, b.kept));
        most(counts, |(index, span)| {
            let name = self.file.components[index].declared_name();
            let branch = &self.branches[&(index, span)];
            let hint = "If callers know the choice, two components can each expand children once.";
            format!(
                r#""name":"{name}","source_id":{},"line":{},"col":{},"callers":{},"settled":{},"hint":"{hint}","kept""#,
                span.source_id, span.line, span.col, branch.callers, branch.settled
            )
        })
    }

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
            let over = budget.check(
                "expand",
                self.instances[0].call,
                self.sites,
                || Some(self.components()),
                || self.largest_chain(),
            );
            if self.app_root && !over {
                budget.components(self.components());
                budget.values(self.largest_chain());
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
            if budget.check(
                "expand",
                span,
                self.sites,
                || Some(self.components()),
                || self.largest_chain(),
            ) {
                self.count_at = 0;
                return true;
            }
        }
        false
    }

    /// Refuse the call at `span` if an input of `c` holds more expressions than one value can,
    /// before anything reads it.
    pub(super) fn refuse_large_input(
        &mut self,
        c: &Component,
        values: &BTreeMap<String, Expr>,
        span: Span,
    ) -> bool {
        let Some(budget) = self.file.monitor() else {
            return false;
        };
        let mut inputs = c.props.iter().chain(&c.injects);
        let sizes = &mut self.sizes;
        let large =
            inputs.find(|p| sizes.of(&values[&p.name], &mut |_, _| ()) > MAX_EXPRESSIONS as u64);
        let Some(input) = large else {
            return false;
        };
        let last = (c.declared_name(), input.name.as_str(), &values[&input.name]);
        budget.refuse_value(span, self.chain(Some(last)));
        self.count_at = 0;
        true
    }

    /// The chain of a large value, or nothing if every value is small.
    fn largest_chain(&self) -> Vec<Passed> {
        let chain = self.chain(None);
        let large = chain.last().is_some_and(|v| v.expressions >= NAMED_VALUE);
        if large {
            chain
        } else {
            Vec::new()
        }
    }

    /// `last`, or the largest value that a component received so far, after the values that it was
    /// built from. A value keeps the place where it is built in every larger one.
    fn chain(&self, last: Option<(&str, &str, &Expr)>) -> Vec<Passed> {
        let received = self.thunks.iter().filter_map(|thunk| {
            let (input, _) = thunk.name.strip_prefix("@argument:")?.rsplit_once('#')?;
            let name = self.instances[thunk.instance as usize].component.as_str();
            Some((self.declared(name), input, &thunk.expr))
        });
        let mut sizes = Sizes::default();
        let mut values: Vec<_> = (received.chain(last))
            .map(|(component, input, value)| {
                let passed = Passed {
                    component: component.to_owned(),
                    input: input.to_owned(),
                    span: value.span(),
                    expressions: sizes.of(value, &mut |_, _| ()),
                };
                (passed, value)
            })
            .collect();
        values.sort_by_key(|(value, _)| value.expressions);
        let Some((_, largest)) = values.last() else {
            return Vec::new();
        };
        let mut parts = HashSet::new();
        Sizes::default().of(largest, &mut |part, size| {
            parts.insert((part.span(), size));
        });
        // The same place builds values of other sizes where its component is used again. A
        // component that only passes a value on receives it a second time.
        values.retain(|(value, _)| parts.remove(&(value.span, value.expressions)));
        values.into_iter().map(|(value, _)| value).collect()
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
        Budget::top((uses.into_iter()).map(|(name, n)| (self.declared(name).to_owned(), n)))
    }

    fn declared<'s>(&'s self, name: &'s str) -> &'s str {
        let index = self.component_index.get(name);
        index.map_or(name, |&i| self.file.components[i].declared_name())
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
        let branches = self.write_branches();
        let rest =
            format!(",\"components\":[{components}],\"fills\":[{fills}],\"branches\":[{branches}]");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_that_copies_share_is_read_once() {
        let at = Span::default();
        let mut value = Expr::Ident("r".into(), at);
        for _ in 0..20 {
            value = Expr::RecordUpdate {
                base: Box::new(Expr::Ident("blank".into(), at)),
                fields: vec![value.clone(), value].into(),
                span: at,
            };
        }
        let mut sizes = Sizes::default();
        let mut read = 0;
        assert_eq!(sizes.of(&value, &mut |_, _| read += 1), 3 * (1 << 20) - 2);
        // Lists below the smallest size that is kept are read again.
        assert!(read < 1_000, "{read}");
        // The next component that receives the value reads its top only.
        read = 0;
        sizes.of(&value, &mut |_, _| read += 1);
        assert_eq!(read, 2);
    }

    /// `Wrap` provides a value built at one place, first from a small record and then from a large
    /// one. Two fields read the record under a condition, so each component doubles it.
    #[test]
    fn a_refusal_ends_in_the_value_over_the_limit_and_stops_the_expansion() {
        let pair =
            |r: &str| format!("R(a=(on ? {r}.a + {r}.b : \"\"), b=(on ? {r}.b + {r}.a : \"-\"))");
        let mut source = String::from(
            "type R = { a: string, b: string }\ncomponent App:\n  state s = \"first\"\n  state on = false\n  view:\n    Stage0(r0=R(a=s, b=s), on=on)\ncomponent Stage0(r0: R, on: bool):\n",
        );
        for stage in 0..16 {
            let next = stage + 1;
            let value = pair(&format!("r{stage}"));
            source += &format!("  provide:\n    r{next} = {value}\n    on\n  view:\n    Stage{next}()\ncomponent Stage{next}:\n  inject:\n    r{next}: R\n    on: bool\n");
        }
        source += "  view:\n    column:\n      Wrap(r=R(a=\"x\", b=\"y\"), on=on)\n";
        source += &"      Wrap(r=r16, on=on)\n".repeat(50);
        source += &format!("component Wrap(r: R, on: bool):\n  provide:\n    z = {}\n    on\n  view:\n    Last()\ncomponent Last:\n  inject:\n    z: R\n    on: bool\n  provide:\n    end = {}\n  view:\n    Leaf()\ncomponent Leaf:\n  inject:\n    end: R\n  view:\n    text end.a\n", pair("r"), pair("z"));
        let mut file = crate::parse(&source).unwrap();
        Budget::attach(&mut file, None, None, |_| None);
        let (expanded, _) = crate::inline::expand_checked(&file, false);
        let excess = file.excess().expect("must refuse");
        let last = excess.values.last().unwrap();
        assert_eq!((&*last.component, &*last.input), ("Leaf", "end"));
        assert_eq!(excess.observed, last.expressions);
        assert!(excess.observed > excess.limit, "{excess:?}");
        // The record of each stage, then `r16` as `z` and `end`, none of them from the small call.
        assert_eq!(excess.values.len(), 19);
        let sizes = excess.values.windows(2);
        assert!(sizes
            .clone()
            .all(|v| v[1].expressions > 2 * v[0].expressions));
        // The app, 17 stages, the small call with its two readers, and the first large one.
        assert!(
            expanded.instances.len() <= 24,
            "{}",
            expanded.instances.len()
        );
    }
}
