//! Which runs of a cold pass share a serial, so that the records below hold what each asked.
use super::*;
use crate::incremental::Runs;
use crate::no_std_collections::HashSet;
use core::num::NonZeroU64;
use core::ops::{Range, RangeInclusive};

/// A layout that measured a box or that the general solver gave it, the run that made it, or 0
/// where it was found again, and the box if that run recorded at once what it asked. The layout may
/// be gone when a resize is recorded.
pub(crate) type MeasuredBy = (FragmentId, u64, Option<NodeKey>);

/// For each run of a cold pass, which counted on from this serial, the serial it shares with
/// another run of its box, 0, or [`REPLACED`].
#[derive(Clone, Copy)]
pub(crate) struct Shared<'a>(
    pub(crate) u64,
    pub(crate) &'a [u64],
    pub(crate) Option<&'a Measured>,
);

impl Shared<'_> {
    pub(super) fn with(self, run: u64) -> Option<u64> {
        let at = run.checked_sub(self.0 + 1)?;
        let shares = |run: &u64| *run != 0 && *run != REPLACED;
        self.1.get(at as usize).copied().filter(shares)
    }

    pub(super) fn replaced(self, run: u64) -> bool {
        let at = run.checked_sub(self.0 + 1);
        at.and_then(|at| self.1.get(at as usize)) == Some(&REPLACED)
    }
}

/// Instead of a serial: the run shares none with the later runs of its box that share one. What it
/// asked would take the place of the records those hold in common.
const REPLACED: u64 = u64::MAX;

/// The layouts that measured the height of a box's content, each with the layout the parent
/// placed, where the records below the box hold what both asked.
pub(crate) type Measured = HashSet<(FragmentId, FragmentId)>;

impl ColdObs {
    /// The record of a child as wide as its content within `room`, with what that width took from
    /// the content's widths: `sizes`, whose minimum need not be exact where it is not over `room`.
    pub fn fitted(mut self, sizes: MinMaxSizes, room: LayoutUnit) -> Self {
        self.max_content_only = sizes.max_content <= room;
        self.allows = !self.max_content_only && sizes.min_content <= room;
        self.intrinsic_sizes = Some(match sizes {
            _ if self.allows => MinMaxSizes::fixed(room),
            _ if self.max_content_only => MinMaxSizes {
                min_content: LayoutUnit::ZERO,
                ..sizes
            },
            _ => sizes,
        });
        self
    }

    /// The space in which the parent measured the height of the child's content.
    pub fn content_space(&self, arena: &FragmentArena, style: &BoxStyle) -> ConstraintSpace {
        let mut space = arena.with_space(self.fragment, |_, space| *space);
        space.fixed[1] = None;
        space.available[1] = Available::MaxContent;
        // The height that a ratio gives the box is not that of its content. A grid counts it.
        let without_ratio = style.uses_ratio() && self.parent_solver == Solver::Flex;
        space.ignore_own_size[1] |= without_ratio;
        if self.parent_solver == Solver::Grid || self.content_before_height && !without_ratio {
            // The row or the column has no height yet.
            space.percent_basis[1] = None;
        }
        space
    }
}

impl<T: LayoutTree> Asking<'_, T> {
    /// The layout that measured the height of a box's content. The box has no height of its own,
    /// so a layout without one answers for that.
    pub(crate) fn content_layout(&self, rec: &ColdObs) -> Option<FragmentId> {
        let info = self.tree.node_info(rec.child);
        let arena = &self.state.arena;
        let cache = self.state.caches.get(&rec.child)?;
        let space = rec.content_space(arena, info.style);
        let asked = arena.intern_space_for(&space, info.deps, info.hints);
        let layout = cache.lookup(rec.child_solver, CacheKind::Layout, (asked, info.epoch));
        arena.release_space(asked);
        layout.map(|(id, _)| id)
    }

    /// Gives the records of each replaced patch a run that is [`REPLACED`]. A patch has the serial of
    /// the run that it patched, which is not after `base`, the last one before the pass. The general
    /// solver may since have laid the box out again and recorded that at once.
    #[inline(never)]
    pub(super) fn replace_patches(
        &self,
        records: &mut [ColdObs],
        base: u64,
        shared: &mut Vec<u64>,
    ) {
        let mut found = false;
        for rec in records {
            let obs = || self.state.caches.observation(&rec.child);
            if rec.parent_run <= base
                && obs()
                    .is_some_and(|obs| obs.parent() == Some(rec.parent) && obs.parent_run > base)
            {
                (rec.parent_run, found) = (self.state.pass_serial + 1, true);
            }
        }
        if found {
            shared.push(REPLACED);
        }
    }

    /// What `Shared` holds for a pass that counted its runs on from the start of `runs` to its end.
    /// `own` is the pass's own run and the serial it shares. A run also shares one with the run
    /// that measured the box, where that is known, and so do the runs of a child in both.
    /// `hands_over` says whether the pass left a box to the general solver, which recorded at once.
    #[inline(never)]
    pub(crate) fn shared_runs(
        &self,
        records: &[ColdObs],
        runs: Range<u64>,
        own: Option<(u64, u64)>,
        measured: &[MeasuredBy],
        hands_over: bool,
    ) -> (Vec<u64>, Measured) {
        // An edit laid out after this pass in the same turn has recorded its runs before these are.
        let at = |run: u64| {
            let at = run.checked_sub(runs.start + 1)?;
            (run <= runs.end).then_some(at as usize)
        };
        let mut shared = alloc::vec![0; (runs.end - runs.start) as usize];
        if let Some((at, joins)) = own.and_then(|(run, joins)| Some((at(run)?, joins))) {
            shared[at] = joins;
        }
        // The run that made each measured layout, and whether it is recorded already. The run is 0
        // where the parent found the layout again that an earlier one had made.
        let mut noted = HashMap::new();
        for &(layout, run, at_once) in measured {
            let known = noted.entry(layout).or_insert((0, false));
            *known = (run.max(known.0), at_once.is_some() || known.1);
        }
        // Where the box around it was laid out twice as well, the box's record from the first time
        // names the run.
        if noted.values().any(|known| known.0 == 0) {
            for rec in records {
                if let (Some(run), Some(known)) = (rec.child_run, noted.get_mut(&rec.fragment)) {
                    known.0 = run.get().max(known.0);
                }
            }
        }
        let at_once = |layout| noted.get(&layout).is_some_and(|known| known.1);
        // What these runs asked is written under their own serials, or a later run of the box has taken
        // its place. They can share no other.
        let mut written = Runs::of(runs.clone());
        // The last run of each box that recorded at once what it asked. What an earlier run of the box
        // asked is written after that, and would take its place.
        let mut newest = HashMap::new();
        let at_once_of = |&(_, run, node): &MeasuredBy| Some((run, node?));
        for (run, node) in measured.iter().filter_map(at_once_of) {
            written.insert(run);
            let last = newest.entry(node).or_insert(run);
            *last = run.max(*last);
        }
        // The serial of each box below one that shares its runs in this pass.
        let mut below = HashMap::new();
        let mut shares = Runs::of(runs.clone());
        let mut joined = HashSet::new();
        // A box's answer is recorded after what it asked.
        for rec in records.iter().rev() {
            let asking = at(rec.parent_run);
            if let Some(at) = asking.filter(|&at| shared[at] == 0) {
                let newer = newest.get(&rec.parent);
                if below.contains_key(&rec.parent) || newer.is_some_and(|&run| rec.parent_run < run)
                {
                    shared[at] = REPLACED;
                }
            }
            let observed = || self.state.caches.observation(&rec.child);
            // Of a box without children, no record below it holds what was asked.
            let below_it = || !self.tree.children(rec.child).is_empty();
            let content = (rec.content_height != ContentHeight::Unread && below_it())
                .then(|| self.content_layout(rec))
                .flatten()
                .map(|id| (id, noted.get(&id).map(|known| known.0)));
            let Some(child_run) = rec.child_run.map(NonZeroU64::get) else {
                // A box that did not run keeps the records it has.
                let covers = |id| observed().is_some_and(|obs| obs.covers(id));
                if let Some((id, _)) = content.filter(|&(id, _)| covers(id) && covers(rec.fragment))
                {
                    joined.insert((id, rec.fragment));
                }
                continue;
            };
            let again = content.and_then(|(id, run)| {
                let saved = || self.state.saved_by(self.tree, rec.child, id);
                let covered = || Some(observed().filter(|obs| obs.covers(id))?.run_serial);
                // The run of an edit's own question did not make what the box answered later.
                let since = || {
                    self.state.txn.isolated.get(&rec.child)?;
                    let made = |r: &&ColdObs| (r.child, r.fragment) == (rec.child, id);
                    Some(records.iter().find(made)?.child_run?.get())
                };
                // One that this pass did not read is known only by the records that cover it.
                let run =
                    run.and_then(|run| (run != 0).then_some(run).or_else(since).or_else(saved));
                Some((id, run.or_else(covered)?))
            });
            let Some(run) = at(child_run) else {
                // Handed over to the general solver, it has recorded all that this run asked.
                let same = again.filter(|&(_, first)| first == child_run);
                joined.extend(same.map(|(id, _)| (id, rec.fragment)));
                continue;
            };
            let joins = asking.map(|at| shared[at]);
            let joins = joins.map(|run| if run == REPLACED { 0 } else { run });
            // No record names a run of this pass yet, unless the general solver wrote it. A caller
            // with such a run, or one that shares nothing, holds only what stands.
            let named = |run| run != 0 && (hands_over || at(run).is_none());
            let stands = || self.state.any_standing && observed().is_some_and(|o| o.standing != 0);
            let asked = joins.is_none_or(named) || stands();
            if joins == Some(0) && !asked && again.is_none() {
                continue;
            }
            let joins = joins.filter(|&run| run != 0);
            let caller = Caller {
                node: rec.parent,
                solver: rec.parent_solver,
                epoch: self.tree.epoch(rec.parent),
                run: joins.unwrap_or(rec.parent_run),
                joined: joins.is_some(),
                earlier: joins.is_some_and(|run| run <= self.state.txn.run_before),
                measuring: false,
            };
            let written = written.contains(child_run).then_some(child_run);
            let earlier = || self.state.joins(rec.child, &caller);
            debug_assert!(asked || hands_over && joins.is_none() || earlier().is_none());
            if let Some(serial) = written.or_else(|| asked.then(earlier).flatten()) {
                shared[run] = serial;
            }
            // A scroller that kept its rows asked them nothing, so it has no records to share. Those of
            // its other run name rows that it did not place.
            let asked_children = |run| {
                let children = self.tree.children(rec.child).iter();
                let observed = |child| self.state.caches.observation(child);
                (children.filter_map(observed)).any(|obs| obs.parent_run == run)
            };
            // A box above shares its runs of this pass, and each asked this one.
            if (again.is_some() || joins.is_some_and(|run| shares.contains(run)))
                && written.is_none_or(asked_children)
            {
                // Records already applied keep their serial.
                let applied = again.filter(|&(id, run)| at(run).is_none() || at_once(id));
                let earlier = applied.map(|(_, run)| run);
                let own = match shared[run] {
                    0 => earlier.unwrap_or(child_run),
                    joined => joined,
                };
                let serial = *below.entry(rec.child).or_insert(own);
                debug_assert!(
                    written.is_none_or(|run| run == serial),
                    "{:?} was laid out again by a run that waits",
                    rec.child
                );
                shared[run] = serial;
                shares.insert(serial);
                if let Some((id, first)) = again.filter(|_| earlier.is_none_or(|e| e == serial)) {
                    if let Some(first) = at(first) {
                        shared[first] = serial;
                    }
                    joined.insert((id, rec.fragment));
                }
            }
        }
        (shared, joined)
    }
}

/// Whether a box handed over got a `run` whose records are applied. Those of the pass around it,
/// `waits`, are not. The box has one of them only if the pass handed it over before, and then it
/// `joins` that one.
pub(super) fn recorded(run: u64, waits: RangeInclusive<u64>, joins: Option<u64>) -> bool {
    !waits.contains(&run) || joins == Some(run)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_box_handed_over_has_no_run_that_waits_but_the_one_it_joined() {
        let recorded = |joins| {
            let runs = (4..=11).filter(|&run| super::recorded(run, 6..=9, joins));
            runs.collect::<Vec<_>>()
        };
        assert_eq!(recorded(None), [4, 5, 10, 11]);
        assert_eq!(recorded(Some(5)), [4, 5, 10, 11]);
        assert_eq!(recorded(Some(7)), [4, 5, 7, 10, 11]);
    }
}
