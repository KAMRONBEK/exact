//! Asking one question of the job, and the frames that answer it.
use super::*;

/// The parts of a job a question reads and writes. The tree is only read, so a cold run
/// that borrows it can ask a question of its own.
pub(crate) struct Asking<'a, T> {
    pub(crate) tree: &'a T,
    pub(crate) registry: &'a SolverRegistry,
    pub(crate) state: &'a mut JobState,
}

impl<T: LayoutTree> Asking<'_, T> {
    #[inline(never)]
    pub(crate) fn ask(
        &mut self,
        work: &mut Work,
        mut q: Question,
        budget: Option<&mut Budget>,
    ) -> Result<(), LayoutRefusal> {
        #[cfg(debug_assertions)]
        assert!(
            self.state.txn.undone.is_none() || self.state.deferred.roots.is_empty(),
            "a question after a rollback, before `settle` drops the first layouts it undid"
        );
        if !self.tree.contains(q.node) {
            return Err(LayoutRefusal::UnknownNode);
        }
        let root = work.stack.is_empty() && !work.nested;
        if root && self.tree.has_unread_keywords(q.node) {
            return Err(LayoutRefusal::MisplacedFlexItemKeywords);
        }
        let writing = match &q.kind {
            QuestionKind::Layout(space) | QuestionKind::Measure(space) => space.writing,
            QuestionKind::Intrinsic(input) => input.writing,
        };
        if writing.mode.is_unsupported() {
            return Err(LayoutRefusal::UnsupportedWritingMode);
        }
        self.tree.check_subtree(q.node)?;
        // A column container and the block flow it measures at the same
        // node answer different questions, including on a cache hit.
        if q.solver == Solver::Block
            && self.tree.style(q.node).establishes_columns()
            && !work
                .stack
                .last()
                .is_some_and(|caller| caller.node == q.node)
        {
            q.solver = Solver::Columns;
        }
        let caller = work
            .record_observations
            .then(|| {
                work.stack.last().map(|f| Caller {
                    node: f.node,
                    solver: f.solver_id,
                    epoch: self.tree.epoch(f.node),
                    run: f.joins.unwrap_or(f.run_serial),
                    joined: f.joins.is_some(),
                    earlier: f.joins.is_some_and(|run| run <= self.state.txn.run_before),
                    measuring: f.run_serial == 0,
                })
            })
            .flatten();
        let kind = if matches!(q.kind, QuestionKind::Measure(_)) {
            CacheKind::Measure
        } else {
            CacheKind::Layout
        };
        if let QuestionKind::Layout(space) | QuestionKind::Measure(space) = &mut q.kind {
            if !(work.preserve_layout_root && root) {
                space.layout_root = root;
            }
            if let Some(leaf) = self
                .registry
                .leaf
                .filter(|_| self.tree.has_measured_leaf(q.node))
            {
                (leaf.apply_offer)(self.tree, q.node, space)?;
            }
        }
        let epoch = self.tree.epoch(q.node);
        let input = match &mut q.kind {
            QuestionKind::Layout(space) | QuestionKind::Measure(space) => {
                let deps = self.tree.deps(q.node);
                // The grid's row sizing reads the minimum offer even without a percentage.
                let grid_reads;
                let deps =
                    if q.solver == Solver::Grid && space.available[1] == Available::MinContent {
                        grid_reads = SubtreeDeps {
                            available_block: 1,
                            ..*deps
                        };
                        &grid_reads
                    } else {
                        deps
                    };
                space.normalize_in_place(deps, self.tree.hints(q.node));
                let layout_measures = kind == CacheKind::Measure
                    && matches!(q.solver, Solver::Flex | Solver::Grid)
                    && self.has_builtin_solver(q.solver);
                let id = self.state.arena.intern_normalized_space(space);
                let cached = (!self.state.caches.is_empty())
                    .then(|| self.state.caches.get(&q.node))
                    .flatten()
                    .filter(|cache| cache.may_answer(epoch));
                if let Some(cache) = cached {
                    let find = |kind| Some((cache.lookup(q.solver, kind, (id, epoch))?, kind));
                    let hit = find(kind).or_else(|| {
                        let (hit, _) = find(CacheKind::Layout).filter(|_| layout_measures)?;
                        // Only this would have a grid size its rows in another way.
                        debug_assert!(
                            q.solver != Solver::Grid || space.block_measurement_target().is_none(),
                            "{:?} was laid out where only its height is measured",
                            q.node
                        );
                        Some((hit, CacheKind::MeasuredByLayout))
                    });
                    if let Some(((frag_id, proof), kind)) = hit {
                        let answer = FrameAnswer::Layout(frag_id);
                        if work.record_observations && caller.is_some() {
                            let input = CacheInput::Box(kind, id, epoch);
                            self.record_observation(
                                caller.as_ref(),
                                q.node,
                                q.solver,
                                input,
                                answer,
                                None,
                            );
                        }
                        self.state.arena.release_space(id);
                        self.state.arena.retain(frag_id);
                        work.answer = Some(Ok(answer));
                        work.answer_proof = Some(proof);
                        return Ok(());
                    }
                }
                CacheInput::Box(kind, id, epoch)
            }
            QuestionKind::Intrinsic(i) => {
                i.epoch = epoch;
                *i = i.normalize_for(
                    q.solver,
                    self.tree.deps(q.node),
                    self.tree.hints(q.node),
                    self.tree.style(q.node),
                    self.tree.has_measured_leaf(q.node),
                );
                let cache = self.state.caches.get(&q.node);
                // Asked alone, the box may have to leave records this time.
                let alone = work.record_observations && caller.is_none();
                let own = work.record_observations
                    && caller.as_ref().is_some_and(|caller| caller.node == q.node);
                let found = (cache.and_then(|cache| cache.widths(q.solver, i)))
                    .filter(|&(_, unrecorded)| !(unrecorded && alone));
                // Widths that depend on a height are recorded without the height they had.
                let found = found.or_else(|| {
                    let height = self.tree.hints(q.node).intrinsic_depends_on_block != 0;
                    if !work.record_observations || alone || height {
                        return None;
                    }
                    let held = self.state.caches.observation(&q.node)?;
                    Some((held.held_widths(q.solver, i)?, held.unrecorded_widths()))
                });
                let found = found.filter(|found| {
                    let unrecorded = found.1;
                    !own || self.note_own_widths(q.node, unrecorded) || !unrecorded
                });
                if own && found.is_none() {
                    self.note_own_widths(q.node, false);
                }
                if let Some((sizes, unrecorded)) = found {
                    let answer = FrameAnswer::Intrinsic(sizes);
                    if work.record_observations && caller.is_some() {
                        let input = CacheInput::Intrinsic(*i);
                        self.record_observation(
                            caller.as_ref(),
                            q.node,
                            q.solver,
                            input,
                            answer,
                            None,
                        );
                        if unrecorded && !own {
                            self.note_unrecorded_widths(q.node);
                        }
                    }
                    work.answer = Some(Ok(answer));
                    return Ok(());
                }
                CacheInput::Intrinsic(*i)
            }
        };
        let started = self.start(work, &mut q, input, caller, budget);
        if started.is_err() {
            input.release(&self.state.arena);
        }
        started
    }

    /// Answers a question that no cache answers within `budget`, or puts its frame on the
    /// stack. The caller releases the input of a refused one.
    fn start(
        &mut self,
        work: &mut Work,
        q: &mut Question,
        mut input: CacheInput,
        caller: Option<Caller>,
        budget: Option<&mut Budget>,
    ) -> Result<(), LayoutRefusal> {
        if self.state.deferred.part_written() {
            self.write_asked_of(q.node);
        }
        let leaf_source = if self.tree.has_leaf_storage()
            && matches!(q.solver, Solver::Block | Solver::Flex | Solver::Grid)
        {
            self.tree.leaf_source(q.node)
        } else {
            None
        };
        let (solver, poolable) = if let Some(source) = leaf_source {
            let leaf = self
                .registry
                .leaf
                .ok_or(LayoutRefusal::UnlinkedSolver("measured leaf"))?;
            if let Some(budget) = budget.filter(|b| b.remaining > 0) {
                budget.charge(1);
                let key = match input {
                    CacheInput::Box(_, s, e) => Some((s, e)),
                    _ => None,
                };
                let ctx = StepContext {
                    prior: None,
                    tree: self.tree,
                    arena: &self.state.arena,
                    node: q.node,
                    key,
                    child: None,
                    child_proof: None,
                    provisional: None,
                    shaping: &[],
                    inline_cache: None,
                };
                let answer = (leaf.answer)(
                    &q.kind,
                    source.map(Rc::as_ref),
                    &ctx,
                    self.tree.epoch(q.node),
                    &mut self.state.leaf_memos,
                    budget,
                )?;
                self.finish_inline_answer(work, caller.as_ref(), q.node, q.solver, input, answer);
                return Ok(());
            }
            ((leaf.frame)(&q.kind, source.cloned()), false)
        } else {
            let save_root_cold = budget.is_none()
                && work.stack.is_empty()
                && self.registry.is_default()
                && !work.record_observations
                && Work::pool_slot(q.solver).is_some();
            // The fast paths decline a box with words of its own. Only a first layout notes that,
            // for the pass that settles it.
            let text = self.registry.beside_fast_paths
                && work.record_observations
                && !self.tree.text(q.node).is_empty();
            if self.registry.is_default() && !text {
                if let Some(budget) = budget.filter(|b| {
                    b.remaining > 0
                        && (!work.record_observations
                            || !self.state.may_resume(q.node, input)
                            // What a saved list spares of a short one is less than a frame costs.
                            || self.tree.children(q.node).len() < 8
                            || (q.solver == Solver::Grid
                                && self.tree.style(q.node).display.is_grid_lanes()))
                }) {
                    if let Some(outcome) = self.try_ask_inline(work, q, input, budget) {
                        self.finish_inline_answer(
                            work,
                            caller.as_ref(),
                            q.node,
                            q.solver,
                            input,
                            outcome?,
                        );
                        return Ok(());
                    }
                }
            }
            // These two find both widths, so they are asked for both, and the answer serves
            // either question. A flex container and a text can leave out the minimum.
            if let (Solver::Block | Solver::Grid, QuestionKind::Intrinsic(asked)) =
                (q.solver, &mut q.kind)
            {
                asked.max_content_only = false;
                input = CacheInput::Intrinsic(*asked);
            }
            let framed = if let Some(framed) = self.registry.configured_frame(q) {
                (framed?, false)
            } else {
                let pooled = work.pop_pooled_frame(q.solver, q.node, &q.kind);
                let build = || self.registry.factory(q.solver)(q.node, &q.kind);
                (pooled.map_or_else(build, Ok)?, true)
            };
            if save_root_cold {
                work.root_cold = Some(q.kind.clone());
            } else {
                self.state.any_general = true;
            }
            framed
        };
        // Frames read the records of the layout before.
        if work.record_observations && !work.nested {
            self.state.deferred.collecting = None;
            if !self.state.deferred.part_written() {
                self.apply_waiting();
            }
        }
        work.stack.push(ActiveFrame {
            poolable,
            solver_id: q.solver,
            node: q.node,
            caller,
            run_serial: 0,
            joins: None,
            input,
            solver,
            shaping: Vec::new(),
            provisional: None,
        });
        self.state.enter(self.tree, work);
        Ok(())
    }

    /// Keeps the answer of the frame on top of the stack and hands it to the frame below.
    pub(crate) fn finish_frame(&mut self, w: &mut Work, mut answer: FrameAnswer) {
        w.clear_answer(&self.state.arena);
        let frame = w.stack.pop().unwrap();
        debug_assert!(
            self.state.any_general || self.tree.leaf_source(frame.node).is_some(),
            "a resize would not know that the general solver laid out {:?}",
            frame.node
        );
        let cache = self.state.caches.cache_for(&self.state.arena, frame.node);
        let mut provisional = frame.provisional;
        let mut proof = None;
        match (answer, frame.input) {
            (FrameAnswer::Layout(id), CacheInput::Box(kind, space, epoch)) => {
                let id = if provisional.is_none() {
                    let (f_proof, f_prov) =
                        cache.store_finished(frame.solver_id, kind, id, space, epoch, false);
                    proof = Some(f_proof);
                    provisional = f_prov;
                    id
                } else {
                    let (f_proof, f_prov, updated) = LayoutJob::<T>::finish_provisional(
                        &self.state.arena,
                        cache,
                        frame.solver_id,
                        kind,
                        id,
                        space,
                        epoch,
                        provisional,
                        false,
                    );
                    proof = Some(f_proof);
                    provisional = f_prov;
                    answer = updated;
                    let FrameAnswer::Layout(id) = updated else {
                        unreachable!()
                    };
                    id
                };
                frame.finished_children(&mut self.state.bookmarks, &self.state.arena, id);
                if w.stack.is_empty() {
                    self.state.last_root_run_serial = frame.run_serial;
                }
            }
            (FrameAnswer::Intrinsic(s), CacheInput::Intrinsic(k)) => {
                if provisional.is_none() {
                    cache.store_intrinsic(frame.solver_id, k, s);
                }
            }
            _ => panic!("solver answered a different question"),
        }
        if w.record_observations && !w.stack.is_empty() {
            self.record_observation(
                frame.caller.as_ref(),
                frame.node,
                frame.solver_id,
                frame.input,
                answer,
                Some(frame.run_serial),
            );
        }
        if let Some(parent) = w.stack.last_mut() {
            parent.provisional = parent.provisional.max(provisional);
        }
        if frame.poolable {
            w.recycle_frame(frame.solver_id, frame.solver);
        }
        w.answer = Some(Ok(answer));
        w.answer_proof = proof;
    }

    /// `answer_whole` for a fast run that records, whose own records wait in the sink meanwhile.
    /// The box is the root of its frames: they record what they ask of its children, and the
    /// fast run records what it asked of the box. Leaves the run of the answer in the sink, or
    /// 0 where a cache had it.
    #[inline(never)]
    pub(super) fn answer_recorded(
        &mut self,
        work: &mut Work,
        q: Question,
        budget: &mut Budget,
    ) -> Option<FrameAnswer> {
        let node = q.node;
        let stack = core::mem::take(&mut work.stack);
        // A nested cold pass resets its own list of completed runs.
        #[cfg(debug_assertions)]
        let ended = core::mem::take(&mut work.cold_obs.ended);
        let records = core::mem::take(&mut work.cold_obs.records);
        let bookmarks = core::mem::take(&mut work.cold_obs.bookmarks);
        let kept = core::mem::take(&mut work.cold_obs.kept);
        let measured = core::mem::take(&mut work.cold_obs.measured);
        let any_measured = core::mem::take(&mut work.cold_obs.any_measured);
        self.state.any_handed_over = true;
        // A box can be answered without a pass of its own, and then takes this for its run.
        work.cold_obs.last_serial = 0;
        let last_run = core::mem::take(&mut self.state.last_root_run_serial);
        // The runs of the fast run are those after the state's count, which stays where it is.
        let first = work.cold_obs.pass_serial;
        let base = core::mem::replace(&mut self.state.pass_serial, first);
        // From here on the record of the box is read, and the fast run writes what waits only when
        // it ends. A write can take a number for a run, which must not be one of the fast run's.
        // The box was asked by the one around it or by one further out.
        let mut around = self.tree.parent(node);
        while let Some(asker) = around.filter(|_| self.state.deferred.waits(node)) {
            self.write_asked_of(asker);
            around = self.tree.parent(asker);
        }
        // General frames take a cached layout as it is, so one that a boundary below has outdated
        // is renewed first. Where the cache is emptied instead, the box's last layout is in the
        // records that wait. Saved rows answer only while the box's record names their layout.
        if !self.state.renew(self.tree, node) || self.state.asks_for_rows(node, &q.kind) {
            self.state.deferred.collecting = None;
            self.apply_waiting();
        }
        // These frames record at once, and the fast run around them may still wait. The records
        // that they read can be older than a resize that waits: an edit then climbs further.
        let collecting = self.state.deferred.collecting.take();
        self.state.txn.framed |= collecting.is_some();
        // The fast run records the answer. A rollback drops that record if it still waits.
        self.state.txn.note_cached(node);
        // The boxes inside record this run at once. In a pass that asks the box again, the
        // second run joins the first.
        let handed_over = self.state.txn.handed_over.iter().rev();
        let before = (handed_over.filter(|h| h.0 == node && h.2 > base)).map(|h| h.2);
        let joins = before
            .last()
            .or_else(|| self.state.joins_standing(self.tree, node));
        let outer = core::mem::replace(&mut work.joins, joins);
        let beside = self.state.deferred.beside_waiting;
        self.state.deferred.beside_waiting |= collecting.is_some() && self.state.notes_measures();
        let answer = self.answer_whole(work, q, budget);
        self.state.deferred.beside_waiting = beside;
        work.joins = outer;
        self.state.deferred.collecting = collecting;
        let run = core::mem::replace(&mut self.state.last_root_run_serial, last_run);
        // The fast run that records it can still decline as a whole. The general one in its place
        // then finds this layout in the cache.
        let noted = run != 0 && self.state.notes_measures();
        if let Some(FrameAnswer::Layout(id)) = answer.filter(|_| noted) {
            debug_assert!((self.state.txn.handed_over.last()).is_none_or(|last| last.1 < id));
            self.state.txn.handed_over.push((node, id, run));
        }
        debug_assert!(
            runs::recorded(run, base + 1..=first, joins),
            "{node:?} has a run of the pass that waits"
        );
        #[cfg(debug_assertions)]
        {
            self.state.handed_over_until = self.state.pass_serial;
        }
        let sink = &mut work.cold_obs;
        sink.pass_serial = core::mem::replace(&mut self.state.pass_serial, base);
        #[cfg(debug_assertions)]
        {
            sink.ended = ended;
        }
        (sink.records, sink.bookmarks, sink.kept) = (records, bookmarks, kept);
        (sink.measured, sink.any_measured) = (measured, any_measured);
        if let Some(FrameAnswer::Layout(id)) = answer.filter(|_| noted) {
            sink.measured.push((id, run, Some(node)));
        }
        sink.hands_over = true;
        sink.handed_after = !sink.records.is_empty();
        // Without this the box counts as laid out by an unknown run, and an edit inside it does
        // not stop there.
        sink.last_serial = run;
        work.stack = stack;
        answer
    }

    #[inline(never)]
    pub(crate) fn finish_inline_answer(
        &mut self,
        work: &mut Work,
        caller: Option<&Caller>,
        node: NodeKey,
        solver: Solver,
        input: CacheInput,
        answer: FrameAnswer,
    ) {
        if !self.state.bookmarks.is_empty() {
            self.state.bookmarks.remove(&self.state.arena, &node);
        }
        let layout = matches!(input, CacheInput::Box(CacheKind::Layout, ..));
        let joins = match caller {
            Some(caller) if layout => self.state.joins(node, caller),
            Some(_) => None,
            None => work.joins,
        };
        match (answer, input) {
            (FrameAnswer::Layout(id), CacheInput::Box(kind, space, epoch)) => {
                let cache = self.state.caches.cache_for(&self.state.arena, node);
                let (proof, f_prov) = cache.store_finished(
                    solver,
                    kind,
                    id,
                    space,
                    epoch,
                    !self.state.txn.active && !work.record_observations,
                );
                if work.record_observations {
                    let serial = self.drain_cold_observations(work, (id, kind), joins);
                    if work.stack.is_empty() {
                        self.state.last_root_run_serial = serial;
                    } else {
                        self.record_observation(caller, node, solver, input, answer, Some(serial));
                    }
                }
                if let Some(parent) = work.stack.last_mut() {
                    parent.provisional = parent.provisional.max(f_prov);
                }
                work.answer = Some(Ok(answer));
                work.answer_proof = Some(proof);
            }
            (FrameAnswer::Intrinsic(s), CacheInput::Intrinsic(k)) => {
                let unrecorded = work.record_observations && !self.tree.children(node).is_empty();
                // A question for more than a height has no room for the mark.
                if !unrecorded || k.stretch_fit == [None; 2] {
                    let cache = self.state.caches.cache_for(&self.state.arena, node);
                    cache.store_widths(solver, k, s, unrecorded);
                }
                if work.record_observations && !work.stack.is_empty() {
                    self.record_observation(caller, node, solver, input, answer, Some(0));
                }
                if unrecorded && caller.is_some_and(|caller| caller.node == node) {
                    self.note_own_widths(node, true);
                } else if unrecorded {
                    self.note_unrecorded_widths(node);
                }
                work.answer = Some(Ok(answer));
            }
            _ => panic!("solver answered a different question"),
        }
    }

    /// Answers `q` whole, with the frames above those already on the stack, for a run whose
    /// budget has no end. `None` when the answer is refused or provisional, or a box in it cannot be
    /// renewed after an edit: the box that asked is then answered by a frame itself.
    #[inline(never)]
    pub(super) fn answer_whole(
        &mut self,
        work: &mut Work,
        q: Question,
        budget: &mut Budget,
    ) -> Option<FrameAnswer> {
        let base = work.stack.len();
        let outer = core::mem::replace(&mut work.nested, true);
        let mut provisional = false;
        let mut next = Some(q);
        loop {
            let refused = match next.take() {
                // A box that was asked for its widths counts as new, and an absolute box in it can
                // still have its answer from before the edit.
                Some(q) => {
                    !self.state.renew(self.tree, q.node) || self.ask(work, q, Some(budget)).is_err()
                }
                None if work.stack.len() == base => break,
                None => match self.state.step_top(work, self.tree, budget) {
                    FrameStep::Continue => false,
                    FrameStep::Ask(q) => {
                        work.clear_answer(&self.state.arena);
                        next = Some(q);
                        false
                    }
                    FrameStep::Finish(answer) => {
                        provisional = work.stack[base].provisional.is_some();
                        self.finish_frame(work, answer);
                        false
                    }
                    FrameStep::Shape(inputs) => !self.state.shape_sync(work, inputs),
                    FrameStep::Refuse(_) => true,
                },
            };
            if refused {
                work.clear_answer(&self.state.arena);
                while work.stack.len() > base {
                    let frame = work.stack.pop().unwrap();
                    frame.input.release(&self.state.arena);
                }
                break;
            }
        }
        work.nested = outer;
        work.answer_proof = None;
        let answer = work.answer.take()?.ok()?;
        if let FrameAnswer::Layout(id) = answer {
            provisional = self.state.arena.with(id, |f| f.provisional.is_some());
            if provisional {
                self.state.arena.release(id);
            }
        }
        (!provisional).then_some(answer)
    }
}

impl JobState {
    /// The numbers after `pass_serial` are given next. A box handed over has recorded runs, which
    /// stand even where the run that waited for it declines.
    #[inline]
    pub(crate) fn assert_new_runs(&self, _node: NodeKey) {
        #[cfg(debug_assertions)]
        assert!(
            self.pass_serial >= self.handed_over_until,
            "{_node:?} takes the run of a box handed over"
        );
    }
}
