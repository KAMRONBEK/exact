use super::*;

impl LayoutJob {
    /// A turn that only gives `leaf` another source changes the content widths of no boxes but
    /// those around it: the others keep those of the turn before.
    pub(super) fn keep_widths_beside(&mut self, leaf: NodeKey) {
        let turn = self.tree.turn();
        let Some(work) = &mut self.state.spare_work else {
            return;
        };
        if work.memos_of.0 .0 + 1 < turn.0 {
            return;
        }
        work.memos_of.0 = turn;
        let mut around = Some(leaf);
        while let Some(node) = around {
            work.intrinsic_memos.set_aside(node);
            around = self.tree.parent(node);
        }
    }

    /// Records the layout a root's last run accepted.
    pub(super) fn record_root(
        &mut self,
        node: NodeKey,
        solver: Solver,
        space: SpaceId,
        id: FragmentId,
    ) {
        let input = CacheInput::Box(CacheKind::Layout, space, self.tree.epoch(node));
        let run = self.state.last_root_run_serial;
        let run = (run != 0).then_some(run);
        let answer = FrameAnswer::Layout(id);
        self.asking()
            .record_observation(None, node, solver, input, answer, run);
    }

    /// Run a single isolated question on `node` (preserving `space.layout_root`) without
    /// updating `self.state.accepted` or running `ReceiptDiffJob`. `joins` is the
    /// serial its run shares with those of the parent's other questions.
    pub(super) fn run_isolated<'a>(
        &'a mut self,
        node: NodeKey,
        solver: Solver,
        kind: QuestionKind,
        joins: Option<u64>,
        slices: &'a LayoutCheckpoints,
        counts: &'a mut RevalidationResult,
    ) -> impl core::future::Future<Output = Result<FrameAnswer, LayoutRefusal>> + 'a {
        self.state.last_root_run_serial = 0;
        let mut work = self.state.work();
        work.joins = joins;
        work.preserve_layout_root = true;
        // A polled layout records each answer in the step that produced it. A second
        // flush over unrecorded answers must wait for the same settle (LLP 1186.006 D2).
        let deferred = self.state.deferred.roots.contains(&node);
        work.record_observations = !deferred
            && (!slices.unbounded()
                || self.state.accepted_roots.contains_key(&node)
                || self.state.caches.observation(&node).is_some());
        if !work.record_observations && !deferred {
            self.state.deferred.roots.push(node);
        }
        if !work.record_observations {
            self.state.deferred.note_waiting();
        }
        let env = match &kind {
            QuestionKind::Layout(space) | QuestionKind::Measure(space) => space.env,
            QuestionKind::Intrinsic(input) => input.env,
        };
        let turn = self.tree.turn();
        let (made, made_env) = work.memos_of;
        // A turn that only changes a root changes few content widths.
        let resizes = self.state.deferred.collecting.is_some() || self.state.deferred.early;
        let resizes = resizes && made.0 + 1 == turn.0;
        let settles = self.state.deferred.settling.is_some();
        let kept = !settles && env == made_env && (made == turn || resizes);
        work.keep_memos(&self.state.arena, kept, (turn, env));
        if resizes {
            work.intrinsic_memos.forget_root(&self.tree, node);
        }
        // Ask before creating the future so it need not hold the question's space.
        let root_q = Question { solver, node, kind };
        let asked = if self.tree.children(node).len() >= crate::incremental::RESUMED
            && self.state.bookmarks.get(&node).is_some()
            && !self.tree.style(node).display.is_grid_lanes()
        {
            self.ask(&mut work, root_q, None)
        } else {
            work.pending_ask = Some(root_q);
            Ok(())
        };
        if asked.is_ok() {
            self.state.current = Some(work);
        }
        async move {
            asked?;
            let step = |budget: &mut Budget| {
                let before = budget.spent;
                let answer = self.step_until_answer(budget, counts);
                counts.spent = counts.spent.saturating_add(budget.spent - before);
                answer.transpose()
            };
            slices.advance(step).await
        }
    }

    /// The box whose solver refused last in this transaction, and why.
    pub fn refused(&self) -> Option<(NodeKey, LayoutRefusal)> {
        self.state.refused
    }

    /// How many boxes edits have asked for their widths to find that those stay.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn widths_asked_alone(&self) -> u32 {
        self.state.widths_asked_alone
    }

    /// Step an isolated `Work` until its root stack finishes and yields `FrameAnswer`.
    pub(super) fn step_until_answer(
        &mut self,
        budget: &mut Budget,
        counts: &mut RevalidationResult,
    ) -> Result<Option<FrameAnswer>, LayoutRefusal> {
        while budget.remaining > 0 {
            let Some(w) = self.state.current.as_mut() else {
                return Err(LayoutRefusal::UnsupportedSpace);
            };
            if w.pending_ask.is_some() {
                let mut w = self.state.current.take().unwrap();
                let q = w.pending_ask.take().unwrap();
                if let Err(e) = self.ask(&mut w, q, Some(budget)) {
                    self.state.refused = w.stack.last().map(|frame| (frame.node, e));
                    self.state.retire(w);
                    return Err(e);
                }
                let (cold_q, cold_leaf) = w.cold_obs.take_counts();
                if cold_q != 0 {
                    counts.child_questions = counts.child_questions.saturating_add(cold_q);
                    #[cfg(debug_assertions)]
                    {
                        budget.layout_work.child_questions =
                            budget.layout_work.child_questions.saturating_add(cold_q);
                        counts.measured_leaf_questions =
                            counts.measured_leaf_questions.saturating_add(cold_leaf);
                    }
                    #[cfg(not(debug_assertions))]
                    let _ = cold_leaf;
                }
                if w.stack.is_empty() {
                    let ans = w.answer.take().expect("isolated question answered")?;
                    self.state.recycle_work(w);
                    return Ok(Some(ans));
                }
                self.state.current = Some(w);
                continue;
            }
            if w.stack.is_empty() {
                let mut w = self.state.current.take().unwrap();
                let ans = w.answer.take().expect("isolated question answered")?;
                self.state.recycle_work(w);
                return Ok(Some(ans));
            }
            // A frame that waits for what its box saved takes a charge for each part read.
            if w.resuming.get_mut().is_some() {
                let mut w = self.state.current.take().unwrap();
                budget.charge(1);
                self.state.enter(&self.tree, &mut w);
                self.state.current = Some(w);
                continue;
            }
            let next = self.state.step_frame(&self.tree, budget);
            match next {
                FrameStep::Continue => {}
                FrameStep::Ask(q) => {
                    counts.child_questions = counts.child_questions.saturating_add(1);
                    #[cfg(debug_assertions)]
                    {
                        budget.layout_work.child_questions += 1;
                        counts.measured_leaf_questions +=
                            u32::from(self.tree.has_measured_leaf(q.node));
                    }
                    // Consume the previous answer now, even if the next question
                    // has to wait for a fresh budget.
                    let w = self.state.current.as_mut().unwrap();
                    w.clear_answer(&self.state.arena);
                    w.pending_ask = Some(q);
                }
                FrameStep::Refuse(error) => {
                    let w = self.state.current.take().unwrap();
                    self.state.refused = w.stack.last().map(|frame| (frame.node, error));
                    self.state.retire(w);
                    return Err(error);
                }
                FrameStep::Shape(inputs) => {
                    let mut w = self.state.current.take().unwrap();
                    if self.state.shape_sync(&mut w, inputs) {
                        self.state.current = Some(w);
                    } else {
                        self.state.retire(w);
                        return Err(LayoutRefusal::UnlinkedSolver("shaping"));
                    }
                }
                FrameStep::Finish(answer) => {
                    let mut w = self.state.current.take().unwrap();
                    self.asking().finish_frame(&mut w, answer);
                    if w.stack.is_empty() {
                        let answer = w.answer.take().unwrap()?;
                        self.state.recycle_work(w);
                        return Ok(Some(answer));
                    }
                    self.state.current = Some(w);
                }
            }
        }
        Ok(None)
    }

    /// Mark every box above a boundary that held. The walk does not stop at a marked
    /// box: a box asked since its mark is unmarked while boxes above it still are.
    pub(super) async fn mark_patched_ancestors(
        &mut self,
        child: NodeKey,
        mut node: Option<NodeKey>,
        slices: &LayoutCheckpoints,
    ) {
        // The overlay looks the parent's bookmark up, once.
        if let (Some(parent), Some(i)) = (node, self.tree.child_index(child)) {
            self.state.bookmarks.overlay(&parent, i);
        }
        let mut walked = 0;
        while let Some(id) = node {
            self.child_changed(id);
            let Some(obs) = self.state.caches.observation(&id) else {
                break;
            };
            node = obs.parent();
            let old = obs.held;
            if old != Held::Below {
                if self.state.txn.saves_observed_field(id) {
                    self.state.txn.undo.push(TxnUndo::Held { key: id, old });
                }
                self.state.any_patched_descendant = true;
                self.state.caches.observation_mut(&id).unwrap().held = Held::Below;
            }
            walked += 1;
            if walked % LEVELS == 0 {
                slices.charge().await;
            }
        }
    }

    /// Read the currently accepted fragment for `node` (works for both layout roots and
    /// short-circuited subtrees). Public for tests.
    ///
    /// What is recorded of the box can be of another layout: one that its parent tried, or one
    /// from before the parent answered from an earlier layout. So it is found in the layout of
    /// the box above it, and kept with those above until the next operation: reading many
    /// boxes takes a step for each, whatever their depth.
    /// A box moved or given another `position` in the open turn can have none until its layout.
    pub fn accepted_fragment(&self, node: NodeKey) -> Option<FragmentId> {
        if !self.tree.contains(node) {
            return None;
        }
        let mut placed = self.state.placed.borrow_mut();
        let (mut path, mut at) = (alloc::vec![], node);
        let mut found = loop {
            if let Some(hit) = placed.get(&at) {
                break hit.map(|p| p.fragment);
            }
            if let Some(root) = self.state.accepted_roots.get(&at) {
                placed.insert(at, Some(Located::new(root.2)));
                break Some(root.2);
            }
            path.push(at);
            at = self.tree.parent(at)?;
        };
        for &next in path.iter().rev() {
            found = self.placed_above(next, &mut placed);
            placed.insert(next, found.map(Located::new));
        }
        found
    }

    /// The layout of `node` that the host has. The one on record, `recorded`, can have another
    /// baseline that nobody reads, where a turn laid the box out twice and one answer was of before.
    /// `WALK`: each caller has its own copy, which the compiler then inlines.
    pub(super) async fn held_by_host<const WALK: bool>(
        &self,
        node: NodeKey,
        recorded: FragmentId,
        slices: &LayoutCheckpoints,
    ) -> FragmentId {
        if !self.tree.has_any_old_baselines() || self.tree.has_measured_leaf(node) {
            return recorded;
        }
        // Each box was placed by the one that asked it, whatever its style says since.
        let (mut path, mut at) = (alloc::vec![], node);
        let mut held = loop {
            let live = self.state.patched_live.get(&at).map(|p| p.0);
            let root = || self.state.accepted_roots.get(&at).map(|root| root.2);
            if let Some(held) = live.or_else(root) {
                break held;
            }
            path.push(at);
            if path.len() % LEVELS == 0 {
                slices.charge().await;
            }
            let above = self.state.caches.observation(&at).and_then(|o| o.parent());
            let Some(above) = above else {
                debug_assert!(false, "no box placed {at:?}, around {node:?}");
                return recorded;
            };
            at = above;
        };
        while let Some(next) = path.pop() {
            if path.len() % LEVELS == LEVELS - 1 {
                slices.charge().await;
            }
            let Some(found) = self.placed_in(held, next, self.tree.child_index(next)) else {
                debug_assert!(
                    false,
                    "{next:?}, around {node:?}, is not where it was asked"
                );
                return recorded;
            };
            held = found;
        }
        held
    }

    /// The layout of `node` that the layout `above` places, looked for at `index` in its list first.
    fn placed_in(
        &self,
        above: FragmentId,
        node: NodeKey,
        index: Option<usize>,
    ) -> Option<FragmentId> {
        let arena = self.arena();
        arena.with(above, |f| {
            let is = |placed: &PlacedChild| {
                let child = self.published_child(placed.fragment);
                arena.with(child, |c| c.node == node).then_some(child)
            };
            // Hidden boxes before it are not in the list.
            let before = |i| (0..=i).rev().filter_map(|i| f.children.get(i));
            let near = index.and_then(|i| before(i).find_map(is));
            near.or_else(|| f.children.iter().find_map(is))
        })
    }

    /// Finds `node` in the layout of the nearest box above it that has one, or, if it is
    /// positioned, of any box above it: its containing block places it.
    fn placed_above(&self, node: NodeKey, placed: &mut Placements) -> Option<FragmentId> {
        let arena = self.arena();
        let mut index = self.tree.child_index(node);
        let mut above = self.tree.parent(node);
        while let Some(at) = above {
            if let Some(&Some(parent)) = placed.get(&at) {
                let found = arena.with(parent.fragment, |f| {
                    let children = &f.children;
                    if index.is_some() {
                        let skipped = parent.skipped?;
                        // Indexing a placement costs several probes. Let a reader of a
                        // small window stop before it pays for the rest of the list.
                        if usize::from(skipped) / 16 >= children.len() || skipped == u16::MAX {
                            placed.get_mut(&at)?.as_mut()?.skipped = None;
                            self.index_children(at, children, placed);
                            return Some(placed.get(&node)?.as_ref()?.fragment);
                        }
                    }
                    // Hidden boxes before it are absent from the layout.
                    let end = index.map_or(0, |i| (i + 1).min(children.len()));
                    let mut skipped = 0u16;
                    let found = (0..end).rev().chain(end..children.len()).find_map(|i| {
                        let id = self.published_child(children.get(i)?.fragment);
                        if arena.with(id, |c| c.node == node) {
                            return Some(id);
                        }
                        skipped = skipped.saturating_add(1);
                        None
                    });
                    if index.is_some() && skipped != 0 {
                        let count = placed.get_mut(&at)?.as_mut()?.skipped.as_mut()?;
                        *count = count.saturating_add(skipped);
                    }
                    found
                });
                if found.is_some()
                    || !matches!(
                        self.tree.style(node).position,
                        Position::Absolute | Position::Fixed
                    )
                {
                    return found;
                }
            }
            index = None;
            above = self.tree.parent(at);
        }
        None
    }

    /// Keep the direct children in the same table once a reader has searched far enough.
    /// Another parent can still place a positioned descendant.
    fn index_children(&self, parent: NodeKey, children: &ChildList, placed: &mut Placements) {
        for (i, item) in children.iter().enumerate() {
            let id = self.published_child(item.fragment);
            let key = self.arena().with(id, |c| c.node);
            if !self.tree.contains(key)
                || self.tree.parent(key) != Some(parent)
                || self.state.accepted_roots.contains_key(&key)
            {
                continue;
            }
            // Prefer the last piece up to the source position, then the first after it.
            let found = placed.entry(key).or_insert(Some(Located::new(id)));
            if self.tree.child_index(key).is_some_and(|at| i <= at) {
                if let Some(hit) = found {
                    hit.fragment = id;
                }
            }
        }
    }
}

impl Located {
    fn new(fragment: FragmentId) -> Self {
        Self {
            fragment,
            skipped: Some(0),
        }
    }
}

#[test]
fn searching_past_hidden_children_indexes_siblings_and_keeps_the_same_piece() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, BoxStyle::default());
    let rows: Vec<_> = (0..20)
        .map(|_| tree.insert(Some(root), BoxStyle::default()))
        .collect();
    let mut job = LayoutReleases::default().into_job(
        1,
        1,
        tree,
        SolverRegistry::new(|_, _| unreachable!("reading a published layout")),
    );
    // The two outer rows are in reverse order, each in two pieces.
    let pieces = [(19, 0), (19, 1), (0, 0), (0, 1), (18, 0)].map(|(row, index)| {
        job.arena().insert(Fragment {
            node: rows[row],
            index,
            ..Default::default()
        })
    });
    let layout = job.arena().insert(Fragment {
        node: root,
        children: pieces
            .into_iter()
            .map(|fragment| PlacedChild {
                fragment,
                offset: Default::default(),
            })
            .collect(),
        ..Default::default()
    });
    job.state
        .accepted_roots
        .insert(root, (Default::default(), Solver::Block, layout));
    // A layout accepted for a row itself takes precedence over the parent's placement.
    let own = job.arena().insert(Fragment {
        node: rows[18],
        ..Default::default()
    });
    job.state
        .accepted_roots
        .insert(rows[18], (Default::default(), Solver::Block, own));
    for &row in &rows[1..=16] {
        assert_eq!(job.accepted_fragment(row), None);
    }
    assert!(!job.state.placed.borrow().contains_key(&rows[19]));
    assert_eq!(job.accepted_fragment(rows[17]), None);
    assert!(job.state.placed.borrow().contains_key(&rows[19]));
    assert_eq!(job.accepted_fragment(rows[18]), Some(own));
    for (row, piece) in [(19, 1), (0, 2)] {
        assert_eq!(job.accepted_fragment(rows[row]), Some(pieces[piece]));
    }
}
