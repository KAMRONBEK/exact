//! Block boxes that take their height from a ratio unless their content is higher (CSS Sizing 4
//! §4.3), in a column and in a block. Chromium and Firefox give the sizes here, except where a
//! test says so.
use super::*;

const AUTO: LengthValue = LengthValue::Auto;

fn sized(width: LengthValue, height: LengthValue, edit: impl Fn(&mut BoxStyle)) -> Node {
    let mut s = style(Display::Block);
    s.size = [width, height];
    edit(&mut s);
    node(s, vec![])
}

fn fixed(width: f32, height: f32) -> Node {
    sized(px(width), px(height), |_| {})
}

fn ratio(width: f32, edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = style(Display::Block);
    s.aspect_ratio = Some(AspectRatio::new(width, 1.));
    edit(&mut s);
    s
}

fn wide(width: f32) -> impl Fn(&mut BoxStyle) {
    move |s| s.size[0] = px(width)
}

/// A column, `0`, or a block that holds `item` and then a line.
fn page(at: usize, item: Node) -> Node {
    let mut s = style([Display::Flex, Display::Block][at]);
    s.flex_direction = FlexDirection::Column;
    node(s, vec![item, sized(AUTO, px(16.), |_| {})])
}

/// A box of style `s` around `kids` has these boxes in a column and these in a block.
fn assert_items(s: BoxStyle, kids: &dyn Fn() -> Vec<Node>, expected: [&[[f32; 4]]; 2]) {
    for (at, inside) in expected.into_iter().enumerate() {
        let end = inside[0][1] + inside[0][3];
        let all = [
            &[[0., 0., 320., end + 16.]],
            inside,
            &[[0., end, 320., 16.]],
        ]
        .concat();
        assert_boxes(page(at, node(s.clone(), kids())), &all);
    }
}

fn assert_item(s: BoxStyle, kids: &dyn Fn() -> Vec<Node>, inside: &[[f32; 4]]) {
    assert_items(s, kids, [inside; 2]);
}

#[test]
fn a_ratio_gives_a_block_its_height_unless_its_content_is_higher() {
    for (w, height) in [(2., 160.), (8., 60.)] {
        let content = [[0., 0., 320., height], [0., 0., 48., 60.]];
        assert_item(ratio(w, |_| {}), &|| vec![fixed(48., 60.)], &content);
    }
    let padded = ratio(2., |s| {
        (s.box_sizing, s.size[0], s.padding) = (BoxSizing::ContentBox, px(100.), [px(10.); 4]);
    });
    let content = [[0., 0., 120., 90.], [10., 10., 20., 70.]];
    assert_item(padded, &|| vec![fixed(20., 70.)], &content);
    assert_item(ratio(2., wide(100.)), &|| vec![], &[[0., 0., 100., 50.]]);
    let square = || node(ratio(1., wide(40.)), vec![fixed(10., 50.)]);
    let flat = || node(ratio(2., wide(80.)), vec![fixed(10., 10.)]);
    assert_item(
        ratio(4., |_| {}),
        &|| vec![square(), flat()],
        &[
            [0., 0., 320., 90.],
            [0., 0., 40., 50.],
            [0., 0., 10., 50.],
            [0., 50., 80., 40.],
            [0., 0., 10., 10.],
        ],
    );
}

/// Limits hold the content's height, and a given minimum or a clipped overflow leaves it out. In a
/// column the content counts up to the height that the ratio gives at the maximum width.
#[test]
fn limits_hold_the_height_of_a_block() {
    let content = |height| [[0., 0., 320., height], [0., 0., 20., 60.]];
    for (height, edit) in [
        (40., (|s| s.min_size[1] = px(0.)) as fn(&mut BoxStyle)),
        (50., |s| s.max_size[1] = px(50.)),
        (40., |s| s.overflow = [Overflow::Hidden; 2]),
    ] {
        assert_item(ratio(8., edit), &|| vec![fixed(20., 60.)], &content(height));
    }
    // Firefox makes the item of the column as wide as the least height does: 400.
    let least = |width| [[0., 0., width, 50.], [0., 0., 20., 60.]];
    assert_items(
        ratio(8., |s| s.min_size[1] = px(50.)),
        &|| vec![fixed(20., 60.)],
        [&least(320.), &least(400.)],
    );
    let narrow = |height| [[0., 0., 50., height], [0., 0., 20., 60.]];
    assert_items(
        ratio(1., |s| s.max_size[0] = px(50.)),
        &|| vec![fixed(20., 60.)],
        [&narrow(50.), &narrow(60.)],
    );
}

/// A percentage of the height reads what the ratio gives, and so does an absolute box. Firefox
/// resolves it against the higher content in the column: 70.
#[test]
fn a_percentage_in_a_block_reads_the_height_from_the_ratio() {
    let full = || sized(px(30.), LengthValue::Percent(1.), |_| {});
    let frame = || ratio(2., wide(100.));
    assert_item(
        frame(),
        &|| vec![full()],
        &[[0., 0., 100., 50.], [0., 0., 30., 50.]],
    );
    let raised = |height| {
        [
            [0., 0., 100., height],
            [0., 0., 30., 50.],
            [0., 50., 20., 20.],
        ]
    };
    assert_items(
        frame(),
        &|| vec![full(), fixed(20., 20.)],
        [&raised(50.), &raised(70.)],
    );
    let over = || {
        sized(AUTO, AUTO, |s| {
            (s.position, s.inset) = (Position::Absolute, [px(0.); 4]);
        })
    };
    let positioned = ratio(1., |s| {
        (s.position, s.size[0]) = (Position::Relative, px(100.));
    });
    assert_item(
        positioned,
        &|| vec![over()],
        &[[0., 0., 100., 100.], [0., 0., 100., 100.]],
    );
}

/// An item of a column keeps the margins in it, and they count for its content. Firefox leaves
/// out the one below: 70. In a block the one above passes out of the box, and the one below counts
/// for nothing.
#[test]
fn margins_in_a_block_with_a_ratio() {
    let content = |height| {
        sized(px(20.), px(height), |s| {
            (s.margin[0], s.margin[2]) = (px(10.), px(10.));
        })
    };
    let inside = |height, y, content| [[0., 10. - y, 320., height], [0., y, 20., content]];
    assert_items(
        ratio(4., |_| {}),
        &|| vec![content(20.)],
        [&inside(80., 10., 20.), &inside(80., 0., 20.)],
    );
    assert_items(
        ratio(8., |_| {}),
        &|| vec![content(60.)],
        [&inside(80., 10., 60.), &inside(60., 0., 60.)],
    );
    // The padding below keeps the margin in both boxes, except in Firefox: 10 less.
    assert_items(
        ratio(8., |s| s.padding[2] = px(4.)),
        &|| vec![content(60.)],
        [&inside(84., 10., 60.), &inside(74., 0., 60.)],
    );
}

/// Automatic margins share the room beside the width that a stretched height gives before the margin
/// above passes out of the box: 90. The box is then 100 wide. Firefox has no such height.
#[test]
fn automatic_margins_beside_a_stretched_height() {
    for (right, x) in [(AUTO, 115.), (px(0.), 230.)] {
        let mut around = style(Display::Block);
        around.size[1] = px(100.);
        let stretched = ratio(1., |s| {
            s.size[1] = LengthValue::Keyword(SizeKeyword::Stretch);
            s.margin = [px(10.), right, px(0.), AUTO];
        });
        let list = node(around, vec![node(stretched, vec![fixed(20., 20.)])]);
        let page = node(style(Display::Block), vec![list]);
        let boxes = [
            [0., 0., 320., 110.],
            [0., 10., 320., 100.],
            [x, 0., 100., 100.],
            [0., 0., 20., 20.],
        ];
        assert_boxes(page, &boxes);
    }
}

/// `align-content` shares the room that the ratio leaves beside the content.
#[test]
fn the_content_of_a_block_is_centred_in_the_height_from_the_ratio() {
    let centred = |w, pad| {
        ratio(w, move |s| {
            s.align_content = AlignContent::Center;
            (s.padding[0], s.padding[2]) = (px(pad), px(pad));
            s.box_sizing = BoxSizing::BorderBox;
        })
    };
    for (w, pad, height, y) in [(2., 0., 160., 50.), (8., 4., 68., 4.)] {
        assert_item(
            centred(w, pad),
            &|| vec![fixed(20., 60.)],
            &[[0., 0., 320., height], [0., y, 20., 60.]],
        );
    }
}

/// A block costs what it does around a block of a given height. A column asks for the height of the
/// content first, which may lay the box out once more.
#[test]
fn a_block_with_a_ratio_is_laid_out_on_the_fast_path() {
    let work = |frame: &BoxStyle, at| {
        let page = page(at, node(frame.clone(), vec![fixed(48., 48.)]));
        solve_and_charge(&page, u32::MAX).1
    };
    let mut given = style(Display::Block);
    given.size[1] = px(160.);
    for frame in [ratio(2., |_| {}), ratio(8., |_| {}), ratio(2., wide(100.))] {
        for (at, more) in [(0, 6), (1, 0)] {
            assert!(work(&frame, at) <= work(&given, at) + more, "{at}");
        }
    }
}
