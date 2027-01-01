//! The only growing item of a column of definite height. Its flex base size is the height of
//! its content, but where the content fits it grows to the height its siblings leave whatever
//! that size is (CSS Flexbox 1 §9.7). So it is laid out at that height first, and its content
//! height is then added up from the layouts of its items.
use super::height_readers::reads_incoming_percent;
use super::*;

/// How deep growing items inside each other are followed.
const LEVELS: u8 = 16;

/// Whether `node`, an item of a column, is laid out at the height left to it first.
pub(super) fn lays_out_once(
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
    kids: &[NodeKey],
    node: NodeKey,
) -> bool {
    let tree = ctx.tree;
    let s = tree.style(node);
    s.flex_grow >= 1.
        && kids.iter().filter(|&&ch| grows(tree, ch)).count() == 1
        && [s.size[1], s.max_size[1]] == [LengthValue::Auto; 2]
        && adds_up(ctx, cold, node, !s.flex_basis.is_auto(), LEVELS)
}

/// Whether `node` is a column or a block whose content height [`content_height`] finds: nothing
/// in it reads the height it is given. From a basis of `auto`, the layout at the content's height
/// is most often kept, and one at a height too small for the content is lost. So only below an
/// item of a `given` basis is a block looked into, or an item that takes a search.
fn adds_up(
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
    node: NodeKey,
    given: bool,
    levels: u8,
) -> bool {
    let tree = ctx.tree;
    let info = tree.node_info(node);
    let s = info.style;
    let px = |v| matches!(v, LengthValue::Px(_));
    let px_or_auto = |v| px(v) || v.is_auto();
    let column = s.display == Display::Flex
        && s.flex_direction.is_column()
        && s.flex_wrap == FlexWrap::Nowrap
        && px(s.gap[1]);
    // The layout of a text at a given height, whatever its `display`, does not keep the height of
    // its lines, nor that of a block whose content overflows upwards the height of the content.
    let block = given
        && !s.align_content.split_unsafe().1
        && s.display == Display::Block
        && s.block.is_none()
        && !info.has_text;
    (column || block)
        && !info.has_leaf
        && s.writing.mode == WritingMode::HorizontalTb
        && !s.uses_ratio()
        && px_or_auto(s.min_size[1])
        && s.gutter_extent(1) == ZERO
        && info.children.iter().all(|&ch| {
            let info = tree.node_info(ch);
            let cs = info.style;
            if cs.display == Display::None || !in_flow(cs) {
                return true;
            }
            // The heights of a vertical box are its inline sizes, and `content_height` adds up none
            // of what a box reaches beyond its place.
            if cs.writing.mode != WritingMode::HorizontalTb
                || cs.flex_outset.is_some()
                || ![cs.size[1], cs.min_size[1], cs.max_size[1]]
                    .into_iter()
                    .all(px_or_auto)
            {
                false
            } else if block {
                // The heights below a box of automatic height do not follow the block's.
                matches!(cs.display, Display::Block | Display::Flex | Display::Grid)
                    && cs.inset == [LengthValue::Auto; 4]
                    && cs.float == FloatSide::None
            } else if !grows(tree, ch) {
                px(cs.flex_basis)
                    || cs.flex_basis.is_auto()
                        && (px(cs.size[1])
                            || !info_may_read_basis(&info, 1)
                            || given && !reads_incoming_percent(ctx, cold, ch, 1, false))
            } else if reads_content(cs) {
                levels > 0
                    && (cs.flex_basis.is_auto()
                        || given && (px(cs.flex_basis) || cs.flex_basis.is_percentage()))
                    && [cs.size[1], cs.max_size[1]] == [LengthValue::Auto; 2]
                    && adds_up(ctx, cold, ch, given, levels - 1)
            } else {
                // A table is as high as its rows need, whatever its basis and minimum are (CSS Tables
                // 3 §3.9).
                cs.display != Display::Table
                    && px_or_auto(cs.flex_basis)
                    && !cs.uses_ratio()
                    && cs.gutter_extent(1) == ZERO
            }
        })
}

/// Whether the height that a growing item of a column gives the column's content follows the
/// item's own content. A percentage basis is `content` there (CSS Flexbox 1 §7.2.3).
fn reads_content(s: &BoxStyle) -> bool {
    s.automatic_content_minimum(1)
        || s.flex_basis.is_percentage()
        || [s.flex_basis, s.size[1]] == [LengthValue::Auto; 2]
}

/// The border-box height that the content of a column or block gives it, from its layout `id` at
/// a given height, below its minimum too, though not below its padding and border. `None` where
/// items may have shrunk, where margins collapse through the last box of a block, or where a box
/// of the block has floats, which can end below it. The box [`adds_up`]. The second answer is
/// whether it added up the content of an item that grew, which [`records_heights_inside`] then
/// looks for.
fn content_height(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    id: FragmentId,
) -> Option<(U, bool)> {
    let calc = tree.calc_table();
    arena.with(id, |f| {
        let s = tree.style(f.node);
        let edges = |f: &Fragment, i: fn(LayoutSides) -> U| i(f.padding) + i(f.border);
        let vertical = |f: &Fragment| edges(f, |e| e.top) + edges(f, |e| e.bottom);
        let width = f.size.width - edges(f, |e| e.left) - edges(f, |e| e.right);
        if s.display == Display::Block {
            // The end of the last box in flow, with the margin below it.
            let mut end = Some(f.padding.top + f.border.top);
            let mut floats = false;
            for child in f.children.iter() {
                arena.with(child.fragment, |c| {
                    let cs = tree.style(c.node);
                    floats |= c.exclusions_out.is_some();
                    if cs.display != Display::None && in_flow(cs) {
                        let margin = resolve_length(cs.margin[2], Some(width), calc);
                        let own = margin.ok().filter(|_| !c.self_collapsing);
                        let (own, inner) = (own.map(|m| m.unwrap_or(ZERO)), c.end_margin_strut);
                        end = own.map(|own| {
                            let below = inner.positive.max(own) + inner.negative.min(own);
                            child.offset.y + c.size.height + below
                        });
                    }
                });
            }
            let end = end.filter(|_| !floats)?;
            let height = (end + f.padding.bottom + f.border.bottom).max(vertical(f));
            return Some((height, false));
        }
        let inner = f.size.height - vertical(f);
        let mut sum = i64::from(vertical(f).raw());
        // A basis that is a percentage of this height is `content` in the sum. What it is over that
        // can have shrunk the other items.
        let mut over = 0;
        let (mut items, mut shrinks, mut reads) = (0, false, false);
        for child in f.children.iter() {
            arena.with(child.fragment, |c| {
                let cs = tree.style(c.node);
                if cs.display == Display::None || !in_flow(cs) {
                    return Some(());
                }
                items += 1;
                shrinks |= cs.flex_shrink > 0.;
                for margin in [cs.margin[0], cs.margin[2]] {
                    let margin = resolve_length(margin, Some(width), calc).ok()?;
                    sum += margin.map_or(0, |v| i64::from(v.raw()));
                }
                let height = if cs.flex_grow == 0. {
                    c.size.height
                } else {
                    let of = |v, height| {
                        resolve_border_axis(v, height, cs.box_sizing, vertical(c), calc)
                    };
                    let px = |v| of(v, None);
                    let content = match reads_content(cs) {
                        true => {
                            reads = true;
                            content_height(tree, arena, child.fragment)?.0
                        }
                        false => ZERO,
                    };
                    let base = px(cs.flex_basis)?.or(px(cs.size[1])?).unwrap_or(content);
                    let base = px(cs.max_size[1])?.map_or(base, |max| base.min(max));
                    let min = match cs.automatic_content_minimum(1) {
                        true => Some(content),
                        false => px(cs.min_size[1])?,
                    };
                    let height = min.map_or(base, |min| base.max(min));
                    if cs.flex_basis.is_percentage() {
                        let share = of(cs.flex_basis, Some(inner))?.unwrap_or(ZERO);
                        over += i64::from((share - height).max(ZERO).raw());
                    }
                    height
                };
                sum += i64::from(height.raw());
                Some(())
            })?;
        }
        let gap = resolve_length(s.gap[1], None, calc).ok()??;
        sum += i64::from(gap.raw()) * (items - 1).max(0);
        // Items that shrank fill the column.
        if shrinks && sum + over >= i64::from(f.size.height.raw()) {
            return None;
        }
        let height = LayoutSum::from_raw(sum).saturate_to_unit().max(vertical(f));
        Some((height, reads))
    })
}

/// Whether the records show the content height of each item of `id` that [`content_height`] added up.
/// The column was laid out at a given height, where an item can do without that of its own content:
/// a basis in per cent is `content` only in a column without one. What is in the items needs no
/// look: the record of an item shows its content's height where those inside show theirs.
pub(super) fn records_heights_inside(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    id: FragmentId,
    cold: &ColdContext<'_>,
) -> bool {
    let recorded = |&child: &FragmentId| {
        let node = arena.with(child, |f| f.node);
        let s = tree.style(node);
        let adds = s.flex_grow > 0. && reads_content(s) && in_flow(s);
        !adds
            || s.display == Display::None
            || tree.children(node).is_empty()
            || cold.records_content_height(node)
    };
    arena.with(id, |f| {
        tree.style(f.node).display == Display::Block
            || f.children.iter().map(|child| &child.fragment).all(recorded)
    })
}

/// Whether the basis of zero of `item`, in a column of one line, is as one of `content`. The items
/// of a column as tall as its content share out what that has over their bases, but none ends
/// above or below its content's height, unless negative margins leave the column more room.
/// That holds as well once the column is given the height it has, so a layout from before stands.
/// Only a basis of zero makes the item's height definite, so nothing in it may follow from that.
#[cold]
pub(super) fn zero_is_content(
    m: &ContainerMetrics,
    item: NodeKey,
    s: &BoxStyle,
    ctx: &StepContext<'_>,
    cold: &ColdContext<'_>,
) -> bool {
    m.c_inner[1].is_none()
        && m.c_min[1] == m.c_edges[1]
        && s.flex_basis.is_zero_px()
        && [s.size[1], s.max_size[1]] == [LengthValue::Auto; 2]
        && s.automatic_content_minimum(1)
        && !reads_incoming_percent(ctx, cold, item, 1, true)
        && stands_at_content_height(ctx.tree, ctx.arena, item, false)
}

/// Whether [`zero_is_content`] held for one of `items`.
#[cold]
pub(super) fn holds_zero_basis(items: &[SimpleItem], tree: &dyn LayoutTree) -> bool {
    let from_zero = |it: &SimpleItem| tree.style(it.node).flex_basis.is_zero_px();
    items.iter().any(|it| !it.basis_definite() && from_zero(it))
}

/// Lays out the item, for which [`lays_out_once`] holds, and sets its flex base size. Returns
/// whether it is laid out at its final height.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn lay_out_grower(
    idx: usize,
    it: &mut SimpleItem,
    line: &mut SimpleLine,
    guard: &mut PrebuiltGuard<'_>,
    m: &ContainerMetrics,
    env: EnvRevision,
    ctx: &StepContext<'_>,
    calc: &CalcTable,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<bool> {
    let (tree, arena, prev) = (ctx.tree, ctx.arena, cold.prev);
    let cs = tree.style(it.node);
    let siblings = line.hyp_sum - i64::from(it.hypothetical.raw());
    let left = i64::from(m.c_inner[1]?.raw()) - siblings;
    // Content that was taller than that the last time most likely still is.
    let outgrew = prev
        .and_then(|prev| arena.prev_child_at(prev, idx, it.node))
        .is_some_and(|(id, _)| {
            let height = arena.with(id, |f| f.size.height);
            i64::from(height.raw()) > left + i64::from(it.edges[1].raw())
        });
    let mut content = None;
    let (mark, mut ran) = (cold.obs_mark(), false);
    if left >= i64::from(it.hypothetical.raw()) && !outgrew {
        it.target = unit(left);
        let space = child_layout_space(env, m, it, true, None);
        let id = resolve_flex_child_container(
            it,
            &tree.node_info(it.node),
            idx,
            &space,
            prev,
            None,
            ctx,
            calc,
            cold,
            budget,
            depth,
        )?;
        it.take_layout(guard, idx, id, cs);
        ran = it.obs_serial != 0;
        if let Some((height, reads)) = content_height(tree, arena, id) {
            content = Some(height);
            line.reads_inside = reads;
        }
    }
    let settled = content.is_some_and(|height| height <= it.target + it.edges[1]);
    if content.is_none() {
        cold_path();
        it.set_reads_definite_main(info_may_read_basis(&tree.node_info(it.node), 1));
        let mut space = child_layout_space(env, m, it, false, Some(it.cross_known.get()?));
        space.percent_basis = m.item_basis;
        let again = guard.ids[idx];
        let id = resolve_flex_child_container(
            it,
            &tree.node_info(it.node),
            idx,
            &space,
            prev,
            again,
            ctx,
            calc,
            cold,
            budget,
            depth,
        )?;
        // An earlier layout has its records. Those of the run just given up would replace them.
        if ran && it.obs_serial == 0 {
            cold.truncate_obs(mark);
        }
        it.take_layout(guard, idx, id, cs);
        if it.prebuilt_proof == HeightProof::Unproved {
            return None;
        }
        let height = it.prebuilt_size[1];
        debug_assert!(
            content_height(tree, arena, id).is_none_or(|(read, _)| read.max(it.min[1]) == height),
            "the content height of {:?}",
            it.node
        );
        content = Some(height);
    }
    let height = if settled {
        it.target
    } else {
        (content? - it.edges[1]).max(ZERO)
    };
    if cs.automatic_content_minimum(1) {
        it.set_needs_auto_min(false);
        it.min_content_main = if settled { ZERO } else { height };
    }
    if !it.basis_definite() {
        it.base = height;
    }
    let hyp = it.base.max(it.min_content_main);
    line.hyp_sum = siblings + i64::from(hyp.raw());
    line.grow_clamped += u32::from(hyp != it.base);
    it.hypothetical = hyp;
    it.target = hyp;
    Some(settled)
}
