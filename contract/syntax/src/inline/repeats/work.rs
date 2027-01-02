//! Fills that ask, send, run a task or take a private ID.
//!
//! Each place has a request, a mutation, a task or an ID of its own. The checks read those of the
//! first place for all of them. A request or a task at the root runs while the conditions around
//! its place hold. A check follows the names that these read and which of them they compare, as a
//! comparison can test that an answer is current. It does not follow their value. The first place
//! is therefore enough if the conditions around the others read and compare the same and call
//! nothing. A finding at one of these declarations could be needed at each place, so its span
//! stands for itself ([`Shared`](crate::inline::Shared)) and the page is then expanded again with
//! these places apart.

use super::Drawn;
use crate::inline::{arms::Places, routes::collect_expr_idents, Ctx, Gate};
use crate::{BinOp, Expr, Span};
use std::collections::BTreeSet;

/// How many of each declaration an expansion has.
#[derive(Clone, Copy)]
pub(super) struct Lengths {
    owned: usize,
    mutations: usize,
    tasks: usize,
    framed: usize,
    actions: usize,
    held: usize,
}

/// What a draw declares for its place alone.
pub(in crate::inline) struct Work {
    /// The declarations, their inputs, the calls that declare them and the surrounding conditions.
    spans: BTreeSet<Span>,
    /// What the condition of each arm around the first place reads.
    conditions: Vec<Condition>,
    lifted: Vec<Lifted>,
}

/// The span of what a draw declares, and whether it runs while the conditions around hold.
pub(in crate::inline) type Lifted = (Span, bool);

/// What a condition reads, or `None` if a check can depend on more.
type Condition = Option<Reads>;

#[derive(Clone, Default)]
struct Reads {
    names: BTreeSet<String>,
    /// The names on the two sides of each comparison, in one order.
    compared: BTreeSet<[BTreeSet<String>; 2]>,
}

impl<'a> Ctx<'a> {
    /// Whether the places of a fill can share its work.
    pub(in crate::inline) fn shares_work(&self) -> bool {
        self.mode.places() == Places::Checked
            && !self.file.vnext().is_some_and(|v| v.expand_all_calls)
    }

    pub(super) fn lengths(&self) -> Lengths {
        Lengths {
            owned: self.owned.len(),
            mutations: self.extra_mutations.len(),
            tasks: self.extra_tasks.len(),
            framed: self.framed_tasks.len(),
            actions: self.extra_actions.len(),
            held: self.held_work.len(),
        }
    }

    /// The work that the draw which had `before` has added here.
    pub(super) fn work_since(&self, before: Lengths) -> Option<Box<Work>> {
        fn expressions(e: &Expr) -> impl Iterator<Item = Span> + '_ {
            e.walk().map(Expr::span)
        }
        let mut lifted = self.held_work[before.held..].to_vec();
        let mut others = Vec::new();
        for row in &self.owned[before.owned..] {
            let mut declared = self.extra_resources.iter().rev();
            let Some(r) = declared.find(|r| r.name == row.name) else {
                continue;
            };
            lifted.push((r.span, true));
            others.push(row.span);
            if let Some(pages) = &r.pages {
                others.push(pages.span);
                others.extend(expressions(&pages.next));
            }
            // A launch warning points into the declaration. A stale read can point into a prop.
            let component = &self.file.components[self.component_index[row.component.as_str()]];
            if let Some(written) = component.resources.iter().find(|d| d.span == r.span) {
                others.extend(written.args.iter().map(Expr::span));
            }
            others.extend(r.args.iter().chain(&r.gate).flat_map(expressions));
        }
        let mutations = &self.extra_mutations[before.mutations..];
        lifted.extend(mutations.iter().map(|m| (m.span, false)));
        for m in mutations {
            if let Some(owner) = m.keep.as_ref().and_then(|k| k.owner.as_ref()) {
                others.extend(expressions(owner));
            }
        }
        let tasks = &self.extra_tasks[before.tasks..];
        lifted.extend(tasks.iter().map(|t| (t.span, true)));
        let framed = &self.framed_tasks[before.framed..];
        lifted.extend(framed.iter().map(|t| (t.span, false)));
        if lifted.is_empty() {
            return None;
        }
        for task in tasks.iter().chain(framed) {
            others.extend(task.gate.iter().chain(&task.key).flat_map(expressions));
            others.extend(expressions(&task.timer.0));
            for (_, option, _) in &task.options {
                others.extend(expressions(option));
            }
        }
        if !mutations.is_empty() || !tasks.is_empty() || !framed.is_empty() {
            for (action, _) in &self.extra_actions[before.actions..] {
                others.extend(action.exprs().flat_map(expressions));
            }
        }
        let shown = self.gates.iter().filter_map(|gate| match gate {
            Gate::Shown(condition) => Some(condition.span()),
            _ => None,
        });
        others.extend(shown);
        let spans = lifted.iter().map(|&(span, _)| span);
        Some(Box::new(Work {
            spans: spans.chain(others).collect(),
            conditions: self.conditions().collect(),
            lifted,
        }))
    }

    fn conditions(&self) -> impl Iterator<Item = Condition> + use<'_, 'a> {
        self.gates.iter().map(|gate| match gate {
            Gate::Shown(condition) => self.plain(condition),
            // An optional match has no condition the root can use to mount the work.
            _ => None,
        })
    }

    /// What `condition` reads, if it calls nothing and the view binds none of these names.
    fn plain(&self, condition: &Expr) -> Condition {
        let calls = |e: &Expr| {
            matches!(
                e,
                Expr::Call(..) | Expr::EnumMatch { .. } | Expr::Match { .. } | Expr::Arrow { .. }
            )
        };
        if condition.walk().any(calls) {
            return None;
        }
        let names = |e: &Expr| {
            let mut names = BTreeSet::new();
            collect_expr_idents(e, &mut BTreeSet::new(), &mut names);
            names
        };
        let compared = condition.walk().filter_map(|e| match e {
            Expr::Binary(BinOp::Eq | BinOp::Ne, a, b, _) => {
                let mut sides = [names(a), names(b)];
                sides.sort();
                Some(sides)
            }
            _ => None,
        });
        let reads = Reads {
            names: names(condition),
            compared: compared.collect(),
        };
        let bound = reads.names.iter().any(|name| self.binders.contains(name));
        (!bound).then_some(reads)
    }

    /// Whether the checks find the same work here, below the `common` enclosing arms.
    pub(super) fn works_alike(&self, drawn: &Drawn, common: usize) -> bool {
        let Some(work) = &drawn.work else {
            return true;
        };
        let apart = self.file.vnext().map(|v| &v.calls_apart_at);
        if apart.is_some_and(|at| work.spans.iter().any(|span| at.contains(span))) {
            return false;
        }
        if work.lifted.iter().all(|&(_, gated)| !gated) {
            return true;
        }
        let reads = |conditions: &mut dyn Iterator<Item = Condition>| -> Condition {
            conditions
                .skip(common)
                .try_fold(Reads::default(), |mut all, reads| {
                    let reads = reads?;
                    all.names.extend(reads.names);
                    all.compared.extend(reads.compared);
                    Some(all)
                })
        };
        let first = reads(&mut work.conditions.iter().cloned());
        let here = reads(&mut self.conditions());
        matches!((first, here), (Some(first), Some(here))
            if first.names == here.names && first.compared.is_subset(&here.compared))
    }

    /// Note that this place holds the work of `drawn`.
    pub(super) fn hold_work(&mut self, drawn: &Drawn) {
        let Some(work) = &drawn.work else {
            return;
        };
        self.held_work.extend(&work.lifted);
        for &span in &work.spans {
            self.shared.spans.entry(span).or_default().insert(span);
        }
    }
}
