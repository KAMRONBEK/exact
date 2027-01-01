//! Items around an answer of the general solver, laid out at their content height and then given
//! that height.
use super::*;

fn flex(direction: FlexDirection) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = direction;
    s.flex_shrink = 0.;
    s
}

/// A row that the fast path leaves to the general solver.
fn declined() -> Node {
    let mut row = flex(FlexDirection::Row);
    row.flex_wrap = FlexWrap::WrapReverse;
    let item = |width| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(60.)];
        node(s, vec![])
    };
    node(row, [40., 120.].map(item).into())
}

/// A page lower than what it holds.
fn low_page() -> BoxStyle {
    let mut page = flex(FlexDirection::Column);
    page.size = [px(300.), px(30.)];
    page
}

/// The work with `depth` columns around the box in such a page. Every solver gives the same boxes.
fn cost(inside: &Node, depth: usize) -> u32 {
    let around = |inside, _| node(flex(FlexDirection::Column), vec![inside]);
    let page = node(low_page(), vec![(0..depth).fold(copy(inside), around)]);
    let (tree, charges) = solve_and_charge(&page, u32::MAX);
    for layout in LAYOUTS {
        assert_eq!(boxes(&layout(&page)), boxes(&tree));
    }
    charges
}

/// The item keeps its layout, also around a box with a minimum height, as in a page at least as
/// high as the window, a box as high as the one around it, or a grid whose row takes what is left.
#[test]
fn an_item_given_its_content_height_is_laid_out_once() {
    let column = |edit: fn(&mut BoxStyle)| {
        let mut s = flex(FlexDirection::Column);
        edit(&mut s);
        node(s, vec![declined()])
    };
    let grid = {
        let mut s = columns(Display::Grid, &[200.]);
        s.grid.rows = vec![GridTrackSize::Fr(1.)].into();
        node(style(Display::Block), vec![node(s, vec![declined()])])
    };
    let plain = cost(&column(|_| {}), 3);
    let least = column(|s| s.min_size[1] = px(40.));
    assert_eq!(cost(&least, 3), plain);
    let full = column(|s| s.size[1] = LengthValue::Percent(1.));
    assert_eq!(cost(&full, 3), plain);
    let added = |inside: &Node| cost(inside, 4) - cost(inside, 3);
    assert_eq!(added(&grid), added(&declined()));
    // No height can widen the photo, so rows that share a minimum height keep their layouts too.
    let photo = || {
        let [mut frame, mut image] = [Display::Block; 2].map(style);
        frame.size[0] = px(96.);
        image.size[0] = LengthValue::Percent(1.);
        image.aspect_ratio = Some(AspectRatio::new(16., 9.));
        node(frame, vec![node(image, vec![])])
    };
    let mut album = columns(Display::Grid, &[200.]);
    (album.min_size[1], album.flex_shrink) = (px(40.), 0.);
    album.grid.rows = vec![GridTrackSize::Fr(1.)].into();
    let album = node(album, vec![declined(), photo()]);
    assert_eq!(added(&album), added(&declined()));
    assert_eq!(cost(&album, 3) - cost(&album, 0), 3 * added(&album));
    // Nor can rows without a minimum height give a wrapping column another width.
    let mut wrapping = flex(FlexDirection::Column);
    wrapping.flex_wrap = FlexWrap::Wrap;
    let mut lines = columns(Display::Grid, &[200.]);
    lines.grid.rows = vec![GridTrackSize::Fr(1.)].into();
    let lines = node(lines, vec![declined(), node(wrapping, vec![photo()])]);
    assert_eq!(added(&lines), added(&declined()));
}

/// The height of the row around them gives boxes of a given width and one ratio nothing new, so a
/// percentage in them does not have the row laid out again. It does where one of them is higher or
/// lower than the others, or as high as its content.
#[test]
fn a_row_of_boxes_that_share_a_ratio_is_laid_out_once() {
    let full = || {
        let mut s = style(Display::Block);
        s.size = [px(10.), LengthValue::Percent(1.)];
        node(s, vec![])
    };
    let tile = |edit: fn(&mut BoxStyle)| {
        let mut s = flex(FlexDirection::Row);
        (s.flex_basis, s.min_size) = (px(50.), [px(0.); 2]);
        s.aspect_ratio = Some(AspectRatio::new(1., 1.));
        edit(&mut s);
        node(s, vec![declined(), full()])
    };
    let row =
        |edits: [fn(&mut BoxStyle); 2]| node(flex(FlexDirection::Row), edits.map(tile).into());
    let added = |inside: &Node| cost(inside, 4) - cost(inside, 3);
    let same = |_: &mut BoxStyle| {};
    let once = added(&declined());
    assert_eq!(added(&row([same; 2])), once);
    // The basis replaces a width.
    let widths: [fn(&mut BoxStyle); 2] = [
        |s| s.size[0] = px(70.),
        |s| s.size[0] = LengthValue::Percent(0.5),
    ];
    for width in widths {
        assert_eq!(added(&row([same, width])), once);
    }
    let by_content = |s: &mut BoxStyle| s.min_size[1] = LengthValue::Auto;
    let others: [[fn(&mut BoxStyle); 2]; 7] = [
        [by_content; 2],
        [same, by_content],
        [same, |s| s.aspect_ratio = Some(AspectRatio::new(1., 2.))],
        [same, |s| s.aspect_ratio = None],
        [same, |s| s.min_size[1] = px(70.)],
        [same, |s| s.flex_basis = px(80.)],
        [same, |s| s.size[1] = px(20.)],
    ];
    for (i, edits) in others.into_iter().enumerate() {
        assert!(added(&row(edits)) > once, "{i}");
    }
}

/// A percentage reads the height of its column however many columns are around that.
#[test]
fn a_percentage_below_many_columns_has_them_laid_out_again() {
    let item = |height| {
        let mut s = style(Display::Block);
        s.size = [px(10.), height];
        node(s, vec![])
    };
    let half = item(LengthValue::Percent(0.5));
    let column = node(flex(FlexDirection::Column), vec![item(px(40.)), half]);
    for depth in [8, 31, 32, 33, 40] {
        cost(&column, depth);
    }
}

/// Each column is measured at its content height and laid out again at the height it takes, which
/// asks for the columns inside at their content height once more. An item around a general answer
/// keeps that layout for them, or each column would add more work than the one around it.
#[test]
fn an_item_measured_once_answers_when_the_columns_around_it_are_laid_out_again() {
    let held = || node(flex(FlexDirection::Column), vec![declined()]);
    let cost = |depth| {
        let mut page = flex(FlexDirection::Column);
        page.size = [px(300.), px(400.)];
        let around = |inside, _| {
            let mut column = flex(FlexDirection::Column);
            (column.flex_grow, column.flex_basis) = (1., LengthValue::Percent(0.));
            node(column, vec![inside, held()])
        };
        let page = node(page, vec![(0..depth).fold(held(), around)]);
        let (tree, charges) = solve_and_charge(&page, u32::MAX);
        assert_eq!(boxes(&tree), boxes(&solve(&page, 1)));
        charges
    };
    let costs = [2, 3, 4, 5].map(cost);
    let added = [1, 2, 3].map(|i| costs[i] - costs[i - 1]);
    assert_eq!(added, [added[0]; 3]);
}

fn copy(Node(s, measured, children): &Node) -> Node {
    Node(s.clone(), *measured, children.iter().map(copy).collect())
}

/// A line of vertical text has a padding of a part of its height, which is definite only once the
/// row has stretched the text.
#[test]
fn an_item_that_reads_the_height_it_is_given_is_laid_out_again() {
    let mut vertical = flex(FlexDirection::Column);
    vertical.writing.mode = WritingMode::VerticalRl;
    let mut padded = style(Display::Block);
    padded.padding[3] = LengthValue::Percent(0.05);
    let words = node(style(Display::Block), vec![text(style(Display::Block))]);
    let row = node(
        flex(FlexDirection::Row),
        vec![node(vertical, vec![node(padded, vec![]), words])],
    );
    let page = node(flex(FlexDirection::Column), vec![row]);
    let root = node(style(Display::Block), vec![page]);
    let general = boxes(&solve(&root, 1));
    for layout in LAYOUTS {
        assert_eq!(boxes(&layout(&root)), general);
    }
}

/// A box with a ratio that its content makes higher gives a percentage inside it the height from
/// the ratio, until the item around it is stretched and so has a height (CSS Flexbox 1 §9.4, step
/// 11). A grid stretches such an item only if told to (CSS Grid 2 §6.2). The percentage is
/// - in a grid: 25px in Chromium and Firefox;
/// - in a grid that stretches it, and in a row: 25px in Chromium, 42.5px in Firefox;
/// - in a row that wraps: 25px in Chromium, 42.5px in Firefox, and 25px here.
#[test]
fn a_box_higher_than_its_ratio_is_laid_out_again_in_an_item_that_has_its_height() {
    let box_of = |width: f32, height| {
        let mut s = style(Display::Block);
        s.size = [px(width), height];
        node(s, vec![])
    };
    let page = |inner: BoxStyle, align| {
        let mut item = style(Display::Block);
        item.align_self = align;
        (item.size[0], item.min_size[0]) = (px(100.), px(0.));
        item.aspect_ratio = Some(AspectRatio::new(2., 1.));
        let half = box_of(100., LengthValue::Percent(0.5));
        let item = node(item, vec![half, box_of(100., px(60.))]);
        node(flex(FlexDirection::Column), vec![node(inner, vec![item])])
    };
    let expect_aligned = |inner, align, half: f32| {
        assert_boxes(
            page(inner, align),
            &[
                [0., 0., 320., 85.],
                [0., 0., 320., 85.],
                [0., 0., 100., 85.],
                [0., 0., 100., half],
                [0., half, 100., 60.],
            ],
        );
    };
    let expect = |inner, half| expect_aligned(inner, AlignSelf::Auto, half);
    expect(flex(FlexDirection::Row), 42.5);
    expect(style(Display::Grid), 25.);
    expect_aligned(style(Display::Grid), AlignSelf::Stretch, 42.5);
    let mut stretching = style(Display::Grid);
    stretching.align_items = AlignItems::Stretch;
    expect(stretching, 42.5);
    // A row that wraps does not stretch the item to its own height, and neither does a block.
    let mut wrapping = flex(FlexDirection::Row);
    wrapping.flex_wrap = FlexWrap::Wrap;
    expect(wrapping, 25.);
    expect(style(Display::Block), 25.);
}

/// The `flex-basis` of a column's item is a percentage of a height too.
#[test]
fn a_flex_basis_in_a_column_higher_than_its_ratio_follows_its_height() {
    let mut column_of_ratio = flex(FlexDirection::Column);
    column_of_ratio.aspect_ratio = Some(AspectRatio::new(1., 1.));
    let mut content = style(Display::Block);
    content.size = [px(100.), px(20.)];
    content.flex_shrink = 0.;
    // The parts of the second page fit into the height from the ratio.
    for (share, item, height) in [(1., 120., 120.), (0.5, 100., 50.)] {
        let mut part = style(Display::Block);
        (part.flex_basis, part.flex_shrink) = (LengthValue::Percent(share), 0.);
        let parts = vec![node(part, vec![]), node(content.clone(), vec![])];
        let row = node(
            flex(FlexDirection::Row),
            vec![node(column_of_ratio.clone(), parts)],
        );
        assert_boxes(
            node(flex(FlexDirection::Column), vec![row]),
            &[
                [0., 0., 320., item],
                [0., 0., 320., item],
                [0., 0., 100., item],
                [0., 0., 100., height],
                [0., height, 100., 20.],
            ],
        );
    }
}

fn sized(width: f32, height: f32) -> Node {
    let mut s = style(Display::Block);
    s.size = [px(width), px(height)];
    s.flex_shrink = 0.;
    node(s, vec![])
}

/// The height that a row gets widens an image that the row stretches or that reads this height, but
/// none that the row aligns in another way.
#[test]
fn a_row_around_an_image_that_it_does_not_stretch_is_laid_out_once() {
    let row = |edit: fn(&mut BoxStyle, &mut BoxStyle)| {
        let mut row = flex(FlexDirection::Row);
        let mut picture = style(Display::Block);
        picture.flex_shrink = 0.;
        edit(&mut row, &mut picture);
        node(row, vec![image(picture), sized(30., 60.)])
    };
    let added = |inside: &Node| cost(inside, 4) - cost(inside, 3);
    let once = added(&row(|_, picture| picture.size[0] = px(40.)));
    let kept: [fn(&mut BoxStyle, &mut BoxStyle); 3] = [
        |row, _| row.align_items = AlignItems::FlexStart,
        |_, picture| picture.align_self = AlignSelf::Center,
        |_, picture| picture.margin[0] = LengthValue::Auto,
    ];
    assert_eq!(kept.map(|edit| added(&row(edit))), [once; 3]);
    let widened: [fn(&mut BoxStyle, &mut BoxStyle); 2] = [
        |_, _| {},
        |row, picture| {
            row.align_items = AlignItems::FlexStart;
            picture.size[1] = LengthValue::Percent(1.);
        },
    ];
    for edit in widened {
        for layout in LAYOUTS {
            let page = node(low_page(), vec![row(edit)]);
            assert_eq!(boxes(&layout(&page))[2], [0., 0., 120., 60.]);
        }
    }
}

/// Once the height of a grid is definite, so is its row's before the columns are sized, which widens
/// an image that the row stretches. The grid is as wide unless the column around stretches it.
#[test]
fn a_grid_that_a_column_does_not_stretch_follows_an_image_in_it() {
    for (align, width) in [(AlignSelf::FlexStart, 120.), (AlignSelf::Stretch, 300.)] {
        let mut grid = style(Display::Grid);
        grid.grid.columns = vec![GridTrackSize::MaxContent].into();
        grid.grid.rows = vec![GridTrackSize::Fr(1.)].into();
        grid.min_size[1] = px(60.);
        grid.align_items = AlignItems::Stretch;
        grid.align_self = align;
        for layout in LAYOUTS {
            let grid = node(grid.clone(), vec![image(style(Display::Block))]);
            let laid_out = boxes(&layout(&node(low_page(), vec![grid])));
            assert_eq!(laid_out[1..], [[0., 0., width, 60.], [0., 0., 120., 60.]]);
        }
    }
}

/// Chromium's boxes. Flexible rows that share a minimum height give a ratio no width while the
/// grid is as high as its content, but do once a column of a definite height holds the grid.
#[test]
fn a_ratio_fills_flexible_rows_of_a_minimum_height_that_is_given() {
    let column = |full: bool| {
        let mut s = style(Display::Flex);
        s.flex_direction = FlexDirection::Column;
        if full {
            s.size[1] = LengthValue::Percent(1.);
        }
        s
    };
    let inside = |outer: Display, column: BoxStyle, grid: Node| {
        let block = node(style(Display::Block), vec![node(column, vec![grid])]);
        node(style(outer), vec![block])
    };
    let one = || vec![GridTrackSize::Fr(1.)];
    let three = || {
        let last = GridTrackSize::Length(px(24.));
        vec![GridTrackSize::Fr(1.), GridTrackSize::Auto, last]
    };
    for (rows, [width, height]) in [(one(), [567., 189.]), (three(), [495., 165.])] {
        let grid = || {
            let mut grid = style(Display::Grid);
            grid.min_size[1] = px(189.);
            grid.grid.rows = rows.clone();
            let mut item = style(Display::Block);
            item.aspect_ratio = Some(AspectRatio::new(3., 1.));
            node(grid, vec![node(item, vec![])])
        };
        let row = node(
            style(Display::Flex),
            vec![node(column(false), vec![grid()])],
        );
        let alone = node(
            style(Display::Block),
            vec![node(column(false), vec![grid()])],
        );
        for (page, expected) in [
            (inside(Display::Flex, column(true), grid()), [width, height]),
            (inside(Display::Grid, column(true), grid()), [width, height]),
            (row, [width, height]),
            (alone, [320., 106.65625]),
        ] {
            for tree in [
                solve(&page, u32::MAX),
                solve(&page, 1),
                solve_in_turn(&page),
            ] {
                assert_eq!(boxes(&tree).last().unwrap()[2..], expected, "{rows:?}");
            }
        }
    }
}

/// Chromium's boxes. As above, with a width of its own that is half of a column of 0px at first.
#[test]
fn a_percentage_width_beside_flexible_rows_follows_the_ratio() {
    for (align, height) in [(AlignSelf::Auto, 93.5), (AlignSelf::Stretch, 187.)] {
        let mut item = style(Display::Block);
        item.size[0] = LengthValue::Percent(0.5);
        item.align_self = align;
        item.aspect_ratio = Some(AspectRatio::new(3., 1.));
        let mut grid = style(Display::Grid);
        grid.min_size[1] = px(189.);
        grid.grid.columns = vec![GridTrackSize::Fr(1.); 2];
        grid.grid.rows = vec![GridTrackSize::Fr(1.), GridTrackSize::Length(px(2.))];
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let grid = node(grid, vec![node(item, vec![])]);
        let root = node(style(Display::Flex), vec![node(column, vec![grid])]);
        let boxes = [
            [0., 0., 320., 189.],
            [0., 0., 0., 189.],
            [0., 0., 0., 189.],
            [0., 0., 280.5, height],
        ];
        assert_boxes(root, &boxes);
    }
}

/// Chromium's boxes. A percentage in an item of such a row gives a ratio its width too, and that
/// widens the column of 36px. In Firefox the column stays 36px wide.
#[test]
fn a_percentage_in_a_flexible_row_of_a_minimum_height_that_is_given() {
    let mut inner = style(Display::Block);
    inner.size[1] = LengthValue::Percent(0.5);
    inner.aspect_ratio = Some(AspectRatio::new(3., 1.));
    let holder = node(style(Display::Block), vec![node(inner, vec![])]);
    let mut grid = style(Display::Grid);
    grid.min_size[1] = px(157.);
    let least = GridTrackSize::Length(px(24.));
    grid.grid.rows = vec![
        GridTrackSize::Length(px(31.)),
        GridTrackSize::MinMax(Box::new((least, GridTrackSize::Fr(1.)))),
        GridTrackSize::Auto,
    ];
    let grid = node(grid, vec![node(style(Display::Block), vec![]), holder]);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.size[1] = px(66.);
    column.max_size[0] = px(36.);
    let root = node(style(Display::Block), vec![node(column, vec![grid])]);
    let boxes = [
        [0., 0., 320., 66.],
        [0., 0., 36., 66.],
        [0., 0., 36., 157.],
        [0., 0., 189., 31.],
        [0., 31., 189., 126.],
        [0., 0., 189., 63.],
    ];
    assert_boxes(root, &boxes);
}

/// Chromium's boxes. As above, in a row that stretches a grid of a given width. In Firefox the
/// column stays 17px wide.
#[test]
fn a_row_gives_a_grid_of_a_given_width_its_minimum_height() {
    for (ratio, share, [width, height]) in [(3., 0.5, [283.5, 94.5]), (1., 1., [189., 189.])] {
        let mut inner = style(Display::Block);
        inner.min_size[1] = LengthValue::Percent(share);
        inner.aspect_ratio = Some(AspectRatio::new(ratio, 1.));
        let holder = node(style(Display::Block), vec![node(inner, vec![])]);
        let mut grid = style(Display::Grid);
        grid.size[0] = px(34.);
        grid.min_size[1] = px(189.);
        grid.grid.columns = vec![GridTrackSize::Auto; 2];
        grid.grid.rows = vec![GridTrackSize::Fr(1.)];
        let root = node(style(Display::Flex), vec![node(grid, vec![holder])]);
        let boxes = [
            [0., 0., 320., 189.],
            [0., 0., 34., 189.],
            [0., 0., width, 189.],
            [0., 0., width, height],
        ];
        assert_boxes(root, &boxes);
    }
}

/// Chromium's sizes of a box with a ratio in every kind of row, in a grid as high as its content
/// and in one with a minimum height. In Firefox the box is as wide as its column.
#[test]
fn every_kind_of_row_gives_a_ratio_its_height() {
    use GridTrackSize::{Auto, FitContent, Fr, Length, MaxContent, MinContent, MinLength};
    let share = LengthValue::Percent;
    let from = |least: f32, most| GridTrackSize::MinMax(Box::new((Length(px(least)), most)));
    let [sum, _] = calculations(&mut CalcTable::default());
    let half = GridTrackSize::MinMax(Box::new((Length(share(0.5)), Auto)));
    let forms: [(&[GridTrackSize], [f32; 2]); 21] = [
        (&[Length(px(60.))], [50., 50.]),
        (&[Auto], [55., 64.875]),
        (&[MinContent], [55., 55.]),
        (&[MaxContent], [55., 55.]),
        (&[FitContent(px(40.))], [55., 55.]),
        (&[from(10., Length(px(50.)))], [47.5, 47.5]),
        (&[from(10., Auto)], [55., 64.875]),
        (&[Fr(1.)], [55., 79.5]),
        (&[Fr(1.), Fr(2.)], [55., 55.]),
        (&[from(10., Fr(1.))], [55., 79.5]),
        (&[Length(share(0.5))], [48.75, 58.625]),
        (&[Length(share(0.5)), Fr(1.)], [48.75, 58.625]),
        (&[from(10., Length(share(0.5)))], [48.75, 58.625]),
        (&[half], [55., 66.6875]),
        (&[FitContent(share(0.5))], [55., 55.]),
        (&[MinLength([share(0.5), px(60.)])], [48.75, 50.]),
        (&[Length(sum)], [39.25, 41.21875]),
        (&[Fr(0.3), Fr(0.3)], [55., 55.]),
        (&[Fr(0.5), Fr(0.5)], [55., 58.625]),
        (&[from(10., Fr(0.5))], [40., 54.875]),
        (&[Length(px(40.))], [45., 45.]),
    ];
    let page = |rows: &[GridTrackSize], least: bool, more: &dyn Fn(&mut BoxStyle)| {
        let mut grid = style(Display::Grid);
        (grid.flex_basis, grid.flex_grow) = (px(0.), 1.);
        grid.size[0] = px(70.);
        if least {
            grid.min_size[1] = px(189.);
        }
        grid.grid.columns = vec![Auto; 2];
        grid.grid.rows = rows.to_vec();
        more(&mut grid);
        let mut ratio = style(Display::Block);
        ratio.aspect_ratio = Some(AspectRatio::new(1., 2.));
        let high = |height| {
            let mut s = style(Display::Block);
            s.size[1] = px(height);
            node(s, vec![])
        };
        let grid = node(grid, vec![node(ratio, vec![]), high(80.), high(30.)]);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        node(style(Display::Block), vec![node(column, vec![grid])])
    };
    let check = |page: Node, width: f32, name: &str| {
        for tree in [
            solve(&page, u32::MAX),
            solve(&page, 1),
            solve_in_turn(&page),
        ] {
            assert_eq!(boxes(&tree)[3][2..], [width, 2. * width], "{name}");
        }
    };
    let fill = |fit| {
        move |s: &mut BoxStyle| {
            let tracks = vec![Length(px(40.))];
            s.grid_container.auto_repeat[1] = Some(GridAutoRepeat { at: 0, tracks, fit });
        }
    };
    for (least, name) in [(false, "content"), (true, "minimum")] {
        for (rows, widths) in &forms {
            let width = widths[usize::from(least)];
            check(
                page(rows, least, &|_| ()),
                width,
                &format!("{rows:?}, {name}"),
            );
        }
        check(page(&[], least, &fill(false)), 45., name);
        check(page(&[], least, &fill(true)), 45., name);
        let gap = |s: &mut BoxStyle| s.gap[1] = LengthValue::Percent(0.1);
        check(
            page(&[], least, &gap),
            [55., 62.5][usize::from(least)],
            name,
        );
    }
}

/// Chromium's boxes. An item with a basis of zero, in a column as high as its content, is laid out
/// once only if nothing in it waits for a height.
#[test]
fn an_item_with_a_basis_of_zero_gives_its_grid_a_height() {
    let mut inner = style(Display::Block);
    inner.size[1] = LengthValue::Percent(0.5);
    inner.aspect_ratio = Some(AspectRatio::new(3., 1.));
    let holder = node(style(Display::Block), vec![node(inner, vec![])]);
    let mut grid = style(Display::Grid);
    grid.size[0] = px(34.);
    grid.min_size[1] = px(189.);
    grid.flex_basis = px(0.);
    grid.grid.columns = vec![GridTrackSize::Auto; 2];
    grid.grid.rows = vec![GridTrackSize::Fr(1.)];
    let mut row = style(Display::Flex);
    (row.flex_grow, row.flex_basis) = (1., px(0.));
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let row = node(row, vec![node(grid, vec![holder])]);
    let root = node(style(Display::Block), vec![node(column, vec![row])]);
    let boxes = [
        [0., 0., 320., 189.],
        [0., 0., 320., 189.],
        [0., 0., 320., 189.],
        [0., 0., 34., 189.],
        [0., 0., 283.5, 189.],
        [0., 0., 283.5, 94.5],
    ];
    assert_boxes(root, &boxes);
}

/// The rows of a grid at its maximum height share that once the grid's height is definite, and a
/// percentage in the grid refers to its row. A flex basis of zero makes the height definite, whether
/// of the grid or of the column around it. The boxes are Chromium's. From an automatic basis
/// Firefox's are those from zero.
#[test]
fn an_item_with_a_basis_of_zero_has_the_rows_of_its_grid_share_a_maximum() {
    let zero = px(0.);
    let auto = LengthValue::Auto;
    for (basis, share, middle) in [
        (zero, 1.5, 12.),
        (zero, 0.5, 8.),
        (auto, 1.5, 24.),
        (auto, 0.5, 16.),
    ] {
        for in_column in [true, false] {
            let mut least = style(Display::Block);
            least.min_size[1] = LengthValue::Percent(share);
            let words = || text(style(Display::Block));
            let mut grid = style(Display::Grid);
            grid.max_size[1] = px(40.);
            let mut item = node(grid, vec![words(), node(least, vec![words()]), words()]);
            let mut column = style(Display::Flex);
            column.flex_direction = FlexDirection::Column;
            let mut expected = vec![[0., 0., 320., 40.]; 3];
            if in_column {
                item = node(column.clone(), vec![item]);
                expected.push([0., 0., 320., 40.]);
            }
            item.0.flex_basis = basis;
            let last = if basis == auto { 32. } else { 24. };
            expected.extend([
                [0., 0., 320., 16.],
                [0., 16., 320., middle],
                [0., 0., 320., 16.],
                [0., last, 320., 16.],
            ]);
            let root = node(style(Display::Block), vec![node(column, vec![item])]);
            assert_boxes(root, &expected);
        }
    }
}

/// Chromium's boxes. A block with a definite height gives it to a child of a percentage height, and
/// so a width to a ratio in that. The row with `min-width: 0` has a definite height only in another
/// row. In Firefox the block stays 0px wide.
#[test]
fn a_block_gives_a_ratio_its_height_through_a_percentage() {
    let of = |mut s: BoxStyle, share: f32, kids: Vec<Node>| {
        s.size[1] = LengthValue::Percent(share);
        node(s, kids)
    };
    let ratio = || {
        let mut s = style(Display::Block);
        s.aspect_ratio = Some(AspectRatio::new(3., 1.));
        s
    };
    let leaf = || vec![node(ratio(), vec![])];
    let [grid, row, block] = [Display::Grid, Display::Flex, Display::Block].map(style);
    let kinds: [(&dyn Fn() -> Node, f32, &[f32]); 5] = [
        (&|| of(grid.clone(), 1., leaf()), 48., &[16., 16.]),
        (&|| of(row.clone(), 1., leaf()), 48., &[16., 16.]),
        (
            &|| of(block.clone(), 1., vec![of(row.clone(), 1., leaf())]),
            48.,
            &[16., 16., 16.],
        ),
        (&|| of(ratio(), 1., vec![]), 48., &[16.]),
        (&|| of(grid.clone(), 0.5, leaf()), 24., &[8., 8.]),
    ];
    for (kind, width, heights) in kinds {
        for nested in [true, false] {
            let mut side = style(Display::Block);
            side.size = [px(40.), px(16.)];
            let mut grower = style(Display::Flex);
            (grower.flex_grow, grower.min_size[0]) = (2., px(0.));
            let holder = node(style(Display::Block), vec![kind()]);
            let grid = node(style(Display::Grid), vec![holder]);
            let mut page = node(grower, vec![node(side, vec![]), grid]);
            let mut boxes = vec![[0., 0., 320., 16.]; 2];
            if nested {
                page = node(style(Display::Flex), vec![page]);
                boxes.push([0., 0., 320., 16.]);
            }
            boxes.push([0., 0., 40., 16.]);
            boxes.push([40., 0., if nested { width } else { 0. }, 16.]);
            boxes.push([0., 0., width, 16.]);
            boxes.extend(heights.iter().map(|height| [0., 0., width, *height]));
            assert_boxes(node(style(Display::Block), vec![page]), &boxes);
        }
    }
}

/// Chromium's sizes of a grid just below, at and above its minimum height, and of a box with a
/// ratio in its first row. In Firefox that box is as wide as its column.
#[test]
fn flexible_rows_around_the_minimum_height_of_their_grid() {
    use GridTrackSize::{Auto, Fr, Length};
    let from = |least: f32| GridTrackSize::MinMax(Box::new((Length(px(least)), Fr(1.))));
    // The rows, the height of the grid's content, and the box's width with a minimum in pixels
    // and with one of half the height around the grid.
    let forms: [(Vec<GridTrackSize>, f32, [f32; 4]); 4] = [
        (vec![Fr(1.), Fr(2.)], 240., [55., 55., 55.078, 57.5]),
        (vec![Fr(1.), Fr(1.)], 160., [55., 55., 55.125, 58.75]),
        (vec![from(100.), Fr(1.)], 200., [60., 60., 60.125, 63.75]),
        (
            vec![from(50.), Fr(2.), Length(px(30.))],
            270.,
            [55., 55., 55.078, 57.5],
        ),
    ];
    let high = |height| {
        let mut s = style(Display::Block);
        s.size[1] = px(height);
        node(s, vec![])
    };
    for (rows, content, widths) in &forms {
        let gaps = 6. * (rows.len() - 1) as f32;
        for (edge, gap, sizing) in [
            (0., 0., BoxSizing::ContentBox),
            (5., gaps, BoxSizing::BorderBox),
            (5., gaps, BoxSizing::ContentBox),
        ] {
            for (index, over) in [-1., 0., 1., 30.].into_iter().enumerate() {
                for percent in [false, true] {
                    if percent && edge != 0. {
                        continue;
                    }
                    let inside = content + gap;
                    let outside = inside + 2. * edge;
                    let border = matches!(sizing, BoxSizing::BorderBox);
                    let least = over + if border { outside } else { inside };
                    let mut grid = style(Display::Grid);
                    grid.size[0] = px(70.);
                    grid.flex_shrink = 0.;
                    grid.box_sizing = sizing;
                    grid.padding = [px(edge); 4];
                    grid.gap[1] = px(if gap == 0. { 0. } else { 6. });
                    grid.grid.columns = vec![Auto; 2];
                    grid.grid.rows = rows.clone();
                    let mut column = style(Display::Flex);
                    column.flex_direction = FlexDirection::Column;
                    if percent {
                        grid.min_size[1] = LengthValue::Percent(0.5);
                        column.size[1] = px(2. * least);
                    } else {
                        grid.min_size[1] = px(least);
                    }
                    let mut ratio = style(Display::Block);
                    ratio.aspect_ratio = Some(AspectRatio::new(1., 2.));
                    let grid = node(grid, vec![node(ratio, vec![]), high(80.), high(30.)]);
                    let page = node(style(Display::Block), vec![node(column, vec![grid])]);
                    let width = match (percent, border) {
                        (true, _) => widths[index],
                        (_, true) => widths[0] - 5.,
                        _ => widths[0],
                    };
                    for layout in LAYOUTS {
                        let got = boxes(&layout(&page));
                        let name = format!("{rows:?} {sizing:?} {over} {percent}");
                        assert_eq!(got[2][3], outside + over.max(0.), "{name}");
                        assert!((got[3][2] - width).abs() < 0.02, "{name}: {}", got[3][2]);
                    }
                }
            }
        }
    }
}

/// Chromium's boxes. The first column gets its width only when the rows have their heights, and
/// moves the item in the fixed column behind it. In Firefox the first column has no width.
#[test]
fn an_item_moves_with_a_column_that_follows_the_rows() {
    use GridTrackSize::{Auto, Fr, Length};
    let least = GridTrackSize::MinMax(Box::new((Length(px(100.)), Fr(1.))));
    let half = Length(LengthValue::Percent(0.5));
    let forms = [
        (vec![least, Fr(1.)], 0., [200., 50.]),
        (vec![half.clone()], 0., [110., 40.]),
        (vec![half], 300., [300., 87.5]),
    ];
    for (rows, least, [height, width]) in forms {
        let mut grid = style(Display::Grid);
        grid.size[0] = px(200.);
        grid.flex_shrink = 0.;
        grid.min_size[1] = px(least);
        grid.justify_content = JustifyContent::FlexStart;
        grid.grid.columns = vec![Auto, Length(px(20.))];
        grid.grid.rows = rows;
        let mut ratio = style(Display::Block);
        ratio.aspect_ratio = Some(AspectRatio::new(1., 2.));
        let high = |height| {
            let mut s = style(Display::Block);
            s.size[1] = px(height);
            node(s, vec![])
        };
        let grid = node(grid, vec![node(ratio, vec![]), high(80.), high(30.)]);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let page = node(style(Display::Block), vec![node(column, vec![grid])]);
        for layout in LAYOUTS {
            let got = boxes(&layout(&page));
            assert_eq!(got[2], [0., 0., 200., height]);
            assert_eq!(got[3], [0., 0., width, 2. * width]);
            assert_eq!(got[4], [width, 0., 20., 80.]);
        }
    }
}

/// A column of automatic height lets its item start at its content height where the item's
/// `flex-basis` is a percentage. A grid that is then held at its maximum height sizes its rows for
/// that height if it also has a definite height, and else keeps them at their content heights. The
/// heights are Chromium's. Firefox sizes the rows again in each of these grids.
#[test]
fn rows_fit_the_maximum_of_a_grid_with_a_height_in_a_column() {
    let of_height = |height| {
        let mut s = style(Display::Block);
        s.size[1] = height;
        s
    };
    let auto = LengthValue::Auto;
    let half = LengthValue::Percent(0.5);
    for (height, clipped) in [(px(120.), 10.), (px(15.), 10.), (auto, 40.), (half, 40.)] {
        let mut clips = of_height(auto);
        clips.overflow = [Overflow::Hidden; 2];
        let mut grid = style(Display::Grid);
        (grid.size[1], grid.max_size[1], grid.flex_basis) = (height, px(20.), half);
        let items = vec![
            node(clips, vec![node(of_height(px(40.)), vec![])]),
            node(of_height(px(10.)), vec![]),
        ];
        assert_boxes(
            node(flex(FlexDirection::Column), vec![node(grid, items)]),
            &[
                [0., 0., 320., 20.],
                [0., 0., 320., 20.],
                [0., 0., 320., clipped],
                [0., 0., 320., 40.],
                [0., clipped, 320., 10.],
            ],
        );
    }
}
