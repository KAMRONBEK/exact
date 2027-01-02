//! Boxes with `display: contents`, which are not made: their children are the parent's. The
//! expected boxes are Chromium's and Firefox's.
use super::*;

fn given(size: [f32; 2]) -> Node {
    let mut s = style(Display::Block);
    s.size = size.map(px);
    node(s, vec![])
}

#[test]
fn the_position_of_a_box_that_is_not_made_has_no_effect() {
    let mut fitted = style(Display::Flex);
    fitted.size[0] = LengthValue::Keyword(SizeKeyword::MaxContent);
    for position in [Position::Absolute, Position::Fixed] {
        for (parent, expected) in [
            (
                style(Display::Block),
                [[0., 0., 320., 30.], [0., 20., 30., 10.]],
            ),
            (fitted.clone(), [[0., 0., 70., 20.], [40., 0., 30., 10.]]),
        ] {
            let mut contents = style(Display::Contents);
            contents.position = position;
            let contents = node(contents, vec![given([40., 20.])]);
            let parent = node(parent, vec![contents, given([30., 10.])]);
            let root = node(style(Display::Block), vec![parent]);
            for layout in LAYOUTS {
                let boxes = boxes(&layout(&root));
                assert_eq!(boxes[1..], [expected[0], [0., 0., 40., 20.], expected[1]]);
            }
        }
    }
}

/// A column gives the row its height, which a percentage below the `contents` box reads. The row is
/// as high as its content of the first layout, where the image was 25px high.
#[test]
fn a_percentage_below_a_box_that_is_not_made_reads_the_height_of_the_row() {
    let mut page = style(Display::Flex);
    (page.flex_direction, page.size[0]) = (FlexDirection::Column, px(321.));
    let mut row = style(Display::Flex);
    (row.flex_wrap, row.flex_basis) = (FlexWrap::Wrap, px(0.));
    let mut image = style(Display::Block);
    image.size = [px(50.), LengthValue::Percent(0.5)];
    image.leaf_sizing = LeafSizing::Replaced {
        ratio_from_host: true,
    };
    let image = Node(image, Source::Loaded, vec![]);
    let contents = node(style(Display::Contents), vec![image]);
    let root = node(page, vec![node(row, vec![given([321., 32.]), contents])]);
    for layout in LAYOUTS {
        let boxes = boxes(&layout(&root));
        assert_eq!(boxes[1], [0., 0., 321., 57.]);
        assert_eq!(boxes[3], [0., 32., 50., 28.5]);
    }
}

/// As above, where the boxes are items of a column: one whose basis is a percentage, and one that
/// takes the space beside it only once the column has its height.
#[test]
fn an_item_below_a_box_that_is_not_made_reads_the_height_of_its_column() {
    let column = |basis| {
        let mut s = style(Display::Flex);
        (s.flex_direction, s.flex_basis) = (FlexDirection::Column, basis);
        s
    };
    let item = |height, grow, basis| {
        let mut s = style(Display::Block);
        (s.min_size[1], s.flex_grow, s.flex_basis) = (px(0.), grow, basis);
        node(s, vec![given([10., height])])
    };
    let contents = |item| node(style(Display::Contents), vec![item]);
    let [none, half] = [0., 0.5].map(LengthValue::Percent);
    let auto = LengthValue::Auto;
    for (items, expected) in [
        (vec![contents(item(20., 0., half))], vec![10.]),
        (
            vec![item(20., 1., none), contents(item(10., 1., auto))],
            vec![10., 20.],
        ),
        (
            vec![contents(item(20., 1., none)), item(10., 1., auto)],
            vec![10., 20.],
        ),
    ] {
        let inner = node(column(px(0.)), items);
        let root = node(column(auto), vec![inner]);
        for layout in LAYOUTS {
            let boxes = boxes(&layout(&root));
            let heights: Vec<_> = boxes[2..].iter().step_by(2).map(|b| b[3]).collect();
            assert_eq!(heights, expected);
        }
    }
}
