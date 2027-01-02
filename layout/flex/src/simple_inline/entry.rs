//! The cold flex path's entry: which questions it takes, and the container's own sizes.
use super::*;
use core::cell::OnceCell;
use exact_sort::SmallSort;

#[inline(never)]
pub(crate) fn try_answer_simple_flex(
    kind: &QuestionKind,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<Result<FrameAnswer, LayoutRefusal>> {
    #[cfg(debug_assertions)]
    if budget.flex_paths.is_some() {
        return None;
    }
    if ctx.provisional.is_some() || !cold.has_builtin(Solver::Flex) {
        return None;
    }
    if let QuestionKind::Intrinsic(input) = kind {
        if cold.recording_obs() {
            return None;
        }
        return crate::intrinsic::try_answer_simple_intrinsic(ctx.node, input, ctx, cold, budget)
            .map(|sizes| Ok(FrameAnswer::Intrinsic(sizes)));
    }
    if cold.is_declined(ctx.node, || gives_height(kind)) {
        return None;
    }
    let (QuestionKind::Layout(space) | QuestionKind::Measure(space)) = kind else {
        return None;
    };
    if cold.depth() == 0 {
        return None;
    }
    let id = solve_simple_flex(
        (ctx.node, &ctx.tree.node_info(ctx.node)),
        space,
        ctx.key,
        ctx,
        cold,
        budget,
        cold.depth(),
        None,
    )?;
    Some(Ok(FrameAnswer::Layout(id)))
}

/// `item`: the container as an item of the one around it, which has resolved its box for `space`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_simple_flex(
    (node, info): (NodeKey, &NodeInfo<'_>),
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    item: Option<&SimpleItem>,
) -> Option<FragmentId> {
    let tree = ctx.tree;
    let s = info.style;
    if !root_container_is_simple(info, space) {
        cold.note_misfit(node);
        return None;
    }
    if space.block_measurement_target().is_some()
        || space.fragmentainer.is_some()
        || space.exclusions.is_some()
        || space.orthogonal_flow
    {
        return None;
    }
    let kids = info.children;
    if kids.len() > MAX_VEC_INLINE_ITEMS {
        return None;
    }
    if let Some(pf) = cold.prev {
        if kids.len() >= 16 && !s.uses_ratio() {
            let mark = cold.obs_mark();
            let patched =
                try_patch_prev_flex(node, s, space, key, info, pf, ctx, cold, budget, depth);
            if patched.is_some() {
                return patched;
            }
            cold.truncate_obs(mark);
        }
    }
    let needed = (kids.len() as u32).saturating_mul(3).saturating_add(4);
    if budget.remaining < needed {
        cold.mark_transient_decline();
        return None;
    }
    let a = usize::from(s.flex_direction.is_column());
    let b = 1 - a;

    let allowed = support::allowed_solvers(cold);
    let (in_order, reordered) = (OnceCell::new(), OnceCell::new());
    let (mut info, mut allowed, mut again) = (info, allowed, cold.recording_obs());
    let valid = loop {
        let kids = info.children;
        let valid = validate_flex_children(tree, ctx.arena, node, s, a, kids, allowed, again);
        // In an edit, a box refused further on would have those around it lay out more in vain.
        if valid.is_some() || allowed & ALLOW_ORDER != 0 || cold.edits() {
            break valid;
        }
        cold_path();
        let Some(kids) = children_in_order(tree, kids) else {
            break None;
        };
        let children = in_order.get_or_init(|| kids);
        info = reordered.get_or_init(|| NodeInfo { children, ..*info });
        (allowed, again) = (allowed | ALLOW_ORDER, false);
    };
    let Some((
        mut sole_flex,
        visible_kids,
        abs_count,
        has_container,
        has_image,
        any_explicit_flex_basis,
    )) = valid
    else {
        cold.note_misfit(node);
        return None;
    };
    // A container with no in-flow item is sized by its own style alone.
    if visible_kids == 0 {
        let obs_mark = cold.obs_mark();
        let res = solve_abs_only_flex(
            (node, info),
            space,
            key,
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

    let calc = tree.calc_table();
    let mut bounds = SimpleBox::default();
    match item {
        Some(item) => bounds.take_item(item, s, space, calc),
        None => bounds.resolve_container(s, info.has_no_edges(), space, calc)?,
    }
    let c_edges = bounds.edges;
    let mut c_definite = [false; 2];
    let mut c_inner = [None; 2];
    for axis in 0..2 {
        let used = if let Some((size, definite)) = space.fixed[axis] {
            c_definite[axis] = definite.0;
            size
        } else if let Some(n) = bounds.size[axis].filter(|_| !space.ignore_own_size[axis]) {
            c_definite[axis] = true;
            bounds.clamp(axis, n)
        } else {
            continue;
        };
        c_inner[axis] = Some((used - c_edges[axis]).max(ZERO));
    }
    let mut fit_offer = None;
    if c_inner[0].is_none() {
        if let Available::Definite(offer) = space.available[0] {
            if space.ignore_own_size[0] {
                fit_offer = Some(offer);
            } else {
                c_inner[0] = Some(bounds.clamp(0, offer) - c_edges[0]);
                c_definite[0] = true;
            }
        }
    }
    let mut rises = false;
    if s.aspect_ratio.is_some() {
        let height;
        (height, rises) = over_ratio::height_by_ratio(node, space, &bounds, c_inner[0], ctx)?;
        if height.is_some() {
            (c_inner[1], c_definite[1]) = (height, true);
        }
        if rises && a == 1 {
            sole_flex = None;
        }
    }
    let height = c_inner[1].map(|_| Definite(c_definite[1]));
    let mut lines_break = false;
    if s.flex_wrap == FlexWrap::Wrap && a == 1 {
        cold_path();
        if !height_sets_lines(tree, info, bounds.size[1], height) {
            cold.note_misfit(node);
            return None;
        }
        // The gap counts only at a definite height.
        lines_break = c_inner[0].is_none() && s.gap[1].reads_basis(calc);
    }
    if bounds.max[1].is_some() && !c_definite[1] && holds_wrapping_column(tree, ctx.arena, node) {
        // The maximum can leave a column inside less than its content's height.
        lines_break = true;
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
    let item_basis = [
        c_inner[0],
        item_block_basis(s, space, c_inner[1].filter(|_| c_definite[1])),
    ];
    let c_gap = gaps(s, item_basis, calc).ok()?;
    if !(c_inner[a].is_some() && c_definite[a] && s.flex_wrap == FlexWrap::Nowrap) {
        sole_flex = None;
    }

    let metrics = ContainerMetrics {
        node,
        a,
        b,
        c_pad: bounds.padding,
        c_border: s.border,
        c_edges,
        c_min: bounds.min,
        c_max: bounds.max,
        c_inner,
        c_definite,
        fit_offer,
        col_max_content,
        c_gap,
        item_basis,
        sole_flex,
        abs_count,
        reads_height: info.hints.intrinsic_depends_on_block != 0,
        has_image,
        lines_break,
        rises,
    };
    let obs_mark = cold.obs_mark();
    macro_rules! run_buf {
        ($item:expr, $id:expr) => {
            solve_simple_flex_buf(
                || $item,
                || $id,
                node,
                info,
                space,
                key,
                ctx,
                cold,
                budget,
                depth,
                &metrics,
            )
        };
    }
    let res = match visible_kids {
        1..=2 => run_buf!([SimpleItem::EMPTY; 2], [None; 2]),
        3..=4 => run_buf!([SimpleItem::EMPTY; 4], [None; 4]),
        5..=8 => run_buf!([SimpleItem::EMPTY; 8], [None; 8]),
        9..=MAX_INLINE_ITEMS if depth >= 16 => run_buf!(
            [SimpleItem::EMPTY; MAX_INLINE_ITEMS],
            [None; MAX_INLINE_ITEMS]
        ),
        17..=32 if depth >= 40 => run_buf!([SimpleItem::EMPTY; 32], [None; 32]),
        _ => {
            cold_path();
            let ids = if has_container { visible_kids } else { 0 };
            run_buf!(vec![SimpleItem::EMPTY; visible_kids], vec![None; ids])
        }
    };
    if res.is_none() {
        cold_path();
        cold.truncate_obs(obs_mark);
    }
    res
}

/// The children as they are laid out and listed: items in their `order` (CSS Flexbox 1 §5.4), and
/// absolute boxes after them in document order. `None` if no item has an `order`.
#[cold]
fn children_in_order(tree: &dyn LayoutTree, kids: &[NodeKey]) -> Option<Vec<NodeKey>> {
    let place = |&ch: &NodeKey| {
        let s = tree.style(ch);
        (!in_flow(s), if in_flow(s) { s.order } else { 0 })
    };
    kids.iter().find(|ch| place(ch).1 != 0)?;
    let mut kids = kids.to_vec();
    kids.small_sort_by_key(place);
    Some(kids)
}

/// Solves a container with the buffers for its items in a frame of their own.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn solve_simple_flex_buf<I: AsMut<[SimpleItem]>, F: AsMut<[Option<FragmentId>]>>(
    items: impl FnOnce() -> I,
    ids: impl FnOnce() -> F,
    node: NodeKey,
    info: &NodeInfo<'_>,
    space: &ConstraintSpace,
    key: Option<(SpaceId, Epoch)>,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
    depth: u8,
    m: &ContainerMetrics,
) -> Option<FragmentId> {
    // Built apart, each is written in place. A pair of them would be copied.
    let mut items = items();
    let mut ids = ids();
    let mut guard = PrebuiltGuard::new(ctx.arena, ids.as_mut());
    let id = solve_simple_flex_items(
        node,
        info,
        space,
        key,
        ctx,
        cold,
        budget,
        depth,
        m,
        items.as_mut(),
        &mut guard,
    );
    if id.is_none() {
        // Its solved children stay for the solver that answers it.
        cold.keep_children(ctx.tree, guard.ids.iter().flatten().copied());
    }
    id
}

/// Whether the lines of a wrapping column follow from the height it is given, if any, and
/// from the one it asks for, `own`.
fn height_sets_lines(
    tree: &dyn LayoutTree,
    info: &NodeInfo<'_>,
    own: Option<U>,
    given: Option<Definite>,
) -> bool {
    match given {
        Some(Definite(true)) => true,
        // At its content's height it keeps the lines it had, though a negative margin can
        // make them overflow it on the way.
        Some(_) => !has_negative_margin(tree, info.children),
        // Without a maximum there is a single line, but the height it finds can break it.
        None => {
            own.is_none()
                && info.style.max_size[1].is_auto()
                && !percentages_shorten_items(tree, info.children)
        }
    }
}
