//! Items of a column that take their height from a ratio unless their content is higher
//! (CSS Sizing 4 §4.3). Chromium and Firefox give the sizes here, except where a test says so.
use super::*;

const AUTO: LengthValue = LengthValue::Auto;

fn sized(width: LengthValue, height: LengthValue) -> Node {
    let mut s = style(Display::Block);
    s.size = [width, height];
    node(s, vec![])
}

fn fixed(width: f32, height: f32) -> Node {
    sized(px(width), px(height))
}

fn line() -> Node {
    sized(AUTO, px(16.))
}

fn column(edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = FlexDirection::Column;
    edit(&mut s);
    s
}

fn ratio(width: f32, edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.aspect_ratio = Some(AspectRatio::new(width, 1.));
    edit(&mut s);
    s
}

fn centred(s: &mut BoxStyle) {
    s.justify_content = JustifyContent::Center;
    s.align_items = AlignItems::Center;
}

/// A page with these items in a column.
fn page(items: Vec<Node>) -> Node {
    node(column(|_| {}), items)
}

#[test]
fn a_ratio_gives_the_height_unless_the_content_is_higher() {
    let of = |height, rest: &[[f32; 4]]| [&[[0., 0., 320., height]], rest].concat();
    for (w, [icon, height, y]) in [(2., [48., 160., 56.]), (8., [60., 60., 0.])] {
        let frame = ratio(w, centred);
        assert_boxes(
            page(vec![node(frame, vec![fixed(48., icon)]), line()]),
            &of(
                height + 16.,
                &[
                    [0., 0., 320., height],
                    [136., y, 48., icon],
                    [0., height, 320., 16.],
                ],
            ),
        );
    }
    let padded = |s: &mut BoxStyle| {
        s.box_sizing = BoxSizing::ContentBox;
        s.size[0] = px(100.);
        s.padding = [px(10.); 4];
    };
    for (content, height) in [(30., 70.), (70., 90.)] {
        assert_boxes(
            page(vec![
                node(ratio(2., padded), vec![fixed(20., content)]),
                line(),
            ]),
            &of(
                height + 16.,
                &[
                    [0., 0., 120., height],
                    [10., 10., 20., content],
                    [0., height, 320., 16.],
                ],
            ),
        );
    }
    let inner = node(ratio(2., |s| s.size[0] = px(100.)), vec![fixed(10., 70.)]);
    let outer = ratio(4., |s| s.flex_direction = FlexDirection::Column);
    assert_boxes(
        page(vec![node(outer, vec![inner, line()])]),
        &of(
            86.,
            &[
                [0., 0., 320., 86.],
                [0., 0., 100., 70.],
                [0., 0., 10., 70.],
                [0., 70., 320., 16.],
            ],
        ),
    );
}

/// The content's height counts up to the maximum height, and up to the height that the ratio gives
/// at the maximum width. A given minimum leaves the content out. A basis replaces the height from
/// the ratio, but not the least one.
#[test]
fn limits_and_a_basis_hold_the_height() {
    let limited = |w: f32, width, edit: &dyn Fn(&mut BoxStyle)| {
        ratio(w, |s| {
            s.size[0] = width;
            edit(s);
        })
    };
    let full = LengthValue::Percent(1.);
    let widest = |width| limited(1., width, &|s| s.max_size[0] = px(100.));
    let highest = |most| limited(1., px(100.), &|s| s.max_size[1] = px(most));
    let wide = limited(2., px(50.), &|s| s.min_size[0] = px(80.));
    let based = |basis| limited(2., px(100.), &|s| s.flex_basis = px(basis));
    let held = limited(2., px(100.), &|s| {
        (s.flex_basis, s.max_size[1]) = (px(20.), px(40.))
    });
    let least = |height| limited(2., px(100.), &|s| s.min_size[1] = px(height));
    for (s, content, [width, height]) in [
        (widest(full), 30., [100., 100.]),
        (widest(full), 150., [100., 100.]),
        (widest(px(80.)), 90., [80., 90.]),
        (widest(px(80.)), 150., [80., 100.]),
        (highest(60.), 30., [100., 60.]),
        (highest(120.), 150., [100., 120.]),
        (wide.clone(), 30., [80., 40.]),
        (wide, 60., [80., 60.]),
        (based(20.), 30., [100., 50.]),
        (based(20.), 70., [100., 70.]),
        (based(90.), 30., [100., 90.]),
        (held, 30., [100., 40.]),
        (least(0.), 70., [100., 50.]),
        (least(20.), 70., [100., 50.]),
        (least(60.), 70., [100., 60.]),
    ] {
        assert_boxes(
            page(vec![node(s, vec![fixed(20., content)]), line()]),
            &[
                [0., 0., 320., height + 16.],
                [0., 0., width, height],
                [0., 0., 20., content],
                [0., height, 320., 16.],
            ],
        );
    }
}

/// An item that is not stretched is as wide as its content, or as the height makes it that its
/// content gives it.
#[test]
fn an_item_as_wide_as_its_content_follows_its_height() {
    for (content, width, height) in [(30., 100., 50.), (70., 140., 70.)] {
        let centre = ratio(2., |s| s.align_self = AlignSelf::Center);
        assert_boxes(
            page(vec![node(centre, vec![fixed(100., content)]), line()]),
            &[
                [0., 0., 320., height + 16.],
                [(320. - width) / 2., 0., width, height],
                [0., 0., 100., content],
                [0., height, 320., 16.],
            ],
        );
    }
}

/// The height is definite, so a percentage inside reads it, and a stretched box fills it.
#[test]
fn what_is_inside_reads_the_height_that_the_ratio_or_the_content_gives() {
    for (content, height) in [(30., 80.), (100., 100.)] {
        for (own, inside) in [(AUTO, height), (LengthValue::Percent(0.5), height / 2.)] {
            let frame = ratio(4., |_| {});
            assert_boxes(
                page(vec![node(
                    frame,
                    vec![sized(px(20.), own), fixed(20., content)],
                )]),
                &[
                    [0., 0., 320., height],
                    [0., 0., 320., height],
                    [0., 0., 20., inside],
                    [20., 0., 20., content],
                ],
            );
        }
    }
}

/// An item neither shrinks below the height from its ratio nor below its content.
#[test]
fn the_column_shares_its_height_from_the_height_of_the_ratio() {
    let of = |height, w, edit: fn(&mut BoxStyle), content| {
        let items = vec![
            node(ratio(w, edit), vec![fixed(20., content)]),
            fixed(50., 40.),
        ];
        node(column(|s| s.size[1] = px(height)), items)
    };
    for (content, height) in [(30., 160.), (170., 170.)] {
        assert_boxes(
            of(100., 2., |_| {}, content),
            &[
                [0., 0., 320., 100.],
                [0., 0., 320., height],
                [0., 0., 20., content],
                [0., height, 50., 0.],
            ],
        );
    }
    assert_boxes(
        of(300., 4., |s| s.flex_grow = 1., 30.),
        &[
            [0., 0., 320., 300.],
            [0., 0., 320., 260.],
            [0., 0., 20., 30.],
            [0., 260., 50., 40.],
        ],
    );
}

/// Two rows that share the height of a square board, and two that are higher than it together.
#[test]
fn rows_share_the_height_of_a_board() {
    let share = |s: &mut BoxStyle| {
        s.flex_grow = 1.;
        s.flex_basis = LengthValue::Percent(0.);
    };
    let board = |w, edit: fn(&mut BoxStyle)| {
        ratio(w, |s| {
            s.flex_direction = FlexDirection::Column;
            edit(s);
        })
    };
    let row = |inside| {
        let mut row = style(Display::Flex);
        share(&mut row);
        row.min_size[1] = px(0.);
        row.gap = [px(3.); 2];
        let mut cell = style(Display::Block);
        share(&mut cell);
        let mut full = style(Display::Flex);
        share(&mut full);
        full.size[1] = LengthValue::Percent(1.);
        node(row, vec![node(cell, vec![]), node(full, inside)])
    };
    let half = sized(LengthValue::Percent(0.5), LengthValue::Percent(0.5));
    let square = board(1., |s| {
        s.box_sizing = BoxSizing::BorderBox;
        s.size[0] = LengthValue::Percent(1.);
        s.padding = [px(6.); 4];
        s.gap = [px(3.); 2];
    });
    assert_boxes(
        page(vec![node(square, vec![row(vec![half]), row(vec![])])]),
        &[
            [0., 0., 320., 320.],
            [0., 0., 320., 320.],
            [6., 6., 308., 152.5],
            [0., 0., 152.5, 152.5],
            [155.5, 0., 152.5, 152.5],
            [0., 0., 76.25, 76.25],
            [6., 161.5, 308., 152.5],
            [0., 0., 152.5, 152.5],
            [155.5, 0., 152.5, 152.5],
        ],
    );
    let row = |height| {
        let mut row = style(Display::Flex);
        share(&mut row);
        node(row, vec![fixed(20., height)])
    };
    assert_boxes(
        page(vec![node(board(8., |_| {}), vec![row(30.), row(10.)])]),
        &[
            [0., 0., 320., 40.],
            [0., 0., 320., 40.],
            [0., 0., 320., 30.],
            [0., 0., 20., 30.],
            [0., 30., 320., 10.],
            [0., 0., 20., 10.],
        ],
    );
}

/// The height from the ratio breaks the lines of a wrapping column, so without that height its
/// content is no measure.
#[test]
fn a_wrapping_column_breaks_its_lines_at_the_height_from_the_ratio() {
    let wraps = ratio(4., |s| {
        s.flex_direction = FlexDirection::Column;
        s.flex_wrap = FlexWrap::Wrap;
        s.align_content = AlignContent::FlexStart;
    });
    assert_boxes(
        page(vec![node(wraps, vec![fixed(20., 50.), fixed(30., 50.)])]),
        &[
            [0., 0., 320., 80.],
            [0., 0., 320., 80.],
            [0., 0., 20., 50.],
            [20., 0., 30., 50.],
        ],
    );
}

/// The columns around such an item stay on the fast path: each costs what it does around a box of
/// a given height.
#[test]
fn a_column_lays_out_an_item_with_a_ratio_on_the_fast_path() {
    let work = |frame: &BoxStyle, depth| {
        let inside = page(vec![node(frame.clone(), vec![fixed(48., 48.)]), line()]);
        let page = (0..depth).fold(inside, |inside, _| page(vec![inside]));
        solve_and_charge(&page, u32::MAX).1
    };
    let mut given = ratio(2., centred);
    (given.aspect_ratio, given.size[1]) = (None, px(160.));
    for frame in [
        ratio(2., centred),
        ratio(2., |s| s.size[0] = LengthValue::Percent(1.)),
        ratio(8., centred),
    ] {
        let [ratio, height] = [&frame, &given].map(|s| work(s, 4) - work(s, 1));
        assert_eq!(ratio, height);
    }
}

/// In a row or a block the content raises the box above its ratio as well.
#[test]
fn a_row_and_a_block_hold_such_a_box_too() {
    let inside = |w, height| node(ratio(w, centred), vec![fixed(48., height)]);
    for (w, icon, height, y) in [(2., 48., 160., 56.), (8., 60., 60., 0.)] {
        assert_boxes(
            node(style(Display::Block), vec![inside(w, icon), line()]),
            &[
                [0., 0., 320., height + 16.],
                [0., 0., 320., height],
                [136., y, 48., icon],
                [0., height, 320., 16.],
            ],
        );
    }
    let tile = |height| {
        let equal = |s: &mut BoxStyle| {
            centred(s);
            (s.flex_grow, s.flex_basis) = (1., LengthValue::Percent(0.));
        };
        node(ratio(1., equal), vec![fixed(24., height)])
    };
    let mut row = style(Display::Flex);
    row.align_items = AlignItems::FlexStart;
    assert_boxes(
        node(row, vec![tile(200.), tile(24.)]),
        &[
            [0., 0., 320., 200.],
            [0., 0., 160., 200.],
            [68., 0., 24., 200.],
            [160., 0., 160., 160.],
            [68., 68., 24., 24.],
        ],
    );
}

/// A height of its own, in pixels or as a percentage, leaves the ratio only the width.
#[test]
fn a_given_height_is_not_raised() {
    for height in [px(40.), LengthValue::Percent(0.2)] {
        let of = |edit: &dyn Fn(&mut BoxStyle)| {
            let s = ratio(2., |s| {
                s.size[1] = height;
                edit(s);
            });
            let list = column(|s| s.size[1] = px(200.));
            node(list, vec![node(s, vec![fixed(20., 70.)]), line()])
        };
        let boxes = |width| {
            [
                [0., 0., 320., 200.],
                [0., 0., width, 40.],
                [0., 0., 20., 70.],
                [0., 40., 320., 16.],
            ]
        };
        assert_boxes(of(&|_| {}), &boxes(320.));
        assert_boxes(of(&|s| s.size[0] = px(50.)), &boxes(50.));
        assert_boxes(of(&|s| s.align_self = AlignSelf::FlexStart), &boxes(80.));
    }
}

/// A percentage of a height that the column does not have leaves the height to the ratio. Higher
/// content does not raise it in Chromium; Firefox makes the box 60 high.
#[test]
fn a_percentage_of_no_height_is_not_raised() {
    for content in [30., 60.] {
        let frame = ratio(8., |s| s.size[1] = LengthValue::Percent(0.5));
        assert_boxes(
            page(vec![node(frame, vec![fixed(20., content)]), line()]),
            &[
                [0., 0., 320., 56.],
                [0., 0., 320., 40.],
                [0., 0., 20., content],
                [0., 40., 320., 16.],
            ],
        );
    }
}

/// Each box asks for the height of its content and then lays it out at its own height.
#[test]
fn boxes_inside_each_other_do_not_multiply_the_work() {
    let frame = ratio(2., |s| {
        s.flex_direction = FlexDirection::Column;
        s.padding = [px(1.); 4];
    });
    let work = |depth| {
        let inside = node(ratio(8., centred), vec![fixed(20., 60.)]);
        let boxes = (0..depth).fold(inside, |inside, _| node(frame.clone(), vec![inside]));
        solve_and_charge(&page(vec![boxes]), u32::MAX).1
    };
    assert_eq!(work(12) - work(8), work(8) - work(4));
}

/// A percentage of the column's height limits the content as well.
#[test]
fn a_percentage_of_the_height_of_the_column_limits_the_content() {
    for (content, height) in [(0., 40.), (45., 45.), (80., 50.)] {
        let frame = ratio(3., |s| {
            (s.size[0], s.max_size[1]) = (px(120.), LengthValue::Percent(0.5));
        });
        let list = column(|s| s.size[1] = px(100.));
        assert_boxes(
            node(list, vec![node(frame, vec![fixed(20., content)])]),
            &[
                [0., 0., 320., 100.],
                [0., 0., 120., height],
                [0., 0., 20., content],
            ],
        );
    }
}

/// The lines of a wrapping column with a ratio follow the height it has when its content is asked
/// for, so the general solver also lays out a box around it for that question.
#[test]
fn a_wrapping_column_in_the_box_has_the_lines_of_the_general_solver() {
    let wrapping = ratio(1.5, |s| {
        (s.flex_direction, s.flex_wrap) = (FlexDirection::Column, FlexWrap::Wrap);
        (s.min_size[0], s.flex_basis) = (px(90.), px(20.));
    });
    for display in [Display::Flex, Display::Block] {
        let frame = ratio(160. / 60., |s| {
            (s.display, s.flex_direction) = (display, FlexDirection::Column);
        });
        let bars = [32., 32., 120.].map(|height| sized(AUTO, px(height)));
        let row = node(
            style(Display::Flex),
            vec![node(wrapping.clone(), bars.into())],
        );
        let list = node(column(|_| ()), vec![node(frame, vec![row])]);
        let page = node(style(Display::Block), vec![list]);
        let [fast, general] = [u32::MAX, 1].map(|budget| boxes(&solve(&page, budget)));
        assert_eq!(fast, general);
    }
}
