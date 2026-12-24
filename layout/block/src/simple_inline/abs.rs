//! Simple `position: absolute` child placement for the cold block fast path.
use super::{place_child, zero_gutter_overflow};
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

/// Places the absolute children of `node`, whose border box is `size`, in the slots of
/// `placed` from `abs_start`. Where both insets of an axis are automatic, the child stands
/// where the flow would have put it (CSS Positioned Layout 3 §3.5.1). `run` is the block's serial and whether it keeps the
/// observations of its previous run.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn place_simple_abs_children(
    (node, sp, s): (NodeKey, &ConstraintSpace, &BoxStyle),
    size: LayoutSize,
    kids: &[NodeKey],
    abs_start: usize,
    (static_left, static_tops): (LayoutUnit, &[LayoutUnit]),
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
    let tree = ctx.tree;
    let containing = AbsoluteParent::new((node, s), (Solver::Block, run), sp.env, size);
    let prev = cold.prev;
    let allow_leaf = cold.has_builtin_leaf();
    let mut abs_idx = 0usize;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || cs.position != Position::Absolute {
            continue;
        }
        if !cs.has_simple_absolute_sizing()
            || cinfo.has_text
            || cinfo.deps.nan_lengths != 0
            || !zero_gutter_overflow(cs)
            || crate::flow::requests_alignment(cs, s)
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
        let static_entry = OutOfFlow {
            node: ch,
            static_position: LayoutPoint {
                x: static_left,
                y: static_tops[abs_idx],
            },
            ..Default::default()
        };
        // A run that records leaves the parent to the general solver, whose records of its
        // children let later edits stop at more of them.
        if cs.margin.contains(&LengthValue::Auto) && cold.recording_obs() {
            return None;
        }
        let mut abs = containing.resolve(cs, static_entry, tree.calc_table());
        let abs = abs.as_mut()?;
        let slot = abs_start + abs_idx;
        abs_idx += 1;
        let (cid, child_run, in_slot, child) = if !cinfo.children.is_empty() {
            let is_grid = matches!(cs.display, Display::Grid | Display::GridLanes);
            if cinfo.has_leaf || (is_grid && !non_scrolling_overflow(cs)) {
                return None;
            }
            // An automatic width with an automatic inset shrinks to fit the content.
            if abs.shrinks {
                let question = QuestionKind::Intrinsic(abs.space.intrinsic_input(cinfo.epoch));
                let child = ctx.cold_child(ch);
                let answer = cold.try_answer(
                    cs.display.child_solver(),
                    &question,
                    &child,
                    None,
                    depth,
                    budget,
                )?;
                let Ok(FrameAnswer::Intrinsic(sizes)) = answer else {
                    return None;
                };
                abs.space.available[0] = Available::Definite(sizes.fit(abs.space.available[0]));
            }
            let prev_slot = prev.map(|pf| (pf, slot));
            let asked = (ch, &cinfo);
            let (cid, child_run, in_slot) =
                match cold.reuse_child(ctx, prev_slot, asked, &abs.space) {
                    Ok((cid, in_slot)) => (cid, 0, in_slot),
                    Err(earlier) => {
                        let (cid, run) =
                            cold.ask_child(ctx, asked, abs.space, earlier, depth, budget)?;
                        (cid, run, false)
                    }
                };
            (cid, child_run, in_slot, ctx.arena.read_child(cid, cs)?)
        } else {
            if abs.shrinks && sized_by_tracks(cs)[0]
                || tree.text_style(ch).properties.is_some()
                || cinfo.has_leaf
                    && (!allow_leaf
                        || cs.leaf_sizing.is_replaced()
                        || matches!(cs.leaf_sizing, LeafSizing::Block { .. }))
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
