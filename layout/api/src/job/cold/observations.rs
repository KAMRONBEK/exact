use super::*;

impl<T: LayoutTree> Asking<'_, T> {
    #[inline(never)]
    pub(crate) fn drain_cold_observations(
        &mut self,
        work: &mut Work,
        (layout, kind): (FragmentId, CacheKind),
        joins: Option<u64>,
    ) -> u64 {
        let measures =
            (kind == CacheKind::Measure).then(|| self.state.arena.with(layout, |f| f.node));
        // The records of a pass that waits name these boxes at a rollback. One applied here may
        // find its question answered before, and then saves nothing.
        let waits = self.state.deferred.collecting.is_some();
        for (node, _) in work.cold_obs.kept.drain(..).filter(|_| !waits) {
            self.state.txn.note_cached(node);
        }
        let serial = work.cold_obs.last_serial;
        if serial == 0 {
            return if let Some(run) = joins {
                run
            } else if kind == CacheKind::Layout {
                self.state.pass_serial = self.state.pass_serial.wrapping_add(1).max(1);
                self.state.pass_serial
            } else {
                0
            };
        }
        work.cold_obs.last_serial = 0;
        let mut records = core::mem::take(&mut work.cold_obs.records);
        let base = self.state.pass_serial;
        self.state.pass_serial = work.cold_obs.pass_serial;
        // The records of a pass that waits join no runs before they are applied.
        let mut measured = core::mem::take(&mut work.cold_obs.measured);
        let any_measured = work.cold_obs.any_measured;
        let hands_over = work.cold_obs.hands_over;
        if !waits && self.state.deferred.part_written() {
            self.write_asked_by(records.iter().map(|rec| rec.parent));
        }
        #[cfg(debug_assertions)]
        for rec in &records {
            let (run, ended) = (rec.parent_run, &work.cold_obs.ended);
            assert!(
                run <= base || ended.contains(&run),
                "{:?} recorded {:?} in a run that did not end",
                rec.parent,
                rec.child
            );
        }
        // The general solver has recorded what a box handed over asked, so a run here can be one of
        // its own. No test shows it: without this some records name other runs, but no box and no
        // cost of an edit changes.
        let shares =
            joins.is_some() || !waits && (self.state.any_standing || any_measured || hands_over);
        let shared = shares.then(|| {
            let own = joins.map(|joins| (serial, joins));
            let runs = base..self.state.pass_serial;
            let mut shared = self.shared_runs(&records, runs, own, &measured, hands_over);
            if hands_over && !waits && work.cold_obs.handed_after {
                self.replace_patches(&mut records, base, &mut shared.0);
            }
            shared
        });
        let shared = (shared.as_ref()).map_or(Shared(base, &[], None), |(runs, joined)| {
            Shared(base, runs, Some(joined))
        });
        let asked = &mut work.cold_obs.drained_questions;
        *asked = asked.saturating_add(records.len() as u32);
        #[cfg(debug_assertions)]
        {
            let leaves = records
                .iter()
                .filter(|rec| self.tree.node_info(rec.child).has_leaf);
            let asked = &mut work.cold_obs.drained_leaf_questions;
            *asked = asked.saturating_add(leaves.count() as u32);
        }
        if let Some(root) = self.state.deferred.collecting {
            debug_assert!(measures.is_none(), "a measuring run waits");
            let measured = hands_over.then(|| core::mem::take(&mut measured));
            self.keep_records(root, (layout, serial), base, (records, measured));
        } else {
            self.apply_records(&records, shared, measures);
            // The next layout of the box cannot keep an earlier run, whose questions these replaced.
            // Where edits and resizes take turns it can: no edit reads the records before a resize
            // replaces them, and an incomplete one only sends an edit further up.
            if let Some(node) = measures.filter(|_| !self.state.deferred.edits.alternate()) {
                if let Some(obs) = self.state.caches.observation_mut(&node) {
                    obs.set_left();
                }
            }
            records.clear();
            if records.capacity() <= 64 {
                work.cold_obs.records = records;
            }
        }
        if measured.capacity() <= 32 {
            work.cold_obs.measured = measured;
        }
        let mut bookmarks = core::mem::take(&mut work.cold_obs.bookmarks);
        // The rows of a box that is only measured are of none of its layouts.
        let laid_out = |mark: &(NodeKey, _, _, _)| measures != Some(mark.0);
        for (bnode, bfrag, bserial, rows) in bookmarks.drain(..).filter(laid_out) {
            self.state.bookmarks.keep(
                &self.state.arena,
                bnode,
                bfrag,
                shared.with(bserial).unwrap_or(bserial),
                rows,
            );
        }
        if bookmarks.capacity() <= 64 {
            work.cold_obs.bookmarks = bookmarks;
        }
        shared.with(serial).unwrap_or(serial)
    }

    /// Whether a fast run of `node` recorded less of a child than it read of it. An edit below
    /// such a child goes on to `node`.
    pub(crate) fn leaves_gaps(&self, node: NodeKey) -> bool {
        self.state
            .caches
            .observation(&node)
            .is_some_and(|obs| obs.gaps())
    }

    /// Records what the boxes of a cold pass asked. What `measures` asked stands beside the
    /// questions of its layouts, as those of a measuring frame do.
    pub(crate) fn apply_records(
        &mut self,
        records: &[ColdObs],
        shared: Shared<'_>,
        measures: Option<NodeKey>,
    ) {
        let mut last_parent: Option<(NodeKey, Epoch)> = None;
        let txn = &self.state.txn;
        let alone = measures.is_none() && !txn.active && txn.isolated.is_empty();
        let mut gaps = Vec::new();
        let mut lack_height = Vec::new();
        let mut unmatched = Vec::new();
        // A later run's record of a height takes the place of an earlier one's.
        #[cfg(debug_assertions)]
        let mut heights = crate::no_std_collections::HashMap::new();
        for rec in records {
            let known = self.state.deferred.known;
            let obs = known.and_then(|_| self.state.caches.observation(&rec.child));
            let later = obs.is_some_and(|obs| {
                obs.parent() == Some(rec.parent) && Some(obs.parent_run) > known
            });
            if later || shared.replaced(rec.parent_run) {
                // The box has asked its children again, and an edit in it must still find that.
                if rec.child_run.is_some() {
                    let cache = self.state.caches.cache_for(&self.state.arena, rec.child);
                    cache.store(rec.child_solver, CacheKind::Layout, rec.fragment);
                    self.state.txn.note_cached(rec.child);
                    self.state.txn.isolated.remove(&rec.child);
                }
                if rec.intrinsic_sizes.is_some() && !self.tree.children(rec.child).is_empty() {
                    self.note_unrecorded_widths(rec.child);
                }
                if rec.ineligible && !rec.left_to_edit() {
                    gaps.push(rec.parent);
                }
                continue;
            }
            let parent_epoch = match last_parent {
                Some((p, ep)) if p == rec.parent => ep,
                _ => {
                    let resized = self.state.deferred.resized;
                    let resized = resized.filter(|&(root, _)| root == rec.parent);
                    let ep = resized.map_or_else(|| self.tree.epoch(rec.parent), |of| of.1);
                    last_parent = Some((rec.parent, ep));
                    ep
                }
            };
            let joins = shared.with(rec.parent_run);
            let run = rec.child_run.map(NonZeroU64::get);
            let child_run = run.map(|run| shared.with(run).unwrap_or(run));
            let measuring = measures == Some(rec.parent);
            let caller = Caller {
                node: rec.parent,
                solver: rec.parent_solver,
                epoch: parent_epoch,
                run: joins.unwrap_or(if measuring { 0 } else { rec.parent_run }),
                joined: joins.is_some(),
                earlier: joins.is_some_and(|run| run <= self.state.txn.run_before),
                measuring,
            };
            #[cfg(debug_assertions)]
            let mut only = None;
            // Most records of a pass that no rollback takes back are all that the box keeps. The
            // questions of a pending run would stay.
            if let Some(run) = child_run.filter(|_| alone && rec.reads_only_layout()) {
                if self.state.txn.pending_obs.get(&rec.child).is_none() {
                    let cache = self.state.caches.cache_for(&self.state.arena, rec.child);
                    #[cfg(debug_assertions)]
                    let old = (cache.observed.as_deref())
                        .map(|old| Box::new(old.clone_retaining(&self.state.arena)));
                    let stored = cache.store_only(&caller, (rec.child_solver, run), rec.fragment);
                    #[cfg(not(debug_assertions))]
                    if stored {
                        continue;
                    }
                    #[cfg(debug_assertions)]
                    {
                        if stored {
                            let obs = core::mem::replace(&mut cache.observed, old);
                            only = obs.map(|obs| (obs, cache.held().collect::<Vec<_>>()));
                        } else if let Some(mut old) = old {
                            old.release_all(&self.state.arena);
                        }
                    }
                }
            }
            let caller = Some(&caller);
            let info = self.tree.node_info(rec.child);
            let space_id = self.state.arena.with(rec.fragment, |f| f.key.0);
            let intrinsic_input = rec.intrinsic_sizes.map(|sizes| {
                let space = self.state.arena.space(space_id);
                let inp = IntrinsicInput {
                    writing: info.style.writing,
                    env: space.env,
                    // A grid asks before its columns have a width.
                    percent_basis: match rec.parent_solver {
                        Solver::Grid => [None; 2],
                        _ => space.percent_basis,
                    },
                    orthogonal_flow: space.orthogonal_flow,
                    epoch: info.epoch,
                    // A row shrinks a box to the least width of its content, which the answer for
                    // a box of `max-content` or of a width of its own does not show.
                    ignore_preferred_inline_size: rec.parent_solver == Solver::Flex
                        && !rec.max_content_only
                        && (info.style.size[0] == LengthValue::Keyword(SizeKeyword::MaxContent)
                            || rec.allows
                                && !info.style.size[0].is_auto()
                                && !info.style.size[0].is_intrinsic_keyword()),
                    max_content_only: rec.max_content_only,
                    ..IntrinsicInput::new(HeightKnown::First)
                }
                .normalize_for(
                    rec.child_solver,
                    info.deps,
                    info.hints,
                    info.style,
                    info.has_leaf,
                );
                (inp, sizes)
            });
            let mut measured = || {
                let arena = &self.state.arena;
                let mut space = rec.content_space(arena, info.style);
                let is_leaf = info.children.is_empty();
                let in_grid = rec.parent_solver == Solver::Grid;
                space.ignore_own_size[1] |= is_leaf && !in_grid;
                let space = arena.intern_space_for(&space, info.deps, info.hints);
                // A text in lines has no children either, and can be laid out higher than its lines.
                if is_leaf && !info.has_text && rec.content_height == ContentHeight::Asked {
                    return (space, Some(rec.fragment));
                }
                let kept = is_leaf || shared.2.is_some_and(|joined| !joined.is_empty());
                let layout = kept.then(|| self.content_layout(rec)).flatten();
                if let Some(id) = layout {
                    // The layouts stored below would push it out.
                    let cache = self.state.caches.cache_for(&self.state.arena, rec.child);
                    cache.store(rec.child_solver, CacheKind::Layout, id);
                }
                let joined = |id: &FragmentId| {
                    let both = (*id, rec.fragment);
                    is_leaf || shared.2.is_some_and(|joined| joined.contains(&both))
                };
                (space, layout.filter(joined))
            };
            let mut measured = match rec.content_height {
                ContentHeight::Unread => None,
                _ => Some(measured()),
            };
            // Where the parent is only measured, the record stays incomplete, as for all else that a
            // measure lacks. No wrong layout is known without this.
            let shown = rec.content_height == ContentHeight::Shown && !measuring;
            if let (true, Some((space, None))) = (shown, measured) {
                lack_height.push(rec.child);
                self.state.arena.release_space(space);
                measured = None;
            }
            if rec.child_run.is_some() {
                let cache = self.state.caches.cache_for(&self.state.arena, rec.child);
                cache.store(rec.child_solver, CacheKind::Layout, rec.fragment);
            }
            let ineligible = rec.ineligible || matches!(measured, Some((_, None)));
            if rec.ineligible {
                if !rec.left_to_edit() {
                    gaps.push(rec.parent);
                }
            } else if ineligible {
                unmatched.push(rec.child);
            }
            let child_epoch = info.epoch;
            let reads = match ineligible {
                true => Reads::More,
                false => Reads::Answer,
            };
            if let Some((inp, sizes)) = intrinsic_input {
                let limits = rec.allows && !ineligible;
                self.record_observation_inner(
                    caller,
                    rec.child,
                    rec.child_solver,
                    CacheInput::Intrinsic(inp),
                    FrameAnswer::Intrinsic(sizes),
                    None,
                    if limits { Reads::Limits } else { reads },
                );
            }
            if let Some((ms_id, layout)) = measured {
                #[cfg(debug_assertions)]
                if let Some(layout) = layout {
                    let arena = &self.state.arena;
                    let height = arena.with(layout, |f| f.size.height);
                    arena.retain_space(ms_id);
                    let first = *heights.entry((rec.child, ms_id)).or_insert(height);
                    assert_eq!(first, height, "{:?} has two content heights", rec.child);
                }
                self.record_observation_inner(
                    caller,
                    rec.child,
                    rec.child_solver,
                    CacheInput::Box(CacheKind::Measure, ms_id, child_epoch),
                    FrameAnswer::Layout(layout.unwrap_or(rec.fragment)),
                    None,
                    reads,
                );
                self.state.arena.release_space(ms_id);
            }
            self.record_observation_inner(
                caller,
                rec.child,
                rec.child_solver,
                CacheInput::Box(CacheKind::Layout, space_id, child_epoch),
                FrameAnswer::Layout(rec.fragment),
                child_run,
                reads,
            );
            if rec.intrinsic_sizes.is_some() && !self.tree.children(rec.child).is_empty() {
                self.note_unrecorded_widths(rec.child);
            }
            #[cfg(debug_assertions)]
            if let Some((mut only, held)) = only {
                let cache = self.state.caches.cache_for(&self.state.arena, rec.child);
                let obs = cache.observed.as_deref();
                assert_eq!(obs, Some(&*only), "of {:?} by {:?}", rec.child, rec.parent);
                assert!(cache.held().eq(held), "the cache of {:?}", rec.child);
                only.release_all(&self.state.arena);
            }
            #[cfg(debug_assertions)]
            if ineligible {
                let obs = self.state.caches.observation(&rec.child);
                let stops = obs.is_some_and(|obs| obs.missed == Missed::Nothing);
                assert!(!stops, "{:?} has a gap and is a boundary", rec.child);
            }
        }
        for node in lack_height {
            if let Some(obs) = self.state.caches.observation_mut(&node) {
                if obs.missed == Missed::Nothing {
                    obs.missed = Missed::Height;
                }
            }
        }
        // A later record of the same pass can have completed one. `Standing` outlives the next run of
        // the turn, which `Unmatched` does not, and questions of a measuring frame rest on that.
        for node in unmatched {
            if let Some(obs) = self.state.caches.observation_mut(&node) {
                if obs.missed == Missed::Asked {
                    obs.missed = Missed::Unmatched;
                }
            }
        }
        // A box's own record follows those of its children.
        for node in gaps {
            if let Some(obs) = self.state.caches.observation_mut(&node) {
                obs.set_gaps();
            }
        }
        #[cfg(debug_assertions)]
        for (_, space) in heights.into_keys() {
            self.state.arena.release_space(space);
        }
    }
}
