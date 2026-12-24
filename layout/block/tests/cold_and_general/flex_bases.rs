//! Flex base sizes, against the browsers' boxes.
use super::*;

/// A percentage minimum is no part of an item's flex base size. The first item is held at its
/// minimum before the others shrink, so the label and the last item share the overflow. The
/// numbers are Chromium's and Firefox's.
#[test]
fn a_percentage_minimum_height_is_not_an_items_base() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.size[1] = px(93.);
    let mut held = style(Display::Block);
    held.min_size[1] = LengthValue::Percent(1.);
    let mut label = style(Display::Block);
    label.padding = [px(6.), px(0.), px(6.), px(0.)];
    let mut clipped = style(Display::Block);
    clipped.flex_shrink = 0.5;
    clipped.margin[0] = px(7.);
    clipped.overflow = [Overflow::Hidden; 2];
    let mut content = style(Display::Block);
    content.size[1] = px(48.);
    assert_boxes(
        node(
            column,
            vec![
                node(held, vec![]),
                text(label),
                node(clipped, vec![node(content, vec![])]),
            ],
        ),
        &[
            [0., 0., 320., 93.],
            [0., 0., 320., 93.],
            [0., 93., 320., 28.],
            [0., 128., 320., 0.],
            [0., 0., 320., 48.],
        ],
    );
}

/// A percentage limit counts no repeated rows in a grid's flex base size, and one in pixels does.
/// The numbers are Chromium's, and for the percentages Firefox's too.
#[test]
fn a_percentage_limit_repeats_no_rows_in_an_items_base() {
    let rows = |limit: fn(&mut BoxStyle), height: f32, item: f32| {
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.size[1] = px(154.);
        let mut grid = style(Display::Grid);
        limit(&mut grid);
        grid.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::Length(px(20.))],
            fit: false,
        });
        let mut spanning = style(Display::Block);
        spanning.grid_item.placement[1][0] = GridLine::Span(2);
        assert_boxes(
            node(column, vec![node(grid, vec![node(spanning, vec![])])]),
            &[
                [0., 0., 320., 154.],
                [0., 0., 320., height],
                [0., 0., 320., item],
            ],
        );
    };
    rows(
        |grid| grid.max_size[1] = LengthValue::Percent(0.25),
        20.,
        20.,
    );
    rows(
        |grid| grid.max_size[1] = LengthValue::Percent(0.5),
        20.,
        20.,
    );
    rows(
        |grid| grid.min_size[1] = LengthValue::Percent(0.5),
        77.,
        40.,
    );
    rows(|grid| grid.max_size[1] = px(50.), 40., 40.);
    rows(|grid| grid.min_size[1] = px(77.), 80., 40.);
}

/// The item measured for its automatic minimum has the height it was given, which a
/// percentage of a child reads, as in Chromium. Firefox reads it as `auto` there, which gives
/// the second pair 80 and 20.
#[test]
fn a_percentage_height_reads_an_orthogonal_items_own_height() {
    for (part, item, child) in [(0.5, 80., 10.), (1., 100., 40.)] {
        let mut row = style(Display::Flex);
        row.writing.mode = WritingMode::VerticalRl;
        row.size = [px(100.), px(200.)];
        row.align_items = AlignItems::Baseline;
        let mut block = style(Display::Block);
        block.size = [px(160.), px(40.)];
        block.margin = [LengthValue::Percent(0.1); 4];
        block.padding = [LengthValue::Percent(0.3); 4];
        let mut inner = style(Display::Block);
        inner.size = [px(10.), LengthValue::Percent(part)];
        let block = node(block, vec![node(inner, vec![])]);
        assert_boxes(
            node(style(Display::Block), vec![node(row, vec![block])]),
            &[
                [0., 0., 320., 100.],
                [0., 0., 200., 100.],
                [-30., 10., 220., item],
                [30., 30., 10., child],
            ],
        );
    }
}

/// In a column the same percentage counts as `auto`. The boxes are those of Chromium and Firefox.
#[test]
fn a_percentage_height_counts_as_auto_in_a_columns_item() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.size = [px(200.), px(100.)];
    let mut block = style(Display::Block);
    block.size[1] = px(40.);
    block.margin = [px(20.), px(0.), px(20.), px(0.)];
    block.padding = [px(30.), px(0.), px(30.), px(0.)];
    let mut inner = style(Display::Block);
    inner.size = [px(10.), LengthValue::Percent(1.)];
    let block = node(block, vec![node(inner, vec![])]);
    assert_boxes(
        node(style(Display::Block), vec![node(column, vec![block])]),
        &[
            [0., 0., 320., 100.],
            [0., 0., 200., 100.],
            [0., 20., 200., 60.],
            [0., 30., 10., 0.],
        ],
    );
}

/// An empty box that declares columns is as wide as they and their gap. The width is that of Chromium and
/// Firefox.
#[test]
fn an_empty_box_supplies_the_width_of_its_columns() {
    let mut columns = style(Display::Block);
    columns.padding[3] = px(1.);
    let declared = columns.column_style_mut();
    declared.count = std::num::NonZeroU16::new(2);
    declared.width = Some(units(49));
    declared.gap = px(10.);
    let block = node(style(Display::Block), vec![node(columns, vec![])]);
    assert_boxes(
        node(style(Display::Flex), vec![block]),
        &[[0., 0., 320., 0.], [0., 0., 109., 0.], [0., 0., 109., 0.]],
    );
}
