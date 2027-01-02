//! Revalidate the dirty boundaries against their accepted questions.
use super::observe::{Asked, ObservedQuestions};
use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

/// Every fragment field a parent solver can observe from a child's layout or measure answer. Some
/// solvers ask first whether there is a baseline, so one may be old but not come or go.
pub(crate) fn parent_summary_eq(
    style: &BoxStyle,
    a: &Fragment,
    b: &Fragment,
    keeps_old_baseline: impl FnOnce() -> bool,
) -> bool {
    a.overflow_for_parent(style) == b.overflow_for_parent(style)
        && summary_eq_but_reach(style, [a, b], keeps_old_baseline)
}

/// The same, but for how far the box reaches.
fn summary_eq_but_reach(
    style: &BoxStyle,
    [a, b]: [&Fragment; 2],
    keeps_old_baseline: impl FnOnce() -> bool,
) -> bool {
    let has = |f: &Fragment| [f.baselines.first, f.baselines.last].map(|b| b.is_some());
    if a.size != b.size || a.index != b.index || has(a) != has(b) {
        return false;
    }
    // A table without a shared baseline has it at the content edge of a cell.
    let edges_observable = style.part == Some(BoxPart::TableCell)
        || style.leaf_sizing == LeafSizing::Button
        || (style.display == Display::Block
            && style.overflow[0] == Overflow::Visible
            && style.overflow[1] == Overflow::Visible)
        || a.break_token.is_some()
        || b.break_token.is_some();
    // A flex column adds the captions of a table to its flex basis, its height or the height by
    // its ratio. One that changes in content of the same height moves the rows, or itself.
    let captions_observable = style.display == Display::Table
        && !(style.flex_basis.is_auto() && style.size[1].is_auto() && style.aspect_ratio.is_none());
    fn offsets(f: &Fragment) -> impl Iterator<Item = LayoutPoint> + '_ {
        f.children.iter().map(|child| child.offset)
    }
    (!captions_observable || offsets(a).eq(offsets(b)))
        && (!edges_observable || (a.padding == b.padding && a.border == b.border))
        && a.bfc_block_offset == b.bfc_block_offset
        && a.self_collapsing == b.self_collapsing
        && a.end_margin_strut == b.end_margin_strut
        && a.exclusions_out == b.exclusions_out
        && a.break_token == b.break_token
        && a.out_of_flow == b.out_of_flow
        && (a.proof == HeightProof::Unproved) == (b.proof == HeightProof::Unproved)
        && a.provisional == b.provisional
        && (a.baselines == b.baselines || keeps_old_baseline())
}

impl LayoutJob {
    async fn depth_of(&self, mut node: NodeKey, slices: &LayoutCheckpoints) -> usize {
        let mut depth = 0usize;
        while let Some(p) = self.tree.parent(node) {
            depth += 1;
            node = p;
            if depth % LEVELS == 0 {
                slices.charge().await;
            }
        }
        depth
    }

    /// Incrementally revalidate all dirty nodes against `roots`.
    /// Stops at the lowest relayout boundary whose parent-observable outputs did not change,
    /// and only walks the changed subtrees to build diff receipts.
    pub fn txn_revalidate_roots<'a>(
        &'a mut self,
        roots: &'a [(NodeKey, ConstraintSpace, Solver)],
        slices: &'a LayoutCheckpoints,
    ) -> core::pin::Pin<
        Box<dyn core::future::Future<Output = Result<RevalidationResult, LayoutRefusal>> + 'a>,
    > {
        Box::pin(async move {
            finished!(self, "txn_revalidate_roots", "turn");
            self.state.placed.get_mut().clear();
            self.state.arena.expect(self.tree.most_boxes());
            self.state.txn.validating = true;
            let result = self.validate(roots, slices).await;
            self.state.txn.validating = false;
            result
        })
    }

    /// Queues the box `above` that asked `node`, whose answer may be another now.
    async fn queue_above(
        &mut self,
        (depth, node): (usize, NodeKey),
        above: NodeKey,
        heap: &mut BinaryHeap<(usize, NodeKey)>,
        slices: &LayoutCheckpoints,
    ) {
        self.child_changed(node);
        let obs = self.state.caches.observation(&node);
        if obs.is_some_and(|obs| obs.missed == Missed::Unmatched) {
            self.state.txn.over_gap = Some(above);
        }
        self.touch_local_with_undo(above);
        if self.state.txn.scratch_queued.insert(above) {
            let depth = if self.tree.parent(node) == Some(above) {
                depth - 1
            } else {
                self.depth_of(above, slices).await
            };
            heap.push((depth, above));
        }
    }

    /// Whether the edit changed for the boxes above only how far `node` reaches, and the one around
    /// it can take that over.
    #[cold]
    #[inline(never)]
    fn only_reaches(
        &self,
        node: NodeKey,
        parent: NodeKey,
        old: FragmentId,
        new: FragmentId,
    ) -> bool {
        let style = self.tree.style(node);
        // The layouts above would keep an old baseline for good.
        let equal = |a: &Fragment, b: &Fragment| summary_eq_but_reach(style, [a, b], || false);
        self.state.arena.with_pair(old, new, equal) && self.takes_over_reach(parent)
    }

    /// Whether the layout of `above` can take over how far a box in it reaches now. A scroll container
    /// scrolls to there, lines reach out on their own, and nothing keeps what was in a measure.
    fn takes_over_reach(&self, above: NodeKey) -> bool {
        !self.tree.style(above).is_scroll_container()
            && self.state.written(above).is_some_and(|obs| {
                obs.parent().is_some()
                    && obs.questions.iter().all(|asked| match *asked {
                        ObservedEntry::Box(.., id) => Some(id) == obs.accepted(),
                        _ => true,
                    })
                    && obs
                        .accepted()
                        .is_some_and(|id| self.state.arena.with(id, |f| f.lines.is_none()))
            })
    }

    /// How far a box reaches that neither scrolls nor has lines: as far as its own box and those in it.
    fn reach_of(&self, layout: FragmentId) -> LayoutRect {
        let arena = &self.state.arena;
        arena.with(layout, |f| {
            let mut content = crate::ScrollContent::default();
            for placed in f.children.iter() {
                let reach = |f: &Fragment| f.overflow_for_parent(self.tree.style(f.node));
                content.include(arena.with(placed.fragment, reach), placed.offset);
            }
            content.border_overflow(f.size)
        })
    }

    /// The box above `at` could see only that `at` reaches to another place. Each layout above takes
    /// that over, up to one that reaches as far as before, where the edit ends, or to a box that has
    /// to be laid out.
    async fn reach_further(
        &mut self,
        mut at: NodeKey,
        heap: &mut BinaryHeap<(usize, NodeKey)>,
        slices: &LayoutCheckpoints,
        out: &mut RevalidationResult,
    ) {
        loop {
            slices.charge().await;
            let record = |job: &Self, of| {
                let obs = job.state.caches.observation(&of);
                obs.map_or((None, None), |obs| (obs.parent(), obs.accepted()))
            };
            let above = record(self, at).0.expect("only a root has no box above");
            let (parent, old) = record(self, above);
            let held = old.filter(|_| self.takes_over_reach(above)).map(|old| {
                self.state.arena.retain(old);
                HeldFragment(self.state.arena.clone(), old)
            });
            let Some(held) = held.filter(|_| self.state.renew(&self.tree, above)) else {
                let depth = self.depth_of(at, slices).await;
                return self.queue_above((depth, at), above, heap, slices).await;
            };
            let HeldFragment(arena, old) = &held;
            let new = record(self, above).1.expect("renewed");
            debug_assert_ne!(*old, new, "{above:?} places {at:?}");
            debug_assert_eq!(self.reach_of(*old), arena.with(*old, |f| f.overflow));
            arena.set_overflow(new, self.reach_of(new));
            // A layout is resumed only while each box in it reaches no further than its place.
            self.state.bookmarks.remove(arena, &above);
            let style = self.tree.style(above);
            if arena.with_pair(*old, new, |a, b| {
                a.overflow_for_parent(style) == b.overflow_for_parent(style)
            }) {
                let (receipt, consumed) = ReceiptDiffJob::diff_with_patches(
                    arena,
                    Some(self.held_by_host::<true>(above, *old, slices).await),
                    new,
                    &self.state.patched_live,
                    &self.state.patched_above,
                    false,
                    slices,
                )
                .await;
                if !receipt.ops.is_empty() {
                    out.receipts
                        .receive(arena, heap.len(), (above, false, receipt));
                }
                self.consume_patched_live(consumed, slices).await;
                return self
                    .record_patched_live::<true>(above, new, parent, slices)
                    .await;
            }
            at = above;
        }
    }

    /// Whether `node` holds more boxes than are cheap to lay out at several widths.
    fn is_large(&self, node: NodeKey) -> bool {
        const FEW: usize = 64;
        let mut inside = self.tree.children(node).to_vec();
        let mut at = 0;
        while at < inside.len() && inside.len() <= FEW {
            inside.extend_from_slice(self.tree.children(inside[at]));
            at += 1;
        }
        inside.len() > FEW
    }

    /// Whether a box in the wrapping column `node` can take its width from its height. The hint
    /// counts the column itself, and leaves out an image of a given height, which has another
    /// width once the column makes it grow or shrink.
    fn holds_width_by_height(&self, node: NodeKey) -> bool {
        self.tree.hints(node).intrinsic_depends_on_block > 1
            || self.tree.children(node).iter().any(|&child| {
                let s = self.tree.style(child);
                s.leaf_sizing.is_replaced() && s.size[0].is_auto_or_intrinsic()
            })
    }

    /// Whether `node`, or a box around it, no longer stands at its content height, where the parent
    /// kept that layout at the same height, once definite, and now asks again; or no longer keeps
    /// its content width at the height that the parent gave it. A column stands there with an item
    /// that fills it, but not once another box is in it.
    fn was_kept_at_its_height(&self, mut node: NodeKey) -> bool {
        // A turn of new texts alone leaves what stands.
        while self.state.txn.other_dirty {
            // Without either nothing in a box follows its height.
            let info = self.tree.node_info(node);
            let depends = info.hints.intrinsic_depends_on_block != 0;
            if !depends && !info_may_read_basis(&info, 1) {
                return false;
            }
            let Some(parent) = self.tree.parent(node) else {
                return false;
            };
            let (style, above) = (self.tree.style(node), self.tree.style(parent));
            // A parent that cannot give a box a height has kept no layout at one: a block, and a
            // row that does not stretch the box.
            let gives = match above.display.child_solver() {
                Solver::Block => false,
                Solver::Flex
                    if !above.flex_direction.is_column() && !above.writing.mode.is_vertical() =>
                {
                    style.cross_alignment(above, 1).1 || style.size[1].is_percentage()
                }
                _ => true,
            };
            // The record can hold questions of earlier runs. The one that gave the accepted layout
            // tells the height that it was made for.
            let asked = |obs: &ObservedNode| {
                obs.questions.iter().any(|q| {
                    matches!(q, ObservedEntry::Box(.., id) if obs.accepted() == Some(*id))
                        && q.space(&self.state.arena)
                            .is_some_and(|s| s.fixed[1].is_some_and(|f| f.1 .0))
                })
            };
            let obs = self.state.caches.observation(&node);
            let (tree, arena) = (&self.tree, &self.state.arena);
            let same_height = style.max_size[1].is_auto();
            if gives
                && obs.is_some_and(|obs| !asked(obs))
                && (!stands_at_content_height(tree, arena, node, false)
                    || reads_percent_inside(tree, arena, (node, &info), 1, same_height))
            {
                return true;
            }
            // Asked its width without the height it was given, it would be asked again at that one.
            // A block gives one only to a positioned box, by its insets.
            if (above.display.child_solver() != Solver::Block || !in_flow(style))
                && obs.is_some_and(|obs| asked(obs) && obs.questions.widths_without_height())
                && !keeps_content_width(&self.tree, &self.state.arena, node)
            {
                return true;
            }
            // From above, no search looks into a box that is out of the flow.
            if !in_flow(style) {
                return false;
            }
            node = parent;
        }
        false
    }

    /// Whether `above` changes its height whenever `node` in it does: it adds up its children,
    /// and neither a limit nor a ratio holds the sum. An edit may miss such a box, or take
    /// another for one: both only cost it a layout. A longer column of texts is not one: alone it
    /// keeps the texts that did not change, and from above it asks all of them.
    fn height_follows(&self, node: NodeKey, above: NodeKey) -> bool {
        use LengthValue::{Auto, Px};
        let style = self.tree.style(above);
        let children = self.tree.children(above).len();
        let short = children < 8 || !self.tree.has_measured_leaf(node);
        (style.display == Display::Block
            || style.display == Display::Flex
                && (children == 1 || style.flex_direction.is_column() && short))
            && in_flow(self.tree.style(node))
            && style.size[1] == Auto
            && matches!(style.min_size[1], Auto | Px(0.))
            && style.max_size[1] == Auto
            && style.aspect_ratio.is_none()
            && self.state.caches.observation(&above).is_some_and(|obs| {
                !obs.questions.iter().any(|q| {
                    q.space(&self.state.arena)
                        .is_some_and(|s| s.fixed[1].is_some())
                })
            })
    }

    /// Gives the page of `root` this height, and marks what reads it, if that changed.
    async fn set_page(
        &mut self,
        root: NodeKey,
        height: Option<LayoutUnit>,
        slices: &LayoutCheckpoints,
    ) {
        if self.tree.page(root) == Some(height) {
            return;
        }
        // Given last: a turn abandoned in the walk starts it again.
        let mut walk = self.tree.page_walk(root);
        while self.mark_page_readers(&mut walk) {
            slices.charge().await;
        }
        let old = self.tree.set_page(root, Some(height));
        if self.state.txn.active {
            self.state.txn.undo.push(TxnUndo::Page(root, old));
        }
    }

    /// Gives `node` a run of its own if no box above it, one of them hidden, asked for its layout
    /// of `run`. The records below are of that layout and not of the accepted one, whose run it
    /// may share.
    fn leave_unasked(&mut self, node: NodeKey, run: u64) {
        let Some(obs) = self.state.caches.observation(&node) else {
            return;
        };
        let made = |id| self.state.arena.with(id, |f| f.key.1);
        if obs.run_serial != run || obs.accepted().map(made) == Some(self.tree.epoch(node)) {
            return;
        }
        self.state.save_observed_for_txn(node);
        self.state.pass_serial = self.state.pass_serial.wrapping_add(1).max(1);
        let unshared = self.state.pass_serial;
        if let Some(obs) = self.state.caches.observation_mut(&node) {
            obs.set_run(unshared, false);
        }
    }

    async fn validate(
        &mut self,
        roots: &[(NodeKey, ConstraintSpace, Solver)],
        slices: &LayoutCheckpoints,
    ) -> Result<RevalidationResult, LayoutRefusal> {
        // The boxes of the layouts the turn's edits retired, 256 a charge at most.
        while !self.state.txn.retiring.is_empty() {
            slices.charge().await;
            for _ in 0..8 {
                self.retire_one(true);
            }
        }
        let mut out = RevalidationResult {
            retired: core::mem::take(&mut self.state.txn.retired),
            ..Default::default()
        };
        // Check if any root is newly added or changed its ConstraintSpace/Solver.
        for &(r, ref space, solver) in roots {
            slices.charge().await;
            let first = *self.state.first_env.get_or_insert(space.env);
            self.state.several_envs |= first != space.env;
            if !self.tree.contains(r) {
                continue;
            }
            if self.tree.has_pages(r) {
                self.set_page(r, space.page(), slices).await;
            }
            let changed = match self.state.accepted_roots.get(&r) {
                None => true,
                Some(&(old_space, old_solver, _)) => {
                    if old_solver != solver {
                        true
                    } else {
                        let mut root_space = *space;
                        root_space.layout_root = true;
                        root_space.normalize_in_place(self.tree.deps(r), self.tree.hints(r));
                        self.state.arena.space(old_space) != root_space
                    }
                }
            };
            if changed {
                self.state.txn.mark_dirty(r);
            }
        }
        if self.state.txn.dirty.is_empty() {
            return Ok(out);
        }
        self.ensure_txn_turn();
        // The boxes that answered otherwise than before, and in which run.
        let mut answered = Vec::new();
        let mut answers = core::mem::take(&mut self.state.txn.scratch_answers);
        let mut heap = core::mem::take(&mut self.state.txn.scratch_heap);
        heap.clear();
        // Only a turn of distinct source replacements has a saved source for each
        // dirty node in the same order. A repeated post or another edit takes the full path.
        let txn = &self.state.txn;
        let posts = !txn.other_dirty && !txn.new_lines && txn.dirty.len() == txn.undo.len();
        self.state.txn.walked = None;
        self.state.txn.over_gap = None;
        self.state.txn.as_wide = AsWide::No;
        if !self.state.txn.other_dirty && self.state.txn.dirty.len() == 1 {
            let leaf = *self.state.txn.dirty.last_mut().expect("one");
            // The turn may also have removed it.
            if self.tree.contains(leaf) {
                self.keep_widths_beside(leaf);
            }
            if slices.unbounded() {
                self.state.txn.as_wide = AsWide::Ask;
            }
        }
        let mut single_root = None;
        let (mut resized, mut early) = (false, false);
        if self.state.txn.dirty.len() == 1 && !posts {
            let node = self.state.txn.dirty.pop().unwrap();
            if self.tree.contains(node) {
                if roots.iter().any(|(r, ..)| *r == node) {
                    single_root = Some(node);
                    let again = self.tree.parent(node).is_none()
                        && self.state.accepted_roots.contains_key(&node);
                    let waits = self.state.deferred.roots.contains(&node);
                    (resized, early) = (again && !waits, again && waits);
                } else if self.state.txn.scratch_queued.insert(node) {
                    #[cfg(debug_assertions)]
                    self.state.edited.push(node);
                    let depth = self.depth_of(node, slices).await;
                    heap.push((depth, node));
                }
            }
        } else {
            // The queue takes its room once, a place for each edited box, so a box queued
            // moves none before it.
            heap.reserve(self.state.txn.dirty.len());
            // The edited boxes are read from the last: the queue orders them by depth and
            // box, whatever order they enter it in.
            while let Some(node) = self.state.txn.dirty.pop() {
                if self.state.txn.dirty.len() % 32 == 0 {
                    slices.charge().await;
                }
                if !self.tree.contains(node) {
                    continue;
                }
                if posts && self.isolates(node, slices).await {
                    self.state.txn.walked = Some((node, false));
                    let leaves = self.tree.leaves.as_ref().unwrap();
                    let old = leaves.saved(self.state.txn.dirty.len());
                    if let Some(size) = old.text_offer(None).map_err(LayoutRefusal::Leaf)? {
                        slices.charge().await;
                        let new = self.tree.measured_leaf(node).unwrap();
                        if new.text_offer(Some(size[0])).map_err(LayoutRefusal::Leaf)? == Some(size)
                        {
                            continue;
                        }
                    }
                }
                // A newly mounted child has no accepted question to revalidate.
                // Its dirty parent will ask for the first answer in source order.
                if self.state.txn.inserted(node)
                    && self.tree.epoch(node) == self.tree.turn()
                    && self.state.caches.observation(&node).is_none()
                    && self.tree.parent(node).is_some_and(|p| {
                        self.state.txn.dirty_set.contains(&p)
                            && self.tree.epoch(p) == self.tree.turn()
                    })
                    && !roots.iter().any(|(r, ..)| *r == node)
                {
                    continue;
                }
                // Every push marks the node for the whole flush, even after it
                // leaves the heap. Rollback or retirement clears abandoned marks.
                if self.state.txn.scratch_queued.insert(node) {
                    #[cfg(debug_assertions)]
                    self.state.edited.push(node);
                    let depth = self.depth_of(node, slices).await;
                    heap.push((depth, node));
                }
            }
        }
        self.state.txn.dirty_set.reclaim(&self.state.arena);
        // An edited root leaves the records of its last resize waiting, as its next resize takes
        // their place. Beside another edited box or root, its layout is recorded at once instead.
        let edited = |r| single_root == Some(r) || self.state.txn.scratch_queued.contains(&r);
        if !resized && self.state.deferred.waiting.iter().any(|w| edited(w.root)) {
            self.asking().apply_waiting();
        }
        self.state.deferred.edits.count(resized || early);
        debug_assert!({
            let deferred = &self.state.deferred;
            let settled = |root| !deferred.roots.contains(root);
            deferred.waiting.iter().all(|resize| settled(&resize.root))
        });
        let result: Result<(), LayoutRefusal> = async {
            while let Some((depth, node)) =
                single_root.take().map(|n| (0, n)).or_else(|| heap.pop())
            {
                slices.charge().await;
                let walked = self
                    .state
                    .txn
                    .walked
                    .take()
                    .filter(|w| w.0 == node)
                    .map(|w| w.1);
                if !self.tree.contains(node) {
                    continue;
                }
                // If this node is a root:
                if let Some(&(_, ref space, solver)) = roots.iter().find(|(k, ..)| *k == node) {
                    self.touch_local_with_undo(node);
                    let old_root = self.state.accepted_roots.get(&node).map(|&(_, _, f)| f);
                    let root_space = || ConstraintSpace {
                        layout_root: true,
                        ..*space
                    };
                    if resized {
                        self.state.end_part_written();
                    }
                    self.state.deferred.collecting = resized.then_some(node);
                    self.state.deferred.resizes = resized;
                    if early {
                        self.state.deferred.begin_early();
                    }
                    let kind = QuestionKind::Layout(root_space());
                    let answer = self
                        .run_isolated(node, solver, kind, None, slices, &mut out)
                        .await;
                    self.state.deferred.collecting = None;
                    self.state.deferred.resizes = false;
                    self.state.deferred.early = false;
                    let new_frag = match answer? {
                        FrameAnswer::Layout(id) => id,
                        FrameAnswer::Intrinsic(_) => unreachable!(),
                    };
                    let _held = HeldFragment(self.state.arena.clone(), new_frag);
                    out.nodes_revalidated += 1;
                    out.full_roots += 1;
                    let (receipt, mut consumed) = ReceiptDiffJob::diff_with_patches(
                        &self.state.arena,
                        old_root,
                        new_frag,
                        &self.state.patched_live,
                        &self.state.patched_above,
                        resized || early,
                        slices,
                    )
                    .await;
                    if !self.state.patched_live.is_empty() {
                        consumed.push(node);
                        self.consume_patched_live(consumed, slices).await;
                    }
                    let space_id = if !self.tree.has_measured_leaf(node)
                        && !(solver == Solver::Grid && space.available[1] == Available::MinContent)
                    {
                        self.state.arena.retain_fragment_space(new_frag)
                    } else {
                        self.state.arena.intern_space_for(
                            &root_space(),
                            self.tree.deps(node),
                            self.tree.hints(node),
                        )
                    };
                    self.save_accepted_root_for_txn(node);
                    self.state.arena.retain(new_frag);
                    if let Some((old_s, _, old_f)) = self
                        .state
                        .accepted_roots
                        .insert(node, (space_id, solver, new_frag))
                    {
                        self.state.arena.release_space(old_s);
                        self.state.arena.release(old_f);
                    }
                    if roots.len() == 1 {
                        self.save_legacy_accepted_for_txn();
                        self.state.arena.retain(new_frag);
                        if let Some(old) = self.state.accepted.replace(new_frag) {
                            self.state.arena.release(old);
                        }
                    }
                    self.record_root(node, solver, space_id, new_frag);
                    out.receipts
                        .receive(&self.state.arena, heap.len(), (node, true, receipt));
                    continue;
                }

                // Non-root node: check if we can revalidate in isolation at this boundary.
                let isolated = self.state.caches.observation(&node).and_then(|obs| {
                    let parent = obs.parent()?;
                    let refused = walked == Some(true)
                        || obs.missed != Missed::Nothing
                        || obs.questions.as_slice().is_empty()
                        // The texts no longer answer a question of an earlier environment.
                        || self.state.several_envs
                            && obs.questions.as_slice().iter().any(|old| {
                                let env = old.env(&self.state.arena);
                                roots.iter().any(|(_, now, _)| now.env != env)
                            })
                        || !self.tree.contains(parent)
                        || self.tree.style(node).display == Display::None
                        || self.state.txn.scratch_queued.contains(&parent)
                        // A flex parent may consume sizing keywords that are
                        // invalid when this child is asked as a root.
                        || self.tree.has_unread_keywords(node)
                        // Its parent measured no content of a box without children.
                        || !self.tree.children(node).is_empty()
                            && obs.accepted().is_some_and(|id| {
                                self.state.arena.with(id, |f| f.children.is_empty())
                            })
                        || self.was_kept_at_its_height(node)
                        // The box may have to be laid out at each width that resizes have left on
                        // record. The parent asks anew, and only at the width it has now.
                        || self.state.any_widths
                            && obs.asked_at_several_widths(&self.state.arena)
                            && self.is_large(node)
                        // Before a wrapping column has a width, the general solver only measures it
                        // and leaves out what the height of an item gives its width.
                        || wraps_as_column(self.tree.style(node))
                            && obs.asked_before_its_width(&self.state.arena)
                            && self.holds_width_by_height(node);
                    debug_assert!(
                        walked.is_none() || self.asked_by_accepted_layout(node, obs, true)
                    );
                    (!refused).then_some(parent)
                });
                let parent = match isolated {
                    Some(parent) if walked.is_some() || self.isolates(node, slices).await => {
                        Some(parent)
                    }
                    _ => None,
                };
                let Some(parent) = parent else {
                    let parent = self.asker(node, slices).await;
                    self.touch_local_with_undo(node);
                    if let Some(p) = parent.filter(|&p| self.tree.contains(p)) {
                        // Only the box that asked `node` is known to be of the accepted layout: a
                        // span between them keeps an older record.
                        let asked = |obs: &ObservedNode| obs.parent() == Some(p);
                        if walked == Some(true)
                            && self.state.caches.observation(&node).is_some_and(asked)
                        {
                            self.state.txn.walked = Some((p, self.height_follows(node, p)));
                        }
                        self.queue_above((depth, node), p, &mut heap, slices).await;
                    }
                    continue;
                };

                // Try isolated revalidation of every question `parent` observed from `node`.
                self.touch_local_with_undo(node);
                out.nodes_revalidated += 1;
                let node_epoch = self.tree.epoch(node);
                let mut layout_diff: Option<(FragmentId, FragmentId)> = None;
                let mut layout_run_serial: u64 = 0;
                let obs = self.state.caches.observation(&node).expect("read above");
                let accepted = obs.accepted();
                let above = self.state.caches.observation(&parent);
                let several = obs.several_layouts() || above.is_some_and(|o| o.several_layouts());
                // The runs of several questions share a serial: the children's records
                // then hold what they all ask.
                let joins = (obs.questions.len() > 1).then(|| {
                    self.state.pass_serial = self.state.pass_serial.wrapping_add(1).max(1);
                    self.state.pass_serial
                });
                // The parent reads both widths again where one of them has changed.
                let whole = obs.questions.iter().any(|q| match q {
                    ObservedEntry::Box(..) => false,
                    ObservedEntry::Intrinsic(_, old) | ObservedEntry::Allows(_, old) => {
                        !old.input().max_content_only
                    }
                });
                let mut reaches = false;
                let mut updated = HeldAnswers::new(&self.state.arena, &obs.questions, &mut answers);
                for ans in updated.answers.iter_mut() {
                    let mut solver = ans.solver();
                    // The edit can have taken the columns away that answered last.
                    if solver == Solver::Columns && !self.tree.style(node).establishes_columns() {
                        solver = self.tree.style(node).display.child_solver();
                    }
                    let qkind = match *ans {
                        ObservedEntry::Box(CacheKind::Layout, ..) => {
                            QuestionKind::Layout(ans.space(&self.state.arena).unwrap())
                        }
                        ObservedEntry::Box(..) => {
                            QuestionKind::Measure(ans.space(&self.state.arena).unwrap())
                        }
                        ObservedEntry::Intrinsic(_, ref old)
                        | ObservedEntry::Allows(_, ref old) => {
                            let mut input = old.input();
                            input.epoch = node_epoch;
                            input.max_content_only &= !whole;
                            QuestionKind::Intrinsic(input)
                        }
                    };
                    let new_ans = self
                        .run_isolated(node, solver, qkind, joins, slices, &mut out)
                        .await?;
                    let style = self.tree.style(node);
                    *ans = match (&*ans, new_ans) {
                        (
                            ObservedEntry::Box(ck, _, asked, old_frag),
                            FrameAnswer::Layout(new_frag),
                        ) => {
                            let layout = *ck == CacheKind::Layout;
                            let mut resized = false;
                            let equal = self.state.arena.with_pair(*old_frag, new_frag, |a, b| {
                                resized = a.size != b.size;
                                !resized
                                    && parent_summary_eq(style, a, b, || {
                                        self.tree.keeps_old_baseline(node, parent)
                                    })
                            });
                            if layout && self.state.last_root_run_serial != 0 {
                                layout_run_serial = self.state.last_root_run_serial;
                            }
                            // One layout answered two questions, and now two do. The parent
                            // knows which it places.
                            let placed = layout && Some(*old_frag) == accepted;
                            let differs = placed && layout_diff.is_some_and(|d| d.1 != new_frag);
                            // While another box waits, one above can still place what the turn
                            // removed, or be laid out from its layout before the turn, which the
                            // walk would replace.
                            let last = heap.is_empty();
                            if placed && !equal && !resized && !differs && last {
                                reaches = self.only_reaches(node, parent, *old_frag, new_frag);
                            }
                            if !equal && !(placed && reaches) || differs {
                                if placed
                                    && self.state.arena.with_pair(*old_frag, new_frag, |a, b| {
                                        a.size.height != b.size.height
                                    })
                                {
                                    let follows = self.height_follows(node, parent);
                                    self.state.txn.walked = Some((parent, follows));
                                }
                                self.state.arena.release(new_frag);
                                break;
                            }
                            let space = asked.space(&self.state.arena, *old_frag);
                            let asked = Asked::new(&self.state.arena, space, new_frag);
                            if placed {
                                layout_diff = Some((*old_frag, new_frag));
                            }
                            ObservedEntry::Box(*ck, solver, asked, new_frag)
                        }
                        (ObservedEntry::Intrinsic(_, old), FrameAnswer::Intrinsic(new_sizes)) => {
                            if !old.agrees(new_sizes)
                                && !self.reads_only_for_its_widths(node, parent)
                            {
                                break;
                            }
                            let mut input = old.input();
                            input.epoch = node_epoch;
                            ObservedEntry::Intrinsic(
                                solver,
                                alloc::rc::Rc::new(IntrinsicAnswer::new(solver, input, new_sizes)),
                            )
                        }
                        (ObservedEntry::Allows(_, old), FrameAnswer::Intrinsic(new_sizes)) => {
                            if !old.allows(new_sizes) {
                                break;
                            }
                            let mut input = old.input();
                            input.epoch = node_epoch;
                            let limits = IntrinsicAnswer::new(solver, input, old.sizes);
                            ObservedEntry::Allows(solver, alloc::rc::Rc::new(limits))
                        }
                        (_, FrameAnswer::Layout(id)) => {
                            self.state.arena.release(id);
                            break;
                        }
                        _ => break,
                    };
                    updated.held += 1;
                }

                if updated.held == updated.answers.len() {
                    // Boundary holds! Nothing outside `node` can move or resize.
                    out.short_circuits += 1;
                    let has_patched_inside = self.state.patched_above.contains_key(&node);
                    if let Some((old_frag, new_frag)) = layout_diff {
                        // A measured leaf can change its text without changing
                        // any geometry. It still accepts its new fragment below.
                        let unchanged = !has_patched_inside
                            && (old_frag == new_frag
                                || self.tree.has_measured_leaf(node)
                                    && !self.state.patched_live.contains_key(&node)
                                    && self.state.arena.with_pair(old_frag, new_frag, |a, b| {
                                        a.node == b.node
                                            && a.index == b.index
                                            && a.scroll.is_none()
                                            && b.scroll.is_none()
                                            && a.children.is_empty()
                                            && b.children.is_empty()
                                            && Geometry::from(a) == Geometry::from(b)
                                    }));
                        if !unchanged && !reaches {
                            let held = self.held_by_host::<false>(node, old_frag, slices).await;
                            let (receipt, consumed) = ReceiptDiffJob::diff_with_patches(
                                &self.state.arena,
                                Some(held),
                                new_frag,
                                &self.state.patched_live,
                                &self.state.patched_above,
                                false,
                                slices,
                            )
                            .await;
                            let emitted = !receipt.ops.is_empty();
                            // An equal leaf still owns its current answer. Only a
                            // difference from the published subtree needs a substitute
                            // in the next receipt comparison.
                            let keep = emitted
                                || !consumed.is_empty()
                                || self.state.patched_live.contains_key(&node)
                                || several
                                || !self.tree.has_measured_leaf(node);
                            if emitted {
                                out.receipts.receive(
                                    &self.state.arena,
                                    heap.len(),
                                    (node, false, receipt),
                                );
                            }
                            self.consume_patched_live(consumed, slices).await;
                            if keep {
                                self.record_patched_live::<false>(
                                    node,
                                    new_frag,
                                    Some(parent),
                                    slices,
                                )
                                .await;
                            }
                        }
                    }
                    // The record as it was keeps its references for a rollback.
                    let moved = self.state.txn.saves_observed(node);
                    let obs = self.state.caches.observation_mut(&node).unwrap();
                    if moved {
                        let old = Some(Box::new(obs.clone()));
                        let undo = TxnUndo::Observed { key: node, old };
                        self.state.txn.undo.push(undo);
                    }
                    // Replay replaces each answer in order, including the standing prefix.
                    updated.install_into(&mut obs.questions, moved);
                    if layout_run_serial != 0 {
                        obs.set_run(layout_run_serial, true);
                        obs.set_mixed(false);
                    }
                    if let Some((_, new_frag)) = layout_diff {
                        self.state.arena.retain(new_frag);
                        if let Some(old) = obs.replace_accepted(Some(new_frag)).filter(|_| !moved) {
                            self.state.arena.release(old);
                        }
                    } else if let Some(accepted) = obs.accepted().filter(|_| moved) {
                        self.state.arena.retain(accepted);
                    }
                    self.mark_patched_ancestors(node, Some(parent), slices)
                        .await;
                    if reaches {
                        // Few turns come here, and each pays for the room of its future.
                        Box::pin(self.reach_further(node, &mut heap, slices, &mut out)).await;
                    }
                } else {
                    drop(updated);
                    if layout_run_serial != 0 && !self.tree.children(node).is_empty() {
                        self.state.txn.isolated.insert(node, layout_run_serial);
                        // After new texts alone the box above asks for that layout.
                        if self.state.txn.other_dirty {
                            answered.push((node, layout_run_serial));
                        }
                    }
                    self.queue_above((depth, node), parent, &mut heap, slices)
                        .await;
                    if core::mem::take(&mut self.state.txn.by_answers) {
                        // Nothing is known yet of the widths above.
                        self.state.txn.walked = None;
                    } else {
                        self.state.txn.walked.get_or_insert((parent, false));
                    }
                }
            }
            while let Some((node, run)) = answered.pop() {
                slices.charge().await;
                self.leave_unasked(node, run);
            }
            Ok(())
        }
        .await;
        if heap.capacity() > KEPT {
            heap = Default::default();
        } else {
            heap.clear();
        }
        self.state.txn.scratch_queued.reclaim(&self.state.arena);
        self.state.txn.scratch_heap = heap;
        self.state.txn.scratch_answers = answers;
        self.state.txn.flushed_since_turn = true;
        self.retire_isolated();
        out.spent += core::mem::take(&mut self.state.txn.spent_alone);
        result?;
        Ok(out)
    }
}

struct HeldFragment(FragmentArena, FragmentId);
impl Drop for HeldFragment {
    fn drop(&mut self) {
        self.0.release(self.1);
    }
}

/// Replay overwrites each question with its new answer. Only the completed
/// prefix owns arena references if a poll is abandoned or the boundary fails.
struct HeldAnswers<'a> {
    arena: FragmentArena,
    answers: &'a mut Vec<ObservedEntry>,
    held: usize,
}
impl<'a> HeldAnswers<'a> {
    fn new(
        arena: &FragmentArena,
        questions: &ObservedQuestions,
        answers: &'a mut Vec<ObservedEntry>,
    ) -> Self {
        answers.extend_from_slice(questions.as_slice());
        Self {
            arena: arena.clone(),
            answers,
            held: 0,
        }
    }
    /// `moved`: the answers replaced still belong to the turn's record.
    fn install_into(mut self, target: &mut ObservedQuestions, moved: bool) {
        debug_assert_eq!(self.held, target.len());
        self.held = 0;
        for (i, answer) in self.answers.drain(..).enumerate() {
            let old = target.replace_at(i, answer);
            if !moved {
                old.release(&self.arena);
            }
        }
    }
}
impl Drop for HeldAnswers<'_> {
    fn drop(&mut self) {
        for answer in &self.answers[..self.held] {
            answer.release(&self.arena);
        }
        self.answers.clear();
    }
}
