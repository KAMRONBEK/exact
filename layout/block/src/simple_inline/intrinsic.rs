//! Synchronous cold `QuestionKind::Intrinsic` fast path for plain horizontal blocks.
use super::super::geometry::*;
use super::MAX_BLOCK_INLINE_DEPTH;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

/// Like the other solvers' answers, one not over `enough` may hold more than the exact
/// min-content width.
#[inline(never)]
pub(super) fn try_answer_cold_block_intrinsic(
    node: NodeKey,
    inp: &IntrinsicInput,
    enough: LayoutUnit,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<MinMaxSizes> {
    if depth >= MAX_BLOCK_INLINE_DEPTH {
        return None;
    }
    if budget.remaining < (u32::from(depth) + 1) * 8 {
        cold.mark_transient_decline();
        return None;
    }
    let sp = inp.constraint_space();
    if sp.writing != Writing::default()
        || sp.orthogonal_flow
        || sp.fragmentainer.is_some()
        || sp.incoming_break.is_some()
        || sp.exclusions.is_some()
    {
        return None;
    }
    let tree = ctx.tree;
    let info = tree.node_info(node);
    let s = info.style;
    if s.display != Display::Block
        || s.writing != Writing::default()
        || s.block.is_some()
        || s.uses_ratio()
        || s.uses_intrinsic_keyword(0)
        || info.has_text
        || info.has_leaf
        || info.deps.nan_lengths != 0
        || info.deps.viewport != 0
        || tree.text_style(node).properties.is_some()
    {
        return None;
    }
    let calc = tree.calc_table();
    let metrics = Metrics::new(s, &sp, calc).ok()?;
    let kids = info.children;
    let needed = (kids.len() as u32).saturating_mul(2).saturating_add(2);
    if budget.remaining < needed {
        cold.mark_transient_decline();
        return None;
    }
    let basis = [
        metrics.inner(0),
        metrics
            .child_block_basis(&sp)
            .or_else(|| metrics.cell_height(s, calc)),
    ];
    let avail = [
        basis[0].map_or(sp.available[0], Available::Definite),
        basis[1].map_or(Available::MaxContent, Available::Definite),
    ];
    let child_max_sp = ConstraintSpace {
        available: [Available::MaxContent; 2],
        percent_basis: basis,
        writing: Writing::default(),
        env: sp.env,
        ..Default::default()
    };
    let child_ask_sp = ConstraintSpace {
        available: avail,
        percent_basis: basis,
        writing: Writing::default(),
        env: sp.env,
        ..Default::default()
    };
    let allow_leaf = cold.has_builtin_leaf();
    let mut intrinsics = MinMaxSizes::default();
    let mut visited = 0u32;

    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        // A box that is not made has no position either.
        if cs.display == Display::Contents {
            return None;
        }
        if cs.display == Display::None || positioned(cs) {
            continue;
        }
        if cs.block.is_some()
            || is_inline(cs)
            || cs.float != FloatSide::None
            || cs.writing != Writing::default()
            || cs.part == Some(BoxPart::RenderedLegend)
            || cs.display == Display::Table
            || cs.uses_intrinsic_keyword(0)
            || cs.leaf_sizing.is_replaced()
            || cinfo.has_text
            || cinfo.deps.nan_lengths != 0
            || cinfo.deps.viewport != 0
        {
            return None;
        }
        let m = sides(cs.margin, metrics.inner(0), calc).ok()?;
        let margins = m.left + m.right;
        let enough = enough - metrics.edges[0] - margins;
        let cm = Metrics::new(cs, &child_max_sp, calc).ok()?;
        let contribution = if cinfo.children.is_empty() {
            if cinfo.has_leaf {
                if !allow_leaf
                    || cs.uses_ratio()
                    || matches!(cs.leaf_sizing, LeafSizing::Block { .. })
                    || tree.text_style(ch).properties.is_some()
                {
                    return None;
                }
                if let Some(w) = cm.size[0].filter(|_| !cm.grows[0]) {
                    MinMaxSizes::fixed(w)
                } else {
                    let src = tree.leaf_source(ch).flatten()?;
                    let (src, memos) = (src.as_ref(), &mut *cold.leaf_memos);
                    let (min_w, max_w) = if enough >= Z && src.natural_block_is_final() {
                        let widest = cm.inline_contribution(MinMaxSizes::fixed(LayoutUnit::MAX));
                        let enough = if widest.min_content <= enough {
                            LayoutUnit::MAX
                        } else {
                            enough - cm.edges[0]
                        };
                        measure_leaf_over(tree, ch, src, sp.env, enough, memos)?
                    } else {
                        let measured =
                            measure_leaf_cached(tree, ch, src, sp.env, [None, None], memos)?;
                        (measured.0, measured.1)
                    };
                    cm.inline_contribution(MinMaxSizes {
                        min_content: if inp.max_content_only { Z } else { min_w },
                        max_content: max_w,
                    })
                }
            } else {
                if !matches!(
                    cs.display,
                    Display::Block | Display::Flex | Display::Grid | Display::GridLanes
                ) || sized_by_tracks(cs)[0]
                    || cs.uses_ratio()
                    || cs.block.is_some()
                    || tree.text_style(ch).properties.is_some()
                {
                    return None;
                }
                cm.inline_contribution(MinMaxSizes::default())
            }
        } else {
            if cinfo.has_leaf {
                return None;
            }
            let child_inp = IntrinsicInput {
                percent_basis: child_ask_sp
                    .normalize_for(cinfo.deps, cinfo.hints)
                    .percent_basis,
                max_content_only: inp.max_content_only,
                ..child_ask_sp.intrinsic_input(cinfo.epoch)
            };
            let v = match cs.display {
                Display::Block => try_answer_cold_block_intrinsic(
                    ch,
                    &child_inp,
                    enough,
                    ctx,
                    cold,
                    budget,
                    depth + 1,
                )?,
                Display::Flex | Display::Grid | Display::GridLanes => cold.try_widths(
                    cs.display,
                    child_inp,
                    enough,
                    &ctx.cold_child(ch),
                    depth,
                    budget,
                )?,
                _ => return None,
            };
            cm.inline_contribution(MinMaxSizes {
                min_content: v.min_content - cm.edges[0],
                max_content: v.max_content - cm.edges[0],
            })
        };
        intrinsics.min_content = intrinsics
            .min_content
            .max(contribution.min_content + margins);
        intrinsics.max_content = intrinsics
            .max_content
            .max(contribution.max_content + margins);
        visited += 1;
    }

    budget.charge(visited.saturating_mul(2).saturating_add(2));
    #[cfg(debug_assertions)]
    {
        budget.layout_work.child_questions += visited;
    }
    metrics
        .inline_contribution_for(s, &sp, calc, intrinsics)
        .ok()
}
