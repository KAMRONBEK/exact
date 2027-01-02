//! A container whose height is from its ratio unless its content is higher (CSS Sizing 4 §4.3).
use super::line::shows_content_height;
use super::support::{ratio_transfer, ContainerMetrics, SimpleBox};
use super::*;

/// What the ratio of a container with items says where a size is still open: its inner height, and
/// whether its content can raise it. The height is `None` where the ratio gives none. `None` where
/// the ratio says more than the fast path reads.
#[cold]
#[inline(never)]
pub(super) fn height_by_ratio(
    node: NodeKey,
    space: &ConstraintSpace,
    bounds: &SimpleBox,
    width: Option<U>,
    ctx: &StepContext<'_>,
) -> Option<(Option<U>, bool)> {
    let s = ctx.tree.style(node);
    if !s.uses_ratio() || !space.fixed.contains(&None) {
        return Some((None, false));
    }
    if !shows_content_height(node, ctx) {
        return None;
    }
    if space.fixed[1].is_some() || space.ignore_own_size[1] {
        return Some((None, false));
    }
    let height = inner_height(s, bounds, width)?;
    Some((Some(height), s.automatic_content_minimum(1)))
}

/// The inner height that the ratio of a container gives it at its inner width. `None` where a
/// limit of its height, or its edges above and below, give it another width through the ratio.
fn inner_height(s: &BoxStyle, bounds: &SimpleBox, width: Option<U>) -> Option<U> {
    let edges = bounds.edges;
    let width = width? + edges[0];
    let ratio = AspectRatio::preferred(s.aspect_ratio).ok()??;
    let by_height = |height| ratio_transfer(ratio, s, edges, 0, height);
    let keeps_width = !s.size[0].is_auto()
        || by_height(bounds.min[1]) <= width
            && bounds.max[1].is_none_or(|max| by_height(max) >= width);
    let height = bounds.clamp(1, ratio_transfer(ratio, s, edges, 1, width));
    keeps_width.then_some((height - edges[1]).max(ZERO))
}

/// The inner height of a container of this one from its ratio, raised to that of its content.
#[cold]
#[inline(never)]
pub(super) fn raised(inner: U, content: i64, m: &ContainerMetrics) -> U {
    let content = LayoutSum::from_raw(content).saturate_to_unit() + m.c_edges[1];
    inner.max(m.clamp(1, content) - m.c_edges[1])
}

/// Stretches the texts of a row, which were measured at the height from its ratio, to the height
/// `inner` that its content gives it. One with a line below the lower height had its baseline there.
#[cold]
#[inline(never)]
pub(super) fn stretch_texts(
    items: &mut [SimpleItem],
    inner: U,
    tree: &dyn LayoutTree,
    env: EnvRevision,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<()> {
    for it in items {
        if it.is_leaf() && it.stretch() && it.cross_known.is_some() {
            let cross = unit(i64::from(inner.raw()) - it.margin_sum(1));
            it.cross_known = OptU::some(it.clamp(1, cross));
            it.set_measured_unconstrained(false);
            measure_leaf_cross(0, false, it, tree, env, leaf_memos)?;
        }
    }
    Some(())
}
