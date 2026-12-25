//! Simple `position: absolute` child placement and abs-only flex container fast path.
use super::patch::solve_child_container;
use super::support::{
    scroll_axes, simple_childless_box, simple_content_width, ALLOW_BLOCK, ALLOW_GRID,
};
use crate::alignment::{cross_packing, Packing};
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

#[inline]
pub(super) fn abs_child_is_simple(
    tree: &dyn LayoutTree,
    ch: NodeKey,
    cinfo: &NodeInfo<'_>,
    allowed: u8,
) -> bool {
    let cs = cinfo.style;
    let has_kids = !cinfo.children.is_empty();
    let is_grid = cs.display == Display::Grid;
    if (!matches!(cs.display, Display::Block | Display::Flex) && !(is_grid && has_kids))
        || !(cs.has_simple_absolute_sizing() || aligned_without_stretch(cs))
        || cinfo.has_text
        || cinfo.deps.nan_lengths != 0
    {
        return false;
    }
    if has_kids {
        let solver_ok = match cs.display {
            Display::Block => (allowed & ALLOW_BLOCK) != 0,
            Display::Grid => (allowed & ALLOW_GRID) != 0,
            _ => true,
        };
        if !solver_ok
            || cinfo.has_leaf
            || !cs.has_no_gutter()
            || is_grid && !non_scrolling_overflow(cs)
            || (cs.size[0] == LengthValue::Auto
                && (cs.inset[3] == LengthValue::Auto || cs.inset[1] == LengthValue::Auto)
                && !shrinks_to_max_content(cs))
        {
            return false;
        }
        true
    } else {
        simple_childless_box(tree, ch, cinfo, allowed)
    }
}

/// Lays out and places the absolute children `abs_child_is_simple` admitted.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn place_simple_abs_children(
    parent_node: NodeKey,
    parent_run: u64,
    parent: &BoxStyle,
    env: EnvRevision,
    parent_size: LayoutSize,
    [parent_padding, _]: [LayoutSides; 2],
    kids: &[NodeKey],
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    placed: &mut PlacedChildren<'_>,
    bounds: &mut ScrollContent,
) -> Option<()> {
    let tree = ctx.tree;
    let port = parent
        .is_scroll_container()
        .then(|| parent.scrollport(parent_size));
    let run = (Solver::Flex, (parent_run, false));
    let containing = AbsoluteParent::new((parent_node, parent), run, env, parent_size);
    let cb = containing.containing_block;
    let content = LayoutRect {
        x: cb.x + parent_padding.left,
        y: cb.y + parent_padding.top,
        width: cb.width - parent_padding.left - parent_padding.right,
        height: cb.height - parent_padding.top - parent_padding.bottom,
    };
    let prev = cold.prev;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || cs.position != Position::Absolute {
            continue;
        }
        let entry = static_entry(parent, ch, cs, content);
        // A run that records leaves the parent to the general solver, whose records of its
        // children let later edits stop at more of them.
        if cs.margin.contains(&LengthValue::Auto) && cold.recording_obs() {
            return None;
        }
        let mut abs = containing.resolve(cs, entry, tree.calc_table());
        let abs = abs.as_mut()?;
        let solver = cs.display.child_solver();
        let (id, child_run, child) = if cinfo.children.is_empty() {
            cold.solve_childless_absolute(ctx, (ch, &cinfo), abs)?
        } else {
            if abs.shrinks {
                // The shrink-to-fit width is the max-content width when that fits
                // (CSS Positioned Layout 3 §5.1); otherwise it reads min-content too.
                if !shrinks_to_max_content(cs) || holds_wrapping_column(tree, ctx.arena, ch) {
                    return None;
                }
                let given = (env, abs.space.percent_basis[0]);
                let mut w = simple_content_width(ch, given, true, ctx, cold, budget, depth)?;
                if w > abs.room[0] {
                    w = simple_content_width(ch, given, false, ctx, cold, budget, depth)?
                        .max(abs.room[0]);
                }
                abs.space.available[0] = Available::Definite(w);
            }
            let slot = prev.map(|pf| (pf, placed.len()));
            let reused = cold.reuse_child(ctx, slot, (ch, &cinfo), &abs.space);
            let (id, child_run) = match reused {
                Ok((id, _)) => (id, 0),
                Err(earlier) => {
                    let id = solve_child_container(
                        (ch, &cinfo),
                        cs.display,
                        &abs.space,
                        ctx,
                        cold,
                        earlier,
                        budget,
                        depth,
                    )?;
                    (id, cold.last_serial())
                }
            };
            (id, child_run, ctx.arena.read_child(id, cs)?)
        };
        let answer = (id, child_run, false);
        let item = cold.place_absolute(&containing, (ch, solver), abs, answer, child.size);
        placed.push_retained(item);
        if let Some(port) = port {
            bounds.include_reachable(child.overflow, item.offset, port, scroll_axes(parent));
        } else {
            bounds.include(child.overflow, item.offset);
        }
    }
    Some(())
}

/// Fast path for a simple `position != static` flex container with zero in-flow items
/// and only simple `position: absolute` empty/leaf/container children.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_abs_only_flex(
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    abs_count: usize,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<FragmentId> {
    let (s, kids) = (info.style, info.children);
    let c = Container::new(s, space, ctx.tree.calc_table()).ok()?;
    let w_inner = c.used_inner(0, ZERO);
    let h_inner = c.used_inner(1, ZERO);
    let size = LayoutSize {
        width: w_inner + c.metrics.edges[0],
        height: h_inner + c.metrics.edges[1],
    };
    let rec_obs = cold.recording_obs();
    let my_serial = if rec_obs { cold.alloc_serial() } else { 0 };
    let mut placed = PlacedChildren::with_hint(ctx.arena, abs_count);
    let mut bounds = ScrollContent::default();
    place_simple_abs_children(
        node,
        my_serial,
        s,
        space.env,
        size,
        [c.metrics.padding, c.metrics.border],
        kids,
        ctx,
        cold,
        budget,
        depth,
        &mut placed,
        &mut bounds,
    )?;
    budget.charge((abs_count as u32) * 3 + 3);
    #[cfg(debug_assertions)]
    {
        budget.layout_work.child_questions += abs_count as u32;
    }
    let (scroll, overflow) = bounds.finish_box(s, size, scroll_axes(s));
    let definite = c.definite[1] && (c.ratio_axis != Some(1) || c.definite[0]);
    let proof = if definite && c.inner[1] == Some(h_inner) {
        HeightProof::Definite
    } else {
        HeightProof::Measured
    };
    let frag = Fragment {
        node,
        size,
        overflow,
        scroll,
        proof,
        padding: c.metrics.padding,
        border: s.border,
        children: placed.finish(),
        ..Default::default()
    };
    let id = ctx.arena.insert_box(key, space, info, frag);
    if rec_obs {
        cold.set_last_serial(my_serial);
    }
    Some(id)
}

/// Whether a positioned box's automatic width is its max-content width whenever that
/// fits: a block or flex container with no maximum width, a zero or automatic minimum (a bound
/// changes the fit), no stretch keyword and no aspect ratio.
fn shrinks_to_max_content(cs: &BoxStyle) -> bool {
    matches!(cs.display, Display::Block | Display::Flex)
        && (cs.min_size[0] == LengthValue::Auto || cs.min_size[0].is_zero_px())
        && cs.max_size[0] == LengthValue::Auto
        && !cs.uses_stretch(0)
        && cs.aspect_ratio.is_none()
}

/// Whether only its self-alignment keeps a box from simple absolute sizing, and nothing
/// reads that alignment's size: it changes one only between opposing insets.
fn aligned_without_stretch(cs: &BoxStyle) -> bool {
    (cs.inset[0] == LengthValue::Auto || cs.inset[2] == LengthValue::Auto)
        && cs.grid_item == GridItemStyle::default()
        && cs.is_simple_absolute_but_for_alignment()
}

/// The static position of a box with both insets of an axis automatic: the sole item of
/// its flex container, aligned in the content box (CSS Flexbox 1 §4.1).
fn static_entry(parent: &BoxStyle, node: NodeKey, cs: &BoxStyle, content: LayoutRect) -> OutOfFlow {
    let a = usize::from(parent.flex_direction.is_column());
    let reversed = parent.flex_direction.is_reverse();
    let mut align = [StaticAlignment::Near; 2];
    align[a] =
        Packing::justify(parent.justify_content, reversed).static_alignment(reversed, reversed);
    let cross = match cs.alignment_in(parent) {
        AlignItems::Baseline => AlignItems::Start,
        AlignItems::LastBaseline => AlignItems::End,
        other => other,
    };
    align[1 - a] = cross_packing(cross, false).static_alignment(false, false);
    OutOfFlow {
        node,
        static_position: LayoutPoint {
            x: content.x,
            y: content.y,
        },
        static_rect: Some(StaticPositionRect {
            size: LayoutSize {
                width: content.width,
                height: content.height,
            },
            align,
        }),
        ..Default::default()
    }
}
