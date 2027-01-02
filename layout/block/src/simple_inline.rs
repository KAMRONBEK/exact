//! Synchronous cold inline fast path for plain horizontal block containers whose
//! children are static empty boxes, `natural_block_is_final()` measured leaves,
//! nested simple blocks, or cold-inline flex/grid containers (up to bounded depth).
mod abs;
mod intrinsic;
mod patch;
mod wrapper;
use super::content_alignment;
use super::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use alloc::rc::Rc;
use exact_layout::*;
use patch::try_patch_prev_block;

#[inline]
pub(super) fn zero_gutter_overflow(s: &BoxStyle) -> bool {
    !s.has_gutter()
}

#[inline]
fn reusable_child_style_ok(cs: &BoxStyle, info: &NodeInfo<'_>, cold: &ColdContext<'_>) -> bool {
    in_flow(cs)
        && plain_placement(cs)
        && cs.block.is_none()
        && !cold.declines_text(info)
        && info.deps.nan_lengths == 0
        && matches!(
            cs.display,
            Display::Block | Display::Flex | Display::Grid | Display::GridLanes
        )
}

fn is_simple_block(tree: &dyn LayoutTree, node: NodeKey, info: &NodeInfo<'_>) -> bool {
    let s = info.style;
    (s.display == Display::Block
        || (s.display == Display::Inline
            && matches!(s.position, Position::Absolute | Position::Fixed)))
        && s.writing == Writing::default()
        && s.block.is_none()
        && !s.has_intrinsic_bounds(0)
        && (!s.size[0].is_intrinsic_keyword() || s.fits_content())
        && zero_gutter_overflow(s)
        && plain_justify_items(s)
        && !info.has_text
        && !info.has_leaf
        && tree.text_style(node).properties.is_none()
}

type Source<'a> = Option<&'a Rc<dyn MeasureLeaf>>;

/// What measures the child, a leaf or not, if this path lays it out; `None` if not.
#[inline(always)]
fn simple_child<'a>(
    tree: &'a dyn LayoutTree,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    cold: &mut ColdContext<'_>,
) -> Option<Source<'a>> {
    if info.is_plain_text() && cold.has_builtin_leaf() && tree.text_style(ch).properties.is_none() {
        let source = tree.leaf_source(ch).flatten();
        let source = source.filter(|src| src.natural_block_is_final()).map(Some);
        debug_assert_eq!(
            source.is_some(),
            styled_child(tree, ch, info, cold).is_some()
        );
        return source;
    }
    styled_child(tree, ch, info, cold)
}

/// [`simple_child`] for any style.
#[inline(never)]
fn styled_child<'a>(
    tree: &'a dyn LayoutTree,
    ch: NodeKey,
    info: &NodeInfo<'_>,
    cold: &mut ColdContext<'_>,
) -> Option<Source<'a>> {
    let cs = info.style;
    if !reusable_child_style_ok(cs, info, cold)
        || cs.has_intrinsic_bounds(0)
        || cs.size[0].is_intrinsic_keyword() && (info.children.is_empty() || !cs.fits_content())
    {
        return None;
    }
    let supported = match cs.display {
        Display::Block => {
            let text = info.has_leaf && !cs.leaf_sizing.is_replaced();
            // With a stretched height its margins share the room beside the width it has before they
            // collapse, which only the general solver knows.
            if cs.uses_ratio() && (text || cs.uses_stretch(1))
                || !zero_gutter_overflow(cs)
                || tree.text_style(ch).properties.is_some()
            {
                return None;
            }
            if !info.children.is_empty() {
                let simple = !info.has_leaf && plain_justify_items(cs);
                return simple.then_some(None);
            }
            if !info.has_leaf {
                return Some(None);
            }
            if !cold.has_builtin_leaf() {
                return None;
            }
            let source = tree.leaf_source(ch).flatten();
            return source
                .filter(|src| {
                    is_simple_leaf(cs, src.as_ref()) || is_image_in_flow(cs, src.as_ref())
                })
                .map(Some);
        }
        Display::Flex => zero_gutter_overflow(cs) && cold.has_builtin(Solver::Flex),
        Display::Grid => zero_gutter_overflow(cs) && cold.has_builtin(Solver::Grid),
        Display::GridLanes => non_scrolling_overflow(cs) && cold.has_builtin(Solver::Grid),
        _ => false,
    };
    let sized = info.children.is_empty() || cs.display == Display::Flex || !cs.uses_ratio();
    let simple = supported && !info.has_leaf && sized;
    simple.then_some(None)
}

#[inline]
pub(crate) fn try_answer_cold_block(
    kind: &QuestionKind,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<Result<FrameAnswer, LayoutRefusal>> {
    if ctx.provisional.is_some() || !cold.has_builtin(Solver::Block) {
        return None;
    }
    if let QuestionKind::Intrinsic(inp) = kind {
        if cold.recording_obs() {
            return None;
        }
        let enough = cold.take_enough(inp);
        let sizes = intrinsic::try_answer_cold_block_intrinsic(
            ctx.node, inp, enough, ctx, cold, budget, 0,
        )?;
        return Some(Ok(FrameAnswer::Intrinsic(sizes)));
    }
    if cold.is_declined(ctx.node, || gives_height(kind)) {
        return None;
    }
    let (QuestionKind::Layout(sp) | QuestionKind::Measure(sp)) = kind else {
        return None;
    };
    if is_short(cold, budget, 0) {
        return None;
    }
    let node = (ctx.node, &ctx.tree.node_info(ctx.node));
    let id = try_answer_cold_block_inner(node, sp, ctx.key, ctx, cold, budget, 0)?;
    Some(Ok(FrameAnswer::Layout(id)))
}

/// Whether the budget left is too small to begin a block at `depth`.
#[inline]
fn is_short(cold: &mut ColdContext<'_>, budget: &Budget, depth: u8) -> bool {
    let short = cold.prev.is_none() && budget.remaining < (u32::from(depth) + 1) * 7;
    if short {
        cold.mark_transient_decline();
    }
    short
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn try_answer_cold_block_inner(
    (node, info): (NodeKey, &NodeInfo<'_>),
    sp: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<FragmentId> {
    if is_short(cold, budget, depth) {
        return None;
    }
    if sp.fragmentainer.is_some()
        || sp.incoming_break.is_some()
        || sp.exclusions.is_some()
        || sp.clearance_floor.is_some()
        || sp.writing != Writing::default()
    {
        return None;
    }
    let tree = ctx.tree;
    let s = info.style;
    // A parent has asked `simple_child` of its child, and depends on what it depends on.
    let simple = || is_simple_block(tree, node, info);
    debug_assert!(depth == 0 || simple());
    // A patched port can resume the rows it saved even when the parent kept an older placement.
    if depth == 0 && !simple()
        || s.is_scroll_container() && cold.has_patched(node) && cold.has_rows((node, info), sp)
    {
        return None;
    }
    if s.is_scroll_container() && cold.keeps_rows(tree, (node, info), sp) {
        cold.mark_transient_decline();
        return None;
    }
    let shrink_to_fit = in_flow(s)
        && sp.fixed[0].is_none()
        && sp.available[0] == Available::MaxContent
        && s.size[0].is_auto()
        && info.deps.percentage[0] == 0
        && info.deps.calc[0] == 0;
    if s.position == Position::Static
        && sp.fixed[0].is_none()
        && !matches!(sp.available[0], Available::Definite(_))
        && s.size[0].is_auto()
        && !shrink_to_fit
    {
        return None;
    }
    let kids = info.children;
    if kids.is_empty() {
        return None;
    }
    let calc = tree.calc_table();
    if let Some(pf) = cold.prev {
        if kids.len() >= 16 {
            let obs_mark = cold.obs_mark();
            let patched = try_patch_prev_block(node, sp, key, info, pf, ctx, cold, budget, depth);
            if patched.is_some() {
                return patched;
            }
            cold.truncate_obs(obs_mark);
        }
    }
    let needed = (kids.len() as u32).saturating_mul(3).saturating_add(4);
    if budget.remaining < needed {
        cold.mark_transient_decline();
        return None;
    }
    let prev = cold.prev;
    let mut metrics = Metrics::new(s, sp, calc).ok()?;
    let mut shrink_intrinsics = Vec::new();
    if metrics.size[0].is_none() || metrics.grows[0] {
        if !shrink_to_fit || metrics.grows[0] {
            return None;
        }
        if !cold.recording_obs() {
            let inp = IntrinsicInput {
                writing: Writing::default(),
                epoch: info.epoch,
                env: sp.env,
                percent_basis: sp.percent_basis,
                max_content_only: true,
                ..IntrinsicInput::new(HeightKnown::First)
            };
            let sz = intrinsic::try_answer_cold_block_intrinsic(
                node,
                &inp,
                LayoutUnit::MAX,
                ctx,
                cold,
                budget,
                depth,
            )?;
            metrics.size[0] = Some(sz.max_content);
            metrics.definite[0] = false;
        } else {
            let widths = recorded_widths(kids, sp, ctx, cold, budget, depth)?;
            let max_content_acc;
            (max_content_acc, shrink_intrinsics) = widths;
            metrics.size[0] = Some(metrics.used(0, max_content_acc));
            metrics.definite[0] = false;
        }
    }
    let inner_w = metrics.inner(0)?;
    let inner_h = metrics.child_block_basis(sp);
    let basis = [Some(inner_w), inner_h];
    let separate = tree.parent(node).is_none() || sp.new_formatting_context || super::separate(s);
    let rec_obs = cold.recording_obs();
    let shown = || {
        let shown = |&&ch: &&NodeKey| tree.style(ch).display != Display::None;
        kids.iter().filter(shown).count()
    };
    let (my_serial, keeps_run) = cold.start_run(ctx, (node, info), sp, &shown);
    // A scrollport's only child can be the column holding all its rows.
    let mut can_bookmark = rec_obs
        && !shrink_to_fit
        && (kids.len() > 1 && super::resume::container(&metrics, s, sp, separate)
            || super::resume::scroll_container(tree, node, &metrics, s, sp));

    let mut leading = sp.margin_strut;
    let mut resolved_leading = sum(leading);
    let mut cursor = LayoutSum::ZERO.add_unit(metrics.start.y);
    let mut adjoins = !separate && metrics.start.y == Z;
    let mut pending = if adjoins {
        leading
    } else {
        MarginStrut::default()
    };
    let mut has_content = false;
    let mut baselines = Baselines::default();
    let scroll_port = s.is_scroll_container().then(|| {
        s.scrollport(LayoutSize {
            width: metrics.used(0, Z),
            height: metrics.used(1, Z),
        })
    });
    let mut content = ScrollContent::default();
    // Up to four children share no chunk with the previous list, so they are listed anew, as
    // are those of a box with another width, where most are laid out again.
    let mut same_width = true;
    let kept = prev
        .filter(|_| kids.len() > INLINE_LIST_CAP)
        .and_then(|pf| {
            ctx.arena.with(pf, |f| {
                same_width = f.size.width == metrics.used(0, Z);
                let same = same_width
                    && f.node == node
                    && f.children.len() > INLINE_LIST_CAP
                    && (f.key.1 == info.epoch || f.children.len() == shown());
                same.then(|| f.children.clone())
            })
        });
    let patching_list = kept.is_some();
    let mut placed = kept.unwrap_or_else(|| ChildList::with_hint(kids.len()));
    let mut visible_kids = 0usize;
    // The childless boxes in a row not found laid out. After two the caches are not asked for
    // the next: a width the box had before finds them all but the edited ones.
    let mut missed = 0u32;
    let contains = || s.contains_positioned(Position::Absolute);
    // The absolute boxes to place in this box, or to leave to one around it.
    let mut absolute = Vec::new();

    for &ch in kids {
        let cinfo = &tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None {
            // A bookmark names children by their index in the box, these included.
            can_bookmark = false;
            continue;
        }
        if cs.position == Position::Absolute {
            if cs.hypothetical_inline || abs::is_aligned(cs, contains()) {
                return refuse(&placed, visible_kids, tree, cold);
            }
            let strut = if adjoins { Z } else { sum(pending) };
            absolute.push(OutOfFlow {
                node: ch,
                static_position: point(metrics.start.x, cursor.saturate_to_unit() + strut),
                ..Default::default()
            });
            can_bookmark = false;
            continue;
        }
        let child_idx = visible_kids;
        visible_kids += 1;
        let Ok(m) = block_margins(cs, basis[0], calc) else {
            return refuse(&placed, child_idx, tree, cold);
        };
        let strut = margin(pending, m.top);
        let child_adjoins = adjoins;
        let base = cursor.saturate_to_unit();
        let mut child_space = in_flow_space(cs, cinfo, m, inner_w, inner_h, strut, sp.env, calc);
        child_space.percent_basis[1] = metrics.cell_basis(s, cs, inner_h, calc);
        let child_bfc = child_space.new_formatting_context;
        if !separate && cs.uses_stretch(1) {
            child_space.stretch_fit[1] = metrics.flow_block_fit(inner_h, m.top, m.bottom);
        }
        let mut fitted = None;
        if cs.fits_content() && !cinfo.children.is_empty() || crate::button_fits(cs) {
            let child = (ch, cinfo);
            fitted = fit_width(child, &mut child_space, ctx, cold, budget, depth);
            if fitted.is_none() {
                cold.note_misfit(node);
                return refuse(&placed, child_idx, tree, cold);
            }
        }
        // A text as wide as the box was laid out at another width with it.
        let follows = !same_width && child_space.fixed[0].is_some() && fitted.is_none();
        let slot = prev.filter(|_| !follows).map(|pf| (pf, child_idx));
        let childless = cinfo.children.is_empty();
        let chain = if cinfo.is_wrapper() {
            let slot = (prev, child_idx, metrics.used(0, Z));
            wrapper::solve_wrappers(
                (ch, cinfo),
                slot,
                &child_space,
                ctx,
                cold,
                budget,
                depth + 1,
            )
        } else {
            None
        };
        let reused = if chain.is_some() {
            Err(None)
        } else if childless && missed > 1 {
            let kept = cold.reuse_slot(ctx.arena, slot, (ch, cinfo), &child_space);
            kept.map(|id| (id, true)).ok_or(None)
        } else {
            cold.reuse_child(ctx, slot, (ch, cinfo), &child_space)
        };
        if childless {
            missed = if reused.is_ok() { 0 } else { missed + 1 };
        }
        let solved = match reused {
            _ if chain.is_some() => chain.flatten(),
            Ok((id, _))
                if prev.is_none() && simple_child(tree, ch, cinfo, cold).is_none()
                    || !reusable_child_style_ok(cs, cinfo, cold) =>
            {
                ctx.arena.release(id);
                None
            }
            Ok((id, _)) => (ctx.arena.read_open_child(id, cs)).map(|child| (id, 0, child)),
            Err(earlier) => match simple_child(tree, ch, cinfo, cold) {
                Some(source) => {
                    let child = (ch, cinfo, source);
                    solve_simple_child(child, &child_space, earlier, ctx, cold, budget, depth)
                }
                None => {
                    cold.note_misfit(node);
                    None
                }
            },
        };
        let Some((child_id, child_run, child)) = solved else {
            return refuse(&placed, child_idx, tree, cold);
        };

        let mut lead = sum(strut);
        if !child_bfc {
            lead = child.bfc_block_offset.unwrap_or(lead);
        }
        let offset_y = if child_bfc {
            if child_adjoins {
                base
            } else {
                base + sum(strut)
            }
        } else if child_adjoins {
            base
        } else {
            base + lead
        };
        let start = margin_start(cs, m, inner_w, child.size.width);
        let flow_offset = point(metrics.start.x + start, offset_y);
        let offset = if cs.position == Position::Relative && cs.inset != [LengthValue::Auto; 4] {
            let Ok(shift) = relative_offset(cs.inset, basis, Writing::default(), calc) else {
                ctx.arena.release(child_id);
                return refuse(&placed, child_idx, tree, cold);
            };
            translate(flow_offset, shift)
        } else {
            flow_offset
        };
        if can_bookmark {
            let scrolls = scroll_port.is_some();
            can_bookmark = super::resume::reusable_row(cs, scrolls)
                && (!scrolls || super::resume::independent_height(tree, ch, cs, false))
                && super::resume::child_fits(&child, m, flow_offset.x, inner_w, metrics.start.x);
        }
        let stands = keeps_run && reused.is_ok_and(|(_, in_slot)| in_slot);
        let widths = shrink_intrinsics.get(child_idx).copied().flatten();
        let fitted = widths.map(|sizes| (sizes, U::MAX)).or(fitted);
        if rec_obs && !(stands && fitted.is_none()) {
            let obs = ColdObs::layout(
                (node, Solver::Block, my_serial),
                (ch, cs.display.child_solver(), child_run),
                child_id,
            );
            let obs = fitted.map_or(obs, |(sizes, room)| obs.fitted(sizes, room));
            if !stands || !cold.observed(&obs) {
                cold.record_obs(obs);
            }
        }
        let item = PlacedChild {
            fragment: child_id,
            offset,
        };
        place_child(ctx.arena, &mut placed, patching_list, child_idx, item);
        if child.hands_up {
            if (ctx.arena.take_handed_up(tree, item, &mut absolute)).is_none() {
                return refuse(&placed, visible_kids, tree, cold);
            }
        }
        if let Some(port) = scroll_port {
            content.include_reachable(child.overflow, offset, port, [false, false]);
            let mut flow_m = m;
            if child.self_collapsing {
                flow_m.top = Z;
                flow_m.bottom = Z;
            } else {
                flow_m.bottom = sum(margin(child.end_margin_strut, m.bottom));
            }
            content.include_flow(
                flow_offset,
                child.size,
                flow_m,
                metrics.padding,
                [false, false],
            );
        } else {
            content.include(child.overflow, offset);
        }
        if baselines.first.is_none() {
            baselines.first = child.baselines.first.map(|n| flow_offset.y + n);
        }
        if let Some(n) = super::alignment_baseline(cs.display, child.baselines) {
            baselines.last = Some(flow_offset.y + n);
        }
        if child.self_collapsing {
            pending = margin(join(strut, child.end_margin_strut), m.bottom);
            if scroll_port.is_some() {
                content.include_block_flow_end(
                    cursor
                        .add_unit(sum(pending))
                        .add_unit(metrics.padding.bottom),
                );
            }
            if child_adjoins {
                leading = pending;
                resolved_leading = sum(leading);
            }
        } else {
            if child_adjoins {
                resolved_leading = lead;
            }
            has_content = true;
            adjoins = false;
            cursor = cursor.add_unit(offset_y - base).add_unit(child.size.height);
            pending = margin(child.end_margin_strut, m.bottom);
        }
    }

    let contained = if !absolute.is_empty() && contains() {
        absolute.len()
    } else {
        0
    };
    let total_kids = visible_kids + contained;
    let mut end_cursor = cursor;
    if (separate || metrics.measures_end_margin()) && !adjoins {
        end_cursor = end_cursor.add_unit(sum(pending));
    }
    let height = metrics.used(1, end_cursor.sub_unit(metrics.start.y).saturate_to_unit());
    let size = LayoutSize {
        width: metrics.used(0, Z),
        height,
    };
    if s.align_content != AlignContent::Normal {
        let content_height = end_cursor.sub_unit(metrics.start.y).saturate_to_unit();
        let free = height - metrics.edges[1] - content_height.max(Z);
        let shift = content_alignment::Alignment::new(s).shift_in(free);
        if shift != Z {
            if let Some(mut port) = scroll_port {
                // A box can come into reach.
                port.y = port.y - shift;
                for c in placed.iter().take(visible_kids) {
                    let overflow = ctx
                        .arena
                        .with(c.fragment, |f| f.overflow_for_parent(tree.style(f.node)));
                    content.include_reachable(overflow, c.offset, port, [false; 2]);
                }
            }
            placed.shift_y_from(ctx.arena, 0, shift);
            content.shift_block(shift);
            baselines.first = baselines.first.map(|y| y + shift);
            baselines.last = baselines.last.map(|y| y + shift);
            for entry in &mut absolute {
                entry.static_position.y = entry.static_position.y + shift;
            }
        }
    }
    if contained != 0 {
        let abs_port = s.is_scroll_container().then(|| s.scrollport(size));
        let done = abs::place_simple_abs_children(
            (node, sp, s),
            size,
            core::mem::take(&mut absolute),
            visible_kids,
            (my_serial, keeps_run),
            patching_list,
            &mut placed,
            &mut content,
            abs_port,
            ctx,
            depth,
            cold,
            budget,
        );
        if done.is_none() {
            return refuse(&placed, visible_kids, tree, cold);
        }
    } else if !absolute.is_empty() && (tree.parent(node).is_none() || sp.layout_root) {
        return refuse(&placed, visible_kids, tree, cold);
    }
    if patching_list && placed.len() > total_kids {
        placed = placed.prefix(ctx.arena, total_kids);
    }
    let collapsing = !separate && !has_content && metrics.empty();
    let end_strut = if collapsing {
        join(leading, pending)
    } else if !separate && metrics.can_collapse_end() && metrics.ends_at(height, cursor) {
        pending
    } else {
        MarginStrut::default()
    };
    #[cfg(debug_assertions)]
    if scroll_port.is_some() {
        budget.layout_work.scroll_rectangles += content.visits();
    }
    let rows = (can_bookmark && scroll_port.is_some()).then_some((content, baselines));
    let (scroll, overflow) = content.finish_box(s, size, [false, false]);

    budget.charge((total_kids as u32) * 3 + 3);
    #[cfg(debug_assertions)]
    {
        budget.layout_work.child_questions += total_kids as u32;
    }

    let frag = Fragment {
        node,
        size,
        children: placed,
        padding: metrics.padding,
        border: s.border,
        baselines,
        overflow,
        scroll,
        bfc_block_offset: Some(sp.bfc_offset.map_or(resolved_leading, |p| p.y)),
        self_collapsing: collapsing,
        end_margin_strut: end_strut,
        out_of_flow: absolute.into(),
        proof: metrics.block_proof(height),
        provisional: ctx.provisional,
        // Without a default to drop.
        index: 0,
        key: Default::default(),
        lines: None,
        exclusions_out: None,
        break_token: None,
    };
    let id = ctx.arena.insert_box(key, sp, info, frag);
    if rec_obs {
        cold.set_last_serial(my_serial);
        if let Some((content, baselines)) = rows {
            cold.record_scroll_bookmark(node, id, my_serial, content, baselines);
        } else if can_bookmark {
            cold.record_bookmark(node, id, my_serial);
        }
    }
    Some(id)
}

/// The widths that a box as wide as its content asks of its children, for its records: the widest
/// with its margins, and those of each child in flow.
#[cold]
#[inline(never)]
fn recorded_widths(
    kids: &[NodeKey],
    sp: &ConstraintSpace,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<(LayoutUnit, Vec<Option<MinMaxSizes>>)> {
    let tree = ctx.tree;
    let calc = tree.calc_table();
    let intrinsic_sp = ConstraintSpace {
        available: [Available::MaxContent; 2],
        env: sp.env,
        ..Default::default()
    };
    let mut max_content_acc = Z;
    let mut widths = Vec::new();
    for &ch in kids {
        let cinfo = tree.node_info(ch);
        let cs = cinfo.style;
        if cs.display == Display::None || cs.position == Position::Absolute {
            continue;
        }
        // The record names the question by the space the child is laid out in.
        if widths.len() == 8
            || cs.uses_ratio()
            || cs.size[0].is_intrinsic_keyword()
            || crate::button_fits(cs)
            || cinfo.deps.reads_basis(0, false)
            || cinfo.hints.intrinsic_depends_on_block != 0
            || simple_child(tree, ch, &cinfo, cold).is_none()
        {
            return None;
        }
        let m = block_margins(cs, None, calc).ok()?;
        let cm = Metrics::new(cs, &intrinsic_sp, calc).ok()?;
        let given = cm.size[0].filter(|_| !cm.grows[0]);
        let (lo, hi) = if let Some(w) = given {
            (w, w)
        } else if cinfo.has_leaf {
            let src = tree.leaf_source(ch).flatten()?;
            let (lmin, lmax, _, _) = measure_leaf_cached(
                tree,
                ch,
                src.as_ref(),
                sp.env,
                [None, None],
                cold.leaf_memos,
            )?;
            (cm.used(0, lmin), cm.used(0, lmax))
        } else if !cinfo.children.is_empty() || cinfo.has_text || cs.display != Display::Block {
            let input = IntrinsicInput {
                max_content_only: true,
                ..intrinsic_sp.intrinsic_input(cinfo.epoch, HeightKnown::First)
            };
            let child = ctx.cold_child(ch);
            let sizes = cold.kept_widths(ch, U::MAX, true, |cold| {
                cold.try_widths(cs.display, input, U::MAX, &child, depth, budget)
            })?;
            (sizes.min_content, sizes.max_content)
        } else {
            let w = cm.used(0, Z);
            (w, w)
        };
        // A container's solver answers with its content's width, which was not asked here.
        let plain = cs.display == Display::Block && cinfo.children.is_empty();
        widths.push((plain || given.is_none()).then_some(MinMaxSizes {
            min_content: lo,
            max_content: hi,
        }));
        max_content_acc = max_content_acc.max((hi + m.left + m.right).max(Z));
    }
    Some((max_content_acc, widths))
}

/// The space a block container offers an in-flow child with margins `m`, whose own top
/// margin has joined `strut`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn in_flow_space(
    cs: &BoxStyle,
    cinfo: &NodeInfo<'_>,
    m: LayoutSides,
    inner_w: U,
    inner_h: Option<U>,
    strut: MarginStrut,
    env: EnvRevision,
    calc: &CalcTable,
) -> ConstraintSpace {
    let avail_w = (inner_w - m.left - m.right).max(Z);
    let child_bfc = super::separate(cs) || cinfo.has_leaf;
    let mut space = ConstraintSpace {
        available: [
            Available::Definite(avail_w),
            inner_h.map_or(Available::MaxContent, Available::Definite),
        ],
        percent_basis: [Some(inner_w), inner_h],
        new_formatting_context: child_bfc,
        writing: Writing::default(),
        env,
        ..Default::default()
    };
    if !child_bfc {
        space.margin_strut = strut;
    }
    if cinfo.children.is_empty()
        && cinfo.has_leaf
        && cs.leaf_sizing == LeafSizing::BlockText
        && !cs.uses_ratio()
        && !cs.size[0].is_intrinsic_keyword()
        && matches!(resolve_length(cs.size[0], Some(inner_w), calc), Ok(None))
    {
        space.fixed[0] = Some((avail_w, Definite(true)));
    }
    space
}

/// Gives a child as wide as its content that width in `space`. Returns the content's widths and
/// the room that limits them, if the keyword lets it.
#[cold]
#[inline(never)]
fn fit_width(
    (ch, info): (NodeKey, &NodeInfo<'_>),
    space: &mut ConstraintSpace,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<(MinMaxSizes, U)> {
    simple_child(ctx.tree, ch, info, cold)?;
    let style = info.style;
    let widest = style.size[0] == LengthValue::Keyword(SizeKeyword::MaxContent);
    let room = match space.available[0] {
        Available::Definite(room) if !widest => room,
        _ => U::MAX,
    };
    let input = IntrinsicInput {
        max_content_only: widest,
        ..space.intrinsic_input(info.epoch, HeightKnown::First)
    };
    let mut find = |cold: &mut ColdContext<'_>| {
        let child = ctx.cold_child(ch);
        cold.try_widths(style.display, input, room, &child, depth, budget)
    };
    let sizes = if (cold.edits() || cold.resizes()) && !info.deps.reads_basis(0, false) {
        cold.kept_widths(ch, room, widest, find)?
    } else {
        find(cold)?
    };
    let width = sizes.fit(Available::Definite(room));
    space.fixed[0] = Some((width, Definite(true)));
    // The box reads no more of the room, and stands in another that leaves it as wide.
    space.available[0] = Available::Definite(width);
    Some((sizes, room))
}

/// Refuses a box after its first `done` boxes in flow, whose layouts it hands over.
#[cold]
fn refuse(
    placed: &ChildList,
    done: usize,
    tree: &dyn LayoutTree,
    cold: &mut ColdContext<'_>,
) -> Option<FragmentId> {
    cold.keep_children(tree, placed.iter().take(done).map(|c| c.fragment));
    None
}

/// Puts `item` at `slot`: over the previous list's entry when patching one that is as long, or else
/// last, in a chunk that the previous list does not share.
#[inline]
fn place_child(
    arena: &FragmentArena,
    list: &mut ChildList,
    patching: bool,
    slot: usize,
    item: PlacedChild,
) {
    if !patching {
        list.push_retained(arena, item);
        return;
    }
    if slot >= list.len() {
        *list = list.prefix(arena, list.len());
        list.push_retained(arena, item);
        return;
    }
    if list.get(slot) != Some(&item) {
        list.replace(arena, slot, item);
    }
    arena.release(item.fragment);
}

/// Lays out an in-flow child, and returns its run.
#[inline(always)]
fn solve_simple_child(
    (ch, cinfo, source): (NodeKey, &NodeInfo<'_>, Source<'_>),
    child_space: &ConstraintSpace,
    child_prev: Option<FragmentId>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<(FragmentId, u64, ChildSummary)> {
    if cinfo.children.is_empty() && !cinfo.has_text {
        let solved = solve_childless((ch, cinfo, source), child_space, ctx, cold);
        if solved.is_some() {
            return solved;
        }
    }
    solve_container(
        (ch, cinfo),
        child_space,
        child_prev,
        ctx,
        cold,
        budget,
        depth,
    )
}

/// Lays out a child through its solver, or a childless one that `solve_childless` declines.
#[inline(never)]
fn solve_container(
    child: (NodeKey, &NodeInfo<'_>),
    child_space: &ConstraintSpace,
    child_prev: Option<FragmentId>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
) -> Option<(FragmentId, u64, ChildSummary)> {
    let (ch, cinfo) = child;
    let solved = match cinfo.style.display {
        // A text can hold boxes, which only its lines place.
        _ if cinfo.children.is_empty() || cinfo.has_text => None,
        Display::Block
            if depth + 1 < cold.depth()
                && !cold.is_declined(ch, || child_space.fixed[1].is_some()) =>
        {
            let saved = core::mem::replace(&mut cold.prev, child_prev);
            let mark = cold.obs_mark();
            let res =
                try_answer_cold_block_inner(child, child_space, None, ctx, cold, budget, depth + 1);
            cold.prev = saved;
            if res.is_none() {
                // The run that it recorded its children in does not end.
                cold.truncate_obs(mark);
            }
            let transient = cold.take_transient_decline();
            if res.is_none()
                && !transient
                && child_space.available[0] != Available::MinContent
                && child_space.available[1] != Available::MinContent
            {
                cold.mark_declined(ch);
            }
            if transient {
                cold.mark_transient_decline();
            }
            res.map(|id| (id, cold.last_serial()))
        }
        Display::Flex | Display::Grid | Display::GridLanes => {
            cold.ask_child(ctx, child, child_space, child_prev, depth, budget)
        }
        _ => None,
    };
    let (cid, run) = cold.or_general(child, child_space, solved, depth, budget)?;
    Some((cid, run, ctx.arena.read_open_child(cid, cinfo.style)?))
}

/// Sizes and publishes a leaf or an empty box, and returns its run.
#[inline(never)]
fn solve_childless(
    (ch, cinfo, source): (NodeKey, &NodeInfo<'_>, Source<'_>),
    space: &ConstraintSpace,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
) -> Option<(FragmentId, u64, ChildSummary)> {
    let tree = ctx.tree;
    let calc = tree.calc_table();
    let cs = cinfo.style;
    let mut child = ChildSummary::default();
    let mut padding = LayoutSides::default();
    if let Some(src) = source {
        let (mut edges, mut top) = ([Z; 2], Z);
        // No leaf on this path has a gutter.
        if !cinfo.has_no_edges() {
            padding = paddings(cs, space.padding_basis(), calc).ok()?;
            let inset = cs.padding_edge_inset();
            top = padding.top + inset.top;
            edges = [
                padding.left + padding.right + inset.left + inset.right,
                top + padding.bottom + inset.bottom,
            ];
        }
        let ([width, height], baseline, proof) = measure_simple_leaf(
            tree,
            (ch, cinfo),
            src.as_ref(),
            space,
            edges,
            cold.leaf_memos,
        )?;
        let baseline = baseline.map(|b| leaf_baseline(tree, ch, height, top, b));
        child.size = LayoutSize { width, height };
        child.baselines = Baselines {
            first: baseline,
            last: baseline,
        };
        child.proof = proof;
    } else {
        // Given tracks are content, also where they set only the least width that a ratio gives.
        if has_tracks(cs).contains(&true) {
            return None;
        }
        let metrics = Metrics::new(cs, space, calc).ok()?;
        padding = metrics.padding;
        child.size = LayoutSize {
            width: metrics.used(0, Z),
            height: metrics.used(1, Z),
        };
        child.proof = metrics.block_proof(child.size.height);
        child.bfc_block_offset = (cs.display == Display::Block)
            .then(|| space.bfc_offset.map_or(sum(space.margin_strut), |p| p.y));
        child.self_collapsing = !space.new_formatting_context && metrics.empty();
    }
    child.overflow = border_box(child.size);
    let id = if child.self_collapsing {
        child.end_margin_strut = space.margin_strut;
        let fragment = Fragment {
            node: ch,
            size: child.size,
            padding,
            border: cs.border,
            overflow: child.overflow,
            bfc_block_offset: child.bfc_block_offset,
            self_collapsing: true,
            end_margin_strut: child.end_margin_strut,
            proof: child.proof,
            ..Default::default()
        };
        ctx.arena.insert_box(None, space, cinfo, fragment)
    } else {
        ctx.arena.insert_childless(
            (ch, cinfo),
            space,
            child.size,
            padding,
            child.baselines,
            child.bfc_block_offset,
            child.proof,
        )
    };
    cold.show_lines(ctx, (ch, cinfo), id, &mut child.overflow);
    Some((id, cold.alloc_serial(), child))
}
