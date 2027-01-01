//! Items whose content sizes a grid's columns. The boxes are Chromium's and Firefox's.
use super::implicit_column::{assert_cold, assert_cold_with_flex, box_of};
use super::*;

/// A grid of 320px with `item` in its first column and a box of 30px in its second.
fn beside(tracks: [GridTrackSize; 2], item: Node) -> Node {
    let mut grid = style(Display::Grid);
    grid.grid.columns = tracks.into();
    node(grid, vec![item, box_of(30., 10.)])
}

/// A text in `depth` grids inside each other.
fn nested(depth: usize) -> Node {
    (0..depth).fold(text(style(Display::Block)), |inner, _| {
        node(style(Display::Grid), vec![inner])
    })
}

/// A percentage adds nothing to the column that it reads (CSS Sizing 3 §5.2.1). The two
/// columns share 90px of free space.
#[test]
fn a_percentage_is_of_a_column_sized_without_it() {
    let mut padded = style(Display::Grid);
    padded.padding = [0., 0.1, 0., 0.1].map(LengthValue::Percent);
    let mut half = style(Display::Block);
    half.size[0] = LengthValue::Percent(0.5);
    let mut apart = style(Display::Block);
    apart.margin = padded.padding;
    for (item, boxes) in [
        (padded, [[0., 0., 245., 32.], [24.5, 0., 196., 32.]]),
        (half, [[0., 0., 122.5, 32.], [0., 0., 122.5, 32.]]),
        (apart, [[24.5, 0., 196., 32.], [0., 0., 196., 32.]]),
    ] {
        let grid = || {
            let item = node(item.clone(), vec![text(style(Display::Block))]);
            beside([GridTrackSize::Auto, GridTrackSize::Auto], item)
        };
        assert_cold(&grid());
        let boxes = [&[[0., 0., 320., 32.]], &boxes[..], &[[245., 0., 30., 10.]]];
        assert_boxes(grid(), &boxes.concat());
    }
}

/// A percentage minimum is zero while the column is sized, and replaces the automatic one.
#[test]
fn a_percentage_minimum_does_not_hold_a_column_to_its_words() {
    for (track, minimum, width) in [
        (GridTrackSize::Auto, LengthValue::Percent(0.5), 24.),
        (GridTrackSize::Fr(1.), LengthValue::Percent(0.5), 24.),
        (GridTrackSize::Auto, LengthValue::Auto, 40.),
        (GridTrackSize::Fr(1.), LengthValue::Auto, 40.),
    ] {
        let grid = || {
            let mut grid = style(Display::Grid);
            grid.size[0] = px(24.);
            grid.grid.columns = vec![track.clone()];
            let mut item = style(Display::Block);
            item.min_size[0] = minimum;
            node(grid, vec![node(item, vec![text(style(Display::Block))])])
        };
        let inner = [0., 0., width, 80.];
        assert_boxes(grid(), &[[0., 0., 24., 80.], inner, inner]);
    }
}

#[test]
fn grids_inside_an_item_give_a_column_the_width_of_their_text() {
    for depth in [0, 1, 8] {
        for (first, second, width, height) in [
            (GridTrackSize::Auto, GridTrackSize::Auto, 245., 16.),
            (
                GridTrackSize::Fr(1.),
                GridTrackSize::Length(px(280.)),
                40.,
                80.,
            ),
        ] {
            let grid = || beside([first.clone(), second.clone()], nested(depth));
            assert_cold(&grid());
            let mut boxes = vec![[0., 0., 320., height]];
            boxes.extend(vec![[0., 0., width, height]; depth + 1]);
            boxes.push([width, 0., 30., 10.]);
            assert_boxes(grid(), &boxes);
        }
    }
}

/// A table is at least as wide as its cells (CSS Tables 3 §3.8), and its container with it.
#[test]
fn a_table_holds_a_column_to_the_width_of_its_cells() {
    let auto = LengthValue::Auto;
    let flex = style(Display::Flex);
    let mut tracks = style(Display::Grid);
    tracks.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
    for (width, min, max, used) in [
        (px(50.), auto, auto, 86.),
        (px(100.), auto, auto, 100.),
        (px(50.), px(95.), auto, 95.),
        (px(50.), auto, px(40.), 86.),
        (px(200.), auto, px(120.), 120.),
        (auto, auto, auto, 86.),
    ] {
        for (around, inside) in [(&flex, false), (&flex, true), (&tracks, false)] {
            let mut table = style(Display::Table);
            table.box_sizing = BoxSizing::BorderBox;
            table.grid.columns = vec![GridTrackSize::Auto];
            [table.size[0], table.min_size[0], table.max_size[0]] = [width, min, max];
            let cell = node(style(Display::TableCell), vec![box_of(86., 10.)]);
            let mut item = node(table, vec![cell]);
            let held = [0., 0., used, 10.];
            let mut boxes = vec![[0., 0., 320., 10.], held, held, held, [0., 0., 86., 10.]];
            if inside {
                item = node(style(Display::Block), vec![item]);
                boxes.insert(1, held);
            }
            let grid = node(style(Display::Grid), vec![item]);
            assert_boxes(node(around.clone(), vec![grid]), &boxes);
        }
    }
}

/// A table keeps a height of its own beside its ratio, which gives it one only where it has none,
/// and else a width.
/// The numbers are Chromium's. Firefox has the same in a row; in a column its ratio always counts.
#[test]
fn a_ratio_leaves_the_height_that_a_table_has() {
    let auto = LengthValue::Auto;
    let half = LengthValue::Percent(0.5);
    let least = LengthValue::Keyword(SizeKeyword::MinContent);
    let twenty = [auto, px(20.), auto];
    let row = style(Display::Flex);
    let mut column = row.clone();
    column.flex_direction = FlexDirection::Column;
    let mut low = column.clone();
    low.size[1] = px(10.);
    let own = [160., 20.];
    for (around, width, [min, height, max], cell, used) in [
        (&row, [half, auto], twenty, 4., own),
        (&row, [px(160.), auto], twenty, 4., own),
        (&row, [half, auto], twenty, 44., [160., 44.]),
        (
            &row,
            [half, auto],
            [px(30.), px(20.), auto],
            4.,
            [160., 30.],
        ),
        (
            &row,
            [half, auto],
            [auto, px(20.), px(12.)],
            4.,
            [160., 12.],
        ),
        (&row, [half, auto], [auto, half, auto], 4., [160., 160.]),
        (&row, [auto; 2], twenty, 4., [20., 20.]),
        (&row, [auto, px(0.)], twenty, 4., [20., 20.]),
        (&row, [least, auto], twenty, 4., [20., 20.]),
        (
            &row,
            [least, auto],
            [auto, px(20.), px(12.)],
            4.,
            [12., 12.],
        ),
        (&column, [half, auto], twenty, 4., own),
        (&column, [half, auto], twenty, 44., [160., 44.]),
        (&column, [half, auto], [auto; 3], 4., [160., 160.]),
        (&low, [half, auto], twenty, 4., own),
        (&column, [least, px(35.)], twenty, 4., [35., 35.]),
    ] {
        let mut table = style(Display::Table);
        table.box_sizing = BoxSizing::BorderBox;
        table.grid.columns = vec![GridTrackSize::Auto];
        table.aspect_ratio = Some(AspectRatio::new(1., 1.));
        (table.size, table.min_size) = ([width[0], height], [width[1], min]);
        table.max_size[1] = max;
        let cell = node(style(Display::TableCell), vec![box_of(8., cell)]);
        let root = node(around.clone(), vec![node(table, vec![cell])]);
        let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
        assert_eq!(cold, general);
        assert_eq!(turn, general);
        assert_eq!(general[1][2..], used);
    }
}

/// A column is as high as the table in it. The ratio of a table does not raise it above its maximum,
/// and does not take the place of its cells where its height has no basis or is a sizing keyword.
#[test]
fn a_column_is_as_high_as_its_table_with_a_ratio() {
    let least = LengthValue::Keyword(SizeKeyword::MinContent);
    let (auto, half) = (LengthValue::Auto, LengthValue::Percent(0.5));
    for (size, max, cell, used) in [
        ([auto, auto], px(12.), 4., [320., 12.]),
        ([auto, px(20.)], px(12.), 4., [320., 12.]),
        ([auto, auto], px(12.), 44., [320., 44.]),
        ([px(24.), half], auto, 44., [24., 44.]),
        ([px(24.), least], auto, 44., [24., 44.]),
        ([px(24.), half], auto, 4., [24., 8.]),
    ] {
        let mut table = style(Display::Table);
        table.box_sizing = BoxSizing::BorderBox;
        table.grid.columns = vec![GridTrackSize::Auto];
        table.aspect_ratio = Some(AspectRatio::new(3., 1.));
        (table.size, table.max_size[1]) = (size, max);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let cell = node(style(Display::TableCell), vec![box_of(8., cell)]);
        let root = node(column, vec![node(table, vec![cell])]);
        for solve in LAYOUTS {
            let boxes = boxes(&solve(&root));
            assert_eq!((boxes[0][3], &boxes[1][2..]), (used[1], &used[..]));
        }
    }
}

/// The width that a ratio gives the height of a table counts for the row around it, and the table
/// does not shrink below it, unless it has a smaller width or a minimum of its own. These two boxes
/// are Chromium's alone, Firefox keeps 36px there too.
#[test]
fn a_row_counts_a_table_at_the_width_by_its_ratio() {
    let most = LengthValue::Keyword(SizeKeyword::MaxContent);
    let auto = LengthValue::Auto;
    for (row, size, basis, used) in [
        (auto, [most, auto], auto, [236., 36.]),
        (auto, [most, auto], px(30.), [236., 36.]),
        (px(90.), [most, auto], auto, [90., 36.]),
        (px(90.), [px(24.), auto], auto, [90., 24.]),
        (px(90.), [most, px(12.)], auto, [90., 13.734375]),
    ] {
        let mut table = style(Display::Table);
        table.box_sizing = BoxSizing::BorderBox;
        table.grid.columns = vec![GridTrackSize::Auto];
        table.aspect_ratio = Some(AspectRatio::new(4., 1.));
        (table.size, table.min_size[0]) = ([size[0], px(9.)], size[1]);
        table.flex_basis = basis;
        let mut inner = style(Display::Flex);
        inner.size[0] = row;
        let cell = node(style(Display::TableCell), vec![box_of(8., 4.)]);
        let items = vec![node(table, vec![cell]), box_of(200., 16.)];
        let root = node(style(Display::Flex), vec![node(inner, items)]);
        for solve in LAYOUTS {
            let boxes = boxes(&solve(&root));
            assert_eq!([boxes[1][2], boxes[2][2]], used);
        }
    }
}

/// A percentage margin counts as nothing while the content width of a wrapping column is found, and
/// a negative one then makes the column lower. Where the column is laid out again at that height, as
/// in a box of a given height, its two items need a line each: 82px, as in Chromium. Firefox keeps
/// the 80px of one line. Both do for a margin in px.
#[test]
fn a_negative_percentage_margin_breaks_a_wrapping_column() {
    let once = [110., 80., 54., -6.];
    for (margin, given, [x, width, height, y]) in [
        (LengthValue::Percent(-0.1), true, [109., 82., 54., -6.1875]),
        (LengthValue::Percent(-0.1), false, once),
        (px(-8.), true, once),
        (LengthValue::Percent(0.1), true, [110., 80., 70., 10.]),
    ] {
        let sized = |display, size| BoxStyle {
            size,
            ..style(display)
        };
        let mut item = sized(Display::Block, [LengthValue::Auto, px(60.)]);
        item.min_size[0] = px(80.);
        item.margin[0] = margin;
        let mut low = style(Display::Block);
        low.border = LayoutSides {
            top: units(1),
            right: units(1),
            bottom: units(1),
            left: units(1),
        };
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let mut wrapping = column.clone();
        (wrapping.flex_wrap, wrapping.align_self) = (FlexWrap::Wrap, AlignSelf::Center);
        let mut root = column.clone();
        root.size = [px(300.), if given { px(400.) } else { LengthValue::Auto }];
        let wrapping = node(wrapping, vec![node(low, vec![]), node(item, vec![])]);
        assert_boxes(
            node(root, vec![node(column, vec![wrapping])]),
            &[
                [0., 0., 300., if given { 400. } else { height }],
                [0., 0., 300., height],
                [x, 0., width, height],
                [0., 0., width, 2.],
                [0., y, width, 60.],
            ],
        );
    }
}

/// An item is 36px high at its content's 40px and 26px in half of the column, since its padding
/// is half of its width. A column with a percentage minimum height is measured again at those 26px,
/// where its items need a line each: 48px, as in Chromium. Firefox keeps the 40px of one line.
#[test]
fn a_percentage_maximum_width_breaks_a_wrapping_column() {
    let half = LengthValue::Percent(0.5);
    let twenty = [300., 20., 20., 0., 20., 26.];
    for (minimum, maximum, [x, width, first, at, second, height]) in [
        (
            LengthValue::Percent(0.4),
            half,
            [272., 48., 16., 16., 24., 28.],
        ),
        (LengthValue::Auto, half, [280., 40., 40., 0., 20., 26.]),
        (LengthValue::Percent(0.4), px(20.), twenty),
        (LengthValue::Auto, px(20.), twenty),
    ] {
        let mut low = style(Display::Block);
        low.padding[3] = px(8.);
        let mut content = style(Display::Block);
        content.size = [px(40.), px(16.)];
        let mut padded = style(Display::Block);
        padded.padding[2] = half;
        let mut item = style(Display::Block);
        item.max_size[0] = maximum;
        let mut root = style(Display::Flex);
        root.flex_direction = FlexDirection::Column;
        let mut wrapping = root.clone();
        wrapping.flex_wrap = FlexWrap::Wrap;
        wrapping.min_size[1] = minimum;
        root.align_items = AlignItems::FlexEnd;
        let item = node(item, vec![node(padded, vec![node(content, vec![])])]);
        assert_boxes(
            node(root, vec![node(wrapping, vec![node(low, vec![]), item])]),
            &[
                [0., 0., 320., 26.],
                [x, 0., width, 26.],
                [0., 0., first, 0.],
                [at, 0., second, height],
                [0., 0., second, height],
                [0., 0., 40., 16.],
            ],
        );
    }
}

/// A line of text shrinks from 200 by 16 to half of its wrapping column, 100 by 8. That makes the
/// column 24px high, and one that cannot shrink is measured again at this height, with the text at
/// its own size: it breaks into two lines. Chromium does the same (`text-fit: shrink`).
#[test]
fn a_text_that_shrinks_to_half_its_column_breaks_it() {
    for limit in [false, true] {
        for (flex_shrink, expected) in [
            (1., [[200., 24.], [100., 8.], [0., 8.]]),
            (0., [[300., 24.], [150., 12.], [175., 0.]]),
        ] {
            let mut line = style(Display::Block);
            let width = match limit {
                false => &mut line.size[0],
                true => &mut line.max_size[0],
            };
            *width = LengthValue::Percent(0.5);
            let mut block = style(Display::Block);
            block.size = [px(100.), px(16.)];
            let mut column = style(Display::Flex);
            (column.flex_direction, column.flex_wrap) = (FlexDirection::Column, FlexWrap::Wrap);
            column.flex_shrink = flex_shrink;
            let column = node(column, vec![shrinking_line(line), node(block, vec![])]);
            let row = node(style(Display::Flex), vec![column]);
            let [[w, h], [line_w, line_h], [x, y]] = expected;
            assert_boxes(
                node(style(Display::Flex), vec![row]),
                &[
                    [0., 0., 320., 24.],
                    [0., 0., 200., 24.],
                    [0., 0., w, h],
                    [0., 0., line_w, line_h],
                    [x, y, 100., 16.],
                ],
            );
        }
    }
}

/// Five words need three lines at the 90px of their item and one where it grows with its row, which
/// is as wide as a wrapping column. In a column with a height, the content height of 32px then
/// breaks the wrapping column while its width is found: 200px and 90px, as in Chromium. Firefox
/// keeps the 200px of one line.
#[test]
fn a_growing_item_that_gets_lower_breaks_a_wrapping_column() {
    for (height, flex_grow, inner, row) in [
        (px(400.), 1., [290., 32.], [290., 16.]),
        (LengthValue::Auto, 1., [200., 32.], [200., 16.]),
        (px(400.), 0., [200., 64.], [200., 48.]),
    ] {
        let mut root = style(Display::Flex);
        root.flex_direction = FlexDirection::Column;
        let mut column = root.clone();
        column.flex_wrap = FlexWrap::Wrap;
        let mut outer = column.clone();
        outer.align_content = AlignContent::FlexStart;
        root.size[1] = height;
        let mut block = style(Display::Block);
        block.size = [px(200.), px(16.)];
        let mut full = style(Display::Flex);
        full.size[0] = LengthValue::Percent(1.);
        let mut words = style(Display::Block);
        (words.size[0], words.flex_grow) = (px(90.), flex_grow);
        let full = node(full, vec![text(words)]);
        let column = node(column, vec![node(block, vec![]), full]);
        let high = if height == LengthValue::Auto {
            inner[1]
        } else {
            400.
        };
        let width = if flex_grow == 0. { 90. } else { row[0] };
        assert_boxes(
            node(root, vec![node(outer, vec![column])]),
            &[
                [0., 0., 320., high],
                [0., 0., 320., inner[1]],
                [0., 0., inner[0], inner[1]],
                [0., 0., 200., 16.],
                [0., 16., row[0], row[1]],
                [0., 0., width, row[1]],
            ],
        );
    }
}

/// The basis of an item stands in for its `height: 50%`, which breaks a wrapping column all the same
/// while its width is found: 40px and 20px, as in Chromium. Firefox keeps the 40px of one line.
#[test]
fn a_height_that_a_basis_replaces_breaks_a_wrapping_column() {
    for direction in [None, Some(FlexDirection::Row)] {
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let mut centered = column.clone();
        centered.align_self = AlignSelf::Center;
        let mut item = column.clone();
        item.min_size[1] = px(0.);
        item.size[1] = LengthValue::Percent(0.5);
        (item.flex_basis, item.flex_grow) = (LengthValue::Percent(0.), 1.);
        let sized = |width, height| {
            let mut s = style(Display::Block);
            s.size = [px(width), px(height)];
            node(s, vec![])
        };
        let boxes = vec![sized(40., 16.), sized(20., 20.)];
        let mut wrapping = column.clone();
        wrapping.flex_wrap = FlexWrap::Wrap;
        let mut expected = vec![
            [0., 0., 320., 400.],
            [0., 0., 320., 36.],
            [130., 0., 60., 36.],
            [0., 0., 60., 36.],
            [0., 0., 40., 16.],
            [0., 16., 20., 20.],
        ];
        let item = if let Some(direction) = direction {
            item.flex_direction = direction;
            expected.insert(4, [0., 0., 40., 36.]);
            node(item, vec![node(wrapping, boxes)])
        } else {
            item.flex_wrap = FlexWrap::Wrap;
            node(item, boxes)
        };
        let mut root = column.clone();
        root.size[1] = px(400.);
        let column = node(column, vec![node(centered, vec![item])]);
        assert_boxes(node(root, vec![column]), &expected);
    }
}

/// The same for a height in pixels: while the width of the wrapping column is found, its height of 0
/// breaks each box onto a line of its own. Once the column around it has a height, it grows to that,
/// and both boxes stand in one line, as in Chromium and Firefox.
#[test]
fn a_wrapping_column_grows_from_a_height_that_its_basis_replaces() {
    let sized = |width, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(height)];
        node(s, vec![])
    };
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let mut wrapping = column.clone();
    (wrapping.flex_wrap, wrapping.size[1]) = (FlexWrap::Wrap, px(0.));
    (wrapping.flex_basis, wrapping.flex_grow) = (LengthValue::Percent(0.), 1.);
    let mut around = column.clone();
    (around.align_items, around.flex_shrink) = (AlignItems::FlexStart, 0.);
    around.size[0] = px(160.);
    let mut low = column;
    low.size[1] = px(10.);
    for outer in [style(Display::Flex), low] {
        let boxes = vec![sized(40., 0.), sized(40., 10.)];
        let around = node(around.clone(), vec![node(wrapping.clone(), boxes)]);
        let expected = [
            [0., 0., 320., 10.],
            [0., 0., 160., 10.],
            [0., 0., 40., 10.],
            [0., 0., 40., 0.],
            [0., 0., 40., 10.],
        ];
        assert_boxes(node(outer, vec![around]), &expected);
    }
}

/// A column asks its items for the width of their content, and a grid's own limits still hold
/// there. With 8px of height the grid has a line of its own beside that of the 200px box.
#[test]
fn a_grid_keeps_its_width_limits_where_a_column_fits_it() {
    let limits = |minimum: Option<f32>, maximum: Option<f32>| {
        let mut grid = style(Display::Grid);
        grid.min_size[0] = minimum.map_or(LengthValue::Auto, px);
        grid.max_size[0] = maximum.map_or(LengthValue::Auto, px);
        grid
    };
    for (grid, content, width) in [
        (limits(Some(60.), None), None, 60.),
        (limits(Some(60.), None), Some(10.), 60.),
        (limits(None, Some(30.)), Some(50.), 30.),
    ] {
        for display in [Display::Grid, Display::GridLanes] {
            let mut grid = grid.clone();
            grid.display = display;
            let mut column = style(Display::Flex);
            column.flex_direction = FlexDirection::Column;
            column.flex_wrap = FlexWrap::Wrap;
            let mut row = style(Display::Flex);
            row.size[1] = px(8.);
            let content = content.map(|width| box_of(width, 4.));
            let items = vec![node(grid, content.into_iter().collect()), box_of(200., 16.)];
            let root = node(row, vec![node(column, items)]);
            for solve in LAYOUTS {
                let boxes = boxes(&solve(&root));
                assert_eq!(boxes[1], [0., 0., width + 200., 8.]);
                assert_eq!(boxes[2][2], width);
            }
        }
    }
}

/// A growing table is as high as its rows, so the growing column around it is no lower, whatever the
/// basis and minimum of the table are. The boxes are Chromium's.
#[test]
fn a_growing_column_holds_the_rows_of_the_table_that_grows_in_it() {
    let (auto, zero) = (LengthValue::Auto, LengthValue::Percent(0.));
    let growing = |display, basis| BoxStyle {
        flex_grow: 1.,
        flex_basis: basis,
        flex_direction: FlexDirection::Column,
        ..style(display)
    };
    for basis in [px(15.), px(0.), auto, zero] {
        for outer in [px(0.), auto, zero] {
            for (hidden, least) in [(false, auto), (false, px(0.)), (true, auto), (true, px(0.))] {
                for (height, above, used) in [(100., 70., 60.), (100., 20., 80.), (30., 0., 60.)] {
                    let mut table = growing(Display::Table, basis);
                    table.box_sizing = BoxSizing::BorderBox;
                    table.grid.columns = vec![GridTrackSize::Auto];
                    table.min_size[1] = least;
                    if hidden {
                        table.overflow = [Overflow::Hidden; 2];
                    }
                    let cell = node(style(Display::TableCell), vec![box_of(8., 60.)]);
                    let column = node(growing(Display::Flex, outer), vec![node(table, vec![cell])]);
                    let mut first = box_of(10., above);
                    first.0.flex_shrink = 0.;
                    let mut page = growing(Display::Flex, auto);
                    page.size = [px(200.), px(height)];
                    assert_boxes(
                        node(page, vec![first, column]),
                        &[
                            [0., 0., 200., height],
                            [0., 0., 10., above],
                            [0., above, 200., used],
                            [0., 0., 200., used],
                            [0., 0., 200., used],
                            [0., 0., 8., 60.],
                        ],
                    );
                }
            }
        }
    }
}

/// A text keeps the height it has at the column's width, 40px, where the line of a wrapping column
/// stretches it (CSS Flexbox 1 §9.4). Its baseline is that of its first line at the wider width.
#[test]
fn a_text_unwrapped_by_its_line_has_the_baseline_of_the_line_it_is_on() {
    let auto = |_: &mut BoxStyle| {};
    let cases: [(fn(&mut BoxStyle), f32, [f32; 4], i32); 5] = [
        (auto, 80., [0., 0., 80., 40.], 20),
        (auto, 40., [0., 0., 40., 40.], 12),
        (|s| s.max_size[0] = px(60.), 80., [0., 0., 60., 40.], 12),
        (|s| s.margin[3] = px(8.), 80., [8., 0., 72., 40.], 12),
        (|s| s.padding[0] = px(6.), 80., [0., 0., 80., 46.], 26),
    ];
    for (edit, beside, item, baseline) in cases {
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.flex_wrap = FlexWrap::Wrap;
        column.size[0] = px(40.);
        let mut wrapped = text(style(Display::Block));
        edit(&mut wrapped.0);
        wrapped.1 = Source::Fallback;
        let page = node(column, vec![wrapped, box_of(beside, 16.)]);
        assert_cold_with_flex(&page);
        let boxes = [
            [0., 0., 40., item[3] + 16.],
            item,
            [0., item[3], beside, 16.],
        ];
        for layout in LAYOUTS {
            let tree = layout(&page);
            assert_eq!(super::boxes(&tree), boxes);
            let first = tree.fragments[tree.root.0 as usize].baselines.first;
            assert_eq!(first, Some(units(baseline)), "{item:?}");
        }
    }
}
