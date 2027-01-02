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
