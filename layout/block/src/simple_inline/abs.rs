//! Simple `position: absolute` child placement for the cold block fast path.
use super::{place_child, zero_gutter_overflow};
use crate::geometry::plain_align;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

/// Whether an absolute child has an alignment for the general solver. The block that contains the
/// child reads one only in an axis without insets. Another block tells its container of any.
pub(super) fn is_aligned(s: &BoxStyle, contained: bool) -> bool {
    [(0, [3, 1]), (1, [0, 2])].into_iter().any(|(axis, sides)| {
        (!contained || sides.map(|side| s.inset[side].is_auto()) == [true; 2])
            && !plain_align(abspos_self_alignment(s, axis))
    })
}

/// Places `absolute`, the boxes that `node` contains, whose border box is `size`, in the slots
/// of `placed` from `abs_start`. Where both insets of an axis are automatic, the child stands
/// where the flow would have put it (CSS Positioned Layout 3 §3.5.1). `run` is the block's serial
/// and whether it keeps the observations of its previous run.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn place_simple_abs_children(
    (node, sp, s): (NodeKey, &ConstraintSpace, &BoxStyle),
    size: LayoutSize,
    absolute: Vec<OutOfFlow>,
    abs_start: usize,
    run: (u64, bool),
    patching_list: bool,
    placed: &mut ChildList,
    content: &mut ScrollContent,
    scroll_port: Option<LayoutRect>,
    ctx: &StepContext<'_>,
    depth: u8,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<()> {
    if !OUT_OF_FLOW {
        return None;
    }
    let tree = ctx.tree;
    let containing = AbsoluteParent::new((node, s), (Solver::Block, run), sp.env, size);
    let prev = cold.prev;
    let allow_leaf = cold.has_builtin_leaf();

    for (slot, static_entry) in (abs_start..).zip(absolute) {
        let ch = static_entry.node;
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if !cs.has_simple_absolute_sizing()
            || cinfo.has_text
            || cinfo.deps.nan_lengths != 0
            || !zero_gutter_overflow(cs)
            || (cinfo.children.is_empty() && childless_needs_tracks(cs))
            || !matches!(
                cs.display,
                Display::Block
                    | Display::Flex
                    | Display::Grid
                    | Display::GridLanes
                    | Display::Inline
            )
        {
            return None;
        }
        let mut abs = containing.resolve(cs, static_entry, tree.calc_table());
        let abs = abs.as_mut()?;
        let (cid, child_run, in_slot, child) = if !cinfo.children.is_empty() {
            let lanes = cs.display == Display::GridLanes;
            if cinfo.has_leaf || lanes && !non_scrolling_overflow(cs) {
                return None;
            }
            // An automatic width with an automatic inset shrinks to fit the content.
            if abs.shrinks {
                cold.shrink_absolute(ctx, (ch, &cinfo), abs, depth, budget)?;
            }
            let prev_slot = prev.map(|pf| (pf, slot));
            let asked = (ch, &cinfo);
            let (cid, child_run, in_slot) = match cold
                .reuse_child(ctx, prev_slot, asked, &abs.space)
            {
                Ok((cid, in_slot)) => (cid, 0, in_slot),
                Err(earlier) => {
                    let solved = cold.ask_child(ctx, asked, &abs.space, earlier, depth, budget);
                    let (cid, run) = cold.or_general(asked, &abs.space, solved, depth, budget)?;
                    (cid, run, false)
                }
            };
            (cid, child_run, in_slot, ctx.arena.read_child(cid, cs)?)
        } else {
            if abs.shrinks && sized_by_tracks(cs)[0]
                || tree.text_style(ch).properties.is_some()
                || cinfo.has_leaf
                    && (!allow_leaf || matches!(cs.leaf_sizing, LeafSizing::Block { .. }))
            {
                return None;
            }
            let (cid, child_run, child) = cold.solve_childless_absolute(ctx, (ch, &cinfo), abs)?;
            (cid, child_run, false, child)
        };

        let solver = cs.display.child_solver();
        let answer = (cid, child_run, in_slot);
        let item = cold.place_absolute(&containing, (ch, solver), abs, answer, child.size);
        if let Some(port) = scroll_port {
            content.include_reachable(child.overflow, item.offset, port, [false; 2]);
        } else {
            content.include(child.overflow, item.offset);
        }
        place_child(ctx.arena, placed, patching_list, slot, item);
    }
    Some(())
}
