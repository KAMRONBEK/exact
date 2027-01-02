//! Flex containers with a ratio and content, such as the frame around a picture.
use super::*;

/// A frame twice as wide as high, without an automatic minimum.
fn frame(edit: fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = flex(FlexDirection::Row);
    s.aspect_ratio = Some(AspectRatio::new(2., 1.));
    s.min_size = [px(0.); 2];
    edit(&mut s);
    s
}

/// A frame that a column does not stretch is twice as wide as its height once that is given, and
/// as wide as its content before.
#[test]
fn a_frame_that_a_column_does_not_stretch_follows_its_height() {
    let mut column = flex(FlexDirection::Column);
    column.align_items = AlignItems::FlexStart;
    let page = |s| {
        let frame = node(s, vec![text(style(Display::Block), 3)]);
        // The row asks what is in it for its content width first.
        let item = block(vec![node(column.clone(), vec![frame])]);
        block(vec![node(flex(FlexDirection::Row), vec![item])])
    };
    let changes = [
        Edit::Text(5, 7),
        Edit::Style(4, frame(|s| s.size[1] = px(30.))),
        Edit::Text(5, 2),
        Edit::Style(4, frame(|_| {})),
        Edit::Text(5, 5),
        Edit::Style(4, frame(|s| s.size[0] = px(50.))),
        Edit::Text(5, 1),
        Edit::Style(4, frame(|s| s.flex_basis = px(20.))),
        Edit::Text(5, 4),
    ];
    for s in [frame(|s| s.flex_basis = px(0.)), frame(|_| {})] {
        assert_fresh(page(s.clone()), &changes);
        assert_kept(&page(s), &changes);
    }
}

/// A frame in a row takes its width from the height of the row, or its height from the room that
/// the row leaves it, whatever its content and the boxes beside it become.
#[test]
fn a_frame_in_a_row_follows_the_row() {
    let row = |height| BoxStyle {
        size: [px(300.), height],
        ..flex(FlexDirection::Row)
    };
    let full = |s: &mut BoxStyle| (s.size[1], s.flex_shrink) = (LengthValue::Percent(1.), 0.);
    let growing = |s: &mut BoxStyle| {
        (s.flex_grow, s.flex_basis, s.align_self) = (1., px(0.), AlignSelf::FlexStart)
    };
    let box_beside = |width| sized(px(width), px(20.));
    for (s, height) in [(frame(full), px(60.)), (frame(growing), LengthValue::Auto)] {
        let framed = node(s, vec![text(style(Display::Block), 3)]);
        let beside = node(box_beside(40.), vec![]);
        let page = block(vec![node(row(height), vec![framed, beside])]);
        let edits = [
            Edit::Text(3, 7),
            Edit::Style(4, box_beside(120.)),
            Edit::Style(1, row(px(90.))),
            Edit::Text(3, 1),
            Edit::Style(2, frame(growing)),
            Edit::Style(4, box_beside(10.)),
            Edit::Style(1, row(LengthValue::Auto)),
            Edit::Text(3, 9),
            Edit::Style(2, frame(full)),
            Edit::Style(1, row(px(30.))),
        ];
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// What is known of a row whose boxes share a ratio still holds after one gets another width in
/// pixels, which its basis replaces. A height in pixels is the box's own.
#[test]
fn a_row_of_equal_ratios_keeps_no_old_answer_after_a_new_size() {
    let tile = |size| BoxStyle {
        size,
        flex_basis: px(50.),
        ..frame(|_| {})
    };
    let auto = LengthValue::Auto;
    let half = || node(sized(px(10.), LengthValue::Percent(0.5)), vec![]);
    let of = |size| node(tile(size), vec![half(), text(style(Display::Block), 2)]);
    let column = BoxStyle {
        size: [auto, px(20.)],
        ..flex(FlexDirection::Column)
    };
    let row = row(vec![of([px(40.), auto]), of([px(40.), auto])]);
    let page = node(
        column.clone(),
        vec![node(flex(FlexDirection::Column), vec![row])],
    );
    let edits = [
        [px(70.), auto],
        [px(40.), auto],
        [LengthValue::Percent(0.5), auto],
        [px(70.), px(90.)],
        [px(70.), px(15.)],
        [auto; 2],
    ];
    assert_fresh(page, &edits.map(|size| Edit::Style(3, tile(size))));
}

/// A horizontal scrollbar takes its height from the content of a box with a ratio. An empty one has
/// no size, and one with content is as wide as that, as in Chromium and Firefox.
#[test]
fn a_scrollbar_gives_a_box_with_a_ratio_no_least_size() {
    let displays = [Display::Block, Display::Flex, Display::Grid];
    for [display, parent] in displays.into_iter().flat_map(|d| displays.map(|p| [d, p])) {
        let mut scroller = style(display);
        scroller.aspect_ratio = Some(AspectRatio::new(1., 1.));
        scroller.overflow = [Overflow::Auto, Overflow::Hidden];
        scroller.scrollbar_gutter.bottom = units(12);
        let mut around = style(parent);
        around.align_self = AlignSelf::FlexStart;
        let items = vec![
            node(
                around,
                vec![node(scroller, vec![text(style(Display::Block), 5)])],
            ),
            node(style(Display::Block), vec![]),
        ];
        let root = node(
            style(Display::Block),
            vec![node(style(Display::Flex), items)],
        );
        let small = sized(LengthValue::Px(5.), LengthValue::Px(4.));
        for (edits, side) in [
            (vec![Edit::Move(4, 5, 0)], 0),
            (vec![Edit::Remove(4)], 0),
            (vec![Edit::Remove(4), Edit::Add(3, small)], 5),
        ] {
            assert_fresh(root.clone(), &edits);
            for how in [Lay::Fresh, Lay::FreshInSteps] {
                let size = turns(&in_width(320), &root, &edits, how).0[0][3].2;
                let wanted = LayoutSize {
                    width: units(side),
                    height: units(side),
                };
                assert_eq!(size, wanted, "{display:?} in {parent:?}");
            }
        }
    }
}
