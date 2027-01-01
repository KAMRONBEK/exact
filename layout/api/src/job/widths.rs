//! The content widths that the fast path finds: a run's memos of them, and what an edit records.
use super::*;

/// The content widths found by a run, and whether only the max-content width counts, or `None`
/// where the fast path has no max-content width. Those of earlier runs no longer count, and leave
/// their room to the next.
#[derive(Default)]
pub struct WidthMemos {
    pub(crate) pages: Pages<(u32, Option<(bool, MinMaxSizes)>)>,
    pub(super) run: u32,
}
impl WidthMemos {
    /// The most memos that keep their room.
    const KEPT: usize = 1024;

    pub fn get(&self, node: &NodeKey) -> Option<(bool, MinMaxSizes)> {
        let &(run, found) = self.pages.get(node)?;
        found.filter(|_| run == self.run)
    }
    /// Whether this run, or the edit it lays out, found no widths for `node`.
    pub(super) fn refused(&self, node: NodeKey) -> bool {
        let found = self.pages.get(&node);
        found.is_some_and(|&(run, found)| found.is_none() && (run == self.run || run == !self.run))
    }
    pub fn insert(&mut self, node: NodeKey, max_only: bool, sizes: MinMaxSizes) {
        self.pages.insert(node, (self.run, Some((max_only, sizes))));
    }
    pub(crate) fn remove(&mut self, node: &NodeKey) {
        self.pages.remove(node);
    }
    /// Drops the widths that a turn that only changes `root` can change: its own, and if it has
    /// another style, which can give its items a height, those of the items with a ratio in them.
    pub(crate) fn forget_root(&mut self, tree: &SimpleTree, root: NodeKey) {
        self.remove(&root);
        if tree.style_epoch(root) != tree.turn() {
            return;
        }
        for item in tree.children(root) {
            if tree.hints(*item).intrinsic_depends_on_block != 0 {
                self.remove(item);
            }
        }
    }
    /// Keeps what is known of a box around an edited leaf only for `before_edit`.
    pub(crate) fn set_aside(&mut self, node: NodeKey) {
        match self.pages.get_mut(&node) {
            Some(memo) if memo.0 == self.run && memo.1.is_some() => memo.0 = !self.run,
            Some(_) => self.remove(&node),
            None => {}
        }
    }
    pub(crate) fn hold_again(&mut self, node: &NodeKey) {
        if let Some(memo) = (self.pages.get_mut(node)).filter(|memo| memo.0 == !self.run) {
            memo.0 = self.run;
        }
    }
    pub(crate) fn before_edit(&self, node: &NodeKey) -> Option<(bool, MinMaxSizes)> {
        let &(run, found) = self.pages.get(node)?;
        found.filter(|_| run == !self.run)
    }
    /// Starts another run.
    pub(crate) fn forget(&mut self, arena: &FragmentArena) {
        self.run = self.run.wrapping_add(1);
        if self.run == 0 || self.pages.len() > Self::KEPT {
            self.retire(arena);
        }
    }
    pub(crate) fn retire(&mut self, arena: &FragmentArena) {
        core::mem::take(&mut self.pages).retire(arena);
    }
}

impl ColdContext<'_> {
    /// The content widths of `child` that `find` gives, which an edit keeps for the next. They
    /// must depend on nothing but the box and what it holds. As from `try_widths`, a minimum not
    /// over `enough` may be too large, and `widest` leaves it out.
    #[inline]
    pub fn kept_widths(
        &mut self,
        child: NodeKey,
        enough: LayoutUnit,
        widest: bool,
        find: impl FnOnce(&mut Self) -> Option<MinMaxSizes>,
    ) -> Option<MinMaxSizes> {
        // The solver of `child` keeps its widths here too, with the minimum of what it holds.
        let given = |sizes: MinMaxSizes| match widest {
            true => MinMaxSizes::fixed(sizes.max_content),
            false => sizes,
        };
        let found = self.intrinsic_memos.get(&child);
        if let Some((_, sizes)) = found.filter(|m| widest || !m.0 || m.1.min_content <= enough) {
            return Some(given(sizes));
        }
        let sizes = given(find(self)?);
        let max_only = widest || sizes.min_content <= enough;
        self.intrinsic_memos.insert(child, max_only, sizes);
        Some(sizes)
    }
}

impl<T: LayoutTree> Asking<'_, T> {
    /// Whether the fast path gives the widths of `node` without records of the boxes inside, so
    /// that an edit of one of those asks `node` again. Asked alone, for such an edit, it does so
    /// until an edit leaves the widths as they were.
    pub(super) fn answers_unrecorded(&self, work: &Work, node: NodeKey) -> bool {
        let obs = self.state.caches.observation(&node);
        if (work.stack.last()).is_some_and(|asker| asker.node == node) {
            return obs.is_some_and(|obs| !obs.own_widths());
        }
        !work.stack.is_empty() || obs.is_some_and(|obs| obs.unrecorded_widths())
    }

    /// Notes whether `node` read its own widths `unrecorded`, for a layout whose record does not
    /// hold that question. Returns whether there is a record to note it in.
    pub(crate) fn note_own_widths(&mut self, node: NodeKey, unrecorded: bool) -> bool {
        let Some(obs) = self.state.caches.observation(&node) else {
            return false;
        };
        if obs.own_widths() != unrecorded {
            self.state.save_observed_for_txn(node);
            let obs = self.state.caches.observation_mut(&node);
            obs.expect("read above").set_own_widths(unrecorded);
        }
        true
    }

    /// The widths of `node` came without records of the boxes inside.
    pub(crate) fn note_unrecorded_widths(&mut self, node: NodeKey) {
        if let Some(obs) = self.state.caches.observation_mut(&node) {
            obs.set_unrecorded_widths();
        }
    }
}

impl LayoutJob {
    /// The widths of `node` from the fast path alone, which records nothing. With `keep`, they
    /// are its memo.
    pub(crate) fn widths_alone(
        &mut self,
        node: NodeKey,
        solver: Solver,
        mut input: IntrinsicInput,
        keep: bool,
    ) -> Option<MinMaxSizes> {
        #[cfg(debug_assertions)]
        {
            self.state.widths_asked_alone += 1;
        }
        input.epoch = self.tree.epoch(node);
        let turn = self.tree.turn();
        let mut work = self.state.work();
        work.keeps_widths = keep;
        work.record_observations = true;
        let kept = work.memos_of == (turn, input.env);
        work.keep_memos(&self.state.arena, kept, (turn, input.env));
        let kind = QuestionKind::Intrinsic(input);
        let q = Question { solver, node, kind };
        let mut budget = Budget::new(u32::MAX);
        let input = CacheInput::Intrinsic(input);
        let answer = (self.asking()).try_ask_inline(&mut work, &q, input, &mut budget);
        let sizes = match answer {
            Some(Ok(FrameAnswer::Intrinsic(sizes))) => Some(sizes),
            _ => None,
        };
        work.keeps_widths = false;
        if let Some(sizes) = sizes.filter(|_| keep) {
            work.intrinsic_memos.insert(node, false, sizes);
        }
        self.state.txn.spent_alone += budget.spent;
        self.state.recycle_work(work);
        sizes
    }

    /// The widths of a text that breaks its own lines, which its cache keeps.
    pub(crate) fn widths_of_lines(
        &mut self,
        node: NodeKey,
        solver: Solver,
        mut input: IntrinsicInput,
    ) -> Option<MinMaxSizes> {
        input.epoch = self.tree.epoch(node);
        let mut work = self.state.work();
        work.record_observations = true;
        let kind = QuestionKind::Intrinsic(input);
        let q = Question { solver, node, kind };
        let mut budget = Budget::new(u32::MAX);
        let answer = (self.asking()).text_widths(&mut work, q, &mut budget);
        self.state.txn.spent_alone += budget.spent;
        self.state.recycle_work(work);
        match answer {
            Some(FrameAnswer::Intrinsic(sizes)) => Some(sizes),
            _ => None,
        }
    }
}
