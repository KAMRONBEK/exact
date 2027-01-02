//! The leaves that the fast path measures.
use super::*;

/// Whether [`measure_simple_leaf`] can measure the leaf. An image is one only with both of its
/// sizes given: its natural size and ratio then decide nothing.
pub fn is_simple_leaf(style: &BoxStyle, source: &dyn MeasureLeaf) -> bool {
    match style.leaf_sizing {
        LeafSizing::Block { .. } => false,
        LeafSizing::Replaced { .. } => style.has_given_sizes() && !source.text_can_overflow(),
        _ => source.natural_block_is_final(),
    }
}

/// Whether the leaf is an image whose width its style gives, in lengths or percentages of the known
/// width around it, and whose height follows from its style or from that width. In block flow a
/// percentage of a height that is not known is `auto`.
#[cold]
pub fn is_image_in_flow(style: &BoxStyle, source: &dyn MeasureLeaf) -> bool {
    let given = |v: &LengthValue| v.is_nonneg_finite_px() || v.is_percentage();
    let mut all = [style.size, style.min_size, style.max_size]
        .into_iter()
        .flatten();
    style.leaf_sizing.is_replaced()
        && given(&style.size[0])
        && all.all(|v| v.is_auto() || given(&v))
        && !source.text_can_overflow()
}

/// [`is_image_in_flow`] without percentages of a height, from which a ratio would give the image a
/// natural width. The caller leaves out ratios.
pub fn is_image_of_given_width(style: &BoxStyle, source: &dyn MeasureLeaf) -> bool {
    let heights = [style.size[1], style.min_size[1], style.max_size[1]];
    !heights.iter().any(|v| v.is_percentage()) && is_image_in_flow(style, source)
}

/// The answer for an image with an automatic size, or a height that is a percentage of an unknown
/// one. The general solver has to find what the natural size of an image with two sizes decides.
#[cold]
#[inline(never)]
pub fn measure_open_image(
    s: &BoxStyle,
    src: &dyn MeasureLeaf,
    known: [Option<U>; 2],
    edges: [U; 2],
) -> Option<(U, U, U, Option<U>)> {
    let open = s.size.contains(&LengthValue::Auto) || s.size[1].is_percentage();
    if !s.leaf_sizing.is_replaced() || !open {
        return None;
    }
    let [w, h] = measure_image(s, src, known, edges)?;
    Some((w, w, h, None))
}

/// The content width of an image whose own width is a percentage without a basis: its natural
/// width, or the width that its height gives. A percentage of a height counts as `auto`: the caller
/// knows that there is none around it.
#[cold]
#[inline(never)]
pub fn natural_image_width(
    style: &BoxStyle,
    source: &dyn MeasureLeaf,
    calc: &CalcTable,
) -> Option<U> {
    // A limit to the height would limit the width by the ratio.
    if !is_image_in_flow(style, source)
        || [style.min_size[1], style.max_size[1]] != [LengthValue::Auto; 2]
        || style.limits_width_by_ratio()
    {
        return None;
    }
    let edges = box_edges(style, None, calc).ok()?;
    let height = resolve_length(style.size[1], None, calc).ok()?;
    let height = height.map(|v| style.specified_border_size(v, 1, edges[1]) - edges[1]);
    Some(measure_image(style, source, [None, height], edges)?[0])
}

/// Whether the leaf is an absolute image whose size follows from its style, its natural size and its
/// ratio alone. Percentages resolve against its containing block, whose size is known, and
/// [`BoxStyle::is_simple_absolute_but_for_alignment`] leaves out other keywords and ratios. A limit
/// to an open height would also limit an open width.
pub fn is_simple_absolute_image(style: &BoxStyle, source: &dyn MeasureLeaf) -> bool {
    let auto = [LengthValue::Auto; 2];
    style.leaf_sizing.is_replaced()
        && (!style.size.iter().all(|v| v.is_auto_or_intrinsic())
            || [style.min_size[1], style.max_size[1]] == auto)
        && !source.text_can_overflow()
}

/// Measure a horizontal leaf that [`is_simple_leaf`] accepts, or an image of given width. A leaf
/// with a ratio in its style needs a width of its own, and no limits to an automatic height.
/// The returned size includes the edges. The baseline is relative to the content.
#[inline(always)]
pub fn measure_simple_leaf(
    tree: &dyn LayoutTree,
    (node, info): (NodeKey, &NodeInfo<'_>),
    src: &dyn MeasureLeaf,
    space: &ConstraintSpace,
    edges: [U; 2],
    memos: &mut Pages<LeafMemo>,
) -> Option<([U; 2], Option<U>, HeightProof)> {
    if let (true, [Some((width, _)), None]) = (info.is_plain_text(), space.fixed) {
        let width = (width - edges[0]).max(ZERO);
        let leaf = (node, info.epoch);
        let (height, baseline) = measure_lines(tree, leaf, src, space.env, width, memos)?;
        let size = [width + edges[0], height + edges[1]];
        let answer = Some((size, baseline, HeightProof::Measured));
        debug_assert_eq!(
            answer,
            measure_sized_leaf(tree, node, src, space, edges, memos)
        );
        return answer;
    }
    measure_sized_leaf(tree, node, src, space, edges, memos)
}

/// The height and the baseline of a text in lines of `width`.
#[inline(never)]
fn measure_lines(
    tree: &dyn LayoutTree,
    leaf: (NodeKey, Epoch),
    src: &dyn MeasureLeaf,
    env: EnvRevision,
    width: U,
    memos: &mut Pages<LeafMemo>,
) -> Option<(U, Option<U>)> {
    let m = ask_memoized(tree, leaf, src, env, [Some(width), None], memos)?;
    Some((m.contributions[1].max_content, m.baseline))
}

/// [`measure_simple_leaf`] for any style.
#[inline(never)]
fn measure_sized_leaf(
    tree: &dyn LayoutTree,
    node: NodeKey,
    src: &dyn MeasureLeaf,
    space: &ConstraintSpace,
    edges: [U; 2],
    memos: &mut Pages<LeafMemo>,
) -> Option<([U; 2], Option<U>, HeightProof)> {
    let style = tree.style(node);
    if style.has_intrinsic_bounds(1) && !space.ignore_own_bounds[1] {
        return None;
    }
    let LeafConstraints { min, max, known } =
        LeafConstraints::new(style, space, edges, tree.calc_table(), false, None).ok()?;
    let mut measure = |sizes| measure_leaf_cached(tree, node, src, space.env, sizes, memos);
    let (_, natural_width, mut natural_height, mut baseline) = match measure(known) {
        Some(answer) => answer,
        None => measure_open_image(style, src, known, edges)?,
    };
    let clamp = |width: U| width.min(max[0]).max(min[0]);
    let mut width = clamp(natural_width);
    if width != natural_width {
        let known = [Some(width), known[1]];
        (_, _, natural_height, baseline) = match measure(known) {
            Some(answer) => answer,
            None => measure_open_image(style, src, known, edges)?,
        };
        // With both sizes open, the ratio gives the width again from the rounded height.
        if style.leaf_sizing.is_replaced() && style.size == [LengthValue::Auto; 2] {
            let known = [None, Some(natural_height)];
            width = clamp(measure_open_image(style, src, known, edges)?.1);
        }
    }
    let mut height = known[1].unwrap_or_else(|| natural_height.min(max[1]).max(min[1]));
    if known[1].is_none() && style.uses_ratio() && !style.leaf_sizing.is_replaced() {
        if let Some(ratio) = AspectRatio::preferred(style.aspect_ratio).ok()? {
            let border = style.transfer_border_size(ratio, edges, 1, width + edges[0]);
            let content = space.ratio_block_grows_to_content(style);
            let least = if content { natural_height } else { ZERO };
            height = (border - edges[1]).max(least);
        }
    }
    if known[1].is_none() && height != natural_height {
        baseline = measure([Some(width), Some(height)])?.3;
    }
    let proof = if known[1].is_some() && space.fixed[1].is_none_or(|(_, d)| d.0) {
        HeightProof::Definite
    } else {
        HeightProof::Measured
    };
    let baseline = if is_unread(tree, node, style) {
        Some(Baselines::UNREAD)
    } else {
        baseline
    };
    Some(([width + edges[0], height + edges[1]], baseline, proof))
}
