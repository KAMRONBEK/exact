//! Synchronous stack-local fast-path for simple flex containers whose subtrees are
//! empty boxes, `natural_block_is_final()` measured leaves, or nested simple containers.
mod abs;
mod entry;
mod patch;
mod support;
use crate::alignment::{cross_offset, share_prefix, Packing};
use crate::distribution::{factor, PhaseShares};
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use abs::{place_simple_abs_children, solve_abs_only_flex};
pub(crate) use entry::try_answer_simple_flex;
use exact_layout::*;
use patch::{
    flex_prev_keep_serial, record_flex_child_obs, resolve_flex_child_container, try_patch_prev_flex,
};
use support::{
    all_zero_edges, block_has_only_abs_children, child_layout_space, cold_grid_max_content,
    fill_deferred_minimums, fill_minimum, held_max_content_width, insert_childless, leaf_widths,
    measure_leaf_cross, prebuilt_info, ratio_transfer, reads_incoming_percent, resolve_border_axis,
    resolve_line_flex, root_container_is_simple, simple_max_content_width, validate_flex_children,
    ContainerMetrics, OptU, PrebuiltGuard, SimpleItem, SimpleLine, SmallLines, ALLOW_BLOCK,
    ALLOW_GRID, ALLOW_LEAF, MAX_INLINE_DEPTH, MAX_INLINE_ITEMS, MAX_VEC_INLINE_ITEMS,
};

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn solve_simple_flex(
    node: NodeKey,
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    provisional: Option<EstimateRevision>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    validated: bool,
) -> Option<FragmentId> {
    let tree = ctx.tree;
    let info = tree.node_info(node);
    let s = info.style;
    if !root_container_is_simple(tree, node, s)
        || space.block_measurement_target().is_some()
        || space.fragmentainer.is_some()
        || space.exclusions.is_some()
    {
        return None;
    }
    let kids = info.children;
    if kids.len() > MAX_VEC_INLINE_ITEMS {
        return None;
    }
    if let Some(pf) = cold.prev {
        if kids.len() >= 16 && s.aspect_ratio.is_none() {
            if let Some(id) = try_patch_prev_flex(
                node,
                s,
                space,
                key,
                &info,
                kids,
                pf,
                provisional,
                ctx,
                cold,
                budget,
                depth,
            ) {
                return Some(id);
            }
        }
    }
    let needed = (kids.len() as u32).saturating_mul(3).saturating_add(4);
    if budget.remaining < needed {
        cold.mark_transient_decline();
        return None;
    }
    let a = usize::from(s.flex_direction == FlexDirection::Column);
    let b = 1 - a;

    let allowed = if validated {
        0
    } else {
        (u8::from(cold.has_builtin(Solver::Block)) * ALLOW_BLOCK)
            | (u8::from(cold.has_builtin(Solver::Grid)) * ALLOW_GRID)
            | (u8::from(cold.has_builtin_leaf()) * ALLOW_LEAF)
    };
    let (mut sole_flex, visible_kids, abs_count, has_container, any_explicit_flex_basis) =
        validate_flex_children(
            tree, ctx.arena, node, s, a, kids, cold.prev, depth, allowed, validated,
        )?;
    // A container with no in-flow item is sized by its own style alone. Validation has
    // refused an absolute child whose containing block is not this box.
    if visible_kids == 0 {
        let obs_mark = cold.obs_mark();
        let res = solve_abs_only_flex(
            node,
            s,
            space,
            key,
            provisional,
            kids,
            abs_count,
            ctx,
            cold,
            budget,
            depth,
        );
        if res.is_none() {
            cold.truncate_obs(obs_mark);
        }
        return res;
    }
    if s.aspect_ratio.is_some() {
        return None;
    }

    let calc = tree.calc_table();
    let c_pad = if all_zero_edges(&s.padding) {
        [ZERO; 4]
    } else {
        resolve_nonneg_edges(&s.padding, space.padding_basis(), calc).ok()?
    };
    let c_border = s.border;
    let c_edges = [
        c_pad[3] + c_pad[1] + c_border.left + c_border.right,
        c_pad[0] + c_pad[2] + c_border.top + c_border.bottom,
    ];
    let mut c_min = c_edges;
    let mut c_max = [None; 2];
    let mut c_size = [None; 2];
    for axis in 0..2 {
        if !space.ignore_own_bounds[axis] {
            if s.min_size[axis] != LengthValue::Auto && !s.min_size[axis].is_zero_px() {
                c_min[axis] = resolve_border_axis(
                    s.min_size[axis],
                    space.percent_basis[axis],
                    s.box_sizing,
                    c_edges[axis],
                    calc,
                )?
                .unwrap_or(c_edges[axis]);
            }
            if s.max_size[axis] != LengthValue::Auto {
                c_max[axis] = resolve_border_axis(
                    s.max_size[axis],
                    space.percent_basis[axis],
                    s.box_sizing,
                    c_edges[axis],
                    calc,
                )?;
            }
        }
        if s.size[axis] != LengthValue::Auto {
            c_size[axis] = resolve_border_axis(
                s.size[axis],
                space.percent_basis[axis],
                s.box_sizing,
                c_edges[axis],
                calc,
            )?;
        }
    }
    let c_clamp = |axis: usize, v: U| v.min(c_max[axis].unwrap_or(U::MAX)).max(c_min[axis]);
    let mut c_definite = [false; 2];
    let mut c_inner = [0, 1].map(|axis| {
        let specified = c_size[axis].filter(|_| !space.ignore_own_size[axis]);
        let used = space.fixed[axis]
            .map(|p| p.0)
            .or_else(|| specified.map(|n| c_clamp(axis, n)))?;
        c_definite[axis] = space.fixed[axis].is_none_or(|p| p.1 .0);
        Some((used - c_edges[axis]).max(ZERO))
    });
    let mut fit_offer = None;
    if c_inner[0].is_none() {
        if let Available::Definite(offer) = space.available[0] {
            if space.ignore_own_size[0] {
                fit_offer = Some(offer);
            } else {
                c_inner[0] = Some(c_clamp(0, offer) - c_edges[0]);
                c_definite[0] = true;
            }
        }
    }
    if s.flex_wrap == FlexWrap::Wrap && a == 1 && (c_inner[1].is_none() || !c_definite[0]) {
        return None;
    }
    let col_max_content = a == 1
        && c_inner[0].is_none()
        && (space.available[0] == Available::MaxContent || fit_offer.is_some());
    if a == 0 && c_inner[0].is_none() {
        let deps = info.deps;
        if (space.available[0] != Available::MaxContent && fit_offer.is_none())
            || deps.percentage[0] != 0
            || deps.calc[0] != 0
            || s.gap[0].reads_basis(calc)
            || any_explicit_flex_basis
        {
            return None;
        }
    }
    if a == 1 && !c_definite[0] {
        if !col_max_content {
            return None;
        }
        let deps = info.deps;
        if deps.percentage[0] != 0 || deps.calc[0] != 0 || s.gap[0].reads_basis(calc) {
            return None;
        }
    }
    let c_gap = if s.gap[0].is_zero_px() && s.gap[1].is_zero_px() {
        [ZERO; 2]
    } else {
        resolve_lengths(
            s.gap,
            [0, 1].map(|i| c_inner[i].filter(|_| c_definite[i])),
            calc,
        )
        .ok()?
        .map(|v| v.unwrap_or(ZERO).max(ZERO))
    };
    let item_basis = [c_inner[0], c_inner[1].filter(|_| c_definite[1])];
    if !(c_inner[a].is_some() && c_definite[a] && s.flex_wrap == FlexWrap::Nowrap) {
        sole_flex = None;
    }

    let metrics = ContainerMetrics {
        a,
        b,
        c_pad,
        c_border,
        c_edges,
        c_min,
        c_max,
        c_inner,
        c_definite,
        fit_offer,
        col_max_content,
        c_gap,
        item_basis,
        sole_flex,
        abs_count,
    };
    let obs_mark = cold.obs_mark();
    macro_rules! run_buf {
        ($n:expr) => {
            solve_simple_flex_buf::<$n>(
                node,
                &info,
                space,
                key,
                provisional,
                ctx,
                cold,
                budget,
                depth,
                &metrics,
            )
        };
    }
    let res = match visible_kids {
        1..=2 => run_buf!(2),
        3..=4 => run_buf!(4),
        5..=8 => run_buf!(8),
        9..=MAX_INLINE_ITEMS => run_buf!(MAX_INLINE_ITEMS),
        17..=32 if depth >= 20 => run_buf!(32),
        33..=64 if depth >= 28 => run_buf!(64),
        _ => {
            let mut items = vec![SimpleItem::EMPTY; visible_kids];
            let mut ids = if has_container {
                vec![None; visible_kids]
            } else {
                Vec::new()
            };
            solve_simple_flex_items(
                node,
                &info,
                space,
                key,
                provisional,
                ctx,
                cold,
                budget,
                depth,
                &metrics,
                &mut items,
                &mut ids,
            )
        }
    };
    if res.is_none() {
        cold.truncate_obs(obs_mark);
    }
    res
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn solve_simple_flex_buf<const N: usize>(
    node: NodeKey,
    info: &NodeInfo<'_>,
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    provisional: Option<EstimateRevision>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    m: &ContainerMetrics,
) -> Option<FragmentId> {
    let mut items = [SimpleItem::EMPTY; N];
    let mut ids = [None; N];
    solve_simple_flex_items(
        node,
        info,
        space,
        key,
        provisional,
        ctx,
        cold,
        budget,
        depth,
        m,
        &mut items,
        &mut ids,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn solve_simple_flex_items(
    node: NodeKey,
    info: &NodeInfo<'_>,
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    provisional: Option<EstimateRevision>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    m: &ContainerMetrics,
    items: &mut [SimpleItem],
    ids: &mut [Option<FragmentId>],
) -> Option<FragmentId> {
    let tree = ctx.tree;
    let s = info.style;
    let kids = info.children;
    let calc = tree.calc_table();
    let (a, b) = (m.a, m.b);
    let (c_pad, c_border, c_edges) = (m.c_pad, m.c_border, m.c_edges);
    let (c_max, c_inner, c_definite) = (m.c_max, m.c_inner, m.c_definite);
    let (fit_offer, col_max_content, c_gap) = (m.fit_offer, m.col_max_content, m.c_gap);
    let (item_basis, sole_flex) = (m.item_basis, m.sole_flex);
    let single_line = s.flex_wrap == FlexWrap::Nowrap;
    let wrap_limit = c_inner[a];
    let prev = cold.prev;

    let mut guard = PrebuiltGuard::new(ctx.arena, ids);
    let mut lines = SmallLines::new_one();
    // How far unmeasured automatic minimums could raise the hypothetical sizes.
    let mut bound_excess = 0i64;
    let mut n = 0usize;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || cs.position == Position::Absolute {
            continue;
        }
        if cs.flex_outset.is_some() {
            return None;
        }
        let item_align = cs.alignment_in(s);
        let cdeps = cinfo.deps;
        let has_kids = !cinfo.children.is_empty();
        let leaf_src = if !has_kids && cinfo.has_leaf {
            tree.leaf_source(ch).flatten()
        } else {
            None
        };
        let pad = if all_zero_edges(&cs.padding) {
            [ZERO; 4]
        } else {
            resolve_nonneg_edges(&cs.padding, item_basis[0], calc).ok()?
        };
        let (margin, auto_margin) = if all_zero_edges(&cs.margin) {
            ([ZERO; 4], 0u8)
        } else {
            let mv = resolve_lengths(cs.margin, [item_basis[0]; 4], calc).ok()?;
            let mut am = 0u8;
            let mut m = [ZERO; 4];
            for side in 0..4 {
                if cs.margin[side] == LengthValue::Auto {
                    am |= 1 << side;
                } else {
                    m[side] = mv[side].unwrap_or(ZERO);
                }
            }
            (m, am)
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
                    item_basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?
                .unwrap_or(edges[axis]);
            }
            if cs.size[axis] != LengthValue::Auto {
                size[axis] = resolve_border_axis(
                    cs.size[axis],
                    item_basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?;
            }
            if cs.max_size[axis] != LengthValue::Auto {
                max[axis] = resolve_border_axis(
                    cs.max_size[axis],
                    item_basis[axis],
                    cs.box_sizing,
                    edges[axis],
                    calc,
                )?;
            }
        }
        let cross_auto = if b == 0 {
            (auto_margin & ((1 << 3) | (1 << 1))) != 0
        } else {
            (auto_margin & ((1 << 0) | (1 << 2))) != 0
        };
        let stretch = matches!(item_align, AlignItems::Stretch | AlignItems::Normal)
            && cs.size[b] == LengthValue::Auto
            && !cross_auto;
        let pref_ratio = if !has_kids && leaf_src.is_none() && cs.aspect_ratio.is_some() {
            AspectRatio::preferred(cs.aspect_ratio).ok()?
        } else {
            None
        };
        if pref_ratio.is_some() && a == 1 && !c_definite[0] && size[0].is_none() {
            return None;
        }
        let it = &mut items[n];
        it.node = ch;
        it.padding = physical_sides(pad);
        it.border = border;
        it.edges = edges;
        it.margin = margin;
        it.min = min;
        it.max = [OptU::from_opt(max[0]), OptU::from_opt(max[1])];
        it.size = [OptU::from_opt(size[0]), OptU::from_opt(size[1])];
        it.align = item_align;
        it.child_display = if cs.display == Display::Inline {
            Display::Block
        } else {
            cs.display
        };
        it.flags = 0;
        it.obs_flags = 0;
        it.obs_serial = 0;
        it.auto_margin = auto_margin;
        it.set_stretch(stretch);
        it.set_is_leaf(leaf_src.is_some());
        it.set_is_container(has_kids);
        it.set_has_ratio(pref_ratio.is_some());
        it.set_has_rel_inset(
            cs.position == Position::Relative && cs.inset != [LengthValue::Auto; 4],
        );
        it.grow = cs.flex_grow;
        it.shrink = cs.flex_shrink;

        let explicit = if cs.flex_basis == LengthValue::Auto {
            None
        } else {
            resolve_length(cs.flex_basis, item_basis[a], calc)
                .ok()?
                .map(|v| match cs.box_sizing {
                    BoxSizing::ContentBox => v.max(ZERO),
                    BoxSizing::BorderBox => (v.max(ZERO) - edges[a]).max(ZERO),
                })
        };
        let specified = size[a].map(|v| v - edges[a]);
        let offer = c_inner[b].map(|v| unit(i64::from(v.raw()) - it.margin_sum(b)));
        let cross_known = size[b]
            .or_else(|| offer.filter(|_| stretch && single_line && c_definite[b]))
            .map(|v| it.clamp(b, v));
        // A column item that is not stretched fits its content: its max-content width,
        // read without a layout, when that fits the column.
        let cross_known = match (cross_known, offer) {
            (None, Some(offer)) if b == 0 && has_kids && !stretch && single_line => {
                held_max_content_width(
                    tree,
                    it,
                    space.env,
                    cold.leaf_memos,
                    cold.intrinsic_memos,
                    depth,
                )
                .filter(|&w| w <= offer)
            }
            (known, _) => known,
        };
        // A wrapped column fits an auto-width item before stretching the line.
        if a == 1 && !single_line && cross_known.is_none() {
            return None;
        }
        it.cross_known = OptU::from_opt(cross_known);
        let mut opt_base = explicit.or_else(|| {
            (cs.flex_basis == LengthValue::Auto)
                .then_some(specified)
                .flatten()
        });
        if opt_base.is_none() {
            if let (Some(r), Some(tc)) = (pref_ratio, cross_known) {
                opt_base = Some((ratio_transfer(r, cs, edges, a, tc) - edges[a]).max(ZERO));
            }
        }
        it.set_basis_definite(opt_base.is_some());
        let automatic_min = cs.automatic_content_minimum(a);
        let mut bound = None;
        let mut min_content_main = if automatic_min {
            ZERO
        } else {
            min[a] - edges[a]
        };
        if let Some(r) = pref_ratio {
            if opt_base.is_none()
                && cross_known.is_none()
                && (min[b] > edges[b] || max[b].is_some())
            {
                return None;
            }
            if automatic_min {
                let mut sugg = edges[a].max(ratio_transfer(r, cs, edges, a, min[b]));
                let cross_max_caps = a != 0 || cross_known.is_none();
                if let Some(mx) = max[b].filter(|_| cross_max_caps) {
                    sugg = sugg.min(ratio_transfer(r, cs, edges, a, mx.max(min[b])));
                }
                if let Some(tc) = cross_known {
                    sugg = sugg.max(ratio_transfer(r, cs, edges, a, tc));
                }
                sugg = sugg
                    .min(size[a].unwrap_or(U::MAX))
                    .min(max[a].unwrap_or(U::MAX));
                min_content_main = (sugg - edges[a]).max(ZERO);
            }
        }
        it.set_needs_auto_min(
            automatic_min && (has_kids || (leaf_src.is_some() && opt_base.is_some())),
        );

        // Sole flexible item skips intrinsic/base measurement altogether.
        let is_sole_flex = sole_flex == Some(ch)
            && opt_base.is_none()
            && !automatic_min
            && pref_ratio.is_none()
            && cs.flex_grow >= 1.
            && cs.flex_shrink >= 1.;

        let base = if let Some(base) = opt_base {
            if automatic_min
                && (has_kids || leaf_src.is_some())
                && !size[a].is_some_and(|sz| base >= (sz - edges[a]).max(ZERO))
            {
                (min_content_main, bound) = patch::auto_min_for_opt_base(
                    a,
                    base,
                    ch,
                    edges,
                    size,
                    max,
                    cross_known,
                    leaf_src.as_deref().map(|v| &**v),
                    tree,
                    space.env,
                    cold.leaf_memos,
                    depth,
                )?;
            }
            base
        } else if is_sole_flex {
            min_content_main
        } else if has_kids {
            it.set_obs_content_main(true);
            if a == 0
                && cs.display == Display::Block
                && block_has_only_abs_children(tree, cinfo.children)
            {
                // An abs-only Block child has zero in-flow content width.
                it.set_needs_auto_min(false);
                ZERO
            } else if a == 0 && cs.flex_grow > 0. && !automatic_min {
                let max_w = if cs.display == Display::Flex {
                    simple_max_content_width(
                        tree,
                        ch,
                        space.env,
                        cold.leaf_memos,
                        cold.intrinsic_memos,
                        depth,
                    )?
                } else if cs.display == Display::Grid && !cold.recording_obs() {
                    cold_grid_max_content(
                        ctx,
                        ch,
                        cinfo.epoch,
                        space.env,
                        item_basis,
                        provisional,
                        cs.min_size[0] != LengthValue::Auto || cs.max_size[0] != LengthValue::Auto,
                        cold,
                        budget,
                    )?
                } else {
                    return None;
                };
                (max_w - edges[0]).max(ZERO)
            } else if let Some(max_w) = (a == 0
                && !automatic_min
                && cs.flex_shrink > 0.
                && cs.display == Display::Flex
                && c_inner[0].is_some())
            .then(|| {
                simple_max_content_width(
                    tree,
                    ch,
                    space.env,
                    cold.leaf_memos,
                    cold.intrinsic_memos,
                    depth,
                )
            })
            .flatten()
            .filter(|w| {
                i64::from(w.raw()) + it.margin_sum(0) > i64::from(c_inner[0].unwrap().raw())
            }) {
                (max_w - edges[0]).max(ZERO)
            } else {
                // A column item's content height is its flex base size; growing, or held at
                // a minimum, it is laid out again at its target in pass 3.
                let px_min = matches!(cs.min_size[a], LengthValue::Px(_));
                if (a == 0 && cs.flex_grow > 0.)
                    || (a == 1 && !single_line)
                    || cs.size[a] != LengthValue::Auto
                    || !(cs.min_size[a] == LengthValue::Auto
                        || cs.min_size[a].is_zero_px()
                        || px_min)
                    || (a == 1 && cs.max_size[a] != LengthValue::Auto)
                {
                    return None;
                }
                // A row item with bounds, or whose subtree reads percentages of its width,
                // is laid out once at its hypothetical width: its max-content width, read
                // without a layout, held to its bounds.
                let measured = if a == 0
                    && (max[0].is_some() || px_min || cdeps.percentage[0] != 0)
                    && cdeps.calc[0] == 0
                {
                    Some(if cs.display == Display::Grid && !cold.recording_obs() {
                        cold_grid_max_content(
                            ctx,
                            ch,
                            cinfo.epoch,
                            space.env,
                            item_basis,
                            provisional,
                            false,
                            cold,
                            budget,
                        )?
                    } else {
                        simple_max_content_width(
                            tree,
                            ch,
                            space.env,
                            cold.leaf_memos,
                            cold.intrinsic_memos,
                            depth,
                        )?
                    })
                } else {
                    None
                };
                if c_definite[a]
                    && (cdeps.percentage[a] != 0 || cdeps.calc[a] != 0)
                    && measured.is_none()
                    && (a == 0 || reads_incoming_percent(tree, ch, 1, 8))
                {
                    return None;
                }
                if stretch
                    && !(single_line && c_definite[b])
                    && (((cdeps.percentage[b] != 0 || cdeps.calc[b] != 0)
                        && (b == 0 || reads_incoming_percent(tree, ch, 1, 8)))
                        || (a == 0
                            && cs.display == Display::Block
                            && !natural_height_item(tree, ctx.arena, ch, cs)))
                {
                    return None;
                }
                let mut probe_space = ConstraintSpace {
                    writing: Writing::default(),
                    env: space.env,
                    new_formatting_context: true,
                    percent_basis: item_basis,
                    ..Default::default()
                };
                if let Some(cb) = cross_known {
                    probe_space.fixed[b] = Some((cb, Definite(true)));
                    probe_space.available[b] = Available::Definite(cb);
                } else if let Some(v) = offer {
                    // A non-stretched column item needs its fitted width before layout.
                    if b == 0 && !stretch {
                        return None;
                    }
                    probe_space.ignore_own_size[b] = b == 0;
                    probe_space.available[b] = Available::Definite(v);
                }
                if let Some(content) = measured {
                    // The measure holds pixel bounds already: reaching the maximum counts as
                    // held. An item held at its minimum needs no flex base size: a shrinking
                    // line freezes it there (CSS Flexbox 1 §9.7 steps 2 and 4).
                    let width = max[0].map_or(content, |m| content.min(m));
                    it.set_base_clamped(max[0].is_some_and(|m| content >= m));
                    probe_space.fixed[0] = Some((width, Definite(true)));
                    probe_space.available[0] = Available::Definite(width);
                }
                let child_id = resolve_flex_child_container(
                    it,
                    n,
                    &probe_space,
                    provisional,
                    prev,
                    ctx,
                    cold,
                    budget,
                    depth,
                )?;
                let (sz, ov, bl, pr, oof_empty) = prebuilt_info(ctx.arena, child_id, cs);
                if !oof_empty || (a == 1 && pr == HeightProof::Unproved) {
                    ctx.arena.release(child_id);
                    return None;
                }
                guard.set(n, child_id);
                it.prebuilt_size = sz;
                it.prebuilt_overflow = ov;
                it.baselines = bl;
                it.prebuilt_proof = pr;
                if a == 1 && automatic_min && pref_ratio.is_none() && !cold.recording_obs() {
                    let sugg = sz[1]
                        .min(size[1].unwrap_or(U::MAX))
                        .min(max[1].unwrap_or(U::MAX));
                    min_content_main = (sugg - edges[1]).max(ZERO);
                    it.set_needs_auto_min(false);
                }
                (sz[a] - edges[a]).max(ZERO)
            }
        } else if let Some(src) = leaf_src {
            it.set_obs_content_main(true);
            if a == 0 {
                let known_b = cross_known.map(|v| (v - edges[1]).max(ZERO));
                // A line that does not shrink reads no minimum; a shrinking one fills
                // it before resolving (`fill_deferred_minimums`).
                let defer = pref_ratio.is_none() && !cs.leaf_sizing.is_replaced();
                let (min_w, max_w, nat_h, bl) = leaf_widths(
                    it,
                    tree,
                    src.as_ref(),
                    space.env,
                    known_b,
                    defer,
                    cold.leaf_memos,
                )?;
                it.set_measured_unconstrained(true);
                it.nat_min_w = min_w;
                it.nat_w = max_w;
                it.nat_h = nat_h;
                it.baselines.first = bl;
                it.nat_block_cap = OptU::from_opt(known_b);
                if automatic_min {
                    let sugg = (min_w + edges[0])
                        .min(size[0].unwrap_or(U::MAX))
                        .min(max[0].unwrap_or(U::MAX));
                    min_content_main = (sugg - edges[0]).max(ZERO);
                }
                it.nat_w
            } else if let Some(known_w_border) = cross_known {
                let known_w = (known_w_border - edges[0]).max(ZERO);
                let (_, _, nat_h, bl) = measure_leaf_cached(
                    tree,
                    ch,
                    src.as_ref(),
                    space.env,
                    [Some(known_w), None],
                    cold.leaf_memos,
                )?;
                it.set_measured_constrained(true);
                it.nat_w = known_w;
                it.nat_h = nat_h;
                it.baselines.first = bl;
                it.nat_block_cap = OptU::NONE;
                if automatic_min {
                    let sugg = (it.nat_h + edges[1])
                        .min(size[1].unwrap_or(U::MAX))
                        .min(max[1].unwrap_or(U::MAX));
                    min_content_main = (sugg - edges[1]).max(ZERO);
                }
                it.nat_h
            } else if col_max_content || c_inner[0].is_some() {
                let defer = pref_ratio.is_none() && !cs.leaf_sizing.is_replaced();
                let (mut min_w, max_w, nat_h, bl) = leaf_widths(
                    it,
                    tree,
                    src.as_ref(),
                    space.env,
                    None,
                    defer,
                    cold.leaf_memos,
                )?;
                if let Some(col_inner_w) = c_inner[0] {
                    let offer_border = unit(i64::from(col_inner_w.raw()) - it.margin_sum(0));
                    // The fit-content width reads min-content only when max-content overflows.
                    if it.min_deferred() && offer_border < max_w + edges[0] {
                        min_w = fill_minimum(it, tree, space.env, cold.leaf_memos)?;
                    }
                    let fit_border =
                        it.clamp(0, offer_border.min(max_w + edges[0]).max(min_w + edges[0]));
                    let fit_w = (fit_border - edges[0]).max(ZERO);
                    it.cross_known = OptU::some(fit_border);
                    it.set_measured_unconstrained(true);
                    it.nat_min_w = min_w;
                    it.nat_w = max_w;
                    let (height, baseline) = if fit_w >= max_w {
                        (nat_h, bl)
                    } else {
                        let (_, _, height, baseline) = measure_leaf_cached(
                            tree,
                            ch,
                            src.as_ref(),
                            space.env,
                            [Some(fit_w), None],
                            cold.leaf_memos,
                        )?;
                        (height, baseline)
                    };
                    it.set_measured_constrained(true);
                    it.nat_h = height;
                    it.baselines.first = baseline;
                    it.nat_block_cap = OptU::NONE;
                } else {
                    it.set_measured_unconstrained(true);
                    it.nat_w = max_w;
                    it.nat_h = nat_h;
                    it.baselines.first = bl;
                    it.nat_block_cap = OptU::NONE;
                }
                if automatic_min {
                    let sugg = (it.nat_h + edges[1])
                        .min(size[1].unwrap_or(U::MAX))
                        .min(max[1].unwrap_or(U::MAX));
                    min_content_main = (sugg - edges[1]).max(ZERO);
                }
                it.nat_h
            } else {
                return None;
            }
        } else {
            ZERO
        };

        let max_content_main = max[a].unwrap_or(U::MAX) - edges[a];
        let hyp = base.min(max_content_main).max(min_content_main);
        if let Some(bound) = bound {
            // An unmeasured minimum is settled only by a single line that grows the item
            // past its bound.
            if !single_line || factor(cs.flex_grow) == 0. {
                return None;
            }
            bound_excess += i64::from((bound - hyp).raw());
        }
        it.min_bound = OptU::from_opt(bound);
        it.base = base;
        it.min_content_main = min_content_main;
        it.hypothetical = hyp;
        it.target = hyp;

        let item_extras = it.margin_sum(a) + i64::from(edges[a].raw());
        let item_outer = item_extras + i64::from(hyp.raw());
        if !single_line {
            let cur = lines.last_mut();
            if cur.end > cur.start
                && wrap_limit.is_some_and(|lim| {
                    cur.hyp_sum + i64::from(c_gap[a].raw()) + item_outer > i64::from(lim.raw())
                })
            {
                lines.push(SimpleLine {
                    start: n,
                    end: n,
                    ..Default::default()
                });
            }
        }
        let cur = lines.last_mut();
        let gap = if cur.start == cur.end {
            0
        } else {
            i64::from(c_gap[a].raw())
        };
        cur.end += 1;
        cur.extras += item_extras + gap;
        cur.hyp_sum += gap + item_outer;
        let g = factor(cs.flex_grow);
        if g > 0. {
            if max[a].is_some() || hyp != base {
                cur.grow_clamped = true;
            }
            cur.grow_total += g;
        }
        it.through = cur.grow_total;
        if cs.flex_shrink > 0. {
            cur.any_shrink = true;
        }
        let [m_before, m_after] = if a == 0 { [3, 1] } else { [0, 2] };
        cur.auto_main_margins +=
            usize::from(it.auto_side(m_before)) + usize::from(it.auto_side(m_after));
        n += 1;
    }

    let first_hyp = lines.as_slice()[0].hyp_sum;
    if a == 0 && (fit_offer.is_some() || (!single_line && c_inner[0].is_none())) {
        let nat_border_w = LayoutSum::from_raw(first_hyp).saturate_to_unit() + c_edges[0];
        if fit_offer.is_some_and(|offer| nat_border_w > offer)
            || c_max[0].is_some_and(|mx| nat_border_w > mx)
        {
            return None;
        }
    }
    let used_main = c_inner[a].unwrap_or_else(|| {
        m.clamp(
            a,
            LayoutSum::from_raw(first_hyp).saturate_to_unit() + c_edges[a],
        ) - c_edges[a]
    });

    // Pass 2: Resolve flexible lengths per line.
    for line in lines.as_mut_slice().iter_mut() {
        let capacity = i64::from(used_main.raw()) - line.extras;
        let base_sum = line.hyp_sum - line.extras;
        let free = capacity - base_sum;
        // The line grows (CSS Flexbox 1 §9.7 step 1) whatever the unmeasured minimums are.
        if bound_excess > 0 && (c_inner[a].is_none() || free - bound_excess <= 0) {
            return None;
        }
        if free < 0 && line.any_shrink {
            let items = &mut items[line.start..line.end];
            if items.iter().any(|it| it.base_clamped() && it.shrink > 0.) {
                return None;
            }
            fill_deferred_minimums(items, tree, space.env, cold.leaf_memos)?;
            if a == 0 {
                support::fill_container_minimums(
                    items,
                    tree,
                    space.env,
                    cold.leaf_memos,
                    cold.intrinsic_memos,
                    depth,
                )?;
            }
        }
        if free > 0 && line.grow_total > 0. {
            if !line.grow_clamped && line.grow_total >= 1. {
                let mut shares = PhaseShares::new(free);
                for it in items[line.start..line.end].iter_mut().rev() {
                    let share = shares.next(factor(it.grow), it.through);
                    let raw = i64::from(it.hypothetical.raw()) + share;
                    it.target = U::from_raw(raw.clamp(0, i32::MAX.into()) as i32);
                    if it.min_bound.get().is_some_and(|bound| it.target < bound) {
                        return None;
                    }
                }
            } else {
                resolve_line_flex(&mut items[line.start..line.end], capacity, true, a)?;
            }
        } else if free < 0 && line.any_shrink {
            resolve_line_flex(&mut items[line.start..line.end], capacity, false, a)?;
        }
    }

    // Pass 3: Measure cross sizes per line (and build nested containers that weren't prebuilt).
    let mut cross_sum = 0i64;
    for (li, line) in lines.as_mut_slice().iter_mut().enumerate() {
        let mut line_cross = ZERO;
        let mut main_used = 0i64;
        for idx in line.start..line.end {
            let it = &mut items[idx];
            main_used += i64::from(it.target.raw());
            let main_border = it.target + it.edges[a];
            if it.is_container() {
                let reuse = guard.ids[idx].is_some() && it.prebuilt_size[a] == main_border;
                if reuse {
                    it.cross_used = it.prebuilt_size[b];
                } else {
                    // In a column sized at max-content, an item takes its max-content
                    // width; a stretched one is laid out again at the line's (pass 3b).
                    let interim = if b == 0 && !it.cross_known.is_some() {
                        if !col_max_content {
                            return None;
                        }
                        Some(if guard.ids[idx].is_some() {
                            it.prebuilt_size[0]
                        } else {
                            held_max_content_width(
                                tree,
                                it,
                                space.env,
                                cold.leaf_memos,
                                cold.intrinsic_memos,
                                depth,
                            )?
                        })
                    } else {
                        None
                    };
                    let child_space = child_layout_space(space.env, m, it, true, interim);
                    let child_id = resolve_flex_child_container(
                        it,
                        idx,
                        &child_space,
                        provisional,
                        prev,
                        ctx,
                        cold,
                        budget,
                        depth,
                    )?;
                    let (sz, ov, bl, pr, oof_empty) =
                        prebuilt_info(ctx.arena, child_id, tree.style(it.node));
                    if !oof_empty {
                        ctx.arena.release(child_id);
                        return None;
                    }
                    guard.set(idx, child_id);
                    it.prebuilt_size = sz;
                    it.prebuilt_overflow = ov;
                    it.baselines = bl;
                    it.prebuilt_proof = pr;
                    it.cross_used = sz[b];
                }
            } else if !it.is_leaf() {
                let cross = if let Some(ck) = it.cross_known.get() {
                    ck
                } else if it.has_ratio() {
                    if a == 1 {
                        return None;
                    }
                    let cs = tree.style(it.node);
                    let r = AspectRatio::preferred(cs.aspect_ratio).ok()??;
                    it.clamp(1, ratio_transfer(r, cs, it.edges, 1, main_border))
                } else {
                    it.clamp(b, it.edges[b])
                };
                it.cross_used = cross;
            } else {
                measure_leaf_cross(a, col_max_content, it, tree, space.env, cold.leaf_memos)?;
            }
            let outer_cross = unit(i64::from(it.cross_used.raw()) + it.margin_sum(b));
            line_cross = line_cross.max(outer_cross);
        }
        line.cross = line_cross;
        line.main_used = main_used;
        cross_sum += i64::from(line_cross.raw());
        if li > 0 {
            cross_sum += i64::from(c_gap[b].raw());
        }
    }

    let natural_cross = LayoutSum::from_raw(cross_sum).saturate_to_unit();
    if a == 1 {
        if let Some(offer) = fit_offer {
            let nat_border_w = natural_cross + c_edges[0];
            if nat_border_w > offer || c_max[0].is_some_and(|mx| nat_border_w > mx) {
                return None;
            }
        }
    }

    let used_cross =
        c_inner[b].unwrap_or_else(|| m.clamp(b, natural_cross + c_edges[b]) - c_edges[b]);
    let inner = if a == 0 {
        [used_main, used_cross]
    } else {
        [used_cross, used_main]
    };

    // Pack lines along the cross axis (matching `Flex::Layout::pack`).
    let num_lines = lines.as_slice().len();
    let free_lines = i64::from(used_cross.raw()) - cross_sum;
    let stretch_lines = matches!(
        s.align_content,
        AlignContent::Stretch | AlignContent::Normal
    ) && free_lines > 0;
    let line_packing = Packing::lines(s.align_content, false);
    let mut cross_cursor = 0i64;
    for (li, line) in lines.as_mut_slice().iter_mut().enumerate() {
        line.offset = cross_cursor;
        if single_line {
            line.cross = used_cross;
        } else if stretch_lines {
            let share = |i| share_prefix(free_lines, i, num_lines, false);
            line.cross = line.cross + unit(share(li + 1) - share(li));
        } else {
            line.offset += line_packing.before(li, num_lines, free_lines);
        }
        cross_cursor += i64::from(line.cross.raw()) + i64::from(c_gap[b].raw());
    }

    // Re-layout any stretched container whose cross size changed.
    for line in lines.as_slice().iter() {
        let final_line_cross = line.cross;
        for idx in line.start..line.end {
            let it = &mut items[idx];
            if !it.is_container() || !it.stretch() {
                continue;
            }
            let final_cross = it.clamp(
                b,
                unit(i64::from(final_line_cross.raw()) - it.margin_sum(b)),
            );
            let became_definite = if !it.cross_known.is_some() {
                let cdeps = tree.deps(it.node);
                (cdeps.percentage[b] != 0 || cdeps.calc[b] != 0)
                    && reads_incoming_percent(tree, it.node, b, 8)
            } else {
                false
            };
            if final_cross == it.prebuilt_size[b] && !became_definite {
                continue;
            }
            let child_space = child_layout_space(space.env, m, it, true, Some(final_cross));
            let child_id = resolve_flex_child_container(
                it,
                idx,
                &child_space,
                provisional,
                prev,
                ctx,
                cold,
                budget,
                depth,
            )?;
            let (sz, ov, bl, pr, oof_empty) =
                prebuilt_info(ctx.arena, child_id, tree.style(it.node));
            if !oof_empty {
                ctx.arena.release(child_id);
                return None;
            }
            guard.set(idx, child_id);
            it.prebuilt_size = sz;
            it.prebuilt_overflow = ov;
            it.baselines = bl;
            it.prebuilt_proof = pr;
        }
    }

    // Pass 4: Place children per line and assemble parent fragment.
    let packing = Packing::justify(s.justify_content, false);
    let origin = [c_pad[3] + c_border.left, c_pad[0] + c_border.top];
    let size = LayoutSize {
        width: inner[0] + c_edges[0],
        height: inner[1] + c_edges[1],
    };
    let scrolling = s.is_scroll_container();
    let scroll_port = scrolling.then(|| s.scrollport(size));
    let prev_keep_serial =
        flex_prev_keep_serial(node, space, &info, n + m.abs_count, provisional, ctx, cold);
    let my_serial = if cold.recording_obs() {
        prev_keep_serial.unwrap_or_else(|| cold.alloc_serial())
    } else {
        0
    };
    let mut placed = PlacedChildren::with_hint(ctx.arena, n + m.abs_count);
    let mut bounds = ScrollContent::default();
    let mut baselines = Baselines::default();
    let mut proved = true;
    let mut can_bookmark = cold.recording_obs() && patch::can_bookmark_flex_column(s, m, inner[1]);
    let [m_before, m_after] = if a == 0 { [3, 1] } else { [0, 2] };
    let [c_before, c_after] = if b == 0 { [3, 1] } else { [0, 2] };

    for (li, line) in lines.as_slice().iter().enumerate() {
        let final_line_cross = line.cross;
        let line_len = line.end - line.start;
        let free_main = i64::from(used_main.raw()) - line.extras - line.main_used;
        let distribute_auto = line.auto_main_margins > 0 && free_main > 0;
        let mut main_cursor = 0i64;
        let mut auto_idx = 0usize;
        for idx in line.start..line.end {
            let it = &mut items[idx];
            let final_cross = if it.stretch() {
                it.clamp(
                    b,
                    unit(i64::from(final_line_cross.raw()) - it.margin_sum(b)),
                )
            } else {
                it.cross_used
            };
            let main_border = it.target + it.edges[a];
            let [w, h] = if a == 0 {
                [main_border, final_cross]
            } else {
                [final_cross, main_border]
            };

            main_cursor += i64::from(it.margin[m_before].raw());
            auto_idx += usize::from(it.auto_side(m_before));
            let main_off = if distribute_auto {
                share_prefix(free_main, auto_idx, line.auto_main_margins, false)
            } else {
                packing.before(idx - line.start, line_len, free_main)
            };
            let main_pos = main_cursor + main_off;
            auto_idx += usize::from(it.auto_side(m_after));
            main_cursor += i64::from(main_border.raw())
                + i64::from(it.margin[m_after].raw())
                + i64::from(c_gap[a].raw());

            let free_cross =
                i64::from(final_line_cross.raw()) - i64::from(final_cross.raw()) - it.margin_sum(b);
            let auto_cb = it.auto_side(c_before);
            let auto_ca = it.auto_side(c_after);
            let delta_cross = if auto_cb || auto_ca {
                if auto_cb {
                    free_cross.max(0) / (1 + i64::from(auto_ca))
                } else {
                    0
                }
            } else {
                cross_offset(it.align, false, free_cross)
            };
            let cross_pos = line.offset + i64::from(it.margin[c_before].raw()) + delta_cross;
            let [px, py] = if a == 0 {
                [main_pos, cross_pos]
            } else {
                [cross_pos, main_pos]
            };
            let flow_offset = LayoutPoint {
                x: origin[0] + unit(px),
                y: origin[1] + unit(py),
            };
            let offset = if it.has_rel_inset() {
                let cs_rel = tree.style(it.node);
                let shift = relative_offset(
                    cs_rel.inset,
                    [Some(inner[0]), c_definite[1].then_some(inner[1])],
                    Writing::default(),
                    calc,
                )
                .ok()?;
                LayoutPoint {
                    x: flow_offset.x + shift.x,
                    y: flow_offset.y + shift.y,
                }
            } else {
                flow_offset
            };

            let (child_id, child_overflow, child_bl, child_proof) = if it.is_container() {
                let cid = guard.take(idx).unwrap();
                (cid, it.prebuilt_overflow, it.baselines, it.prebuilt_proof)
            } else {
                let child_baseline =
                    if it.is_leaf() && a == 0 && it.stretch() && final_cross != it.cross_used {
                        let content_h = (h - it.edges[1]).max(ZERO);
                        it.baselines.first.map(|bl| {
                            let top_inset = it.padding.top + it.border.top;
                            (bl - top_inset).min(content_h) + top_inset
                        })
                    } else {
                        it.baselines.first
                    };
                let cinfo = tree.node_info(it.node);
                let child_space = support::leaf_layout_space(
                    ctx,
                    space,
                    m,
                    single_line,
                    it,
                    cinfo.style,
                    final_cross,
                );
                let ratio_definite_h = a == 0
                    && it.has_ratio()
                    && !it.is_leaf()
                    && (c_definite[0] || it.basis_definite());
                let cproof = if child_space.fixed[1].is_some_and(|(_, d)| d.0)
                    || it.size[1].is_some()
                    || ratio_definite_h
                {
                    HeightProof::Definite
                } else {
                    HeightProof::Measured
                };
                let cov = LayoutRect {
                    width: w,
                    height: h,
                    ..Default::default()
                };
                let bls = Baselines {
                    first: child_baseline,
                    last: child_baseline,
                };
                let reused = if cold.has_patched(it.node) {
                    None
                } else {
                    prev.and_then(|pf| {
                        ctx.arena.reuse_child_if_matches(
                            pf,
                            idx,
                            it.node,
                            cinfo.epoch,
                            &child_space,
                            cinfo.deps,
                            cinfo.hints,
                        )
                    })
                };
                let cid = if let Some(id) = reused {
                    it.set_obs_reused_prev(true);
                    it.obs_serial = 0;
                    id
                } else {
                    it.set_obs_reused_prev(false);
                    it.obs_serial = if cold.recording_obs() {
                        cold.alloc_serial()
                    } else {
                        0
                    };
                    let size = LayoutSize {
                        width: w,
                        height: h,
                    };
                    let bfc_block_offset =
                        (!it.is_leaf() && it.child_display == Display::Block).then_some(ZERO);
                    insert_childless(
                        ctx.arena,
                        &child_space,
                        &cinfo,
                        it.node,
                        size,
                        [it.padding, it.border],
                        bls,
                        bfc_block_offset,
                        cproof,
                    )
                };
                (cid, cov, bls, cproof)
            };
            if cold.recording_obs() {
                record_flex_child_obs(
                    node,
                    my_serial,
                    prev_keep_serial,
                    a,
                    b,
                    single_line,
                    c_inner,
                    c_definite,
                    it,
                    child_id,
                    ctx,
                    cold,
                );
            }
            proved &= child_proof != HeightProof::Unproved;
            if can_bookmark {
                can_bookmark = patch::flex_item_bookmark_ok(
                    s,
                    tree.style(it.node),
                    child_overflow,
                    offset,
                    h,
                    c_pad[3] + c_border.left,
                    inner[0],
                    child_proof,
                );
            }
            placed.push_retained(PlacedChild {
                offset,
                fragment: child_id,
            });
            if let Some(port) = scroll_port {
                bounds.include_in_flow(child_overflow, offset, port, [false, false]);
                bounds.include_flow(
                    flow_offset,
                    LayoutSize {
                        width: w,
                        height: h,
                    },
                    physical_sides(it.margin),
                    physical_sides(c_pad),
                    [false, false],
                );
            } else {
                bounds.include(child_overflow, offset);
            }
            if li == 0 && idx == line.start {
                baselines.first = Some(flow_offset.y + child_bl.first.unwrap_or(h));
            }
            if li == num_lines - 1 && idx + 1 == line.end {
                baselines.last = Some(flow_offset.y + child_bl.last.unwrap_or(h));
            }
        }
    }

    if m.abs_count > 0 {
        place_simple_abs_children(
            node,
            my_serial,
            s,
            space.env,
            size,
            [physical_sides(c_pad), c_border],
            kids,
            provisional,
            ctx,
            cold,
            budget,
            depth,
            &mut placed,
            &mut bounds,
        )?;
    }
    let total_children = n + m.abs_count;
    budget.charge((total_children as u32).saturating_mul(3).saturating_add(3));
    #[cfg(debug_assertions)]
    {
        budget.layout_work.flex_items += n as u32;
        budget.layout_work.child_questions += total_children as u32;
    }

    let scroll = bounds.finish(s, size, [false, false]);
    let overflow = scroll.as_deref().map_or_else(
        || bounds.border_overflow(size),
        |sc| sc.border_overflow(size),
    );
    let proof = if c_definite[1] && c_inner[1] == Some(inner[1]) {
        HeightProof::Definite
    } else if proved {
        HeightProof::Measured
    } else {
        HeightProof::Unproved
    };
    let frag = Fragment {
        node,
        key: key.unwrap_or_default(),
        size,
        overflow,
        scroll,
        proof,
        padding: physical_sides(c_pad),
        border: c_border,
        baselines,
        children: placed.finish(),
        provisional,
        ..Default::default()
    };
    let id = if key.is_some() {
        ctx.arena.insert(frag)
    } else {
        ctx.arena
            .insert_in_space(space, info.deps, info.hints, info.epoch, frag)
    };
    if cold.recording_obs() {
        cold.set_last_serial(my_serial);
        if can_bookmark && proved && total_children == kids.len() {
            cold.record_bookmark(node, id, my_serial);
        }
    }
    Some(id)
}
