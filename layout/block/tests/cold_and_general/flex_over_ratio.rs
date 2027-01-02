//! Flex containers in a block that take their height from a ratio unless their content is higher
//! (CSS Sizing 4 §4.3). Chromium and Firefox give the sizes here, except where a test says so.
use super::*;

fn sized(width: LengthValue, height: LengthValue, kids: Vec<Node>) -> Node {
    let mut s = style(Display::Block);
    s.size = [width, height];
    node(s, kids)
}

fn fixed(width: f32, height: f32) -> Node {
    sized(px(width), px(height), vec![])
}

/// A container 320 wide and 80 high by its ratio.
fn ratio(edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.aspect_ratio = Some(AspectRatio::new(4., 1.));
    edit(&mut s);
    s
}

fn column(s: &mut BoxStyle) {
    s.flex_direction = FlexDirection::Column;
}

fn centred(s: &mut BoxStyle) {
    (s.justify_content, s.align_items) = (JustifyContent::Center, AlignItems::Center);
}

/// A block with a container of style `s` around `kids`, and a line below it, has these boxes.
fn assert_item(s: BoxStyle, kids: Vec<Node>, inside: &[[f32; 4]]) {
    let end = inside[0][3];
    let page = vec![node(s, kids), fixed(20., 16.)];
    let all = [&[[0., 0., 320., end + 16.]], inside, &[[0., end, 20., 16.]]];
    assert_boxes(node(style(Display::Block), page), &all.concat());
}

#[test]
fn a_ratio_gives_a_container_its_height_unless_its_content_is_higher() {
    let both = |s: &mut BoxStyle| {
        column(s);
        centred(s);
    };
    for (edit, height, item) in [
        (centred as fn(&mut BoxStyle), 30., [140., 25., 40., 30.]),
        (both, 30., [140., 25., 40., 30.]),
        (|_| {}, 30., [0., 0., 40., 30.]),
        (centred, 100., [140., 0., 40., 100.]),
        (both, 100., [140., 0., 40., 100.]),
        (column, 100., [0., 0., 40., 100.]),
    ] {
        let boxes = [[0., 0., 320., f32::max(height, 80.)], item];
        assert_item(ratio(edit), vec![fixed(40., height)], &boxes);
    }
}

#[test]
fn limits_hold_the_height_of_a_container() {
    for (height, edit) in [
        (80., (|s| s.min_size[1] = px(0.)) as fn(&mut BoxStyle)),
        (80., |s| s.overflow = [Overflow::Hidden; 2]),
        (90., |s| s.max_size[1] = px(90.)),
    ] {
        let boxes = [[0., 0., 320., height], [0., 0., 40., 100.]];
        assert_item(ratio(edit), vec![fixed(40., 100.)], &boxes);
    }
}

/// A limit of the height, and edges higher than the ratio makes the container, give an automatic
/// width another size through the ratio, but not a stated one. The edges do so in Chromium only:
/// Firefox leaves the container 320 wide.
#[test]
fn the_height_gives_an_automatic_width_another_size() {
    let limit = |s: &mut BoxStyle| s.max_size[1] = px(50.);
    let least = |s: &mut BoxStyle| s.min_size[1] = px(100.);
    let edges = |s: &mut BoxStyle| {
        (s.padding[0], s.padding[2]) = (px(45.), px(45.));
        s.box_sizing = BoxSizing::BorderBox;
    };
    for (edit, [width, height], y) in [
        (&limit as &dyn Fn(&mut BoxStyle), [200., 50.], 0.),
        (&least, [400., 100.], 0.),
        (&edges, [360., 150.], 45.),
    ] {
        let boxes = [[0., 0., width, height], [0., y, 40., 60.]];
        assert_item(ratio(edit), vec![fixed(40., 60.)], &boxes);
    }
    for (edit, height) in [(&limit as &dyn Fn(&mut BoxStyle), 50.), (&least, 100.)] {
        let stated = ratio(|s| {
            s.size[0] = px(120.);
            edit(s);
        });
        let boxes = [[0., 0., 120., height], [0., 0., 40., 60.]];
        assert_item(stated, vec![fixed(40., 60.)], &boxes);
    }
}

/// An item that stretches to the height from the ratio, or takes what is left of it, does not raise
/// the container, however high its content is. One that is as high as its content does.
#[test]
fn an_item_as_high_as_the_container_does_not_raise_it() {
    let high = || vec![fixed(20., 130.)];
    let item = |s: &BoxStyle| vec![node(s.clone(), high())];
    let plain = style(Display::Block);
    let mut grows = plain.clone();
    (grows.flex_grow, grows.flex_basis) = (1., LengthValue::Percent(0.));
    let mut low = grows.clone();
    low.min_size[1] = px(0.);
    for display in [Display::Block, Display::Flex] {
        let mut inner = plain.clone();
        inner.display = display;
        let boxes = [[0., 0., 320., 80.], [0., 0., 20., 80.], [0., 0., 20., 130.]];
        assert_item(ratio(|_| {}), item(&inner), &boxes);
        let boxes = [
            [0., 0., 320., 130.],
            [150., 0., 20., 130.],
            [0., 0., 20., 130.],
        ];
        assert_item(ratio(centred), item(&inner), &boxes);
    }
    for (inner, height) in [(&grows, 130.), (&low, 80.)] {
        let boxes = [
            [0., 0., 320., height],
            [0., 0., 320., height],
            [0., 0., 20., 130.],
        ];
        assert_item(ratio(column), item(inner), &boxes);
    }
}

/// A percentage of the height reads what the ratio gives.
#[test]
fn a_percentage_in_a_container_reads_the_height_from_the_ratio() {
    for edit in [|_: &mut BoxStyle| {}, column] {
        let half = sized(px(30.), LengthValue::Percent(0.5), vec![fixed(10., 120.)]);
        let boxes = [[0., 0., 320., 80.], [0., 0., 30., 40.], [0., 0., 10., 120.]];
        assert_item(ratio(edit), vec![half], &boxes);
    }
}

/// A percentage reads that height where another item raises the container too. An item of a row
/// stretches to the raised height: Firefox leaves it at the one from the ratio, 80.
#[test]
fn items_beside_one_that_raises_the_container() {
    let half = |kids| sized(px(30.), LengthValue::Percent(0.5), kids);
    let stretched = || node(style(Display::Block), vec![half(vec![])]);
    let boxes = |tail: &[[f32; 4]]| {
        let head = [[0., 0., 320., 130.], [0., 0., 30., 130.]];
        [&head[..], tail].concat()
    };
    let row = ratio(|_| {});
    let high = || fixed(30., 130.);
    assert_item(
        row.clone(),
        vec![high(), half(vec![])],
        &boxes(&[[30., 0., 30., 40.]]),
    );
    assert_item(
        row,
        vec![high(), stretched()],
        &boxes(&[[30., 0., 30., 130.], [0., 0., 30., 65.]]),
    );
    let below = fixed(40., 20.);
    assert_item(
        ratio(column),
        vec![high(), below],
        &[
            [0., 0., 320., 150.],
            [0., 0., 30., 130.],
            [0., 130., 40., 20.],
        ],
    );
}

/// A container costs what it does at a given height, also where its content is higher, or where it
/// has edges and limits that leave its width.
#[test]
fn a_container_with_a_ratio_is_laid_out_on_the_fast_path() {
    let work = |frame: BoxStyle| {
        let page = vec![node(frame, vec![fixed(56., 56.)]), fixed(20., 16.)];
        solve_and_charge(&node(style(Display::Block), page), u32::MAX).1
    };
    let held = |s: &mut BoxStyle| {
        s.padding = [px(5.); 4];
        (s.min_size[1], s.max_size[1]) = (px(30.), px(90.));
    };
    for edit in [centred as fn(&mut BoxStyle), column, |_| {}, held] {
        for width in [4., 9.] {
            let shape = |s: &mut BoxStyle| {
                edit(s);
                s.aspect_ratio = Some(AspectRatio::new(width, 1.));
            };
            for stated in [LengthValue::Auto, px(200.)] {
                let [ratio, given] = [None, Some(px(80.))].map(|height| {
                    let mut s = ratio(shape);
                    s.size[0] = stated;
                    if let Some(height) = height {
                        (s.aspect_ratio, s.size[1]) = (None, height);
                    }
                    work(s)
                });
                assert_eq!(ratio, given);
            }
        }
    }
}

/// The content of a lone growing item raises its column, also if it scrolls, but not from a basis of
/// a percentage.
#[test]
fn a_growing_item_that_scrolls_raises_its_column() {
    for overflow in [Overflow::Hidden, Overflow::Auto] {
        for (basis, height) in [(LengthValue::Auto, 128.), (LengthValue::Percent(0.), 80.)] {
            let mut scrolls = style(Display::Block);
            (scrolls.flex_grow, scrolls.flex_basis) = (1., basis);
            scrolls.overflow = [overflow; 2];
            let boxes = [
                [0., 0., 320., height],
                [0., 0., 320., height],
                [0., 0., 40., 128.],
            ];
            let item = node(scrolls, vec![fixed(40., 128.)]);
            assert_item(ratio(column), vec![item], &boxes);
        }
    }
}

/// The inset of a relative item is a part of the height from the ratio, not of the raised one.
#[test]
fn the_inset_of_an_item_reads_the_height_from_the_ratio() {
    for (side, y) in [(0, 40.), (2, -40.)] {
        let moved = || {
            let mut moved = fixed(40., 20.);
            moved.0.position = Position::Relative;
            moved.0.inset[side] = LengthValue::Percent(0.5);
            moved
        };
        let beside = [
            [0., 0., 320., 128.],
            [0., 0., 40., 128.],
            [40., y, 40., 20.],
        ];
        assert_item(ratio(|_| {}), vec![fixed(40., 128.), moved()], &beside);
        let below = [
            [0., 0., 320., 148.],
            [0., 0., 40., 128.],
            [0., 128. + y, 40., 20.],
        ];
        assert_item(ratio(column), vec![fixed(40., 128.), moved()], &below);
    }
}

/// The row of a grid gives a stretched item its height. Its ratio gives none, and higher content
/// still raises it.
#[test]
fn an_item_stretched_by_a_grid_has_the_height_of_its_row() {
    for (height, item, y) in [(30., 150., 60.), (200., 200., 0.)] {
        for edit in [|_: &mut BoxStyle| {}, column] {
            let mut tile = ratio(edit);
            centred(&mut tile);
            tile.size[0] = px(40.);
            let mut grid = style(Display::Grid);
            (grid.size[1], grid.align_items) = (px(150.), AlignItems::Stretch);
            let boxes = [
                [0., 0., 320., 150.],
                [0., 0., 40., item],
                [15., y, 10., height],
            ];
            assert_boxes(
                node(grid, vec![node(tile, vec![fixed(10., height)])]),
                &boxes,
            );
        }
    }
}

/// A text that the height from the ratio cuts has the baseline of its line, as the row is raised.
#[test]
fn a_text_in_a_raised_row_keeps_its_baseline() {
    let mut low = ratio(|_| {});
    low.aspect_ratio = Some(AspectRatio::new(64., 1.));
    let mut words = text(style(Display::Block));
    words.1 = Source::Fallback;
    let page = node(
        style(Display::Block),
        vec![node(low, vec![words, fixed(20., 40.)])],
    );
    let read = |budget| {
        let tree = solve(&page, budget);
        let text = tree.fragments.iter().find(|f| f.size.width == units(80));
        text.unwrap().baselines.first
    };
    assert_eq!([u32::MAX, 1].map(read), [Some(units(20)); 2]);
}
