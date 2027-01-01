//! Rows of keys: items that share the row's width and have a ratio. The numbers are Chromium's.
use super::*;

fn flex(direction: FlexDirection) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = direction;
    s
}

fn key() -> BoxStyle {
    let mut s = style(Display::Block);
    s.aspect_ratio = Some(AspectRatio::new(1., 1.));
    (s.flex_grow, s.flex_basis) = (1., LengthValue::Percent(0.));
    let edge = units(3);
    s.border = LayoutSides {
        top: edge,
        right: edge,
        bottom: edge,
        left: edge,
    };
    s
}

/// Seven keys in 358px, whose shares are not whole units, in a row in `around`.
fn board(around: BoxStyle, change: impl Fn(&mut BoxStyle)) -> Node {
    let mut row = flex(FlexDirection::Row);
    row.gap = [px(8.); 2];
    change(&mut row);
    let row = node(row, (0..7).map(|_| node(key(), vec![])).collect());
    let mut page = style(Display::Block);
    page.size[0] = px(358.);
    node(page, vec![node(around, vec![row])])
}

/// The widths of the keys in 1/64 px.
fn widths(around: BoxStyle, change: impl Fn(&mut BoxStyle)) -> [f32; 7] {
    let root = board(around, change);
    let [cold, general, turn] = [
        solve(&root, u32::MAX),
        solve(&root, 1),
        solve_in_turn(&root),
    ]
    .map(|tree| boxes(&tree));
    assert_eq!(cold, general);
    assert_eq!(cold, turn);
    std::array::from_fn(|i| cold[cold.len() - 7 + i][2] * 64.)
}

/// A key is at least as wide as its row is high once that height is definite. A column of automatic
/// height leaves the row's height indefinite, one of a given height and a grid do not.
#[test]
fn a_definite_height_of_the_row_widens_the_narrower_keys() {
    let shares = [2834., 2835., 2834., 2835., 2834., 2834., 2834.];
    let column = flex(FlexDirection::Column);
    let with = |change: fn(&mut BoxStyle)| {
        let mut s = column.clone();
        change(&mut s);
        s
    };
    let wraps = with(|s| s.flex_wrap = FlexWrap::Wrap);
    for around in [style(Display::Block), column.clone(), wraps] {
        assert_eq!(widths(around, |_| ()), shares);
    }
    let high = with(|s| s.size[1] = px(500.));
    for around in [style(Display::Grid), high] {
        assert_eq!(widths(around, |_| ()), [2835.; 7]);
    }
    let fits = with(|s| s.align_items = AlignItems::FlexStart);
    assert_eq!(widths(fits, |_| ()), [384.; 7]);
    assert_eq!(widths(column, |row| row.size[1] = px(60.)), [3840.; 7]);
}

/// A row as wide as its content holds keys as wide as its height makes them. A minimum height
/// makes them no wider.
#[test]
fn a_height_of_the_row_counts_in_its_content_width() {
    let mut fits = flex(FlexDirection::Column);
    fits.align_items = AlignItems::FlexStart;
    let mut high = flex(FlexDirection::Row);
    high.size[1] = px(60.);
    assert_eq!(widths(high, |_| ()), [3840.; 7]);
    assert_eq!(
        widths(fits.clone(), |row| row.size[1] = px(60.)),
        [3840.; 7]
    );
    assert_eq!(
        widths(fits.clone(), |row| row.min_size[1] = px(60.)),
        [384.; 7]
    );
    fits.size[1] = px(60.);
    assert_eq!(widths(fits.clone(), |row| row.flex_grow = 1.), [3840.; 7]);
    assert_eq!(widths(fits, |row| row.flex_basis = px(60.)), [3840.; 7]);
}

/// The key is higher than wide by its content. The general solver gives the second box half of that
/// height, as in Firefox. In Chromium it has half of the height by the ratio.
#[test]
fn content_of_a_key_that_reads_its_height_is_the_general_solvers() {
    let of_height = |height| {
        let mut s = style(Display::Block);
        s.size[1] = height;
        node(s, vec![])
    };
    let mut root = board(flex(FlexDirection::Column), |_| ());
    root.2[0].2[0].2[0].2 = vec![of_height(px(70.)), of_height(LengthValue::Percent(0.5))];
    let general = boxes(&solve(&root, 1));
    assert_eq!(boxes(&solve(&root, u32::MAX)), general);
    assert_eq!(boxes(&solve_in_turn(&root)), general);
    assert_eq!(general[5][3], 44.5625);
}

/// Lanes with a ratio stretch and align their last items to a height: in the general solver to their
/// final one, in Chromium to the one by the ratio.
#[test]
fn lanes_with_a_ratio_in_a_row_are_the_general_solvers() {
    let laid_out = |inner: BoxStyle, second: Node| {
        let mut first = style(Display::Block);
        first.size = [px(8.), px(16.)];
        let first = node(style(Display::Block), vec![node(first, vec![])]);
        let row = vec![node(inner, vec![first, second])];
        let column = vec![node(flex(FlexDirection::Row), row)];
        let root = node(flex(FlexDirection::Column), column);
        let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
        assert_eq!(cold, general);
        assert_eq!(turn, general);
        *general.last().unwrap()
    };
    let tracks = |display, count| {
        let mut s = style(display);
        s.grid.columns = vec![GridTrackSize::Fr(1.); count];
        s
    };
    let lanes = tracks(Display::GridLanes, 2);
    let mut low = style(Display::Block);
    low.align_self = AlignSelf::FlexEnd;
    let one_lane = tracks(Display::GridLanes, 1);
    for inner in [lanes.clone(), one_lane, tracks(Display::Grid, 2)] {
        for align in [
            AlignItems::default(),
            AlignItems::Stretch,
            AlignItems::Center,
        ] {
            for width in [LengthValue::Auto, px(20.)] {
                let mut inner = inner.clone();
                inner.aspect_ratio = Some(AspectRatio::new(3., 1.));
                (inner.align_items, inner.size[0]) = (align, width);
                laid_out(inner.clone(), node(style(Display::Block), vec![]));
                laid_out(inner.clone(), node(low.clone(), vec![]));
                laid_out(inner, image(style(Display::Block)));
            }
        }
    }
    let mut inner = lanes;
    inner.aspect_ratio = Some(AspectRatio::new(3., 1.));
    inner.align_items = AlignItems::Stretch;
    let second = laid_out(inner, node(style(Display::Block), vec![]));
    assert_eq!(second, [8., 0., 8., 16.]);
}

/// A wrapping column breaks its line at the height by its ratio, 6⅔px. It keeps the two lines where it
/// is already as high as the row gets, unless the row has that height by itself, or gives the column
/// its width by it. Both browsers lay it out so.
#[test]
fn a_wrapping_column_keeps_the_lines_by_its_ratio_in_a_row() {
    let sized = |width, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(height)];
        node(s, vec![])
    };
    let mut column = flex(FlexDirection::Column);
    let mut wraps = column.clone();
    wraps.flex_wrap = FlexWrap::Wrap;
    wraps.size[0] = px(20.);
    wraps.aspect_ratio = Some(AspectRatio::new(3., 1.));
    let second =
        |around: Option<&BoxStyle>, wraps: &BoxStyle, [height, basis]: [LengthValue; 2], beside| {
            let first = node(style(Display::Block), vec![sized(8., 16.)]);
            let item = node(
                wraps.clone(),
                vec![first, node(style(Display::Block), vec![])],
            );
            let mut row = flex(FlexDirection::Row);
            (row.size[1], row.flex_basis) = (height, basis);
            let mut root = node(row, vec![item, sized(3., beside)]);
            if let Some(around) = around {
                root = node(around.clone(), vec![root]);
            }
            let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
            assert_eq!(cold, general);
            assert_eq!(turn, general);
            general[general.len() - 2]
        };
    let [block, grid] = [Display::Block, Display::Grid].map(style);
    let two_lines = [14., 0., 6., 0.];
    let one_line = [0., 16., 20., 0.];
    let auto = LengthValue::Auto;
    for around in [None, Some(&block), Some(&grid)] {
        assert_eq!(second(around, &wraps, [px(16.), auto], 5.), one_line);
    }
    let low = column.clone();
    column.size[1] = px(100.);
    for around in [None, Some(&block), Some(&grid), Some(&low), Some(&column)] {
        assert_eq!(second(around, &wraps, [auto; 2], 16.), two_lines);
        assert_eq!(second(around, &wraps, [auto; 2], 40.), one_line);
    }
    let mut centred = low.clone();
    centred.align_items = AlignItems::Center;
    let second_in_basis = |wraps: &BoxStyle| second(Some(&centred), wraps, [auto, px(0.)], 5.);
    assert_eq!(second_in_basis(&wraps), two_lines);
    wraps.size[0] = LengthValue::Percent(0.5);
    assert_eq!(second_in_basis(&wraps), [0., 16., 25.5, 0.]);
    (wraps.size[0], wraps.max_size[0]) = (auto, px(12.));
    assert_eq!(
        second(Some(&grid), &wraps, [auto; 2], 5.),
        [0., 16., 12., 0.]
    );
}

/// A minimum in pixels that decides an item's width keeps the lines and the percentage gap by its
/// ratio, as a width in pixels does, in a row that its own column gives the same height, and not in a
/// higher one. A minimum below the width does not in a centred row, nor does a percentage in a row
/// that is a line of a wrapping column. Both browsers lay it out so.
#[test]
fn an_item_at_its_minimum_width_keeps_the_layout_by_its_ratio() {
    let sized = |width, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(height)];
        node(s, vec![])
    };
    let of_basis = |basis, minimum| {
        let mut s = flex(FlexDirection::Column);
        s.aspect_ratio = Some(AspectRatio::new(3., 1.));
        s.flex_basis = px(basis);
        s.min_size[0] = minimum;
        s
    };
    let mut stretched = flex(FlexDirection::Column);
    stretched.size = [px(51.), px(100.)];
    let mut centred = stretched.clone();
    centred.align_items = AlignItems::Center;
    let last = |around: &BoxStyle, item: &BoxStyle, kids: Vec<Node>, beside| {
        let row = vec![node(item.clone(), kids), sized(3., beside)];
        let root = node(around.clone(), vec![node(flex(FlexDirection::Row), row)]);
        let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
        assert_eq!(cold, general);
        assert_eq!(turn, general);
        general[general.len() - 2]
    };
    let wrapped = |around: &BoxStyle, mut item: BoxStyle, beside| {
        item.flex_wrap = FlexWrap::Wrap;
        let first = node(style(Display::Block), vec![sized(8., 16.)]);
        let kids = vec![first, node(style(Display::Block), vec![])];
        last(around, &item, kids, beside)
    };
    let mut at_maximum = of_basis(30., px(20.));
    at_maximum.max_size[0] = px(20.);
    for around in [&stretched, &centred] {
        for item in [&of_basis(10., px(20.)), &at_maximum] {
            assert_eq!(wrapped(around, item.clone(), 5.), [14., 0., 6., 0.]);
            assert_eq!(wrapped(around, item.clone(), 40.), [0., 16., 20., 0.]);
            let mut gap = item.clone();
            gap.gap[1] = LengthValue::Percent(0.5);
            let kids = || vec![sized(8., 4.), sized(8., 4.)];
            assert_eq!(last(around, &gap, kids(), 5.)[1], 7.328125);
            assert_eq!(last(around, &gap, kids(), 40.)[1], 24.);
        }
    }
    let below = of_basis(20., px(0.));
    assert_eq!(wrapped(&centred, below, 5.), [0., 16., 20., 0.]);
    let mut lines = stretched.clone();
    lines.flex_wrap = FlexWrap::Wrap;
    let percentage = of_basis(10., LengthValue::Percent(0.4));
    assert_eq!(wrapped(&lines, percentage, 5.)[..2], [0., 16.]);
}

/// An item with a ratio in it keeps the lines and the percentage gap by its own ratio too, where the
/// row is as high as the item already. Both browsers lay it out so.
#[test]
fn an_item_around_a_ratio_keeps_the_lines_and_the_gap_by_its_ratio() {
    let block = |size: [LengthValue; 2], ratio: Option<f32>, children| {
        let mut s = style(Display::Block);
        (s.size, s.aspect_ratio) = (size, ratio.map(|v| AspectRatio::new(v, 1.)));
        node(s, children)
    };
    let auto = LengthValue::Auto;
    let in_rows = |item: BoxStyle, children| {
        let row = || flex(FlexDirection::Row);
        let root = node(row(), vec![node(row(), vec![node(item, children)])]);
        let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
        assert_eq!(cold, general);
        assert_eq!(turn, general);
        general
    };
    let mut item = flex(FlexDirection::Column);
    (item.size[0], item.aspect_ratio) = (px(50.), Some(AspectRatio::new(1.5, 1.)));
    // The first line is 75px high, more than the 33⅓px by the ratio.
    let mut wraps = item.clone();
    wraps.flex_wrap = FlexWrap::Wrap;
    let mut first = flex(FlexDirection::Row);
    first.size[0] = px(150.);
    let mut grows = block([auto; 2], Some(2.), vec![]);
    grows.0.flex_grow = 1.;
    let first = node(first, vec![grows]);
    let boxes = in_rows(wraps, vec![first, block([auto; 2], None, vec![])]);
    assert_eq!(boxes[2], [0., 0., 50., 75.]);
    assert_eq!(boxes.last(), Some(&[150., 0., 0., 0.]));

    (item.size[0], item.aspect_ratio) = (px(150.), Some(AspectRatio::new(1., 1.)));
    item.gap[1] = LengthValue::Percent(0.1);
    let content = block([px(80.), px(40.)], None, vec![]);
    let ratio = block([auto; 2], Some(2.), vec![content]);
    let second = node(flex(FlexDirection::Row), vec![ratio]);
    let boxes = in_rows(item, vec![block([auto, px(120.)], None, vec![]), second]);
    assert_eq!(boxes[3], [0., 0., 150., 120.]);
    assert_eq!(boxes[4], [0., 135., 150., 40.]);
}

/// A percentage gap between an item's lines follows the height by the item's ratio, 13⅓px here. The
/// item keeps it where it is already as high as the row gets, at a percentage width too if the row
/// has a given width. Both browsers lay it out so.
#[test]
fn an_item_keeps_the_gap_by_its_ratio_in_a_row() {
    let of_height = |height| {
        let mut s = style(Display::Block);
        s.size[1] = px(height);
        node(s, vec![])
    };
    let mut item = flex(FlexDirection::Column);
    item.aspect_ratio = Some(AspectRatio::new(3., 1.));
    item.gap[1] = LengthValue::Percent(0.1);
    let last = |around: &BoxStyle, row: &BoxStyle, item: &BoxStyle| {
        let boxes_in = vec![of_height(0.), of_height(50.)];
        let row = node(row.clone(), vec![node(item.clone(), boxes_in)]);
        let mut page = style(Display::Block);
        page.size[0] = px(80.);
        let root = node(page, vec![node(around.clone(), vec![row])]);
        let [cold, general, turn] = LAYOUTS.map(|solve| boxes(&solve(&root)));
        assert_eq!(cold, general);
        assert_eq!(turn, general);
        *general.last().unwrap()
    };
    let [column, row] = [FlexDirection::Column, FlexDirection::Row].map(flex);
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![GridTrackSize::Length(px(80.))];
    let kept = [0., 1.328125, 40., 50.];
    for width in [px(40.), LengthValue::Percent(0.5)] {
        item.size[0] = width;
        for around in [&style(Display::Block), &grid, &column] {
            assert_eq!(last(around, &row, &item), kept);
        }
    }
    let mut low = row.clone();
    low.size[1] = px(30.);
    assert_eq!(last(&column, &low, &item), [0., 3., 40., 27.]);
}

/// A row lays an item with a ratio out again at the row's height only if a box in the item reads
/// that height. An edit that takes the last reader away tells the row, though the item keeps its
/// size.
#[test]
fn a_row_learns_that_no_box_in_its_item_reads_the_height() {
    let of_height = |height| {
        let mut s = style(Display::Block);
        s.size[1] = px(height);
        s
    };
    let mut item = style(Display::Grid);
    (item.size[0], item.aspect_ratio) = (px(40.), Some(AspectRatio::new(3., 1.)));
    item.gap[1] = LengthValue::Percent(0.1);
    let mut reader = of_height(30.);
    reader.gap[1] = LengthValue::Percent(0.3);
    let items = vec![node(reader, vec![]), node(of_height(20.), vec![])];
    let row = node(flex(FlexDirection::Row), vec![node(item, items)]);
    let around = node(style(Display::Grid), vec![row]);
    let root = node(style(Display::Block), vec![around]);
    assert_edit(root, &[0, 0, 0, 0], of_height(30.));
}

/// Beside keys of a given height, the ratios cost less than one more layout of the row, also where
/// it stands in a box that is as wide as its content.
#[test]
fn keys_in_a_column_are_laid_out_once() {
    let column = flex(FlexDirection::Column);
    let mut centred = column.clone();
    (centred.margin[1], centred.margin[3]) = (LengthValue::Auto, LengthValue::Auto);
    centred.max_size[0] = px(480.);
    for inner in [column.clone(), centred] {
        let work = |of_height: bool| {
            let mut root = board(inner.clone(), |_| ());
            let mut inside = root.2.pop().unwrap();
            for key in &mut inside.2[0].2 {
                if of_height {
                    (key.0.aspect_ratio, key.0.size[1]) = (None, px(38.));
                }
            }
            root.2.push(node(column.clone(), vec![inside]));
            solve_and_charge(&root, u32::MAX).1
        };
        assert!(work(false) < work(true) + (3 * 7 + 3));
    }
}

/// Each edit gives the row a height that the keys take a width from, or takes it away.
#[test]
fn edits_around_a_row_of_keys_give_a_fresh_layout() {
    let column = flex(FlexDirection::Column);
    let changes: [fn(&mut BoxStyle); 10] = [
        |_| (),
        |s| s.size[1] = px(500.),
        |s| s.min_size[1] = px(90.),
        |s| s.flex_wrap = FlexWrap::Wrap,
        |s| s.align_items = AlignItems::FlexStart,
        |s| s.flex_direction = FlexDirection::Row,
        |s| (s.flex_direction, s.size[1]) = (FlexDirection::Row, px(60.)),
        |s| {
            (s.flex_direction, s.size[1]) = (FlexDirection::Row, px(60.));
            s.align_items = AlignItems::FlexStart;
        },
        |s| s.display = Display::Grid,
        |s| (s.margin[1], s.margin[3]) = (LengthValue::Auto, LengthValue::Auto),
    ];
    let of = |change: fn(&mut BoxStyle), s: &BoxStyle| {
        let mut s = s.clone();
        change(&mut s);
        s
    };
    let row = board(column.clone(), |_| ()).2[0].2[0].0.clone();
    for from in changes {
        for to in changes {
            // The box around the row, and the row itself.
            assert_edit(board(of(from, &column), |_| ()), &[0], of(to, &column));
            assert_edit(board(column.clone(), from), &[0, 0], of(to, &row));
            // The box around the row as the root, whose solver `assert_edit` keeps.
            let root = board(of(from, &column), |_| ()).2.remove(0);
            let to = of(to, &column);
            if to.display == root.0.display {
                assert_edit(root, &[], to);
            }
        }
        for change in [
            |s: &mut BoxStyle| s.display = Display::None,
            |s: &mut BoxStyle| s.aspect_ratio = None,
            |s: &mut BoxStyle| s.size[1] = px(70.),
        ] {
            let around = || board(of(from, &column), |_| ());
            assert_edit(around(), &[0, 0, 3], of(change, &key()));
        }
        let mut page = style(Display::Block);
        page.size[0] = px(351.5);
        assert_edit(board(of(from, &column), |_| ()), &[], page);
    }
}

/// How far a row as wide as its content is over 161px, which its gaps and other items take, and the
/// width of `item` in it. The row has a keyword width, or is in the first column of a grid.
fn beside_others(item: BoxStyle, width: Option<SizeKeyword>) -> [f32; 2] {
    let sized = |width: f32| {
        let mut s = style(Display::Block);
        s.size[0] = px(width);
        s
    };
    let mut wide = style(Display::Block);
    wide.min_size[0] = px(66.);
    let mut last = sized(40.);
    last.flex_shrink = 0.;
    let mut row = flex(FlexDirection::Row);
    row.gap = [px(5.); 2];
    if let Some(width) = width {
        row.size[0] = LengthValue::Keyword(width);
    }
    let items = [item, wide, last.clone(), last].map(|s| node(s, vec![]));
    let cell = node(style(Display::Block), vec![node(row, items.into())]);
    let mut far = sized(200.);
    far.grid_item.placement = [[GridLine::Line(3), GridLine::Auto]; 2];
    let root = match width {
        Some(_) => cell,
        None => node(style(Display::Grid), vec![cell, node(far, vec![])]),
    };
    let layouts = [
        solve(&root, u32::MAX),
        solve(&root, 1),
        solve_in_turn(&root),
    ];
    let [cold, general, turn] = layouts.map(|tree| boxes(&tree));
    assert_eq!(cold, general);
    assert_eq!(cold, turn);
    let row = if width.is_some() { 1 } else { 2 };
    [cold[row][2] - 161., cold[row + 1][2]]
}

/// The edges above and below an empty item widen it through a ratio of its border box, and with it
/// a row as wide as its content.
#[test]
fn the_height_of_its_edges_widens_an_empty_item_with_a_ratio() {
    use SizeKeyword::{MaxContent, MinContent};
    let edges = [[3., 0., 1., 0.], [3., 1., 2., 5.], [0., 3., 0., 3.]];
    for (box_sizing, ratio, expected) in [
        (BoxSizing::BorderBox, [1., 2.], [2., 6., 6.]),
        (BoxSizing::BorderBox, [2., 1.], [8., 10., 6.]),
        (BoxSizing::BorderBox, [3., 1.], [12., 15., 6.]),
        (BoxSizing::ContentBox, [1., 2.], [0., 6., 6.]),
        (BoxSizing::ContentBox, [2., 1.], [0., 6., 6.]),
        (BoxSizing::ContentBox, [3., 1.], [0., 6., 6.]),
    ] {
        for (edges, expected) in edges.into_iter().zip(expected) {
            let mut padded = style(Display::Block);
            padded.box_sizing = box_sizing;
            padded.aspect_ratio = Some(AspectRatio::new(ratio[0], ratio[1]));
            let mut bordered = padded.clone();
            padded.padding = edges.map(px);
            let [top, right, bottom, left] = edges.map(|edge| units(edge as i32));
            bordered.border = LayoutSides {
                top,
                right,
                bottom,
                left,
            };
            for mut item in [padded, bordered] {
                for basis in [LengthValue::Auto, LengthValue::Percent(0.)] {
                    item.flex_basis = basis;
                    for width in [None, Some(MaxContent), Some(MinContent)] {
                        let found = beside_others(item.clone(), width);
                        assert_eq!(found, [expected; 2], "{ratio:?} {edges:?} {width:?}");
                    }
                }
            }
        }
    }
}

/// Every container as wide as its content counts the height of the edges of an empty box with a
/// ratio, whatever container asks it for that width and whatever limits the box's height.
#[test]
fn containers_count_the_height_of_the_edges_of_an_empty_box_with_a_ratio() {
    let start = |mut s: BoxStyle| {
        s.align_items = AlignItems::FlexStart;
        s
    };
    let grid = || {
        let mut s = style(Display::Grid);
        s.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Start);
        s.grid_container.align_items = GridAlignment::Standard(AlignSelf::Start);
        s
    };
    let outers = [
        flex(FlexDirection::Row),
        start(flex(FlexDirection::Column)),
        grid(),
        style(Display::Block),
    ];
    let inners = [
        flex(FlexDirection::Row),
        flex(FlexDirection::Column),
        start(flex(FlexDirection::Column)),
        style(Display::Grid),
        grid(),
        style(Display::Block),
    ];
    let none = |_: &mut BoxStyle| {};
    let cases: [([f32; 4], fn(&mut BoxStyle), [f32; 2]); 8] = [
        ([2., 0., 1., 1.], none, [6., 3.]),
        ([10., 0., 0., 0.], none, [20., 10.]),
        ([10., 0., 0., 0.], |s| s.min_size[1] = px(4.), [20., 10.]),
        ([10., 0., 0., 0.], |s| s.min_size[1] = px(20.), [40., 20.]),
        ([10., 0., 0., 0.], |s| s.max_size[1] = px(4.), [20., 10.]),
        ([10., 0., 0., 0.], |s| s.size[1] = px(4.), [20., 10.]),
        ([10., 0., 0., 0.], |s| s.flex_basis = px(0.), [20., 10.]),
        (
            [10., 0., 0., 0.],
            |s| (s.flex_grow, s.flex_basis) = (1., LengthValue::Percent(0.)),
            [20., 10.],
        ),
    ];
    for (case, (padding, change, expected)) in cases.into_iter().enumerate() {
        for (i, outer) in outers.iter().enumerate() {
            for (j, inner) in inners.iter().enumerate() {
                let mut item = style(Display::Block);
                item.box_sizing = BoxSizing::BorderBox;
                item.aspect_ratio = Some(AspectRatio::new(2., 1.));
                item.padding = padding.map(px);
                change(&mut item);
                let mut inner = inner.clone();
                if outer.display == Display::Block {
                    inner.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
                }
                let mut page = style(Display::Block);
                page.size[0] = px(320.);
                let inner = node(inner, vec![node(item, vec![])]);
                let root = node(page, vec![node(outer.clone(), vec![inner])]);
                for layout in [
                    solve(&root, u32::MAX),
                    solve(&root, 1),
                    solve_in_turn(&root),
                ] {
                    let layout = boxes(&layout);
                    let sizes = [2, 3].map(|n| [layout[n][2], layout[n][3]]);
                    assert_eq!(sizes, [expected; 2], "item {case} in {j} in {i}");
                }
            }
        }
    }
}

/// A column of a definite height makes the height of a row in it definite, also one that is
/// `min-content`. The grid that the row stretches to it gets the width of the ratio in it.
#[test]
fn a_keyword_height_of_a_row_becomes_definite_in_a_column() {
    let columns = GridStyle {
        columns: vec![GridTrackSize::Fr(1.); 2],
        rows: vec![],
    };
    let mut ratio = style(Display::Block);
    ratio.aspect_ratio = Some(AspectRatio::new(1., 1.));
    let mut sized = style(Display::Block);
    sized.size = [px(10.), px(12.)];
    let mut page = flex(FlexDirection::Column);
    page.size[1] = px(90.);
    let keywords = [SizeKeyword::MinContent, SizeKeyword::MaxContent].map(LengthValue::Keyword);
    for height in [LengthValue::Auto, px(12.), keywords[0], keywords[1]] {
        let mut row = flex(FlexDirection::Row);
        row.size[1] = height;
        let mut grid = style(Display::Grid);
        grid.grid = columns.clone();
        let grid = node(grid, vec![node(ratio.clone(), vec![])]);
        let row = node(row, vec![node(sized.clone(), vec![]), grid]);
        let column = node(flex(FlexDirection::Column), vec![row]);
        let root = node(page.clone(), vec![column]);
        for solve in LAYOUTS {
            assert_eq!(boxes(&solve(&root))[4], [10., 0., 24., 12.]);
        }
    }
}

/// A row with a ratio, 12px high by its content, shares its width by the height of its ratio, and
/// keeps that where the row around it stretches it to those 12px. The numbers are Chromium's;
/// Firefox shares by the 12px.
#[test]
fn a_row_keeps_the_widths_by_its_ratio_in_a_stretching_row() {
    let ratio = |s: &mut BoxStyle, width, height| {
        s.aspect_ratio = Some(AspectRatio::new(width, height));
    };
    let mut first = style(Display::Block);
    first.size = [px(10.), px(12.)];
    let mut second = style(Display::Block);
    ratio(&mut second, 1., 1.);
    second.min_size[0] = px(0.);
    let mut inner = flex(FlexDirection::Row);
    ratio(&mut inner, 4., 1.);
    let mut low = flex(FlexDirection::Column);
    low.min_size[1] = px(90.);
    for (nested, shares) in [(false, [8., 0., 2.]), (true, [7.5, 0., 2.5])] {
        for around in [
            style(Display::Block),
            flex(FlexDirection::Column),
            low.clone(),
        ] {
            let mut second = node(second.clone(), vec![]);
            if nested {
                second = node(flex(FlexDirection::Row), vec![second]);
            }
            let inner = node(inner.clone(), vec![node(first.clone(), vec![]), second]);
            let row = node(flex(FlexDirection::Row), vec![inner]);
            let root = node(around, vec![row]);
            for solve in LAYOUTS {
                assert_eq!(boxes(&solve(&root))[4][..3], shares);
            }
        }
    }
}

/// A wrapping column of a definite height measures its width before its rows
/// have one. Each row is 12 px high by the ratio in it, not the 30 px of its
/// content, so both stay on one line of 24 px.
#[test]
fn a_percentage_height_counts_in_a_ratio_while_a_wrapping_column_is_measured() {
    let mut column = flex(FlexDirection::Column);
    column.size[1] = px(90.);
    let mut wrapping = flex(FlexDirection::Column);
    wrapping.flex_wrap = FlexWrap::Wrap;
    let mut ratio = style(Display::Block);
    ratio.aspect_ratio = Some(AspectRatio::new(1., 3.));
    let mut content = style(Display::Block);
    content.size = [px(4.), px(30.)];
    let mut limited = style(Display::Block);
    limited.max_size[1] = LengthValue::Percent(0.5);
    let mut sized = style(Display::Block);
    sized.size[1] = LengthValue::Percent(0.5);
    for half in [limited, sized] {
        let row = || {
            let content = node(content.clone(), vec![]);
            let half = node(half.clone(), vec![content]);
            let ratio = node(ratio.clone(), vec![half]);
            node(flex(FlexDirection::Row), vec![ratio])
        };
        let wrapping = node(wrapping.clone(), vec![row(), row()]);
        let around = node(flex(FlexDirection::Row), vec![wrapping]);
        let root = node(column.clone(), vec![around]);
        for solve in LAYOUTS {
            let boxes = boxes(&solve(&root));
            assert_eq!(boxes[2], [0., 0., 4., 24.]);
            assert_eq!(boxes[3], [0., 0., 4., 12.]);
        }
    }
}
