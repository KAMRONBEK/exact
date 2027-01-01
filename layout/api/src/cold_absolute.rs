//! What the solvers' cold paths share of laying out an absolutely positioned child.
use crate::*;

type U = LayoutUnit;

/// A box laying out its absolute children, which it contains.
pub struct AbsoluteParent {
    pub node: NodeKey,
    pub solver: Solver,
    /// Its run, and whether that run already holds the children reused in their slots.
    pub run: (u64, bool),
    pub env: EnvRevision,
    pub containing_block: LayoutRect,
}

/// An absolute child, resolved against its containing block.
pub struct AbsoluteBox {
    /// The question that lays it out.
    pub space: ConstraintSpace,
    /// Its room inside the insets and margins.
    pub room: [U; 2],
    /// Whether its width is its content's, so its parent depends on more than its layout.
    pub shrinks: bool,
    /// The widths of its content, where they give its own. A minimum within the room can be less
    /// than the true one. A box without content has none on record.
    widths: Option<MinMaxSizes>,
    insets: [Option<U>; 4],
    margin: [U; 4],
    auto_margin: [bool; 4],
    padding: LayoutSides,
    /// Padding and border together, in each axis.
    edges: [U; 2],
    static_entry: OutOfFlow,
}

impl AbsoluteParent {
    pub fn new(
        (node, style): (NodeKey, &BoxStyle),
        (solver, run): (Solver, (u64, bool)),
        env: EnvRevision,
        size: LayoutSize,
    ) -> Self {
        let border = style.border;
        Self {
            node,
            solver,
            run,
            env,
            containing_block: LayoutRect {
                x: border.left,
                y: border.top,
                width: size.width - border.left - border.right,
                height: size.height - border.top - border.bottom,
            },
        }
    }

    /// Resolves a child whose sizing is simple
    /// ([`BoxStyle::has_simple_absolute_sizing`]). `static_entry` places it where both insets
    /// of an axis are automatic.
    #[inline(never)]
    pub fn resolve(
        &self,
        style: &BoxStyle,
        static_entry: OutOfFlow,
        calc: &CalcTable,
    ) -> Option<AbsoluteBox> {
        let cb = self.containing_block;
        let [width, height] = [cb.width, cb.height].map(Some);
        let (mut insets, mut margin) = ([Some(U::ZERO); 4], [U::ZERO; 4]);
        let mut auto_margin = [false; 4];
        let mut room = [cb.width.max(U::ZERO), cb.height.max(U::ZERO)];
        if !all_zero_edges(&style.inset) || !all_zero_edges(&style.margin) {
            insets = resolve_lengths(style.inset, [height, width, height, width], calc).ok()?;
            margin = resolve_signed_edges(&style.margin, width, calc).ok()?;
            auto_margin = style.margin.map(|m| m.is_auto());
            room = simple_positioned_room(cb, insets, margin);
        }
        let (padding, edges) = pad_and_edges(&style.padding, style.border, width, calc).ok()?;
        let mut space = ConstraintSpace {
            percent_basis: [width, height],
            new_formatting_context: true,
            env: self.env,
            ..Default::default()
        };
        let is_image = style.leaf_sizing.is_replaced();
        let ends = [(3, 1, cb.x, cb.width), (0, 2, cb.y, cb.height)];
        for (axis, (low, high, origin, extent)) in ends.into_iter().enumerate() {
            match (insets[low], insets[high]) {
                (None, None) => {
                    // A box at its static position fits the space that position leaves.
                    let offer = static_entry.static_offer(axis, origin, extent).max(U::ZERO);
                    room[axis] = (offer - margin[low] - margin[high]).max(U::ZERO);
                }
                // An image keeps its natural size between two insets (CSS 2 §10.3.8, §10.6.5).
                (Some(_), Some(_)) if style.size[axis].is_auto() && !is_image => {
                    // Without limits of its own the box needs no call to `border_limits`.
                    let [min, max] =
                        if style.min_size[axis].is_auto() && style.max_size[axis].is_auto() {
                            [edges[axis], U::MAX]
                        } else {
                            space.border_limits(style, axis, edges[axis], calc).ok()?
                        };
                    let size = room[axis].min(max).max(min);
                    space.fixed[axis] = Some((size, Definite(true)));
                }
                _ => {}
            }
        }
        space.available = room.map(Available::Definite);
        Some(AbsoluteBox {
            shrinks: style.size[0].is_auto() && space.fixed[0].is_none() && !is_image,
            widths: None,
            space,
            room,
            insets,
            margin,
            auto_margin,
            padding: physical_sides(padding),
            edges,
            static_entry,
        })
    }

    /// The offset of a child `size` large.
    fn offset(&self, child: &AbsoluteBox, size: LayoutSize) -> LayoutPoint {
        let cb = self.containing_block;
        let AbsoluteBox { insets, margin, .. } = child;
        let containing = PositioningContainer {
            padding_box: cb,
            writing: Writing::default(),
            // `resolve` declines a box whose alignment could reach past an edge.
            scrolls: None,
        };
        let at = |axis, low: usize, high: usize, origin: U, extent: U, size: U| match (
            insets[low],
            insets[high],
        ) {
            (Some(start), Some(end)) if child.auto_margin != [false; 4] => {
                let spare = (extent - start - end).max(U::ZERO) - size - margin[low] - margin[high];
                // Between two insets, automatic margins share the space that is left.
                let shift = match [child.auto_margin[low], child.auto_margin[high]] {
                    [true, true] if axis == 1 || spare >= U::ZERO => {
                        abspos_margin_share(spare, false)
                    }
                    [true, false] => spare,
                    _ => U::ZERO,
                };
                origin + start + margin[low] + shift
            }
            (Some(inset), _) => origin + inset + margin[low],
            (None, Some(inset)) => origin + extent - inset - size - margin[high],
            (None, None) => {
                (child.static_entry).static_offset(axis, size, physical_sides(*margin), containing)
            }
        };
        LayoutPoint {
            x: at(0, 3, 1, cb.x, cb.width, size.width),
            y: at(1, 0, 2, cb.y, cb.height, size.height),
        }
    }
}

impl ColdContext<'_> {
    /// Offers an absolute child that holds boxes the width that fits its content. For `used`, see
    /// `try_answer`.
    #[inline(never)]
    pub fn shrink_absolute(
        &mut self,
        ctx: &StepContext<'_>,
        (node, info): (NodeKey, &NodeInfo<'_>),
        child: &mut AbsoluteBox,
        used: u8,
        budget: &mut Budget,
    ) -> Option<()> {
        // A minimum within the room does not show (CSS 2 §10.3.7).
        let (input, room) = (
            child.space.intrinsic_input(info.epoch, HeightKnown::First),
            child.room[0],
        );
        let display = info.style.display;
        let mut find = |cold: &mut Self| {
            cold.try_widths(display, input, room, &ctx.cold_child(node), used, budget)
        };
        let follows = info.deps.reads_basis(0, false) || info.hints.intrinsic_depends_on_block != 0;
        let sizes = if follows || !(self.resizes() || self.edits()) {
            find(self)
        } else {
            self.kept_widths(node, room, false, find)
        }?;
        // The question on record does not name the height that insets give. The solvers leave a
        // width that follows one to their general path.
        #[cfg(debug_assertions)]
        if child.space.fixed[1].is_some() {
            let memo = self.intrinsic_memos.pages.get(&node).copied();
            self.intrinsic_memos.remove(&node);
            let input = IntrinsicInput {
                definite_block: None,
                ..input
            };
            let budget = &mut Budget::new(u32::MAX);
            let found = self.try_widths(display, input, room, &ctx.cold_child(node), used, budget);
            self.intrinsic_memos.remove(&node);
            if let Some(memo) = memo {
                self.intrinsic_memos.pages.insert(node, memo);
            }
            let read = |w: MinMaxSizes| (w.max_content, w.min_content.max(room));
            debug_assert!(
                found.is_none_or(|found| read(found) == read(sizes)),
                "a width follows the height that insets give"
            );
        }
        child.widths = Some(sizes);
        child.space.available[0] = Available::Definite(sizes.fit(child.space.available[0]));
        Some(())
    }

    /// Lays out an absolute child without children: an empty box, or a leaf whose natural
    /// block size is final. Returns its run.
    #[inline(never)]
    pub fn solve_childless_absolute(
        &mut self,
        ctx: &StepContext<'_>,
        (node, info): (NodeKey, &NodeInfo<'_>),
        child: &mut AbsoluteBox,
    ) -> Option<(FragmentId, u64, ChildSummary)> {
        let (tree, style) = (ctx.tree, info.style);
        let calc = tree.calc_table();
        let AbsoluteBox {
            space,
            padding,
            edges,
            ..
        } = child;
        // The border-box size of `content`, and whether its style or its insets give it.
        let used = |axis: usize, content: U| {
            let edges = edges[axis];
            // `resolve` has clamped it.
            if let Some((size, _)) = space.fixed[axis] {
                return Some((size, true));
            }
            let given = space
                .border_size(style, axis, style.size[axis], edges, calc)
                .ok()?;
            let [min, max] = space.border_limits(style, axis, edges, calc).ok()?;
            let size = given.unwrap_or(content + edges).min(max).max(min);
            Some((size, given.is_some()))
        };
        let mut out = ChildSummary::default();
        if info.has_leaf {
            let source = tree.leaf_source(node).flatten()?.as_ref();
            // The baseline of any other leaf can follow a height that its style sets.
            if !is_simple_leaf(style, source) && !is_simple_absolute_image(style, source) {
                return None;
            }
            let memos = &mut *self.leaf_memos;
            if child.shrinks {
                // Its width follows its content alone, within these limits.
                let [least, most] = space.border_limits(style, 0, edges[0], calc).ok()?;
                let width = |content: U| (content + edges[0]).min(most).max(least);
                let (height, given) = used(1, U::ZERO)?;
                let (min, max) = if given {
                    let known = [None, Some(height - edges[1])];
                    let sizes = measure_leaf_cached(tree, node, source, space.env, known, memos)?;
                    (sizes.0, sizes.1)
                } else {
                    // A minimum within the room does not show (CSS 2 §10.3.7), nor does one within
                    // the box's own least width.
                    let room = child.room[0].max(width(U::ZERO)) - edges[0];
                    measure_leaf_over(tree, node, source, space.env, room, memos)?
                };
                let sizes = MinMaxSizes {
                    min_content: width(min),
                    max_content: width(max),
                };
                child.widths = Some(sizes);
                let fit = sizes.max_content.min(child.room[0]).max(sizes.min_content);
                space.available[0] = Available::Definite(fit);
            }
            let ([width, height], baseline, proof) =
                measure_simple_leaf(tree, (node, info), source, space, *edges, memos)?;
            let baseline = baseline.map(|b| b + padding.top + style.border.top);
            out.size = LayoutSize { width, height };
            out.baselines = Baselines {
                first: baseline,
                last: baseline,
            };
            out.proof = proof;
        } else {
            let (width, _) = used(0, U::ZERO)?;
            let (height, given) = used(1, U::ZERO)?;
            out.size = LayoutSize { width, height };
            out.proof = if given {
                HeightProof::Definite
            } else {
                HeightProof::Measured
            };
            // The block solver also lays out a box whose `display` is still inline.
            let in_block = style.display.child_solver() == Solver::Block;
            out.bfc_block_offset = in_block.then_some(U::ZERO);
            if child.shrinks {
                space.available[0] = Available::Definite(width);
            }
        }
        out.overflow = border_box(out.size);
        let id = ctx.arena.insert_childless(
            (node, info),
            space,
            out.size,
            *padding,
            out.baselines,
            out.bfc_block_offset,
            out.proof,
        );
        self.show_lines(ctx, (node, info), id, &mut out.overflow);
        Some((id, self.alloc_serial(), out))
    }

    /// Places a child of border-box `size`, and records what its parent read of it. The
    /// answer is its fragment, its run, 0 when it was reused, and whether it was reused in
    /// its slot.
    #[inline(never)]
    pub fn place_absolute(
        &mut self,
        parent: &AbsoluteParent,
        (node, solver): (NodeKey, Solver),
        child: &AbsoluteBox,
        (fragment, run, in_slot): (FragmentId, u64, bool),
        size: LayoutSize,
    ) -> PlacedChild {
        if self.recording_obs() {
            let stands = parent.run.1 && in_slot;
            let parent = (parent.node, parent.solver, parent.run.0);
            let mut obs = ColdObs::layout(parent, (node, solver, run), fragment);
            debug_assert!(child.shrinks || child.widths.is_none());
            if child.shrinks {
                match child.widths {
                    // As wide as its room, a box has content that only allows that. Otherwise one
                    // of the two widths is its own.
                    Some(widths) => {
                        let room = child.room[0];
                        obs.max_content_only = widths.max_content <= room;
                        obs.allows = widths.min_content <= room && !obs.max_content_only;
                        obs.intrinsic_sizes = Some(match obs.allows {
                            true => MinMaxSizes::fixed(room),
                            false => widths,
                        });
                    }
                    None => obs.ineligible = true,
                }
            }
            // In a narrower place, the same layout can come from the longest word too.
            if !stands || !self.observed(&obs) {
                self.record_obs(obs);
            }
        }
        PlacedChild {
            offset: parent.offset(child, size),
            fragment,
        }
    }
}
