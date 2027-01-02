//! Resizes of a line whose item has a flex base size and an automatic minimum (CSS Flexbox 1
//! §4.5). They cost what they do with a minimum that is given.
use super::wrapping_columns::{ONE_WORD, UNBROKEN};
use super::*;

fn root(width: f32, height: f32) -> Edit {
    Edit::Style(0, sized(px(width), px(height)))
}

/// A title in a row, beside boxes that shrink and boxes that do not.
#[test]
fn a_text_with_a_basis_shrinks_to_its_longest_word() {
    let page = |basis, minimum, shrink| {
        let title = BoxStyle {
            flex_grow: 1.,
            flex_basis: px(basis),
            min_size: [minimum, LengthValue::Auto],
            ..style(Display::Block)
        };
        let icon = BoxStyle {
            flex_shrink: shrink,
            ..sized(px(90.), px(20.))
        };
        let icon = || node(icon.clone(), vec![]);
        let line = node(
            flex(FlexDirection::Row),
            vec![text(title, 5), icon(), icon()],
        );
        node(style(Display::Block), vec![line])
    };
    let widths = || [300., 220., 150., 120., 60., 180., 400.].map(|width| root(width, 100.));
    for basis in [0., 30., 150.] {
        for shrink in [0., 1.] {
            let mut edits = Vec::from(widths());
            edits.insert(4, Edit::Text(2, 9));
            assert_fresh(page(basis, LengthValue::Auto, shrink), &edits);
            let [measured, given] = [LengthValue::Auto, px(40.)]
                .map(|minimum| assert_fresh(page(basis, minimum, shrink), &widths())[0].clone());
            assert_eq!(measured, given, "{basis} {shrink}");
        }
    }
}

/// A growing column in a column. Its content fits the height it gets, or is taller.
#[test]
fn a_column_with_a_basis_is_at_least_as_high_as_its_content() {
    let page = |basis, minimum, height| {
        let growing = BoxStyle {
            flex_grow: 1.,
            flex_basis: basis,
            min_size: [LengthValue::Auto, minimum],
            padding: [px(3.); 4],
            ..flex(FlexDirection::Column)
        };
        let around = BoxStyle {
            size: [LengthValue::Auto, LengthValue::Percent(1.)],
            ..flex(FlexDirection::Column)
        };
        let banner = || node(sized(px(60.), px(30.)), vec![]);
        let words = |n| text(style(Display::Block), n);
        let inside = node(sized(LengthValue::Auto, height), vec![words(9)]);
        let growing = node(growing, vec![banner(), words(5), inside]);
        let around = node(around, vec![growing, banner()]);
        node(style(Display::Block), vec![around])
    };
    let wide = || [root(300., 400.), root(150., 400.), root(260., 500.)];
    let low = || {
        [
            root(150., 90.),
            Edit::Text(4, 9),
            root(180., 80.),
            root(200., 500.),
            root(200., 60.),
            root(120., 130.),
        ]
    };
    for basis in [LengthValue::Percent(0.), px(20.), px(200.)] {
        for height in [LengthValue::Auto, LengthValue::Percent(0.5)] {
            let edits: Vec<_> = wide().into_iter().chain(low()).collect();
            assert_fresh(page(basis, LengthValue::Auto, height), &edits);
        }
        let [measured, given] = [LengthValue::Auto, px(0.)].map(|minimum| {
            assert_fresh(page(basis, minimum, LengthValue::Auto), &wide())[0][1..].to_vec()
        });
        assert_eq!(measured, given, "{basis:?}");
    }
}

/// A button takes the width of its label, which the row then shrinks. An edit of the label
/// that keeps its size stops there, also once another button had the row laid out again.
#[test]
fn a_label_in_a_button_of_a_line_that_shrinks_keeps_an_edit() {
    let button = |words| {
        let button = BoxStyle {
            padding: [px(4.); 4],
            ..flex(FlexDirection::Column)
        };
        node(button, vec![text(style(Display::Block), words)])
    };
    let title = BoxStyle {
        flex_basis: px(0.),
        flex_grow: 1.,
        ..style(Display::Block)
    };
    let line = BoxStyle {
        align_items: AlignItems::Center,
        ..flex(FlexDirection::Row)
    };
    let line = node(line, vec![text(title, 1), button(1), button(1)]);
    let page = node(sized(px(130.), px(100.)), vec![line]);
    let work = |other| {
        let edits = [(4, other), (6, 1)].repeat(3);
        let edits: Vec<_> = (edits.into_iter())
            .map(|(label, words)| Edit::Text(label, words))
            .collect();
        assert_fresh(page.clone(), &edits)[0][6]
    };
    assert_eq!(work(2), work(1));
}

/// The buttons do not fit into the row, and none can shrink below its label. An edit of a label
/// lays out what it changes, not the whole row again.
#[test]
fn an_edit_in_a_row_that_its_buttons_overflow_costs_less_than_its_layout() {
    for basis in [LengthValue::Auto, px(0.)] {
        let title = BoxStyle {
            flex_basis: basis.clone(),
            ..style(Display::Block)
        };
        let button = |_| {
            let mut button = style(Display::Block);
            button.padding = [px(4.); 4];
            node(button, vec![text(style(Display::Block), ONE_WORD[1])])
        };
        let items = vec![text(title, ONE_WORD[1])].into_iter();
        let line = BoxStyle {
            align_items: AlignItems::Center,
            ..flex(FlexDirection::Row)
        };
        let row = node(line, items.chain((0..8).map(button)).collect());
        let page = node(sized(px(90.), px(100.)), vec![row]);
        let [longest, short, long] = ONE_WORD.map(|words| move |at| Edit::Text(at, words));
        let edits = [long(4), long(8), longest(4), short(4), long(2), long(12)];
        let [work, _] = assert_fresh(page, &edits);
        assert!(
            work[1..].iter().all(|edit| edit * 5 < work[0] * 3),
            "{basis:?}: {work:?}"
        );
    }
}

/// The row holds the title to its longest word, and to a shorter one after an edit.
#[test]
fn a_title_with_a_basis_follows_its_longest_word_down() {
    for (basis, grow) in [(0., 0.), (0., 1.), (60., 0.), (60., 1.)] {
        let title = BoxStyle {
            flex_basis: px(basis),
            flex_grow: grow,
            ..style(Display::Block)
        };
        let row = node(flex(FlexDirection::Row), vec![text(title, ONE_WORD[0])]);
        let page = node(sized(px(100.), px(100.)), vec![row]);
        let edits = [1, 0, 2].map(|word| Edit::Text(2, ONE_WORD[word]));
        assert_fresh(page, &edits);
    }
}

/// An edit of one label lays out none of the other boxes again, also after a resize, and does not
/// lay out its own at the width of their content.
#[test]
fn an_edit_in_a_row_after_a_resize_costs_little() {
    let button = |_| {
        let label = |words| text(style(Display::Block), words);
        let row = |inside| node(flex(FlexDirection::Row), vec![inside, label(2)]);
        node(padded(4.), vec![row(row(label(3)))])
    };
    let line = BoxStyle {
        align_items: AlignItems::Center,
        ..flex(FlexDirection::Row)
    };
    let row = node(line, (0..8).map(button).collect());
    let page = node(sized(px(90.), px(100.)), vec![row]);
    let wider = Edit::Style(0, sized(px(97.), px(100.)));
    let words = |words| Edit::Text(5, words);
    let edits = [words(2), words(5), wider, words(4), words(6)];
    let [work, _] = assert_fresh(page, &edits);
    assert!(work[1..].iter().all(|edit| edit * 5 < work[0]), "{work:?}");
}

/// Four words of 40px are as wide in one line as one of 160px. Only the longest word tells them
/// apart. The title has a height of its own, so that its lines do not.
#[test]
fn a_row_follows_the_longest_word_of_content_as_wide_as_before() {
    for basis in [LengthValue::Auto, px(60.)] {
        let title = BoxStyle {
            flex_basis: basis,
            ..sized(LengthValue::Auto, px(80.))
        };
        let boxed = node(title.clone(), vec![text(style(Display::Block), 4)]);
        let rigid = BoxStyle {
            flex_shrink: 0.,
            ..sized(px(100.), px(10.))
        };
        for (at, title) in [(2, text(title, 4)), (3, boxed)] {
            let items = vec![title, node(rigid.clone(), vec![])];
            let row = node(flex(FlexDirection::Row), items);
            let page = node(sized(px(150.), LengthValue::Auto), vec![row]);
            assert_fresh(page, &[ONE_WORD[0], 4].map(|words| Edit::Text(at, words)));
        }
    }
}

/// In a line that shrinks, content wider than the maximum of its box weighs more.
#[test]
fn a_row_follows_content_that_the_maximum_of_its_box_hides() {
    for max in [100., 140.] {
        let held = BoxStyle {
            max_size: [px(max), LengthValue::Auto],
            ..sized(LengthValue::Auto, px(80.))
        };
        let label = |words| text(style(Display::Block), words);
        let items = vec![node(held.clone(), vec![label(5)]), label(4), label(3)];
        let page = node(
            sized(px(200.), LengthValue::Auto),
            vec![node(flex(FlexDirection::Row), items)],
        );
        assert_fresh(page, &[9, 5, 3, 9].map(|words| Edit::Text(3, words)));
    }
}

/// The text is as wide as its longest word, up to its own width.
#[test]
fn a_text_with_a_width_of_its_own_shrinks_to_its_longest_word() {
    let word = |width| shown_lines::WORD + width;
    let title = text(sized(px(120.), LengthValue::Auto), word(60));
    let line = node(flex(FlexDirection::Row), vec![title]);
    let page = node(sized(px(60.), LengthValue::Auto), vec![line]);
    let edits = [120, 90, 150, 60].map(|width| Edit::Text(2, word(width)));
    assert_fresh(page, &edits);
}

/// The grid asks the row twice, and the text is then once at its maximum and once at its longest
/// word.
#[test]
fn a_text_wider_than_its_maximum_shrinks_to_its_longest_word() {
    for basis in [LengthValue::Auto, px(60.)] {
        let title = BoxStyle {
            flex_basis: basis,
            max_size: [px(130.), LengthValue::Auto],
            ..style(Display::Block)
        };
        let picture = natural_heights::image(images::loaded(40, 20));
        let line = node(flex(FlexDirection::Row), vec![picture, text(title, 5)]);
        let page = node(grid(Display::Grid, 1), vec![line]);
        let page = node(sized(px(70.), LengthValue::Auto), vec![page]);
        let edits = [2, 5, ONE_WORD[0], 9].map(|words| Edit::Text(4, words));
        assert_fresh(page, &edits);
    }
}

/// By its ratio the box is at least 100px wide, and by its longest word 160px.
#[test]
fn a_box_with_a_ratio_shrinks_to_its_longest_word() {
    let ratio = BoxStyle {
        flex_basis: px(20.),
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..sized(LengthValue::Auto, px(50.))
    };
    let row = |words| {
        let boxed = node(ratio.clone(), vec![text(style(Display::Block), words)]);
        node(flex(FlexDirection::Row), vec![boxed])
    };
    let page = |words| node(sized(px(10.), LengthValue::Auto), vec![row(words)]);
    for words in ONE_WORD {
        assert_fresh(page(ONE_WORD[0]), &[Edit::Text(3, words)]);
    }
}

/// The outer row shrinks to the longest word of a label in a button. The label's record also
/// holds the width of that word, which is above the label's own minimum.
#[test]
fn a_row_follows_the_longest_word_of_a_label_in_a_button() {
    for height in [LengthValue::Auto, px(16.)] {
        let mut label = sized(LengthValue::Auto, height);
        label.min_size[0] = px(40.);
        let button = node(column(), vec![text(style(Display::None), 1)]);
        let grows = BoxStyle {
            flex_grow: 1.,
            ..flex(FlexDirection::Row)
        };
        let row = node(flex(FlexDirection::Row), vec![node(grows, vec![button])]);
        let [unbroken, broken] = UNBROKEN.map(|words| Edit::Text(4, words));
        let edits = [Edit::Style(4, label), unbroken, broken];
        assert_fresh(node(sized(px(105.), LengthValue::Auto), vec![row]), &edits);
    }
}

/// The inner column is as tall as its vertical item, 45px, and does not shrink below that.
#[test]
fn a_column_adds_up_the_heights_of_vertical_items() {
    let mut vertical = sized(px(45.), px(20.));
    vertical.writing.mode = WritingMode::VerticalRl;
    vertical.min_size[1] = px(0.);
    vertical.flex_grow = 1.;
    let growing = BoxStyle {
        flex_grow: 1.,
        ..column()
    };
    let held = BoxStyle {
        size: [LengthValue::Auto, px(60.)],
        ..column()
    };
    let half = sized(LengthValue::Auto, LengthValue::Percent(0.5));
    let growing = node(growing, vec![node(vertical, vec![])]);
    let root = block(vec![node(held, vec![node(half, vec![]), growing])]);
    let page = |width| Edit::Style(0, sized(px(width), LengthValue::Auto));
    assert_fresh(root, &[page(300.), page(200.)]);
}

/// The automatic minimum of a card in a row is the least width of its content, which follows no
/// width around it: a resize does not ask for it again. Limits in per cent do follow the row.
#[test]
fn a_card_keeps_the_least_width_of_its_content_through_a_resize() {
    let all = LengthValue::Percent(1.);
    let half = LengthValue::Percent(0.5);
    let page = |display, [least, most]: [LengthValue; 2]| {
        let mut card = style(display);
        card.flex_basis = LengthValue::Percent(0.8);
        (card.min_size[0], card.max_size[0]) = (least, most);
        let mut wide = style(Display::Block);
        wide.min_size[0] = px(50.);
        let cards = (0..3).map(|i| {
            let words = text(style(Display::Block), 2 + 3 * i);
            let mut inside = vec![node(sized(all, px(9.)), vec![]), words];
            inside.extend((i == 1).then(|| node(wide.clone(), vec![])));
            node(card.clone(), inside)
        });
        block(vec![node(flex(FlexDirection::Row), cards.collect())])
    };
    let widths = || [90, 40, 200, 30, 300, 60].map(Edit::Window);
    for display in [Display::Block, Display::Grid] {
        for limits in [
            [LengthValue::Auto; 2],
            [half, LengthValue::Auto],
            [LengthValue::Auto, half],
        ] {
            let mut edits = Vec::from(widths());
            edits.insert(3, Edit::Text(4, 9));
            assert_fresh(page(display, limits), &edits);
        }
        let [measured, given] = [LengthValue::Auto, px(0.)].map(|least| {
            assert_fresh(page(display, [least, LengthValue::Auto]), &widths())[0].clone()
        });
        assert_eq!(measured[2..], given[2..]);
    }
}
