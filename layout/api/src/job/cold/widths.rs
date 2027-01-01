//! Content widths that the fast path does not find itself.
use super::*;

impl ColdContext<'_> {
    /// Whether an edit asks for widths alone, and gets those of texts that break their own lines.
    #[inline]
    pub fn asks_texts(&self) -> bool {
        self.text_widths.is_some()
    }

    /// Whether an earlier question found that the fast path has no max-content width for `node`.
    /// Where the general solver can answer for a box in it, it is asked again; by a run that records
    /// only on a page that breaks its own lines. A resize that finds the refusal of an earlier turn
    /// notes the container as if it had asked itself.
    pub fn width_refused(&mut self, tree: &dyn LayoutTree, node: NodeKey) -> bool {
        let memos = &self.intrinsic_memos;
        let holds = |run| run == memos.run || run == !memos.run && self.edits();
        let found = memos.pages.get(&node);
        let asks = self.general.is_some() && (!self.recording || self.registry.beside_fast_paths)
            || self.asks_texts();
        let refused = !asks && found.is_some_and(|f| holds(f.0) && f.1.is_none());
        if refused {
            if let Some(container) = tree.parent(node) {
                self.note_misfit(container);
            }
        }
        refused
    }

    /// Keeps that the fast path has none, unless a budget that ends may have been the reason.
    /// The container of `node` needs it. `asked` is whether `node` was asked for both its widths,
    /// of which a container can need one.
    pub fn refuse_width(
        &mut self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        asked: bool,
        budget: &Budget,
    ) {
        if budget.remaining >= UNBOUNDED {
            // The pass that settles a root cannot ask the general solver, and its resizes can.
            let settles = self.state.deferred.settling.is_some();
            let of_edit = self.edits() && (asked || settles);
            let memos = &mut *self.intrinsic_memos;
            // The complement of a run holds for its edit, not for the resizes that keep its widths.
            let run = if of_edit { !memos.run } else { memos.run };
            memos.pages.insert(node, (run, None));
            if let Some(container) = tree.parent(node) {
                self.note_misfit(container);
            }
        }
    }

    /// Takes the width that is `enough` for the question that a solver begins to answer.
    pub fn take_enough(&mut self, input: &IntrinsicInput) -> LayoutUnit {
        let enough = core::mem::replace(&mut self.enough, LayoutUnit::MIN);
        // A text that breaks its own lines finds both its widths at once. The pass that settles a
        // root keeps the exact ones, by which an edit knows that a box is as wide as before.
        let exact = self.registry.beside_fast_paths && self.state.deferred.settling.is_some();
        let enough = if exact { LayoutUnit::MIN } else { enough };
        if input.max_content_only {
            LayoutUnit::MAX
        } else {
            enough
        }
    }

    /// The general solver's widths for a box whose own solver declines them. They depend on no
    /// width around the box but the basis of `input`, so one that is not yet given does not
    /// matter.
    #[cold]
    #[inline(never)]
    pub(super) fn general_widths(
        &mut self,
        ctx: &StepContext<'_>,
        solver: Solver,
        input: IntrinsicInput,
        budget: &mut Budget,
    ) -> Option<MinMaxSizes> {
        let (tree, node) = (ctx.tree, ctx.node);
        let text = || !tree.text(node).is_empty() && tree.children(node).is_empty();
        let general = match self.general {
            Some(general) => general,
            None => self.text_widths.filter(|_| text())?,
        };
        let kind = QuestionKind::Intrinsic(input);
        let q = Question { solver, node, kind };
        match self.answer_generally(general, q, self.depth(), budget)? {
            FrameAnswer::Intrinsic(sizes) => Some(sizes),
            FrameAnswer::Layout(_) => None,
        }
    }
}

impl<T: LayoutTree> Asking<'_, T> {
    /// The widths of a text that breaks its own lines, for a box that an edit asks for its widths
    /// alone. The text is asked as if on its own too: only its cache keeps the answer.
    pub(crate) fn text_widths(
        &mut self,
        work: &mut Work,
        q: Question,
        budget: &mut Budget,
    ) -> Option<FrameAnswer> {
        self.state.txn.note_cached(q.node);
        let last_run = self.state.last_root_run_serial;
        let stack = core::mem::take(&mut work.stack);
        let answer = self.answer_whole(work, q, budget);
        work.stack = stack;
        self.state.last_root_run_serial = last_run;
        answer
    }
}
