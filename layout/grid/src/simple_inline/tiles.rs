//! Square tiles in columns of one size, as in a grid of photos.
use super::support::PlacedGridItem;
use crate::geometry::*;
use exact_layout::*;

/// Whether an item is a square as wide as its column, with its padding and border and no margin.
/// Content can make it higher. An image does not stretch to its row, and so takes no width from it.
#[cold]
pub(super) fn is_square_tile(style: &BoxStyle, calc: &CalcTable) -> bool {
    matches!(style.display, Display::Block | Display::Flex)
        && style.aspect_ratio == Some(AspectRatio::new(1., 1.))
        && !style.leaf_sizing.is_replaced()
        && (style.size[0] == LengthValue::Percent(1.) || style.size[0].is_auto())
        && style.size[1].is_auto()
        && [style.min_size, style.max_size] == [[LengthValue::Auto; 2]; 2]
        && !style.has_gutter()
        && all_zero_edges(&style.margin)
        && (has_no_edges(style) || holds_edges(style, calc))
}

#[inline]
pub(super) fn has_no_edges(style: &BoxStyle) -> bool {
    all_zero_edges(&style.padding) && style.border == LayoutSides::default()
}

/// Whether a square is one with its padding and border. The ratio is that of the box which
/// `box-sizing` names (CSS Sizing 4 §5.1).
fn holds_edges(style: &BoxStyle, calc: &CalcTable) -> bool {
    style.box_sizing == BoxSizing::BorderBox
        || !style.padding.iter().any(|edge| edge.reads_basis(calc))
            && box_edges(style, None, calc).is_ok_and(|[across, down]| across == down)
}

/// Whether a grid has columns of one flexible size, and rows as high as their items.
pub(super) fn has_equal_columns(grid: &BoxStyle) -> bool {
    matches!(grid.grid.columns.first(), Some(GridTrackSize::Fr(_))) && repeats_one_column(grid)
}

/// Whether the columns of a grid have one size, and its rows are as high as their items.
fn repeats_one_column(grid: &BoxStyle) -> bool {
    let columns = &grid.grid.columns;
    columns.iter().all(|column| *column == columns[0])
        && grid.grid.rows.is_empty()
        && grid.grid_container.auto_tracks[1].is_empty()
}

/// Whether square tiles that take their width from the row (CSS Grid 2 §12.1, step 3) fill all rows.
/// A last row that is not full would keep the height it has in the first columns.
pub(super) fn tiles_fill_rows(
    tree: &dyn LayoutTree,
    items: &[PlacedGridItem],
    columns: usize,
) -> bool {
    let is_next_tile = |(i, it): (usize, &PlacedGridItem)| {
        let style = tree.style(it.node);
        (usize::from(it.row), usize::from(it.col_start)) == (i / columns, i % columns)
            && it.align[1].0 == AlignSelf::Normal
            && style.automatic_content_minimum(0)
            && is_square_tile(style, tree.calc_table())
    };
    items.len() % columns == 0 && items.iter().enumerate().all(is_next_tile)
}

/// The width that equal columns take from square tiles, while a grid that holds nothing else is asked
/// for its own. Empty tiles take none. With texts in them, a column that starts at a length is as
/// wide as the widest text, or as the highest where that is more, since every tile takes its width
/// from its row (CSS Grid 2 §12.1, step 3). Where a tile stands, and so its `order`, changes nothing.
///
/// `None` for other grids, and where a box gives the grid a height, which its rows would share and
/// the tiles would take their width from. A column asks for the width at such a height, unless it
/// lays the grid out at one width.
#[cold]
#[inline(never)]
pub(super) fn tiles_width(
    ctx: &StepContext<'_>,
    grid: &BoxStyle,
    kids: &[NodeKey],
    input: &IntrinsicInput,
    column: &crate::tracks::Track,
    cold: &mut ColdContext<'_>,
) -> Option<LayoutUnit> {
    use crate::tracks::Breadth;
    let tree = ctx.tree;
    let gets_height = [grid.size[1], grid.min_size[1]] != [LengthValue::Auto; 2]
        || input.definite_block.is_some()
        || (tree.parent(ctx.node))
            .is_some_and(|parent| grid.may_get_height_from(tree.style(parent)));
    if gets_height || !matches!(column.max, Breadth::Flex(_)) || !repeats_one_column(grid) {
        return None;
    }
    let mut widest = LayoutUnit::ZERO;
    for &child in kids {
        let info = tree.node_info(child);
        let style = info.style;
        if style.display == Display::None {
            continue;
        }
        if !is_square_tile(style, tree.calc_table())
            || !has_no_edges(style)
            || !super::plain_item(&info)
            || style.grid_item.placement != GridItemStyle::default().placement
            || !info.children.is_empty()
        {
            return None;
        }
        if !info.has_leaf {
            continue;
        }
        let source = tree.leaf_source(child).flatten()?.as_ref();
        if !matches!(column.min, Breadth::Fixed(_))
            || !cold.has_builtin_leaf()
            || !is_simple_leaf(style, source)
            || tree.text_style(child).properties.is_some()
            || item_alignment(grid, style, 1).0 != AlignSelf::Normal
        {
            return None;
        }
        let text = measure_leaf_natural(tree, child, source, input.env, cold.leaf_memos);
        let (_, width, height, _) = text.ok()??;
        let height = Some(height).filter(|_| style.automatic_content_minimum(1));
        widest = widest.max(width).max(height.unwrap_or_default());
    }
    Some(widest)
}
