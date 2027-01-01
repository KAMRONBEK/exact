//! The cross size and baseline of a leaf item once its main size is known.
use super::support::*;
use super::*;

/// Whether a leaf's baseline found at the height `cap` holds at `req`. In a box too short for
/// it, the source decides (`MeasureLeaf::baseline_stays_in_box`).
#[inline]
fn baseline_holds(baseline: Option<U>, cap: OptU, req: Option<U>) -> bool {
    let cap = cap.get();
    let holds = |b: U| cap.is_none_or(|cap| b < cap) && req.is_none_or(|h| b <= h);
    cap.is_some() && cap == req || baseline.is_none_or(holds)
}

/// The baseline of a leaf item of a column, which its host gave before the leaf had its height.
#[inline(always)]
pub(super) fn column_baseline(
    tree: &dyn LayoutTree,
    node: NodeKey,
    style: &BoxStyle,
    baseline: Option<U>,
) -> Option<U> {
    // Only a leaf with a basis takes a share of a column that its content does not count in.
    if !style.flex_basis.is_auto() && is_unread(tree, node, style) {
        return Some(Baselines::UNREAD);
    }
    baseline
}

/// Measures a leaf at the content size `known`. Out of line: most leaves keep the measurement
/// that gave them their base size, or only wrap.
#[cold]
#[inline(never)]
fn measure_at(
    tree: &dyn LayoutTree,
    node: NodeKey,
    env: EnvRevision,
    known: [Option<U>; 2],
    edges: [U; 2],
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<(U, U, U, Option<U>)> {
    let src = tree.leaf_source(node).flatten()?;
    measure_item_leaf(tree, node, src.as_ref(), env, known, edges, leaf_memos)
}

/// Measure or reuse a `natural_block_is_final()` leaf item's cross size and baseline
/// after main-axis flex distribution.
#[inline]
pub(super) fn measure_leaf_cross(
    a: usize,
    col_max_content: bool,
    it: &mut SimpleItem,
    tree: &dyn LayoutTree,
    env: EnvRevision,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<()> {
    let natural = it.baselines.first;
    let baseline = if a == 0 {
        let w_content = it.target;
        let h_fixed = it.cross_known.get().map(|v| (v - it.edges[1]).max(ZERO));
        let min_h_c = (it.min[1] - it.edges[1]).max(ZERO);
        let max_h_c = it.max[1]
            .get()
            .map_or(U::MAX, |v| (v - it.edges[1]).max(ZERO));
        let hit = it.measured_unconstrained()
            && w_content >= it.nat_w
            && baseline_holds(natural, it.nat_block_cap, h_fixed);
        let (nat_h, bl) = if hit {
            (it.nat_h, natural)
        } else {
            let src = tree.leaf_source(it.node).flatten()?;
            let (_, _, nh, b) = measure_item_leaf(
                tree,
                it.node,
                src.as_ref(),
                env,
                [Some(w_content), h_fixed],
                it.edges,
                leaf_memos,
            )?;
            (nh, b)
        };
        it.nat_h = nat_h;
        let h_c = h_fixed.unwrap_or(nat_h).min(max_h_c).max(min_h_c);
        it.cross_used = h_c + it.edges[1];
        if h_fixed.is_none() && bl.is_some_and(|bl| bl > h_c) {
            let known = [Some(w_content), Some(h_c)];
            measure_at(tree, it.node, env, known, it.edges, leaf_memos)?.3
        } else {
            bl
        }
    } else {
        let h_content = it.target;
        if let Some(w_border) = it.cross_known.get() {
            let w_content = (w_border - it.edges[0]).max(ZERO);
            let bl = if it.measured_constrained()
                && baseline_holds(natural, it.nat_block_cap, Some(h_content))
            {
                natural
            } else {
                let known = [Some(w_content), Some(h_content)];
                measure_at(tree, it.node, env, known, it.edges, leaf_memos)?.3
            };
            it.cross_used = w_border;
            bl
        } else if col_max_content {
            let (w_c, bl) = if it.measured_unconstrained()
                && baseline_holds(natural, it.nat_block_cap, Some(h_content))
            {
                (it.nat_w, natural)
            } else {
                let known = [None, Some(h_content)];
                let (min_w, max_w, nat_h, bl) =
                    measure_at(tree, it.node, env, known, it.edges, leaf_memos)?;
                it.set_measured_unconstrained(true);
                it.set_min_deferred(false);
                it.nat_min_w = min_w;
                it.nat_w = max_w;
                it.nat_h = nat_h;
                it.nat_block_cap = OptU::some(h_content);
                (
                    it.nat_w,
                    column_baseline(tree, it.node, tree.style(it.node), bl),
                )
            };
            it.cross_used = it.clamp(0, w_c + it.edges[0]);
            // A maximum narrower than the text wraps it.
            if it.cross_used < w_c + it.edges[0] {
                return None;
            }
            bl
        } else {
            return None;
        }
    };
    let height = if a == 0 {
        it.cross_used
    } else {
        it.target + it.edges[1]
    };
    let baseline = if it.size[1].is_some() && is_unread(tree, it.node, tree.style(it.node)) {
        Some(Baselines::UNREAD)
    } else {
        baseline
    };
    let top = it.padding.top + it.border.top;
    it.baselines.first = baseline.map(|b| leaf_baseline(tree, it.node, height, top, b));
    Some(())
}

/// Reads the baseline of a leaf again that its column's line stretches. Its height was measured at
/// a width at which it wraps. In a wider line other glyphs can be on its first line, and the height
/// stays (CSS Flexbox 1 §9.4).
#[cold]
#[inline(never)]
pub(super) fn unwrap_leaf(
    it: &mut SimpleItem,
    line_cross: U,
    tree: &dyn LayoutTree,
    env: EnvRevision,
    leaf_memos: &mut Pages<LeafMemo>,
) -> Option<()> {
    let wraps = it.nat_w + it.edges[0] > it.cross_used;
    let is_unread = it.baselines.first.is_none_or(Baselines::is_unread);
    if !it.is_leaf() || !it.stretch() || !wraps || is_unread {
        return Some(());
    }
    let cross = it.clamp(0, unit(i64::from(line_cross.raw()) - it.margin_sum(0)));
    if cross == it.cross_used {
        return Some(());
    }
    it.cross_known = OptU::some(cross);
    it.set_measured_constrained(false);
    measure_leaf_cross(1, false, it, tree, env, leaf_memos)
}

/// The baseline of a leaf whose border height `height` is too short for its content.
#[cold]
#[inline(never)]
pub(super) fn cut_leaf_baseline(
    tree: &dyn LayoutTree,
    it: &SimpleItem,
    height: U,
    cold: &mut ColdContext<'_>,
) -> Option<U> {
    let src = tree.leaf_source(it.node).flatten()?;
    if shows_overflow(src.as_ref(), tree, it.node) {
        cold.note_reach(it.node);
    }
    let mut baseline = it.baselines.first;
    if src.baseline_stays_in_box() {
        let content = (height - it.edges[1]).max(ZERO);
        baseline = baseline.min(Some(content + it.padding.top + it.border.top));
    }
    if tree.style(it.node).is_scroll_container() {
        baseline = baseline.min(Some(height));
    }
    baseline
}

/// Finds the baseline that items of each line share, and widens the lines to what reaches
/// above and below it. Returns by how much in all.
#[cold]
#[inline(never)]
pub(super) fn share_baselines(items: &mut [SimpleItem], lines: &mut [SimpleLine]) -> i64 {
    let mut widened = 0;
    for line in lines {
        line.baseline = None;
        let mut below_all = ZERO;
        for it in &mut items[line.start..line.end] {
            if it.align != AlignItems::Baseline {
                continue;
            }
            if it.auto_side(0) || it.auto_side(2) {
                it.align = AlignItems::FlexStart;
                continue;
            }
            it.sides |= 1;
            let [above, below] = it.around_baseline();
            below_all = line.baseline.map_or(below, |_| below_all.max(below));
            line.baseline = line.baseline.max(Some(above));
        }
        if let Some(above_all) = line.baseline {
            let cross = line.cross.max(above_all + below_all);
            widened += i64::from((cross - line.cross).raw());
            line.cross = cross;
        }
    }
    widened
}
