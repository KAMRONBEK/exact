//! Incremental subtree boundary revalidation and O(touched) transactional rollback
//! over `LayoutJob` (LLP 1190 / LLP 1186).
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::*;
use alloc::collections::BinaryHeap;

mod calculations;
pub(crate) use calculations::{bits, Lengths, Sharing, Use};
mod children;
mod deferred;
pub(crate) use children::{Bookmarks, RESUMED};
pub use children::{ChildAnswers, ChildResume, CompletedChildren, SavedChildren};
pub(crate) use deferred::{Deferred, Runs};
mod observe;
#[doc(hidden)]
pub use observe::RENEWED_CHILDREN;
pub(crate) use observe::{
    within, Caller, Held, IntrinsicAnswer, Missed, ObservedEntry, ObservedNode, Reads,
};
mod pending;
mod revalidate;
pub(crate) use revalidate::parent_summary_eq;
mod rollback;
mod standing;
mod state;
mod unfinished;
pub use state::compare::baseline_is_read;
pub(crate) use unfinished::{finished, in_turn};

/// Summary of one incremental revalidation pass.
#[derive(Debug, Default)]
pub struct RevalidationResult {
    /// Diff receipts for every re-laid-out root or short-circuited subtree.
    /// Each `(root, is_layout_root, receipt)` names the root node of that diff;
    /// when `is_layout_root` is `false`, `root`'s own placement in its parent did not change.
    pub receipts: Receipts,
    /// The boxes of a layout whose root the turn removed or gave a parent. No
    /// receipt names them: a scene retires each before it applies the receipts.
    pub retired: Vec<SceneKey>,
    pub full_roots: u32,
    pub short_circuits: u32,
    pub nodes_revalidated: u32,
    pub spent: u32,
    pub child_questions: u32,
    #[cfg(debug_assertions)]
    pub measured_leaf_questions: u32,
}

type Displaced = (NodeKey, Option<NodeCache>, Option<LeafMemo>);

const NO_NODE: NodeKey = NodeKey {
    index: u32::MAX,
    generation: u32::MAX,
};

pub(crate) struct ReparentUndo {
    pub(crate) key: NodeKey,
    pub(crate) old_parent: Option<NodeKey>,
    pub(crate) old_index: Option<usize>,
    pub(crate) old_parent_epoch: Option<Epoch>,
    pub(crate) new_parent: NodeKey,
    pub(crate) new_parent_epoch: Epoch,
}

pub(crate) struct RemoveUndo {
    pub(crate) removed: crate::style::RemovedNode,
    pub(crate) observed: Option<Box<ObservedNode>>,
    pub(crate) accepted_root: Option<(SpaceId, Solver, FragmentId)>,
}

pub(crate) enum TxnUndo {
    Insert {
        key: NodeKey,
        grew_slots: bool,
        displaced: Option<Box<Displaced>>,
        parent: NodeKey,
        parent_epoch: Epoch,
    },
    Fields {
        key: NodeKey,
        snapshot: Box<crate::style::NodeFieldsSnapshot>,
    },
    RootSize(crate::style::RootSize),
    TextField {
        key: NodeKey,
        field: crate::style::TextFieldUndo,
        old_epoch: Epoch,
    },
    Leaf {
        key: NodeKey,
        epoch: Epoch,
    },
    Epoch {
        key: NodeKey,
        old_epoch: Epoch,
    },
    /// The height of a root's page.
    Page(NodeKey, Option<Option<LayoutUnit>>),
    Reparent(Box<ReparentUndo>),
    Remove(Box<RemoveUndo>),
    Observed {
        key: NodeKey,
        old: Option<Box<ObservedNode>>,
    },
    ObservedHeader {
        key: NodeKey,
        parent_epoch: Epoch,
        parent_run: u64,
    },
    /// The mark of a box whose record the turn had not saved when it changed the mark.
    Held {
        key: NodeKey,
        old: observe::Held,
    },
    AcceptedRoot {
        key: NodeKey,
        old: Option<Box<(SpaceId, Solver, FragmentId)>>,
    },
    PatchedLive {
        key: NodeKey,
        old: Option<Box<(FragmentId, Vec<NodeKey>)>>,
    },
    /// The held boundary answers with another fragment than this one, on the same chain.
    PatchedFragment(NodeKey, FragmentId),
    /// A `PatchedLive` record part of the way through its rollback: the boundary has
    /// its fragment back, and is counted again on as many of these boxes, from the
    /// first, as its entry's chain holds.
    PatchedChain(Box<(NodeKey, Vec<NodeKey>)>),
    AcceptedLegacy(Option<FragmentId>),
    Calculation(CalcId, Use),
    Cached(NodeKey),
    /// A resize of an earlier turn, recorded in this one: it waits again.
    Recorded(Box<deferred::Resize>),
}

const _: () = assert!(core::mem::size_of::<TxnUndo>() <= 40);

impl TxnUndo {
    pub(crate) fn release(self, arena: &FragmentArena) {
        match self {
            TxnUndo::Observed {
                old: Some(mut obs), ..
            } => obs.release_all(arena),
            TxnUndo::Remove(rm) => {
                if let Some(mut obs) = rm.observed {
                    obs.release_all(arena);
                }
                if let Some((s, _, f)) = rm.accepted_root {
                    arena.release_space(s);
                    arena.release(f);
                }
            }
            TxnUndo::AcceptedRoot {
                old: Some(root), ..
            } => {
                let (s, _, f) = *root;
                arena.release_space(s);
                arena.release(f);
            }
            TxnUndo::PatchedLive { old: Some(old), .. } => arena.release(old.0),
            TxnUndo::Recorded(resize) => resize.release(arena),
            TxnUndo::AcceptedLegacy(Some(f)) | TxnUndo::PatchedFragment(_, f) => arena.release(f),
            _ => {}
        }
    }
}

/// The records one chunk of a turn's list holds.
const CHUNK: usize = 64;

/// The levels a revalidation walks above a box for one charge, and the boxes of a held
/// boundary's chain a commit or a rollback takes back or puts back for one record.
/// Each of the six charged walks keeps its place across the checkpoint, so none
/// grows a poll with the depth of the tree; a refusal of the chain is one walk with
/// no charge, in the poll that asks the root (LLP 1186 §3.4). A tree less deep takes
/// no charge for a walk.
pub(crate) const LEVELS: usize = 64;

/// A list a turn grows with the boxes it touches, written in chunks of `CHUNK`: a record
/// pushed moves none before it, and the list takes and gives back its room a chunk at a
/// time whatever the turn's size (LLP 1186 §3.3).
pub(crate) struct Chunked<T> {
    full: Vec<Vec<T>>,
    top: Vec<T>,
}
impl<T> Default for Chunked<T> {
    fn default() -> Self {
        Self {
            full: Vec::new(),
            top: Vec::new(),
        }
    }
}
impl<T> Chunked<T> {
    #[inline(never)]
    pub(crate) fn push(&mut self, value: T) {
        if self.top.len() == CHUNK {
            let full = core::mem::replace(&mut self.top, Vec::with_capacity(CHUNK));
            self.full.push(full);
        }
        self.top.push(value);
    }
    #[inline(never)]
    pub(crate) fn pop(&mut self) -> Option<T> {
        if self.top.is_empty() {
            self.top = self.full.pop()?;
        }
        self.top.pop()
    }
    pub(crate) fn last_mut(&mut self) -> Option<&mut T> {
        match self.top.is_empty() {
            true => self.full.last_mut()?.last_mut(),
            false => self.top.last_mut(),
        }
    }
    fn iter(&self) -> impl Iterator<Item = &T> {
        self.full.iter().flatten().chain(&self.top)
    }
    pub(crate) fn len(&self) -> usize {
        self.full.len() * CHUNK + self.top.len()
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.top.is_empty() && self.full.is_empty()
    }
    /// An emptied list gives back the directory a bulk turn grew.
    fn settle(&mut self) {
        debug_assert!(self.is_empty());
        if self.full.capacity() > CHUNK {
            self.full = Vec::new();
            self.top = Vec::new();
        }
    }
}

#[derive(Default)]
pub(crate) struct TxnState {
    ending: Option<TxnEnd>,
    ancestor_undo: Option<Box<crate::style::AncestorUndo>>,
    pub(crate) validating: bool,
    pub(crate) active: bool,
    pub(crate) turn_begun: bool,
    pub(crate) flushed_since_turn: bool,
    pub(crate) dirty: Chunked<NodeKey>,
    other_dirty: bool,
    /// Whether a text with lines of its own changed, which has no source.
    new_lines: bool,
    pub(crate) dirty_set: NodeMarks,
    pub(crate) undo: Chunked<TxnUndo>,
    pub(crate) observed_saved: NodeMarks,
    pub(crate) roots_saved: NodeMarks,
    pub(crate) patched_saved: NodeMarks,
    pub(crate) legacy_saved: bool,
    pub(crate) removed_on_commit: Vec<NodeKey>,
    /// The calculation table's length when the turn began: what a rollback cuts it to.
    pub(crate) calculations: usize,
    /// An insertion undoes the new box's fields and observations. A reused
    /// slot lies below the original length, so remember its new generation.
    initial_slots: usize,
    recycled: NodeMarks,
    /// Boxes of layouts that lost their root, until a revalidation reports them.
    pub(crate) retired: Vec<SceneKey>,
    /// The walk that finds them: a stack of the fragments and child lists still to
    /// read, above the root each walk holds a reference to.
    pub(crate) retiring: Vec<Retiring>,
    /// A removal in progress, before or after detaching the box.
    removing: Option<Removing>,
    /// A boundary's newly solved layout that changed its parent summary. The
    /// parent can take it from cache in this flush with the very same child observations.
    /// A change that goes up a chain adds a box a level: the table grows a page at a
    /// time, and no poll moves what it holds.
    pub(crate) isolated: crate::pages::Pages<u64>,
    pub(crate) scratch_heap: BinaryHeap<(usize, NodeKey)>,
    scratch_queued: NodeMarks,
    /// Empty between replays.
    pub(crate) scratch_answers: Vec<ObservedEntry>,
    /// A box known to be isolated, if it is the next one read. Its walk to the root is the
    /// rest of the walk made for the box below it. That box's run wrote no record above
    /// itself, and the epoch the edit gave this box is read only in the step from below.
    /// With `true` its height follows the box below, which changed its own: it is not laid
    /// out alone, and the box above it is next.
    walked: Option<(NodeKey, bool)>,
    /// The box that an edit reached from a child marked `Missed::Unmatched`.
    pub(crate) over_gap: Option<NodeKey>,
    as_wide: AsWide,
    /// Whether the boxes around the one asked last are known to be as wide as before only if it
    /// gives its recorded answers again.
    by_answers: bool,
    /// The charges of the widths asked for `as_wide`.
    pub(crate) spent_alone: u32,
    /// A box got another parent in this turn, or lost its own.
    moved: bool,
    /// The turn's fragments begin here: each gets the next id, and none is used again.
    first_made: FragmentId,
    /// The fragments of the last turn, if a rollback undid it.
    #[cfg(debug_assertions)]
    pub(crate) undone: Option<core::ops::Range<FragmentId>>,
    /// The lengths of `forgotten` and `edited` before the turn.
    #[cfg(debug_assertions)]
    notes: [usize; 2],
    /// Frames of this turn recorded what they asked while the fast run around them waits.
    pub(crate) framed: bool,
    /// The boxes handed over in the turn, each with a layout it got and the run that made that,
    /// in the order of the layouts.
    pub(crate) handed_over: Vec<(NodeKey, FragmentId, u64)>,
    /// Transient partial multi-question prefix matches during one revalidation pass.
    pub(crate) pending_obs: pending::PendingQuestions,
    /// The last run before the turn.
    pub(crate) run_before: u64,
}

/// Whether the boxes whose widths were read without records are as wide as before the edit.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AsWide {
    /// They are not, or the turn does not ask.
    #[default]
    No,
    /// They are not, up to a box that this one asked. Its climb asks the others once it is here.
    From(NodeKey),
    Ask,
    Yes,
}

pub(crate) enum Retiring {
    Held(FragmentId),
    Fragment(FragmentId),
    Children(crate::child_list::Released),
    /// A held boundary, forgotten once the fragment it answered with has been read.
    Boundary(NodeKey),
}

impl Retiring {
    /// Drops one part of a walk unread.
    pub(crate) fn release(self, arena: &FragmentArena) {
        if let Self::Held(root) = self {
            arena.release(root);
        }
    }
}

struct Removing {
    phase: Removal,
    given_heights: crate::leaf::GivenHeights,
}

enum Removal {
    Reading {
        key: NodeKey,
        at: NodeKey,
        next: usize,
    },
    Detached(Box<RemoveUndo>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TxnEnd {
    Commit,
    Rollback(usize),
}

// Reuse small turn buffers. A retirement can still be waiting for its next receipt.
const KEPT: usize = 64;

fn release_empty<T>(buffer: &mut Vec<T>) {
    if buffer.is_empty() && buffer.capacity() > KEPT {
        *buffer = Vec::new();
    }
}

impl TxnState {
    /// Leaves an unfinished removal as a record of the turn, for its job's retirement.
    pub(crate) fn abandon_removal(&mut self) {
        if let Some(Removing {
            phase: Removal::Detached(undo),
            ..
        }) = self.removing.take()
        {
            self.undo.push(TxnUndo::Remove(undo));
        }
    }
    /// Whether the turn still has to save the record of `key`, once.
    fn saves_observed(&mut self, key: NodeKey) -> bool {
        self.active && !self.inserted(key) && self.observed_saved.insert(key)
    }
    /// Whether a rollback needs one field of the record of `key` that changes alone. A record saved
    /// later in the turn has the new value, and is put back before the old one.
    fn saves_observed_field(&self, key: NodeKey) -> bool {
        self.active && !self.inserted(key) && !self.observed_saved.contains(&key)
    }
    fn inserted(&self, key: NodeKey) -> bool {
        key.index as usize >= self.initial_slots || self.recycled.contains(&key)
    }
    /// Whether the turn has edited nothing but one text that breaks its own lines, and that once.
    #[cfg(debug_assertions)]
    fn edits_one_text(&self) -> bool {
        use TxnUndo::{Fields, Insert, Leaf, Remove, Reparent, TextField};
        let undo = self.undo.full.iter().flatten().chain(&self.undo.top);
        let mut edits = undo.filter(|undo| {
            matches!(
                undo,
                Fields { .. }
                    | Insert { .. }
                    | Leaf { .. }
                    | Remove(_)
                    | Reparent(_)
                    | TextField { .. }
            )
        });
        matches!(edits.next(), Some(TextField { .. })) && edits.next().is_none()
    }
    /// The cache of `key` gets an answer that the turn may not record. A rollback has to empty the
    /// cache: an edit that leaves a text's size changes no epoch above the text, so the answer
    /// would still hold.
    pub(crate) fn note_cached(&mut self, key: NodeKey) {
        if self.active && !self.inserted(key) {
            self.undo.push(TxnUndo::Cached(key));
        }
    }
    /// Whether a rollback needs the earlier fields of `key`. Not for a box of this turn, unless
    /// its parent went: that parent comes back with the counts the box gave it then.
    fn saves_fields(&self, key: NodeKey) -> bool {
        self.active && (self.moved || !self.inserted(key))
    }

    fn mark_dirty(&mut self, node: NodeKey) {
        self.other_dirty = true;
        self.queue(node);
    }
    fn queue(&mut self, node: NodeKey) {
        if self.dirty_set.insert(node) {
            self.dirty.push(node);
        }
    }

    pub(crate) fn reclaim_marks(&mut self, arena: &FragmentArena) {
        for marks in [
            &mut self.scratch_queued,
            &mut self.dirty_set,
            &mut self.recycled,
            &mut self.observed_saved,
            &mut self.roots_saved,
            &mut self.patched_saved,
        ] {
            marks.reclaim(arena);
        }
        self.pending_obs.retire(arena);
    }

    /// The run that made `layout`, of a box handed over in this turn.
    pub(crate) fn recorded_at_once(&self, layout: FragmentId) -> Option<u64> {
        let at = self.handed_over.binary_search_by_key(&layout, |h| h.1);
        at.ok().map(|at| self.handed_over[at].2)
    }

    fn clear(&mut self) {
        debug_assert!(self.undo.is_empty());
        self.ending = None;
        self.validating = false;
        self.undo.settle();
        self.dirty.settle();
        self.other_dirty = false;
        self.new_lines = false;
        self.removed_on_commit.clear();
        release_empty(&mut self.removed_on_commit);
        release_empty(&mut self.retired);
        release_empty(&mut self.retiring);
        if self.scratch_heap.capacity() > KEPT {
            self.scratch_heap = BinaryHeap::new();
        }
        self.pending_obs.clear(KEPT);
        self.legacy_saved = false;
        self.active = false;
        self.moved = false;
        self.framed = false;
        self.handed_over.clear();
        release_empty(&mut self.handed_over);
        self.turn_begun = false;
        // A revalidation's end and a rollback's beginning gave the table to the arena.
        debug_assert!(self.isolated.is_empty());
        self.flushed_since_turn = false;
    }
}

impl crate::job::JobState {
    pub(crate) fn discard_node_caches(&mut self, key: NodeKey) {
        self.leaf_memos.remove(&key);
        self.declined.remove(&key);
        // A flex or grid item's anonymous text box has no removal record of its own.
        for node in [key, key.anonymous_text()] {
            self.caches.remove(&node);
            self.inline_cache.evict_node(node, &self.arena);
            self.arena.clear_natural(&node);
        }
    }
}

impl LayoutJob {
    fn clear_txn(&mut self) {
        if let Some(removed) = &mut self.tree.removed {
            removed.clear();
            release_empty(removed);
        }
        if self.writes.is_empty() && self.writes.capacity() > KEPT {
            self.writes = alloc::collections::VecDeque::new();
        }
        self.state.txn.clear();
        self.state.txn.run_before = self.state.pass_serial;
        self.tree.clear_shared_dependencies();
        if let Some(table) = &mut self.tree.leaves {
            table.clear_saved(KEPT);
        }
    }
    /// Hands the answers a revalidation kept for the boxes above them to the arena,
    /// which frees them a page a step: boxes whose keys share no page hold a page
    /// each, and no call frees them all (LLP 1186 §3.3).
    pub(crate) fn retire_isolated(&mut self) {
        core::mem::take(&mut self.state.txn.isolated).retire(&self.state.arena);
    }
    pub fn intern_calc(&mut self, expr: CalcExpression) -> CalcId {
        finished!(self, "intern_calc", "turn", "batch of writes", "layout");
        let added = self.tree.calc.insert(expr);
        self.interned(added)
    }

    /// Adds `added` to a length, whose own pixels count as no less than `least`. `auto` counts
    /// as none, and a sizing keyword stays as it is.
    pub fn add_length(
        &mut self,
        value: LengthValue,
        added: LayoutUnit,
        least: LayoutUnit,
    ) -> LengthValue {
        finished!(self, "add_length", "turn", "batch of writes", "layout");
        let calc = &self.tree.calc;
        let own = match value {
            _ if added == LayoutUnit::ZERO => return value,
            LengthValue::Px(_) => resolve_length(value, None, calc).ok().flatten(),
            LengthValue::Calc(id) if calc.get(id).fraction.is_infinite() => {
                let sum = self.tree.calc.add_to_comparison(id, added, least);
                return LengthValue::Calc(self.interned(sum));
            }
            _ => None,
        };
        let mut sum = match value.sum(calc) {
            Some(sum) => sum,
            None if value.is_auto() => CalcExpression::default(),
            None => return value,
        };
        sum.px = own.map_or(sum.px, |own| own.max(least).to_f64()) + added.to_f64();
        // Single precision holds no 1/64 px from 262,144 px on.
        match LengthValue::Px(sum.px as f32) {
            px if px.sum(calc) == Some(sum) => px,
            _ => LengthValue::Calc(self.intern_calc(sum)),
        }
    }

    /// Intern a general CSS calculation or comparison tree (`min()`, `max()`, `clamp()`).
    pub fn intern_calc_value(&mut self, value: crate::CalcValue) -> CalcId {
        finished!(self, "intern_calc", "turn", "batch of writes", "layout");
        let added = self.tree.calc.insert_value(value);
        self.interned(added)
    }
}

impl crate::job::JobState {
    /// Whether this is the first time in the turn.
    pub(crate) fn save_observed_for_txn(&mut self, key: NodeKey) -> bool {
        if !self.txn.saves_observed(key) {
            return false;
        }
        let obs = self.caches.observation(&key);
        let old = obs.map(|o| Box::new(o.clone_retaining(&self.arena)));
        self.txn.undo.push(TxnUndo::Observed { key, old });
        true
    }
}

impl LayoutJob {
    fn save_accepted_root_for_txn(&mut self, key: NodeKey) {
        if !self.state.txn.active || !self.state.txn.roots_saved.insert(key) {
            return;
        }
        let old = self
            .state
            .accepted_roots
            .get(&key)
            .copied()
            .map(|(s, sol, f)| {
                self.state.arena.retain_space(s);
                self.state.arena.retain(f);
                Box::new((s, sol, f))
            });
        self.state.txn.undo.push(TxnUndo::AcceptedRoot { key, old });
    }

    fn save_patched_for_txn(&mut self, key: NodeKey) {
        if !self.state.txn.active || !self.state.txn.patched_saved.insert(key) {
            return;
        }
        let old = self.state.patched_live.get(&key).map(|(f, chain)| {
            self.state.arena.retain(*f);
            Box::new((*f, chain.clone()))
        });
        self.state.txn.undo.push(TxnUndo::PatchedLive { key, old });
    }

    /// Records the fragment a held boundary answers with, and counts the boundary on
    /// every box above it. The entry is made before the walk and a box joins its chain
    /// as it is counted, so a walk abandoned at a checkpoint leaves an entry whose chain
    /// is the boxes counted: the rollback that follows takes back those and no others.
    /// `WALK`: each caller has its own copy, which the compiler then inlines.
    async fn record_patched_live<const WALK: bool>(
        &mut self,
        node: NodeKey,
        frag: FragmentId,
        mut parent: Option<NodeKey>,
        slices: &LayoutCheckpoints,
    ) {
        self.state.arena.retain(frag);
        if let Some((live, _)) = self.state.patched_live.get_mut(&node) {
            let undo = TxnUndo::PatchedFragment(node, core::mem::replace(live, frag));
            let txn = &mut self.state.txn;
            match txn.active && !txn.patched_saved.contains(&node) {
                true => txn.undo.push(undo),
                false => undo.release(&self.state.arena),
            }
            return;
        }
        self.save_patched_for_txn(node);
        self.state.patched_live.insert(
            node,
            (frag, Vec::with_capacity(usize::from(parent.is_some()) * 8)),
        );
        let mut walked = 0;
        while let Some(p) = parent {
            *self.state.patched_above.get_or_insert_with(p, || 0) += 1;
            self.state
                .patched_live
                .get_mut(&node)
                .expect("the entry made above")
                .1
                .push(p);
            parent = self
                .state
                .caches
                .observation(&p)
                .and_then(|obs| obs.parent());
            walked += 1;
            if walked % LEVELS == 0 {
                slices.charge().await;
            }
        }
    }

    /// Takes the held boundary `key` off `LEVELS` more of the boxes it is counted on, from
    /// the top of its chain, and forgets it once it is counted on none; whether it is
    /// forgotten. A box leaves the chain as its count is taken back, so the entry holds
    /// the boxes still counted at every return.
    pub(super) fn forget_patched(&mut self, key: NodeKey) -> bool {
        let state = &mut self.state;
        let Some((_, chain)) = state.patched_live.get_mut(&key) else {
            return true;
        };
        for _ in 0..LEVELS {
            let Some(above) = chain.pop() else {
                break;
            };
            if let Some(count) = state.patched_above.get_mut(&above) {
                *count -= 1;
                if *count == 0 {
                    state.patched_above.remove(&above);
                }
            }
        }
        if !chain.is_empty() {
            return false;
        }
        let (fragment, _) = state.patched_live.remove(&key).expect("read above");
        state.arena.release(fragment);
        true
    }

    async fn consume_patched_live(&mut self, consumed: Vec<NodeKey>, slices: &LayoutCheckpoints) {
        for (i, key) in consumed.into_iter().enumerate() {
            if i % 32 == 0 {
                slices.charge().await;
            }
            if self.state.patched_live.contains_key(&key) {
                self.save_patched_for_txn(key);
                while !self.forget_patched(key) {
                    slices.charge().await;
                }
            }
        }
    }

    fn save_legacy_accepted_for_txn(&mut self) {
        if !self.state.txn.active || self.state.txn.legacy_saved {
            return;
        }
        self.state.txn.legacy_saved = true;
        if let Some(id) = self.state.accepted {
            self.state.arena.retain(id);
        }
        self.state
            .txn
            .undo
            .push(TxnUndo::AcceptedLegacy(self.state.accepted));
    }

    fn ensure_txn_turn(&mut self) {
        if !self.state.txn.turn_begun || self.state.txn.flushed_since_turn {
            let turn = self.tree.begin_turn();
            self.state.memos_from = self.state.memos_from.min(turn);
            self.state.txn.turn_begun = true;
            self.state.txn.flushed_since_turn = false;
        }
    }

    /// Before an edit: the records of a root that waits to settle tell it where to stop. Once the
    /// turn has resized a root it is too late for them, and the turn lays the root out whole.
    fn settle_before_edit(&mut self) {
        let txn = &mut self.state.txn;
        if txn.active && !txn.turn_begun && !self.state.deferred.roots.is_empty() {
            txn.active = false;
            self.settle();
            self.open_txn();
        }
    }

    /// Before the turn's edit of a box below a root.
    fn begin_edit(&mut self) {
        self.settle_before_edit();
        self.state.placed.get_mut().clear();
        self.asking().apply_waiting();
        self.ensure_txn_turn();
    }

    /// The same, where the edit changes what `node` holds and no other box.
    fn begin_edit_in(&mut self, node: NodeKey) {
        self.settle_before_edit();
        self.state.placed.get_mut().clear();
        self.asking().write_around(node);
        self.ensure_txn_turn();
    }

    /// Begin a transactional turn. All `txn_*` mutations and `txn_revalidate_roots`
    /// calls until `commit_txn` or `rollback_txn` can be undone in O(touched).
    pub fn begin_txn(&mut self) {
        finished!(self, "begin_txn", "layout");
        self.cancel();
        if self.state.deferred.settles_before_turn() {
            self.settle();
        }
        self.open_txn();
    }

    fn open_txn(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.assert_no_undone_layout();
            self.state.txn.notes = [self.state.forgotten.len(), self.state.edited.len()];
        }
        self.state.refused = None;
        self.state.txn.run_before = self.state.pass_serial;
        self.state.txn.active = true;
        self.state.txn.turn_begun = false;
        self.state.txn.flushed_since_turn = false;
        self.state.txn.calculations = self.tree.calc.expressions.len();
        self.state.txn.initial_slots = self.tree.slot_count();
        self.state.txn.first_made = self.state.arena.next_id();
    }

    /// Report every box of an accepted layout whose root is one no longer, reading
    /// each held boundary's live fragment. No root's receipt would name them. The
    /// walk is queued here, holding the root, and made by `retire_one`.
    fn retire_layout(&mut self, root: FragmentId) {
        self.state.arena.retain(root);
        let walk = [Retiring::Held(root), Retiring::Fragment(root)];
        self.state.txn.retiring.extend(walk);
    }

    /// Reads one fragment, or one chunk of 32 children, of the queued walks; whether
    /// there was one. A revalidation makes the walks before it reports the boxes and
    /// a commit before it ends; a rollback drops them, with `report` unset.
    pub(crate) fn retire_one(&mut self, report: bool) -> bool {
        match self.state.txn.retiring.pop() {
            None => return false,
            Some(Retiring::Held(root)) => self.state.arena.release(root),
            Some(_) if !report => (),
            Some(Retiring::Fragment(id)) => {
                let (key, inline, chunks) = self.state.arena.with(id, |f| {
                    let inline = f.children.inline_slice();
                    let ids = inline.unwrap_or_default();
                    let ids: [_; 4] = core::array::from_fn(|i| Some(ids.get(i)?.fragment));
                    let chunked = inline.is_none() && !f.children.is_empty();
                    let chunks = chunked.then(|| Retiring::Children(f.children.released()));
                    ((f.node, f.index), ids, chunks)
                });
                self.state.txn.retired.push(key);
                self.state.txn.retiring.extend(chunks);
                for child in inline.into_iter().flatten() {
                    self.retire_child(child);
                }
            }
            Some(Retiring::Children(mut children)) => {
                let chunk = children
                    .take_last_chunk()
                    .expect("a queued list has a chunk");
                if !children.is_empty() {
                    self.state.txn.retiring.push(Retiring::Children(children));
                }
                for child in chunk.iter() {
                    self.retire_child(child.fragment);
                }
            }
            Some(Retiring::Boundary(key)) => {
                self.save_patched_for_txn(key);
                if !self.forget_patched(key) {
                    self.state.txn.retiring.push(Retiring::Boundary(key));
                }
            }
        }
        true
    }

    /// Queues a child of a retired fragment. A box moved to another root is laid out
    /// there from nothing, so what a boundary of the retired layout held must not be
    /// compared with it.
    fn retire_child(&mut self, mut fragment: FragmentId) {
        let node = self.state.arena.with(fragment, |f| f.node);
        if let Some(&(live, _)) = self.state.patched_live.get(&node) {
            fragment = live;
            self.state.txn.retiring.push(Retiring::Boundary(node));
        }
        self.state.txn.retiring.push(Retiring::Fragment(fragment));
    }

    pub fn txn_insert(&mut self, parent: Option<NodeKey>, style: BoxStyle) -> NodeKey {
        self.txn_insert_shared(parent, alloc::rc::Rc::new(style))
    }

    /// As [`Self::txn_insert`], the box sharing a style other boxes may hold: the rows
    /// of a list are handed one.
    pub fn txn_insert_shared(
        &mut self,
        parent: Option<NodeKey>,
        style: alloc::rc::Rc<BoxStyle>,
    ) -> NodeKey {
        in_turn!(self, "txn_insert");
        self.begin_edit();
        self.use_calculations(|_, count| count(Use::Attached, Lengths::Box(&style)));
        let grew_slots = self.tree.will_grow_slots();
        let (undo_parent, undo_parent_epoch) = match parent {
            Some(p) => {
                if let Some(mark) = self.state.bookmarks.get_mut(&p) {
                    mark.changed(self.tree.children(p).len(), usize::MAX);
                }
                (p, self.tree.epoch(p))
            }
            None => (NO_NODE, Epoch(0)),
        };
        let txn = &mut self.state.txn;
        let key = self
            .tree
            .insert_box(parent, style, Some(&mut |anc| txn.mark_dirty(anc)));
        if self.state.txn.active {
            let displaced = if grew_slots {
                None
            } else {
                if (key.index as usize) < self.state.txn.initial_slots {
                    self.state.txn.recycled.insert(key);
                }
                if self.state.txn.removed_on_commit.is_empty() {
                    None
                } else {
                    // Removal advanced the generation once. Keep both generations out of overflow.
                    let old = NodeKey {
                        generation: key.generation - 1,
                        ..key
                    };
                    let cache = self.state.caches.remove(&old);
                    let memo = self.state.leaf_memos.remove(&old);
                    (cache.is_some() || memo.is_some()).then(|| Box::new((old, cache, memo)))
                }
            };
            self.state.txn.undo.push(TxnUndo::Insert {
                key,
                grew_slots,
                displaced,
                parent: undo_parent,
                parent_epoch: undo_parent_epoch,
            });
        }
        self.state.txn.mark_dirty(key);
        if let Some(p) = parent {
            self.state.txn.mark_dirty(p);
        }
        key
    }

    fn save_fields(&mut self, key: NodeKey, touches_parent: bool) {
        if !self.state.txn.saves_fields(key) {
            return;
        }
        let parent_epoch = if touches_parent {
            self.tree.parent(key).map(|p| (p, self.tree.epoch(p)))
        } else {
            None
        };
        let snapshot = Box::new(self.tree.snapshot_fields(key, parent_epoch));
        self.state.txn.undo.push(TxnUndo::Fields { key, snapshot });
    }

    /// Boxes whose layouts have old baselines count as restyled, so that no patch takes those from
    /// their earlier layouts. A resumed column reads its items' baselines again.
    fn lay_out_read_anew(&mut self) {
        while let Some(node) = self.tree.read_anew.pop() {
            self.save_fields(node, false);
            self.tree.touch_style(node);
            self.state.txn.mark_dirty(node);
        }
    }

    pub fn txn_set_style(&mut self, key: NodeKey, style: BoxStyle) {
        self.txn_set_shared_style(key, alloc::rc::Rc::new(style));
    }

    /// As [`Self::txn_set_style`] for a root of which only the size changes, in pixels before and
    /// after. The rest of its style is neither compared nor copied. `false` changes nothing: the
    /// caller then sets a whole style. The resizes that wait are recorded when the next one is laid
    /// out, as where only the root's space changes.
    #[must_use]
    pub fn txn_resize_root(&mut self, key: NodeKey, size: [f32; 2]) -> bool {
        in_turn!(self, "txn_resize_root");
        let size = size.map(crate::style::LengthValue::Px);
        if !self.tree.resizes_in_place(key, size) {
            return false;
        }
        if self.tree.style(key).size == size {
            return true;
        }
        self.ensure_txn_turn();
        // What resumes from a bookmark does not ask for which size of the box it was made.
        self.state.bookmarks.remove(&self.state.arena, &key);
        let before = self.tree.resize_root(key, size);
        if self.state.txn.saves_fields(key) {
            self.state.txn.undo.push(TxnUndo::RootSize(before));
        }
        self.state.txn.mark_dirty(key);
        true
    }

    /// As [`Self::txn_set_style`], the box sharing a style other boxes may hold.
    pub fn txn_set_shared_style(&mut self, key: NodeKey, style: alloc::rc::Rc<BoxStyle>) {
        if *self.tree.style(key) == *style {
            return;
        }
        in_turn!(self, "txn_set_style");
        self.state.placed.get_mut().clear();
        // The next layout of the box replaces what waits to be recorded in it, but not for a text
        // that the edit marks.
        let deferred = &self.state.deferred;
        if !deferred.roots.contains(&key) && deferred.waiting.iter().all(|r| r.root != key)
            || self.tree.reads_otherwise(key, &style)
        {
            self.settle_before_edit();
            self.asking().apply_waiting();
        }
        let observed = self.state.caches.observation(&key);
        let placed_by = observed.and_then(|o| o.parent());
        let prev_size = observed
            .and_then(|o| o.accepted())
            .map(|fid| self.state.arena.with(fid, |f| f.size));
        self.ensure_txn_turn();
        self.state
            .bookmarks
            .restyle(&self.state.arena, &self.tree, key, &style);
        self.use_calculations(|tree, count| {
            count(Use::Attached, Lengths::Box(&style));
            count(Use::Detached, Lengths::Box(tree.style(key)));
        });
        // An item with new lines or spans can move the others and change the implicit tracks, as
        // can a positioned child that becomes an item, and one with a new alignment can take or
        // leave the grid's baseline. Its grid counts as restyled, so that no patch keeps the cells
        // and baselines of its earlier layout.
        let in_grid = |s: &BoxStyle| {
            let item = &s.grid_item;
            (in_flow(s), item.placement, item.align_self, s.align_self)
        };
        if in_grid(self.tree.style(key)) != in_grid(&style) {
            if let Some(grid) = self.tree.parent(key) {
                self.save_fields(grid, false);
                self.tree.touch_style(grid);
            }
        }
        if style.display == Display::None {
            self.leaves_containing_blocks(key);
        }
        let shown = self.tree.style(key).display == Display::None && style.display != Display::None;
        let in_lines = |s: &BoxStyle| observe::has_no_record(Solver::Block, s);
        let no_box = |s: &BoxStyle| s.display == Display::Contents;
        let holds = |s: &BoxStyle| (s.display.child_solver(), in_lines(s), no_box(s));
        if holds(self.tree.style(key)) != holds(&style) {
            self.forget_spans(self.tree.children(key).to_vec());
        }
        self.save_fields(key, true);
        let txn = &mut self.state.txn;
        let change = self.tree.set_shared_style_inner(
            key,
            style,
            prev_size,
            Some(&mut |anc| txn.mark_dirty(anc)),
        );
        self.lay_out_read_anew();
        if change != crate::style::StyleChangeKind::SelfOnly {
            self.child_changed(key);
        }
        // Nothing asks a span again, but its parent or its old containing block can go on under the
        // number of the run in its record.
        if children::is_in_lines(&self.tree, key) {
            self.forget_parent_run(key);
        }
        if change != crate::style::StyleChangeKind::PlacementOnly {
            self.state.txn.mark_dirty(key);
        }
        if change != crate::style::StyleChangeKind::SelfOnly {
            if let Some(p) = self.tree.parent(key) {
                self.state.txn.mark_dirty(p);
                // A static parent passes an absolute box through unchanged. The
                // containing block reads its offsets and must place it again
                // even if both boxes return their previous sizes.
                if matches!(
                    self.tree.style(key).position,
                    Position::Absolute | Position::Fixed
                ) {
                    if let Some(owner) = placed_by.filter(|&owner| owner != p) {
                        self.state.txn.mark_dirty(owner);
                    }
                }
            }
        }
        // The page's height can have changed while the box was hidden.
        if shown {
            self.mark_all_page_readers(key);
        }
        if self.tree.style(key).is_image_of_auto_width() {
            self.mark_around_filling_image(key);
        }
    }

    pub fn txn_set_leaf(&mut self, key: NodeKey, source: Option<alloc::rc::Rc<dyn MeasureLeaf>>) {
        #[cfg(debug_assertions)]
        if !self.tree.has_source(key, source.as_ref()) {
            in_turn!(self, "txn_set_leaf");
        }
        self.begin_edit_in(key);
        self.state.bookmarks.remove(&self.state.arena, &key);
        // One that filled its width before was laid out at a given one, on record around it.
        let can_begin_to_fill =
            self.tree.style(key).is_image_of_auto_width() && !self.fills_its_width(key);
        // Its epoch tells it from the memo of the new source: see `keeps_widths`.
        if self.tree.epoch(key) == self.tree.turn() {
            self.state.leaf_memos.remove(&key);
        }
        // Replacing a source can withdraw the guarantee under which flex reused
        // its natural answer as final. Its parent must establish a new contract.
        let prior = self.tree.measured_leaf(key);
        let sources = [prior, source.as_ref()];
        let follows_offer = sources.map(|s| s.is_some_and(|s| !s.natural_block_is_final()));
        let contract_changed =
            (sources.iter().all(Option::is_some)).then(|| follows_offer[0] != follows_offer[1]);
        // A posted replacement under the same contract changes only the source and epoch.
        if contract_changed == Some(false) && self.state.txn.active && !self.state.txn.inserted(key)
        {
            let epoch = self.tree.epoch(key);
            assert!(self.tree.leaves.as_mut().unwrap().save(key));
            self.state.txn.undo.push(TxnUndo::Leaf { key, epoch });
            self.state.txn.queue(key);
        } else {
            self.save_fields(key, true);
            self.state.txn.mark_dirty(key);
        }
        let local_only = self.tree.replace_measured_leaf_local(key, source);
        if contract_changed == Some(true) {
            if let Some(p) = self.tree.parent(key) {
                self.state.bookmarks.remove(&self.state.arena, &p);
            }
        }
        if !local_only || follows_offer[0] != follows_offer[1] {
            self.changed_leaf_membership(key, follows_offer);
        }
        if can_begin_to_fill {
            self.mark_around_filling_image(key);
        }
    }

    /// Update a node's inline `TextStyle` inside a turn, recording undo state.
    pub fn txn_set_text_style(&mut self, key: NodeKey, mut style: TextStyle) {
        style.font.font = style.font.font.at_size(style.font.size);
        if *self.tree.text_style(key) == style {
            return;
        }
        in_turn!(self, "txn_set_text_style");
        self.begin_edit_in(key);
        self.use_calculations(|tree, count| {
            count(Use::Attached, Lengths::Text(&style));
            count(Use::Detached, Lengths::Text(tree.text_style(key)));
        });
        self.state.bookmarks.remove(&self.state.arena, &key);
        self.state.leaf_memos.remove(&key);
        if self.state.txn.saves_fields(key) {
            if !self.tree.has_measured_leaf(key) {
                self.state.txn.undo.push(TxnUndo::TextField {
                    key,
                    field: crate::style::TextFieldUndo::TextStyle(self.tree.stored_text_style(key)),
                    old_epoch: self.tree.epoch(key),
                });
            } else {
                self.save_fields(key, false);
            }
        }
        let txn = &mut self.state.txn;
        self.tree
            .set_text_style_inner(key, style, Some(&mut |anc| txn.mark_dirty(anc)));
        self.state.txn.mark_dirty(key);
    }

    /// Update a node's paragraph line-clamp limit inside a turn, recording undo state.
    pub fn txn_set_paragraph_limit(&mut self, key: NodeKey, limit: Option<core::num::NonZeroU32>) {
        if self.tree.paragraph_limit(key) == limit {
            return;
        }
        in_turn!(self, "txn_set_paragraph_limit");
        self.begin_edit_in(key);
        self.state.bookmarks.remove(&self.state.arena, &key);
        self.state.leaf_memos.remove(&key);
        if self.state.txn.active && !self.state.txn.inserted(key) {
            self.state.txn.undo.push(TxnUndo::TextField {
                key,
                field: crate::style::TextFieldUndo::ParagraphLimit(self.tree.paragraph_limit(key)),
                old_epoch: self.tree.epoch(key),
            });
        }
        self.tree.set_paragraph_limit_local(key, limit);
        self.state.txn.mark_dirty(key);
    }

    /// Public for tests.
    pub fn txn_set_text(&mut self, key: NodeKey, text: String) {
        if self.tree.text(key) == text {
            return;
        }
        in_turn!(self, "txn_set_text");
        self.begin_edit_in(key);
        self.state.bookmarks.remove(&self.state.arena, &key);
        self.state.leaf_memos.remove(&key);
        if self.state.txn.saves_fields(key) {
            self.state.txn.undo.push(TxnUndo::TextField {
                key,
                field: crate::style::TextFieldUndo::Text(self.tree.stored_text(key)),
                old_epoch: self.tree.epoch(key),
            });
        }
        // Words in place of others, in a box of nothing else, are what another source is for a
        // text that a host measures. Beside other boxes they can become an item or stop being one.
        let had_words = self.state.txn.active
            && !self.state.txn.inserted(key)
            && self.tree.children(key).is_empty()
            && self.tree.style(key).display.child_solver() == Solver::Block
            && self.tree.has_non_collapsible_text(key);
        let txn = &mut self.state.txn;
        self.tree
            .set_text_inner(key, text, Some(&mut |anc| txn.mark_dirty(anc)));
        if had_words && self.tree.has_non_collapsible_text(key) {
            txn.new_lines = true;
            txn.queue(key);
        } else {
            txn.mark_dirty(key);
        }
    }

    /// The boxes that the turn has edited since the last layout and that are still in the tree.
    pub fn txn_edited(&self) -> impl Iterator<Item = NodeKey> + '_ {
        let edited = self.state.txn.dirty.iter().copied();
        edited.filter(|&key| self.tree.contains(key))
    }

    pub fn txn_reparent(&mut self, key: NodeKey, parent: NodeKey, index: usize) {
        in_turn!(self, "txn_reparent");
        self.begin_edit();
        let old_parent = self.tree.parent(key);
        let old_index = self.tree.child_index(key);
        if let (Some(old), Some(i)) = (old_parent, old_index) {
            if let Some(mark) = self.state.bookmarks.get_mut(&old) {
                mark.changed(
                    i.min(if old == parent { index } else { i }),
                    if old == parent {
                        i.max(index) + 1
                    } else {
                        usize::MAX
                    },
                );
            }
        }
        if old_parent != Some(parent) {
            self.state.txn.moved = true;
            // Another root may record its layouts, and it would reuse these answers.
            if !self.state.deferred.roots.is_empty() {
                self.drop_answers_below(key, true);
            }
            self.forget_parent_run(key);
            self.forget_spans(alloc::vec![key]);
            self.leaves_containing_blocks(key);
            if let Some(mark) = self.state.bookmarks.get_mut(&parent) {
                mark.changed(index, usize::MAX);
            }
        }
        let old_parent_epoch = old_parent.map(|p| self.tree.epoch(p));
        let new_parent_epoch = self.tree.epoch(parent);
        if self.state.txn.active {
            self.state
                .txn
                .undo
                .push(TxnUndo::Reparent(Box::new(ReparentUndo {
                    key,
                    old_parent,
                    old_index,
                    old_parent_epoch,
                    new_parent: parent,
                    new_parent_epoch,
                })));
        }
        // A box with a parent reads the page of its root. If it becomes a root again, its page is new.
        self.leave_page(key);
        if old_parent.is_none() && self.state.accepted_roots.contains_key(&key) {
            // A root given a parent: its layout as a root is retired, so that being a
            // root again later is a first layout and not a change from this one.
            self.save_accepted_root_for_txn(key);
            if let Some((space, _, fragment)) = self.state.accepted_roots.remove(&key) {
                self.retire_layout(fragment);
                self.state.arena.release_space(space);
                self.state.arena.release(fragment);
            }
        }
        let txn = &mut self.state.txn;
        self.tree
            .reparent_inner(key, parent, index, Some(&mut |anc| txn.mark_dirty(anc)));
        self.lay_out_read_anew();
        self.state.txn.mark_dirty(parent);
        if let Some(op) = old_parent {
            if op != parent {
                self.state.txn.mark_dirty(op);
            }
        }
        // The new page can have another height.
        if old_parent != Some(parent) {
            self.mark_all_page_readers(key);
        }
    }

    /// Takes `key` out of the tree; its children stay as boxes without a parent once
    /// `txn_remove_step` has orphaned them. Until that reports the removal complete, the
    /// job takes no other call. A box is removed by these calls alone: the interface has
    /// no call that removes one and runs to completion (LLP 1186 §3.3).
    pub fn txn_remove_begin(&mut self, key: NodeKey) {
        in_turn!(self, "txn_remove_begin");
        self.begin_edit();
        self.state.txn.removing = Some(Removing {
            phase: Removal::Reading {
                key,
                at: key,
                next: 0,
            },
            given_heights: Default::default(),
        });
    }

    /// Takes the height of its page from `key`, until the turn is undone.
    fn leave_page(&mut self, key: NodeKey) {
        if let Some(height) = self.tree.set_page(key, None) {
            if self.state.txn.active {
                (self.state.txn.undo).push(TxnUndo::Page(key, Some(height)));
            }
        }
    }

    fn detach_for_removal(&mut self, key: NodeKey) -> Box<RemoveUndo> {
        self.leave_page(key);
        // A box inside can go on elsewhere.
        if !self.tree.children(key).is_empty() {
            self.leaves_containing_blocks(key);
        }
        self.use_calculations(|tree, count| {
            count(Use::Detached, Lengths::Box(tree.style(key)));
            count(Use::Detached, Lengths::Text(tree.text_style(key)));
        });
        let parent = self.tree.parent(key);
        let mut crossed = Vec::new();
        let removed = self
            .tree
            .remove_one_capturing(key, &mut crossed, self.state.txn.active);
        self.state.bookmarks.remove(&self.state.arena, &key);
        if let (Some(p), Some(i)) = (parent, removed.index) {
            if let Some(mark) = self.state.bookmarks.get_mut(&p) {
                mark.changed(i, usize::MAX);
            }
        }
        let observed = self.state.caches.take_observation(&key);
        let accepted_root = self.state.accepted_roots.remove(&key);
        if let Some((_, _, fragment)) = accepted_root {
            self.retire_layout(fragment);
        }
        if let Some(p) = parent {
            self.state.txn.mark_dirty(p);
        }
        for anc in crossed {
            self.state.txn.mark_dirty(anc);
        }
        Box::new(RemoveUndo {
            removed,
            observed,
            accepted_root,
        })
    }

    /// Reads descendants, orphans children and rechecks measured leaves in
    /// batches of at most 64 each. Returns whether the removal is complete.
    pub fn txn_remove_step(&mut self) -> bool {
        finished!(self, "txn_remove_step", "turn", "removal");
        let Some(mut removing) = self.state.txn.removing.take() else {
            return true;
        };
        let mut undo = match removing.phase {
            Removal::Reading {
                key,
                ref mut at,
                ref mut next,
            } => {
                if !self
                    .tree
                    .given_heights_below(key, at, next, &mut removing.given_heights)
                {
                    self.state.txn.removing = Some(removing);
                    return false;
                }
                self.detach_for_removal(key)
            }
            Removal::Detached(undo) => undo,
        };
        for &c in self.tree.orphan_children(&mut undo.removed) {
            self.state.txn.moved = true;
            self.state.txn.mark_dirty(c);
        }
        if !undo.removed.orphaned()
            || !self
                .tree
                .recheck_orphans(&mut removing.given_heights, |node| {
                    self.state.txn.mark_dirty(node)
                })
        {
            removing.phase = Removal::Detached(undo);
            self.state.txn.removing = Some(removing);
            return false;
        }
        let key = undo.removed.key;
        if self.state.txn.active {
            self.state.txn.undo.push(TxnUndo::Remove(undo));
            self.state.txn.removed_on_commit.push(key);
        } else {
            self.state.discard_node_caches(key);
            if let Some(mut obs) = undo.observed {
                obs.release_all(&self.state.arena);
            }
            if let Some((s, _, f)) = undo.accepted_root {
                self.state.arena.release_space(s);
                self.state.arena.release(f);
            }
        }
        true
    }

    pub fn mark_dirty(&mut self, key: NodeKey) {
        finished!(self, "mark_dirty", "turn");
        self.settle_before_edit();
        self.mark_dirty_unchecked(key);
    }

    /// `mark_dirty` in a revalidation too.
    fn mark_dirty_unchecked(&mut self, key: NodeKey) {
        self.asking().apply_waiting();
        self.state.bookmarks.remove(&self.state.arena, &key);
        self.child_changed(key);
        self.state.txn.mark_dirty(key);
    }

    /// Marks what reads the height of the page in `root`.
    fn mark_all_page_readers(&mut self, root: NodeKey) {
        let mut walk = self.tree.page_walk(root);
        while self.mark_page_readers(&mut walk) {}
    }

    /// Marks more of what `walk` finds. Returns whether some can be left.
    #[cold]
    #[inline(never)]
    fn mark_page_readers(&mut self, walk: &mut PageWalk) -> bool {
        let mut room = 256;
        while let Some(node) = walk.next(&self.tree, &mut room) {
            self.mark_dirty_unchecked(node);
        }
        room == 0
    }

    /// Whether the image `node` of automatic width has a ratio alone.
    #[inline(never)]
    fn fills_its_width(&self, node: NodeKey) -> bool {
        (self.tree.measured_leaf(node))
            .and_then(|source| source.measure([None; 2]).ok())
            .is_some_and(|natural| natural.has_only_a_ratio(self.tree.style(node)))
    }

    /// Marks every box around the image `node` of automatic width if it has a ratio alone and so
    /// fills the width it is given. Its content width is zero, so a box as wide as its content can
    /// come out as before when it is asked without a width, while its layout at that width is
    /// another.
    #[cold]
    #[inline(never)]
    fn mark_around_filling_image(&mut self, mut node: NodeKey) {
        let fills = self.fills_its_width(node);
        while let Some(parent) = self.tree.parent(node).filter(|_| fills) {
            self.mark_dirty_unchecked(parent);
            node = parent;
        }
    }

    fn touch_local_with_undo(&mut self, key: NodeKey) {
        let old_epoch = self.tree.epoch(key);
        let turn = self.tree.turn();
        if old_epoch != turn {
            if self.state.txn.active {
                self.state.txn.undo.push(TxnUndo::Epoch { key, old_epoch });
            }
            self.tree.touch_local(key);
        }
    }
}

mod layout_job;
