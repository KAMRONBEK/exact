//! Read-only intrinsic helpers, item sizing helpers, and frame-pool reset for
//! the simple cold grid fast path.
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::GridFrame;
use exact_layout::*;

pub(super) enum ColPlace {
    Auto(usize),
    Definite(usize, usize),
}

#[derive(Clone, Copy, Default)]
pub(super) enum ItemNat {
    #[default]
    Unmeasured,
    Childless {
        padding: LayoutSides,
        baseline: Option<LayoutUnit>,
        fixed_x: Option<(LayoutUnit, Definite)>,
        fitted: bool,
    },
    Container {
        overflow: LayoutRect,
        baselines: Baselines,
        probe_fixed_x: Option<(LayoutUnit, Definite)>,
    },
}

#[derive(Clone, Copy, Default)]
pub(super) struct PlacedGridItem {
    pub(super) node: NodeKey,
    pub(super) row: u16,
    pub(super) col_start: u8,
    pub(super) col_end: u8,
    /// Per axis, with whether it is `safe`.
    pub(super) align: [(AlignSelf, bool); 2],
    pub(super) has_kids: bool,
    pub(super) is_leaf: bool,
    pub(super) obs_reused_prev: bool,
    pub(super) nat_proof: HeightProof,
    pub(super) nat_size: [LayoutUnit; 2],
    pub(super) nat: ItemNat,
    pub(super) obs_serial: u64,
}

/// Releases any speculatively built child container fragments if the fast path bails out.
pub(super) struct PrebuiltGuard<'a> {
    pub(super) arena: &'a FragmentArena,
    pub(super) ids: &'a mut [Option<FragmentId>],
}

impl<'a> PrebuiltGuard<'a> {
    #[inline]
    pub(super) fn set(&mut self, idx: usize, id: FragmentId) {
        if let Some(old) = self.ids[idx].replace(id) {
            self.arena.release(old);
        }
    }
    #[inline]
    pub(super) fn take(&mut self, idx: usize) -> Option<FragmentId> {
        self.ids[idx].take()
    }
}

impl Drop for PrebuiltGuard<'_> {
    fn drop(&mut self) {
        for slot in self.ids.iter_mut() {
            if let Some(id) = slot.take() {
                self.arena.release(id);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct ChildFragments {
    pub(crate) arena: Option<FragmentArena>,
    pub(crate) retained: Vec<FragmentId>,
    pub(crate) root: Option<FragmentId>,
}

pub(crate) fn retire_fragments(arena: &FragmentArena, ids: Vec<FragmentId>) {
    if !ids.is_empty() {
        let held = arena.clone();
        arena.retire_values(ids.into_iter().map(move |id| held.release(id)));
    }
}

impl Drop for ChildFragments {
    fn drop(&mut self) {
        if let Some(arena) = &self.arena {
            // A frame that ends before its release phase: the arena takes its
            // references, one a step.
            retire_fragments(arena, core::mem::take(&mut self.retained));
            if let Some(id) = self.root.take() {
                arena.release(id);
            }
        }
    }
}

pub(crate) fn prepare_grid_frame_for_pool(f: &mut GridFrame) -> bool {
    if !f.refs.retained.is_empty()
        || f.refs.root.is_some()
        || f.laid_out_held_from < f.laid_out.len()
        || f.row_measured.iter().any(Option::is_some)
    {
        return false;
    }
    let keep = if f.laid_out.len() <= 16 { 16 } else { 64 };
    fn emptied<T>(v: &mut Vec<T>, keep: usize) -> Vec<T> {
        v.clear();
        v.shrink_to(keep);
        core::mem::take(v)
    }
    let mut fresh = GridFrame::with_children(&f.kind, f.children_of);
    fresh.inline_contributions = emptied(&mut f.inline_contributions, keep);
    fresh.laid_out = emptied(&mut f.laid_out, keep);
    fresh.row_measured = emptied(&mut f.row_measured, keep);
    fresh.out_of_flow = emptied(&mut f.out_of_flow, 16);
    fresh.positioned = core::mem::take(&mut f.positioned);
    fresh.positioned.clear();
    fresh.positioned.shrink_to(16);
    fresh.refs.retained = emptied(&mut f.refs.retained, keep);
    // Without its arena the old frame drops its maps here instead of retiring them.
    f.refs.arena = None;
    *f = fresh;
    true
}

#[inline]
pub(super) fn step_sparse_place(
    place: ColPlace,
    ncols: usize,
    cur_row: &mut usize,
    cur_col: &mut usize,
) -> (usize, usize, usize) {
    let (c0, c1) = match place {
        ColPlace::Auto(span) => {
            if *cur_col + span > ncols {
                *cur_row += 1;
                *cur_col = 0;
            }
            (*cur_col, *cur_col + span)
        }
        ColPlace::Definite(s0, s1) => {
            if s0 < *cur_col {
                *cur_row += 1;
            }
            (s0, s1)
        }
    };
    let r = *cur_row;
    *cur_col = c1;
    if *cur_col == ncols {
        *cur_row += 1;
        *cur_col = 0;
    }
    (r, c0, c1)
}

/// The columns of a grid in row flow. Without a template its items share one implicit
/// column, which `grid-auto-columns` sizes (CSS Grid 2 §7.6).
pub(super) fn grid_columns(s: &BoxStyle) -> &[GridTrackSize] {
    const AUTO: &[GridTrackSize] = &[GridTrackSize::Auto];
    match (&s.grid.columns[..], &s.grid_container.auto_tracks[0][..]) {
        ([], []) => AUTO,
        ([], [first, ..]) => core::slice::from_ref(first),
        (columns, _) => columns,
    }
}

pub(super) fn init_simple_cols(
    columns: &[GridTrackSize],
    basis_x: Option<LayoutUnit>,
    calc: &CalcTable,
    out: &mut [crate::tracks::Track],
) -> Option<(bool, bool)> {
    use crate::tracks::{Breadth, Track};
    let ncols = columns.len();
    let allow_flex = basis_x.is_some();
    let (mut any_auto_min, mut any_auto) = (false, false);
    for (c, spec) in columns.iter().enumerate() {
        let tr = match spec {
            GridTrackSize::Auto => {
                any_auto = true;
                Track::simple(Breadth::Auto, Breadth::Auto)
            }
            GridTrackSize::MinMax(pair)
                if matches!(
                    pair.as_ref(),
                    (GridTrackSize::MinContent, GridTrackSize::Auto)
                ) =>
            {
                any_auto = true;
                Track::simple(Breadth::MinContent, Breadth::Auto)
            }
            _ => {
                let (tr, cyclic) =
                    Track::new(c as i64, (ncols, Some(spec)), &[], basis_x, calc).ok()?;
                let ok = !cyclic
                    && ((matches!(tr.min, Breadth::Fixed(_))
                        && (matches!(tr.max, Breadth::Fixed(_))
                            || (allow_flex && matches!(tr.max, Breadth::Flex(_)))
                            || (!allow_flex && tr.max == Breadth::Auto)))
                        || (tr.min == Breadth::Auto
                            && (tr.max == Breadth::Auto
                                || (allow_flex && matches!(tr.max, Breadth::Flex(_)))))
                        || (tr.min == Breadth::MinContent && tr.max == Breadth::Auto));
                if !ok {
                    return None;
                }
                any_auto_min |= tr.min == Breadth::Auto && matches!(tr.max, Breadth::Flex(_));
                any_auto |= tr.max == Breadth::Auto;
                tr
            }
        };
        out[c] = tr;
    }
    Some((any_auto_min, any_auto))
}

/// For `enough`, see `item_widths`.
#[allow(clippy::too_many_arguments)]
pub(super) fn accumulate_simple_col(
    ctx: &StepContext<'_>,
    ch: NodeKey,
    cs: &BoxStyle,
    env: EnvRevision,
    enough: LayoutUnit,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    cols: &mut [crate::tracks::Track],
) -> Option<()> {
    use crate::tracks::Breadth;
    let calc = ctx.tree.calc_table();
    let touches_auto = cols.iter().any(|col| col.max == Breadth::Auto);
    let [col] = cols else {
        return (!touches_auto).then_some(());
    };
    if !touches_auto && !matches!((col.min, col.max), (Breadth::Auto, Breadth::Flex(_))) {
        return Some(());
    }
    let m = signed_h_margin(cs, calc)?;
    let own_minimum = own_minimum(cs, calc)?;
    let sizes = if touches_auto || own_minimum.is_none() {
        let enough = match enough {
            LayoutUnit::MIN | LayoutUnit::MAX => enough,
            _ => crate::unit(i64::from(enough.raw()) - i64::from(m.raw())),
        };
        item_widths(ctx, ch, env, enough, cold, budget)?
    } else {
        MinMaxSizes::default()
    };
    let min_contrib = match col.min {
        Breadth::Fixed(_) => LayoutUnit::ZERO,
        Breadth::MinContent => sizes.min_content + m,
        _ => own_minimum.unwrap_or(sizes.min_content) + m,
    };
    if min_contrib > col.base {
        col.base = min_contrib;
    }
    if touches_auto {
        let max_contrib = sizes.max_content + m;
        let lim = col.limit.unwrap_or(col.base).max(col.base);
        if max_contrib > lim {
            col.limit = Some(max_contrib);
        }
    }
    Some(())
}

#[inline]
pub(super) fn signed_h_margin(cs: &BoxStyle, calc: &CalcTable) -> Option<LayoutUnit> {
    if all_zero_edges(&cs.margin) {
        Some(LayoutUnit::ZERO)
    } else {
        let mv = resolve_signed_edges(&cs.margin, None, calc).ok()?;
        Some(mv[3] + mv[1])
    }
}

/// Whether every column fits at its limit when its content minimums were taken unwrapped, and
/// the widest minimum of a flexible one. If each flexible column gets more than that, the
/// exact minimums lay out the same columns.
pub(super) fn fits_unwrapped(
    cols: &[crate::tracks::Track],
    gap: LayoutUnit,
    basis: LayoutUnit,
) -> (bool, LayoutUnit) {
    use crate::tracks::Breadth;
    let mut left = i64::from(basis.raw()) + i64::from(gap.raw());
    let mut held = LayoutUnit::ZERO;
    for col in cols {
        let width = match col.max {
            Breadth::Flex(_) => col.base,
            _ => col.limit(),
        };
        if matches!(col.max, Breadth::Flex(_)) {
            held = held.max(width);
        }
        left -= i64::from(width.raw()) + i64::from(gap.raw());
    }
    (left >= 0, held)
}

/// The room for the only column that is not fixed, in a grid of a given width. The column gets
/// that room, or its content's width if that is less, whatever its minimums are within the room
/// (CSS Grid 2 §12.5, §12.6).
pub(super) fn room_for_only_column(
    cols: &[crate::tracks::Track],
    gap: LayoutUnit,
    width: LayoutUnit,
) -> Option<LayoutUnit> {
    use crate::tracks::Breadth;
    let mut room = i64::from(width.raw()) + i64::from(gap.raw());
    let mut automatic = 0;
    for col in cols {
        room -= i64::from(gap.raw());
        match (col.min, col.max) {
            (_, Breadth::Auto) => automatic += 1,
            (_, Breadth::Fixed(_)) if col.limit() == col.base => {
                room -= i64::from(col.base.raw());
            }
            _ => return None,
        }
    }
    (automatic == 1).then(|| crate::unit(room.max(0)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_auto_min_col(
    ctx: &StepContext<'_>,
    ch: NodeKey,
    c0: usize,
    c1: usize,
    cols: &[crate::tracks::Track],
    col_gap: LayoutUnit,
    env: EnvRevision,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    slack: i64,
) -> Option<()> {
    use crate::tracks::Breadth;
    let (mut k_auto, mut min_auto_w, mut non_auto_sum) = (0i64, i64::MAX, 0i64);
    for col in &cols[c0..c1] {
        let w = i64::from(col.base.raw());
        if col.min == Breadth::Auto && matches!(col.max, Breadth::Flex(_)) {
            k_auto += 1;
            min_auto_w = min_auto_w.min(w);
        } else if let Breadth::Fixed(minimum) = col.min {
            // Items size the automatic tracks before the free space grows this one.
            non_auto_sum += i64::from(minimum.raw());
        } else {
            non_auto_sum += w;
        }
    }
    if k_auto > 0 {
        let span_gaps = i64::from(col_gap.raw()) * (c1 - c0 - 1) as i64;
        let allowed = min_auto_w * k_auto + non_auto_sum + span_gaps - slack;
        if minimum_contribution(ctx, ch, env, allowed, cold, budget)? > allowed {
            return None;
        }
    }
    Some(())
}

#[inline]
pub(super) fn col_span_area_x(
    cols: &[crate::tracks::Track],
    start_x: LayoutUnit,
    c0: usize,
    c1: usize,
) -> (i64, LayoutUnit) {
    let cx = cols[c0].start;
    let last = &cols[c1 - 1];
    let cw = crate::tracks::unit(last.start - cx + i64::from(last.base.raw()));
    (cx + i64::from(start_x.raw()), cw)
}

/// An item's offset, and its place in the flow before relative positioning moves it.
#[inline(always)]
pub(super) fn positioned_item_offset(
    item: &ItemGeometry,
    cs: &BoxStyle,
    size: LayoutSize,
    calc: &CalcTable,
) -> Option<(LayoutPoint, [i64; 2])> {
    let ox = axis_offset(
        item.align[0],
        item.safe[0],
        item.margin[0],
        item.origin[0],
        item.size[0],
        size.width,
    );
    let oy = axis_offset(
        item.align[1],
        item.safe[1],
        item.margin[1],
        item.origin[1],
        item.size[1],
        size.height,
    );
    let mut offset = LayoutPoint {
        x: crate::tracks::unit(ox),
        y: crate::tracks::unit(oy),
    };
    if cs.position == Position::Relative && cs.inset != [LengthValue::Auto; 4] {
        let delta =
            relative_offset(cs.inset, item.size.map(Some), Writing::default(), calc).ok()?;
        offset.x = offset.x + delta.x;
        offset.y = offset.y + delta.y;
    }
    Some((offset, [ox, oy]))
}

/// `fitted`: the item's width is fitted to its content. `kept`: the run's observation from an
/// earlier turn stands if it covers this one.
#[allow(clippy::too_many_arguments)]
pub(super) fn record_grid_child_obs(
    arena: &FragmentArena,
    cold: &mut ColdContext<'_>,
    (parent, parent_run): (NodeKey, u64),
    (ch, display): (NodeKey, Display),
    cols: &[crate::tracks::Track],
    (c0, c1, row_auto): (usize, usize, bool),
    (cid, child_run): (FragmentId, u64),
    (fitted, kept): (bool, bool),
) {
    use crate::tracks::Breadth;
    let child = (ch, display.child_solver(), child_run);
    let obs = ColdObs::layout((parent, Solver::Grid, parent_run), child, cid);
    let col_auto = cols[c0..c1]
        .iter()
        .any(|c| c.min == Breadth::Auto || c.max == Breadth::Auto);
    // An automatic track took its size from the item's content, which a layout that reads
    // the track's size does not show.
    let [reads_width, reads_height] = arena.with_space(cid, |_, space| {
        [0, 1].map(|axis| space.fixed[axis].is_some() || space.percent_basis[axis].is_some())
    });
    let ineligible = fitted || (col_auto && reads_width) || (row_auto && reads_height);
    let obs = ColdObs { ineligible, ..obs };
    if !kept || !cold.observed(&obs) {
        cold.record_obs(obs);
    }
}

pub(crate) type ChildlessSolved = (
    LayoutUnit,
    LayoutUnit,
    LayoutSides,
    Option<LayoutUnit>,
    HeightProof,
);

/// Publishes a leaf or an empty item, and returns its run.
#[inline(always)]
pub(crate) fn publish_childless(
    arena: &FragmentArena,
    cold: &mut ColdContext<'_>,
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    solved: ChildlessSolved,
) -> (FragmentId, u64, ChildSummary) {
    let (child, padding) = childless_summary(info, solved);
    let id = arena.insert_childless(
        (node, info),
        space,
        child.size,
        padding,
        child.baselines,
        child.bfc_block_offset,
        child.proof,
    );
    (id, cold.alloc_serial(), child)
}

#[inline(always)]
fn childless_summary(
    info: &NodeInfo<'_>,
    (width, height, padding, baseline, proof): ChildlessSolved,
) -> (ChildSummary, LayoutSides) {
    let size = LayoutSize { width, height };
    let child = ChildSummary {
        size,
        overflow: border_box(size),
        baselines: Baselines {
            first: baseline,
            last: baseline,
        },
        bfc_block_offset: (!info.has_leaf && info.style.display == Display::Block)
            .then_some(LayoutUnit::ZERO),
        proof,
        ..Default::default()
    };
    (child, padding)
}

/// Publishes a leaf or an empty item unless `slot` of the previous grid has it. Returns
/// its run, 0 when reused, and whether it was.
#[inline(always)]
pub(super) fn insert_or_reuse_childless(
    arena: &FragmentArena,
    cold: &mut ColdContext<'_>,
    slot: Option<(FragmentId, usize)>,
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    solved: ChildlessSolved,
) -> (FragmentId, u64, bool, ChildSummary) {
    if let Some(id) = cold.reuse_slot(arena, slot, (node, info), space) {
        return (id, 0, true, childless_summary(info, solved).0);
    }
    let (id, run, child) = publish_childless(arena, cold, (node, info), space, solved);
    (id, run, false, child)
}

#[inline]
pub(super) fn is_simple_space(sp: &ConstraintSpace) -> bool {
    sp.fragmentainer.is_none()
        && sp.block_measurement_target().is_none()
        && sp.exclusions.is_none()
        && sp.writing == Writing::default()
        && sp.available[0] != Available::MinContent
        && sp.available[1] != Available::MinContent
}

#[inline]
fn simple_stretch_fixed(
    cs: &BoxStyle,
    axis: usize,
    available_size: LayoutUnit,
    space: &ConstraintSpace,
    calc: &CalcTable,
) -> Option<LayoutUnit> {
    let border = if axis == 0 {
        cs.border.left + cs.border.right
    } else {
        cs.border.top + cs.border.bottom
    };
    let edges = if all_zero_edges(&cs.padding) {
        border
    } else {
        let [s0, s1] = if axis == 0 { [3, 1] } else { [0, 2] };
        let p = |s| {
            resolve_length(cs.padding[s], space.percent_basis[0], calc)
                .ok()
                .map(|v| v.unwrap_or_default().max(LayoutUnit::ZERO))
        };
        p(s0)? + p(s1)? + border
    };
    if (cs.min_size[axis] == LengthValue::Auto || cs.min_size[axis].is_zero_px())
        && cs.max_size[axis] == LengthValue::Auto
    {
        return Some(available_size.max(edges));
    }
    let [min, max] = space.border_limits(cs, axis, edges, calc).ok()?;
    Some(available_size.min(max).max(min))
}

/// Fast `ItemGeometry` constructor for horizontal, non-orthogonal cold grid items
/// whose alignment was already resolved during placement.
#[inline(always)]
pub(super) fn simple_item_geometry(
    parent: (&BoxGeometry, &BoxStyle),
    (cs, is_leaf): (&BoxStyle, bool),
    alignments: [(AlignSelf, bool); 2],
    area: [(i64, LayoutUnit); 2],
    measure: bool,
    measured_x: Option<Option<(LayoutUnit, Definite)>>,
    calc: &CalcTable,
) -> Option<ItemGeometry> {
    if cs.uses_ratio() || cs.leaf_sizing.is_replaced() {
        return ItemGeometry::new(parent, (cs, is_leaf), area, measure, calc).ok();
    }
    let align = alignments.map(|(align, _)| align);
    let margin = if all_zero_edges(&cs.margin) {
        [[Some(LayoutUnit::ZERO); 2]; 2]
    } else {
        let v = resolve_lengths(cs.margin, [Some(area[0].1); 4], calc).ok()?;
        [[v[3], v[1]], [v[0], v[2]]]
    };
    let size = [area[0].1, area[1].1];
    let mut space = ConstraintSpace {
        available: [Available::MaxContent; 2],
        percent_basis: [Some(size[0]), (!measure).then_some(size[1])],
        new_formatting_context: true,
        writing: Writing::default(),
        env: parent.0.env,
        ..Default::default()
    };
    for axis in 0..if measure { 1 } else { 2 } {
        let avail = (size[axis]
            - margin[axis][0].unwrap_or_default()
            - margin[axis][1].unwrap_or_default())
        .max(LayoutUnit::ZERO);
        if let (0, Some(fixed)) = (axis, measured_x) {
            space.fixed[0] = fixed;
        } else if matches!(align[axis], AlignSelf::Stretch | AlignSelf::Normal)
            && !margin[axis].contains(&None)
            && cs.size[axis] == LengthValue::Auto
        {
            space.fixed[axis] = Some((
                simple_stretch_fixed(cs, axis, avail, &space, calc)?,
                Definite(true),
            ));
        }
        space.available[axis] = Available::Definite(avail);
    }
    let fit_inline = space.fixed[0].is_none() && cs.size[0] == LengthValue::Auto;
    Some(ItemGeometry {
        align,
        safe: alignments.map(|(_, safe)| safe),
        margin,
        space,
        origin: [area[0].0, area[1].0],
        size,
        fit_inline,
    })
}

/// Whether an item laid out to measure its row, in the column it is placed in, already has
/// its final size.
#[inline]
pub(super) fn can_reuse_prebuilt(
    tree: &dyn LayoutTree,
    node: NodeKey,
    info: &NodeInfo<'_>,
    probe_fixed_x: Option<(LayoutUnit, Definite)>,
    final_sp: &ConstraintSpace,
    nat_h: LayoutUnit,
) -> bool {
    row_basis_independent(info.deps)
        && probe_fixed_x == final_sp.fixed[0]
        && (final_sp.fixed[1].is_none()
            || (final_sp.fixed[1].is_some_and(|(th, d)| d.0 && th == nat_h)
                && natural_grid_item(tree, node, info.style)))
}

pub(crate) fn try_answer_empty_grid(
    kind: &QuestionKind,
    ctx: &StepContext<'_>,
    budget: &mut Budget,
) -> Option<Result<FrameAnswer, LayoutRefusal>> {
    let (QuestionKind::Layout(sp) | QuestionKind::Measure(sp)) = kind else {
        return None;
    };
    let key = ctx.key?;
    if !is_simple_space(sp) {
        return None;
    }
    let info = ctx.tree.node_info(ctx.node);
    let s = info.style;
    if s.display != Display::Grid
        || s.writing != Writing::default()
        || s.uses_ratio()
        || s.block.is_some()
        || s.is_scroll_container()
        || s.uses_intrinsic_keyword(0)
        || s.uses_intrinsic_keyword(1)
        || !s.grid.columns.is_empty()
        || !s.grid.rows.is_empty()
        || s.grid_container.auto_repeat != [None, None]
        || s.grid_container.projected_subgrid
        || !s.gap[0].is_zero_px()
        || !s.gap[1].is_zero_px()
        || !info.children.is_empty()
        || info.has_text
        || info.has_leaf
        || info.deps.nan_lengths != 0
        || !budget.charge(1)
    {
        return None;
    }
    let geom = BoxGeometry::new(s, kind, ctx.tree.calc_table()).ok()?;
    // With no tracks, an indefinite axis contributes only its minimum.
    let size = physical_size(
        geom.writing,
        [0, 1].map(|axis| geom.basis[axis].unwrap_or(geom.limits[axis][0]) + geom.edges[axis]),
    );
    let id = ctx.arena.insert(Fragment {
        node: ctx.node,
        key,
        size,
        padding: geom.padding,
        border: s.border,
        overflow: border_box(size),
        proof: if geom.definite_block {
            HeightProof::Definite
        } else {
            HeightProof::Measured
        },
        provisional: ctx.provisional,
        ..Default::default()
    });
    Some(Ok(FrameAnswer::Layout(id)))
}

#[inline]
pub(super) fn parse_simple_placement(
    col: [GridLine; 2],
    row: [GridLine; 2],
    ncols: usize,
) -> Option<ColPlace> {
    let row_ok = matches!(
        row,
        [GridLine::Auto, GridLine::Auto]
            | [GridLine::Auto, GridLine::Span(1)]
            | [GridLine::Span(1), GridLine::Auto]
    );
    if !row_ok {
        return None;
    }
    match col {
        [GridLine::Auto, GridLine::Auto] => Some(ColPlace::Auto(1)),
        [GridLine::Auto, GridLine::Span(k)] | [GridLine::Span(k), GridLine::Auto]
            if k >= 1 && (k as usize) <= ncols =>
        {
            Some(ColPlace::Auto(k as usize))
        }
        [GridLine::Line(a), GridLine::Auto] if a >= 1 && (a as usize) <= ncols => {
            let s = (a as usize) - 1;
            Some(ColPlace::Definite(s, s + 1))
        }
        [GridLine::Line(a), GridLine::Span(k)]
            if a >= 1 && k >= 1 && (a as usize - 1) + (k as usize) <= ncols =>
        {
            let s = (a as usize) - 1;
            Some(ColPlace::Definite(s, s + k as usize))
        }
        [GridLine::Line(a), GridLine::Line(b)] if a >= 1 && b > a && (b as usize - 1) <= ncols => {
            Some(ColPlace::Definite((a as usize) - 1, (b as usize) - 1))
        }
        _ => None,
    }
}

#[inline]
pub(super) fn intrinsic_inline_bounds(
    style: &BoxStyle,
    calc: &CalcTable,
) -> Option<(LayoutUnit, LayoutUnit, LayoutUnit)> {
    let edges = box_edges(style, None, calc).ok()?[0];
    let border = |v| style.specified_border_size(v, 0, edges);
    let min = resolve_minimum(style.min_size[0], None, calc)
        .ok()?
        .map_or(edges, border);
    let max = resolve_length(style.max_size[0], None, calc)
        .ok()?
        .map_or(LayoutUnit::MAX, border);
    Some((edges, min, max.max(min)))
}

/// The minimum contribution an item's own sizes give: its preferred width, or else its
/// minimum (CSS Grid 2 §6.6). `None` in it: the automatic minimum, from the content.
#[inline]
fn own_minimum(style: &BoxStyle, calc: &CalcTable) -> Option<Option<LayoutUnit>> {
    let (edges, min, max) = intrinsic_inline_bounds(style, calc)?;
    let preferred = resolve_length(style.size[0], None, calc).ok()?;
    if preferred.is_none() && style.automatic_content_minimum(0) {
        return Some(None);
    }
    let border = preferred.map(|v| style.specified_border_size(v, 0, edges));
    Some(Some(border.unwrap_or(min).min(max).max(min)))
}

#[inline]
fn simple_leaf_intrinsic(
    tree: &dyn LayoutTree,
    node: NodeKey,
    style: &BoxStyle,
    env: EnvRevision,
    enough: LayoutUnit,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<(LayoutUnit, LayoutUnit)> {
    if style.leaf_sizing.is_replaced()
        || matches!(style.leaf_sizing, LeafSizing::Block { .. })
        || tree.text_style(node).properties.is_some()
    {
        return None;
    }
    let src = tree.leaf_source(node).flatten()?.as_ref();
    if src.natural_block_is_final() {
        return measure_leaf_over(tree, node, src, env, enough, leaf_memos);
    }
    let (min_w, max_w, _, _) = measure_leaf_cached(tree, node, src, env, [None, None], leaf_memos)?;
    Some((min_w, max_w))
}

/// An item's intrinsic border-box widths, read without a layout. A percentage in them has no
/// basis (CSS Sizing 3 §5.2.1). A min-content width not over `enough` may be any from the
/// exact one to `enough`.
pub(super) fn item_widths(
    ctx: &StepContext<'_>,
    node: NodeKey,
    env: EnvRevision,
    enough: LayoutUnit,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<MinMaxSizes> {
    let (tree, calc) = (ctx.tree, ctx.tree.calc_table());
    let info = tree.node_info(node);
    let s = info.style;
    // A height, or padding and borders that make one, gives a width by the ratio.
    let ratio_neutral = !s.uses_ratio()
        || [s.size[1], s.min_size[1], s.max_size[1]] == [LengthValue::Auto; 3]
            && box_edges(s, None, calc).ok()?[1] == LayoutUnit::ZERO;
    if s.writing != Writing::default()
        || !ratio_neutral
        || s.block.is_some()
        || s.uses_intrinsic_keyword(0)
        || info.has_text
        || info.deps.nan_lengths != 0
    {
        return None;
    }
    let (edges, min, max) = intrinsic_inline_bounds(s, calc)?;
    let content = if let Some(v) = resolve_length(s.size[0], None, calc).ok()? {
        MinMaxSizes::fixed(s.specified_border_size(v, 0, edges))
    } else if !info.children.is_empty() {
        // A height around the grid can break a column's lines and widen it.
        if holds_wrapping_column(tree, ctx.arena, node) {
            return None;
        }
        let widest = enough == LayoutUnit::MAX;
        let input = IntrinsicInput {
            epoch: info.epoch,
            env,
            max_content_only: widest,
            ..Default::default()
        };
        let child = ctx.cold_child(node);
        let sizes = cold.try_widths(s.display, input, enough, &child, 0, budget)?;
        return Some(if widest {
            MinMaxSizes::fixed(sizes.max_content)
        } else {
            sizes
        });
    } else if info.has_leaf {
        let enough = if max <= enough {
            LayoutUnit::MAX
        } else {
            enough - edges
        };
        let (min, max) = simple_leaf_intrinsic(tree, node, s, env, enough, cold.leaf_memos)?;
        MinMaxSizes {
            min_content: min + edges,
            max_content: max + edges,
        }
    } else if sized_by_tracks(s)[0] {
        return None;
    } else {
        MinMaxSizes::fixed(edges)
    };
    Some(MinMaxSizes {
        min_content: content.min_content.min(max).max(min),
        max_content: content.max_content.min(max).max(min),
    })
}

/// A grid item's minimum contribution to its columns, with its margins. For `enough`, see
/// `item_widths`.
fn minimum_contribution(
    ctx: &StepContext<'_>,
    node: NodeKey,
    env: EnvRevision,
    enough: i64,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<i64> {
    let (cs, calc) = (ctx.tree.style(node), ctx.tree.calc_table());
    let margins = i64::from(signed_h_margin(cs, calc)?.raw());
    let minimum = match own_minimum(cs, calc)? {
        Some(minimum) => minimum,
        None => {
            item_widths(ctx, node, env, crate::unit(enough - margins), cold, budget)?.min_content
        }
    };
    Some(i64::from(minimum.raw()) + margins)
}

#[inline]
pub(crate) fn solve_childless_item(
    tree: &dyn LayoutTree,
    node: NodeKey,
    style: &BoxStyle,
    geometry: &mut ItemGeometry,
    is_leaf: bool,
    memos: &mut Pages<LeafMemo>,
) -> Option<ChildlessSolved> {
    let calc = tree.calc_table();
    if is_leaf {
        return solve_leaf_grid_item(
            tree,
            node,
            style,
            &mut geometry.space,
            geometry.fit_inline,
            memos,
            calc,
        );
    }
    if geometry.fit_inline {
        if sized_by_tracks(style)[0] {
            return None;
        }
        // An empty item's min-content and max-content sizes both consist
        // of its padding and border. Fit them before distributing free space.
        let edges = box_edges(style, geometry.space.padding_basis(), calc).ok()?[0];
        let sizes = MinMaxSizes {
            min_content: edges,
            max_content: edges,
        };
        geometry
            .resolve_inline_fit(style, Writing::default(), Some(sizes), calc)
            .ok()?;
    }
    solve_empty_grid_item(style, &geometry.space, calc)
}

#[inline]
fn box_pad_edges(
    cs: &BoxStyle,
    basis_x: Option<LayoutUnit>,
    calc: &CalcTable,
) -> Option<([LayoutUnit; 4], LayoutSides, [LayoutUnit; 2])> {
    let border = cs.padding_edge_inset();
    let (pad, edges) = pad_and_edges(&cs.padding, border, basis_x, calc).ok()?;
    Some((pad, border, edges))
}

#[inline]
fn solve_empty_grid_item(
    cs: &BoxStyle,
    space: &ConstraintSpace,
    calc: &CalcTable,
) -> Option<ChildlessSolved> {
    let (pad, _, edges) = box_pad_edges(cs, space.percent_basis[0], calc)?;
    let mut min = edges;
    let mut max = [LayoutUnit::MAX; 2];
    let mut size = [None; 2];
    for a in 0..2 {
        if !space.ignore_own_bounds[a] {
            [min[a], max[a]] = space.border_limits(cs, a, edges[a], calc).ok()?;
        }
        size[a] = if let Some((fixed, _)) = space.fixed[a] {
            Some(fixed)
        } else if space.ignore_own_size[a] {
            None
        } else {
            space
                .border_size(cs, a, cs.size[a], edges[a], calc)
                .ok()?
                .map(|v| v.min(max[a]).max(min[a]))
        };
    }
    let mut definite = [0, 1].map(|a| size[a].is_some() && space.fixed[a].is_none_or(|p| p.1 .0));
    if let Some(r) = AspectRatio::preferred(cs.aspect_ratio).ok()? {
        let transfer = |v, to| cs.transfer_border_size(r, edges, to, v);
        if let (None, Some(h), false) = (size[0], size[1], space.ignore_own_size[0]) {
            size[0] = Some(transfer(h, 0).min(max[0]).max(min[0]));
            definite[0] = definite[1];
        }
        if size[0].is_none() && size[1].is_none() {
            if !space.ignore_own_bounds[0] && cs.min_size[1] != LengthValue::Auto {
                min[0] = min[0].max(transfer(min[1], 0).min(max[0]));
            }
            if !space.ignore_own_bounds[0] && max[1] != LayoutUnit::MAX {
                max[0] = max[0].min(transfer(max[1], 0).max(min[0]));
            }
        }
        if size[0].is_none() {
            if let Available::Definite(w) = space.available[0] {
                size[0] = Some(w.min(max[0]).max(min[0]));
                definite[0] = true;
            }
        }
        if let (Some(w), None) = (size[0], size[1]) {
            size[1] = Some(transfer(w, 1).min(max[1]).max(min[1]));
            definite[1] = definite[0];
        }
    }
    let w = size[0].unwrap_or_else(|| match space.available[0] {
        Available::Definite(v) if !space.ignore_own_size[0] => v.min(max[0]).max(min[0]),
        _ => edges[0].min(max[0]).max(min[0]),
    });
    let h = size[1].unwrap_or_else(|| edges[1].min(max[1]).max(min[1]));
    let proof = if size[1].is_some_and(|sh| sh == h) && definite[1] {
        HeightProof::Definite
    } else {
        HeightProof::Measured
    };
    Some((w, h, physical_sides(pad), None, proof))
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn solve_leaf_grid_item(
    tree: &dyn LayoutTree,
    ch: NodeKey,
    cs: &BoxStyle,
    space: &mut ConstraintSpace,
    fit_inline: bool,
    leaf_memos: &mut Pages<LeafMemo>,
    calc: &CalcTable,
) -> Option<ChildlessSolved> {
    let src = tree.leaf_source(ch).flatten()?;
    let (pad, border, edges) = box_pad_edges(cs, space.percent_basis[0], calc)?;
    if fit_inline {
        let Available::Definite(offer) = space.available[0] else {
            return None;
        };
        let src = src.as_ref();
        let (min_w, max_w, _, _) =
            measure_leaf_natural(tree, ch, src, space.env, leaf_memos).ok()??;
        let mut fitted = max_w + edges[0];
        if fitted > offer {
            let min_w = match min_w {
                Some(min_w) => min_w,
                None => measure_leaf_cached(tree, ch, src, space.env, [None; 2], leaf_memos)?.0,
            };
            fitted = offer.max(min_w + edges[0]);
        }
        let [min, max] = space.border_limits(cs, 0, edges[0], calc).ok()?;
        space.fixed[0] = Some((fitted.min(max).max(min), Definite(true)));
    }
    let ([w, h], baseline, proof) =
        measure_simple_leaf(tree, ch, src.as_ref(), space, edges, leaf_memos)?;
    let bl_box = baseline.map(|b| leaf_baseline(tree, ch, h, pad[0] + border.top, b));
    Some((w, h, physical_sides(pad), bl_box, proof))
}
