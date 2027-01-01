//! Whether a box reads the size it is given, so that a size that becomes definite changes its layout.
use super::support::*;
use super::*;

/// Whether making `node`'s cross axis `axis` definite can be observed by its own gap or by any
/// unshielded descendant percentage/calc length on `axis`. With `same_height`, `node` was laid
/// out at its automatic height, no maximum held it below its content, and it keeps that height.
/// Resizes and edits keep the answer, as they ask again. A first layout does not: that costs more
/// than most searches.
pub(super) fn reads_incoming_percent(
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
    node: NodeKey,
    axis: usize,
    same_height: bool,
) -> bool {
    let tree = ctx.tree;
    let info = tree.node_info(node);
    if !info_may_read_basis(&info, axis) {
        return false;
    }
    let search = || reads_percent_inside(tree, ctx.arena, (node, &info), axis, same_height);
    if axis == 0 || !(cold.resizes() || cold.edits()) {
        return search();
    }
    let slot = READS_HEIGHT[usize::from(same_height)];
    ctx.arena.known(tree, node, slot, search)
}

/// Whether an item laid out at its content's main size, which it keeps, lays out differently
/// once that size is definite.
pub(super) fn reads_main(
    it: &SimpleItem,
    a: usize,
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
) -> bool {
    it.reads_definite_main()
        && (a == 0 || reads_incoming_percent(ctx, cold, it.node, 1, !it.max[1].is_some()))
}
