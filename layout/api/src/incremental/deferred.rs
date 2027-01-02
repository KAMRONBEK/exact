//! An unbounded first layout skips observations below the root. The root settles
//! before an edit by laying out again in steps that record each answer.
//! A resize keeps what it would record until the next edit of a box below the root
//! (LLP 1186.006).
use super::*;
use crate::job::{Asking, ColdObs, JobState, MeasuredBy, Shared};
use crate::no_std_collections::{HashMap, HashSet};
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use core::num::NonZeroU64;
use core::ops::Range;
use exact_sort::SmallSort;

/// How many turns may lay a root out again while it waits to settle. Each can cost nine times what
/// it would in a settled root. Settling can cost more than several of them, so it waits for a few.
const EARLY_RESIZES: u8 = 2;

#[derive(Default)]
pub(crate) struct Deferred {
    /// Roots whose accepted layout recorded nothing below them.
    pub(crate) roots: Vec<NodeKey>,
    /// The root being laid out, where nothing below it changed: its cold pass waits.
    pub(crate) collecting: Option<NodeKey>,
    /// A root is being laid out where nothing below it changed, also once its pass records.
    pub(crate) resizes: bool,
    /// A box is handed over by a pass that waits, and its own runs record at once.
    pub(crate) beside_waiting: bool,
    /// While a resize that waited is recorded: the last run that its records can know of. What a
    /// later one asked was recorded at once, and stays.
    pub(crate) known: Option<u64>,
    /// While a resize that waited is recorded: its root, and the epoch the root had then. The turn
    /// can have given the root another style since, and what it asked before answers no question of
    /// its next layout.
    pub(crate) resized: Option<(NodeKey, Epoch)>,
    pub(crate) edits: Edits,
    /// The environment that the leaves answer in, if a driver tells it.
    env: Option<EnvRevision>,
    /// The environment changed or a turn was undone while a root waited to settle.
    disturbed: bool,
    /// The turns, from the first layout on, that laid out a root which then waited to settle.
    turns: u8,
    /// This turn is one more of them.
    laid_out: bool,
    /// A root that waits to settle is being laid out where nothing below it changed.
    pub(crate) early: bool,
    /// The root that settles: its pass takes nothing from the layout it replaces.
    pub(crate) settling: Option<NodeKey>,
    /// The boxes that the fast path declined in the first layout of a root that has not settled,
    /// some more than once.
    declined: Vec<NodeKey>,
    /// While a root settles, for each of those and for each box around one: the first declined box
    /// at or below it.
    framed: HashMap<NodeKey, NodeKey>,
    /// Resizes not recorded yet: one a root, and one more that the open turn made.
    pub(crate) waiting: Vec<Resize>,
    /// Which records of the last of them an edit left waiting, until the next resize.
    unwritten: Option<Box<Unwritten>>,
    /// The boxes that edits recorded since the last `release_recorded`.
    recorded: Vec<NodeKey>,
    /// Those that they recorded before it and whose old layouts still stand or are cached.
    former: Vec<Former>,
}

/// A box that an edit recorded before the last `release_recorded`.
struct Former {
    node: NodeKey,
    /// The layout that its record held then.
    layout: Option<FragmentId>,
    /// How many of the resizes that called it laid the box out anew.
    anew: u8,
}

/// The turns with an edit since the last resize, and those between that resize and one before.
/// They choose between two ways to the same boxes, so a rollback leaves them.
#[derive(Default)]
pub(crate) struct Edits([u8; 2]);
impl Edits {
    pub(crate) fn count(&mut self, resize: bool) {
        let [since, before] = &mut self.0;
        if !resize {
            *since = since.saturating_add(1);
        } else if *since > 0 {
            (*before, *since) = (*since, 0);
        }
    }
    /// Whether edits and resizes take turns. The next resize then replaces what this edit records,
    /// before another edit can use it.
    pub(crate) fn alternate(&self) -> bool {
        self.0 == [1, 1]
    }
}

/// What the last layout of a root at a new size asked of each box.
pub(crate) struct Resize {
    pub(crate) root: NodeKey,
    /// The layout the last pass gave the root. It holds the fragments of the records that
    /// do not hold their own.
    pub(crate) layout: FragmentId,
    /// Of earlier passes, those below a layout that the last pass reused.
    pub(crate) below: Vec<ColdObs>,
    /// Of the last pass.
    pub(crate) records: Vec<ColdObs>,
    /// The layouts that the last pass reused of those the pass before it can have made or reused,
    /// each with the place of its record. What `below` holds is below these. A `Vec` would make
    /// `Resize` larger than 128 bytes, and each move of it a call.
    reused: Box<[(FragmentId, usize)]>,
    /// The last pass counted its runs on from the start to the end.
    pub(crate) runs: Range<u64>,
    /// Its layouts that measured a box, if it handed one over. Otherwise an edit goes on past only
    /// a few boxes, which costs less than joining the runs.
    pub(crate) measured: Option<Vec<MeasuredBy>>,
    /// A rollback drops it.
    pub(crate) of_turn: bool,
    /// Whether an edit has written some of the records.
    edited: bool,
    /// The resize before this one, if an edit has written only some of its records. The next edit
    /// takes from it what `replace_records` keeps.
    earlier: Option<Box<Resize>>,
}

/// The records of a resize that still wait, by the box that asked.
#[derive(Default)]
struct Unwritten {
    /// The last record of a box, by its index, and of each record the one before it of the same
    /// box: a place in `Resize::records()` counted from one.
    last: Vec<u32>,
    before: Vec<u32>,
    /// How many records wait about a box, by its index.
    about: Vec<u32>,
    left: usize,
}

impl Unwritten {
    fn new(resize: &Resize) -> Self {
        let waiting = resize.records().filter(|rec| !rec.is_written());
        let boxes = waiting.map(|rec| rec.parent.index.max(rec.child.index) as usize + 1);
        let boxes = boxes.max().unwrap_or(0);
        let [mut last, mut about] = [alloc::vec![0; boxes], alloc::vec![0; boxes]];
        let mut before = Vec::with_capacity(resize.below.len() + resize.records.len());
        let mut left = 0;
        for list in [&resize.below, &resize.records] {
            for rec in list {
                if rec.is_written() {
                    before.push(0);
                    continue;
                }
                let [asker, child] = [rec.parent, rec.child].map(|node| node.index as usize);
                before.push(last[asker]);
                last[asker] = before.len() as u32;
                about[child] += 1;
                left += 1;
            }
        }
        Self {
            last,
            before,
            about,
            left,
        }
    }

    #[inline]
    fn holds_asked_by(&self, asker: NodeKey) -> bool {
        (self.last.get(asker.index as usize)).is_some_and(|&last| last != 0)
    }

    /// Takes out the records that `asker` asked, in order. It asked some that wait.
    fn take(&mut self, asker: NodeKey, taken: &mut Vec<u32>) {
        let from = taken.len();
        let mut at = core::mem::take(&mut self.last[asker.index as usize]);
        while at != 0 {
            taken.push(at - 1);
            at = self.before[at as usize - 1];
        }
        taken[from..].reverse();
    }
}

impl Resize {
    /// Every record. A box's answer comes after what it asked.
    pub(crate) fn records(&self) -> impl DoubleEndedIterator<Item = &ColdObs> {
        self.below.iter().chain(&self.records)
    }

    /// Every box whose cache a layout of these passes can be in, some of them more than once. An
    /// unchanged box may have no record of its own, though what it asked has.
    fn boxes(&self) -> impl Iterator<Item = NodeKey> + '_ {
        self.records().flat_map(|rec| [rec.parent, rec.child])
    }

    pub(super) fn release(&self, arena: &FragmentArena) {
        debug_assert!(self.earlier.is_none());
        arena.release(self.layout);
        for rec in self.records().filter(|rec| rec.held) {
            arena.release(rec.fragment);
        }
    }
}

/// A set of runs, most of them of the pass that numbered `runs`.
pub(crate) struct Runs {
    runs: Range<u64>,
    /// Those in `runs`, one flag each, from the first insertion on: an edit seldom has any.
    new: Vec<bool>,
    /// A box laid out again in the space of its last layout keeps that run's number.
    old: HashSet<u64>,
}

impl Runs {
    pub(crate) fn of(runs: Range<u64>) -> Self {
        Self {
            runs,
            new: Vec::new(),
            old: HashSet::new(),
        }
    }

    /// The place of the flag of a run in `runs`, and past the end that of any other.
    fn at(&self, run: u64) -> usize {
        usize::try_from(run.wrapping_sub(self.runs.start + 1)).unwrap_or(usize::MAX)
    }

    #[inline]
    pub(crate) fn insert(&mut self, run: u64) {
        let at = self.at(run);
        match self.new.get_mut(at) {
            Some(new) => *new = true,
            None => self.insert_apart(run),
        }
    }

    /// Inserts the first run of the pass, or one of another.
    #[inline(never)]
    fn insert_apart(&mut self, run: u64) {
        if self.runs.start < run && run <= self.runs.end {
            // Zeroed memory costs more to ask for than to fill, short as the list is.
            let runs = self.runs.end - self.runs.start;
            self.new.resize(runs as usize, false);
            let at = self.at(run);
            self.new[at] = true;
        } else {
            self.old.insert(run);
        }
    }

    pub(crate) fn contains(&self, run: u64) -> bool {
        match self.new.get(self.at(run)) {
            Some(&new) => new,
            None => self.old.contains(&run),
        }
    }
}

impl Deferred {
    /// Whether this pass follows one not recorded yet. It then asks as if nothing were
    /// recorded, so what it records is complete.
    #[inline]
    pub(crate) fn over_waiting(&self) -> bool {
        self.collecting.is_some() && !self.waiting.is_empty()
    }

    /// The roots that wait will settle as if nothing below them were laid out.
    pub(super) fn disturb(&mut self) {
        self.disturbed |= !self.roots.is_empty();
    }

    /// Before a turn: whether the roots that wait settle now. The caches hold answers of an undone
    /// turn or of the other environment, or [`EARLY_RESIZES`] turns have laid the roots out again.
    pub(super) fn settles_before_turn(&mut self) -> bool {
        self.turns += u8::from(core::mem::take(&mut self.laid_out));
        self.disturbed || self.turns > EARLY_RESIZES
    }

    /// A root is laid out that waits to settle.
    #[inline]
    pub(super) fn note_waiting(&mut self) {
        self.laid_out = true;
    }

    /// Before another layout of a root that waits to settle. It notes the boxes that it declines
    /// again.
    pub(super) fn begin_early(&mut self) {
        let mut noted = HashSet::new();
        self.declined.retain(|&node| noted.insert(node));
        self.early = true;
    }

    /// The fast path declined `node` in a layout that records nothing. A layout outside a turn
    /// leaves no root to settle.
    pub(crate) fn note_declined(&mut self, node: NodeKey) {
        if !self.roots.is_empty() {
            self.declined.push(node);
        }
    }

    /// Whether this pass follows one of its root with no edit between. It starts from the
    /// last pass's layout, which holds nothing that a boundary replaced.
    pub(crate) fn follows(&self) -> bool {
        (self.collecting).is_some_and(|root| {
            let last = self.waiting.iter().find(|r| r.root == root);
            last.is_some_and(|last| !last.edited)
        })
    }

    /// Whether an edit has written some records of a resize and left others.
    #[inline]
    pub(crate) fn part_written(&self) -> bool {
        self.unwritten.is_some()
    }

    /// Whether the record of `node` is older than one that an edit has left waiting.
    #[inline]
    pub(crate) fn waits(&self, node: NodeKey) -> bool {
        let left = |u: &Unwritten| u.about.get(node.index as usize).is_some_and(|&n| n != 0);
        self.unwritten.as_deref().is_some_and(left)
    }

    /// Every resize whose records are held.
    pub(super) fn held(&self) -> impl Iterator<Item = &Resize> {
        let waiting = self.waiting.iter();
        waiting.flat_map(|resize| core::iter::once(resize).chain(resize.earlier.as_deref()))
    }

    /// Drops one waiting record, or a resize that has none left. Returns whether one waited.
    pub(crate) fn retire_waiting(&mut self, arena: &FragmentArena) -> bool {
        let Some(resize) = self.waiting.last_mut() else {
            return false;
        };
        if let Some(rec) = resize.records.pop().or_else(|| resize.below.pop()) {
            if rec.held {
                arena.release(rec.fragment);
            }
        } else {
            arena.release(resize.layout);
            self.unwritten = None;
            let earlier = self.waiting.pop().and_then(|resize| resize.earlier);
            self.waiting.extend(earlier.map(|earlier| *earlier));
        }
        true
    }
}

impl JobState {
    /// Before a resize. It records every box anew, so the marks of what waits are not needed.
    pub(super) fn end_part_written(&mut self) {
        if self.deferred.unwritten.take().is_some() {
            #[cfg(debug_assertions)]
            for resize in &self.deferred.waiting {
                for rec in resize.records().filter(|rec| !rec.is_written()) {
                    self.caches.mark_waiting(&rec.child, false);
                }
            }
        }
    }

    /// Whether `node` is laid out in a frame untried, as its root settles: the first declined box at
    /// or below it has no answer yet, and the fast path hands over none there. The boxes down to
    /// that one get the marks that a try would leave, so none of them is tried for the same kind of
    /// question. Once the answer is there, the fast path can take a box around it.
    pub(crate) fn settles_in_frame(
        &self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        marks: &mut NodeMarks,
    ) -> bool {
        let Some(&declined) = self.deferred.framed.get(&node) else {
            return false;
        };
        let answered = self.is_laid_out(declined);
        let mut around = Some(declined).filter(|_| !answered);
        while let Some(at) = around {
            marks.insert(at);
            around = tree.parent(at).filter(|_| at != node);
        }
        !answered
    }

    /// Whether the box around `node` holds a layout of it, or has recorded that it asked for one.
    fn is_laid_out(&self, node: NodeKey) -> bool {
        self.caches.observation(&node).is_some_and(|obs| {
            let mut asked = obs.questions.iter();
            obs.accepted().is_some() || asked.any(|q| matches!(q, ObservedEntry::Box(..)))
        })
    }

    /// Whether the pass that settled `root` laid out each declined box in it, but those that the
    /// turn hid, or put into the lines around them, after its first layout. A box's own text has no
    /// record; the box itself has one.
    #[cfg(debug_assertions)]
    fn settled_all(&self, tree: &dyn LayoutTree, root: NodeKey) -> bool {
        self.deferred.framed.iter().all(|(&node, &declined)| {
            let in_lines = !tree.has_measured_leaf(node) && children::is_in_lines(tree, node);
            let has_record = node == declined && !node.is_anonymous_text() && !in_lines;
            let mut at = has_record.then_some(node);
            while let Some(shown) = at.filter(|&at| at != root) {
                at = tree.parent(shown);
                if tree.style(shown).display == Display::None {
                    at = None;
                }
            }
            at.is_none() || node == root || self.is_laid_out(node)
        })
    }

    /// Drops the resizes of a turn that rolls back, and the layouts that their passes left in
    /// caches. An edit that keeps a text's size changes no epoch above it, so these would stand.
    pub(super) fn drop_resizes_of_turn(&mut self) {
        let waiting = &mut self.deferred.waiting;
        while let Some(i) = waiting.iter().position(|resize| resize.of_turn) {
            let resize = waiting.swap_remove(i);
            for node in resize.boxes() {
                if let Some(cache) = self.caches.get_mut(&node) {
                    cache.forget_from(self.txn.first_made);
                }
            }
            resize.release(&self.arena);
        }
    }

    /// Notes the boxes of a resize of this turn whose records go before the turn ends, also where
    /// they are applied: a box whose question was answered before then saves nothing.
    fn note_boxes(&mut self, resize: &Resize) {
        for node in resize.boxes() {
            self.txn.note_cached(node);
        }
    }

    pub(super) fn drop_answers(&mut self, key: NodeKey) {
        if let Some(cache) = self.caches.get_mut(&key) {
            cache.evict_older_epochs(Epoch(u64::MAX));
        }
    }

    /// Puts `newer`, the root's next pass, in the place of `older`. A layout that `newer`
    /// reused keeps the run that made it and the records below it. Returns the room of
    /// `older`'s records.
    fn replace_records(&self, mut older: Resize, newer: &mut Resize) -> Vec<ColdObs> {
        let made = older.records().filter(|rec| rec.child_run.is_some());
        let first = made.map(|rec| rec.fragment).min();
        let mut runs = HashSet::new();
        // The records in `newer` of layouts that `older` can have made, by the layout.
        let mut reused = Vec::new();
        for (i, rec) in newer.records().enumerate() {
            if rec.child_run.is_none() && first.is_some_and(|first| rec.fragment >= first) {
                reused.push((rec.fragment, i));
                if older.edited {
                    // What an edit has recorded names its run in the record of the box only.
                    let obs = self.caches.observation(&rec.child);
                    let same =
                        |obs: &&ObservedNode| obs.accepted() == Some(rec.fragment) && !obs.mixed();
                    runs.extend(obs.filter(same).map(|obs| obs.run_serial));
                }
            }
        }
        if reused.is_empty() {
            older.release(&self.arena);
            return older.records;
        }
        // The two passes kept the same layouts, so the records below them are the same.
        if *reused == *older.reused && newer.below.is_empty() {
            for &(fragment, i) in &reused {
                debug_assert_eq!(older.records[i].fragment, fragment);
                // One that an edit has written names no run.
                newer.records[i].child_run = older.records[i].child_run;
            }
            for rec in older.records.iter().filter(|rec| rec.held) {
                self.arena.release(rec.fragment);
            }
            self.arena.release(older.layout);
            if older.edited {
                older.below.retain(|rec| !rec.is_written());
            }
            newer.below = older.below;
            newer.reused = older.reused;
            return older.records;
        }
        // With records from another pass below it, no single pass before it kept all of them. A
        // list from before those came in does not say so, and would let the next pass keep them.
        newer.reused = if newer.below.is_empty() {
            reused.as_slice().into()
        } else {
            Box::default()
        };
        reused.small_sort();
        // Both lists are nearly in the order the layouts were made in, so the next one asked
        // for mostly stands just before the last.
        let mut end = reused.len();
        let mut reuse_of = |fragment: FragmentId| {
            if reused.get(end).is_some_and(|next| next.0 <= fragment) {
                end = reused.partition_point(|entry| entry.0 <= fragment);
            }
            while end > 0 && reused[end - 1].0 > fragment {
                end -= 1;
            }
            let entry = reused[..end].last().filter(|entry| entry.0 == fragment)?;
            Some(entry.1)
        };
        self.arena.release(older.layout);
        // The run of the last record, and whether it is kept.
        let mut last = (0, false);
        // A box's answer is recorded after what it asked.
        let mut keeps = |rec: &ColdObs| {
            if let Some((run, i)) = rec
                .child_run
                .and_then(|run| Some((run, reuse_of(rec.fragment)?)))
            {
                let at = i.checked_sub(newer.below.len());
                let reuse = at.map_or_else(|| &mut newer.below[i], |i| &mut newer.records[i]);
                // A general frame in `newer` can have recorded the layout as it found it again. It
                // names no run then, or this one.
                debug_assert!(
                    self.caches.observation(&rec.child).is_none_or(|obs| {
                        obs.accepted() != Some(rec.fragment)
                            || obs.mixed()
                            || obs.run_serial == run.get()
                    }),
                    "a layout of a waiting pass is recorded with another run"
                );
                // Without this the box counts as laid out by an unknown run, and an edit inside
                // it does not stop there.
                reuse.child_run = Some(run);
                runs.insert(run.get());
            }
            if rec.parent_run != last.0 {
                last = (rec.parent_run, runs.contains(&rec.parent_run));
            }
            if last.1 {
                runs.extend(rec.child_run.map(NonZeroU64::get));
            } else if rec.held {
                self.arena.release(rec.fragment);
            }
            last.1
        };
        let mut below = older.below;
        let from = below.len();
        below.extend(older.records.iter().rev().filter(|rec| keeps(rec)));
        below[from..].reverse();
        let mut stay = (below[..from].iter().rev().map(keeps)).collect::<Vec<_>>();
        if stay.contains(&false) {
            below.retain(|_| stay.pop().unwrap_or(true));
        }
        below.append(&mut newer.below);
        newer.below = below;
        older.records
    }

    /// Before the records of `resize` are read or replaced.
    fn take_earlier(&self, resize: &mut Resize) {
        if let Some(earlier) = resize.earlier.take() {
            self.replace_records(*earlier, resize);
        }
    }

    /// As `resize` commits: what edits recorded of a box would else hold its fragments until the next
    /// edit there, and each of them its page of the arena. The record lets go of them where `resize`
    /// laid the box out anew. The cache does so only the next time: until then the page finds its
    /// layouts of the width that it had at the edit, however often it is resized.
    #[cold]
    #[inline(never)]
    fn release_recorded(&mut self, resize: &Resize) {
        const ENDED: u8 = 2;
        let mut former = core::mem::take(&mut self.deferred.former);
        let recorded = core::mem::take(&mut self.deferred.recorded);
        former.extend(recorded.into_iter().map(|node| Former {
            node,
            layout: None,
            anew: 0,
        }));
        let last = former.iter().map(|of| of.node.index as usize + 1).max();
        // The place of the last entry of a box, counted from one. An older one ends, or the list would
        // grow with every edit.
        let mut places = alloc::vec![0; last.unwrap_or(0)];
        for i in 0..former.len() {
            let older = core::mem::replace(&mut places[former[i].node.index as usize], i + 1);
            if older != 0 {
                former[older - 1].anew = ENDED;
            }
        }
        // The last answer of a box is the one it stands with.
        for rec in resize.records().rev() {
            let place = places.get_mut(rec.child.index as usize);
            let Some(at) = place.map(core::mem::take).filter(|&at| at != 0) else {
                continue;
            };
            let of = &mut former[at - 1];
            let Some(obs) = self.caches.observation_mut(&rec.child) else {
                continue;
            };
            of.layout = of.layout.or(obs.accepted());
            let Some(layout) = of.layout.filter(|&layout| rec.fragment > layout) else {
                continue;
            };
            of.anew += 1;
            if of.anew < ENDED {
                // The cache of the parent can answer with a measure from before `resize`. Only what
                // stands here tells a later edit what that measure read.
                if obs.standing == 0 {
                    obs.release_layouts(&self.arena);
                }
            } else if let Some(cache) = self.caches.get_mut(&rec.child) {
                cache.forget_up_to(layout);
            }
        }
        // A box that is gone has no record.
        former.retain(|of| of.anew < ENDED && self.caches.observation(&of.node).is_some());
        self.deferred.former = former;
    }

    /// Keeps the records of a resize the turn made as the turn commits; whether there
    /// was one.
    pub(crate) fn keep_resize_of_turn(&mut self) -> bool {
        let waiting = &mut self.deferred.waiting;
        let Some(i) = waiting.iter().position(|r| r.of_turn) else {
            return false;
        };
        let mut resize = waiting.swap_remove(i);
        // It looks at every record, so it waits until edits have recorded twice as many boxes.
        if self.deferred.recorded.len() / 2 > resize.below.len() + resize.records.len() {
            self.release_recorded(&resize);
        }
        let waiting = &mut self.deferred.waiting;
        if let Some(i) = waiting.iter().position(|r| r.root == resize.root) {
            let mut older = waiting.swap_remove(i);
            self.take_earlier(&mut older);
            if older.edited {
                resize.earlier = Some(Box::new(older));
            } else {
                let mut room = self.replace_records(older, &mut resize);
                if let Some(work) = self.spare_work.as_mut().filter(|_| room.capacity() <= 64) {
                    room.clear();
                    work.cold_obs.records = room;
                }
            }
        }
        resize.of_turn = false;
        self.deferred.waiting.push(resize);
        true
    }
}

impl<T: LayoutTree> Asking<'_, T> {
    /// Keeps the records of the root's cold pass, its run `serial`, until the next edit
    /// below it. The pass numbered its runs from after `base` on. The root's layout holds the
    /// fragments of each run it consists of.
    pub(crate) fn keep_records(
        &mut self,
        root: NodeKey,
        (layout, serial): (FragmentId, u64),
        base: u64,
        (mut records, measured): (Vec<ColdObs>, Option<Vec<MeasuredBy>>),
    ) {
        let state = &mut *self.state;
        state.arena.retain(layout);
        let mut runs = Runs::of(base..state.pass_serial);
        runs.insert(serial);
        let mut last = (0, false);
        // A box's answer is recorded after what it asked.
        for rec in records.iter_mut().rev() {
            if rec.parent_run != last.0 {
                last = (rec.parent_run, runs.contains(rec.parent_run));
            }
            if last.1 {
                if let Some(run) = rec.child_run {
                    runs.insert(run.get());
                }
                continue;
            }
            // The parent was laid out again. The next pass does not find what this run
            // asked in the parent's last layout, so the caches keep it.
            rec.held = true;
            state.arena.retain(rec.fragment);
            if rec.child_run.is_some() {
                let cache = state.caches.cache_for(&state.arena, rec.child);
                cache.store(rec.child_solver, CacheKind::Layout, rec.fragment);
            }
        }
        let mut resize = Resize {
            root,
            layout,
            below: Vec::new(),
            records,
            reused: Box::default(),
            runs: base..state.pass_serial,
            measured,
            of_turn: true,
            edited: false,
            earlier: None,
        };
        let waiting = &mut self.state.deferred.waiting;
        let same = |r: &Resize| r.of_turn && r.root == root;
        if let Some(i) = waiting.iter().position(same) {
            let older = waiting.swap_remove(i);
            self.state.note_boxes(&older);
            self.state.replace_records(older, &mut resize);
        }
        self.state.deferred.waiting.push(resize);
    }

    /// Before an edit of `node`: records what the boxes around it asked in a resize that waits. The
    /// records about other boxes wait on, for `write_asked_by`.
    pub(crate) fn write_around(&mut self, node: NodeKey) {
        // With fewer records than this, or half of them to write, writing all is cheaper.
        const FEW: usize = 64;
        let tree = self.tree;
        let around = || core::iter::successors(Some(node), |&at| tree.parent(at));
        let state = &mut *self.state;
        if !state.deferred.part_written() {
            let [resize] = &state.deferred.waiting[..] else {
                return self.apply_waiting();
            };
            let waits = resize.below.len() + resize.records.len();
            let mut asked = 0;
            // What stands since before a resize is forgotten from the root down.
            if resize.of_turn
                || state.txn.framed
                || state.stands_anew
                || resize.measured.is_some()
                || waits < FEW
                || around().any(|at| {
                    asked += tree.children(at).len();
                    asked * 2 >= waits
                })
            {
                return self.apply_waiting();
            }
            let mut resize = state.deferred.waiting.pop().unwrap();
            state.take_earlier(&mut resize);
            state.deferred.unwritten = Some(Box::new(Unwritten::new(&resize)));
            resize.edited = true;
            #[cfg(debug_assertions)]
            for rec in resize.records().filter(|rec| !rec.is_written()) {
                state.caches.mark_waiting(&rec.child, true);
            }
            state.deferred.waiting.push(resize);
        }
        self.write_asked_by(around());
    }

    /// Out of line, for the questions of an edit with nothing waiting.
    #[cold]
    #[inline(never)]
    pub(crate) fn write_asked_of(&mut self, asker: NodeKey) {
        self.write_asked_by([asker].into_iter());
    }

    /// Records what `askers` asked in a resize that an edit has recorded in part. An asker comes
    /// before the boxes around it: where both asked the same box, the outer one's record holds.
    /// A rollback of the open turn keeps these records, which are of an earlier one.
    pub(crate) fn write_asked_by(&mut self, askers: impl Iterator<Item = NodeKey>) {
        let unwritten = self.state.deferred.unwritten.as_mut().unwrap();
        let mut taken = Vec::new();
        for asker in askers {
            if unwritten.holds_asked_by(asker) {
                unwritten.take(asker, &mut taken);
            }
        }
        if !taken.is_empty() {
            self.write_taken(taken);
        }
    }

    /// Records the waiting records `taken`, by their places.
    #[inline(never)]
    fn write_taken(&mut self, taken: Vec<u32>) {
        let state = &mut *self.state;
        let resize = state.deferred.waiting.last_mut().unwrap();
        let unwritten = state.deferred.unwritten.as_mut().unwrap();
        unwritten.left -= taken.len();
        let all_written = unwritten.left == 0;
        let earlier = resize.below.len();
        let [mut below, mut records] = [Vec::new(), Vec::with_capacity(taken.len())];
        for at in taken {
            let at = at as usize;
            let (rec, list) = match at.checked_sub(earlier) {
                Some(at) => (&mut resize.records[at], &mut records),
                None => (&mut resize.below[at], &mut below),
            };
            unwritten.about[rec.child.index as usize] -= 1;
            #[cfg(debug_assertions)]
            state.caches.mark_waiting(&rec.child, false);
            state.deferred.recorded.push(rec.child);
            list.push(rec.take_written());
        }
        let Range { start, end } = resize.runs;
        let active = core::mem::replace(&mut state.txn.active, false);
        let before = core::mem::replace(&mut state.txn.run_before, start);
        state.deferred.known = Some(start);
        let resize = state.deferred.waiting.last().unwrap();
        let epoch = state.arena.with(resize.layout, |f| f.key.1);
        state.deferred.resized = Some((resize.root, epoch));
        self.apply_records(&below, Shared(0, &[], None), None);
        self.state.deferred.known = Some(end);
        self.apply_records(&records, Shared(start, &[], None), None);
        let state = &mut *self.state;
        (state.deferred.known, state.deferred.resized) = (None, None);
        (state.txn.active, state.txn.run_before) = (active, before);
        for rec in below.iter().chain(&records).filter(|rec| rec.held) {
            state.arena.release(rec.fragment);
        }
        if all_written {
            state.deferred.unwritten = None;
            let resize = state.deferred.waiting.pop().unwrap();
            state.arena.release(resize.layout);
        }
    }

    /// Records the resizes that wait. Those of earlier turns are not the open turn's to
    /// undo, unless its frames have recorded already: a rollback then takes both back.
    pub(crate) fn apply_waiting(&mut self) {
        if self.state.deferred.waiting.is_empty() {
            return;
        }
        self.state.end_part_written();
        let mut waiting = core::mem::take(&mut self.state.deferred.waiting);
        for resize in &mut waiting {
            self.state.take_earlier(resize);
            if !resize.edited {
                continue;
            }
            resize.below.retain(|rec| !rec.is_written());
            resize.records.retain(|rec| !rec.is_written());
            // The list names places among these, and after a rollback the resize waits again.
            resize.reused = Box::default();
        }
        waiting.small_sort_by_key(|resize| resize.of_turn);
        let active = self.state.txn.active;
        let framed = active && self.state.txn.framed;
        for resize in waiting {
            self.state.txn.active = active && resize.of_turn || framed;
            if resize.of_turn {
                self.state.note_boxes(&resize);
            }
            let (runs, base) = (resize.runs.clone(), resize.runs.start);
            self.state.deferred.known = Some(base);
            let epoch = self.state.arena.with(resize.layout, |f| f.key.1);
            self.state.deferred.resized = Some((resize.root, epoch));
            self.apply_records(&resize.below, Shared(0, &[], None), None);
            if core::mem::take(&mut self.state.stands_anew) {
                self.forget_standing(&resize);
            }
            // Where a box was measured before it was laid out, an edit in it stops only at a box
            // whose record holds what both asked.
            let measured = resize.measured.as_deref();
            let shared = measured.map(|by| self.shared_runs(&resize.records, runs, None, by, true));
            let shared = (shared.as_ref()).map_or(Shared(base, &[], None), |(runs, joined)| {
                Shared(base, runs, Some(joined))
            });
            let before = core::mem::replace(&mut self.state.txn.run_before, base);
            self.state.deferred.known = Some(resize.runs.end);
            self.apply_records(&resize.records, shared, None);
            (self.state.deferred.known, self.state.deferred.resized) = (None, None);
            self.state.txn.run_before = before;
            #[cfg(debug_assertions)]
            self.state.assert_placed(&resize);
            if framed && !resize.of_turn {
                let undo = TxnUndo::Recorded(Box::new(resize));
                self.state.txn.undo.push(undo);
            } else {
                resize.release(&self.state.arena);
            }
        }
        self.state.txn.active = active;
    }
}

impl LayoutJob {
    /// Drops the answers cached at `node` and below. One cached without its questions below
    /// would stand in a recorded layout for one whose questions were recorded. A box with none
    /// below it has asked nothing: unless `all` go, it keeps its own, as a text its lines.
    pub(crate) fn drop_answers_below(&mut self, node: NodeKey, all: bool) {
        let mut below = alloc::vec![node];
        while let Some(key) = below.pop() {
            let children = self.tree.children(key);
            if all || key == node || !children.is_empty() {
                self.state.drop_answers(key);
            }
            self.state.drop_answers(key.anonymous_text());
            below.extend_from_slice(children);
        }
    }

    /// [`Self::drop_answers_below`] for the only root of the job, without a walk.
    fn drop_cached_answers(&mut self, root: NodeKey) {
        let boxes: Vec<_> = self.state.caches.nodes().map(|(key, _)| key).collect();
        for key in boxes {
            let asks = || key.is_anonymous_text() || !self.tree.children(key).is_empty();
            if key == root || asks() {
                self.state.drop_answers(key);
            }
        }
    }

    /// The leaves answer in this environment from now on. A first layout of an earlier one does not
    /// settle, as it would come out as no host shows it. The next turn lays its root out whole.
    pub fn set_environment(&mut self, env: EnvRevision) {
        if self.state.deferred.env.replace(env) != Some(env) {
            self.state.deferred.disturb();
        }
    }

    /// A box that a host would show otherwise by the layout `new` than by `old`, or place in another
    /// way. A baseline that no box reads can be of before an edit (`keeps_old_baseline`).
    #[cfg(debug_assertions)]
    fn shown_otherwise(&self, old: FragmentId, new: FragmentId) -> Option<NodeKey> {
        let mut pairs = alloc::vec![(old, new)];
        while let Some((old, new)) = pairs.pop() {
            if old == new {
                continue;
            }
            let [old, new] = [old, new].map(|id| self.state.arena.get(id));
            let [was, mut is] = [&old, &new].map(|f| Geometry::from(&**f));
            let has = |lines: Baselines| [lines.first.is_some(), lines.last.is_some()];
            if was.baselines != is.baselines
                && has(was.baselines) == has(is.baselines)
                && !baseline_is_read(&self.tree, new.node)
            {
                is.baselines = was.baselines;
            }
            let [before, after] = [&old, &new].map(|f| f.children.iter().map(|c| c.offset));
            if old.node != new.node || was != is || !before.eq(after) {
                return Some(new.node);
            }
            let [before, after] = [&old, &new].map(|f| f.children.iter().map(|c| c.fragment));
            pairs.extend(before.zip(after));
        }
        None
    }

    /// Lays out again, recording, each root whose accepted layout recorded nothing
    /// below it, and accepts the result without a receipt: the geometry is the same.
    /// A host calls it between turns, as when idle after a first frame; a turn that
    /// begins first calls it (LLP 1186.006 D3).
    pub fn settle(&mut self) {
        let between = !self.state.txn.active && self.unfinished().is_none();
        if self.state.deferred.roots.is_empty() || !between {
            debug_assert!(!between || self.state.deferred.declined.is_empty());
            return;
        }
        self.state.placed.get_mut().clear();
        let mut framed = HashMap::new();
        let mut declined = core::mem::take(&mut self.state.deferred.declined);
        // On a page that breaks its own lines, the pass hands boxes over as an edit there does, and
        // no box around them needs a frame.
        if self.registry.beside_fast_paths {
            declined.clear();
        }
        for node in declined {
            let mut around = Some(node);
            while let Some(at) = around.filter(|at| self.tree.contains(*at)) {
                if framed.contains_key(&at) {
                    break;
                }
                framed.insert(at, node);
                around = self.tree.parent(at);
            }
        }
        self.state.deferred.framed = framed;
        let roots = core::mem::take(&mut self.state.deferred.roots);
        let accepted = |root| self.state.accepted_roots.contains_key(root);
        // A turn was undone, or a root went within its turn. The boxes it had may be anywhere.
        if self.state.deferred.disturbed || !roots.iter().all(accepted) {
            let boxes: Vec<_> = self.state.caches.nodes().map(|(key, _)| key).collect();
            for key in boxes {
                self.state.drop_answers(key);
            }
        }
        for node in roots {
            let Some(&(space_id, solver, _)) = self.state.accepted_roots.get(&node) else {
                continue;
            };
            if !self.tree.contains(node) {
                continue;
            }
            // A first layout caches few answers, so looking at those costs less than at every box.
            // Where another root keeps its own, only a walk tells whose they are.
            if self.state.accepted_roots.len() == 1 {
                self.drop_cached_answers(node);
            } else {
                self.drop_answers_below(node, false);
            }
            let space = self.state.arena.space(space_id);
            if self.state.deferred.env.is_some_and(|now| now != space.env) {
                self.state.deferred.roots.push(node);
                continue;
            }
            let kind = QuestionKind::Layout(space);
            let slices = LayoutCheckpoints::default();
            let mut counts = RevalidationResult::default();
            self.state.deferred.settling = Some(node);
            let answer = {
                let mut task = core::pin::pin!(self.run_isolated(
                    node,
                    solver,
                    kind,
                    None,
                    &slices,
                    &mut counts
                ));
                loop {
                    let mut budget = Budget::new(u32::MAX);
                    match slices.poll_whole(task.as_mut(), &mut budget) {
                        core::task::Poll::Ready(answer) => break Some(answer),
                        // Waiting on the host, as for a shaping reply: the next turn
                        // lays the root out whole instead.
                        core::task::Poll::Pending if budget.spent == 0 => break None,
                        core::task::Poll::Pending => {}
                    }
                }
            };
            self.state.deferred.settling = None;
            let Some(Ok(FrameAnswer::Layout(new_frag))) = answer else {
                self.cancel();
                continue;
            };
            // The run's reference to the new layout passes to the accepted roots.
            let Some(entry) = self.state.accepted_roots.get_mut(&node) else {
                unreachable!()
            };
            let old_frag = core::mem::replace(&mut entry.2, new_frag);
            // Where the solvers differ, the host would keep the first layout.
            #[cfg(debug_assertions)]
            if let Some(differs) = self.shown_otherwise(old_frag, new_frag) {
                panic!("{differs:?} in {node:?} has another layout than its host");
            }
            if self.state.accepted == Some(old_frag) {
                self.state.arena.retain(new_frag);
                self.state.accepted = Some(new_frag);
                self.state.arena.release(old_frag);
            }
            self.state.arena.release(old_frag);
            self.record_root(node, solver, space_id, new_frag);
            #[cfg(debug_assertions)]
            assert!(self.state.settled_all(&self.tree, node), "{node:?}");
        }
        self.state.deferred.disturbed &= !self.state.deferred.roots.is_empty();
        (self.state.deferred.turns, self.state.deferred.laid_out) = (0, false);
        // A box that no root asked for must not send a later pass to a frame.
        self.state.deferred.framed = HashMap::new();
        // The layouts it replaced, which no host holds.
        self.state.drain_releases(usize::MAX);
    }
}

#[cfg(test)]
#[path = "deferred_tests.rs"]
mod tests;
