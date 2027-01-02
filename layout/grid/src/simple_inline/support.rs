//! Read-only intrinsic helpers, item sizing helpers, and frame-pool reset for
//! the simple cold grid fast path.
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::GridFrame;
use exact_layout::*;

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
        fit: Option<Fit>,
    },
}

#[derive(Clone, Copy, Default)]
pub(super) struct PlacedGridItem {
    pub(super) node: NodeKey,
    pub(super) row: u16,
    /// The rows that it is over after its first.
    pub(super) more_rows: u16,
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
    /// What an automatic column read of the item, and the `enough` it asked with.
    pub(super) widths: Option<(MinMaxSizes, LayoutUnit)>,
    /// The automatic column takes the room, whatever the item contains.
    pub(super) leaves_room: bool,
    /// The most that its least width, with margins, can be for its column to stay as wide.
    pub(super) most: Option<LayoutUnit>,
}

impl PlacedGridItem {
    pub(super) fn last_row(&self) -> usize {
        usize::from(self.row) + usize::from(self.more_rows)
    }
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

/// Leaves the references to `ids` to the arena, which releases one a step.
pub(crate) fn retire_fragments(
    arena: &FragmentArena,
    ids: impl Iterator<Item = FragmentId> + 'static,
) {
    let held = arena.clone();
    arena.retire_values(ids.map(move |id| held.release(id)));
}

impl Drop for ChildFragments {
    fn drop(&mut self) {
        if let Some(arena) = &self.arena {
            // A frame that ends before its release phase: the arena takes its
            // references, one a step.
            retire_fragments(arena, core::mem::take(&mut self.retained).into_iter());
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

/// Whether the content of a column decides its width while a grid is asked for its own: a flexible
/// column of a factor of 1 or more, or one that is as wide as its min-content.
fn follows_content(track: &crate::tracks::Track) -> bool {
    use crate::tracks::{Breadth, ONE_FR};
    !matches!(track.min, Breadth::MaxContent)
        && (track.max == Breadth::MinContent || track.weight() >= ONE_FR)
}

/// The widths of the columns of a grid sized under a max-content constraint, added up. The widest
/// share of a flexible one sizes all of them (CSS Grid 2 §12.7.1).
#[cold]
pub(super) fn max_content_sum(cols: &[crate::tracks::Track]) -> LayoutSum {
    use crate::{
        sizing::Fraction,
        tracks::{ColumnShares, ONE_FR},
    };
    let mut widest = Fraction::new(0, ONE_FR);
    for col in cols.iter().filter(|col| col.weight() > 0) {
        widest.include(Fraction::new(i64::from(col.limit().raw()), col.weight()));
    }
    let mut shares = ColumnShares::default();
    cols.iter().fold(LayoutSum::ZERO, |sum, col| {
        let (space, all) = (widest.numerator, widest.denominator);
        sum.add_unit(match col.weight() {
            0 => col.limit(),
            weight => shares.expand(space, all, weight, col.base),
        })
    })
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
                        || (!allow_flex && follows_content(&tr))
                        || (tr.min == Breadth::Auto
                            && (tr.max == Breadth::Auto
                                || (allow_flex && matches!(tr.max, Breadth::Flex(_)))))
                        || (tr.min == Breadth::MinContent && tr.max == Breadth::Auto));
                if !ok {
                    return None;
                }
                any_auto_min |= tr.min == Breadth::Auto && matches!(tr.max, Breadth::Flex(_));
                any_auto |= tr.max == Breadth::Auto || !allow_flex && follows_content(&tr);
                tr
            }
        };
        out[c] = tr;
    }
    Some((any_auto_min, any_auto))
}

/// For `enough`, see `item_widths`. `asked`: the grid is asked for its content width.
#[allow(clippy::too_many_arguments)]
pub(super) fn accumulate_simple_col(
    ctx: &StepContext<'_>,
    ch: NodeKey,
    cs: &BoxStyle,
    env: EnvRevision,
    enough: LayoutUnit,
    asked: bool,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    cols: &mut [crate::tracks::Track],
) -> Option<Option<MinMaxSizes>> {
    use crate::tracks::Breadth;
    let calc = ctx.tree.calc_table();
    let touches_auto = cols
        .iter()
        .any(|col| col.max == Breadth::Auto || asked && follows_content(col));
    let [col] = cols else {
        // Over a flexible column, an item adds its own minimum to that alone, which
        // `check_auto_min_col` looks at (CSS Grid 2 §6.6, §12.5).
        let flexible = |col: &crate::tracks::Track| matches!(col.max, Breadth::Flex(_));
        return (!touches_auto || !asked && cols.iter().any(flexible)).then_some(None);
    };
    if !touches_auto && !matches!((col.min, col.max), (Breadth::Auto, Breadth::Flex(_))) {
        return Some(None);
    }
    let m = signed_h_margin(cs, calc)?;
    let own_minimum = own_minimum(cs, calc)?;
    let read = if touches_auto || own_minimum.is_none() {
        let enough = match enough {
            _ if asked && col.max == Breadth::MinContent => LayoutUnit::MIN,
            _ if asked && col.max != Breadth::Auto && matches!(col.min, Breadth::Fixed(_)) => {
                LayoutUnit::MAX
            }
            LayoutUnit::MIN | LayoutUnit::MAX => enough,
            _ => crate::unit(i64::from(enough.raw()) - i64::from(m.raw())),
        };
        Some(item_widths(ctx, ch, env, enough, cold, budget)?)
    } else {
        None
    };
    let sizes = read.unwrap_or_default();
    let min_contrib = match col.min {
        Breadth::Fixed(_) => LayoutUnit::ZERO,
        Breadth::MinContent => sizes.min_content + m,
        _ => own_minimum.unwrap_or(sizes.min_content) + m,
    };
    if min_contrib > col.base {
        col.base = min_contrib;
    }
    if touches_auto {
        let max_contrib = m + if col.max == Breadth::MinContent {
            sizes.min_content
        } else {
            sizes.max_content
        };
        let lim = col.limit.unwrap_or(col.base).max(col.base);
        if max_contrib > lim {
            col.limit = Some(max_contrib);
        }
    }
    Some(read)
}

/// What the width of a column took from the widths of an item's content.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Took {
    #[default]
    Both,
    Wider,
    /// Only that they are within these.
    Limits,
}

/// The content widths that a column read of its item, for a record: an item of a given width has
/// none. `None` if a record cannot hold them.
pub(super) type WidthsRead = Option<(Option<MinMaxSizes>, Took)>;

/// The content widths of an item that fits its content in a room, and the room.
pub(super) type Fit = (MinMaxSizes, LayoutUnit);

/// `widths_read` of an item that fits its content. `most` is as in `PlacedGridItem`.
pub(super) fn fit_read(
    (sizes, room): Fit,
    most: Option<LayoutUnit>,
    style: &BoxStyle,
    calc: &CalcTable,
) -> WidthsRead {
    let most = match most {
        Some(most) if own_minimum(style, calc)?.is_none() => most - signed_h_margin(style, calc)?,
        _ => LayoutUnit::MAX,
    };
    if sizes.min_content > room {
        return Some((Some(sizes), Took::Both));
    }
    // As wide as its room, the item has content that only allows that.
    let (read, took) = if sizes.max_content <= room {
        (MinMaxSizes::fixed(sizes.max_content), Took::Wider)
    } else {
        (MinMaxSizes::fixed(room), Took::Limits)
    };
    (read.max_content <= most).then_some((Some(read), took))
}

/// `widths_read` of an item that leaves its flexible column as wide as the others do.
pub(super) fn limits_read(most: LayoutUnit, style: &BoxStyle, calc: &CalcTable) -> WidthsRead {
    if own_minimum(style, calc)?.is_some() {
        return Some((None, Took::Both));
    }
    let limits = MinMaxSizes {
        min_content: most - signed_h_margin(style, calc)?,
        max_content: LayoutUnit::MIN,
    };
    Some((Some(limits), Took::Limits))
}

pub(super) fn widths_read(
    read: Option<(MinMaxSizes, LayoutUnit)>,
    style: &BoxStyle,
    column: LayoutUnit,
    calc: &CalcTable,
) -> WidthsRead {
    let (sizes, enough) = read?;
    if resolve_length(style.size[0], None, calc).ok()?.is_some() {
        return Some((None, Took::Both));
    }
    let margin = signed_h_margin(style, calc)?;
    // A minimum over what was enough is exact, and the column may be as wide as it is.
    if enough == LayoutUnit::MIN || enough != LayoutUnit::MAX && sizes.min_content + margin > enough
    {
        return Some((Some(sizes), Took::Both));
    }
    // With room for the wider, no minimum counted, and it may not be exact.
    let widest = MinMaxSizes {
        min_content: LayoutUnit::ZERO,
        max_content: sizes.max_content,
    };
    let room = column - margin;
    // A percentage, which the content widths leave out, takes some of the room.
    let mut edges = style.padding.iter().chain(&style.margin);
    let whole = !edges.any(|side| side.reads_basis(calc));
    (whole && sizes.max_content <= room).then_some((Some(widest), Took::Wider))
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

/// Whether a flexible column in `spanned`, `less` units narrower, is wider than its exact share, by
/// the part of a unit carried from those before it, or counts as wider. A minimum of that width
/// holds the column (CSS Grid 2 §12.7.1).
#[cold]
pub(super) fn exceeds_share(
    cols: &[crate::tracks::Track],
    spanned: &[crate::tracks::Track],
    less: i64,
) -> bool {
    use crate::tracks::{add_fr_weight, exceeds_fr_share, Track};
    let width = |col: &Track| i64::from(col.base.raw());
    let shares = |col: &&Track| col.weight() > 0 && !col.fr_frozen;
    let (mut widths, mut weights) = (0, 0);
    for col in cols.iter().filter(shares) {
        widths += width(col);
        weights = add_fr_weight(weights, col.weight());
    }
    let mut spanned = spanned.iter().filter(shares);
    spanned.any(|col| exceeds_fr_share(width(col) - less, col.weight(), widths, weights))
}

/// The most that an item across `spanned` can take of the flexible columns of automatic minimum
/// before a share of it is wider than its column, or than that less one unit or two. The shares
/// are as the flex factors (CSS Grid 2 §12.5).
#[cold]
fn held_by_factors(spanned: &[crate::tracks::Track]) -> [i64; 3] {
    use crate::tracks::{Breadth, Track};
    let shares = || {
        let flexible =
            |col: &&Track| col.min == Breadth::Auto && matches!(col.max, Breadth::Flex(_));
        spanned.iter().filter(flexible)
    };
    let total: i128 = shares().map(|col| col.weight()).sum();
    [0, 1, 2].map(|less| {
        let most = |col: &Track| {
            let width = i128::from(col.base.raw()) - less;
            (col.weight() > 0).then(|| (width * total).div_euclid(col.weight()))
        };
        let most = shares().filter_map(most).min().unwrap_or(0);
        i64::try_from(most).unwrap_or(i64::MAX / 2)
    })
}

/// The most that the least width of an item, with its margins, can be for the columns to stay as
/// they are, if there is such a limit. `None` if it is more.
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
) -> Option<Option<LayoutUnit>> {
    let spanned = &cols[c0..c1];
    let Some(room) = room_for_minimum(spanned, col_gap) else {
        return Some(None);
    };
    let mut ask = |allowed| match spanned {
        [_] => minimum_contribution(ctx, ch, env, allowed, cold, budget),
        _ => {
            let least = least_width(ctx.tree.style(ch), ctx.tree.calc_table());
            Some(i64::from(least?.raw()))
        }
    };
    let mut allowed = room[0];
    let mut minimum = ask(allowed)?;
    if minimum <= room[2] {
        allowed = room[2];
    } else if exceeds_share(cols, spanned, 0) {
        // Rounded up by less than a unit, a column can still count as wider one unit narrower.
        allowed = room[1 + usize::from(exceeds_share(cols, spanned, 1))];
        minimum = ask(allowed)?;
    }
    (minimum <= allowed).then(|| Some(crate::unit(allowed)))
}

/// The greatest minimum of an item over `spanned` that leaves flexible tracks as wide as they
/// are, and the greatest that leaves them so if each is a unit narrower, or two. `None` if no item
/// can widen them. Over several tracks, the flexible ones take all that the others lack, and the
/// automatic minimum is 0 (CSS Grid 2 §6.6, §12.5).
fn room_for_minimum(spanned: &[crate::tracks::Track], gap: LayoutUnit) -> Option<[i64; 3]> {
    use crate::tracks::Breadth;
    if let [track] = spanned {
        let width = i64::from(track.base.raw());
        let grows = track.min == Breadth::Auto && matches!(track.max, Breadth::Flex(_));
        return grows.then_some([width, width - 1, width - 2]);
    }
    let (mut flexible, mut least, mut room) = (0, i64::MAX, 0);
    let (mut weight, mut alike) = (0, true);
    for track in spanned {
        if track.min == Breadth::Auto && matches!(track.max, Breadth::Flex(_)) {
            alike &= flexible == 0 || track.weight() == weight;
            weight = track.weight();
            flexible += 1;
            least = least.min(i64::from(track.base.raw()));
        } else if let Breadth::Fixed(minimum) = track.min {
            // Items size the automatic tracks before the free space grows this one.
            room += i64::from(minimum.raw());
        }
        // An automatic one may have grown since. Its width is left out.
    }
    let gaps = i64::from(gap.raw()) * (spanned.len() as i64 - 1);
    let held = || match alike {
        true => [0, 1, 2].map(|less| (least - less) * flexible),
        false => held_by_factors(spanned),
    };
    (flexible > 0).then(|| held().map(|held| held + room + gaps))
}

/// Adds the least size of an item over several tracks, with its margins, to the flexible one
/// among them, which takes all that the others lack (CSS Grid 2 §6.6, §12.5). `false` if
/// several would share it.
pub(super) fn grow_flexible_track(
    spanned: &mut [crate::tracks::Track],
    gap: LayoutUnit,
    least: LayoutUnit,
) -> bool {
    use crate::tracks::Breadth;
    let gaps = i64::from(gap.raw()) * (spanned.len() as i64 - 1);
    let mut lack = i64::from(least.raw()) - gaps;
    let (mut flexible, mut several) = (None, false);
    for track in spanned {
        if track.min == Breadth::Auto && matches!(track.max, Breadth::Flex(_)) {
            several |= flexible.is_some();
            flexible = Some(track);
        } else {
            lack -= i64::from(track.base.raw());
        }
    }
    let Some(track) = flexible.filter(|_| lack > 0) else {
        return true;
    };
    if !several {
        track.base = track.base.max(crate::unit(lack));
    }
    !several
}

/// The width with margins that an item's own sizes give it, without its content.
pub(super) fn least_width(style: &BoxStyle, calc: &CalcTable) -> Option<LayoutUnit> {
    let least = intrinsic_inline_bounds(style, calc)?.1;
    Some(own_minimum(style, calc)?.unwrap_or(least) + signed_h_margin(style, calc)?)
}

/// The height with margins that an item's own sizes give it, without its content.
pub(super) fn least_height(
    style: &BoxStyle,
    width: LayoutUnit,
    calc: &CalcTable,
) -> Option<LayoutUnit> {
    if style.uses_ratio() || style.uses_intrinsic_keyword(1) {
        return None;
    }
    let edges = box_edges(style, Some(width), calc).ok()?[1];
    let border = |v| style.specified_border_size(v, 1, edges);
    let least = resolve_minimum(style.min_size[1], None, calc).ok()?;
    let most = resolve_length(style.max_size[1], None, calc).ok()?;
    let height = resolve_length(style.size[1], None, calc).ok()?;
    let least = least.map_or_else(|| edges - style.gutter_extent(1), border);
    let height = height.map_or(least, |v| {
        border(v).min(most.map_or(LayoutUnit::MAX, border))
    });
    let margins = resolve_signed_edges(&style.margin, Some(width), calc).ok()?;
    Some(height.max(least) + margins[0] + margins[2])
}

/// The automatic minimum of a row whose items have been measured: what scrolls adds only its own
/// sizes (CSS Grid 2 §6.6). `None` if an item is over other rows too.
#[cold]
#[inline(never)]
pub(super) fn least_row_height(
    tree: &dyn LayoutTree,
    items: &[PlacedGridItem],
    row: usize,
    (cols, start): (&[crate::tracks::Track], LayoutUnit),
) -> Option<LayoutUnit> {
    let calc = tree.calc_table();
    let mut least = LayoutUnit::ZERO;
    let over = |it: &&PlacedGridItem| (usize::from(it.row)..=it.last_row()).contains(&row);
    for it in items.iter().filter(over) {
        if it.more_rows > 0 {
            return None;
        }
        let style = tree.style(it.node);
        let width = col_span_area_x(cols, start, it.col_start.into(), it.col_end.into()).1;
        least = least.max(if style.automatic_content_minimum(1) {
            let margins = resolve_signed_edges(&style.margin, Some(width), calc).ok()?;
            it.nat_size[1] + margins[0] + margins[2]
        } else {
            least_height(style, width, calc)?
        });
    }
    Some(least)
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
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    (parent, parent_run): (NodeKey, u64),
    ch: NodeKey,
    cols: &[crate::tracks::Track],
    (c0, c1, reads_content): (usize, usize, bool),
    (cid, child_run): (FragmentId, u64),
    (fitted, fit, kept): (bool, Option<Fit>, bool),
    widths: WidthsRead,
) {
    use crate::tracks::Breadth;
    let info = ctx.tree.node_info(ch);
    let style = info.style;
    let child = (ch, style.display.child_solver(), child_run);
    let obs = ColdObs::layout((parent, Solver::Grid, parent_run), child, cid);
    let spanned = &cols[c0..c1];
    let flexible = |c: &crate::tracks::Track| matches!(c.max, Breadth::Flex(_));
    let col_auto = (spanned.iter()).any(|c| c.min == Breadth::Auto || c.max == Breadth::Auto)
        && !(spanned.len() > 1 && spanned.iter().any(flexible));
    let widths = match fit {
        Some(fit) if widths.is_none() && !col_auto => {
            fit_read(fit, None, style, ctx.tree.calc_table())
        }
        _ => widths,
    };
    // An automatic track took its size from the item's content, which a layout that reads
    // the track's size does not show. The height is recorded beside it.
    let [reads_width, reads_height] = ctx.arena.with_space(cid, |_, space| {
        let by_row = space.percent_basis[1].is_some() && !row_basis_independent(info.deps);
        [
            space.fixed[0].is_some() || space.percent_basis[0].is_some(),
            space.fixed[1].is_some() || by_row,
        ]
    });
    let hides_height = reads_content && reads_height;
    let measured = hides_height
        && style.size[1].is_auto()
        && !style.uses_ratio()
        && !style.leaf_sizing.is_replaced();
    let ineligible =
        widths.is_none() && (fitted || (col_auto && reads_width)) || (hides_height && !measured);
    let (_, took) = widths.unwrap_or_default();
    let mut obs = ColdObs {
        ineligible,
        content_height: match measured && !ineligible {
            true => ContentHeight::Asked,
            false => ContentHeight::Unread,
        },
        intrinsic_sizes: widths.and_then(|(sizes, _)| sizes).filter(|_| !ineligible),
        max_content_only: took == Took::Wider,
        allows: took == Took::Limits,
        ..obs
    };
    let has_kids = !info.children.is_empty();
    if obs.content_height == ContentHeight::Asked && has_kids {
        cold.note_content_height();
    }
    if !kept || !cold.observed(&obs) {
        if obs.content_height == ContentHeight::Asked && !has_kids {
            match keep_content_layout(ctx, cold, (ch, &info), &obs) {
                Some(true) => obs.content_height = ContentHeight::Kept,
                Some(false) => {}
                None => obs.ineligible = true,
            }
        }
        cold.record_obs(obs);
    }
}

/// Keeps the layout of a text or an empty item at the height that its row read. `false` where the
/// one in `obs` equals it. A row makes the height definite, and an edit compares that too.
#[inline(never)]
fn keep_content_layout(
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    (ch, info): (NodeKey, &NodeInfo<'_>),
    obs: &ColdObs,
) -> Option<bool> {
    let (arena, calc) = (ctx.arena, ctx.tree.calc_table());
    let mut space = obs.content_space(arena, info.style);
    let solved = if info.has_leaf {
        let memos = &mut *cold.leaf_memos;
        solve_leaf_grid_item(ctx.tree, (ch, info), &mut space, false, memos, calc)
    } else {
        solve_empty_grid_item(info.style, &space, calc)
    };
    let laid_out = arena.with(obs.fragment, |f| (f.size.height, f.proof));
    let solved = solved?;
    if (solved.1, solved.4) == laid_out {
        return Some(false);
    }
    let (mut child, padding) = childless_summary(info, solved);
    let id = arena.insert_childless(
        (ch, info),
        &space,
        child.size,
        padding,
        child.baselines,
        child.bfc_block_offset,
        child.proof,
    );
    cold.show_lines(ctx, (ch, info), id, &mut child.overflow);
    cold.keep_layout(ch, obs.child_solver, id);
    arena.release(id);
    Some(true)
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
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    solved: ChildlessSolved,
) -> (FragmentId, u64, ChildSummary) {
    let (mut child, padding) = childless_summary(info, solved);
    let id = ctx.arena.insert_childless(
        (node, info),
        space,
        child.size,
        padding,
        child.baselines,
        child.bfc_block_offset,
        child.proof,
    );
    cold.show_lines(ctx, (node, info), id, &mut child.overflow);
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
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    slot: Option<(FragmentId, usize)>,
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    solved: ChildlessSolved,
) -> (FragmentId, u64, bool, ChildSummary) {
    if let Some(id) = cold.reuse_slot(ctx.arena, slot, (node, info), space) {
        let mut child = childless_summary(info, solved).0;
        cold.show_lines(ctx, (node, info), id, &mut child.overflow);
        return (id, 0, true, child);
    }
    let (id, run, child) = publish_childless(ctx, cold, (node, info), space, solved);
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
    if (cs.min_size[axis].is_auto() || cs.min_size[axis].is_zero_px())
        && cs.max_size[axis].is_auto()
    {
        return Some(available_size.max(edges));
    }
    let edges = edges + cs.gutter_extent(axis);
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
    if cs.uses_ratio() {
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
            && cs.size[axis].is_auto()
        {
            space.fixed[axis] = Some((
                simple_stretch_fixed(cs, axis, avail, &space, calc)?,
                Definite(true),
            ));
        }
        space.available[axis] = Available::Definite(avail);
    }
    let fit_inline = space.fixed[0].is_none() && cs.size[0].is_auto();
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

/// Whether an item is a square as wide as its column, with nothing around it. Content can make it
/// higher. An image does not stretch to its row, and so takes no width from it.
#[cold]
pub(super) fn is_square_tile(style: &BoxStyle) -> bool {
    matches!(style.display, Display::Block | Display::Flex)
        && style.aspect_ratio == Some(AspectRatio::new(1., 1.))
        && !style.leaf_sizing.is_replaced()
        && (style.size[0] == LengthValue::Percent(1.) || style.size[0].is_auto())
        && style.size[1].is_auto()
        && [style.min_size, style.max_size] == [[LengthValue::Auto; 2]; 2]
        && style.border == LayoutSides::default()
        && !style.has_gutter()
        && all_zero_edges(&style.padding)
        && all_zero_edges(&style.margin)
}

/// Whether a grid has columns of one flexible size, and rows as high as their items.
pub(super) fn has_equal_columns(grid: &BoxStyle) -> bool {
    matches!(grid.grid.columns.first(), Some(GridTrackSize::Fr(_))) && repeats_one_column(grid)
}

/// Whether the columns of a grid have one size, and its rows are as high as their items.
fn repeats_one_column(grid: &BoxStyle) -> bool {
    let columns = &grid.grid.columns;
    columns.iter().all(|column| *column == columns[0])
        && grid.grid.rows.is_empty()
        && grid.grid_container.auto_tracks[1].is_empty()
}

/// Whether square tiles that take their width from the row (CSS Grid 2 §12.1, step 3) fill all rows.
/// A last row that is not full would keep the height it has in the first columns.
pub(super) fn tiles_fill_rows(
    tree: &dyn LayoutTree,
    items: &[PlacedGridItem],
    columns: usize,
) -> bool {
    let is_next_tile = |(i, it): (usize, &PlacedGridItem)| {
        let style = tree.style(it.node);
        (usize::from(it.row), usize::from(it.col_start)) == (i / columns, i % columns)
            && it.align[1].0 == AlignSelf::Normal
            && style.automatic_content_minimum(0)
            && is_square_tile(style)
    };
    items.len() % columns == 0 && items.iter().enumerate().all(is_next_tile)
}

/// The children of a grid as it places them (CSS Grid 2 §6.3).
#[cold]
#[inline(never)]
pub(super) fn by_order(tree: &dyn LayoutTree, kids: &[NodeKey]) -> Vec<NodeKey> {
    let mut kids = kids.to_vec();
    kids.sort_by_key(|&kid| tree.style(kid).order);
    kids
}

/// The width that equal columns take from square tiles, while a grid that holds nothing else is asked
/// for its own. Empty tiles take none. With texts in them, a column that starts at a length is as
/// wide as the widest text, or as the highest where that is more, since every tile takes its width
/// from its row (CSS Grid 2 §12.1, step 3). Where a tile stands, and so its `order`, changes nothing.
///
/// `None` for other grids, and where a box gives the grid a height, which its rows would share and
/// the tiles would take their width from. A column asks for the width at such a height, unless it
/// lays the grid out at one width.
#[cold]
#[inline(never)]
pub(super) fn tiles_width(
    ctx: &StepContext<'_>,
    grid: &BoxStyle,
    kids: &[NodeKey],
    input: &IntrinsicInput,
    column: &crate::tracks::Track,
    cold: &mut ColdContext<'_>,
) -> Option<LayoutUnit> {
    use crate::tracks::Breadth;
    let tree = ctx.tree;
    let gets_height = [grid.size[1], grid.min_size[1]] != [LengthValue::Auto; 2]
        || input.definite_block.is_some()
        || (tree.parent(ctx.node))
            .is_some_and(|parent| grid.may_get_height_from(tree.style(parent)));
    if gets_height || !matches!(column.max, Breadth::Flex(_)) || !repeats_one_column(grid) {
        return None;
    }
    let mut widest = LayoutUnit::ZERO;
    for &child in kids {
        let info = tree.node_info(child);
        let style = info.style;
        if style.display == Display::None {
            continue;
        }
        if !is_square_tile(style)
            || !super::plain_item(&info)
            || style.grid_item.placement != GridItemStyle::default().placement
            || !info.children.is_empty()
        {
            return None;
        }
        if !info.has_leaf {
            continue;
        }
        let source = tree.leaf_source(child).flatten()?.as_ref();
        if !matches!(column.min, Breadth::Fixed(_))
            || !cold.has_builtin_leaf()
            || !is_simple_leaf(style, source)
            || tree.text_style(child).properties.is_some()
            || item_alignment(grid, style, 1).0 != AlignSelf::Normal
        {
            return None;
        }
        let text = measure_leaf_natural(tree, child, source, input.env, cold.leaf_memos);
        let (_, width, height, _) = text.ok()??;
        let height = Some(height).filter(|_| style.automatic_content_minimum(1));
        widest = widest.max(width).max(height.unwrap_or_default());
    }
    Some(widest)
}

/// Whether an item laid out to measure its row, in the column it is placed in, already has
/// its final size and layout.
#[inline]
pub(super) fn can_reuse_prebuilt(
    (tree, arena): (&dyn LayoutTree, &FragmentArena),
    node: NodeKey,
    info: &NodeInfo<'_>,
    probe_fixed_x: Option<(LayoutUnit, Definite)>,
    final_sp: &ConstraintSpace,
    (nat_h, proof): (LayoutUnit, HeightProof),
) -> bool {
    // Percentages in a tile are of the height that its ratio gives.
    let independent = row_basis_independent(info.deps) || is_square_tile(info.style);
    probe_fixed_x == final_sp.fixed[0]
        && match final_sp.fixed[1] {
            None => independent,
            Some((height, definite)) => {
                definite.0
                    && height == nat_h
                    && (info.hints.unproven_natural_height != 0
                        && proof != HeightProof::Unproved
                        && settled_in_row(tree, arena, node)
                        || independent && natural_grid_item(tree, arena, node, info.style))
            }
        }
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
pub(super) fn intrinsic_inline_bounds(
    style: &BoxStyle,
    calc: &CalcTable,
) -> Option<(LayoutUnit, LayoutUnit, LayoutUnit)> {
    let edges = box_edges(style, None, calc).ok()?[0];
    let border = |v| style.specified_border_size(v, 0, edges);
    let min = resolve_minimum(style.min_size[0], None, calc)
        .ok()?
        .map_or_else(|| edges - style.gutter_extent(0), border);
    let max = resolve_length(style.max_size[0], None, calc)
        .ok()?
        .map_or(LayoutUnit::MAX, border);
    Some((edges, min, max.max(min)))
}

/// The minimum contribution an item's own sizes give: its preferred width, or else its
/// minimum (CSS Grid 2 §6.6). `None` in it: the automatic minimum, from the content.
#[inline]
pub(super) fn own_minimum(style: &BoxStyle, calc: &CalcTable) -> Option<Option<LayoutUnit>> {
    let (edges, min, max) = intrinsic_inline_bounds(style, calc)?;
    let preferred = resolve_length(style.size[0], None, calc).ok()?;
    if preferred.is_none() && style.automatic_content_minimum(0) {
        // An image whose width is a percentage can shrink (CSS Sizing 3 §5.2.2).
        let is_image = style.leaf_sizing.is_replaced() && style.size[0].is_percentage();
        return Some(is_image.then_some(min));
    }
    let border = preferred
        .filter(|_| !limit_lets_shrink(style))
        .map(|v| style.specified_border_size(v, 0, edges));
    Some(Some(border.unwrap_or(min).min(max).max(min)))
}

/// Whether the fast path knows what the image contributes to the columns of its grid `parent`. The
/// height of a row that stretches it would give it a width.
#[cold]
#[inline(never)]
pub(super) fn knows_image_widths(
    tree: &dyn LayoutTree,
    node: NodeKey,
    parent: &BoxStyle,
    style: &BoxStyle,
) -> bool {
    let stretches =
        || style.size[1].is_auto() && item_alignment(parent, style, 1).0 == AlignSelf::Stretch;
    let source = tree.leaf_source(node).flatten();
    source.is_some_and(|src| is_image_of_given_width(style, src.as_ref())) && !stretches()
}

/// Whether the item is an image that a percentage as its greatest width lets shrink: its
/// min-content contribution is its least width (CSS Sizing 3 §5.2.2).
fn limit_lets_shrink(style: &BoxStyle) -> bool {
    style.max_size[0].is_percentage() && style.leaf_sizing.is_replaced()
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
        || cold.declines_text(&info)
        || info.deps.nan_lengths != 0
    {
        return None;
    }
    let (edges, min, max) = intrinsic_inline_bounds(s, calc)?;
    let content = if let Some(v) = resolve_length(s.size[0], None, calc).ok()? {
        let width = s.specified_border_size(v, 0, edges);
        MinMaxSizes {
            min_content: if limit_lets_shrink(s) { min } else { width },
            max_content: width,
        }
    } else if !info.children.is_empty() || info.has_text {
        // A height around the grid can break a column's lines and widen it.
        if holds_wrapping_column(tree, ctx.arena, node) {
            return None;
        }
        let widest = enough == LayoutUnit::MAX;
        let input = IntrinsicInput {
            epoch: info.epoch,
            env,
            max_content_only: widest,
            ..IntrinsicInput::new(HeightKnown::First)
        };
        let child = ctx.cold_child(node);
        let sizes = cold.try_widths(s.display, input, enough, &child, 0, budget)?;
        return Some(if widest {
            MinMaxSizes::fixed(sizes.max_content)
        } else {
            sizes
        });
    } else if s.leaf_sizing.is_replaced() {
        let src = tree.leaf_source(node).flatten()?;
        let width = natural_image_width(s, src.as_ref(), calc)? + edges;
        MinMaxSizes {
            min_content: min,
            max_content: width,
        }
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

/// Gives an item with children the width that fits its content in its columns, where its alignment
/// does not stretch it.
#[cold]
#[inline(never)]
pub(super) fn fit_width(
    ctx: &StepContext<'_>,
    (node, style): (NodeKey, &BoxStyle),
    geometry: &mut ItemGeometry,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<Fit> {
    let Available::Definite(offer) = geometry.space.available[0] else {
        return None;
    };
    let calc = ctx.tree.calc_table();
    // `item_widths` has no basis for these, but the item has one here.
    let edges = style.padding.iter().chain([&style.min_size[0]]);
    if edges.copied().any(|v| v.reads_basis(calc)) {
        return None;
    }
    let sizes = item_widths(ctx, node, geometry.space.env, offer, cold, budget)?;
    geometry
        .resolve_inline_fit(style, Writing::default(), Some(sizes), calc)
        .ok()?;
    Some((sizes, offer))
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
    (node, info): (NodeKey, &NodeInfo<'_>),
    geometry: &mut ItemGeometry,
    memos: &mut Pages<LeafMemo>,
) -> Option<ChildlessSolved> {
    let (style, calc) = (info.style, tree.calc_table());
    if info.has_leaf {
        return solve_leaf_grid_item(
            tree,
            (node, info),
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
            if !space.ignore_own_bounds[0] {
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
fn solve_leaf_grid_item(
    tree: &dyn LayoutTree,
    (ch, info): (NodeKey, &NodeInfo<'_>),
    space: &mut ConstraintSpace,
    fit_inline: bool,
    leaf_memos: &mut Pages<LeafMemo>,
    calc: &CalcTable,
) -> Option<ChildlessSolved> {
    let (src, cs) = (tree.leaf_source(ch).flatten()?, info.style);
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
        measure_simple_leaf(tree, (ch, info), src.as_ref(), space, edges, leaf_memos)?;
    let bl_box = baseline.map(|b| leaf_baseline(tree, ch, h, pad[0] + border.top, b));
    Some((w, h, physical_sides(pad), bl_box, proof))
}
