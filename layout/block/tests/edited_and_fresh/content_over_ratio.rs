//! Edits in a box of a column that takes its height from a ratio unless its content is higher.
use super::*;

/// A box of 80 by 80 by its ratio, unless what is in it is higher.
fn square(edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut s = flex(FlexDirection::Column);
    s.aspect_ratio = Some(AspectRatio::new(1., 1.));
    s.size[0] = px(80.);
    edit(&mut s);
    s
}

fn as_block(s: &mut BoxStyle) {
    s.display = Display::Block;
}

fn words(words: i32) -> Node {
    text(style(Display::Block), words)
}

/// A list of two such boxes with a text and another box in each, and a text below each. The texts
/// in the boxes are 4 and 10, two words to a line.
fn list(frame: &BoxStyle) -> Node {
    let card = || {
        let inside = vec![
            words(3),
            node(sized(px(20.), LengthValue::Percent(0.1)), vec![]),
        ];
        node(
            flex(FlexDirection::Column),
            vec![node(frame.clone(), inside), words(2)],
        )
    };
    block(vec![node(
        flex(FlexDirection::Column),
        vec![card(), card()],
    )])
}

#[test]
fn a_text_grows_past_the_height_from_the_ratio_and_back() {
    let grows = |s: &mut BoxStyle| s.flex_grow = 1.;
    for frame in [
        square(|_| {}),
        square(grows),
        square(|s| s.size[0] = px(200.)),
        square(as_block),
    ] {
        let page = list(&frame);
        let edits = [3, 7, 9, 10, 13, 25, 26, 13, 10, 2].map(|n| Edit::Text(4, n));
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// The first layout records the height of the content, so an edit that leaves it ends in the box.
/// In a column with a height, a basis that is a share of it makes that height part of the question.
/// In steps, an edit in a block lays out one box more.
#[test]
fn an_edit_that_leaves_the_content_height_costs_what_it_does_at_a_given_height() {
    let tall = BoxStyle {
        size: [LengthValue::Auto, px(400.)],
        ..flex(FlexDirection::Column)
    };
    let in_tall = |frame: &BoxStyle| {
        let boxes = vec![node(frame.clone(), vec![words(3)]), words(2)];
        block(vec![node(tall.clone(), boxes)])
    };
    let plain = square(|_| {});
    let shares = square(|s| (s.flex_grow, s.flex_basis) = (1., LengthValue::Percent(0.)));
    for (page, frame, [inside, below]) in [
        (&list as &dyn Fn(&_) -> _, square(as_block), [4, 6]),
        (&list, plain.clone(), [4, 6]),
        (&in_tall, plain, [3, 4]),
        (&in_tall, shares, [3, 4]),
    ] {
        let given = square(|s| {
            (s.display, s.aspect_ratio, s.size[1]) = (frame.display, None, px(80.));
        });
        let work = |frame: &BoxStyle| {
            let edits = [(inside, 4), (below, 3), (inside, 3)].map(|(at, n)| Edit::Text(at, n));
            assert_fresh(page(frame), &edits).map(|work| work[1..].to_vec())
        };
        let mut given = work(&given);
        if frame.display == Display::Block {
            for edit in [0, 2] {
                given[1][edit] += 1;
            }
        }
        assert_eq!(work(&frame), given);
    }
}

#[test]
fn two_texts_change_in_one_turn_on_both_sides_of_that_height() {
    let pages = [list(&square(|_| {})), list(&square(as_block))];
    let both = |inside, other| vec![Edit::Text(4, inside), Edit::Text(other, 5)];
    let edits = [
        Edit::AtOnce(both(13, 9)),
        Edit::Together(both(6, 6)),
        Edit::AtOnce(vec![Edit::Text(4, 15), Edit::Text(10, 17)]),
        Edit::Undone(vec![Edit::Text(4, 3), Edit::Text(10, 3)]),
        Edit::Together(vec![Edit::Text(4, 3), Edit::Text(10, 19)]),
        Edit::Text(6, 9),
        Edit::Text(10, 2),
    ];
    for page in pages {
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// A resize makes the box as high as its content needs, or as its ratio gives.
#[test]
fn a_resize_passes_between_the_ratio_and_the_content() {
    let pages = [Display::Flex, Display::Block].map(|display| {
        let mut page = list(&square(|s| {
            (s.size[0], s.aspect_ratio) = (LengthValue::Auto, Some(AspectRatio::new(3., 1.)));
            s.display = display;
        }));
        page.0.size[0] = LengthValue::Percent(1.);
        page
    });
    let edits = [
        Edit::Text(4, 12),
        Edit::Window(90),
        Edit::Text(4, 7),
        Edit::Window(300),
        Edit::Text(4, 60),
        Edit::Window(200),
        Edit::Window(600),
        Edit::Text(4, 3),
    ];
    for page in pages {
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// The box ceases to have a content minimum, or a ratio, and has it again.
#[test]
fn a_box_that_loses_its_ratio_or_its_minimum_follows() {
    for display in [Display::Flex, Display::Block] {
        let framed = |edit: fn(&mut BoxStyle)| {
            square(|s| {
                s.display = display;
                edit(s);
            })
        };
        let page = list(&framed(|_| {}));
        let to = |edit| Edit::Style(3, framed(edit));
        let edits = [
            Edit::Text(4, 13),
            to(|s| s.min_size[1] = px(0.)),
            to(|_| {}),
            to(|s| s.aspect_ratio = None),
            to(|s| s.flex_wrap = FlexWrap::Wrap),
            to(|_| {}),
            to(|s| s.size[1] = px(30.)),
            to(|_| {}),
            to(|s| s.max_size[1] = px(90.)),
            to(|s| s.display = Display::Block),
            to(|s| s.display = Display::Flex),
            Edit::Text(4, 5),
            to(|_| {}),
            Edit::Text(4, 12),
        ];
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// The height that the column gives the box sets its width. The widths of its content, which an
/// earlier layout has read, do not.
#[test]
fn a_box_that_its_column_does_not_stretch_follows_its_height() {
    let wide = |ratio, edit: fn(&mut BoxStyle)| BoxStyle {
        size: [LengthValue::Auto; 2],
        ..square(|s| {
            s.aspect_ratio = Some(AspectRatio::new(ratio, 1.));
            edit(s);
        })
    };
    let around = |display| BoxStyle {
        display,
        ..wide(3., |_| {})
    };
    let centred = BoxStyle {
        align_items: AlignItems::Center,
        size: [LengthValue::Auto, px(87.)],
        ..around(Display::Flex)
    };
    let inside = node(wide(2., |s| s.flex_grow = 1.), vec![words(3)]);
    let line = node(
        flex(FlexDirection::Row),
        vec![node(around(Display::Block), vec![inside])],
    );
    let edits = [Edit::Style(2, centred), Edit::Text(4, 5)];
    assert_fresh(block(vec![line.clone()]), &edits);
    assert_kept(&block(vec![line]), &edits);
}

/// The content makes the box 120 high in a row too, and its percentages refer to that.
#[test]
fn a_resize_keeps_a_box_of_a_row_as_high_as_its_content() {
    let frame = square(|s| {
        s.flex_direction = FlexDirection::Row;
        s.aspect_ratio = Some(AspectRatio::new(3., 1.));
    });
    let share = node(sized(LengthValue::Auto, LengthValue::Percent(0.24)), vec![]);
    let high = node(sized(LengthValue::Auto, px(120.)), vec![]);
    let line = node(
        flex(FlexDirection::Row),
        vec![node(frame, vec![share, high])],
    );
    let mut page = block(vec![line]);
    page.0.size[0] = LengthValue::Percent(1.);
    let edits = [Edit::Window(300), Edit::Window(200)];
    assert_fresh(page.clone(), &edits);
    assert_kept(&page, &edits);
}

/// The height from its own ratio sets the lines of a wrapping column in the box. The box is as high
/// as its content, because that is higher than the ratio says, as high, or as the box shrinks to it.
#[test]
fn an_edit_keeps_the_lines_of_a_wrapping_column_in_the_box() {
    let wide = |direction, ratio, height| {
        let mut s = flex(direction);
        s.aspect_ratio = Some(AspectRatio::new(ratio, height));
        s
    };
    let mut wrapping = wide(FlexDirection::Column, 1.5, 1.);
    (wrapping.flex_wrap, wrapping.min_size[0]) = (FlexWrap::Wrap, px(50.));
    let mut bar = flex(FlexDirection::Row);
    bar.size = [px(20.), px(64.)];
    for (height, most, basis, first) in [
        (40., LengthValue::Auto, 20., words(2)),
        (64., LengthValue::Auto, 0., node(bar.clone(), vec![])),
        (120., px(30.), 20., words(2)),
        (120., px(100.), 0., node(bar, vec![])),
    ] {
        wrapping.flex_basis = px(basis);
        let lines = node(wrapping.clone(), vec![first, words(1), words(2)]);
        for display in [Display::Flex, Display::Block] {
            let mut frame = wide(FlexDirection::Row, 240., height);
            (frame.display, frame.size[0]) = (display, px(240.));
            let mut list = flex(FlexDirection::Column);
            list.max_size[1] = most;
            let page = block(vec![node(list, vec![node(frame, vec![lines.clone()])])]);
            let edits = [(5, 1), (6, 9), (5, 2)].map(|(at, n)| Edit::Text(at, n));
            assert_fresh(page.clone(), &edits);
            assert_kept(&page, &edits);
        }
    }
}

/// The same box in a block, as a row that centres or stretches what is in it and as a column. Its
/// text passes the height from the ratio and comes back, and its style and the page change.
#[test]
fn a_container_in_a_block_follows_its_text_and_the_page() {
    let centred = |s: &mut BoxStyle| {
        (s.justify_content, s.align_items) = (JustifyContent::Center, AlignItems::Center);
    };
    let row = |s: &mut BoxStyle| s.flex_direction = FlexDirection::Row;
    let wide = |s: &mut BoxStyle| s.size[0] = LengthValue::Auto;
    let frames: [&dyn Fn(&mut BoxStyle); 4] = [
        &|s| (row(s), centred(s), wide(s)).0,
        &|s| (row(s), wide(s)).0,
        &|s| (centred(s), wide(s)).0,
        &wide,
    ];
    for frame in frames {
        let card = |edit: &dyn Fn(&mut BoxStyle)| {
            square(|s| {
                s.aspect_ratio = Some(AspectRatio::new(4., 1.));
                frame(s);
                edit(s);
            })
        };
        let inside = || {
            let bar = sized(px(20.), LengthValue::Percent(0.5));
            vec![block(vec![words(3)]), node(bar, vec![])]
        };
        let page = block(vec![
            node(card(&|_| {}), inside()),
            words(2),
            node(card(&|_| {}), inside()),
        ]);
        let to = |edit: &dyn Fn(&mut BoxStyle)| Edit::Style(1, card(edit));
        let edits = [
            Edit::Text(3, 4),
            Edit::Text(3, 60),
            Edit::Text(3, 61),
            Edit::Text(3, 5),
            Edit::Window(100),
            Edit::Text(8, 9),
            Edit::Window(400),
            Edit::Together(vec![Edit::Text(3, 90), Edit::Text(8, 90)]),
            to(&|s| s.min_size[1] = px(0.)),
            Edit::Text(3, 2),
            to(&|s| s.aspect_ratio = Some(AspectRatio::new(9., 1.))),
            to(&|s| s.aspect_ratio = None),
            to(&|_| {}),
            Edit::Text(3, 3),
        ];
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}

/// The height of a row sets the width of a text with a ratio in a box that the row stretches. The
/// text is measured at each new one, although its own height is the same at any height offered.
#[test]
fn a_text_with_a_ratio_is_measured_at_each_height_of_the_box_around_it() {
    let beside = |height| sized(px(20.), px(height));
    for (around, height) in [
        (flex(FlexDirection::Row), LengthValue::Auto),
        (style(Display::Block), LengthValue::Percent(1.)),
        (
            style(Display::Block),
            LengthValue::Keyword(SizeKeyword::Stretch),
        ),
        (grid(Display::Grid, 1), LengthValue::Percent(1.)),
    ] {
        let mut square = sized(LengthValue::Auto, height);
        square.aspect_ratio = Some(AspectRatio::new(1., 1.));
        let card = node(around, vec![text(square, 2)]);
        let line = vec![card, node(beside(60.), vec![])];
        let page = block(vec![node(flex(FlexDirection::Row), line)]);
        let edits = [90., 120., 60., 90.].map(|height| Edit::Style(4, beside(height)));
        for how in [Lay::Edited, Lay::EditedInSteps] {
            let [first, second, third] = [0, 1, 2].map(|count| {
                let before = MEASURED.get();
                turns(&in_width(320), &page, &edits[..count], how);
                MEASURED.get() - before
            });
            assert!(first < second && second < third);
            let (laid_out, _) = turns(&in_width(320), &page, &edits, how);
            let sizes: Vec<_> = laid_out.iter().map(|boxes| boxes[3].2).collect();
            // Both words in one line make it 80 high.
            let squares = [80, 90, 120, 80, 90].map(|side| LayoutSize {
                width: units(side),
                height: units(side),
            });
            assert_eq!(sizes, squares);
        }
        assert_fresh(page.clone(), &edits);
        assert_kept(&page, &edits);
    }
}
