//! Synchronous cold `QuestionKind::Intrinsic` fast path for plain horizontal blocks.
use super::super::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_layout::*;

/// Whether the ratio of a box gives it a width from a height. Who asks for its width adds what the
/// edges above and below give.
#[cold]
#[inline(never)]
fn takes_width_by_ratio(s: &BoxStyle, inp: &IntrinsicInput) -> bool {
    [s.size[1], s.min_size[1], s.max_size[1]] != [LengthValue::Auto; 3]
        || inp.definite_block.is_some()
}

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
    if depth >= cold.depth() {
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
    let bounded = s.has_intrinsic_bounds(0) && !inp.ignore_inline_bounds;
    if s.display != Display::Block
        || s.writing != Writing::default()
        || s.block.is_some()
        || s.uses_ratio() && takes_width_by_ratio(s, inp)
        || bounded && inp.max_content_only && s.enough_for_bounds() != LayoutUnit::MAX
        || s.size[0].is_intrinsic_keyword() && !s.fits_content()
        || info.has_text
        || info.has_leaf
        || info.deps.nan_lengths != 0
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
    let enough = if bounded {
        s.enough_for_bounds()
    } else {
        enough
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
            || cs.has_intrinsic_bounds(0) && cinfo.children.is_empty()
            || cs.size[0].is_intrinsic_keyword()
                && (cinfo.children.is_empty() || !cs.fits_content())
            || cold.declines_text(&cinfo)
            || cinfo.deps.nan_lengths != 0
        {
            return None;
        }
        let m = sides(cs.margin, metrics.inner(0), calc).ok()?;
        let margins = m.left + m.right;
        let enough = enough - metrics.edges[0] - margins;
        let cm = Metrics::new(cs, &child_max_sp, calc).ok()?;
        let contribution = if cinfo.children.is_empty() && !cinfo.has_text {
            if cinfo.has_leaf {
                let image =
                    cs.leaf_sizing.is_replaced() && !cs.has_given_sizes() && !cs.has_odd_ratio();
                if !allow_leaf
                    || cs.uses_ratio() && !image
                    || image && cs.size[0].is_auto()
                    || matches!(cs.leaf_sizing, LeafSizing::Block { .. })
                    || tree.text_style(ch).properties.is_some()
                {
                    return None;
                }
                // A percentage as its width or its maximum lets an image shrink to its minimum while
                // the width around it is not known (CSS Sizing 3 §5.2.2).
                let shrinks = image && child_max_sp.percent_basis[0].is_none();
                let shrinks = shrinks
                    && [cs.size[0], cs.max_size[0]]
                        .iter()
                        .any(|v| v.reads_basis(calc));
                if let Some(w) = cm.size[0].filter(|_| !cm.grows[0] && !shrinks) {
                    MinMaxSizes::fixed(w)
                } else if image {
                    let widest = match cs.size[0] {
                        LengthValue::Px(_) => cm.size[0]?,
                        _ => {
                            // Only a box with a ratio is known to have no height here: a row does not
                            // say how high it stretches one.
                            if cs.size[1].is_percentage() && !s.uses_ratio() {
                                return None;
                            }
                            let src = tree.leaf_source(ch).flatten()?;
                            natural_image_width(cs, src.as_ref(), calc)? + cm.edges[0]
                        }
                    };
                    // The edges across it give it no least width by the ratio, as they do a box.
                    let limits = child_max_sp.border_limits(cs, 0, cm.edges[0], calc);
                    let [least, most] = limits.ok()?;
                    MinMaxSizes {
                        min_content: least,
                        max_content: widest.min(most).max(least),
                    }
                } else {
                    let src = tree.leaf_source(ch).flatten()?;
                    let (src, memos) = (src.as_ref(), &mut *cold.leaf_memos);
                    // A text no wider than the widest minimum before it does not decide.
                    let enough = match intrinsics.min_content {
                        Z => enough,
                        widest => enough.max(widest - margins),
                    };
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
            let bounded = cs.has_intrinsic_bounds(0);
            // At `max-content` its minimum is that width too.
            let widest = if bounded {
                cs.enough_for_bounds() == LayoutUnit::MAX
            } else {
                cs.size[0] == LengthValue::Keyword(SizeKeyword::MaxContent)
            };
            let enough = match widest {
                true => LayoutUnit::MAX,
                false if bounded => LayoutUnit::MIN,
                false => enough,
            };
            let widest = widest || inp.max_content_only && !bounded;
            let child_inp = IntrinsicInput {
                percent_basis: child_ask_sp
                    .normalize_for(cinfo.deps, cinfo.hints)
                    .percent_basis,
                max_content_only: widest,
                ..child_ask_sp.intrinsic_input(cinfo.epoch, inp.height_known.inside(s, calc))
            };
            let mut find = |cold: &mut ColdContext<'_>| match cs.display {
                Display::Block if !cinfo.has_text => try_answer_cold_block_intrinsic(
                    ch,
                    &child_inp,
                    enough,
                    ctx,
                    cold,
                    budget,
                    depth + 1,
                ),
                Display::Block | Display::Flex | Display::Grid | Display::GridLanes => cold
                    .try_widths(
                        cs.display,
                        child_inp,
                        enough,
                        &ctx.cold_child(ch),
                        depth,
                        budget,
                    ),
                _ => None,
            };
            let v = if child_inp.percent_basis == [None; 2] && cold.edits() {
                cold.kept_widths(ch, enough, widest, find)?
            } else {
                match find(cold)? {
                    sizes if widest => MinMaxSizes::fixed(sizes.max_content),
                    sizes => sizes,
                }
            };
            let content = MinMaxSizes {
                min_content: v.min_content - cm.edges[0],
                max_content: v.max_content - cm.edges[0],
            };
            if bounded {
                cm.inline_contribution_for(cs, &child_max_sp, calc, content)
                    .ok()?
            } else {
                cm.inline_contribution(content)
            }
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
