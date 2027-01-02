//! Edits in positioned boxes that are as wide as their content allows, as badges and menus are.
use super::*;

/// A width of 80px has room for the first, breaks the lines of the third, and is narrower than
/// a word of the last.
const WORDS: [i32; 5] = [
    1,
    2,
    9,
    wrapping_columns::ONE_WORD[0],
    wrapping_columns::ONE_WORD[2],
];

fn fitted(display: Display, inset: usize) -> BoxStyle {
    let mut s = style(display);
    s.position = Position::Absolute;
    s.inset[inset] = px(10.);
    s.padding = [px(4.); 4];
    s
}

/// 0 page > 1 badge > 2, 3 texts; or the badge is itself a text.
#[test]
fn an_edit_gives_a_positioned_box_the_width_of_its_content() {
    let words = |n| text(style(Display::Block), n);
    let mut edits = vec![];
    for from in WORDS {
        for to in WORDS {
            edits.extend([from, to]);
        }
    }
    let limits: [fn(&mut BoxStyle); 4] = [
        |_| (),
        |s| s.min_size[0] = px(60.),
        |s| s.max_size[0] = px(70.),
        |s| s.max_size[0] = LengthValue::Percent(0.5),
    ];
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    for page in [style(Display::Block), style(Display::Flex), column.clone()] {
        let window = |width| BoxStyle {
            size: [px(width), px(200.)],
            position: Position::Relative,
            ..page.clone()
        };
        for limit in limits {
            for inset in [1, 3] {
                // Beside nine words, the longest word can change alone.
                for (display, second) in [
                    (Display::Block, None),
                    (Display::Block, Some(1)),
                    (Display::Block, Some(9)),
                    (Display::Flex, Some(1)),
                    (Display::Grid, Some(9)),
                ] {
                    let mut s = fitted(display, inset);
                    limit(&mut s);
                    let (badge, at) = match second {
                        None => (text(s, 2), 1),
                        Some(second) => (node(s, vec![words(2), words(second)]), 2),
                    };
                    let root = node(window(100.), vec![badge, words(3)]);
                    let edits = edits.iter().enumerate().flat_map(|(i, &n)| {
                        let resize = (i % 7 == 3).then(|| [px(100.), px(400.)][i / 7 % 2]);
                        let resize = resize.map(|width| {
                            let mut s = window(100.);
                            s.size[0] = width;
                            Edit::Style(0, s)
                        });
                        resize.into_iter().chain([Edit::Text(at, n)])
                    });
                    assert_fresh(root, &edits.collect::<Vec<_>>());
                }
            }
        }
    }
}

/// 0 page > 1 badge > 2, 3 texts, or > 2 list > 3, 4 texts. The insets give the badge a height, where
/// a wrapping column breaks its lines. The question about its widths does not name that height.
#[test]
fn an_edit_in_a_fitted_box_whose_width_follows_a_height() {
    let words = |n| text(style(Display::Block), n);
    let page = |height| BoxStyle {
        position: Position::Relative,
        size: [px(400.), px(height)],
        ..style(Display::Flex)
    };
    let mut wraps = fitted(Display::Flex, 1);
    (wraps.inset[0], wraps.inset[2]) = (px(6.), px(6.));
    wraps.flex_direction = FlexDirection::Column;
    wraps.flex_wrap = FlexWrap::Wrap;
    let mut list = wraps.clone();
    (list.position, list.inset) = (Position::Static, [LengthValue::Auto; 4]);
    let mut filled = list.clone();
    filled.size[1] = LengthValue::Percent(1.);
    let mut around = wraps.clone();
    (around.display, around.flex_wrap) = (Display::Block, FlexWrap::Nowrap);
    let texts = || vec![words(1), words(2)];
    let badges = [
        (node(wraps, texts()), 2),
        (node(around.clone(), vec![node(list, texts())]), 3),
        (node(around.clone(), vec![node(filled.clone(), texts())]), 3),
        (
            node(
                BoxStyle {
                    display: Display::Flex,
                    ..around
                },
                vec![node(filled, texts())],
            ),
            3,
        ),
    ];
    for (badge, at) in badges {
        // One line fits in the first height, and two in the second.
        let mut edits: Vec<_> = [3, 1, 2, 9, 1, 3].map(|n| Edit::Text(at, n)).into();
        edits.push(Edit::Style(0, page(100.)));
        edits.extend([3, 1, 4, 2, 5, 1].map(|n| Edit::Text(at + 1, n)));
        edits.push(Edit::Style(0, page(44.)));
        edits.extend([3, 1, 4, 2, 5, 1].map(|n| Edit::Text(at, n)));
        assert_fresh(node(page(44.), vec![badge]), &edits);
    }
}

/// 0 window > 1 page > 2 section > 3 badge > 4, 5 texts. After each change the badge has another
/// width or stays as it is, and an edit of a text must still see what gives it.
fn assert_fresh_after(changes: [(usize, fn(&mut BoxStyle)); 2]) {
    let words = |n| text(style(Display::Block), n);
    // The width of its content, of its room, and of its longest word.
    for [first, second] in [[1, 2], [2, 9], [WORDS[3], 9]] {
        for display in [Display::Block, Display::Flex] {
            for inset in [1, 3] {
                let mut styles = [style(display), style(display), style(display)];
                styles[0].size = [px(140.), px(200.)];
                styles[1].position = Position::Relative;
                styles[1].padding[1] = px(20.);
                let mut badge = fitted(Display::Block, inset);
                badge.min_size[0] = px(30.);
                let mut styles = Vec::from(styles);
                styles.push(badge);
                let root = (0..4).rev().fold(None, |inside: Option<Node>, at| {
                    let children = inside.map_or(vec![words(first), words(second)], |n| vec![n]);
                    Some(node(styles[at].clone(), children))
                });
                let mut edits = vec![Edit::Text(4, 1), Edit::Text(4, first)];
                let texts = [WORDS[3], WORDS[4], 1, 9, first];
                for (at, change) in changes {
                    let before = styles[at].clone();
                    change(&mut styles[at]);
                    edits.push(Edit::Style(at, styles[at].clone()));
                    edits.extend(texts.map(|n| Edit::Text(4, n)));
                    edits.push(Edit::Style(at, before.clone()));
                    edits.push(Edit::Text(4, 2));
                    edits.push(Edit::Style(at, styles[at].clone()));
                    edits.extend(texts.map(|n| Edit::Text(5, n)));
                }
                assert_fresh(root.unwrap(), &edits);
            }
        }
    }
}

#[test]
fn an_edit_after_new_insets_of_a_fitted_box() {
    assert_fresh_after([
        (3, |s| {
            s.inset = [px(0.), px(50.), LengthValue::Auto, LengthValue::Auto]
        }),
        (3, |s| (s.inset[1], s.inset[3]) = (px(10.), px(30.))),
    ]);
}

#[test]
fn an_edit_after_new_limits_of_a_fitted_box() {
    assert_fresh_after([
        (3, |s| s.max_size[0] = px(70.)),
        (3, |s| {
            (s.min_size[0], s.max_size[0]) = (px(90.), LengthValue::Auto)
        }),
    ]);
}

#[test]
fn an_edit_after_another_direction_around_a_fitted_box() {
    assert_fresh_after([
        (1, |s| s.writing.direction = Direction::Rtl),
        (3, |s| s.writing.direction = Direction::Rtl),
    ]);
}

#[test]
fn an_edit_after_new_padding_around_a_fitted_box() {
    assert_fresh_after([
        (1, |s| s.padding[3] = px(50.)),
        (0, |s| s.padding[1] = px(60.)),
    ]);
}

#[test]
fn an_edit_after_another_box_became_the_one_a_fitted_box_is_placed_in() {
    assert_fresh_after([
        (2, |s| {
            (s.position, s.size[0]) = (Position::Relative, px(50.))
        }),
        (1, |s| s.position = Position::Static),
    ]);
}

#[test]
fn an_edit_after_no_box_is_left_that_a_fitted_box_is_placed_in() {
    assert_fresh_after([
        (1, |s| s.position = Position::Static),
        (0, |s| s.position = Position::Relative),
    ]);
}

/// 0 window > 1 page > 2 badge > 3, 4 texts, and 40 lines. The first text is the wider one.
#[test]
fn an_edit_that_leaves_the_width_of_a_positioned_box_ends_in_it() {
    let words = |n| text(style(Display::Block), n);
    let mut badge = fitted(Display::Block, 1);
    badge.size[1] = px(60.);
    for display in [Display::Block, Display::Flex] {
        let mut page = style(display);
        page.flex_direction = FlexDirection::Column;
        page.position = Position::Relative;
        // In the narrow window the badge is as wide as that, or as the word that is wider.
        for first in [3, 9, WORDS[3]] {
            let mut children = vec![node(badge.clone(), vec![words(first), words(1)])];
            children.extend((0..40).map(|_| block(vec![words(2)])));
            let window = |width| sized(px(width), px(900.));
            let root = node(window(300.), vec![node(page.clone(), children)]);
            let edits = [
                Edit::Text(4, 2),
                Edit::Style(0, window(100.)),
                Edit::Text(4, 1),
                Edit::Text(4, 2),
            ];
            let [work, _] = assert_fresh(root, &edits);
            assert!([1, 3, 4].iter().all(|&edit| work[edit] < 10), "{work:?}");
        }
    }
}

/// In a wide window only the widest line of a positioned box counts, and in a narrow one its longest
/// word too, which can give it the same layout.
#[test]
fn a_positioned_box_follows_its_longest_word_after_a_resize() {
    let [long, short, less] = wrapping_columns::ONE_WORD;
    let word = |word| Edit::Text(3, word);
    for page in [Display::Block, Display::Flex] {
        let window = |width| BoxStyle {
            size: [px(width), px(200.)],
            position: Position::Relative,
            ..style(page)
        };
        let [narrow, narrower] = [150., 120.].map(|width| Edit::Style(0, window(width)));
        for display in [Display::Block, Display::Flex, Display::Grid] {
            let texts = [long, 4].map(|words| text(style(Display::Block), words));
            let badge = fitted(display, 3);
            let inner = node(style(Display::Block), texts.to_vec());
            let page = node(window(300.), vec![node(badge, vec![inner])]);
            for edits in [
                vec![narrow.clone(), word(short)],
                vec![word(less), word(long), narrow.clone(), word(short)],
                vec![narrow.clone(), narrower.clone(), word(less), word(short)],
            ] {
                assert_fresh(page.clone(), &edits);
            }
        }
    }
}

/// 0 window > 1 badge, a text, or > 2 text. The least width of the badge is over its room, and the
/// text fits it unwrapped, so its longest word was not asked for. Each change of that width comes
/// alone and with one of the room.
#[test]
fn an_edit_after_another_least_width_of_a_fitted_box() {
    let words = |n| text(style(Display::Block), n);
    let window = |width, padding| BoxStyle {
        position: Position::Relative,
        padding: [px(0.), px(0.), px(0.), px(padding)],
        ..sized(px(width), px(200.))
    };
    let leasts = [
        px(100.),
        px(50.),
        LengthValue::Auto,
        LengthValue::Percent(2.),
        LengthValue::Percent(0.5),
    ];
    for inset in [1, 3] {
        for direct in [true, false] {
            let badge = |least| BoxStyle {
                min_size: [least, LengthValue::Auto],
                ..fitted(Display::Block, inset)
            };
            for first in [-1, -2, -3] {
                let mut edits = vec![];
                for least in leasts {
                    for (width, padding) in [(60., 0.), (30., 0.), (30., 40.), (200., 0.)] {
                        let at_least = |least| Edit::Style(1, badge(least));
                        let room = Edit::Style(0, window(width, padding));
                        edits.push(Edit::AtOnce(vec![at_least(least), room]));
                        let at = if direct { 1 } else { 2 };
                        edits.extend([-3, -1, -2].map(|n| Edit::Text(at, n)));
                        edits.extend([at_least(px(100.)), at_least(least)]);
                        edits.push(Edit::Text(at, first));
                    }
                }
                let badge = match direct {
                    true => text(badge(px(100.)), first),
                    false => node(badge(px(100.)), vec![words(first)]),
                };
                assert_fresh(node(window(60., 0.), vec![badge]), &edits);
            }
        }
    }
}

/// 0 page > 1 box 20px high > 2 > 3 box with a ratio > 4 badge > 5 text. The insets give the badge a
/// height, and the text takes a width from that once it has a ratio. The badge was asked its width
/// before, when no height counted for that.
#[test]
fn a_text_in_a_fitted_box_begins_to_take_its_width_from_the_height() {
    let wide = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(1., 1.)),
        ..style(Display::Block)
    };
    let holder = BoxStyle {
        position: Position::Relative,
        ..sized(LengthValue::Auto, px(20.))
    };
    let badge = BoxStyle {
        position: Position::Absolute,
        inset: [px(0.), LengthValue::Auto, px(4.), px(4.)],
        ..style(Display::Flex)
    };
    let clipped = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        leaf_sizing: LeafSizing::BlockText,
        ..style(Display::Block)
    };
    let ratio = BoxStyle {
        aspect_ratio: Some(AspectRatio::new(2., 1.)),
        ..clipped.clone()
    };
    let inside = node(wide, vec![node(badge, vec![text(clipped.clone(), 6)])]);
    let holder = node(holder, vec![node(style(Display::Block), vec![inside])]);
    let page = node(style(Display::Block), vec![holder]);
    let edits = [
        Edit::Window(300),
        Edit::Style(5, ratio),
        Edit::Style(5, clipped),
    ];
    assert_fresh(page, &edits);
}
