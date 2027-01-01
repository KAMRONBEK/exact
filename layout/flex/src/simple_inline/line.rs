//! The flexible lengths of a line (CSS Flexbox 1 §9.7), and the automatic minimums (§4.5) that
//! are measured only where the line needs them.
use super::grower::holds_zero_basis;
use super::images::settle_images;
use super::patch::{earlier_layout, resolve_flex_child_container};
use super::support::{
    child_layout_space, fill_deferred_minimums, height_sets_width, ratio_minimum, ratio_transfer,
    resolve_line_flex, reveal_held_bases, sized_by_ratio, ContainerMetrics, OptU, PrebuiltGuard,
    SimpleItem, SimpleLine,
};
use crate::distribution::{factor, PhaseShares};
use crate::geometry::*;
use crate::intrinsic::content_width_over;
use crate::item::keeps_width_at_a_height;
use exact_layout::*;

/// The automatic minimum of a row item whose flex base size is given, or `None` where the
/// general solver has to answer. In a line that `grows` it, `resolve_line` measures what
/// the line needs of it later, and this returns zero.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn auto_min_for_opt_base(
    base: U,
    it: &mut SimpleItem,
    grows: bool,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    debug_assert_eq!(m.a, 0, "a height is `content_minimum_before`");
    if it.is_container() && height_sets_width(m, ctx, cold, it.node) {
        return None;
    }
    if grows {
        it.tried = OptU::some(U::MAX);
        return Some(ZERO);
    }
    let min = minimum_over(base, it, (env, m.item_basis[0]), ctx, cold, budget, depth)?;
    if min <= base {
        return Some(ZERO);
    }
    // After an edit the general solver takes the row: what it records of such a container lets
    // later edits stop inside it.
    (it.is_leaf() || !cold.edits()).then_some(min)
}

/// Whether an item of a column takes its height from its ratio, unless its automatic minimum is
/// higher (CSS Sizing 4 §4.3). The height from the ratio sets the lines of a wrapping column,
/// whose content then has no height of its own.
pub(super) fn rises_over_ratio(s: &BoxStyle) -> bool {
    matches!(s.display, Display::Flex | Display::Block)
        && s.uses_ratio()
        && s.size[1].is_auto()
        && !wraps_as_column(s)
}

/// Whether such an item can be laid out without its ratio for the height of its content. Where that
/// is its height, a wrapping column in it would keep the lines that it has without a height, and
/// an edit would break them at that height.
#[cold]
#[inline(never)]
pub(super) fn shows_content_height(node: NodeKey, ctx: &StepContext<'_>) -> bool {
    rises_over_ratio(ctx.tree.style(node)) && !holds_wrapping_column(ctx.tree, ctx.arena, node)
}

/// Whether the ratio of a container with a size still open says more than the fast path reads. Not
/// where the height of its content is asked, nor where nothing in it is in flow.
#[cold]
#[inline(never)]
pub(super) fn takes_size_by_ratio(
    node: NodeKey,
    space: &ConstraintSpace,
    ctx: &StepContext<'_>,
) -> bool {
    let mut kids = ctx
        .tree
        .children(node)
        .iter()
        .map(|&kid| ctx.tree.style(kid));
    kids.any(|kid| kid.display != Display::None && in_flow(kid))
        && !(space.ignore_own_size[1] && shows_content_height(node, ctx))
}

/// The ratio of an item, where its size along `a` can come from it. A leaf applies its own.
#[cold]
#[inline(never)]
pub(super) fn item_ratio(
    s: &BoxStyle,
    a: usize,
    has_kids: bool,
    is_leaf: bool,
) -> Option<Option<AspectRatio>> {
    let reads = match has_kids {
        true => sized_by_ratio(s) || a == 1 && rises_over_ratio(s),
        false => !is_leaf,
    };
    if !reads {
        return Some(None);
    }
    AspectRatio::preferred(s.aspect_ratio).ok()
}

/// Takes the least size of an item from its ratio, if that is `automatic`. Returns whether the
/// item keeps its width at a height given to the row later, which gives the box its width, or its
/// least width; `None` where the general solver has to answer.
#[cold]
#[inline(never)]
pub(super) fn least_by_ratio(
    least: &mut U,
    r: AspectRatio,
    it: &mut SimpleItem,
    s: &BoxStyle,
    a: usize,
    automatic: bool,
    given: bool,
) -> Option<bool> {
    let b = 1 - a;
    let (cross, edges, min) = (it.cross_known.get(), it.edges, it.min[b]);
    let max = [it.max[0].get(), it.max[1].get()];
    it.set_has_ratio(!it.is_container() || cross.is_none());
    if !given
        && cross.is_none()
        && (it.is_container() || ratio_transfer(r, s, edges, a, min) > edges[a] || max[b].is_some())
    {
        return None;
    }
    if automatic {
        *least = ratio_minimum(r, s, edges, a, cross, min, max, it.size[a].get());
    }
    Some(a != 0 || !it.stretch() || keeps_width_at_a_height(s, false, given))
}

/// Raises `least`, the least height of a column's item, to its content height, if `prev`, the
/// column's own layout at its content height, or the cache holds the item at that height. To
/// measure it only here would lay out the boxes in it twice at each level. An item with a ratio
/// `r` is measured all the same: its own layout does not show its content height, which counts up
/// to the height that the ratio gives at the maximum width.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn content_minimum_before(
    least: &mut U,
    r: Option<AspectRatio>,
    it: &mut SimpleItem,
    (idx, prev, env, depth): (usize, Option<FragmentId>, EnvRevision, u8),
    guard: &mut PrebuiltGuard<'_>,
    m: &ContainerMetrics,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<()> {
    let info = ctx.tree.node_info(it.node);
    let mut space = child_layout_space(env, m, it, false, None);
    let id = if r.is_some() {
        if !shows_content_height(it.node, ctx) {
            return None;
        }
        space.ignore_own_size[1] = true;
        let calc = ctx.tree.calc_table();
        resolve_flex_child_container(
            it, &info, idx, &space, prev, None, ctx, calc, cold, budget, depth,
        )?
    } else {
        // A grid that became this column asked the same. It shows an item's own height.
        if !it.is_container() || it.size[1].is_some() {
            return None;
        }
        space.percent_basis[1] = None;
        earlier_layout(it, &info, idx, &space, prev, ctx, cold).ok()?
    };
    it.set_obs_content_main(true);
    it.set_needs_auto_min(false);
    it.set_reads_definite_main(info_may_read_basis(&info, 1));
    it.take_layout(guard, idx, id, info.style);
    if it.prebuilt_proof == HeightProof::Unproved {
        return None;
    }
    let mut content = it.content_minimum(1, it.prebuilt_size[1]);
    if let (Some(r), Some(max_width)) = (r, it.max[0].get()) {
        content = content.min(ratio_transfer(r, info.style, it.edges, 1, max_width) - it.edges[1]);
    }
    *least = content.max(*least);
    Some(())
}

/// The automatic minimum of an item where that is over `enough`, else a size from it to
/// `enough`.
fn minimum_over(
    enough: U,
    it: &SimpleItem,
    given: (EnvRevision, Option<U>),
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<U> {
    let edges = it.edges[0];
    if it.is_container() {
        let enough = enough + edges;
        let width = content_width_over(it.node, given, enough, ctx, cold, budget, depth)?;
        return Some(it.content_minimum(0, width));
    }
    let (tree, memos) = (ctx.tree, &mut *cold.leaf_memos);
    let src = tree.leaf_source(it.node).flatten()?;
    let src = src.as_ref();
    // The minimum may be bounded to `enough` whatever the text is.
    let bounded = it.content_minimum(0, U::MAX) <= enough;
    let enough = if bounded { U::MAX } else { enough };
    let min = measure_leaf_over(tree, it.node, src, given.0, enough, memos)?.0;
    Some(it.content_minimum(0, min + edges))
}

/// Resolves the targets of the items of a line, with the minimums it needs.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_line(
    line: &mut SimpleLine,
    items: &mut [SimpleItem],
    capacity: i64,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<()> {
    // Below negative margins, a column as tall as its content has room for its items to grow, and
    // they share it from a basis of zero otherwise than from their contents.
    if line.hyp_sum < 0 && m.c_inner[m.a].is_none() && holds_zero_basis(items, ctx.tree) {
        return None;
    }
    flex_line(line, items, capacity, m, env, ctx, cold, budget, depth)?;
    if m.has_image {
        line.reads_height = !settle_images(m, items, ctx.tree, env, cold.leaf_memos)?;
    }
    Some(())
}

/// Resolves the flexible lengths of the line.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn flex_line(
    line: &mut SimpleLine,
    items: &mut [SimpleItem],
    capacity: i64,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<()> {
    let given = (env, m.item_basis[0]);
    while line.unmeasured && items.iter().any(|it| it.tried.is_some()) {
        // Targets that all reach their minimums fit the line, so it grows with those counted
        // too (CSS Flexbox 1 §9.7 step 1).
        let grows = capacity > line.hyp_sum - line.extras;
        if grows {
            grow_line(line, items, capacity, 0)?;
        }
        if !measure_minimums(line, items, grows, given, ctx, cold, budget, depth)? && grows {
            return Some(());
        }
    }
    let free = capacity - (line.hyp_sum - line.extras);
    if free > 0 && line.grow_total > 0. {
        return grow_line(line, items, capacity, m.a);
    }
    if free >= 0 || line.shrinking == 0 {
        // The minimums took the room of a line that grew without them.
        for it in items.iter_mut().filter(|_| line.unmeasured) {
            it.target = it.hypothetical;
        }
        return Some(());
    }
    if m.a == 1 {
        // An item over its basis of zero is frozen from the start, so its factor does not count
        // (CSS Flexbox 1 §9.7 step 2). Here its base size is its content's height.
        for it in items.iter_mut().filter(|it| it.base > ZERO) {
            if holds_zero_basis(core::slice::from_ref(it), ctx.tree) {
                it.shrink = 0.;
            }
        }
    }
    reveal_held_bases(items, m, env, ctx, cold, budget)?;
    if m.a == 1 {
        return resolve_line_flex(items, capacity, false, 1);
    }
    let tree = ctx.tree;
    fill_deferred_minimums(items, tree, env, cold.leaf_memos)?;
    for it in items.iter_mut() {
        if cold.recording_obs() {
            it.set_shrinks(it.shrink > 0.);
        }
        if !it.needs_auto_min() || factor(it.shrink) == 0. {
            continue;
        }
        if tree.style(it.node).leaf_sizing.is_replaced()
            || it.is_container() && height_sets_width(m, ctx, cold, it.node)
        {
            return None;
        }
        it.tried = OptU::some(U::MAX);
        it.set_needs_auto_min(false);
        it.set_obs_content_main(true);
    }
    loop {
        resolve_line_flex(items, capacity, false, 0)?;
        if !measure_minimums(line, items, true, given, ctx, cold, budget, depth)? {
            return Some(());
        }
    }
}

/// Resolves the targets of the items of a line that has room to grow them.
#[inline]
fn grow_line(line: &SimpleLine, items: &mut [SimpleItem], capacity: i64, a: usize) -> Option<()> {
    // The sole growing item takes all the room whatever its flex base size is.
    let shares = |it: &SimpleItem| {
        let g = factor(it.grow);
        g > 0. && (g < 1. || g < line.grow_total)
    };
    let free = capacity - (line.hyp_sum - line.extras);
    // A width measured up to the maximum does not show whether the content is wider: only an item
    // whose content is not takes part in the shares. A share under a unit leaves no trace of that.
    let hides_share = |it: &SimpleItem| {
        it.base_clamped() && free as f64 * factor(it.grow) < line.grow_total.max(1.)
    };
    if (items.iter()).any(|it| (it.base_held_at_minimum(a) || hides_share(it)) && shares(it)) {
        return None;
    }
    if line.grow_clamped > 0 || line.grow_total < 1. {
        return resolve_line_flex(items, capacity, true, a);
    }
    let mut shares = PhaseShares::new(free);
    for it in items.iter_mut().rev() {
        let share = shares.next(factor(it.grow), it.through);
        let raw = i64::from(it.hypothetical.raw()) + share;
        it.target = U::from_raw(raw.clamp(0, i32::MAX.into()) as i32);
        if it.tried.is_some() {
            it.tried = OptU::some(it.target);
        }
    }
    Some(())
}

/// Measures the unmeasured minimums that are over the sizes the line `tried`, or else over
/// the base sizes. Returns whether there was one: the line is then to be resolved again, as if
/// that minimum had been known.
#[allow(clippy::too_many_arguments)]
fn measure_minimums(
    line: &mut SimpleLine,
    items: &mut [SimpleItem],
    tried: bool,
    given: (EnvRevision, Option<U>),
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<bool> {
    let mut over = false;
    for it in items {
        let Some(size) = it.tried.get() else {
            continue;
        };
        let enough = if tried { size } else { it.base };
        let min = minimum_over(enough, it, given, ctx, cold, budget, depth)?;
        if min > enough {
            over = true;
            it.min_content_main = min;
            if it.is_container() {
                it.set_needs_auto_min(false);
                it.set_obs_content_main(true);
            }
            let hypothetical = it.hypothetical.max(min);
            line.hyp_sum += i64::from((hypothetical - it.hypothetical).raw());
            line.grow_clamped += u32::from(hypothetical != it.base);
            it.hypothetical = hypothetical;
            it.target = hypothetical;
        } else if tried {
            continue;
        }
        it.tried = OptU::NONE;
    }
    Some(over)
}
