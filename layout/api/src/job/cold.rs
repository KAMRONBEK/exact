//! Session-scoped cold inline dispatch across registered solvers.
mod observations;
mod widths;

use super::declined::Declined;
use super::registry::probe_builtin;
use super::widths::WidthMemos;
use super::*;
use crate::incremental::{within, Reads};
use crate::natural::{
    keep_that_none_changes, keeps_content_width, may_change_at_content_height, Asked,
};
use core::cell::Cell;
use core::num::NonZeroU64;

impl LayoutCheckpoints {
    pub(crate) fn unbounded(&self) -> bool {
        self.0.get().remaining >= UNBOUNDED
    }

    /// One poll with the whole budget, so that the fast paths answer.
    pub(crate) fn poll_whole<F: core::future::Future + ?Sized>(
        &self,
        task: core::pin::Pin<&mut F>,
        budget: &mut Budget,
    ) -> core::task::Poll<F::Output> {
        self.0.set(*budget);
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        let answer = task.poll(&mut cx);
        *budget = self.0.get();
        answer
    }

    /// Drive a checkpointed operation synchronously to completion without per-unit
    /// yields, spending up to `budget.remaining` in one pass. Callers that need
    /// bounded-turn preemption must use [`Self::poll`].
    pub fn run_to_completion<F: core::future::Future + ?Sized>(
        &self,
        mut task: core::pin::Pin<&mut F>,
        budget: &mut Budget,
    ) -> F::Output {
        self.0.set(*budget);
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        loop {
            match task.as_mut().poll(&mut cx) {
                core::task::Poll::Ready(out) => {
                    *budget = self.0.get();
                    return out;
                }
                core::task::Poll::Pending => {
                    let cur = self.0.get();
                    assert!(cur.remaining > 0, "checkpointed operation exhausted budget");
                }
            }
        }
    }
}

impl SolverRegistry {
    /// Supply a configured factory that is inactive whenever `active()` returns `false`,
    /// preserving built-in pooling and cold-inline fast paths while no overrides exist.
    pub fn with_guarded_configured_factory(
        mut self,
        active: impl Fn() -> bool + 'static,
        factory: impl Fn(&Question) -> Option<Result<Box<dyn SolverFrame>, LayoutRefusal>> + 'static,
    ) -> Self {
        self.configured = Some(Box::new(factory));
        self.configured_active = Some(Box::new(active));
        self
    }
}

/// How a parent read the height of a child's content beside its layout.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentHeight {
    /// Not at all.
    #[default]
    Unread,
    /// It measured the child with an unconstrained block axis, for a child without its own size.
    /// The recorded layout also answers that for a leaf that a host measures. For a box with
    /// children the pass notes the layout that does (`ColdContext::note_measured`), and a text in
    /// lines has it in its cache.
    Asked,
    /// As `Asked`, and the pass kept another layout of a box without children for that answer
    /// (`ColdContext::keep_layout`).
    Kept,
    /// As `Asked`, but it added up the recorded layout of a box with children. Where the pass has
    /// no other layout for the answer, only this height is missing from the box's record.
    Shown,
}

/// One child answer observed by a parent during a synchronous cold-inline run under `TX`.
/// Holds no arena refcounts during the run.
#[derive(Clone, Copy)]
pub struct ColdObs {
    pub parent: NodeKey,
    pub parent_solver: Solver,
    pub parent_run: u64,
    pub child: NodeKey,
    pub child_solver: Solver,
    /// `Some(serial)` when `child` was solved fresh inside this cold-inline pass (store
    /// in `NodeCache` and assign `obs.run_serial`); `None` when reused verbatim from `prev`/cache.
    pub child_run: Option<NonZeroU64>,
    /// Its space is the question.
    pub fragment: FragmentId,
    /// True if the parent depended on child content beyond that question.
    pub ineligible: bool,
    /// How the parent read the height of the child's content.
    pub content_height: ContentHeight,
    /// Whether the parent measured the content before it had a height, so that a percentage of
    /// that height counted as `auto`.
    pub content_before_height: bool,
    /// Intrinsic widths used to size the child along the main axis of a row
    /// or the cross axis of a column.
    pub intrinsic_sizes: Option<MinMaxSizes>,
    /// The parent read only the max-content width, and `intrinsic_sizes` holds the
    /// lower bound for min-content that a max-content-only question answers.
    pub max_content_only: bool,
    /// The parent read only that the widths allow the one it gave the child: `intrinsic_sizes`
    /// has the most the minimum and the least the maximum can be for that. For an `ineligible`
    /// record of a flex container, see `left_to_edit`.
    pub allows: bool,
    /// Set for a record that holds its fragment while a resize waits to be recorded.
    pub held: bool,
}

impl ColdObs {
    /// Whether the layout is all that the parent read, and the record holds it.
    /// Relies on what the fast paths take: only boxes of the tree, so no anonymous text, and none whose
    /// style alone makes its record ineligible.
    pub(crate) fn reads_only_layout(&self) -> bool {
        !self.ineligible
            && self.content_height == ContentHeight::Unread
            && self.intrinsic_sizes.is_none()
    }
    /// Whether the record lacks something only because a resize left that to the run of an edit.
    pub(crate) fn left_to_edit(&self) -> bool {
        self.ineligible && self.allows && self.parent_solver == Solver::Flex
    }

    /// Takes the record, and leaves one in its place that names no run and holds nothing.
    pub(crate) fn take_written(&mut self) -> Self {
        let rec = *self;
        (self.parent_run, self.child_run, self.held) = (0, None, false);
        rec
    }
    pub(crate) fn is_written(&self) -> bool {
        self.parent_run == 0
    }
}

/// A layout whose children a later run can take, and its run. A scroll container has the
/// extent and the baselines of its rows too.
type ColdBookmark = (
    NodeKey,
    FragmentId,
    u64,
    Option<Box<(ScrollContent, Baselines)>>,
);

#[derive(Default)]
pub(crate) struct ColdObsSink {
    pub(crate) records: Vec<ColdObs>,
    pub(crate) bookmarks: Vec<ColdBookmark>,
    /// The layouts this pass put into the caches. What they rest on is in `records`.
    pub(crate) kept: Vec<(NodeKey, FragmentId)>,
    /// The layouts that measured a box which the same pass then laid out again, with their runs.
    pub(crate) measured: Vec<MeasuredBy>,
    /// Whether the pass records the content height of a box that it laid out.
    pub(crate) any_measured: bool,
    /// Whether the pass left a box to the general solver, which recorded at once.
    pub(crate) hands_over: bool,
    /// Whether the pass had records when it last did.
    pub(crate) handed_after: bool,
    pub(crate) pass_serial: u64,
    pub(crate) last_serial: u64,
    pub(crate) drained_questions: u32,
    #[cfg(debug_assertions)]
    pub(crate) drained_leaf_questions: u32,
    /// The runs that ended, by which a pass checks its records.
    #[cfg(debug_assertions)]
    pub(super) ended: Vec<u64>,
}

impl ColdObsSink {
    #[inline]
    pub(crate) fn reset(&mut self, pass_serial: u64) {
        self.records.clear();
        self.bookmarks.clear();
        debug_assert!(self.kept.is_empty(), "the layouts of a run that waits");
        self.measured.clear();
        self.any_measured = false;
        self.hands_over = false;
        self.pass_serial = pass_serial;
        self.last_serial = 0;
        // The check accepts earlier runs by serial. This pass can reuse later numbers.
        #[cfg(debug_assertions)]
        self.ended.clear();
    }

    #[inline]
    pub(crate) fn recycle(&mut self) {
        self.records.clear();
        if self.records.capacity() > 64 {
            self.records = Vec::new();
        }
        self.bookmarks.clear();
        self.kept.clear();
        if self.bookmarks.capacity() > 32 {
            self.bookmarks = Vec::new();
        }
        self.measured.clear();
        if self.measured.capacity() > 32 {
            self.measured = Vec::new();
        }
        self.last_serial = 0;
    }

    /// Gives back the room of a sink that holds nothing.
    pub(crate) fn release(&mut self) {
        debug_assert!(self.records.is_empty() && self.kept.is_empty());
        self.records = Vec::new();
        self.bookmarks = Vec::new();
        self.kept = Vec::new();
        self.measured = Vec::new();
        #[cfg(debug_assertions)]
        {
            self.ended = Vec::new();
        }
    }

    #[inline]
    pub(crate) fn clear(&mut self) {
        self.records.clear();
        self.bookmarks.clear();
        self.kept.clear();
        self.measured.clear();
        self.last_serial = 0;
    }

    #[inline]
    pub(crate) fn take_counts(&mut self) -> (u32, u32) {
        let q = core::mem::take(&mut self.drained_questions);
        #[cfg(debug_assertions)]
        let leaf = core::mem::take(&mut self.drained_leaf_questions);
        #[cfg(not(debug_assertions))]
        let leaf = 0;
        (q, leaf)
    }
}

/// How deep cold solvers recurse on the native stack before frames take over.
pub(super) const COLD_DEPTH: u8 = 48;

/// The least budget that means the whole layout is wanted in one call.
const UNBOUNDED: u32 = u32::MAX / 2;

/// Answers a question with frames, inside a cold run.
type General<'a> =
    dyn Fn(&mut JobState, &mut Work, Question, &mut Budget) -> Option<FrameAnswer> + 'a;

/// Asserts that a layout in the arena is the general solver's own answer to a question.
#[cfg(debug_assertions)]
type Anew<'a> = dyn Fn(Question, FragmentId, &FragmentArena) + 'a;

/// Mutable session context for synchronous cold inline fast paths.
/// Uses the job's existing `SolverRegistry` and shared stateless dispatch frames,
/// so unused solvers link no code (P9) and deep recursion allocates no frames.
pub struct ColdContext<'a> {
    /// The job's memos, out of `state` while the context lives.
    pub leaf_memos: &'a mut Pages<LeafMemo>,
    /// The run's memos, out of `work` while the context lives.
    pub intrinsic_memos: &'a mut WidthMemos,
    pub prev: Option<FragmentId>,
    transient_decline: bool,
    /// A box that this resize had to lay out and whose styles the fast path does not take.
    misfit: Option<NodeKey>,
    recording: bool,
    /// Whether boundaries patched in place since `prev` was accepted are looked for.
    patches: bool,
    bookmarks: bool,
    registry: &'a SolverRegistry,
    pub(crate) state: &'a mut JobState,
    work: &'a mut Work,
    general: Option<&'a General<'a>>,
    /// The same, where an edit asks a box for its widths alone, but only for the widths of a text
    /// that breaks its own lines. Without them the fast path has none for the boxes around either.
    text_widths: Option<&'a General<'a>>,
    #[cfg(debug_assertions)]
    anew: &'a Anew<'a>,
    /// In a resize that can hand boxes over, the generation of the styles: a box that the fast
    /// path declined under them is handed over untried.
    known: Option<u64>,
    /// Whether an earlier run noted a box under `known`.
    any_known: bool,
    /// The box that this run answers.
    root: NodeKey,
    /// Whether this run may find a layout of the general solver, of a box that may change at its
    /// content height. A resize looks for such a box when it is first asked. An edit does not: it
    /// expects one once a resize has handed a box over. A first layout notes here that
    /// [`Self::look_for_changes`] has found one.
    may_change: Cell<Option<bool>>,
    asked: Asked,
    /// The box being solved has no given width, so no child of it is answered generally.
    pub general_held: bool,
    /// Answers so far that this run's cold solvers did not work out themselves.
    pub answers_taken: u32,
    /// Whether `prev` may hold such an answer. An edit starts from an accepted layout, whose
    /// boxes were proved to stand at their sizes.
    pub prev_holds_taken: bool,
    /// Whether `prev` was made in this run, whose observations are not yet applied.
    pub prev_of_this_run: bool,
    /// Whether the pass measures `root`: what that asked in the last layout is no record of it.
    measures: bool,
    /// The width that is enough for the question being asked. An answer's min-content width
    /// over it is exact. One at or under it may be any from the exact one to `enough`, but
    /// never raises that answer's max-content width: a solver whose minimum would raise the
    /// maximum asks again for the exact one.
    enough: LayoutUnit,
}

impl<'a> ColdContext<'a> {
    /// The max-content width that an earlier turn found for `node`, if nothing in the box has
    /// changed since. `basis` is the width that its percentages refer to. Widths are also asked
    /// before a height is known, so where a height can set a width, the record does not tell it.
    pub fn recorded_width(
        &self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        env: EnvRevision,
        basis: Option<LayoutUnit>,
    ) -> Option<LayoutUnit> {
        if !self.recording {
            return None;
        }
        let observed = self.state.written(node)?;
        let info = tree.node_info(node);
        if !keeps_content_width(tree, &self.state.arena, node) {
            return None;
        }
        let solver = info.style.display.child_solver();
        let input = IntrinsicInput {
            writing: info.style.writing,
            env,
            percent_basis: [basis, None],
            epoch: info.epoch,
            ..IntrinsicInput::new(HeightKnown::First)
        }
        .normalize_for(solver, info.deps, info.hints, info.style, info.has_leaf);
        observed
            .questions
            .iter()
            .find_map(|question| match question {
                ObservedEntry::Intrinsic(by, held) if *by == solver => {
                    let mut asked = held.input();
                    asked.max_content_only = false;
                    (asked == input).then_some(held.sizes.max_content)
                }
                _ => None,
            })
    }

    /// The intrinsic widths of `node`, which `ctx` is for, from the general solver where the
    /// node's own declines. The question is not recorded: the container that sizes an item by
    /// them records that it reads more of the item than its layout. With the least unit for
    /// `enough`, both widths are exact. For `used`, see `try_answer`.
    pub fn try_widths(
        &mut self,
        display: Display,
        input: IntrinsicInput,
        enough: LayoutUnit,
        ctx: &StepContext<'_>,
        used: u8,
        budget: &mut Budget,
    ) -> Option<MinMaxSizes> {
        self.enough = enough;
        let (solver, q) = (display.child_solver(), QuestionKind::Intrinsic(input));
        let answer = self.unrecorded(|cold| cold.try_answer(solver, &q, ctx, None, used, budget));
        self.enough = LayoutUnit::MIN;
        match answer {
            Some(Ok(FrameAnswer::Intrinsic(sizes))) => Some(sizes),
            Some(_) => None,
            // Widths that read a height are asked for again when a row or a line gives one. Only
            // the general solver of the box around does that.
            None if self.has_builtin(solver)
                && ctx.tree.hints(ctx.node).intrinsic_depends_on_block == 0 =>
            {
                self.general_widths(ctx, solver, input, budget)
            }
            None => None,
        }
    }

    /// Whether every answer that this run takes from the general solver is told apart, in
    /// `answers_taken`. A run that records also finds such answers in the caches, unmarked, so
    /// its solvers prove of each layout they take what they need.
    #[inline]
    pub fn answers_generally(&self) -> bool {
        self.general.is_some() && !self.recording
    }

    /// Whether the general solver answers a child this run's solvers decline: its width must
    /// be given.
    #[inline]
    pub fn asks_generally(&self) -> bool {
        self.general.is_some() && !self.general_held
    }

    /// Whether `child` holds a text that no host measures, which only the general solver breaks
    /// into lines, and this run cannot ask it. Without the job's own shaper that solver waits for
    /// lines, which a run on the fast paths does not.
    #[inline(always)]
    pub fn declines_text(&self, child: &NodeInfo<'_>) -> bool {
        child.has_text
            && !((self.asks_generally() || self.asks_texts()) && self.state.shaper.is_some())
    }

    /// `solved`, or the general solver's layout of a child that this run's solvers decline,
    /// `used` levels below the start of the run.
    #[inline]
    pub fn or_general(
        &mut self,
        (node, info): (NodeKey, &NodeInfo<'_>),
        space: &ConstraintSpace,
        solved: Option<(FragmentId, u64)>,
        used: u8,
        budget: &mut Budget,
    ) -> Option<(FragmentId, u64)> {
        if solved.is_some() || !self.asks_generally() {
            return solved;
        }
        self.note_known(node, space);
        let solver = info.style.display.child_solver();
        let kind = QuestionKind::Layout(*space);
        let q = Question { solver, node, kind };
        match self.answer_generally(self.general?, q, self.depth().saturating_sub(used), budget)? {
            FrameAnswer::Layout(id) => {
                self.answers_taken += 1;
                Some((id, self.last_serial()))
            }
            FrameAnswer::Intrinsic(_) => None,
        }
    }

    /// Holds general answers back while `hold` or an outer hold lasts; returns the outer
    /// one, for `general_held` afterwards.
    #[inline]
    pub fn hold_general(&mut self, hold: bool) -> bool {
        let outer = self.general_held;
        self.general_held |= hold;
        outer
    }

    /// The fast path declines `node` for its styles or those of its children, or as it finds no
    /// content width for one. A resize does not change the styles. If a size is why the width is
    /// missing, the note keeps the box from the fast path longer than needed.
    #[inline]
    pub fn note_misfit(&mut self, node: NodeKey) {
        if self.recording && self.resizes() && self.general.is_none() {
            self.misfit = Some(node);
        }
    }

    /// Whether the box around `child` is noted ([`Self::note_misfit`]), and tried only to place
    /// again what stands in it: another height leaves its width.
    #[inline]
    pub fn only_places(&self, tree: &dyn LayoutTree, child: NodeKey) -> bool {
        self.recording
            && !self.state.declined.is_empty()
            && (tree.parent(child)).is_some_and(|node| self.state.is_misfit(tree, node))
    }

    /// In a first layout, before `node` is asked what can change it at its content height: keeps
    /// that nothing can ([`keep_that_none_changes`]). Boxes are asked from the inside out, so the
    /// first that something can change ends this: most of those still to come are around it.
    #[inline]
    pub fn look_for_changes(&self, tree: &dyn LayoutTree, node: NodeKey) {
        if self.answers_generally()
            && self.may_change.get() != Some(true)
            && !keep_that_none_changes(tree, &self.state.arena, &self.asked, node)
        {
            self.may_change.set(Some(true));
        }
    }

    /// Whether a layout of `node` that is found again may be the general solver's or hold one, and
    /// `node` [`may_change_at_content_height`].
    #[inline]
    pub fn may_change(&self, tree: &dyn LayoutTree, node: NodeKey) -> bool {
        // A first layout asks only of the few boxes that hold such a layout.
        if self.answers_generally() {
            return may_change_at_content_height(tree, &self.state.arena, node);
        }
        let may = self.may_change.get() != Some(false);
        // An edit of a page that breaks its own lines hands boxes over as a resize does.
        let hands_over = self.resizes() || self.recording && self.registry.beside_fast_paths;
        debug_assert!(
            may || !hands_over
                || !self.state.any_general
                || !may_change_at_content_height(tree, &self.state.arena, self.root),
            "{node:?} may hold a layout of the general solver"
        );
        if may && !self.resizes() && self.state.deferred.settling.is_none() {
            // An edit asks of a few boxes, often new ones: the root can hold far more than they do.
            return may_change_at_content_height(tree, &self.state.arena, node);
        }
        may && self.finds_a_change(tree, node)
    }

    #[inline(never)]
    fn finds_a_change(&self, tree: &dyn LayoutTree, node: NodeKey) -> bool {
        let arena = &self.state.arena;
        let find = || {
            let of = tree.natural_gen().map(|gen| (self.root, gen));
            let search = || may_change_at_content_height(tree, arena, self.root);
            let kept = of.is_some() && self.state.unchanging.get() == of;
            debug_assert!(!kept || !search(), "{of:?} holds a box that may change");
            let found = !kept && search();
            if !found {
                self.state.unchanging.set(of);
            }
            self.may_change.set(Some(found));
            found
        };
        self.may_change.get().unwrap_or_else(find)
            && may_change_at_content_height(tree, arena, node)
    }

    /// Checks a layout that `node` keeps in `space` against the general solver's in it, if a height
    /// in `node` is a percentage. Tests that count the work of a layout have none.
    #[cfg(debug_assertions)]
    pub fn assert_stands(
        &self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        space: &ConstraintSpace,
        kept: FragmentId,
    ) {
        if !row_basis_independent(tree.node_info(node).deps) {
            let solver = tree.style(node).display.child_solver();
            let kind = QuestionKind::Layout(*space);
            let q = Question { solver, node, kind };
            (self.anew)(q, kept, &self.state.arena);
        }
    }

    /// Whether the turn only resizes a root.
    #[inline]
    pub fn resizes(&self) -> bool {
        self.state.deferred.resizes
    }

    /// Whether the turn only resizes a root and its records do not wait for an edit: a general
    /// solver runs above this box.
    pub fn resizes_at_once(&self) -> bool {
        self.resizes() && self.state.deferred.collecting.is_none()
    }

    /// The levels this run's solvers may descend.
    #[inline]
    pub fn depth(&self) -> u8 {
        self.work.cold_depth
    }

    /// The answer of the solver `general` to `q`, on a child of a box solved `depth` levels above
    /// the deepest a cold run goes, or `None` where the asking box must decline.
    #[inline(never)]
    fn answer_generally(
        &mut self,
        general: &General<'_>,
        q: Question,
        depth: u8,
        budget: &mut Budget,
    ) -> Option<FrameAnswer> {
        core::mem::swap(self.leaf_memos, &mut self.state.leaf_memos);
        core::mem::swap(self.intrinsic_memos, &mut self.work.intrinsic_memos);
        let levels = core::mem::replace(&mut self.work.cold_depth, depth.saturating_sub(2));
        let answer = general(self.state, self.work, q, budget);
        if self.recording {
            self.may_change.set(None);
        }
        self.work.cold_depth = levels;
        core::mem::swap(self.leaf_memos, &mut self.state.leaf_memos);
        core::mem::swap(self.intrinsic_memos, &mut self.work.intrinsic_memos);
        answer
    }

    /// Keeps the layouts of the children that a box has solved as it declines, for the solver
    /// that answers it.
    #[cold]
    #[inline(never)]
    pub fn keep_children(
        &mut self,
        tree: &dyn LayoutTree,
        solved: impl Iterator<Item = FragmentId>,
    ) {
        if !self.answers_generally() {
            return;
        }
        for id in solved {
            let node = self.state.arena.with(id, |f| f.node);
            if !tree.children(node).is_empty() {
                self.keep_layout(node, tree.style(node).display.child_solver(), id);
            }
        }
    }

    /// Notes the layout that measured a child, which `run` of this pass made, before the child is
    /// laid out again. A box with none below it asked nothing, so one found again is not noted: it
    /// would send [`Asking::shared_runs`] through all records for its run.
    #[inline]
    pub fn note_measured(&mut self, tree: &dyn LayoutTree, id: FragmentId, run: u64) {
        if self.recording && self.state.notes_measures() {
            let at_once = self.state.txn.recorded_at_once(id);
            let of = || self.state.arena.with(id, |f| f.node);
            if run == 0 && at_once.is_none() && tree.children(of()).is_empty() {
                return;
            }
            let node = at_once.map(|_| of());
            let by = (id, at_once.unwrap_or(run), node);
            self.work.cold_obs.measured.push(by);
        }
    }

    /// Notes that this pass records the content height of a box with children.
    #[inline]
    pub fn note_content_height(&mut self) {
        self.work.cold_obs.any_measured = true;
    }

    /// Caches a child's layout for a later question of this run.
    #[inline(never)]
    pub fn keep_layout(&mut self, node: NodeKey, solver: Solver, id: FragmentId) {
        let arena = &self.state.arena;
        let cache = self.state.caches.cache_for(arena, node);
        let recorded = !self.recording || cache.held().any(|held| held == id);
        cache.store(solver, CacheKind::Layout, id);
        if !recorded {
            // The run of an edit's own question did not make this layout.
            self.state.txn.isolated.remove(&node);
            self.work.cold_obs.kept.push((node, id));
        }
    }

    #[inline]
    fn obs(&self) -> Option<&ColdObsSink> {
        self.recording.then_some(&self.work.cold_obs)
    }
    #[inline]
    fn obs_mut(&mut self) -> Option<&mut ColdObsSink> {
        self.recording.then_some(&mut self.work.cold_obs)
    }

    /// Exact `(first, end)` dirty child index range recorded by `TX` bookmarks for
    /// `node` against `prev`, or `None` when no matching bookmark exists.
    #[inline]
    pub fn bookmark_dirty(&self, node: NodeKey, prev: FragmentId) -> Option<(usize, usize)> {
        let mark = self.state.bookmarks.get(&node).filter(|_| self.bookmarks)?;
        (mark.fragment == prev).then(|| mark.dirty_range())
    }

    /// Child indices in `node` whose fragments were patched in place (short-circuited
    /// with unchanged outer geometry) since `prev` was accepted.
    #[inline]
    pub fn bookmark_overlays(
        &self,
        node: NodeKey,
        prev: FragmentId,
    ) -> Option<&alloc::collections::BTreeSet<usize>> {
        let mark = self.state.bookmarks.get(&node).filter(|_| self.bookmarks)?;
        (mark.fragment == prev).then_some(&mark.overlays)
    }

    /// Latest accepted/patched fragment for an overlay child `node` (not retained).
    #[inline]
    pub fn patched_fragment(&self, node: NodeKey) -> Option<FragmentId> {
        let live = self.state.patched_live.get(&node).filter(|_| self.patches);
        live.map(|v| v.0)
            .or_else(|| self.state.written(node)?.accepted())
    }

    /// Whether `node` is a boundary that held, or has one below that its answers do not hold.
    #[inline]
    pub fn has_patched(&self, node: NodeKey) -> bool {
        self.patches
            && (self.state.patched_live.contains_key(&node) || self.state.holds_patched(node))
    }

    /// Whether the general solver can go on from the rows that `node` saved, in `space`, and has
    /// enough of them for that to be cheaper.
    #[inline]
    pub fn has_rows(
        &self,
        (node, info): (NodeKey, &NodeInfo<'_>),
        space: &ConstraintSpace,
    ) -> bool {
        info.children.len() >= crate::incremental::RESUMED && self.state.has_rows(node, space)
    }

    /// Whether `fragment`, which `prev` placed for `node`, holds a layout that a boundary has
    /// replaced. A `prev` of this run holds none, though the run has yet to record it: a run is
    /// one call, in which nothing is edited or rolled back. A fragment from anywhere else is
    /// looked at before `prev_of_this_run` is set.
    #[inline]
    pub(crate) fn outdated(&self, node: NodeKey, fragment: FragmentId) -> bool {
        !self.prev_of_this_run
            && self.patches
            && (self.state.patched_live.contains_key(&node)
                // Of a box whose record waits, the older one can answer: at most, the box is asked
                // again.
                || (self.state.caches.last_observation(&node)).is_some_and(|o| {
                    o.held.below() || o.held == Held::Renewed && o.accepted() != Some(fragment)
                }))
    }

    /// Whether `node` stands as a layout of its container at `placed` put it, in `fragment`.
    /// A new inset moves a relative box, whose own layout keeps its epoch.
    #[inline]
    pub fn stands(
        &self,
        ctx: &StepContext<'_>,
        node: NodeKey,
        fragment: FragmentId,
        placed: Epoch,
    ) -> bool {
        let epoch = ctx.tree.epoch(node);
        ctx.tree.style_epoch(node) <= placed
            && !self.outdated(node, fragment)
            && (ctx.arena).with(fragment, |f| f.node == node && f.key.1 == epoch)
    }

    /// True iff this cold-inline pass must record `TX` observations for incremental revalidation.
    #[inline]
    pub fn recording_obs(&self) -> bool {
        self.recording
    }

    /// Whether an edit records what its boxes ask, and not a resize.
    #[inline]
    pub fn edits(&self) -> bool {
        self.work.record_observations && !self.resizes()
    }

    /// Asks a question whose answer no observation of this run rests on.
    #[inline]
    pub fn unrecorded<R>(&mut self, ask: impl FnOnce(&mut Self) -> R) -> R {
        let recording = core::mem::replace(&mut self.recording, false);
        let answer = ask(self);
        self.recording = recording;
        answer
    }

    /// Snapshot current `(records, bookmarks, kept and measured layouts)` lengths for rollback on
    /// cold decline.
    #[inline]
    pub fn obs_mark(&self) -> (usize, usize, usize, usize) {
        self.obs().map_or((0, 0, 0, 0), |s| {
            let layouts = (s.kept.len(), s.measured.len());
            (s.records.len(), s.bookmarks.len(), layouts.0, layouts.1)
        })
    }

    /// Roll back recorded cold observations to `mark` after a solver declines.
    pub fn truncate_obs(&mut self, mark: (usize, usize, usize, usize)) {
        if let Some(s) = self.obs_mut() {
            s.records.truncate(mark.0);
            s.bookmarks.truncate(mark.1);
            s.measured.truncate(mark.3);
            if s.kept.len() > mark.2 {
                self.forget_kept(mark.2);
            }
        }
    }

    /// Takes the layouts kept since `from` out of the caches, as their records are dropped. A later
    /// run takes a layout it finds there as recorded, so an edit in it would follow older records.
    #[cold]
    #[inline(never)]
    fn forget_kept(&mut self, from: usize) {
        for (node, id) in self.work.cold_obs.kept.drain(from..) {
            let cache = self.state.caches.cache_for(&self.state.arena, node);
            cache.forget(id);
        }
    }

    /// Allocate a fresh nonzero `run_serial` for a container or leaf solved during `TX`.
    #[inline]
    pub fn alloc_serial(&mut self) -> u64 {
        let Some(s) = self.obs_mut() else {
            return 0;
        };
        s.pass_serial = s.pass_serial.wrapping_add(1).max(1);
        s.pass_serial
    }

    /// Publish the `run_serial` assigned to the container that just completed.
    #[inline]
    pub fn set_last_serial(&mut self, serial: u64) {
        if let Some(s) = self.obs_mut() {
            s.last_serial = serial;
            #[cfg(debug_assertions)]
            s.ended.push(serial);
        }
    }

    /// Read the `run_serial` published by the child container that just completed.
    #[inline]
    pub fn last_serial(&self) -> u64 {
        self.obs().map_or(0, |s| s.last_serial)
    }

    /// Record one child answer observed during a `TX` cold-inline pass.
    #[inline]
    pub fn record_obs(&mut self, obs: ColdObs) {
        debug_assert!(
            !obs.left_to_edit() || self.resizes(),
            "only a resize leaves a record to an edit: {:?}",
            obs.child
        );
        if let Some(s) = self.obs_mut() {
            s.records.push(obs);
        }
    }

    /// Keep a block bookmark for `node` when this `TX` cold-inline pass completes.
    #[inline]
    pub fn record_bookmark(&mut self, node: NodeKey, fragment: FragmentId, serial: u64) {
        self.keep_bookmark((node, fragment, serial, None));
    }

    /// As `record_bookmark`, for a scroll container: its rows with their extent and baselines.
    #[inline(never)]
    pub fn record_scroll_bookmark(
        &mut self,
        node: NodeKey,
        fragment: FragmentId,
        serial: u64,
        content: ScrollContent,
        baselines: Baselines,
    ) {
        let rows = Some(Box::new((content, baselines)));
        self.keep_bookmark((node, fragment, serial, rows));
    }

    #[inline]
    fn keep_bookmark(&mut self, mark: ColdBookmark) {
        if let Some(s) = self.obs_mut().filter(|_| mark.2 != 0) {
            s.bookmarks.push(mark);
        }
    }

    /// Whether this pass records each run anew, so that no serial of an earlier one stands.
    #[inline]
    pub(crate) fn records_anew(&self) -> bool {
        self.prev_of_this_run || self.state.deferred.over_waiting()
    }

    /// The serial of the run that made `node`'s `prev`, or `None` when no observation of
    /// that run is applied, or a later run has replaced them: `prev` can be an older answer
    /// that a parent found again.
    pub fn prev_serial(&self, node: NodeKey) -> Option<u64> {
        let root = node == self.root;
        if self.records_anew() || root && self.measures {
            return None;
        }
        // The children of `root` record anew what a run asks that shares another serial.
        let joins = (self.work.joins).filter(|_| root && self.work.stack.is_empty());
        self.state
            .written(node)
            .filter(|o| o.accepted() == self.prev && !o.mixed() && !o.left())
            .map(|o| o.run_serial)
            .filter(|&s| s != 0 && (joins.is_none_or(|run| run == s)))
    }

    /// Whether the child's observation from the container's last run records all that `obs`
    /// does. Both name the same layout, which the container may now read more of.
    pub fn observed(&self, obs: &ColdObs) -> bool {
        let height = obs.content_height != ContentHeight::Unread;
        if !obs.ineligible && obs.intrinsic_sizes.is_none() && !height {
            return true;
        }
        self.state.written(obs.child).is_some_and(|o| {
            // Another layout may have been asked with other sizes.
            if o.several_layouts() {
                return false;
            }
            let asked = |found: fn(&ObservedEntry, &ColdObs) -> bool| {
                o.questions.iter().any(|q| found(q, obs))
            };
            let widths = || {
                obs.intrinsic_sizes.is_none()
                    || asked(|q, obs| match q {
                        ObservedEntry::Intrinsic(_, a) => {
                            obs.max_content_only || !a.input().max_content_only
                        }
                        ObservedEntry::Allows(_, a) => {
                            let limits = obs.intrinsic_sizes.filter(|_| obs.allows);
                            limits.is_some_and(|limits| within(a.sizes, limits))
                        }
                        ObservedEntry::Box(..) => false,
                    })
            };
            // Of a record that lacks more, no edit inside the box makes use.
            if !o.missed.nothing_but_height() {
                return true;
            }
            !obs.ineligible
                && (!height
                    || o.missed == Missed::Height
                    || asked(|q, _| matches!(q, ObservedEntry::Box(CacheKind::Measure, ..))))
                && widths()
        })
    }

    /// Whether the record of `node`, changed in `epoch`, shows that its least content width was under
    /// `width` in the last layout of its parent. With and without a height it can have two. A width
    /// asked in `epoch` has replaced those. One from a turn in between is as wide: another width
    /// would have laid out the parent. A limit is from a layout of the parent.
    pub fn was_narrower(&self, node: NodeKey, epoch: Epoch, width: LayoutUnit) -> bool {
        let Some(observed) = self.state.written(node) else {
            return false;
        };
        let mut shown = false;
        for question in observed.questions.iter() {
            let (a, replaces) = match question {
                ObservedEntry::Intrinsic(_, a) => (a, a.input().epoch == epoch),
                ObservedEntry::Allows(_, a) => (a, false),
                ObservedEntry::Box(..) => continue,
            };
            let least = !a.input().max_content_only;
            if replaces || least && a.sizes.min_content >= width {
                return false;
            }
            shown |= least;
        }
        shown
    }

    /// Whether the record of `node` shows that its parent read the height of its content.
    pub fn records_content_height(&self, node: NodeKey) -> bool {
        let mut records = self.work.cold_obs.records.iter().rev();
        if let Some(rec) = records.find(|rec| rec.child == node) {
            return rec.ineligible || rec.content_height != ContentHeight::Unread;
        }
        let asked = |q: &ObservedEntry| {
            let space = q.space(&self.state.arena);
            space.is_some_and(|space| space.fixed[1].is_none())
        };
        let recorded =
            |o: &ObservedNode| o.missed != Missed::Nothing || o.questions.iter().any(asked);
        self.state.written(node).is_some_and(recorded)
    }

    /// True iff this cold-inline pass has any cached node entries to probe.
    #[inline]
    pub fn has_caches(&self) -> bool {
        !self.state.caches.is_empty()
    }

    /// Whether an answer for `node` may be cached.
    #[inline]
    pub fn has_cache(&self, node: NodeKey) -> bool {
        self.has_caches() && self.state.caches.contains_key(&node)
    }

    /// Before `node` is laid out again without `lookup_cached`: see `JobState::renew`.
    #[inline]
    pub fn renew(&mut self, tree: &dyn LayoutTree, node: NodeKey) {
        self.state.renew(tree, node);
    }

    /// Look up an already-cached `Layout` fragment for `node` in `space`,
    /// returning a retained `FragmentId` on hit (e.g. a boundary already revalidated in `TX`).
    #[inline]
    pub fn lookup_cached(
        &mut self,
        ctx: &StepContext<'_>,
        (node, info): (NodeKey, &NodeInfo<'_>),
        space: &ConstraintSpace,
    ) -> Option<FragmentId> {
        let arena = ctx.arena;
        self.state.renew(ctx.tree, node);
        let cache = self.state.caches.get(&node)?;
        let id = cache.layout_in(info.style.display.child_solver(), info, space)?;
        arena.retain(id);
        Some(id)
    }

    /// True if `node` already dynamically declined cold-inline during this layout run, or in an
    /// earlier resize where its height was given as it is now.
    #[inline(always)]
    pub fn is_declined(&self, node: NodeKey, height_given: impl FnOnce() -> bool) -> bool {
        !self.work.cold_declined.is_empty() && self.work.cold_declined.contains(&node)
            || self.any_known && self.declined_before(node, height_given())
    }

    fn declined_before(&self, node: NodeKey, height_given: bool) -> bool {
        let declined = self.state.declined.get(&node);
        declined.is_some_and(|d| d.misfit == self.known && (height_given || !d.at_given_height))
    }

    /// Keeps for the next resizes that the fast path declines `node`, but not of the boxes
    /// around it: they are still answered here, and only `node` is handed over. Right after an
    /// edit a box can decline for what the edit left, which the next resize no longer finds.
    fn note_known(&mut self, node: NodeKey, space: &ConstraintSpace) {
        if self.known.is_some() && !self.patches {
            let declined = self
                .state
                .declined
                .get_or_insert_with(node, Declined::default);
            let noted = declined.misfit == self.known;
            declined.at_given_height =
                space.fixed[1].is_some() && (!noted || declined.at_given_height);
            declined.misfit = self.known;
            self.state.declined_under = self.known;
        }
    }

    /// Record that `node` dynamically declined cold-inline during this layout run, and for the
    /// pass that settles the root of a run without records.
    #[inline]
    pub fn mark_declined(&mut self, node: NodeKey) {
        self.work.cold_declined.insert(node);
        if !self.work.record_observations {
            self.state.deferred.note_declined(node);
        }
    }

    /// Signal that the current cold decline was transient (budget or recursion depth),
    /// so the caller should not mark this node declined for the rest of the run.
    #[inline]
    pub fn mark_transient_decline(&mut self) {
        self.transient_decline = true;
    }

    #[inline]
    pub fn take_transient_decline(&mut self) -> bool {
        core::mem::replace(&mut self.transient_decline, false)
    }

    /// True iff `solver` is registered with a built-in frame that permits
    /// synchronous inline child evaluation (never true for custom, reference,
    /// configured, or unlinked solvers).
    #[inline(always)]
    pub fn has_builtin(&mut self, solver: Solver) -> bool {
        check_builtin(self.registry, self.state, solver)
    }

    /// True iff default measured leaves are registered with no configured
    /// per-job override.
    #[inline(always)]
    pub fn has_builtin_leaf(&self) -> bool {
        self.registry.is_default() && self.registry.has_leaf_factory()
    }

    /// Ask `solver` to answer `kind` synchronously via its cold inline fast path,
    /// optionally reusing clean children from `prev`. The solver that asks is `used` levels
    /// below where this solver's levels began, and the answer has one fewer than are left.
    /// Returns `None` when the solver declines or is not registered.
    #[inline]
    pub fn try_answer(
        &mut self,
        solver: Solver,
        kind: &QuestionKind,
        ctx: &StepContext<'_>,
        prev: Option<FragmentId>,
        used: u8,
        budget: &mut Budget,
    ) -> Option<Result<FrameAnswer, LayoutRefusal>> {
        let levels = self.work.cold_depth;
        if levels <= used + 1
            || ctx.provisional.is_some()
            || !self.has_builtin(solver)
            || self.is_declined(ctx.node, || gives_height(kind))
        {
            return None;
        }
        let slot = Work::pool_slot(solver)?;
        let frame = self.state.cold_dispatch[slot].as_ref()?.clone();
        let saved_prev = core::mem::replace(&mut self.prev, prev);
        let saved_transient = core::mem::replace(&mut self.transient_decline, false);
        let obs_mark = self.obs_mark();
        self.work.cold_depth = levels - used - 1;
        let res = frame.try_answer_cold_inline(kind, ctx, self, budget);
        self.work.cold_depth = levels;
        let transient = core::mem::replace(&mut self.transient_decline, saved_transient);
        self.prev = saved_prev;
        if !matches!(res, Some(Ok(_))) {
            self.truncate_obs(obs_mark);
        }
        if res.is_none() && !transient && can_memo_decline(kind) {
            self.mark_declined(ctx.node);
        }
        res
    }
}

/// Whether `kind` asks for a layout at a height.
#[inline]
pub fn gives_height(kind: &QuestionKind) -> bool {
    matches!(kind, QuestionKind::Layout(s) | QuestionKind::Measure(s) if s.fixed[1].is_some())
}

#[inline]
fn can_memo_decline(kind: &QuestionKind) -> bool {
    matches!(
        kind,
        QuestionKind::Layout(sp) | QuestionKind::Measure(sp)
            if sp.available[0] != Available::MinContent
                && sp.available[1] != Available::MinContent
    )
}

#[inline(always)]
fn check_builtin(registry: &SolverRegistry, state: &mut JobState, solver: Solver) -> bool {
    if !registry.is_default() {
        return false;
    }
    let Some(slot) = Work::pool_slot(solver) else {
        return false;
    };
    if state.builtin_solvers[slot] != 0 {
        return state.builtin_solvers[slot] == 2;
    }
    probe_builtin(registry, state, solver, slot)
}

impl<T: LayoutTree> Asking<'_, T> {
    #[inline]
    pub(crate) fn has_builtin_solver(&mut self, solver: Solver) -> bool {
        check_builtin(self.registry, self.state, solver)
    }

    #[inline]
    pub(crate) fn try_ask_inline(
        &mut self,
        work: &mut Work,
        q: &Question,
        input: CacheInput,
        budget: &mut Budget,
    ) -> Option<Result<FrameAnswer, LayoutRefusal>> {
        let slot = Work::pool_slot(q.solver)?;
        if self.state.builtin_solvers[slot] == 0 {
            probe_builtin(self.registry, self.state, q.solver, slot);
        }
        let frame = self.state.cold_dispatch[slot].as_ref()?.clone();
        let key = match input {
            CacheInput::Box(_, s, e) => Some((s, e)),
            _ => None,
        };
        let record_tx_cold = work.record_observations
            && budget.remaining > 1
            && match input {
                CacheInput::Box(..) => {
                    // An edit reached the box itself. Edits below a gap come back to it until the
                    // general solver has recorded what the fast path did not.
                    let edited = !self.state.deferred.resizes
                        && !self.state.deferred.edits.alternate()
                        && work.stack.is_empty()
                        && self.tree.parent(q.node).is_some();
                    !(edited && self.state.txn.over_gap == Some(q.node))
                        && (!(edited || self.state.patched_live.contains_key(&q.node))
                            || !self.leaves_gaps(q.node))
                }
                _ => false,
            };
        let own_widths = work.record_observations
            && budget.remaining > 1
            && matches!(q.kind, QuestionKind::Intrinsic(_))
            && (work.keeps_widths || self.answers_unrecorded(work, q.node))
            && !work.intrinsic_memos.refused(q.node);
        let any_patched = self.state.any_patched();
        let unbounded = budget.remaining >= UNBOUNDED;
        let whole = unbounded && !any_patched && !work.record_observations;
        // A cold solver can record that it read more of a child than it asked, where a frame
        // records all it asked. After an edit the frames around a declined box are worth that.
        // A frame has measured a grid, and a box that it gives a height, before it asks for the
        // layout. The boxes in it then have their final heights, where a cold solver would begin
        // again with their content heights. Without this, a page whose column holds thirteen cards,
        // each a grid, costs a seventh more to resize. No unit test shows it.
        let given = matches!(&q.kind, QuestionKind::Layout(space) if space.fixed[1].is_some());
        let measured = (q.solver == Solver::Grid || given) && !work.stack.is_empty();
        let resizes = record_tx_cold && self.state.deferred.resizes;
        // A page that breaks its own lines has such a box for each text, and handing those over costs
        // less than the frames around them, also where a height is given.
        let edits_lines = record_tx_cold && self.registry.beside_fast_paths;
        // So it does in the pass that settles a root, where any box can be the declined one.
        let settling = record_tx_cold && self.state.deferred.settling.is_some();
        let hands_over = whole || unbounded && (edits_lines || (resizes || settling) && !measured);
        let settles = self.state.deferred.settling == Some(q.node);
        let prev_for_node = if record_tx_cold {
            self.state
                .caches
                .observation(&q.node)
                .filter(|_| !settles)
                .and_then(|o| o.accepted())
        } else {
            // Asked again in a run that records nothing, a box reuses what its last answer can.
            whole
                .then(|| {
                    self.state
                        .caches
                        .get(&q.node)?
                        .latest_answer(self.tree.epoch(q.node))
                })
                .flatten()
                // A root that waits to settle goes on from the layout that its host has.
                .or_else(|| {
                    let waits = whole
                        && self.state.deferred.roots.contains(&q.node)
                        && matches!(input, CacheInput::Box(CacheKind::Layout, ..));
                    let root = waits.then(|| self.state.accepted_roots.get(&q.node))?;
                    Some(root?.2)
                })
        };
        let measures = record_tx_cold && matches!(input, CacheInput::Box(CacheKind::Measure, ..));
        let around = work.set_measures(measures);
        let allow_cold = self.state.builtin_solvers[slot] == 2
            && work.cold_depth > 0
            && (!work.record_observations || record_tx_cold || own_widths)
            && (matches!(q.kind, QuestionKind::Intrinsic(_))
                || !work.cold_declined.contains(&q.node)
                    && !self
                        .state
                        .settles_in_frame(self.tree, q.node, &mut work.cold_declined))
            && !(record_tx_cold && self.state.leaves_out(self.tree, q, prev_for_node));
        let arena = self.state.arena.clone();
        let ctx = StepContext {
            prior: None,
            tree: self.tree,
            arena: &arena,
            node: q.node,
            key,
            child: None,
            child_proof: None,
            provisional: None,
            shaping: &[],
            inline_cache: None,
        };
        // A turn that lays out in slices also applies its records as it goes.
        if budget.remaining < UNBOUNDED {
            self.state.deferred.collecting = None;
        }
        if record_tx_cold && allow_cold {
            self.state.assert_new_runs(q.node);
            work.cold_obs.reset(self.state.pass_serial);
            if self.state.deferred.over_waiting() {
                let last = self.state.deferred.waiting.last().map(|r| r.records.len());
                work.cold_obs.records.reserve_exact(last.unwrap_or(0));
            }
        } else {
            work.cold_obs.clear();
        }
        let general = |state: &mut JobState, work: &mut Work, q: Question, budget: &mut Budget| {
            let (tree, registry) = (self.tree, self.registry);
            let mut asking = Asking {
                tree,
                registry,
                state,
            };
            if !work.record_observations {
                asking.state.deferred.note_declined(q.node);
                asking.answer_whole(work, q, budget)
            } else if own_widths {
                asking.text_widths(work, q, budget)
            } else {
                asking.answer_recorded(work, q, budget)
            }
        };
        let asks_texts = own_widths && unbounded && self.registry.beside_fast_paths;
        #[cfg(debug_assertions)]
        let anew = {
            let (tree, registry) = (self.tree, self.registry);
            let (session, generation) = (self.state.session, self.state.generation);
            let builtin_solvers = self.state.builtin_solvers;
            move |q: Question, kept: FragmentId, arena: &FragmentArena| {
                let state = &mut JobState::new(session, generation);
                state.builtin_solvers = builtin_solvers;
                let mut work = state.work();
                work.cold_depth = 0;
                let mut asking = Asking {
                    tree,
                    registry,
                    state,
                };
                let answer = asking.answer_whole(&mut work, q, &mut Budget::new(u32::MAX));
                if let Some(FrameAnswer::Layout(id)) = answer {
                    assert_same_boxes((arena, kept), (&asking.state.arena, id));
                }
            }
        };
        let mut leaf_memos = core::mem::take(&mut self.state.leaf_memos);
        let mut intrinsic_memos = core::mem::take(&mut work.intrinsic_memos);
        let may_change = if resizes || edits_lines {
            (!self.state.any_general).then_some(false)
        } else {
            Some(self.state.any_handed_over)
        };
        let known = (hands_over && resizes)
            .then(|| self.tree.natural_gen())
            .flatten();
        let any_known = known.is_some() && known == self.state.declined_under;
        let mut cold = ColdContext {
            leaf_memos: &mut leaf_memos,
            intrinsic_memos: &mut intrinsic_memos,
            prev: prev_for_node,
            transient_decline: false,
            misfit: None,
            recording: record_tx_cold && allow_cold,
            patches: any_patched,
            bookmarks: true,
            registry: self.registry,
            state: self.state,
            work,
            general: hands_over.then_some(&general),
            text_widths: asks_texts.then_some(&general),
            #[cfg(debug_assertions)]
            anew: &anew,
            known,
            any_known,
            root: q.node,
            may_change: Cell::new(may_change),
            asked: Asked::default(),
            general_held: false,
            answers_taken: 0,
            enough: LayoutUnit::MIN,
            prev_holds_taken: !(record_tx_cold && allow_cold),
            prev_of_this_run: false,
            measures,
        };
        let mut used_cold = false;
        let inline_res = frame.try_answer_inline(&q.kind, &ctx, budget).or_else(|| {
            if !allow_cold {
                return None;
            }
            let res = frame.try_answer_cold_inline(&q.kind, &ctx, &mut cold, budget);
            let transient = cold.take_transient_decline();
            if !matches!(res, Some(Ok(_))) {
                cold.truncate_obs((0, 0, 0, 0));
            }
            match &res {
                Some(Ok(_)) => {
                    used_cold = true;
                    // A box may be placed again as it was, whatever its styles.
                    if let Some(declined) = cold.state.declined.get_mut(&q.node) {
                        declined.answered(cold.measures);
                    }
                }
                None if own_widths && !transient => {
                    cold.refuse_width(self.tree, q.node, true, budget);
                }
                None if !transient && can_memo_decline(&q.kind) => {
                    cold.mark_declined(q.node);
                    if let QuestionKind::Layout(space) = &q.kind {
                        cold.note_known(q.node, space);
                    }
                    if let Some(misfit) = cold.misfit {
                        cold.state
                            .note_misfit(self.tree, misfit, q.node, cold.measures);
                    }
                    // The pass that settles a root says nothing of the resizes after it.
                    if cold.recording && cold.state.deferred.settling.is_none() {
                        cold.state.note_decline(q.node, cold.measures);
                    }
                }
                _ => {}
            }
            res
        });
        self.state.leaf_memos = leaf_memos;
        work.intrinsic_memos = intrinsic_memos;
        work.set_measures(around);
        if !used_cold {
            self.state.any_general = true;
            // The general solver counts on from the runs it numbered for this one.
            self.state.pass_serial = self.state.pass_serial.max(work.cold_obs.pass_serial);
            work.cold_obs.clear();
        }
        inline_res
    }

    /// Tries the fast path on a root that `LayoutJob::start` asked without a budget. `None`
    /// leaves its frame on the stack.
    #[inline(never)]
    pub(crate) fn try_root_cold(
        &mut self,
        w: &mut Work,
        kind: QuestionKind,
        budget: &mut Budget,
    ) -> Option<Result<(), LayoutRefusal>> {
        if !self.registry.is_default() || budget.remaining <= 1 {
            self.state.any_general = true;
            return None;
        }
        let top = w.stack.last()?;
        let (node, solver, input) = (top.node, top.solver_id, top.input);
        let q = Question { solver, node, kind };
        let answer = match self.try_ask_inline(w, &q, input, budget)? {
            Ok(answer) => answer,
            // The refusal releases what the frame holds.
            Err(refusal) => return Some(Err(refusal)),
        };
        let top = w.stack.pop()?;
        w.recycle_frame(solver, top.solver);
        self.finish_inline_answer(w, top.caller.as_ref(), node, solver, input, answer);
        Some(Ok(()))
    }
}

#[cfg(debug_assertions)]
fn assert_same_boxes(
    (arena, kept): (&FragmentArena, FragmentId),
    (fresh, id): (&FragmentArena, FragmentId),
) {
    let read = |arena: &FragmentArena, id| {
        arena.with(id, |f| {
            let children = f
                .children
                .iter()
                .map(|child| (child.offset, child.fragment));
            (f.node, f.size, children.collect::<Vec<_>>())
        })
    };
    let ((node, size, children), (_, anew, others)) = (read(arena, kept), read(fresh, id));
    assert_eq!(
        size, anew,
        "{node:?} is not the size it has in the kept layout"
    );
    for ((at, child), (other_at, other)) in children.into_iter().zip(others) {
        assert_eq!(
            at, other_at,
            "a box moves in {node:?} at the height it is given"
        );
        assert_same_boxes((arena, child), (fresh, other));
    }
}

#[cfg(all(test, debug_assertions))]
#[test]
fn a_new_pass_checks_only_its_own_runs() {
    let mut sink = ColdObsSink::default();
    sink.ended.extend([1, 2]);
    sink.reset(1);
    assert!(sink.ended.is_empty());
}
