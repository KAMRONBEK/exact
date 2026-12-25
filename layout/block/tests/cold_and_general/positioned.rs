//! Absolutely positioned boxes against Chromium's.
use super::*;

/// Content that reaches into the scrollport can be scrolled to, though its box ends before
/// it: 82px of content in 70px above a bottom edge (CSS Overflow 3 §2.2).
#[test]
fn content_of_a_box_out_of_reach_scrolls_where_it_can_be_reached() {
    let mut content = style(Display::Block);
    content.size[1] = px(82.);
    for display in [
        Display::Block,
        Display::Flex,
        Display::Grid,
        Display::GridLanes,
    ] {
        for (bottom, height, scrolled) in [(0., 70., 12), (1., 70., 11), (0., 90., 0)] {
            let mut scroller = style(display);
            scroller.position = Position::Relative;
            scroller.overflow = [Overflow::Hidden; 2];
            let mut above = style(Display::Block);
            above.position = Position::Absolute;
            above.inset[2] = px(bottom);
            above.size = [px(80.), px(height)];
            let child = node(above, vec![node(content.clone(), vec![])]);
            assert_root(
                node(scroller, vec![child]),
                |f| f.scroll.as_ref().unwrap().overflow.height,
                units(scrolled),
            );
        }
    }
}

/// A fixed box takes no room in the box around it, so it widens neither the item that holds it nor
/// the tracks (CSS Position 3 §2.1). The boxes are Chromium's and Firefox's.
#[test]
fn a_fixed_box_in_a_grid_item_does_not_widen_its_column() {
    let fixed = BoxStyle {
        position: Position::Fixed,
        size: [px(40.), px(4.)],
        ..style(Display::Block)
    };
    let mut item = style(Display::Block);
    item.size[1] = px(16.);
    let mut grid = style(Display::Grid);
    grid.grid.columns = vec![GridTrackSize::Length(px(80.)), GridTrackSize::Auto];
    let fitted = BoxStyle {
        size: [
            LengthValue::Keyword(SizeKeyword::FitContent),
            LengthValue::Auto,
        ],
        ..style(Display::Block)
    };
    let items = vec![
        node(style(Display::Block), vec![]),
        node(item, vec![node(fixed, vec![])]),
    ];
    assert_boxes(
        node(
            style(Display::Block),
            vec![node(fitted, vec![node(grid, items)])],
        ),
        &[
            [0., 0., 320., 16.],
            [0., 0., 80., 16.],
            [0., 0., 80., 16.],
            [0., 0., 80., 16.],
            [80., 0., 0., 16.],
            [80., 0., 40., 4.],
        ],
    );
}

#[test]
fn an_absolute_text_wraps_again_after_an_edit_or_a_resize() {
    for display in [Display::Block, Display::Flex, Display::Grid] {
        for inset in [[Some(0.), None, None, Some(0.)], [None; 4]] {
            let root = || absolute_texts(style(display), &[inset]);
            for width in [60., 300.] {
                let mut resized = root().0;
                resized.size[0] = px(width);
                assert_edit(root(), &[], resized);
            }
            let mut moved = root().2[0].0.clone();
            moved.inset = [px(0.), px(30.), LengthValue::Auto, LengthValue::Auto];
            assert_edit(root(), &[0], moved);
        }
    }
}

/// An absolute box without insets stands where the flow would have put it, below the margins
/// before it. Margins that collapse through the containing block move the block instead. The
/// boxes are those of Chromium and Firefox.
#[test]
fn an_absolute_box_without_insets_stands_in_the_flow() {
    let high = |height, [top, bottom]: [f32; 2]| {
        let mut s = style(Display::Block);
        s.size[1] = height;
        s.margin = [px(top), px(0.), px(bottom), px(0.)];
        s
    };
    let sized = |height: f32, margins| node(high(px(height), margins), vec![]);
    let empty = |margins| node(high(LengthValue::Auto, margins), vec![]);
    let placed = |inset: [Option<f32>; 4], margin: f32| {
        let mut s = style(Display::Block);
        s.position = Position::Absolute;
        s.size = [px(20.), px(5.)];
        s.inset = inset.map(|v| v.map_or(LengthValue::Auto, px));
        s.margin = [px(margin); 4];
        node(s, vec![])
    };
    let absolute = || placed([None; 4], 0.);
    let relative = |padding: f32, top: f32| {
        let mut s = high(LengthValue::Auto, [top, 0.]);
        s.position = Position::Relative;
        s.size[0] = px(200.);
        s.padding = [px(padding); 4];
        s
    };
    let ending = || node(style(Display::Block), vec![sized(4., [0., 20.])]);

    let after_a_margin = vec![sized(10., [0., 12.]), absolute(), sized(10., [30., 0.])];
    assert_boxes(
        node(relative(0., 0.), after_a_margin),
        &[
            [0., 0., 200., 50.],
            [0., 0., 200., 10.],
            [0., 40., 200., 10.],
            [0., 22., 20., 5.],
        ],
    );
    assert_boxes(
        node(relative(0., 0.), vec![ending(), absolute()]),
        &[
            [0., 0., 200., 24.],
            [0., 0., 200., 4.],
            [0., 0., 200., 4.],
            [0., 24., 20., 5.],
        ],
    );
    let mut higher = ending();
    higher.0 = high(px(10.), [0., 12.]);
    assert_boxes(
        node(
            relative(3., 0.),
            vec![higher, empty([14., 14.]), absolute()],
        ),
        &[
            [0., 0., 206., 30.],
            [3., 3., 200., 10.],
            [0., 0., 200., 4.],
            [3., 27., 200., 0.],
            [3., 27., 20., 5.],
        ],
    );
    let one_axis = [[None, None, None, Some(30.)], [Some(1.), None, None, None]];
    let mut children = vec![sized(10., [0., 12.])];
    children.extend(one_axis.map(|inset| placed(inset, 2.)));
    assert_boxes(
        node(relative(4., 0.), children),
        &[
            [0., 0., 208., 30.],
            [4., 4., 200., 10.],
            [32., 28., 20., 5.],
            [6., 3., 20., 5.],
        ],
    );

    let mut below = style(Display::Block);
    below.padding[0] = px(1.);
    for before in [None, Some([14., 14.])] {
        let mut children: Vec<_> = before.map(empty).into_iter().collect();
        children.extend([absolute(), sized(10., [30., 0.])]);
        let mut boxes = vec![[0., 0., 320., 41.], [0., 31., 200., 10.]];
        boxes.extend(before.map(|_| [0., 0., 200., 0.]));
        boxes.extend([[0., 0., 200., 10.], [0., 0., 20., 5.]]);
        let block = node(relative(0., 8.), children);
        assert_boxes(node(below.clone(), vec![block]), &boxes);
    }
}

/// A layout cut into small polls takes the general solvers where the fast paths need more units. The two
/// must agree in every field, for an absolute box of each display.
#[test]
fn absolute_boxes_without_insets_do_not_depend_on_the_budget() {
    let absolute = |display, margin| BoxStyle {
        position: Position::Absolute,
        margin: [margin; 4],
        ..style(display)
    };
    let displays = [Display::Block, Display::Inline, Display::Flex];
    for outer in [Display::Block, Display::Flex] {
        for margin in [px(0.), px(3.), LengthValue::Auto] {
            for display in displays {
                for inner in displays {
                    let sized = BoxStyle {
                        size: [px(40.), px(10.)],
                        ..absolute(display, margin)
                    };
                    let children = || {
                        vec![
                            node(absolute(inner, margin), vec![]),
                            text(absolute(inner, margin)),
                        ]
                    };
                    let root = node(
                        style(outer),
                        vec![
                            node(absolute(display, margin), children()),
                            node(sized, children()),
                        ],
                    );
                    let whole = solve(&root, u32::MAX);
                    for budget in [1, 7, 64] {
                        assert!(
                            solve(&root, budget) == whole,
                            "{inner:?} in {display:?} in {outer:?}, margins {margin:?}, budget {budget}"
                        );
                    }
                }
            }
        }
    }
}

/// A grid that contains its fixed children, as a transformed one does, places them in the grid
/// area they name, like absolute ones (CSS Grid 2 §10). The boxes are Chromium's and Firefox's.
#[test]
fn a_fixed_box_is_placed_in_the_grid_area_of_the_grid_that_contains_it() {
    let mut grid = columns(Display::Grid, &[80., 40.]);
    grid.contains_fixed = true;
    grid.size = [px(200.), px(30.)];
    grid.padding[0] = px(3.);
    let mut last = style(Display::Block);
    last.grid_item.placement[0] = [GridLine::Line(2), GridLine::Line(-1)];
    last.size = [LengthValue::Percent(0.5), px(10.)];
    let fixed = BoxStyle {
        position: Position::Fixed,
        ..last.clone()
    };
    let mut right = fixed.clone();
    right.inset[1] = px(5.);
    let end = BoxStyle {
        align_self: AlignSelf::End,
        ..fixed
    };
    let absolute = BoxStyle {
        position: Position::Absolute,
        ..last
    };
    let items = [right, end, absolute].map(|s| node(s, vec![])).into();
    assert_boxes(
        node(style(Display::Block), vec![node(grid, items)]),
        &[
            [0., 0., 320., 33.],
            [0., 0., 200., 33.],
            [95., 0., 20., 10.],
            [80., 23., 20., 10.],
            [80., 0., 20., 10.],
        ],
    );
}

/// Automatic margins share the space that the insets leave (CSS Positioned Layout 3, 4.2 to 4.4).
/// A box wider than that space stays at its start; one that is higher overflows it evenly.
#[test]
fn automatic_margins_centre_an_absolute_box_between_its_insets() {
    let auto = LengthValue::Auto;
    let absolute = |inset: [LengthValue; 4], margin: [LengthValue; 4], size: [f32; 2]| {
        let mut s = style(Display::Block);
        s.position = Position::Absolute;
        (s.inset, s.margin, s.size) = (inset, margin, size.map(px));
        s
    };
    let zero = [px(0.); 4];
    let mut full = absolute(zero, [auto; 4], [0., 0.]);
    full.min_size = [LengthValue::Percent(1.); 2];
    full.max_size = full.min_size;
    let mut filling = absolute(zero, [auto; 4], [0., 0.]);
    filling.size = [auto; 2];
    let crossed = [px(0.), px(150.), px(0.), px(150.)];
    let children = [
        absolute(zero, [auto; 4], [50., 40.]),
        absolute(zero, [auto; 4], [300., 140.]),
        absolute(
            [px(10.), px(20.), px(30.), px(0.)],
            [auto, px(10.), auto, auto],
            [50., 40.],
        ),
        absolute(zero, [px(0.), auto, auto, px(0.)], [50., 40.]),
        absolute([px(5.), auto, auto, px(5.)], [auto; 4], [50., 40.]),
        absolute(crossed, [auto; 4], [20., 20.]),
        full,
        filling,
    ];
    for display in [Display::Block, Display::Flex, Display::Grid] {
        let mut s = style(display);
        s.position = Position::Relative;
        s.size = [px(200.), px(100.)];
        let children = children.iter().map(|s| node(s.clone(), vec![])).collect();
        assert_boxes(
            node(s, children),
            &[
                [0., 0., 200., 100.],
                [75., 30., 50., 40.],
                [0., -20., 300., 140.],
                [120., 20., 50., 40.],
                [0., 0., 50., 40.],
                [5., 5., 50., 40.],
                [150., 40., 20., 20.],
                [0., 0., 200., 100.],
                [0., 0., 200., 100.],
            ],
        );
    }
}

/// Beside an automatic inset an automatic width shrinks to fit (CSS Positioned Layout 3, 5.1).
#[test]
fn an_absolute_box_with_children_is_as_wide_as_they_are() {
    let auto = LengthValue::Auto;
    let absolute = |display, inset: [LengthValue; 4], edit: fn(&mut BoxStyle), children| {
        let mut s = style(display);
        (s.position, s.inset) = (Position::Absolute, inset);
        edit(&mut s);
        node(s, children)
    };
    let line = |width, height| {
        let mut s = style(Display::Block);
        (s.size, s.flex_shrink) = ([width, px(height)], 0.);
        node(s, vec![])
    };
    let wide = || line(px(60.), 10.);
    let block = Display::Block;
    let left = |v| [auto, auto, auto, px(v)];
    let children = vec![
        absolute(
            block,
            [px(4.), auto, auto, px(10.)],
            |s| s.padding = [px(3.); 4],
            vec![wide()],
        ),
        absolute(
            block,
            [px(4.), px(10.), auto, auto],
            |_| (),
            vec![wide(), line(auto, 5.)],
        ),
        absolute(block, left(150.), |_| (), vec![wide()]),
        absolute(
            block,
            left(20.),
            |s| (s.min_size[0], s.margin[3]) = (px(90.), px(5.)),
            vec![wide()],
        ),
        absolute(
            Display::Flex,
            left(20.),
            |s| s.max_size[0] = px(70.),
            vec![wide(), wide()],
        ),
        absolute(
            block,
            left(20.),
            |_| (),
            vec![line(LengthValue::Percent(0.5), 10.), wide()],
        ),
    ];
    let mut s = style(block);
    (s.position, s.size) = (Position::Relative, [px(200.), px(100.)]);
    assert_boxes(
        node(s, children),
        &[
            [0., 0., 200., 100.],
            [10., 4., 66., 16.],
            [3., 3., 60., 10.],
            [130., 4., 60., 15.],
            [0., 0., 60., 10.],
            [0., 10., 60., 5.],
            [150., 0., 60., 10.],
            [0., 0., 60., 10.],
            [25., 0., 90., 10.],
            [0., 0., 60., 10.],
            [20., 0., 70., 10.],
            [0., 0., 60., 10.],
            [60., 0., 60., 10.],
            [20., 0., 60., 20.],
            [0., 0., 30., 10.],
            [0., 10., 60., 10.],
        ],
    );
}

/// By choice, as in Chromium, the content is a minimum of the width of an absolute box with a ratio
/// and a height, also beside a width of its own. Firefox keeps that width. In flow both do.
#[test]
fn an_absolute_box_with_a_height_and_a_ratio_is_as_wide_as_its_content() {
    let auto = LengthValue::Auto;
    let percent = LengthValue::Percent;
    for (position, wide) in [
        (Position::Absolute, 102.),
        (Position::Fixed, 102.),
        (Position::Static, 25.),
    ] {
        for display in [Display::Grid, Display::Flex, Display::Block] {
            for (size, minimum, expected) in [
                ([px(25.), px(0.)], auto, [wide, 0.]),
                ([px(25.), px(10.)], auto, [wide, 10.]),
                ([px(25.), auto], auto, [25., 25.]),
                ([px(25.), px(0.)], percent(0.05), [25., 0.]),
            ] {
                let mut inner = style(Display::Block);
                (inner.size[0], inner.flex_shrink) = (px(102.), 0.);
                let mut held = style(display);
                (held.position, held.size, held.min_size[0]) = (position, size, minimum);
                held.aspect_ratio = Some(AspectRatio::new(1., 1.));
                held.align_items = AlignItems::FlexStart;
                let mut around = style(Display::Block);
                around.position = Position::Relative;
                let [width, height] = expected;
                let line = if position == Position::Static {
                    height
                } else {
                    0.
                };
                assert_boxes(
                    node(around, vec![node(held, vec![node(inner, vec![])])]),
                    &[
                        [0., 0., 320., line],
                        [0., 0., width, height],
                        [0., 0., 102., 0.],
                    ],
                );
            }
        }
    }
    let mut held = style(Display::Block);
    (held.position, held.size) = (Position::Absolute, [px(30.), px(20.)]);
    held.aspect_ratio = Some(AspectRatio::new(16., 1.));
    let mut row = style(Display::Flex);
    row.position = Position::Relative;
    assert_boxes(
        node(row, vec![text(held)]),
        &[[0., 0., 320., 0.], [0., 0., 40., 20.]],
    );
}
