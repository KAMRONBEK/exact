//! Flex base sizes, against the browsers' boxes.
use super::implicit_column::box_of;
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

/// The lines of a wrapping column break by the heights of its items. While the column's width
/// is found, an item with a percentage width is as wide as with `width: auto`: by its height
/// and ratio, but at least its longest word (CSS Sizing 3 §5.2.1).
#[test]
fn a_ratio_with_a_percentage_width_keeps_its_line_in_a_wrapping_column() {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let mut wrapping = column.clone();
    wrapping.flex_wrap = FlexWrap::Wrap;
    column.align_items = AlignItems::FlexStart;
    let auto = LengthValue::Auto;
    // With a height of its own, the column shrinks to the 70px around it.
    for (around, height, max, high, item_high) in [
        (auto, auto, px(100.), 54., 44.),
        (px(70.), px(100.), auto, 70., 24.),
    ] {
        column.size[1] = around;
        wrapping.size[1] = height;
        wrapping.max_size[1] = max;
        let mut item = style(Display::Block);
        item.size = [LengthValue::Percent(0.5), px(24.)];
        item.flex_basis = LengthValue::Percent(0.3);
        item.aspect_ratio = Some(AspectRatio::new(1., 2.));
        let items = vec![
            box_of(44., 10.),
            node(item, vec![text(style(Display::Block))]),
        ];
        assert_boxes(
            node(column.clone(), vec![node(wrapping.clone(), items)]),
            &[
                [0., 0., 320., high],
                [0., 0., 44., high],
                [0., 0., 44., 10.],
                [0., 10., 22., item_high],
                [0., 0., 22., 80.],
            ],
        );
    }
}

/// An item whose flex base size reaches its maximum has no automatic minimum to raise it. A
/// percentage is such a maximum only where it resolves: not while an absolute box finds its
/// width, nor in a column of automatic height. The boxes are Chromium's.
#[test]
fn a_maximum_that_the_base_reaches_leaves_the_minimum_out() {
    let percent = LengthValue::Percent;
    let flexed = |direction| BoxStyle {
        flex_direction: direction,
        ..style(Display::Flex)
    };
    let (row, column) = (FlexDirection::Row, FlexDirection::Column);
    // The basis and the maximum of an item are the same share.
    let item = |axis: usize, share: f32| {
        let mut item = style(Display::Block);
        item.flex_basis = percent(share);
        item.max_size[axis] = percent(share);
        item.flex_shrink = 0.;
        item
    };
    let shares = || [item(0, 0.583333), item(0, 0.416667)];
    let boxes = |container: BoxStyle, items: [BoxStyle; 2], boxes: [[f32; 4]; 3]| {
        let [container_box, first, last] = boxes;
        assert_boxes(
            node(
                style(Display::Block),
                vec![node(container, items.map(text).into())],
            ),
            &[[0., 0., 320., container_box[3]], container_box, first, last],
        );
    };
    let mut wrapping = flexed(row);
    wrapping.flex_wrap = FlexWrap::Wrap;
    boxes(
        wrapping.clone(),
        shares(),
        [
            [0., 0., 320., 32.],
            [0., 0., 186.65625, 32.],
            [186.65625, 0., 133.328125, 32.],
        ],
    );
    let padded = |mut item: BoxStyle| {
        item.padding = [px(0.), px(5.), px(0.), px(5.)];
        item
    };
    boxes(
        wrapping.clone(),
        shares().map(padded),
        [
            [0., 0., 320., 64.],
            [0., 0., 196.65625, 32.],
            [0., 32., 143.328125, 32.],
        ],
    );
    let [mut wide, narrow] = shares();
    wide.min_size[0] = px(200.);
    boxes(
        wrapping.clone(),
        [wide, narrow],
        [
            [0., 0., 320., 48.],
            [0., 0., 200., 16.],
            [0., 16., 133.328125, 32.],
        ],
    );
    let shrinking = |axis, share| BoxStyle {
        flex_shrink: 1.,
        ..item(axis, share)
    };
    boxes(
        flexed(row),
        [shrinking(0, 0.8), shrinking(0, 0.8)],
        [
            [0., 0., 320., 32.],
            [0., 0., 160., 32.],
            [160., 0., 160., 32.],
        ],
    );
    let halves = || [item(1, 0.5), shrinking(1, 0.5)];
    let mut tall = flexed(column);
    tall.size[1] = px(100.);
    boxes(
        tall,
        halves(),
        [
            [0., 0., 320., 100.],
            [0., 0., 320., 50.],
            [0., 50., 320., 50.],
        ],
    );
    boxes(
        flexed(column),
        halves(),
        [
            [0., 0., 320., 32.],
            [0., 0., 320., 16.],
            [0., 16., 320., 16.],
        ],
    );
    let mut around = style(Display::Block);
    around.position = Position::Absolute;
    let [first, last] = shares().map(text);
    assert_boxes(
        node(
            BoxStyle {
                position: Position::Relative,
                ..style(Display::Block)
            },
            vec![node(around, vec![node(wrapping, vec![first, last])])],
        ),
        &[
            [0., 0., 320., 0.],
            [0., 0., 320., 32.],
            [0., 0., 320., 32.],
            [0., 0., 186.65625, 32.],
            [186.65625, 0., 133.328125, 32.],
        ],
    );
}
