//! Reuse of an item's natural height after the parent assigns its block size.
#[cfg(exact_core_no_std)]
use crate::no_std_prelude::*;
use crate::*;
use core::cell::Cell;

/// The natural-height probe has no row basis. Stretch sizes and limits
/// depend on that basis in the same way as percentages.
pub fn row_basis_independent(deps: &SubtreeDeps) -> bool {
    deps.percentage[1] == 0 && deps.calc[1] == 0
}

/// Whether the rows of a grid give what is in them the same height before and after that of the
/// grid is definite, while its width stays. Flexible rows never do for a caller that is not
/// `flexible`. For others they do unless they take less than a whole share, but see
/// [`shares_minimum`].
pub(crate) fn keeps_rows(s: &BoxStyle, flexible: bool, calc: &CalcTable) -> bool {
    s.grid_container.auto_repeat[1].is_none()
        && !s.gap[1].reads_basis(calc)
        && (s.grid.rows.iter().chain(&s.grid_container.auto_tracks[1]))
            .all(|track| row_track_independent(track, flexible, calc))
}

/// Whether flexible rows can share a minimum height of the grid. They are as high as before once
/// the height of the grid is given, but only then do they give a ratio in them a width, or a
/// wrapping column the height that sets how many lines wide it is.
fn shares_minimum(s: &BoxStyle) -> bool {
    let flexible = |track: &GridTrackSize| match track {
        GridTrackSize::Fr(_) => true,
        GridTrackSize::MinMax(pair) => matches!(pair.1, GridTrackSize::Fr(_)),
        _ => false,
    };
    !s.min_size[1].is_auto()
        && !s.min_size[1].is_zero_px()
        && (s.grid.rows.iter().chain(&s.grid_container.auto_tracks[1])).any(flexible)
}

fn row_track_independent(track: &GridTrackSize, flexible: bool, calc: &CalcTable) -> bool {
    match track {
        GridTrackSize::Auto | GridTrackSize::MinContent | GridTrackSize::MaxContent => true,
        GridTrackSize::Length(v) | GridTrackSize::FitContent(v) => !v.reads_basis(calc),
        GridTrackSize::MinLength([a, b]) => !a.reads_basis(calc) && !b.reads_basis(calc),
        GridTrackSize::MinMax(pair) => {
            row_track_independent(&pair.0, flexible, calc)
                && row_track_independent(&pair.1, flexible, calc)
        }
        GridTrackSize::Fr(share) => flexible && *share >= 1.,
    }
}

#[inline(always)]
fn automatic_height(s: &BoxStyle, calc: &CalcTable, allow_fixed_min: bool) -> bool {
    s.aspect_ratio.is_none()
        && s.size[1].is_auto()
        && (min_block_is_zero_or_unresolved(s, calc)
            || (allow_fixed_min
                && matches!(resolve_minimum(s.min_size[1], None, calc), Ok(Some(v)) if v >= LayoutUnit::ZERO)))
        && s.max_size[1].is_auto()
}

#[inline]
fn length_reads_block(l: LengthValue, calc: &CalcTable) -> bool {
    !l.is_auto() && !l.is_nonneg_finite_px() && (l.reads_basis(calc) || l.is_stretch())
}

fn track_reads_block(track: &GridTrackSize, calc: &CalcTable) -> bool {
    match track {
        GridTrackSize::Length(l) | GridTrackSize::FitContent(l) => length_reads_block(*l, calc),
        GridTrackSize::MinLength([a, b]) => {
            length_reads_block(*a, calc) || length_reads_block(*b, calc)
        }
        GridTrackSize::MinMax(pair) => {
            track_reads_block(&pair.0, calc) || track_reads_block(&pair.1, calc)
        }
        _ => false,
    }
}

/// Whether a box in `node`'s subtree can resolve a percentage or calc length along `axis`.
/// The summary counts a `flex-basis` along the item's own direction and not its parent's,
/// so an item of a column can read a height that the summary counts as a width.
pub fn may_read_basis(tree: &dyn LayoutTree, node: NodeKey, axis: usize) -> bool {
    info_may_read_basis(&tree.node_info(node), axis)
}

#[inline]
pub fn info_may_read_basis(info: &NodeInfo<'_>, axis: usize) -> bool {
    info.deps.reads_basis(axis, false) || axis == 1 && may_hold_column_basis(info)
}

/// Whether a percentage that the summary counts as a width can be the `flex-basis` of a
/// column's item.
pub fn may_hold_column_basis(info: &NodeInfo<'_>) -> bool {
    info.deps.reads_basis(0, false) && info.hints.unproven_natural_height != 0
}

/// Whether a box in `node` has a length that is a percentage of a height, such as the `flex-basis`
/// of a column's item.
pub fn holds_percentage_height(tree: &dyn LayoutTree, node: NodeKey) -> bool {
    let info = tree.node_info(node);
    let s = info.style;
    let column =
        s.flex_direction.is_column() && matches!(s.display, Display::Flex | Display::InlineFlex);
    info.children.iter().any(|&child| {
        let info = tree.node_info(child);
        info.deps.reads_basis(1, false)
            || column && info.style.flex_basis.reads_basis(tree.calc_table())
            || may_hold_column_basis(&info) && holds_percentage_height(tree, child)
    })
}

/// Whether an item of a column asks for the space its siblings leave, from a basis of `0%`. The
/// only growing one takes it whether that basis is its content height or zero.
pub fn fills_column(s: &BoxStyle, calc: &CalcTable) -> bool {
    s.flex_grow >= 1.
        && s.flex_basis.is_percentage()
        && resolve_length(s.flex_basis, Some(LayoutUnit::MAX), calc) == Ok(Some(LayoutUnit::ZERO))
}

/// Whether the only item of a column that is as tall as its content (`keeps_item_full`) has the
/// same height from its `height: 100%` or `min-height: 100%` as without it, and nothing else of it
/// reads the column's.
pub fn is_full_height(s: &BoxStyle) -> bool {
    let full = |v: LengthValue| v == LengthValue::Percent(1.);
    let given = |v: &LengthValue| v.is_auto() || v.is_nonneg_finite_px();
    let no_edges = s.padding[0].is_zero_px()
        && s.padding[2].is_zero_px()
        && [s.border.top, s.border.bottom] == [LayoutUnit::ZERO; 2];
    (full(s.size[1]) && given(&s.min_size[1]) || s.size[1].is_auto() && full(s.min_size[1]))
        && matches!(s.display, Display::Block | Display::Flex)
        && s.flex_wrap == FlexWrap::Nowrap
        && s.aspect_ratio.is_none()
        && [s.flex_basis, s.max_size[1]] == [LengthValue::Auto; 2]
        && [&s.gap[1], &s.inset[0], &s.inset[2]].into_iter().all(given)
        && s.margin[0].is_zero_px()
        && s.margin[2].is_zero_px()
        && (s.box_sizing == BoxSizing::BorderBox || no_edges)
}

/// Whether nothing makes the column `s` taller than its content: one that grows in its own
/// column can be.
pub fn keeps_item_full(s: &BoxStyle) -> bool {
    s.flex_grow == 0. && (s.min_size[1].is_auto() || s.min_size[1].is_zero_px())
}

/// Whether the height of `s`, which is no column, once definite, is that of the items it stretches
/// (CSS Flexbox 1 §9.8), so that a ratio can give one another width. The items of a wrapping row are
/// as high as their line.
pub fn gives_items_height(s: &BoxStyle) -> bool {
    match s.display {
        Display::Block | Display::InlineBlock => false,
        Display::Flex | Display::InlineFlex => s.flex_wrap == FlexWrap::Nowrap,
        _ => true,
    }
}

/// Whether a box in `node`, or its own gap, reads its size on `axis`: laid out at its content's
/// size, it can then change once that is given. `same_height`: nothing made it higher or lower than
/// its content. What lies deeper than 32 levels counts as a reader. `arena` keeps what the search
/// asks of the rows in it.
pub fn reads_percent_inside(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    (node, info): (NodeKey, &NodeInfo<'_>),
    axis: usize,
    same_height: bool,
) -> bool {
    reads_percent_within(tree, arena, (node, info), axis, same_height, 32)
}

fn reads_percent_within(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    (node, info): (NodeKey, &NodeInfo<'_>),
    axis: usize,
    same_height: bool,
    levels: u8,
) -> bool {
    let (node_s, children, has_text) = (info.style, info.children, info.has_text);
    let calc = tree.calc_table();
    if node_s.gap[axis].reads_basis(calc) {
        return true;
    }
    // A percentage in a grid refers to a row, and the grid fitted its rows to the height it has.
    if axis == 1 && node_s.display == Display::Grid {
        return false;
    }
    let col_flex = axis == 1
        && matches!(node_s.display, Display::Flex | Display::InlineFlex)
        && node_s.flex_direction.is_column();
    // The only growing item of a line that does not overflow takes the space its siblings
    // leave, whether its `0%` basis is its content height or zero (CSS Flexbox 1 §9.7).
    let keeps_height = same_height && col_flex && node_s.flex_wrap == FlexWrap::Nowrap;
    // The item of a row is as high as its content or its line, and the child of a block as its
    // content. Neither changes where the box around it keeps its size. Widths are left out: to
    // count one as read costs at most a second layout.
    let ends = axis == 1 && !col_flex && matches!(node_s.display, Display::Block | Display::Flex);
    // A `contents` box can hold another that grows.
    let may_grow = |c| grows(tree, c) || tree.style(c).display == Display::Contents;
    let sole_grower = || children.iter().filter(|&&c| may_grow(c)).count() == 1;
    for &ch in children {
        // Without a reader in the summary, only the basis of a column's item can read a height.
        // It is then counted as a width.
        let info = tree.node_info(ch);
        let counted = info.deps.reads_basis(axis, false);
        if !counted
            && (axis == 0
                || !info.deps.reads_basis(0, false)
                || !col_flex && !may_hold_column_basis(&info))
        {
            continue;
        }
        let cs = info.style;
        // An absolute box resolves percentages against its containing block's final size.
        if cs.display == Display::None
            || matches!(cs.position, Position::Absolute | Position::Fixed)
        {
            continue;
        }
        // Its children are `node`'s own, and the search would not look at them as such.
        if cs.display == Display::Contents {
            return true;
        }
        let basis = col_flex && (cs.flex_basis.reads_basis(calc) || cs.flex_basis.is_stretch());
        let fills = basis && keeps_height && fills_column(cs, calc) && sole_grower();
        if basis && !fills {
            return true;
        }
        if !counted && (info.children.is_empty() || !may_hold_column_basis(&info)) {
            continue;
        }
        if cs.writing.mode != WritingMode::HorizontalTb {
            return true;
        }
        let in_flow = |s: &BoxStyle| s.display != Display::None && crate::in_flow(s);
        // Words of the column's own are an item beside it.
        let full = keeps_height
            && counted
            && !has_text
            && keeps_item_full(node_s)
            && is_full_height(cs)
            && children.iter().filter(|&&c| in_flow(tree.style(c))).count() == 1;
        let reads_itself = if !counted || full {
            false
        } else if fills {
            reads_block_basis_beside_height(cs, calc)
        } else if axis == 1 {
            own_reads_block_basis(cs, col_flex, calc)
        } else {
            let own = cs.dependencies(calc);
            own.percentage[0] != 0 || own.calc[0] != 0
        };
        if reads_itself {
            return true;
        }
        // A box whose width follows from a height can have another one once the row around it is
        // given its height. A block gives that only to percentages, and the lines of a wrapping row
        // stay as high as their items. A percentage in a span is of the block that the span is in.
        if ends
            && cs.display != Display::Inline
            && (info.hints.intrinsic_depends_on_block == 0 || !gives_items_height(node_s))
        {
            continue;
        }
        // A flex basis replaces the height of a column's item.
        if cs.size[axis].is_nonneg_finite_px()
            && (!col_flex || cs.flex_basis.is_auto())
            && matches!(
                cs.display,
                Display::Block | Display::Flex | Display::Grid | Display::GridLanes
            )
            && !cs.uses_ratio()
            && !matches!(cs.min_size[axis], LengthValue::Keyword(_))
            && !matches!(cs.max_size[axis], LengthValue::Keyword(_))
            && cs.flex_item_keywords == FlexItemKeywords::default()
        {
            continue;
        }
        // No sibling that shares the column's height reads it, so this one keeps its own.
        let same_height = keeps_height
            && (fills
                || full
                || cs.size[1].is_auto() && (cs.flex_basis.is_auto() || cs.flex_basis.is_zero_px()))
            && cs.max_size[1].is_auto();
        // The hint counts boxes that keep their width, too. A wrapping column does not once a
        // percentage gives it another height.
        let keeps_widths = || {
            ends && cs.display != Display::Inline
                && !stretches_a_ratio(tree, arena, node, true)
                && keep_that_none_changes(tree, arena, &Asked::default(), node)
        };
        if (levels == 0
            || reads_percent_within(tree, arena, (ch, &info), axis, same_height, levels - 1))
            && !keeps_widths()
        {
            return true;
        }
    }
    false
}

/// Whether an item grows in the line it stands in.
pub fn grows(tree: &dyn LayoutTree, item: NodeKey) -> bool {
    let s = tree.style(item);
    s.flex_grow > 0. && s.display != Display::None && in_flow(s)
}

/// Whether `s`'s own block-axis properties read its parent's block percentage/calc basis,
/// attributing `flex_basis` to the parent's main axis rather than `s.flex_direction`.
pub fn own_reads_block_basis(s: &BoxStyle, parent_col_flex: bool, calc: &CalcTable) -> bool {
    length_reads_block(s.size[1], calc)
        || parent_col_flex && length_reads_block(s.flex_basis, calc)
        || reads_block_basis_beside_height(s, calc)
}

/// The same without the height and the flex basis of `s`, for an item whose basis stands in for its
/// height ([`fills_column`]).
pub fn reads_block_basis_beside_height(s: &BoxStyle, calc: &CalcTable) -> bool {
    if s.resolved_deps.percentage[1] != 0 || s.resolved_deps.calc[1] != 0 {
        return true;
    }
    let [i0, i1] = if s.writing.mode == WritingMode::HorizontalTb {
        [s.inset[0], s.inset[2]]
    } else {
        [s.inset[1], s.inset[3]]
    };
    if length_reads_block(s.min_size[1], calc)
        || length_reads_block(s.max_size[1], calc)
        || length_reads_block(s.gap[1], calc)
        || length_reads_block(i0, calc)
        || length_reads_block(i1, calc)
    {
        return true;
    }
    if let GridFlowTolerance::Length(l) = s.grid_container.flow_tolerance {
        let row_lanes = s.grid.columns.is_empty()
            && s.grid_container.auto_repeat[0].is_none()
            && (!s.grid.rows.is_empty() || s.grid_container.auto_repeat[1].is_some());
        if !row_lanes && length_reads_block(l, calc) {
            return true;
        }
    }
    (!s.grid.rows.is_empty()
        || !s.grid_container.auto_tracks[1].is_empty()
        || s.grid_container.auto_repeat[1].is_some())
        && s.grid
            .rows
            .iter()
            .chain(&s.grid_container.auto_tracks[1])
            .chain(
                s.grid_container.auto_repeat[1]
                    .iter()
                    .flat_map(|r| &r.tracks),
            )
            .any(|t| track_reads_block(t, calc))
}

#[derive(Clone, Copy)]
enum Parent<'a> {
    /// With the tree's generation, under which answers are kept.
    Flex(&'a FragmentArena, Option<u64>),
    Grid(&'a FragmentArena),
}

impl Parent<'_> {
    fn cached(self, node: NodeKey) -> Option<bool> {
        match self {
            Self::Flex(arena, Some(gen)) => arena.natural_flag(node, gen, 0),
            _ => None,
        }
    }

    fn record(self, node: NodeKey, value: bool) {
        if let Self::Flex(arena, Some(gen)) = self {
            arena.set_natural_flag(node, gen, 0, value);
        }
    }
}

#[inline(never)]
pub fn natural_height_item(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    s: &BoxStyle,
) -> bool {
    let parent = Parent::Flex(arena, tree.natural_gen());
    reusable(tree, parent, node, s, false, false, 64)
}

/// Natural-height invariance for a column flex item. When `s` is inflexible
/// (`flex-grow: 0; flex-shrink: 0`), its own non-intrinsic `min-height`/`max-height`
/// bounds resolve identically in a single `Layout` pass with `ignore_own_bounds[1] = false`.
#[inline(never)]
pub fn natural_height_column_item(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    s: &BoxStyle,
    wide: bool,
    walk_budget: u16,
) -> bool {
    let inflexible = wide && s.flex_grow == 0. && s.flex_shrink == 0.;
    reusable(
        tree,
        Parent::Flex(arena, tree.natural_gen()),
        node,
        s,
        inflexible,
        wide,
        walk_budget,
    )
}

pub fn natural_grid_item(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    s: &BoxStyle,
) -> bool {
    reusable(tree, Parent::Grid(arena), node, s, false, false, 64)
}

pub(crate) fn style_natural_ok(s: &BoxStyle, calc: &CalcTable, deps: &SubtreeDeps) -> bool {
    matches!(s.display, Display::Block | Display::Flex)
        && !s.uses_intrinsic_keyword(0)
        && !s.uses_intrinsic_keyword(1)
        && (s.display != Display::Flex
            || s.flex_wrap == FlexWrap::Nowrap
            || !s.flex_direction.is_column())
        // Sticky displacement is projected from the accepted flow geometry.
        // Absolute descendants contained inside the subtree see the same containing
        // block when the measured height holds; escaping ones are refused via out_of_flow.
        && s.position != Position::Fixed
        && s.float == FloatSide::None
        && s.writing.mode == WritingMode::HorizontalTb
        && matches!(
            s.leaf_sizing,
            LeafSizing::Intrinsic | LeafSizing::BlockText | LeafSizing::Button
        )
        && !s.uses_ratio()
        && (s.size[1].is_auto() || s.size[1].is_nonneg_finite_px())
        && (s.min_size[1].is_auto() || s.min_size[1].is_nonneg_finite_px())
        && (s.max_size[1].is_auto() || s.max_size[1].is_nonneg_finite_px())
        && (s.flex_basis.is_auto() || s.flex_basis.is_nonneg_finite_px())
        && s.flex_item_keywords == FlexItemKeywords::default()
        && !s.has_gutter()
        && s.block.is_none()
        && deps.percentage[1] == 0
        && deps.calc[1] == 0
        && !s.gap[1].reads_basis(calc)
}

fn descendant_auto_height(s: &BoxStyle) -> bool {
    s.aspect_ratio.is_none()
        && s.size[1].is_auto()
        && (s.min_size[1].is_auto() || s.min_size[1].is_nonneg_finite_px())
        && (s.max_size[1].is_auto() || s.max_size[1].is_nonneg_finite_px())
}

#[inline(always)]
fn reusable(
    tree: &dyn LayoutTree,
    parent: Parent<'_>,
    node: NodeKey,
    s: &BoxStyle,
    allow_own_bounds: bool,
    wide: bool,
    walk_budget: u16,
) -> bool {
    let calc = tree.calc_table();
    let allow_min = matches!(parent, Parent::Grid(_)) && s.display != Display::Grid;
    let root_ok = if allow_own_bounds {
        s.aspect_ratio.is_none()
            && s.size[1].is_auto()
            && !s.has_intrinsic_bounds(1)
            && tree.deps(node).nan_lengths == 0
            && !s.gap[1].reads_basis(calc)
            && (s.display == Display::Flex
                || (s.display == Display::Block && s.align_content == AlignContent::Normal))
    } else {
        automatic_height(s, calc, allow_min)
    };
    if !root_ok {
        return false;
    }
    if !allow_own_bounds
        && matches!(
            s.position,
            Position::Static | Position::Relative | Position::Sticky
        )
        && tree.hints(node).unproven_natural_height == 0
    {
        return true;
    }
    if !allow_own_bounds && !wide {
        if let Some(result) = parent.cached(node) {
            return result;
        }
    }
    let result = s.writing.mode == WritingMode::HorizontalTb
        && if tree.has_measured_leaf(node) {
            !allow_own_bounds
                && tree
                    .leaf_source(node)
                    .flatten()
                    .is_some_and(|src| src.natural_block_is_final())
        } else {
            let mut budget = walk_budget;
            natural_box(
                tree,
                parent,
                node,
                s,
                12,
                &mut budget,
                allow_min,
                wide,
                true,
                false,
            )
        };
    if !allow_own_bounds && !wide {
        parent.record(node, result);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn natural_box(
    tree: &dyn LayoutTree,
    parent: Parent<'_>,
    node: NodeKey,
    s: &BoxStyle,
    depth: u8,
    budget: &mut u16,
    allow_min: bool,
    wide: bool,
    is_root: bool,
    parent_col_flex: bool,
) -> bool {
    let calc = tree.calc_table();
    if !matches!(s.position, Position::Static | Position::Relative)
        || s.float != FloatSide::None
        || s.writing.mode != WritingMode::HorizontalTb
        || (!is_root
            && !if wide {
                descendant_auto_height(s)
            } else {
                automatic_height(s, calc, allow_min)
            })
        || s.has_gutter()
        || s.block.is_some()
        || !tree.text(node).is_empty()
        || tree.text_style(node).properties.is_some()
    {
        return false;
    }
    if s.display == Display::Grid {
        // A row gives the grid a width that depends on the height of a column that breaks, or of
        // a box with a ratio.
        let (Parent::Flex(arena, _) | Parent::Grid(arena)) = parent;
        return !holds_wrapping_column(tree, arena, node)
            && !stretches_a_ratio(tree, arena, node, is_root)
            && row_basis_independent(tree.deps(node))
            && keeps_rows(s, false, calc);
    }
    let is_flex = s.display == Display::Flex
        && (s.flex_wrap == FlexWrap::Nowrap || !s.flex_direction.is_column());
    if depth == 0 || (s.display != Display::Block && !is_flex) {
        return false;
    }
    // A flex item must be independent of the block basis throughout its own
    // flow; fixed-height or contained positioned subtrees isolate their own.
    // A grid row can also reuse a fixed-height subtree that isolates it.
    let grid = matches!(parent, Parent::Grid(_));
    let children = tree.children(node);
    if s.gap[1].reads_basis(calc) {
        return false;
    }
    if !is_root && own_reads_block_basis(s, parent_col_flex, calc) {
        return false;
    }
    if children.is_empty() && !is_root && !row_basis_independent(tree.deps(node)) {
        return false;
    }
    if children.len() > usize::from(*budget) {
        return false;
    }
    *budget -= children.len() as u16;
    let col_flex = is_flex && s.flex_direction.is_column();
    for &c in children {
        let cs = tree.style(c);
        if cs.display == Display::None {
            continue;
        }
        if cs.float != FloatSide::None || cs.writing.mode != WritingMode::HorizontalTb {
            return false;
        }
        if cs.position == Position::Absolute {
            if s.position != Position::Relative
                || (grid
                    && (!row_basis_independent(tree.deps(c))
                        || !(tree.has_measured_leaf(c)
                            || (tree.children(c).is_empty() && tree.text(c).is_empty()))))
            {
                return false;
            }
            continue;
        }
        if !matches!(cs.position, Position::Static | Position::Relative) {
            return false;
        }
        // The offset of a relative box is a percentage of this box's height.
        if cs.position == Position::Relative
            && [cs.inset[0], cs.inset[2]]
                .iter()
                .any(|v| v.reads_basis(calc))
        {
            return false;
        }
        let col_px_basis = col_flex && cs.flex_basis.is_nonneg_finite_px();
        if col_flex && !cs.flex_basis.is_auto() && !col_px_basis {
            return false;
        }
        let fixed_block_isolated = !cs.uses_ratio()
            && (matches!(resolve_length(cs.size[1], None, calc), Ok(Some(v)) if v >= LayoutUnit::ZERO)
                // A wrapping column in it can still take its width from a percentage height.
                || (col_px_basis
                    && !cs.automatic_content_minimum(1)
                    && !cs.size[1].reads_basis(calc)))
            && !cs.min_size[1].reads_basis(calc)
            && !cs.max_size[1].reads_basis(calc)
            && !cs.uses_intrinsic_keyword(1)
            && !cs.uses_stretch(1)
            && cs.flex_item_keywords == FlexItemKeywords::default()
            && !cs.has_gutter()
            && cs.block.is_none()
            && matches!(cs.display, Display::Block | Display::Flex | Display::Grid);
        let child_ok = if tree.has_measured_leaf(c) {
            tree.leaf_source(c).flatten().is_some_and(|src| {
                !own_reads_block_basis(cs, col_flex, calc)
                    && !cs.uses_ratio()
                    && (cs.size[1].is_auto()
                        || matches!(resolve_length(cs.size[1], None, calc), Ok(Some(v)) if v >= LayoutUnit::ZERO))
                    && (cs.min_size[1].is_auto()
                        || if wide {
                            cs.min_size[1].is_nonneg_finite_px()
                        } else {
                            cs.min_size[1].is_zero_px()
                        })
                    && (cs.max_size[1].is_auto()
                        || (wide && cs.max_size[1].is_nonneg_finite_px()))
                    && (src.natural_block_is_final()
                        || cs.leaf_sizing.is_replaced() && cs.has_given_sizes())
            })
        } else if tree.children(c).is_empty() && tree.text(c).is_empty() {
            let cdeps = tree.deps(c);
            (row_basis_independent(cdeps) || (wide && !own_reads_block_basis(cs, col_flex, calc)))
                && (!grid || cdeps.available_block == 0)
                && !cs.has_gutter()
                && cs.block.is_none()
                && matches!(cs.display, Display::Block | Display::Flex | Display::Grid)
                && (!cs.uses_ratio()
                    || (col_flex
                        && !cs.size[0].is_auto()
                        && cs.size[1].is_auto()
                        && min_block_is_zero_or_unresolved(cs, calc)))
        } else if fixed_block_isolated {
            true
        } else if cs.size[1].is_auto() && tree.hints(c).unproven_natural_height == 0 {
            true
        } else if !if wide {
            descendant_auto_height(cs)
        } else {
            automatic_height(cs, calc, false)
        } {
            false
        } else if tree.hints(c).unproven_natural_height == 0
            // Cached for `c` as an item, whose own bounds its parent resolves. A grid's answer
            // can rest on a width that the box around both does not give it.
            || (cs.display != Display::Grid
                && parent.cached(c) == Some(true)
                && !own_reads_block_basis(cs, col_flex, calc))
        {
            true
        } else {
            let ok = natural_box(
                tree,
                parent,
                c,
                cs,
                depth - 1,
                budget,
                false,
                wide,
                false,
                col_flex,
            );
            // A failed nested walk may only have run out of its parent's budget.
            if ok && !wide {
                parent.record(c, true);
            }
            ok
        };
        if !child_ok {
            return false;
        }
    }
    true
}

/// Whether an item's margin can be negative. It can take a wrapping row's max-content sum
/// below the min-content width of its widest item, which bounds it, so the row's max-content
/// width then reads both.
pub fn has_negative_margin(tree: &dyn LayoutTree, items: &[NodeKey]) -> bool {
    items.iter().any(|&item| {
        !tree.style(item).margin.iter().all(|m| match m {
            LengthValue::Auto => true,
            LengthValue::Px(v) => *v >= 0.,
            _ => false,
        })
    })
}

pub fn in_flow(s: &BoxStyle) -> bool {
    !matches!(s.position, Position::Absolute | Position::Fixed)
}

#[inline]
pub fn wraps_as_column(s: &BoxStyle) -> bool {
    s.flex_wrap != FlexWrap::Nowrap
        && matches!(s.display, Display::Flex | Display::InlineFlex)
        && s.flex_direction.is_column()
}

/// Whether the lines of a wrapping column, measured while its percentages do not resolve,
/// can break elsewhere at the height it is given: by a percentage maximum or, as a percentage
/// minimum has it fit its content height again, at that height.
#[inline]
pub fn breaks_by_percentage(tree: &dyn LayoutTree, info: &NodeInfo<'_>, calc: &CalcTable) -> bool {
    let s = info.style;
    wraps_as_column(s)
        && (s.max_size[1].reads_basis(calc)
            || s.min_size[1].reads_basis(calc) && breaks_at_own_height(tree, info))
}

/// Whether a wrapping column can break at its own content height once that is definite. A
/// balanced column can, because a zero inner height puts each item on its own line.
fn breaks_at_own_height(tree: &dyn LayoutTree, info: &NodeInfo<'_>) -> bool {
    info.style.flex_wrap.is_balanced()
        || has_negative_margin(tree, info.children)
        || percentages_shorten_items(tree, info.children)
}

/// Whether [`breaks_at_own_height`] holds for a wrapping column in the flow of `node`, itself
/// included, or one has a box around it that is `capped` at a maximum height, or a maximum of its
/// own and is `in_row`: the row can shrink it, so that its line breaks under that maximum. A box
/// with more than 64 candidates counts as one that holds it.
fn finds_breaking_column(
    tree: &dyn LayoutTree,
    node: NodeKey,
    left: &mut u8,
    mut capped: bool,
    mut in_row: bool,
) -> bool {
    let info = tree.node_info(node);
    let s = info.style;
    // The hint includes every wrapping column.
    if info.hints.intrinsic_depends_on_block == 0 || s.display == Display::None {
        return false;
    }
    let own = !s.max_size[1].is_auto();
    if *left == 0
        || wraps_as_column(s) && (capped || in_row && own || breaks_at_own_height(tree, &info))
    {
        return true;
    }
    *left -= 1;
    capped |= own;
    in_row |=
        matches!(s.display, Display::Flex | Display::InlineFlex) && !s.flex_direction.is_column();
    let mut kids = info.children.iter();
    kids.any(|&ch| in_flow(tree.style(ch)) && finds_breaking_column(tree, ch, left, capped, in_row))
}

const WRAPPING_COLUMN_SLOT: u8 = 6;
const BREAKS_SLOT: u8 = 7;
const MAY_CHANGE_SLOT: u8 = 9;

/// Whether a wrapping column is in the flow of `node`, itself included. A search that finds none
/// keeps that for every box it looked into, so that all searches together look into each once.
pub fn holds_wrapping_column(tree: &dyn LayoutTree, arena: &FragmentArena, node: NodeKey) -> bool {
    const SLOT: u8 = WRAPPING_COLUMN_SLOT;
    // The hint includes every wrapping column.
    let can_hold = |node| {
        tree.hints(node).intrinsic_depends_on_block != 0
            && tree.style(node).display != Display::None
    };
    let find = || {
        let gen = tree.natural_gen();
        let mut boxes = Vec::with_capacity(64);
        boxes.push(node);
        let mut next = 0;
        while let Some(&node) = boxes.get(next) {
            next += 1;
            let info = tree.node_info(node);
            if wraps_as_column(info.style) {
                return true;
            }
            boxes.extend(info.children.iter().filter(|&&child| {
                let known = gen.and_then(|gen| arena.natural_flag(child, gen, SLOT));
                in_flow(tree.style(child)) && can_hold(child) && known != Some(false)
            }));
        }
        if let Some(gen) = gen {
            for &node in &boxes[1..] {
                arena.set_natural_flag(node, gen, SLOT, false);
            }
        }
        false
    };
    can_hold(node) && arena.known(tree, node, SLOT, find)
}

/// Whether [`breaks_at_own_height`] holds for a wrapping column in the flow of `node`.
#[inline(never)]
pub fn breaks_at_content_height(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
) -> bool {
    let find = || {
        let mut left = 64;
        // One that gave up has found none if the box holds no wrapping column at all.
        finds_breaking_column(tree, node, &mut left, false, false)
            && (left != 0 || holds_wrapping_column(tree, arena, node))
    };
    tree.hints(node).intrinsic_depends_on_block != 0 && arena.known(tree, node, BREAKS_SLOT, find)
}

/// Whether the height of `node`, once definite, can widen a box with a ratio in it, give the
/// percentage heights in one another base, give a grid more rows and so fewer columns, or give a
/// wrapping column in a grid another width (see [`shares_minimum`]). A row that does not wrap and a
/// grid pass their height on to an item that they stretch, a column to its rows and grids, and all
/// three, like a block, to a child whose own height reads it. With `laid_out`, in the layout of
/// `node`, where the widths of a grid and of the items of a row can be given ([`gives_width`]).
/// `arena` keeps the answers.
pub fn stretches_a_ratio(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    laid_out: bool,
) -> bool {
    let info = tree.node_info(node);
    let s = info.style;
    let flex = matches!(s.display, Display::Flex | Display::InlineFlex);
    let block = matches!(s.display, Display::Block | Display::InlineBlock);
    // The hint includes every ratio.
    if info.hints.intrinsic_depends_on_block == 0 || !flex && !block && !s.display.is_grid_like() {
        return false;
    }
    // A block gives its height only to percentages.
    if block && row_basis_independent(info.deps) {
        return false;
    }
    // Rows can give a ratio or a percentage in them another height, or fill the height in fewer
    // columns. While its content width is found, a grid can be lower than in its layout, and only a
    // height that is given stretches its automatic rows, so that percentages in a wrapping column
    // are of another height there.
    let widens_columns = || {
        holds_wrapping_column(tree, arena, node)
            && (shares_minimum(s) || holds_percentage_height(tree, node))
    };
    if !flex && !block && (!keeps_rows(s, true, tree.calc_table()) || widens_columns()) {
        return true;
    }
    // Only a row or a grid can ask for the content width of `node` at its height.
    let has_width =
        || laid_out && (tree.parent(node)).is_some_and(|parent| gives_width(tree.style(parent), s));
    // The rows of a grid give a ratio its width at either height.
    if s.display == Display::Grid && has_width() && !shares_minimum(s) {
        return false;
    }
    if info.children.is_empty() {
        return false;
    }
    let column = flex && s.flex_direction.is_column();
    let equal = core::cell::OnceCell::new();
    // An item keeps a width of its own, unless its flex basis or a minimum that follows its ratio
    // gives it another. A percentage or `stretch` gives none while the content width of `node` is
    // found.
    let keeps_width = |cs: &BoxStyle| {
        !cs.size[0].is_auto()
            && !cs.size[0].reads_basis(tree.calc_table())
            && !cs.uses_intrinsic_keyword(0)
            && !cs.uses_stretch(0)
            && !(flex
                && (!cs.flex_basis.is_auto()
                    || cs.flex_shrink != 0. && cs.automatic_content_minimum(0)))
    };
    // Percentages in the content take the height from the ratio, until the item is stretched to a
    // height that is given.
    let refills = |child: NodeKey, cs: &BoxStyle| {
        cs.aspect_ratio.is_some()
            && (tree.deps(child).reads_basis(1, false) || holds_percentage_height(tree, child))
    };
    let widens = |child: NodeKey, laid_out: bool| {
        let cs = tree.style(child);
        let ratio = || cs.aspect_ratio.is_some() || cs.leaf_sizing.is_replaced();
        let reads = || own_reads_block_basis(cs, column, tree.calc_table());
        let gets = if column || s.writing.mode.is_vertical() {
            !block && cs.size[1].is_auto_or_intrinsic()
        } else {
            // Unlike a row, a grid stretches an image only where a style says so.
            let normal = |cs: &BoxStyle| {
                let grid_only = [cs.grid_item.align_self, s.grid_container.align_items];
                cs.alignment_in(s) == AlignItems::Normal
                    && grid_only.into_iter().all(|a| {
                        a == GridAlignment::default()
                            || a == GridAlignment::Standard(AlignSelf::Normal)
                    })
            };
            gives_items_height(s)
                && cs.cross_alignment(s, 1).1
                && (flex || !cs.leaf_sizing.is_replaced() || !normal(cs))
        };
        // The item of a row has its width whatever height the row gives it.
        let is_given = || laid_out && flex && !column && gives_width(s, cs);
        in_flow(cs)
            && cs.display != Display::None
            && (gets || reads())
            && (ratio() && !keeps_width(cs) && (!column || reads()) && !is_given()
                || !column
                    && refills(child, cs)
                    && !(is_given() && *equal.get_or_init(|| has_equal_ratios(tree, &info)))
                || stretches_a_ratio(tree, arena, child, laid_out))
    };
    let find = |laid_out| {
        let slot = if laid_out { 13 } else { 8 };
        arena.known(tree, node, slot, || {
            (info.children.iter()).any(|&child| widens(child, laid_out))
        })
    };
    // Few boxes hold a ratio that a height could change at all.
    find(false) && !(has_width() && !find(true))
}

/// Whether the box `s`, laid out at a given width, gives `child` in its flow a width that follows
/// from no height in `child`.
fn gives_width(s: &BoxStyle, child: &BoxStyle) -> bool {
    use Display::{Block, Flex, Grid};
    let own = |v: LengthValue| v.is_nonneg_finite_px() || v.is_percentage();
    let is_row = !s.flex_direction.is_column();
    [s.writing.mode, child.writing.mode] == [WritingMode::HorizontalTb; 2]
        && matches!(child.display, Block | Flex | Grid)
        && match s.display {
            Block => {
                child.float == FloatSide::None
                    && !child.uses_intrinsic_keyword(0)
                    && !child.has_intrinsic_bounds(0)
            }
            Flex if is_row => {
                own(child.flex_basis)
                    && child.min_size[0].is_nonneg_finite_px()
                    && (child.max_size[0].is_auto() || own(child.max_size[0]))
                    && child.flex_item_keywords == FlexItemKeywords::default()
            }
            Flex => child.keeps_width_in_column(s),
            _ => false,
        }
}

/// Whether the boxes in the row of `info` all have the same ratio and take the same width, and
/// none is higher than that for its content. Each is then as high as the row, so a percentage in
/// one has the same height before the row is given its own and after. The basis replaces a width,
/// and only an item without a height is stretched.
fn has_equal_ratios(tree: &dyn LayoutTree, info: &NodeInfo<'_>) -> bool {
    let row = info.style;
    let mut items = (info.children.iter())
        .map(|&item| tree.style(item))
        .filter(|s| in_flow(s) && s.display != Display::None);
    let Some(first) = items.next() else {
        return true;
    };
    !info.has_text
        && (row.min_size[1].is_auto() || row.min_size[1].is_zero_px())
        && first.aspect_ratio.is_some()
        && first.min_size[1].is_nonneg_finite_px()
        && first.cross_alignment(row, 1).1
        && items.all(|s| {
            s.aspect_ratio == first.aspect_ratio
                && s.box_sizing == first.box_sizing
                && (s.flex_basis, s.flex_grow, s.flex_shrink)
                    == (first.flex_basis, first.flex_grow, first.flex_shrink)
                && (s.min_size, s.max_size) == (first.min_size, first.max_size)
                && (s.padding, s.border, s.margin) == (first.padding, first.border, first.margin)
                && s.cross_alignment(row, 1).1
        })
}

/// [`stretches_a_ratio`] in the layout of `node`. With `given_width`, the column around `node` has
/// given it its width, and a grid of a given width changes only with its rows.
pub fn widens_at_height(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    given_width: bool,
) -> bool {
    let s = tree.style(node);
    let settled = || keeps_rows(s, true, tree.calc_table()) && !shares_minimum(s);
    !(given_width && s.display == Display::Grid && settled())
        && stretches_a_ratio(tree, arena, node, true)
}

/// Whether a box of these styles is of a kind whose layout is known to stay at a height that is
/// given once it is laid out, but for what [`stretches_a_ratio`] and [`breaks_at_content_height`]
/// look for and for lengths that read that height. [`stretches_a_ratio`] does not look into a
/// span, so one stays only if nothing in it reads a height. Every other kind counts as one that
/// can change.
fn stays_at_its_height(s: &BoxStyle, deps: &SubtreeDeps) -> bool {
    use Display::*;
    let kind = match s.display {
        None | Block | InlineBlock | Flex | InlineFlex => true,
        Inline => row_basis_independent(deps),
        Grid | InlineGrid | GridLanes | InlineGridLanes => {
            s.grid_container.auto_repeat[1].is_none()
        }
        _ => false,
    };
    kind && s.writing.mode == WritingMode::HorizontalTb
        && s.block.is_none()
        && s.float == FloatSide::None
        && s.position != Position::Fixed
        && !s.uses_stretch(1)
        && s.flex_item_keywords == FlexItemKeywords::default()
        && !matches!(s.leaf_sizing, LeafSizing::Block { .. })
}

/// Whether the general solver may lay out `node`, or a box in it, in another way once its content
/// height is definite, for a reason that [`stands_at_content_height`] does not look for: `node` is
/// or holds a box that can change ([`stays_at_its_height`]), or a text with properties of its own.
/// `style_natural_ok` allows none of these.
pub(crate) fn may_change_at_content_height(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
) -> bool {
    let find = || {
        !stays_at_its_height(tree.style(node), tree.deps(node))
            || tree.text_style(node).properties.is_some()
            || (tree.children(node).iter())
                .any(|&child| may_change_at_content_height(tree, arena, child))
    };
    tree.hints(node).unproven_natural_height != 0 && arena.known(tree, node, MAY_CHANGE_SLOT, find)
}

/// The order in which [`keep_that_none_changes`] is asked. A box that is laid out again is asked
/// before those in it, most others after.
#[derive(Default)]
pub(crate) struct Asked {
    last: Cell<Option<NodeKey>>,
    /// The last answer was the parent's.
    inward: Cell<bool>,
}

/// Looks once for what [`breaks_at_content_height`] and [`may_change_at_content_height`] would each
/// look for in `node`, and if there is none of it keeps that as the answer of both. The search
/// passes over a box of which it is kept, so boxes asked from the inside out are each looked into
/// once. So are those asked from the outside in, each displayed in the flow of its parent: what is
/// kept of the parent answers for them. In a first layout, keeping the answers of every box costs
/// more than it saves. Returns whether there is none.
pub(crate) fn keep_that_none_changes(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    asked: &Asked,
    node: NodeKey,
) -> bool {
    const NONE: u32 =
        1 << (2 * WRAPPING_COLUMN_SLOT) | 1 << (2 * BREAKS_SLOT) | 1 << (2 * MAY_CHANGE_SLOT);
    #[inline]
    fn is_kept(arena: &FragmentArena, gen: u64, node: NodeKey) -> bool {
        arena.natural_bits(node, gen) & (NONE | NONE << 1) == NONE
    }
    /// Whether `node` is in the flow of `asked`, with every box around it displayed. The searches
    /// for a wrapping column find no other.
    fn flows(tree: &dyn LayoutTree, node: NodeKey, asked: NodeKey) -> bool {
        let style = tree.style(node);
        let around = || (tree.parent(node)).is_some_and(|node| flows(tree, node, asked));
        style.display != Display::None && (node == asked || in_flow(style) && around())
    }
    /// `of` is the asked box and the generation.
    fn none(
        tree: &dyn LayoutTree,
        arena: &FragmentArena,
        of: &(NodeKey, u64),
        node: NodeKey,
    ) -> bool {
        // The hints include all that is looked for.
        let hints = tree.hints(node);
        if hints.unproven_natural_height == 0 && hints.intrinsic_depends_on_block == 0 {
            return true;
        }
        let info = tree.node_info(node);
        if !info.children.is_empty() && is_kept(arena, of.1, node) {
            // Each compares what is kept with a new search.
            debug_assert!(
                !holds_wrapping_column(tree, arena, node)
                    && !breaks_at_content_height(tree, arena, node)
                    && !may_change_at_content_height(tree, arena, node)
            );
            return true;
        }
        !(wraps_as_column(info.style) && flows(tree, node, of.0))
            && stays_at_its_height(info.style, info.deps)
            && tree.text_style(node).properties.is_none()
            && (info.children.iter()).all(|&child| none(tree, arena, of, child))
    }
    let gen = tree.natural_gen().filter(|&gen| {
        let parent = tree.parent(node);
        let follows = parent == asked.last.replace(Some(node));
        let inward = follows || asked.inward.get();
        let covered = inward && parent.is_some_and(|parent| is_kept(arena, gen, parent));
        asked.inward.set(covered);
        debug_assert!(!covered || parent.is_some_and(|parent| flows(tree, node, parent)));
        covered || none(tree, arena, &(node, gen), node)
    });
    if let Some(gen) = gen {
        arena.set_natural_bits(node, gen, NONE, false);
    }
    gen.is_some()
}

#[cfg(test)]
#[path = "natural_tests.rs"]
mod tests;

/// Whether the content of `node`, laid out at its content height, is the same once that height
/// is definite. A box that keeps an item's layout at a height it then gives the item goes by
/// this, or by a rule such as [`natural_height_item`], which can keep more: this one also counts
/// a wrapping column in a box of fixed height. An edit inside the item asks this again.
#[inline]
pub fn stands_at_content_height(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
    given_width: bool,
) -> bool {
    tree.hints(node).intrinsic_depends_on_block == 0
        || !widens_at_height(tree, arena, node, given_width)
            && !breaks_at_content_height(tree, arena, node)
}

/// Whether the content width of `node` is the same whatever height it is given.
pub(crate) fn keeps_content_width(
    tree: &dyn LayoutTree,
    arena: &FragmentArena,
    node: NodeKey,
) -> bool {
    tree.hints(node).intrinsic_depends_on_block == 0
        || !may_read_basis(tree, node, 1)
            && !stretches_a_ratio(tree, arena, node, false)
            && !holds_wrapping_column(tree, arena, node)
            && !may_change_at_content_height(tree, arena, node)
        || passes_on_no_height(tree, arena, node)
}

/// Whether no item of the column `node` is given a height, or a basis for one, by the column's
/// own while its content width is found: that width is the widest item's, each at the height it
/// has by itself (CSS Flexbox 1 §9.9.2), before the column grows or shrinks any.
fn passes_on_no_height(tree: &dyn LayoutTree, arena: &FragmentArena, node: NodeKey) -> bool {
    let info = tree.node_info(node);
    let s = info.style;
    let plain = |s: &BoxStyle| s.writing == Writing::default() && s.block.is_none();
    let reads_none = |&item: &NodeKey| {
        let style = tree.style(item);
        let kind = matches!(
            style.display,
            Display::Block | Display::Flex | Display::Grid
        );
        !in_flow(style)
            || style.display == Display::None
            || kind && plain(style) && !own_reads_block_basis(style, true, tree.calc_table())
    };
    s.display == Display::Flex
        && s.flex_direction.is_column()
        && s.flex_wrap == FlexWrap::Nowrap
        && s.aspect_ratio.is_none()
        && plain(s)
        && arena.known(tree, node, 10, || info.children.iter().all(reads_none))
}

/// Whether an item can be shorter in its layout than while its content width is found, which
/// counts percentages as nothing. A minimum of its own can widen it. As in Chromium, an item
/// whose own width or maximum width is a percentage also counts where a box inside that gets less
/// than its content width, by a percentage or a flex basis, or grows from a width of its own, can
/// make another taller, or itself by a percentage padding. So does every item that is lower by a
/// ratio where it gets less than its content width. A margin of a negative percentage takes from
/// the height too.
pub fn percentages_shorten_items(tree: &dyn LayoutTree, items: &[NodeKey]) -> bool {
    /// `found`: a box that can get less than its content width or grow, and one whose height follows.
    fn squeezes(tree: &dyn LayoutTree, kids: &[NodeKey], found: &mut [bool; 2]) -> bool {
        let calc = tree.calc_table();
        kids.iter().any(|&ch| {
            let info = tree.node_info(ch);
            let s = info.style;
            let plain = matches!(s.display, Display::Block | Display::Flex | Display::None);
            found[0] |= !s.flex_basis.is_auto() || info_may_read_basis(&info, 0);
            found[0] |= s.flex_grow > 0. && !s.size[0].is_auto();
            found[1] |= info.has_leaf || info.has_text || !plain || s.flex_wrap != FlexWrap::Nowrap;
            let edges = [s.padding[0], s.padding[2], s.margin[0], s.margin[2]];
            found[1] |= edges.iter().any(|edge| edge.reads_basis(calc));
            *found == [true; 2] || squeezes(tree, info.children, found)
        })
    }
    /// Whether `node` is or holds an image or a box with a ratio.
    fn holds_a_ratio(tree: &dyn LayoutTree, node: NodeKey) -> bool {
        let info = tree.node_info(node);
        let s = info.style;
        let mut kids = info.children.iter();
        s.display != Display::None
            && (s.aspect_ratio.is_some()
                || s.leaf_sizing.is_replaced()
                || kids.any(|&ch| holds_a_ratio(tree, ch)))
    }
    let calc = tree.calc_table();
    items.len() > 1
        && items.iter().any(|&item| {
            let info = tree.node_info(item);
            let s = info.style;
            let shortens = |m: &LengthValue| match m {
                LengthValue::Percent(share) => *share < 0.,
                m => m.reads_basis(calc),
            };
            s.margin.iter().any(shortens)
                || s.min_size[0].reads_basis(calc)
                // The hint includes every ratio, and every image but one with a width in pixels.
                || (info.hints.intrinsic_depends_on_block != 0 || info_may_read_basis(&info, 0))
                    && holds_a_ratio(tree, item)
                // A text that shrinks to its box is lower at a smaller width.
                || (s.size[0].reads_basis(calc) || s.max_size[0].reads_basis(calc))
                    && (info.has_leaf || squeezes(tree, info.children, &mut [false; 2]))
        })
}
