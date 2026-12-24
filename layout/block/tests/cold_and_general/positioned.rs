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
