//! Simple `position: absolute` child placement and abs-only flex container fast path.
use super::patch::solve_child_container;
use super::support::{
    all_zero_edges, insert_childless, prebuilt_info, resolve_border_axis, simple_childless_box,
    simple_max_content_width, SubtreeCheck, ALLOW_BLOCK, ALLOW_GRID,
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
    depth: u8,
    allowed: u8,
) -> SubtreeCheck {
    let cs = cinfo.style;
    let has_kids = !cinfo.children.is_empty();
    let is_grid = cs.display == Display::Grid;
    if (!matches!(cs.display, Display::Block | Display::Flex) && !(is_grid && has_kids))
        || !cs.has_simple_absolute_sizing()
        || cinfo.has_text
        || !(0..2).all(|axis| placed_without_room(cs, cinfo, axis))
        || cinfo.deps.nan_lengths != 0
    {
        return SubtreeCheck::No;
    }
    if has_kids {
        let solver_ok = match cs.display {
            Display::Block => (allowed & ALLOW_BLOCK) != 0,
            Display::Grid => (allowed & ALLOW_GRID) != 0,
            _ => true,
        };
        if !solver_ok
            || cinfo.has_leaf
            || !non_scrolling_overflow(cs)
            || (cs.size[0] == LengthValue::Auto
                && (cs.inset[3] == LengthValue::Auto || cs.inset[1] == LengthValue::Auto)
                && !shrinks_to_max_content(cs))
        {
            return SubtreeCheck::No;
        }
        if depth == 0 {
            SubtreeCheck::TooDeep
        } else {
            SubtreeCheck::Yes(1)
        }
    } else {
        simple_childless_box(tree, ch, cinfo, allowed)
    }
}

/// Resolves and places simple `position: absolute` empty/leaf/container children
/// relative to a containing block's padding box, matching `PositionedBox` and `leaf::answer`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn place_simple_abs_children(
    parent_node: NodeKey,
    parent_run: u64,
    parent: &BoxStyle,
    env: EnvRevision,
    parent_size: LayoutSize,
    [parent_padding, parent_border]: [LayoutSides; 2],
    kids: &[NodeKey],
    provisional: Option<EstimateRevision>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    placed: &mut PlacedChildren<'_>,
    bounds: &mut ScrollContent,
) -> Option<()> {
    let tree = ctx.tree;
    let calc = tree.calc_table();
    let scrolling = parent.is_scroll_container();
    let port = scrolling.then(|| parent.scrollport(parent_size));
    let cb = LayoutRect {
        x: parent_border.left,
        y: parent_border.top,
        width: parent_size.width - parent_border.left - parent_border.right,
        height: parent_size.height - parent_border.top - parent_border.bottom,
    };
    let basis = [Some(cb.width), Some(cb.height)];
    let inset_basis = [
        Some(cb.height),
        Some(cb.width),
        Some(cb.height),
        Some(cb.width),
    ];
    let prev = cold.prev;
    let abs_start = placed.len();
    let mut abs_idx = 0usize;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || cs.position != Position::Absolute {
            continue;
        }
        let child_slot = abs_start + abs_idx;
        abs_idx += 1;
        let insets = resolve_lengths(cs.inset, inset_basis, calc).ok()?;
        let margin = if all_zero_edges(&cs.margin) {
            [ZERO; 4]
        } else {
            resolve_signed_edges(&cs.margin, basis[0], calc).ok()?
        };
        let pad = if all_zero_edges(&cs.padding) {
            [ZERO; 4]
        } else {
            resolve_nonneg_edges(&cs.padding, basis[0], calc).ok()?
        };
        let border = cs.border;
        let edges = [
            pad[3] + pad[1] + border.left + border.right,
            pad[0] + pad[2] + border.top + border.bottom,
        ];
        let mut min = edges;
        let mut max = [None; 2];
        let mut size = [None; 2];
        for axis in 0..2 {
            if cs.min_size[axis] != LengthValue::Auto && !cs.min_size[axis].is_zero_px() {
                min[axis] = resolve_border_axis(
                    cs.min_size[axis],
                    basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?
                .unwrap_or(edges[axis]);
            }
            if cs.max_size[axis] != LengthValue::Auto {
                max[axis] = resolve_border_axis(
                    cs.max_size[axis],
                    basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?;
            }
            if cs.size[axis] != LengthValue::Auto {
                size[axis] = resolve_border_axis(
                    cs.size[axis],
                    basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?;
            }
        }
        let clamp = |axis: usize, v: U| v.min(max[axis].unwrap_or(U::MAX)).max(min[axis]);

        let at_static = |axis: usize, extent: U| {
            let content = LayoutRect {
                x: cb.x + parent_padding.left,
                y: cb.y + parent_padding.top,
                width: cb.width - parent_padding.left - parent_padding.right,
                height: cb.height - parent_padding.top - parent_padding.bottom,
            };
            static_offset(
                parent,
                ch,
                cs,
                content,
                cb,
                axis,
                extent,
                physical_sides(margin),
            )
        };
        let room = simple_positioned_room(cb, insets, margin);
        let [stretch_x, stretch_y] = [0, 1].map(|axis| {
            let [lo, hi] = [[3, 1], [0, 2]][axis];
            (cs.size[axis] == LengthValue::Auto && insets[lo].is_some() && insets[hi].is_some())
                .then(|| clamp(axis, room[axis]))
        });
        let mut child_space = ConstraintSpace {
            available: room.map(Available::Definite),
            fixed: [stretch_x, stretch_y].map(|size| size.map(|v| (v, Definite(true)))),
            percent_basis: basis,
            new_formatting_context: true,
            env,
            writing: Writing::default(),
            ..Default::default()
        };

        // Whether the width is the content's max-content width, which the parent then
        // depends on beyond the child's layout.
        let mut shrunk = false;
        if !cinfo.children.is_empty() {
            if size[0].is_none() && stretch_x.is_none() {
                // The shrink-to-fit width is the max-content width when that fits
                // (CSS Positioned Layout 3 §5.1); otherwise it reads min-content too.
                if !shrinks_to_max_content(cs) {
                    return None;
                }
                let max_w = simple_max_content_width(
                    tree,
                    ch,
                    env,
                    cold.leaf_memos,
                    cold.intrinsic_memos,
                    depth,
                )?;
                if max_w > room[0] {
                    return None;
                }
                child_space.available[0] = Available::Definite(max_w);
                shrunk = true;
            }
            let csolver = cs.display.child_solver();
            let reused = if cold.has_patched(ch) {
                None
            } else {
                prev.and_then(|pf| {
                    ctx.arena.reuse_child_if_matches(
                        pf,
                        child_slot,
                        ch,
                        cinfo.epoch,
                        &child_space,
                        cinfo.deps,
                        cinfo.hints,
                    )
                })
            }
            .or_else(|| {
                cold.lookup_cached(
                    ctx.arena,
                    ch,
                    csolver,
                    &child_space,
                    cinfo.deps,
                    cinfo.hints,
                    cinfo.epoch,
                )
            });
            let (cid, child_run) = if let Some(id) = reused {
                (id, None)
            } else {
                let child_prev = prev
                    .and_then(|pf| ctx.arena.prev_child_at(pf, child_slot, ch))
                    .map(|(id, _)| id);
                let id = solve_child_container(
                    ch,
                    cs.display,
                    &child_space,
                    provisional,
                    ctx,
                    cold,
                    child_prev,
                    budget,
                    depth,
                    false,
                )?;
                let crun = cold
                    .recording_obs()
                    .then(|| cold.last_serial())
                    .filter(|&v| v != 0);
                (id, crun)
            };
            let (sz, ov, _, _, oof_empty) = prebuilt_info(ctx.arena, cid, cs);
            if !oof_empty {
                ctx.arena.release(cid);
                return None;
            }
            let [w, h] = sz;
            let x = match (insets[3], insets[1]) {
                (Some(lo), _) => cb.x + lo + margin[3],
                (None, Some(hi)) => cb.x + cb.width - hi - w - margin[1],
                (None, None) => at_static(0, w),
            };
            let y = match (insets[0], insets[2]) {
                (Some(lo), _) => cb.y + lo + margin[0],
                (None, Some(hi)) => cb.y + cb.height - hi - h - margin[2],
                (None, None) => at_static(1, h),
            };
            let offset = LayoutPoint { x, y };
            if cold.recording_obs() {
                let sp_id = ctx.arena.with(cid, |f| f.key.0);
                cold.record_obs(ColdObs {
                    parent: parent_node,
                    parent_solver: Solver::Flex,
                    parent_run,
                    child: ch,
                    child_solver: csolver,
                    child_run,
                    fragment: cid,
                    space: sp_id,
                    ineligible: shrunk,
                    measure_unconstrained_block: false,
                    intrinsic_sizes: None,
                    max_content_only: false,
                });
            }
            let child_size = LayoutSize {
                width: w,
                height: h,
            };
            placed.push_retained(PlacedChild {
                offset,
                fragment: cid,
            });
            if let Some(port) = port {
                bounds.include_positioned(ov, offset, child_size, port, [false, false]);
            } else {
                bounds.include(ov, offset);
            }
            continue;
        }

        let is_leaf = cinfo.has_leaf;
        let (w, h, child_bl, cproof) = if is_leaf {
            let src = tree.leaf_source(ch).flatten()?;
            let min_c = [0, 1].map(|a| (min[a] - edges[a]).max(ZERO));
            let max_c = [0, 1].map(|a| max[a].map_or(U::MAX, |v| (v - edges[a]).max(ZERO)));
            let clamp_c = |a: usize, v: U| v.min(max_c[a]).max(min_c[a]);
            let known_w = size[0]
                .or(stretch_x)
                .map(|v| clamp_c(0, (v - edges[0]).max(ZERO)));
            let known_h = stretch_y
                .or(size[1])
                .map(|v| clamp_c(1, (v - edges[1]).max(ZERO)));

            let (w_c, h_c, bl) = if let Some(kw) = known_w {
                let (_, _, nat_h, bl) = measure_leaf_cached(
                    tree,
                    ch,
                    src.as_ref(),
                    env,
                    [Some(kw), known_h],
                    cold.leaf_memos,
                )?;
                let h_c = known_h.unwrap_or_else(|| clamp_c(1, nat_h));
                let bl = if known_h.is_none() && h_c != nat_h {
                    measure_leaf_cached(
                        tree,
                        ch,
                        src.as_ref(),
                        env,
                        [Some(kw), Some(h_c)],
                        cold.leaf_memos,
                    )?
                    .3
                } else {
                    bl
                };
                (kw, h_c, bl)
            } else {
                let (min_w, max_w, nat_h, bl) = measure_leaf_cached(
                    tree,
                    ch,
                    src.as_ref(),
                    env,
                    [None, known_h],
                    cold.leaf_memos,
                )?;
                let v_min = clamp_c(0, min_w) + edges[0];
                let v_max = clamp_c(0, max_w) + edges[0];
                child_space.available[0] = Available::Definite(v_max.min(room[0]).max(v_min));
                let w_c = clamp_c(0, max_w);
                let (h_c, bl) = if w_c != max_w {
                    let (_, _, h2, bl2) = measure_leaf_cached(
                        tree,
                        ch,
                        src.as_ref(),
                        env,
                        [Some(w_c), known_h],
                        cold.leaf_memos,
                    )?;
                    let h_c = known_h.unwrap_or_else(|| clamp_c(1, h2));
                    let bl = if known_h.is_none() && h_c != h2 {
                        measure_leaf_cached(
                            tree,
                            ch,
                            src.as_ref(),
                            env,
                            [Some(w_c), Some(h_c)],
                            cold.leaf_memos,
                        )?
                        .3
                    } else {
                        bl2
                    };
                    (h_c, bl)
                } else {
                    let h_c = known_h.unwrap_or_else(|| clamp_c(1, nat_h));
                    let bl = if known_h.is_none() && h_c != nat_h {
                        measure_leaf_cached(
                            tree,
                            ch,
                            src.as_ref(),
                            env,
                            [Some(w_c), Some(h_c)],
                            cold.leaf_memos,
                        )?
                        .3
                    } else {
                        bl
                    };
                    (h_c, bl)
                };
                (w_c, h_c, bl)
            };
            let bl_box = bl.map(|b| b + pad[0] + border.top);
            let proof = if known_h.is_some() {
                HeightProof::Definite
            } else {
                HeightProof::Measured
            };
            (w_c + edges[0], h_c + edges[1], bl_box, proof)
        } else {
            let w = size[0]
                .map(|v| clamp(0, v))
                .or(stretch_x)
                .unwrap_or_else(|| {
                    let shrunk = clamp(0, edges[0]);
                    child_space.available[0] = Available::Definite(shrunk);
                    shrunk
                });
            let h = stretch_y
                .or_else(|| size[1].map(|v| clamp(1, v)))
                .unwrap_or_else(|| clamp(1, edges[1]));
            let proof = if stretch_y.is_some() || size[1].is_some() {
                HeightProof::Definite
            } else {
                HeightProof::Measured
            };
            (w, h, None, proof)
        };

        let x = match (insets[3], insets[1]) {
            (Some(lo), _) => cb.x + lo + margin[3],
            (None, Some(hi)) => cb.x + cb.width - hi - w - margin[1],
            (None, None) => at_static(0, w),
        };
        let y = match (insets[0], insets[2]) {
            (Some(lo), _) => cb.y + lo + margin[0],
            (None, Some(hi)) => cb.y + cb.height - hi - h - margin[2],
            (None, None) => at_static(1, h),
        };
        let offset = LayoutPoint { x, y };
        let bls = Baselines {
            first: child_bl,
            last: child_bl,
        };
        let child_size = LayoutSize {
            width: w,
            height: h,
        };
        let cid = insert_childless(
            ctx.arena,
            &child_space,
            &cinfo,
            ch,
            child_size,
            [physical_sides(pad), border],
            bls,
            (!is_leaf && cs.display == Display::Block).then_some(ZERO),
            cproof,
        );
        if cold.recording_obs() {
            let sp_id = ctx.arena.with(cid, |f| f.key.0);
            let crun = cold.alloc_serial();
            cold.record_obs(ColdObs {
                parent: parent_node,
                parent_solver: Solver::Flex,
                parent_run,
                child: ch,
                child_solver: cs.display.child_solver(),
                child_run: Some(crun),
                fragment: cid,
                space: sp_id,
                ineligible: size[0].is_none() && stretch_x.is_none(),
                measure_unconstrained_block: false,
                intrinsic_sizes: None,
                max_content_only: false,
            });
        }
        placed.push_retained(PlacedChild {
            offset,
            fragment: cid,
        });
        let child_ov = LayoutRect {
            width: w,
            height: h,
            ..Default::default()
        };
        if let Some(port) = port {
            bounds.include_positioned(child_ov, offset, child_size, port, [false, false]);
        } else {
            bounds.include(child_ov, offset);
        }
    }
    Some(())
}

/// Fast path for a simple `position != static` flex container with zero in-flow items
/// and only simple `position: absolute` empty/leaf/container children.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_abs_only_flex(
    node: NodeKey,
    s: &BoxStyle,
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    provisional: Option<EstimateRevision>,
    kids: &[NodeKey],
    abs_count: usize,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<FragmentId> {
    let tree = ctx.tree;
    let c = Container::new(s, space, tree.calc_table()).ok()?;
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
        provisional,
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
    let scroll = bounds.finish(s, size, [false, false]);
    let overflow = scroll.as_deref().map_or_else(
        || bounds.border_overflow(size),
        |sc| sc.border_overflow(size),
    );
    let definite = c.definite[1] && (c.ratio_axis != Some(1) || c.definite[0]);
    let proof = if definite && c.inner[1] == Some(h_inner) {
        HeightProof::Definite
    } else {
        HeightProof::Measured
    };
    let frag = Fragment {
        node,
        key: key.unwrap_or_default(),
        size,
        overflow,
        scroll,
        proof,
        padding: c.metrics.padding,
        border: s.border,
        children: placed.finish(),
        provisional,
        ..Default::default()
    };
    let id = if key.is_some() {
        ctx.arena.insert(frag)
    } else {
        ctx.arena.insert_in_space(
            space,
            tree.deps(node),
            tree.hints(node),
            tree.epoch(node),
            frag,
        )
    };
    if rec_obs {
        cold.set_last_serial(my_serial);
    }
    Some(id)
}

/// Whether a positioned box's automatic width is its max-content width whenever that
/// fits: a flex container with no maximum width, a zero or automatic minimum (a bound
/// changes the fit), no stretch keyword and no aspect ratio.
fn shrinks_to_max_content(cs: &BoxStyle) -> bool {
    cs.display == Display::Flex
        && (cs.min_size[0] == LengthValue::Auto || cs.min_size[0].is_zero_px())
        && cs.max_size[0] == LengthValue::Auto
        && !cs.uses_stretch(0)
        && cs.aspect_ratio.is_none()
}

/// Whether a positioned box's size in `axis` cannot depend on the room its static position
/// leaves: an inset places it, or its size is definite, or it has no content.
fn placed_without_room(cs: &BoxStyle, cinfo: &NodeInfo<'_>, axis: usize) -> bool {
    let [lo, hi] = [[3, 1], [0, 2]][axis];
    cs.inset[lo] != LengthValue::Auto
        || cs.inset[hi] != LengthValue::Auto
        || cs.size[axis] != LengthValue::Auto
        || (cinfo.children.is_empty() && !cinfo.has_leaf)
}

/// The border-box offset of a positioned box with both insets of `axis` automatic: the
/// sole item of its flex container, aligned in the content box (CSS Flexbox 1 §4.1).
#[allow(clippy::too_many_arguments)]
fn static_offset(
    parent: &BoxStyle,
    node: NodeKey,
    cs: &BoxStyle,
    content: LayoutRect,
    padding_box: LayoutRect,
    axis: usize,
    extent: U,
    margins: LayoutSides,
) -> U {
    let a = usize::from(parent.flex_direction == FlexDirection::Column);
    let mut align = [StaticAlignment::Near; 2];
    align[a] = Packing::justify(parent.justify_content, false).static_alignment(false, false);
    let cross = match cs.alignment_in(parent) {
        AlignItems::Baseline => AlignItems::Start,
        AlignItems::LastBaseline => AlignItems::End,
        other => other,
    };
    align[1 - a] = cross_packing(cross, false).static_alignment(false, false);
    let entry = OutOfFlow {
        node,
        static_position: LayoutPoint {
            x: content.x,
            y: content.y,
        },
        static_writing: Writing::default(),
        static_rect: Some(StaticPositionRect {
            size: LayoutSize {
                width: content.width,
                height: content.height,
            },
            align,
        }),
        containing_block: None,
    };
    let containing = PositioningContainer {
        padding_box,
        writing: Writing::default(),
    };
    entry.static_offset(axis, extent, margins, containing)
}
