//! Track sizes against Chromium's.
use super::*;

/// A text with an authored minimum counts with that minimum while its grid's intrinsic width
/// is measured, not with its longest word. (CSS Grid 2 §12.5, step 3, has the longest word.)
#[test]
fn an_authored_minimum_width_holds_while_a_grid_is_measured() {
    let text = |span, minimum| {
        let mut item = style(Display::Block);
        item.grid_item.placement[0][0] = GridLine::Span(span);
        item.min_size[0] = minimum;
        text(item)
    };
    // The 40px of the text over three columns leave 13.3px in each of the last two, past
    // the 200px of the first.
    let fitted = |minimum, width: f32, last: f32| {
        let items = vec![text(3, LengthValue::Auto), text(1, minimum)];
        assert_boxes(
            node(
                style(Display::Flex),
                vec![node(style(Display::Grid), items)],
            ),
            &[
                [0., 0., 320., 32.],
                [0., 0., width, 32.],
                [0., 0., width, 16.],
                [0., 16., last, 16.],
            ],
        );
    };
    fitted(px(0.), 226.671875, 200.);
    fitted(LengthValue::Auto, 200., 200.);
    for (minimum, width) in [(px(12.), 30.), (LengthValue::Auto, 40.)] {
        let mut narrow = style(Display::Grid);
        narrow.size[0] = px(30.);
        let grid = node(style(Display::Grid), vec![text(3, minimum)]);
        assert_boxes(
            node(narrow, vec![grid]),
            &[
                [0., 0., 30., 80.],
                [0., 0., width, 80.],
                [0., 0., width, 80.],
            ],
        );
    }
}

/// An item in a fixed track moves one that shares its baseline and spans on (CSS Grid 2
/// §12.5): an empty item starts 39px down, so its rows hold 39px.
#[test]
fn a_baseline_in_a_fixed_track_moves_a_spanning_item() {
    let mut rows = columns(Display::Grid, &[70., 70.]);
    rows.grid.rows = vec![GridTrackSize::Length(px(19.))];
    rows.align_items = AlignItems::Baseline;
    let mut spanning = style(Display::Block);
    spanning.grid_item.placement[1][0] = GridLine::Span(3);
    let mut tall = style(Display::Block);
    tall.size[1] = px(39.);
    assert_boxes(
        node(rows, vec![node(spanning, vec![]), node(tall, vec![])]),
        &[[0., 0., 320., 39.], [0., 39., 70., 0.], [70., 0., 70., 39.]],
    );

    let mut fitted = columns(Display::Grid, &[30.]);
    fitted.grid.columns.push(GridTrackSize::MaxContent);
    fitted.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Baseline);
    let mut spanning = style(Display::Block);
    spanning.grid_item.placement[0] = [GridLine::Line(1), GridLine::Line(3)];
    let mut moved = style(Display::Block);
    moved.margin[3] = px(10.);
    let mut last = style(Display::Block);
    last.grid_item.placement[0][0] = GridLine::Line(2);
    last.grid_item.justify_self = GridAlignment::Standard(AlignSelf::Stretch);
    let children = vec![text(spanning), node(moved, vec![]), node(last, vec![])];
    assert_boxes(
        node(fitted, children),
        &[
            [0., 0., 320., 16.],
            [10., 0., 200., 16.],
            [10., 16., 0., 0.],
            [30., 16., 180., 0.],
        ],
    );
}

/// A nested grid counts no wider than its maximum width, also when its minimum is a keyword.
#[test]
fn a_nested_grid_contributes_its_clamped_width() {
    for kind in [Display::Grid, Display::Flex, Display::Block] {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(320.);
        grid.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
        let mut nested = style(kind);
        nested.size[0] = px(92.);
        nested.min_size[0] = LengthValue::Keyword(SizeKeyword::MinContent);
        nested.max_size[0] = px(6.);
        let next = node(style(Display::Block), vec![]);
        assert_boxes(
            node(grid, vec![node(nested, vec![]), next]),
            &[[0., 0., 320., 0.], [0., 0., 6., 0.], [6., 0., 314., 0.]],
        );
    }
}

/// An item in one `minmax(min-content, 1fr)` row sizes it together with an item over both
/// rows, not before it (CSS Grid 2 §12.5, step 4): 22px and half of 32px make both rows 22px.
#[test]
fn flexible_min_content_rows_grow_for_all_their_items_at_once() {
    let rows = |tall, heights: [f32; 2]| {
        let mut grid = columns(Display::Grid, &[160., 160.]);
        let row = |factor| {
            GridTrackSize::MinMax(Box::new((
                GridTrackSize::MinContent,
                GridTrackSize::Fr(factor),
            )))
        };
        grid.grid.rows = vec![row(1.), row(heights[1] / heights[0])];
        let item = |column, row, height| {
            let mut item = style(Display::Block);
            item.grid_item.placement = [[GridLine::Line(column), GridLine::Auto], row];
            let mut content = style(Display::Block);
            content.size[1] = px(height);
            node(item, vec![node(content, vec![])])
        };
        let both = heights[0] + heights[1];
        let children = vec![
            item(1, [GridLine::Line(1), GridLine::Auto], 22.),
            item(2, [GridLine::Line(1), GridLine::Line(3)], tall),
        ];
        assert_boxes(
            node(grid, children),
            &[
                [0., 0., 320., both],
                [0., 0., 160., heights[0]],
                [0., 0., 160., 22.],
                [160., 0., 160., both],
                [0., 0., 160., tall],
            ],
        );
    };
    rows(32., [22., 22.]);
    rows(62., [31., 31.]);
    rows(62., [22., 44.]);
}

/// A spanning item's minimum goes to the `0.5fr` column beside the least width of the other,
/// 20%, not the width free space gives that one (CSS Grid 2 §12.5).
#[test]
fn a_spanning_minimum_meets_the_least_width_of_flexible_columns() {
    for display in [Display::Grid, Display::GridLanes] {
        let mut grid = style(display);
        grid.size[0] = px(50.);
        let share = GridTrackSize::Length(LengthValue::Percent(0.2));
        let second = GridTrackSize::MinMax(Box::new((share, GridTrackSize::Fr(1.))));
        grid.grid.columns = vec![GridTrackSize::Fr(0.5), second];
        let mut spanning = style(Display::Block);
        spanning.grid_item.placement[0] = [GridLine::Line(1), GridLine::Line(3)];
        spanning.size[0] = px(50.);
        spanning.size[1] = px(9.);
        let mut last = style(Display::Block);
        last.grid_item.placement[0][0] = GridLine::Line(2);
        assert_boxes(
            node(grid, vec![node(spanning, vec![]), node(last, vec![])]),
            &[[0., 0., 50., 9.], [0., 0., 50., 9.], [40., 9., 10., 0.]],
        );
    }
}

/// A negative margin in a flex row takes its width from the row's contribution, also when
/// its own item is empty: 43px less 1px.
#[test]
fn a_flex_row_contributes_its_items_and_their_negative_margins() {
    for margins in [[-5., 4.], [-50., 0.]] {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(119.);
        grid.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
        let mut empty = style(Display::Block);
        [empty.margin[1], empty.margin[3]] = margins.map(px);
        let mut wide = style(Display::Block);
        wide.size[0] = px(43.);
        let row = node(
            style(Display::Flex),
            vec![node(empty, vec![]), node(wide, vec![])],
        );
        let width = (43. + margins[0] + margins[1]).max(0.);
        assert_root(
            node(grid, vec![row, node(style(Display::Block), vec![])]),
            |f| f.children[1].x,
            units(width as i32),
        );
    }
}

/// A flex column of automatic height gives its items no definite height (CSS Flexbox 1 §9.8),
/// so the rows of a grid in it size to their items even past its `max-height`. A definite
/// column height caps them.
#[test]
fn rows_do_not_shrink_to_a_height_from_an_automatic_flex_column() {
    for (height, row) in [(LengthValue::Auto, 80.), (px(200.), 50.)] {
        let mut item = style(Display::Block);
        item.min_size[1] = px(50.);
        let mut grid = style(Display::Grid);
        grid.max_size[1] = px(50.);
        grid.grid.columns = vec![GridTrackSize::Length(px(50.))];
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.size[1] = height;
        assert_boxes(
            node(column, vec![node(grid, vec![text(item)])]),
            &[
                [0., 0., 320., if row == 80. { 50. } else { 200. }],
                [0., 0., 320., 50.],
                [0., 0., 50., row],
            ],
        );
    }
}

/// The given height of a wrapping column breaks its lines, whose widths add up.
#[test]
fn a_track_holds_every_line_of_a_wrapping_column() {
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![GridTrackSize::Auto, GridTrackSize::Fr(1.)];
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.flex_wrap = FlexWrap::Wrap;
    column.size[1] = px(88.);
    let item = |width, height| {
        let mut item = style(Display::Block);
        item.size = [px(width), px(height)];
        node(item, vec![])
    };
    let column = node(column, vec![item(35., 80.), item(100., 16.)]);
    assert_root(
        node(grid, vec![column, node(style(Display::Block), vec![])]),
        |f| f.children[1].x,
        units(135),
    );
}

/// The rows of a grid shrink to its `max-height` in a column of definite height, also when
/// the column wraps and stretches the grid to another width than its content's.
#[test]
fn rows_shrink_to_a_height_in_a_column_that_stretches_the_grid() {
    let mut item = style(Display::Block);
    item.min_size[1] = px(28.);
    item.max_size[0] = px(100.);
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![GridTrackSize::Auto];
    grid.max_size[1] = px(6.);
    let mut wide = style(Display::Block);
    wide.size = [px(150.), px(10.)];
    wide.padding[1] = LengthValue::Percent(0.1);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.flex_wrap = FlexWrap::Wrap;
    let column = node(
        column,
        vec![node(wide, vec![]), node(grid, vec![text(item)])],
    );
    assert_boxes(
        node(style(Display::Flex), vec![column]),
        &[
            [0., 0., 320., 16.],
            [0., 0., 150., 16.],
            [0., 0., 165., 10.],
            [0., 10., 165., 6.],
            [0., 0., 100., 28.],
        ],
    );
}

/// The least width of a row is the sum of its items' in either direction.
#[test]
fn a_reversed_row_widens_a_flexible_track() {
    let mut grid = style(Display::Grid);
    grid.size[0] = px(30.);
    grid.grid.columns = vec![GridTrackSize::Fr(1.)];
    let mut row = style(Display::Flex);
    row.flex_direction = FlexDirection::RowReverse;
    let item = || {
        let mut item = style(Display::Block);
        item.size = [px(20.), px(10.)];
        item.flex_shrink = 0.;
        node(item, vec![])
    };
    assert_boxes(
        node(grid, vec![node(row, vec![item(), item()])]),
        &[
            [0., 0., 30., 10.],
            [0., 0., 40., 10.],
            [20., 0., 20., 10.],
            [0., 0., 20., 10.],
        ],
    );
}

/// An item's percentage height is a part of its row, which only a fixed row gives while
/// the columns are sized. The height of the grid gives none.
#[test]
fn a_columns_item_reads_its_height_from_a_fixed_row() {
    for (rows, [width, height]) in [
        (vec![], [40., 20.]),
        (vec![GridTrackSize::Length(px(10.))], [20., 10.]),
    ] {
        let mut grid = style(Display::Grid);
        grid.size[1] = px(10.);
        grid.justify_content = JustifyContent::Start;
        grid.grid.rows = rows;
        let mut full = style(Display::Block);
        full.size[1] = LengthValue::Percent(1.);
        let item = node(full.clone(), vec![image(full)]);
        assert_boxes(
            node(grid, vec![item]),
            &[
                [0., 0., 320., 10.],
                [0., 0., width, height],
                [0., 0., width, height],
            ],
        );
    }
}

/// An item with a percentage height shares the baseline it has without that height, if its
/// rows are fixed. The item beside it then grows the automatic rows it also spans.
#[test]
fn a_percentage_height_in_a_fixed_row_shares_its_baseline() {
    for (rows, height, item, at) in [
        (vec![GridTrackSize::Length(px(10.))], 20., [5., 2.5], 2.5),
        (vec![], 20., [10., 5.], 0.),
    ] {
        let mut grid = columns(Display::Grid, &[77., 77.]);
        grid.align_items = AlignItems::Baseline;
        grid.grid.rows = rows;
        let mut picture = style(Display::Block);
        picture.size[1] = LengthValue::Percent(0.25);
        let mut beside = style(Display::Block);
        beside.grid_item.placement[1][0] = GridLine::Span(3);
        assert_boxes(
            node(grid, vec![image(picture), node(beside, vec![])]),
            &[
                [0., 0., 320., height],
                [0., 0., item[0], item[1]],
                [77., at, 77., 0.],
            ],
        );
    }
}

/// While a grid has no width, a repeated track's percentage is a part of the grid's minimum
/// width, or of zero, and not of its maximum. Firefox does not take the minimum either.
#[test]
fn a_maximum_width_is_no_basis_for_a_repeated_track() {
    for (min, max, width) in [
        (0., px(80.), 40.),
        (16., px(80.), 40.),
        (16., LengthValue::Auto, 20.),
    ] {
        let mut grid = style(Display::Grid);
        grid.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
        grid.min_size[0] = px(min);
        grid.max_size[0] = max;
        grid.grid_container.auto_repeat[0] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::Length(LengthValue::Percent(0.5))],
            fit: false,
        });
        let item = || {
            let mut item = style(Display::Block);
            item.size = [px(10.); 2];
            node(item, vec![])
        };
        let mut boxes = vec![[0., 0., width, 20.]];
        for y in [0., 10.] {
            boxes.extend([[0., y, 10., 10.], [width / 2., y, 10., 10.]]);
        }
        assert_boxes(node(grid, vec![item(), item(), item(), item()]), &boxes);
    }
}

/// A flex column that is itself too low shrinks a grid below its rows, which then share the
/// height they get. The numbers are Chromium's.
#[test]
fn a_flex_column_shrinks_the_rows_of_a_grid() {
    for (height, limit) in [(60., LengthValue::Auto), (60., px(70.)), (40., px(70.))] {
        let mut item = style(Display::Block);
        item.min_size[1] = px(50.);
        let mut grid = style(Display::Grid);
        grid.overflow = [Overflow::Hidden; 2];
        grid.max_size[1] = limit;
        grid.grid.columns = vec![GridTrackSize::Length(px(50.))];
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.max_size[1] = px(height);
        assert_boxes(
            node(column, vec![node(grid, vec![text(item)])]),
            &[
                [0., 0., 320., height],
                [0., 0., 320., height],
                [0., 0., 50., height.max(50.)],
            ],
        );
    }
}

/// An item with a row and no column goes past the earlier ones that start in the same row, and
/// not past one that only reaches into it. The numbers are Chromium's and Firefox's.
#[test]
fn an_item_in_a_row_can_go_before_one_that_starts_above_it() {
    let item = |row: i32, end| {
        let mut item = style(Display::Block);
        item.size[1] = px(10.);
        item.grid_item.placement[1] = [GridLine::Line(row), GridLine::Line(end)];
        node(item, vec![])
    };
    assert_boxes(
        node(
            style(Display::Grid),
            vec![item(1, 2), item(1, 3), item(2, 3)],
        ),
        &[
            [0., 0., 320., 20.],
            [0., 0., 160., 10.],
            [160., 0., 160., 10.],
            [0., 10., 160., 10.],
        ],
    );
}

/// Columns are sized first as if rows had their fixed maximum, so an image stretched over such
/// rows does not have them sized again within the maximum height. The numbers are Chromium's and
/// Firefox's.
#[test]
fn an_image_over_rows_with_a_fixed_maximum_leaves_their_heights() {
    let mut grid = style(Display::Grid);
    grid.max_size[1] = px(144.);
    grid.grid_container.auto_tracks[1] = vec![GridTrackSize::MinMax(Box::new((
        GridTrackSize::Auto,
        GridTrackSize::Length(px(29.)),
    )))];
    let mut picture = style(Display::Block);
    picture.grid_item.placement[1][0] = GridLine::Span(2);
    picture.grid_item.align_self = GridAlignment::Standard(AlignSelf::Stretch);
    let mut high = style(Display::Block);
    high.size[1] = px(64.);
    let last = style(Display::Block);
    assert_boxes(
        node(
            grid,
            vec![image(picture), node(high, vec![]), node(last, vec![])],
        ),
        &[
            [0., 0., 320., 144.],
            [0., 0., 116., 58.],
            [0., 58., 320., 64.],
            [0., 122., 320., 29.],
        ],
    );
}

/// Repeated columns are counted against the width that a height limit gives through the ratio,
/// also where a flex column fits the grid's own width. The numbers are Chromium's and Firefox's.
#[test]
fn a_height_limit_counts_repeated_columns_through_a_ratio() {
    let auto = LengthValue::Auto;
    for (min, max, width) in [
        (auto, px(50.), 80.),
        (px(50.), auto, 120.),
        (px(30.), px(50.), 80.),
    ] {
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.align_items = AlignItems::FlexStart;
        let mut grid = style(Display::Grid);
        grid.aspect_ratio = Some(AspectRatio::new(2., 1.));
        grid.min_size[1] = min;
        grid.max_size[1] = max;
        grid.grid_container.auto_repeat[0] = Some(GridAutoRepeat {
            at: 0,
            tracks: vec![GridTrackSize::Length(px(40.))],
            fit: false,
        });
        assert_boxes(
            node(column, vec![node(grid, vec![])]),
            &[[0., 0., 320., width / 2.], [0., 0., width, width / 2.]],
        );
    }
}

/// An image that a flex row stretches takes its width from the row's height, which a percentage
/// changes once the grid's rows are sized. The numbers are Chromium's and Firefox's.
#[test]
fn a_column_holds_an_image_at_the_height_its_row_has_in_the_end() {
    let percent = LengthValue::Percent;
    for (grid_height, [height, min, max], used) in [
        (
            LengthValue::Auto,
            [px(200.), LengthValue::Auto, percent(0.25)],
            [320., 50.],
        ),
        (
            px(200.),
            [px(10.), percent(0.875), LengthValue::Auto],
            [350., 175.],
        ),
    ] {
        let mut grid = style(Display::Grid);
        grid.size[1] = grid_height;
        let mut row = style(Display::Flex);
        row.size[1] = height;
        row.min_size[1] = min;
        row.max_size[1] = max;
        let mut picture = image(style(Display::Block));
        // Only the image's own size has the ratio, as in an app.
        picture.0.aspect_ratio = None;
        assert_boxes(
            node(grid, vec![node(row, vec![picture])]),
            &[
                [0., 0., 320., 200.],
                [0., 0., used[0], used[1]],
                [0., 0., used[1] * 2., used[1]],
            ],
        );
    }
}

/// A box around one with a ratio is as wide as its row's height makes it. A row of a fixed size
/// gives that height when the columns are sized first (CSS Grid 2 §12.1), as it does in Chromium.
#[test]
fn a_fixed_row_counts_when_the_columns_are_sized_first() {
    let ratio = |ratio| {
        let mut s = style(Display::Block);
        s.aspect_ratio = Some(AspectRatio::new(ratio, 1.));
        node(s, vec![])
    };
    let rows = |height| {
        let mut s = style(Display::Grid);
        s.grid.rows = vec![GridTrackSize::Length(px(height))];
        s
    };
    let from = |display, line| {
        let mut s = style(display);
        s.grid_item.placement[0][0] = line;
        s
    };
    let around = node(from(Display::Flex, GridLine::Line(3)), vec![ratio(0.5)]);
    assert_boxes(
        node(rows(47.), vec![around, ratio(0.5)]),
        &[
            [0., 0., 320., 244.65625],
            [230.60938, 0., 89.390625, 47.],
            [0., 0., 23.5, 47.],
            [0., 47., 164.71875, 329.4375],
        ],
    );
    let first = node(style(Display::Flex), vec![ratio(1.)]);
    let empty = node(from(Display::Block, GridLine::Line(-3)), vec![]);
    assert_boxes(
        node(rows(35.), vec![first, empty, ratio(1.5)]),
        &[
            [0., 0., 320., 130.],
            [0., 0., 106.25, 35.],
            [0., 0., 35., 35.],
            [0., 35., 106.25, 142.5],
            [106.25, 35., 213.75, 142.5],
        ],
    );
    // A row with only a fixed maximum can be lower in the end.
    let mut low = style(Display::Grid);
    low.size[1] = px(12.);
    low.grid.rows = vec![GridTrackSize::MinMax(Box::new((
        GridTrackSize::MinContent,
        GridTrackSize::Length(px(51.)),
    )))];
    let mut full = style(Display::Block);
    full.size[1] = LengthValue::Percent(1.);
    assert_boxes(
        node(style(Display::Flex), vec![node(low, vec![image(full)])]),
        &[[0., 0., 320., 12.], [0., 0., 40., 12.], [0., 0., 40., 20.]],
    );
}

/// A grid that its flex container fits to its content counts its repeats from the width that
/// its own percentage gives, as it does from pixels (CSS Grid 2 §7.2.3.2).
#[test]
fn a_percentage_limit_counts_the_repeats_of_a_fitted_grid() {
    let (auto, half) = (LengthValue::Auto, LengthValue::Percent(0.5));
    for direction in [FlexDirection::Column, FlexDirection::Row] {
        for (fit, size, max, [width, column]) in [
            (true, &auto, &half, [60., 30.]),
            (true, &auto, &px(120.), [60., 30.]),
            (true, &half, &auto, [120., 60.]),
            (false, &auto, &half, [120., 30.]),
            (false, &auto, &px(120.), [120., 30.]),
            (false, &half, &auto, [120., 30.]),
        ] {
            let mut outer = style(Display::Flex);
            outer.size[0] = px(240.);
            outer.flex_direction = direction;
            outer.align_items = AlignItems::FlexEnd;
            let mut grid = style(Display::Grid);
            grid.size[0] = size.clone();
            grid.max_size[0] = max.clone();
            let track = (GridTrackSize::Length(px(30.)), GridTrackSize::Fr(1.));
            grid.grid_container.auto_repeat[0] = Some(GridAutoRepeat {
                at: 0,
                tracks: vec![GridTrackSize::MinMax(Box::new(track))],
                fit,
            });
            let mut filled = style(Display::Block);
            filled.size[1] = px(10.);
            let items = vec![node(style(Display::Block), vec![]), node(filled, vec![])];
            let left = match direction {
                FlexDirection::Column => 240. - width,
                _ => 0.,
            };
            assert_boxes(
                node(outer, vec![node(grid, items)]),
                &[
                    [0., 0., 240., 10.],
                    [left, 0., width, 10.],
                    [0., 0., column, 10.],
                    [column, 0., column, 10.],
                ],
            );
        }
    }
}

/// The height of a grid counts its repeated rows, and items that flow by columns fill as many
/// columns as that needs. The boxes are Chromium's.
#[test]
fn a_rows_height_counts_the_repeated_rows_of_a_grid_as_wide_as_its_content() {
    for (height, width, last) in [(50., 60., [30., 0.]), (70., 30., [0., 40.])] {
        for fit in [false, true] {
            // Given to the grid itself, to the row that stretches it, or to the row around that.
            for given in 0..3 {
                let mut item = style(Display::Block);
                item.size[0] = px(30.);
                let mut grid = style(Display::Grid);
                grid.grid_container.auto_flow.axis = GridFlowAxis::Column;
                grid.grid_container.auto_repeat[1] = Some(GridAutoRepeat {
                    at: 0,
                    tracks: vec![GridTrackSize::Length(px(20.))],
                    fit,
                });
                let mut row = style(Display::Flex);
                let mut outer = style(Display::Flex);
                [&mut grid, &mut row, &mut outer][given].size[1] = px(height);
                let grid = node(grid, (0..3).map(|_| node(item.clone(), vec![])).collect());
                let [x, y] = last;
                assert_boxes(
                    node(outer, vec![node(row, vec![grid])]),
                    &[
                        [0., 0., 320., height],
                        [0., 0., width, height],
                        [0., 0., width, height],
                        [0., 0., 30., 20.],
                        [0., 20., 30., 20.],
                        [x, y, 30., 20.],
                    ],
                );
            }
        }
    }
}

/// The `1fr` has a share of 42.99px, and is 43px wide with what the rounded track before it
/// leaves. An item that needs 43px holds it at that width, and the other tracks share the rest
/// (CSS Grid 2 §12.7.1), as in Chromium.
#[test]
fn a_minimum_over_an_exact_share_holds_its_track() {
    for display in [Display::Grid, Display::GridLanes] {
        let mut grid = style(display);
        grid.grid.columns = [2., 1., 2.].map(GridTrackSize::Fr).to_vec();
        grid.gap[0] = px(2.);
        grid.size[0] = px(14013. / 64.);
        let mut item = style(Display::Block);
        item.padding[1] = px(3.);
        let empty = || node(style(Display::Block), vec![]);
        let last = |path: &str, tree: &CanonicalTree| {
            let boxes = boxes(tree);
            assert_eq!(boxes[3][2], 5503. / 64., "{display:?} {path} {boxes:?}");
        };
        let root = node(grid, vec![empty(), text(item), empty()]);
        last("general", &solve(&root, 1));
        last("cold", &solve(&root, u32::MAX));
    }
}

/// The second column of 156px needs its exact share, 40px, so the first has 56px. The grid is as
/// wide as CSS Grid 2 §12.7.1 makes it at an indefinite width, as in Chromium; Firefox makes it
/// 180px wide.
#[test]
fn a_minimum_of_an_exact_share_leaves_a_fractional_track() {
    let box_of = |width: f32, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), height];
        node(s, vec![])
    };
    let mut wrapping = style(Display::Flex);
    wrapping.flex_wrap = FlexWrap::Wrap;
    let line = || box_of(40., px(16.));
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![
        GridTrackSize::Fr(0.7),
        GridTrackSize::Fr(0.5),
        GridTrackSize::Length(px(60.)),
    ];
    let items = vec![
        node(wrapping, vec![line(), line()]),
        box_of(40., LengthValue::Auto),
    ];
    assert_boxes(
        node(style(Display::Flex), vec![node(grid, items)]),
        &[
            [0., 0., 320., 32.],
            [0., 0., 156., 32.],
            [0., 0., 56., 32.],
            [0., 0., 40., 16.],
            [0., 16., 40., 16.],
            [56., 0., 40., 32.],
        ],
    );
}

/// The first item needs the exact share of its track. Whether that holds the track depends on
/// how Chromium's binary32 products round, and it changes what the other track has. Firefox
/// holds none of these.
#[test]
fn an_exact_share_holds_its_track_where_it_does_in_chromium() {
    for (factors, width, minimum, last) in [
        ([0.5, 0.7], 96., 40., 56.),
        ([0.7, 0.5], 96., 56., 20.),
        ([0.9, 0.3], 96., 72., 7.1875),
        ([0.6, 0.7], 104., 48., 56.),
        ([0.7, 0.6], 104., 56., 48.),
        ([0.8, 0.7], 120., 64., 56.),
    ] {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(width);
        grid.grid.columns = factors.map(GridTrackSize::Fr).to_vec();
        let mut item = style(Display::Block);
        item.min_size[0] = px(minimum);
        item.size[1] = px(5.);
        let items = vec![node(item, vec![]), node(style(Display::Block), vec![])];
        assert_boxes(
            node(grid, items),
            &[
                [0., 0., width, 5.],
                [0., 0., minimum, 5.],
                [minimum, 0., last, 5.],
            ],
        );
    }
}

/// Three items of 30, 13 and 21 in rows that are as high as their content. Such rows cost what
/// `auto` rows do. The boxes are Chromium's and Firefox's.
#[test]
fn rows_of_a_grid_without_a_height_are_as_high_as_their_content() {
    use GridTrackSize::{Auto, Fr, MaxContent, MinContent};
    let limits = |min, max| GridTrackSize::MinMax(Box::new((min, max)));
    let length = |v| GridTrackSize::Length(px(v));
    let page = |rows: &[GridTrackSize], edit: fn(&mut BoxStyle)| {
        let mut grid = style(Display::Grid);
        grid.grid.rows = rows.to_vec();
        edit(&mut grid);
        let item = |height| {
            let content = BoxStyle {
                size: [LengthValue::Auto, px(height)],
                ..style(Display::Block)
            };
            node(style(Display::Block), vec![node(content, vec![])])
        };
        node(grid, [30., 13., 21.].map(item).into())
    };
    let rows_of = |root: &Node| {
        let found = [solve(root, u32::MAX), solve(root, 1), solve_in_turn(root)].map(|tree| {
            let all = boxes(&tree);
            [all[1], all[3], all[5]].map(|[_, y, _, height]| [y, height])
        });
        assert_eq!(found[0], found[1]);
        assert_eq!(found[0], found[2]);
        found[0]
    };
    let charges = |root: &Node| solve_and_charge(root, u32::MAX).1;
    let gap: fn(&mut BoxStyle) = |s| s.gap[1] = px(7.);
    let least: fn(&mut BoxStyle) = |s| s.min_size[1] = px(100.);
    let given: fn(&mut BoxStyle) = |s| s.size[1] = px(100.);
    let auto = charges(&page(&[], |_| {}));
    for (rows, high) in [
        ([MinContent, Fr(1.), MinContent], 49.),
        ([MaxContent, Fr(2.), MinContent], 49.),
        ([MinContent, Auto, MaxContent], 49.),
        (
            [
                limits(length(10.), MinContent),
                limits(length(0.), Fr(3.)),
                MaxContent,
            ],
            49.,
        ),
    ] {
        let root = page(&rows, |_| {});
        assert_eq!(rows_of(&root), [[0., 30.], [30., 13.], [43., 21.]]);
        assert_eq!(charges(&root), auto);
        let root = page(&rows, gap);
        assert_eq!(rows_of(&root), [[0., 30.], [37., 13.], [57., 21.]]);
        assert_eq!(charges(&root), auto);
        let filled = [[0., 30.], [30., high], [30. + high, 21.]];
        assert_eq!(rows_of(&page(&rows, least)), filled);
        assert_eq!(rows_of(&page(&rows, given)), filled);
    }
    let shared = page(&[MinContent, Fr(1.), Fr(1.)], |_| {});
    assert_eq!(rows_of(&shared), [[0., 30.], [30., 21.], [51., 21.]]);
    let implicit = page(&[], |s| s.grid_container.auto_tracks[1] = vec![Fr(1.)]);
    assert_eq!(rows_of(&implicit), [[0., 30.], [30., 30.], [60., 30.]]);
}

/// An item over two or three rows grows the flexible row. The boxes are Chromium's and Firefox's.
#[test]
fn an_item_over_rows_as_high_as_their_content_grows_the_flexible_one() {
    use GridTrackSize::{Fr, MinContent};
    for (end, height, high, spanned) in [(3, 70., 40., 70.), (3, 20., 13., 43.), (4, 90., 39., 90.)]
    {
        let mut grid = columns(Display::Grid, &[100., 100.]);
        grid.grid.rows = vec![MinContent, Fr(1.), MinContent];
        let item = |column, rows: [i32; 2], height| {
            let mut s = style(Display::Block);
            s.grid_item.placement[0][0] = GridLine::Line(column);
            s.grid_item.placement[1] = rows.map(GridLine::Line);
            let mut content = style(Display::Block);
            content.size[1] = px(height);
            node(s, vec![node(content, vec![])])
        };
        let items = vec![
            item(1, [1, 2], 30.),
            item(1, [2, 3], 13.),
            item(1, [3, 4], 21.),
            item(2, [1, end], height),
        ];
        let third = 30. + high;
        assert_boxes(
            node(grid, items),
            &[
                [0., 0., 320., third + 21.],
                [0., 0., 100., 30.],
                [0., 0., 100., 30.],
                [0., 30., 100., high],
                [0., 0., 100., 13.],
                [0., third, 100., 21.],
                [0., 0., 100., 21.],
                [100., 0., 100., spanned],
                [0., 0., 100., height],
            ],
        );
    }
}

/// An item across flexible columns shares its least width among them by their factors (CSS Grid 2
/// §12.5), however wide another item makes one of them, and also where these sum to less than 1.
/// The boxes are Chromium's: Firefox lets the grid keep its width.
#[test]
fn an_item_across_flexible_columns_shares_its_least_width_by_their_factors() {
    use GridTrackSize::{Auto, Fr};
    let item = |lines: [i32; 2], least: f32| {
        let mut item = style(Display::Block);
        item.grid_item.placement[0] = lines.map(GridLine::Line);
        item.min_size[0] = px(least);
        item.size[1] = px(10.);
        node(item, vec![])
    };
    let third = 80. / 3. * 2. + 1. / 128.;
    let columns = [
        (vec![Fr(1.), Fr(2.)], [third, third, 60.]),
        (vec![Fr(1.), Fr(2.), Auto], [third, third, 60.]),
        (vec![Fr(1.), Fr(2.), Fr(1.)], [third; 3]),
        (vec![Fr(0.2), Fr(0.4)], [third; 3]),
        (vec![Fr(2.), Fr(1.)], [40., 51., 60.]),
        (vec![Fr(1.), Fr(1.)], [40., 51., 60.]),
    ];
    for (columns, seconds) in columns {
        for (width, second) in [240., 251., 260.].into_iter().zip(seconds) {
            let mut grid = style(Display::Grid);
            grid.size[0] = px(width);
            grid.grid.columns = columns.clone();
            let items = vec![item([1, 2], 200.), item([1, 3], 80.), item([2, 3], 0.)];
            let second = (second * 64f32).round() / 64.;
            assert_boxes(
                node(grid, items),
                &[
                    [0., 0., width, 30.],
                    [0., 0., 200., 10.],
                    [0., 10., 200. + second, 10.],
                    [200., 20., second, 10.],
                ],
            );
        }
    }

    // The second column takes 2/3 of 32px, which is more than half of the 40px that are left.
    let mut grid = style(Display::Grid);
    grid.size[0] = px(240.);
    grid.grid.columns = vec![Fr(0.25), Fr(0.5), Auto];
    let items = vec![item([1, 2], 200.), item([1, 3], 32.), item([2, 3], 0.)];
    let second = 1366. / 64.;
    assert_boxes(
        node(grid, items),
        &[
            [0., 0., 240., 30.],
            [0., 0., 200., 10.],
            [0., 10., 200. + second, 10.],
            [200., 20., second, 10.],
        ],
    );

    let rows = [
        ([0.5, 0.], [120., 0.]),
        ([0.25, 0.5], [40., 80.]),
        ([0., 0.], [60., 60.]),
    ];
    for (factors, [first, second]) in rows {
        let mut grid = style(Display::Grid);
        grid.grid.columns = vec![GridTrackSize::Length(px(50.)); 2];
        grid.grid.rows = factors.map(Fr).to_vec();
        let mut tall = style(Display::Block);
        tall.grid_item.placement[1] = [GridLine::Span(2), GridLine::Auto];
        tall.size[1] = px(120.);
        let beside = |row| {
            let mut beside = style(Display::Block);
            beside.grid_item.placement =
                [2, row].map(|line| [GridLine::Line(line), GridLine::Auto]);
            node(beside, vec![])
        };
        assert_boxes(
            node(grid, vec![node(tall, vec![]), beside(1), beside(2)]),
            &[
                [0., 0., 320., 120.],
                [0., 0., 50., 120.],
                [50., 0., 50., first],
                [50., first, 50., second],
            ],
        );
    }
}

/// An item can need all that the columns have, so that a share is as wide as its column. The
/// column then keeps its width before the others share the rest, which moves a unit between them.
/// The boxes are Chromium's, in units.
#[test]
fn an_item_as_wide_as_its_flexible_columns_holds_them() {
    let item = |lines: [i32; 2], least: f32| {
        let mut item = style(Display::Block);
        item.grid_item.placement[0] = lines.map(GridLine::Line);
        item.min_size[0] = px(least / 64.);
        item.size[1] = px(10.);
        node(item, vec![])
    };
    let mut grid = style(Display::Grid);
    grid.size[0] = px(11_798. / 64.);
    grid.grid.columns = [2., 0.2, 1.5].map(GridTrackSize::Fr).to_vec();
    let mut items = vec![item([1, 4], 11_796.)];
    items.extend([1, 2, 3].map(|n| item([n, n + 1], 0.)));
    let expected = [
        [0., 0., 11_798., 1_280.],
        [0., 0., 11_797., 640.],
        [0., 640., 6_377., 640.],
        [6_377., 640., 637., 640.],
        [7_014., 640., 4_783., 640.],
    ];
    assert_boxes(node(grid, items), &expected.map(|b| b.map(|v| v / 64.)));
}

/// The browsers' boxes. Without a height of the grid, a `fit-content()` row of a percentage has no
/// limit. It still does not stretch to a minimum height, which another row then takes.
#[test]
fn a_row_that_fits_a_percentage_does_not_stretch() {
    use GridTrackSize::{Auto, FitContent, Fr};
    let fit = || FitContent(LengthValue::Percent(0.5));
    let sized = |edit: fn(&mut BoxStyle)| {
        let mut s = style(Display::Block);
        edit(&mut s);
        node(s, vec![])
    };
    let item = || {
        let low = sized(|s| s.size[1] = px(30.));
        node(style(Display::Block), vec![low])
    };
    let page = |rows: Vec<GridTrackSize>, items: Vec<Node>| {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(40.);
        grid.min_size[1] = px(200.);
        grid.grid.rows = rows;
        node(style(Display::Block), vec![node(grid, items)])
    };
    let around = [[0., 0., 320., 200.], [0., 0., 40., 200.]];
    let first = [[0., 0., 40., 30.]; 2];
    let boxes = [around, first].concat();
    assert_boxes(page(vec![fit()], vec![item()]), &boxes);
    let second = [[0., 30., 40., 170.], [0., 0., 40., 30.]];
    let boxes = [around, first, second].concat();
    for last in [Auto, Fr(1.)] {
        assert_boxes(page(vec![fit(), last], vec![item(), item()]), &boxes);
    }
    let tall = sized(|s| s.aspect_ratio = Some(AspectRatio::new(1., 2.)));
    let boxes = [&around[..], &[[0., 0., 40., 80.]]].concat();
    assert_boxes(page(vec![fit()], vec![tall]), &boxes);
}

/// An item that is aligned in its column is as wide as its content, as the buttons in a header are.
/// Its content is at least as wide as its longest word, in a narrower column too.
#[test]
fn an_aligned_grid_item_with_children_fits_its_content_on_the_fast_path() {
    use implicit_column::{assert_cold_with_flex, box_of};
    let share = GridTrackSize::MinMax(Box::new((
        GridTrackSize::Length(px(0.)),
        GridTrackSize::Fr(1.),
    )));
    let header = |width, left: BoxStyle, kids: Vec<Node>, height: Option<f32>| {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(width);
        grid.grid.columns = vec![share.clone(), share.clone()].into();
        if let Some(height) = height {
            grid.grid.rows = vec![GridTrackSize::Length(px(height))].into();
        }
        let mut buttons = justify(style(Display::Flex), AlignSelf::End);
        buttons.gap[0] = px(8.);
        let buttons = node(buttons, vec![box_of(24., 24.), box_of(24., 24.)]);
        node(grid, vec![node(left, kids), buttons])
    };
    for display in [Display::Block, Display::Flex, Display::Grid] {
        for height in [None, Some(40.)] {
            let row = height.unwrap_or(24.);
            let left = justify(style(display), AlignSelf::Center);
            let root = header(320., left, vec![box_of(30., 10.)], height);
            assert_cold_with_flex(&root);
            let boxes = [
                [0., 0., 320., row],
                [65., 0., 30., row],
                [0., 0., 30., 10.],
                [264., 0., 56., row],
                [0., 0., 24., 24.],
                [32., 0., 24., 24.],
            ];
            assert_boxes(root, &boxes);
        }
    }
    for (width, x, fitted, height) in [(320., 0., 160., 32.), (60., -10., 40., 80.)] {
        let left = justify(style(Display::Block), AlignSelf::End);
        let root = header(width, left, vec![text(style(Display::Block))], None);
        assert_cold_with_flex(&root);
        let boxes = [
            [0., 0., width, height],
            [x, 0., fitted, height],
            [0., 0., fitted, height],
            [width - 56., 0., 56., height],
            [0., 0., 24., 24.],
            [32., 0., 24., 24.],
        ];
        assert_boxes(root, &boxes);
    }
}

/// A minimum or a padding with a percentage in it is smaller here than the same one without a basis.
#[test]
fn an_aligned_grid_item_resolves_its_percentages_in_its_column() {
    let less = calculations(&mut CalcTable::default())[1];
    let item = |edit: fn(&mut BoxStyle, LengthValue)| {
        let mut item = justify(style(Display::Block), AlignSelf::Start);
        edit(&mut item, less);
        let item = node(item, vec![implicit_column::box_of(10., 10.)]);
        node(columns(Display::Grid, &[160., 160.]), vec![item])
    };
    let boxes = |x, width| [[0., 0., 320., 10.], [0., 0., width, 10.], [x, 0., 10., 10.]];
    assert_boxes(item(|s, less| s.min_size[0] = less), &boxes(0., 14.));
    assert_boxes(item(|s, less| s.padding[3] = less), &boxes(14., 24.));
}
