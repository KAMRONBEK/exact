//! The room that the padding of an element inside a paragraph takes on the lines (CSS 2.2 §8.6).
use super::*;
use exact_core::{
    style_ir::{Direction, StylePropId as P, StyleValue as V},
    CoreSession,
};

const LEFT: P = P::PAD_LEFT;
const RIGHT: P = P::PAD_RIGHT;
/// AppKit's lines take the letters in whole pixels, as a browser does.
const WHOLE: bool = cfg!(exact_host_appkit);
/// The square letters have 12.8px over the baseline and 3.2px under it, in steps of 1/64px.
const BASELINE: f32 = if WHOLE { 13. } else { 12.796875 };
/// The height of a line of letters, and of one where an image of 30px stands among them.
const LINE: f32 = if WHOLE { 16. } else { 16.015625 };
const TALL: f32 = if WHOLE { 33. } else { 33.203125 };

fn px(n: i32) -> V {
    V::Length(n * 64)
}

/// The visible letters of each line with their left edges. Every character is 16px wide, and the
/// paragraph's box is 165px.
fn lines(session: &CoreSession, text: SlotId) -> Vec<Vec<(char, f32)>> {
    let doc = exact_scene::exgl::decode_base64(&session.glyph_lines(text).unwrap()).unwrap();
    let letter = |at: u32| doc.source_text[at as usize..].chars().next().unwrap_or('…');
    let line = |line: &exact_scene::exgl::ExglLine| {
        let glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
        let letters = glyphs.map(|g| (letter(g.source_start), g.x));
        letters.filter(|(c, _)| *c != ' ').collect()
    };
    doc.lines.iter().map(line).collect()
}

#[test]
fn padding_moves_the_text_in_and_after_its_element() {
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    let run = label(&mut session, text, "ab", [(LEFT, px(8)), (RIGHT, px(4))]);
    label(&mut session, text, "c", []);
    assert_eq!(lines(&session, text), [[('a', 8.), ('b', 24.), ('c', 44.)]]);

    for (side, points, wanted) in [
        (LEFT, 20, [('a', 20.), ('b', 36.), ('c', 56.)]),
        (RIGHT, 0, [('a', 20.), ('b', 36.), ('c', 52.)]),
        (LEFT, 0, [('a', 0.), ('b', 16.), ('c', 32.)]),
        (LEFT, 8, [('a', 8.), ('b', 24.), ('c', 40.)]),
    ] {
        let value = Some(StyleOperand::Value(px(points)));
        session
            .turn(|t| t.set_style_value(run, side, value))
            .unwrap();
        assert_eq!(lines(&session, text), [wanted], "{points}");
    }
}

/// "ab cde fgh" is 160px wide and fits without its padding. The left padding stays on the first
/// line and the right padding on the last.
#[test]
fn padding_counts_when_a_line_is_broken() {
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    label(
        &mut session,
        text,
        "ab cde fgh",
        [(LEFT, px(8)), (RIGHT, px(4))],
    );
    label(&mut session, text, "i", []);
    let [first, second] = &lines(&session, text)[..] else {
        panic!("not two lines")
    };
    assert_eq!([first[0], first[4]], [('a', 8.), ('e', 88.)]);
    assert_eq!(second[..], [('f', 0.), ('g', 16.), ('h', 32.), ('i', 52.)]);
}

#[test]
fn nested_elements_add_their_padding() {
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    let outer = label(&mut session, text, "", [(LEFT, px(8)), (RIGHT, px(4))]);
    label(&mut session, outer, "a", [(LEFT, px(2)), (RIGHT, px(6))]);
    label(&mut session, outer, "b", []);
    label(&mut session, text, "c", []);
    assert_eq!(
        lines(&session, text),
        [[('a', 10.), ('b', 32.), ('c', 52.)]]
    );
}

#[test]
fn an_element_from_right_to_left_starts_with_its_right_padding() {
    let (mut session, root) = label_session();
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    let text = label(&mut session, root, "", [rtl]);
    label(
        &mut session,
        text,
        "\u{5d0}",
        [(LEFT, px(8)), (RIGHT, px(4))],
    );
    label(&mut session, text, "\u{5d1}", []);
    let wanted = [('\u{5d1}', 121.), ('\u{5d0}', 145.)];
    assert_eq!(lines(&session, text), [wanted]);
}

/// An element without words still has its padding on the line, before the words, between them and
/// after them.
#[test]
fn an_empty_element_keeps_its_padding_beside_words() {
    for (at, wanted, used) in [
        (0, [('a', 12.), ('b', 28.)], 44.),
        (1, [('a', 0.), ('b', 28.)], 44.),
        (2, [('a', 0.), ('b', 16.)], 44.),
    ] {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", []);
        for n in 0..3 {
            if n == at {
                label(&mut session, text, "", [(LEFT, px(8)), (RIGHT, px(4))]);
            } else {
                label(&mut session, text, ["a", "b"][n - usize::from(n > at)], []);
            }
        }
        assert_eq!(lines(&session, text), [wanted], "{at}");
        let line = session.glyph_lines(text).unwrap();
        let line = exact_scene::exgl::decode_base64(&line).unwrap();
        assert_eq!(line.lines[0].used, used, "{at}");
    }
}

/// An element without any text has its padding on the line all the same, also around another one.
#[test]
fn an_element_without_text_keeps_its_padding() {
    let absent = |session: &mut CoreSession, text, sides: [i32; 2]| {
        let site = StyleSite::new(StyleIr::compile(&[]).unwrap());
        let made = session.turn(|t| {
            let space = Constraints::default();
            let id = t.layout_node("", Some(text), LayoutKind::AbsentText, space, site)?;
            for (side, points) in [LEFT, RIGHT].into_iter().zip(sides) {
                t.set_style_value(id, side, Some(StyleOperand::Value(px(points))))?;
            }
            Ok(id)
        });
        made.unwrap()
    };
    for inner in [None, Some([0, 0]), Some([3, 2])] {
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", []);
        label(&mut session, text, "a", []);
        let element = absent(&mut session, text, [8, 4]);
        let room: i32 = inner.map_or(0, |sides| {
            absent(&mut session, element, sides);
            sides.iter().sum()
        });
        let word = label(&mut session, text, "b", []);
        let b = |room: i32| [('a', 0.), ('b', 16. + room as f32)];
        assert_eq!(lines(&session, text), [b(12 + room)], "{inner:?}");
        // The numbers of the runs after it.
        let placed = session.run_fragments(text, &|id| id == word).unwrap();
        assert_eq!(placed[0].1[0].x, 28. + room as f32);

        let mut set = |value| {
            for side in [LEFT, RIGHT] {
                let value = Some(StyleOperand::Value(px(value)));
                session
                    .turn(|t| t.set_style_value(element, side, value))
                    .unwrap();
            }
            lines(&session, text)
        };
        assert_eq!(set(0), [b(room)]);
        assert_eq!(set(5), [b(10 + room)]);
    }
}

/// Its line height counts without padding too (CSS 2.2 §10.8.1).
#[test]
fn an_element_without_text_makes_its_line_higher() {
    let (mut session, root) = label_session_with(fragments::Square(false));
    let text = label(&mut session, root, "", []);
    label(&mut session, text, "a", []);
    let site = text_site([(P::FONT_SIZE, px(32))]);
    session
        .turn(|t| {
            let space = Constraints::default();
            t.layout_node("", Some(text), LayoutKind::AbsentText, space, site)
        })
        .unwrap();
    let height = session.layout_output(text).unwrap().rect.height;
    assert_eq!(height, 32 * 64 + i32::from(!WHOLE));
}

/// A platform that measures the paragraph gets what it gets without the element.
#[test]
fn a_host_gets_no_run_for_an_element_without_text() {
    let seen = |element: Option<&[(P, V)]>, own: &str, words: &[&str]| {
        let texts = Rc::new(RefCell::new(Vec::new()));
        let measured = texts.clone();
        let mut session = exact_core::layout_seam::SessionInputs {
            measure: Some(Rc::new(move |request| {
                let text = (request.text, request.runs, request.size, request.leading);
                let rules = (request.white_space, request.width, request.min_content);
                measured.borrow_mut().push(format!("{text:?} {rules:?}"));
                [80., 20., 15.]
            })),
            ..1.into()
        }
        .session();
        session.set_layout_driver(Some(crate::driver_block_without_inline()));
        let space = Constraints::new(165 * 64, 600 * 64);
        let root = session
            .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
            .unwrap();
        let text = label(&mut session, root, own, []);
        for word in words {
            label(&mut session, text, word, []);
        }
        if let Some(sides) = element {
            let site = StyleSite::new(StyleIr::compile(&[]).unwrap());
            session
                .turn(|t| {
                    let space = Constraints::default();
                    let id = t.layout_node("", Some(text), LayoutKind::AbsentText, space, site)?;
                    for &(side, value) in sides {
                        t.set_style_value(id, side, Some(StyleOperand::Value(value)))?;
                    }
                    Ok(())
                })
                .unwrap();
        }
        let height = session.layout_output(text).unwrap().rect.height;
        let last = texts.borrow().last().cloned();
        (height, last)
    };
    for (own, words) in [("", &["a", "b"][..]), ("", &["a"]), ("", &[]), ("ab", &[])] {
        let without = seen(None, own, words);
        assert_eq!(without.1.is_some(), !words.is_empty() || !own.is_empty());
        for sides in [&[][..], &[(LEFT, px(8)), (RIGHT, px(4))]] {
            assert_eq!(
                seen(Some(sides), own, words),
                without,
                "{own} {words:?} {sides:?}"
            );
        }
    }
}

/// An image of 12px by `height` in a text.
fn image(session: &mut CoreSession, text: SlotId, height: i32) -> SlotId {
    let site = StyleSite::new(StyleIr::compile(&[]).unwrap());
    let made = session.turn(|t| {
        let id = t.layout_node("", Some(text), LayoutKind::Image, Default::default(), site)?;
        for (side, points) in [(P::WIDTH, 12), (P::HEIGHT, height)] {
            t.set_style_value(id, side, Some(StyleOperand::Value(px(points))))?;
        }
        Ok(id)
    });
    made.unwrap()
}

/// Each line of `before`, an image of 12px by 30px and `after`: its letters, where it begins, its
/// baseline and its height.
fn around(before: &str, after: &str, rules: &[(P, V)]) -> Vec<(String, [f32; 3])> {
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", rules.iter().copied());
    label(&mut session, text, before, []);
    let icon = image(&mut session, text, 30);
    // As it inherits them.
    for &(rule, value) in rules {
        let value = Some(StyleOperand::Value(value));
        session
            .turn(|t| t.set_style_value(icon, rule, value))
            .unwrap();
    }
    label(&mut session, text, after, []);
    let doc = exact_scene::exgl::decode_base64(&session.glyph_lines(text).unwrap()).unwrap();
    let places = doc.lines.iter().map(|l| [l.origin_y, l.baseline, l.height]);
    let letters = lines(&session, text).into_iter();
    let words = letters.map(|line| line.into_iter().map(|(letter, _)| letter).collect());
    words.zip(places).collect()
}

#[test]
fn an_image_takes_its_width_on_the_line() {
    for (sides, wanted) in [
        ([0, 0], [('a', 0.), ('b', 28.)]),
        ([8, 4], [('a', 0.), ('b', 40.)]),
    ] {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", []);
        label(&mut session, text, "a", []);
        let sides = [(LEFT, px(sides[0])), (RIGHT, px(sides[1]))];
        let element = label(&mut session, text, "", sides);
        image(&mut session, element, 12);
        label(&mut session, text, "b", []);
        assert_eq!(lines(&session, text), [wanted]);
    }
}

/// The lower edge of an image is on the baseline (CSS 2.2 §10.8.1).
#[test]
fn a_line_with_an_image_is_as_high_as_the_image_and_the_letters_under_it() {
    let (high, low) = ([30., TALL], [BASELINE, LINE]);
    let justified = (P::TEXT_ALIGN, V::Keyword(4));
    let pre_wrap = (P::WHITE_SPACE, V::Keyword(1));
    for rules in [&[][..], &[justified], &[pre_wrap]] {
        assert_eq!(
            around("abcdef ", "g", rules),
            [("abcdefg".into(), [0., high[0], high[1]])]
        );
        let first = ("abcdef".into(), [0., low[0], low[1]]);
        let second = ("ghijg".into(), [low[1], high[0], high[1]]);
        assert_eq!(around("abcdef ghij", "g", rules), [first, second]);
    }

    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    label(&mut session, text, "a", []);
    let icon = image(&mut session, text, 8);
    let height = |session: &CoreSession| session.layout_output(text).unwrap().rect.height;
    let (high, low) = ((TALL * 64.) as i32, (LINE * 64.) as i32);
    assert_eq!(height(&session), low);
    for (property, points, wanted) in [
        (P::HEIGHT, 30, high),
        (P::WIDTH, 0, high),
        (P::HEIGHT, 8, low),
    ] {
        let value = Some(StyleOperand::Value(px(points)));
        session
            .turn(|t| t.set_style_value(icon, property, value))
            .unwrap();
        assert_eq!(height(&session), wanted, "{property:?} {points}");
    }
}

/// A line may break on both sides of an image (CSS Text 3 §5.1).
#[test]
fn a_line_breaks_beside_an_image() {
    let words = |before, after| -> Vec<_> {
        let lines = around(before, after, &[]).into_iter();
        lines
            .map(|(letters, [.., height])| (letters, height == TALL))
            .collect()
    };
    let line = |letters: &str, image| (String::from(letters), image);
    // 8 letters, a space and the image are 156px of 165px.
    assert_eq!(
        words("abcdefgh ", "j"),
        [line("abcdefgh", true), line("j", false)]
    );
    // 10 letters are 160px.
    assert_eq!(
        words("abcdefghij", "k"),
        [line("abcdefghij", false), line("k", true)]
    );
}

/// The break beside an image is up to the paragraph (CSS Text 3 §5.1), so the text style of an
/// element around the image alone changes nothing, in a kept paragraph and in a new one.
#[test]
fn the_text_style_around_an_image_does_not_move_the_line() {
    let anywhere = V::Keyword(2);
    let page = |sides: [Option<V>; 2]| {
        let (mut session, root) = label_session();
        let wrap = |side: Option<V>| side.map(|value| (P::OVERFLOW_WRAP, value));
        let rules = [(P::WIDTH, px(70))].into_iter().chain(wrap(sides[0]));
        let text = label(&mut session, root, "", rules);
        let element = label(&mut session, text, "", wrap(sides[1]));
        image(&mut session, element, 10);
        label(&mut session, text, "\u{a0}abc", []);
        (session, [text, element])
    };
    let seen = |session: &CoreSession, text| {
        let height = session.layout_output(text).unwrap().rect.height;
        (lines(session, text), height)
    };
    for around in [None, Some(anywhere)] {
        let (mut session, ids) = page([around, None]);
        let before = seen(&session, ids[0]);
        for (own, size) in [(Some(anywhere), 40), (None, 8), (Some(V::Keyword(1)), 16)] {
            session
                .turn(|t| {
                    t.set_style_value(ids[1], P::OVERFLOW_WRAP, own.map(StyleOperand::Value))?;
                    t.set_style_value(ids[1], P::FONT_SIZE, Some(StyleOperand::Value(px(size))))
                })
                .unwrap();
            assert_eq!(seen(&session, ids[0]), before, "{around:?} {own:?}");
            let (new, ids) = page([around, own]);
            assert_eq!(seen(&new, ids[0]), before, "new, {around:?} {own:?}");
        }
    }
}

#[test]
fn an_element_around_an_image_has_one_part() {
    for (height, top) in [(8, 0.), (30, 30. - BASELINE)] {
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", []);
        label(&mut session, text, "z ", []);
        let element = label(&mut session, text, "", []);
        label(&mut session, element, "ab", []);
        image(&mut session, element, height);
        label(&mut session, element, "c", []);
        let placed = session.run_fragments(text, &|id| id == element).unwrap();
        let [part] = &placed[0].1[..] else {
            panic!("{placed:?}")
        };
        let found = [part.x, part.y, part.width, part.height];
        assert_eq!(found, [32., top - (LINE - 16.), 60., LINE], "{height}");
    }
}

/// The padding of an element around an image and a word stays on its side. As in Chromium and Firefox.
#[test]
fn padding_beside_an_image_stays_on_its_side() {
    for number in 0..4 {
        let [rtl, first] = [1, 2].map(|bit| number & bit != 0);
        let direction = |rtl| {
            let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
            (P::DIRECTION, V::Direction(direction))
        };
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", [direction(rtl)]);
        let rules = [direction(rtl), (LEFT, px(8)), (RIGHT, px(24))];
        let element = label(&mut session, text, "", rules);
        if first {
            image(&mut session, element, 10);
        }
        label(&mut session, element, "a", [direction(rtl)]);
        if !first {
            image(&mut session, element, 10);
        }
        let said = format!("right to left {rtl}, image first {first}");
        let start = if rtl { 165. - 60. } else { 0. };
        let image_left = first != rtl;
        let letter = start + 8. + if image_left { 12. } else { 0. };
        assert_eq!(lines(&session, text), [[('a', letter)]], "{said}");
        let placed = session.run_fragments(text, &|id| id == element).unwrap();
        let part = placed[0].1[0];
        assert_eq!([part.x, part.width], [start, 60.], "{said}");
        assert!(part.start && part.end, "{said}");
    }
}

/// An image past the last shown line that an edit changes is in its new size when it shows.
#[test]
fn a_hidden_image_follows_its_edits() {
    let page = |clamp: Option<u32>, size: [i32; 2], first: &str| {
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", []);
        let clamp = clamp.map(|lines| StyleOperand::Value(V::Integer(lines)));
        session
            .turn(|t| t.set_style_value(text, P::LINE_CLAMP, clamp))
            .unwrap();
        let word = label(&mut session, text, first, []);
        let element = label(&mut session, text, "", [(LEFT, px(16))]);
        let icon = image(&mut session, element, size[1]);
        let width = Some(StyleOperand::Value(px(size[0])));
        session
            .turn(|t| t.set_style_value(icon, P::WIDTH, width))
            .unwrap();
        label(&mut session, text, " bc", []);
        (session, [text, word, element, icon])
    };
    let seen = |session: &mut CoreSession, [text, _, element, _]: [SlotId; 4]| {
        let parts = session.run_fragments(text, &|id| id == element);
        let parts = parts.unwrap().into_iter().flat_map(|(_, parts)| parts);
        let parts: Vec<_> = parts.map(|p| [p.x, p.y, p.width]).collect();
        let height = session.layout_output(text).unwrap().rect.height;
        (lines(session, text), parts, height)
    };
    let long = "abcdefgh ijklmnop ";
    for (clamp, size, shown_by) in [1, 2]
        .into_iter()
        .flat_map(|clamp| [[40, 10], [12, 30], [90, 40]].map(|size| (clamp, size)))
        .flat_map(|(clamp, size)| [0, 1, 2].map(|by| (clamp, size, by)))
    {
        let said = format!("{clamp} lines, {size:?}, shown by {shown_by}");
        let (mut session, ids) = page(Some(clamp), [12, 10], long);
        let hidden = seen(&mut session, ids);
        assert!(hidden.1.is_empty(), "{said}: {hidden:?}");
        for (side, points) in [P::WIDTH, P::HEIGHT].into_iter().zip(size) {
            let value = Some(StyleOperand::Value(px(points)));
            session
                .turn(|t| t.set_style_value(ids[3], side, value))
                .unwrap();
            assert_eq!(seen(&mut session, ids), hidden, "{said}");
        }
        let (now, first) = match shown_by {
            0 => (None, long),
            1 => (Some(3), long),
            _ => (Some(clamp), "a "),
        };
        session
            .turn(|t| {
                t.set_text(ids[1], first)?;
                let lines = now.map(|lines| StyleOperand::Value(V::Integer(lines)));
                t.set_style_value(ids[0], P::LINE_CLAMP, lines)
            })
            .unwrap();
        let (mut new, new_ids) = page(now, size, first);
        let wanted = seen(&mut new, new_ids);
        assert!(!wanted.1.is_empty(), "{said}");
        assert_eq!(seen(&mut session, ids), wanted, "{said}");
    }
}

/// The background goes from border to border of an element, wherever its image stands.
#[test]
fn the_part_of_a_padded_element_reaches_past_its_image() {
    let border = |side, style| [(side, V::Factor(1f32.to_bits())), (style, V::Keyword(2))];
    let edges = [
        &[(P::PAD_LEFT, px(8)), (P::PAD_RIGHT, px(4))][..],
        &border(P::BORDER_WIDTH_LEFT, P::BORDER_STYLE_LEFT),
        &border(P::BORDER_WIDTH_RIGHT, P::BORDER_STYLE_RIGHT),
    ]
    .concat();
    // `*` is the image, and what is in brackets is in a second element with the same edges.
    let parts = |content: &str, rules: &[(P, V)]| {
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", rules.iter().copied());
        let outer = label(&mut session, text, "", edges.iter().copied());
        let (mut within, mut boxes) = (vec![outer], vec![outer]);
        for piece in content.split_inclusive(['*', '[', ']']) {
            let letters = piece.trim_end_matches(['*', '[', ']']);
            let parent = *within.last().unwrap();
            if !letters.is_empty() {
                label(&mut session, parent, letters, []);
            }
            match piece.chars().last() {
                Some('*') => drop(image(&mut session, parent, 10)),
                Some('[') => {
                    let inner = label(&mut session, parent, "", edges.iter().copied());
                    within.push(inner);
                    boxes.push(inner);
                }
                Some(']') => drop(within.pop()),
                _ => {}
            }
        }
        let placed = session.run_fragments(text, &|id| boxes.contains(&id));
        let sides = placed.unwrap().into_iter().map(|(_, parts)| {
            let parts = parts.iter().map(|f| (f.x, f.x + f.width, f.start, f.end));
            parts.collect::<Vec<_>>()
        });
        sides.collect::<Vec<_>>()
    };
    let whole = |left, right| vec![(left, right, true, true)];
    assert_eq!(parts("*", &[]), [whole(1., 25.)]);
    for content in ["*a", "a*"] {
        assert_eq!(parts(content, &[]), [whole(1., 41.)], "{content}");
    }
    assert_eq!(parts("a*b", &[]), [whole(1., 57.)]);
    assert_eq!(parts("[*]", &[]), [whole(1., 39.), whole(10., 34.)]);
    assert_eq!(parts("[*]a", &[]), [whole(1., 55.), whole(10., 34.)]);
    assert_eq!(parts("a[b*]", &[]), [whole(1., 71.), whole(26., 66.)]);
    let rtl = [(
        P::DIRECTION,
        V::Direction(exact_core::style_ir::Direction::Rtl),
    )];
    for content in ["*", "*\u{5d0}", "\u{5d0}*"] {
        let width = 24. + 16. * (content.chars().count() - 1) as f32;
        let wanted = [whole(164. - width, 164.)];
        assert_eq!(parts(content, &rtl), wanted, "{content}");
    }
    // The line breaks after the image, then before it.
    let after = vec![(1., 149., true, false), (0., 20., false, true)];
    assert_eq!(parts("abcdefgh*i", &[]), [after]);
    let before = vec![(1., 153., true, false), (0., 16., false, true)];
    assert_eq!(parts("abcdefghi*", &[]), [before]);
}

#[test]
fn a_text_that_shrinks_has_its_image_on_the_baseline() {
    let shaper = Rc::new(RefCell::new(fragments::Square(true)));
    let driver = crate::with_text_fit(driver_all_with_inline(shaper)).unwrap();
    let mut session = CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let rules = [
        (P::WHITE_SPACE, V::Keyword(2)),
        (P::TEXT_FIT, V::Factor(50_f32.to_bits())),
    ];
    let text = label(&mut session, root, "", rules);
    label(&mut session, text, "abcde", []);
    image(&mut session, text, 30);
    label(&mut session, text, "fghij", []);
    let doc = exact_scene::exgl::decode_base64(&session.glyph_lines(text).unwrap()).unwrap();
    let [line] = &doc.lines[..] else {
        panic!("{doc:?}")
    };
    // Ten letters and the 12px of the image, which does not shrink, fill the 165px.
    let size = f32::from_bits(line.runs[0].size_bits);
    assert_eq!((size, line.used), (15.296875, 164.96875));
    assert_eq!(lines(&session, text)[0][5], ('f', 5. * size + 12.));
    assert_eq!(
        [line.baseline, line.height],
        [30., if WHOLE { 33. } else { 33.0625 }]
    );
    let height = session.layout_output(text).unwrap().rect.height;
    assert_eq!(height as f32 / 64., line.height);
}

/// Lines that are trimmed or stand apart keep their places when an element on them has padding.
#[test]
fn padding_moves_no_trimmed_line() {
    let tall = (P::LINE_HEIGHT, px(30));
    let apart = (P::LINE_HEIGHT, V::Length(!(4 * 64)));
    let trim = (P::TEXT_BOX_TRIM, V::Keyword(3));
    let edge = (P::TEXT_BOX_EDGE, V::Keyword(1));
    for rules in [&[tall][..], &[tall, trim, edge], &[apart]] {
        let [plain, padded] = [0, 8].map(|left| {
            let (mut session, root) = label_session_with(fragments::Square(true));
            let text = label(&mut session, root, "", rules.iter().copied());
            label(&mut session, text, "ab ", []);
            let sides = [(LEFT, px(left)), (RIGHT, px(left / 2))];
            label(&mut session, text, "cde fgh", sides);
            label(&mut session, text, " ij", []);
            let doc = session.glyph_lines(text).unwrap();
            let doc = exact_scene::exgl::decode_base64(&doc).unwrap();
            let tops = doc.lines.iter().map(|l| [l.origin_y, l.baseline, l.height]);
            (lines(&session, text), tops.collect::<Vec<_>>())
        });
        assert_eq!([plain.0.len(), padded.0.len()], [2, 2], "{rules:?}");
        assert_eq!(padded.1, plain.1, "{rules:?}");
        assert_eq!([padded.0[0][2], padded.0[1][0]], [('c', 56.), ('f', 0.)]);
        assert_eq!(padded.0[1][3], ('i', 68.));
    }
}

/// Justified text elsewhere on the page changes nothing for a text with padding, and a justified
/// line shares out only the space that the padding leaves.
#[test]
fn padding_counts_beside_and_in_justified_text() {
    let sides = [(LEFT, px(8)), (RIGHT, px(4))];
    let page = |align: Option<bool>| {
        let (mut session, root) = label_session();
        let justify = (P::TEXT_ALIGN, V::Keyword(4));
        if align == Some(false) {
            label(&mut session, root, "ab cd ef gh ij", [justify]);
        }
        let own = (align == Some(true)).then_some(justify);
        let text = label(&mut session, root, "", own);
        label(&mut session, text, "ab ", []);
        label(&mut session, text, "cd", sides);
        label(&mut session, text, " ef ghi", []);
        lines(&session, text)
    };
    let plain = page(None);
    let second = [('g', 0.), ('h', 16.), ('i', 32.)];
    let first = [0., 16., 56., 72., 108., 124.];
    let letters = ['a', 'b', 'c', 'd', 'e', 'f'];
    assert_eq!(
        plain[0],
        core::array::from_fn::<_, 6, _>(|i| (letters[i], first[i]))
    );
    assert_eq!(plain[1], second);
    assert_eq!(page(Some(false)), plain);
    // 165px less the 140px of the line, over two spaces.
    let wide = [0., 16., 68.5, 84.5, 133., 149.];
    let justified = page(Some(true));
    assert_eq!(
        justified[0],
        core::array::from_fn::<_, 6, _>(|i| (letters[i], wide[i]))
    );
    assert_eq!(justified[1], second);
}

/// An image is a choice to end a line at, as a word is.
#[test]
fn a_balanced_text_with_images_has_lines_of_similar_length() {
    let pictures = |rules: &[_]| {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", rules.iter().copied());
        for words in ["abc ", "d ", "ef "] {
            label(&mut session, text, words, []);
            image(&mut session, text, 10);
        }
        let lines = lines(&session, text);
        lines.iter().map(Vec::len).collect::<Vec<_>>()
    };
    assert_eq!(pictures(&[]), [6, 0]);
    // 76px and 104px. After the second image they would be 120px and 60px.
    assert_eq!(pictures(&[(P::TEXT_WRAP_STYLE, V::Keyword(1))]), [3, 3]);
}

/// The word fits and the padding after it does not, so the line ends before the space, where no break
/// is listed.
#[test]
fn a_balanced_text_can_end_a_line_before_the_space_of_a_padded_element() {
    let balance = (P::TEXT_WRAP_STYLE, V::Keyword(1));
    let broken = |words: &str, rules: &[_]| {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", rules.iter().copied());
        label(&mut session, text, words, []);
        label(&mut session, text, " b", [(LEFT, px(24))]);
        let lines = lines(&session, text).into_iter();
        let words = lines.map(|line| line.into_iter().map(|(letter, _)| letter).collect());
        words.collect::<Vec<String>>()
    };
    assert_eq!(broken("abcdefghi", &[balance]), ["abcdefghi", "b"]);
    assert_eq!(broken("z z abcdefghi", &[]), ["zz", "abcdefghi", "b"]);
    assert_eq!(
        broken("z z abcdefghi", &[balance]),
        ["zz", "abcdefghi", "b"]
    );
}

#[test]
fn padding_follows_a_new_direction_of_the_text() {
    let page = |first, turns: &[_]| {
        let (mut session, root) = label_session();
        let direction = |of| (P::DIRECTION, V::Direction(of));
        let text = label(&mut session, root, "", [direction(first)]);
        label(&mut session, text, "a", []);
        let edges = [direction(Direction::Rtl), (RIGHT, px(6))];
        let element = label(&mut session, text, "", edges);
        label(&mut session, element, "b", []);
        image(&mut session, element, 10);
        for &turn in turns {
            let value = Some(StyleOperand::Value(V::Direction(turn)));
            session
                .turn(|t| t.set_style_value(text, P::DIRECTION, value))
                .unwrap();
        }
        lines(&session, text)
    };
    let [ltr, rtl] = [Direction::Ltr, Direction::Rtl];
    let right = page(rtl, &[]);
    assert_eq!(right, [[('a', 127.), ('b', 143.)]]);
    assert_eq!(page(ltr, &[rtl]), right);
    assert_eq!(page(rtl, &[ltr]), page(ltr, &[]));
}

/// The left padding is at the left of the words and the right one at their right, whatever the
/// directions are (CSS 2.2 §8.6). Every letter is 16px wide. As in Chromium and Firefox.
#[test]
fn padding_stays_on_its_side_in_every_direction() {
    let direction = |rtl| {
        let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
        (P::DIRECTION, V::Direction(direction))
    };
    let edges = |rtl| [direction(rtl), (LEFT, px(8)), (RIGHT, px(24))];
    for number in 0..32 {
        let [text_rtl, rtl, hebrew, two, even] = [1, 2, 4, 8, 16].map(|bit| number & bit != 0);
        let said = format!("text {text_rtl}, element {rtl}, Hebrew {hebrew}, two {two}, {even}");
        let words = if hebrew {
            ["\u{5d0}", "\u{5d1}"]
        } else {
            ["a", "b"]
        };
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", [direction(text_rtl)]);
        let [_, left, right] = edges(rtl);
        let right = if even { (RIGHT, left.1) } else { right };
        let element = label(&mut session, text, "", [direction(rtl), left, right]);
        if two {
            for word in words {
                label(&mut session, element, word, [direction(rtl)]);
            }
        } else {
            label(&mut session, element, &words.concat(), [direction(rtl)]);
        }
        let width = if even { 48. } else { 64. };
        let start = if text_rtl { 165. - width } else { 0. };
        let found: Vec<_> = lines(&session, text)[0].iter().map(|at| at.1).collect();
        assert_eq!(found, [start + 8., start + 24.], "{said}");
        let part = session.run_fragments(text, &|id| id == element).unwrap();
        let part = part[0].1[0];
        assert_eq!([part.x, part.width], [start, width], "{said}");
    }

    // Rooms of two directions around one text: they stay where the direction of the text puts them.
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    let outer = label(&mut session, text, "", [(LEFT, px(8))]);
    let even = [direction(true), (LEFT, px(4)), (RIGHT, px(4))];
    label(&mut session, outer, "ab", even);
    label(&mut session, text, "c", []);
    let wanted = [('a', 12.), ('b', 28.), ('c', 48.)];
    assert_eq!(lines(&session, text), [wanted]);

    // An element with a direction and no padding does not decide about the padding in it.
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", [direction(true)]);
    let outer = label(&mut session, text, "", [direction(true)]);
    label(&mut session, outer, "ab", edges(false));
    assert_eq!(lines(&session, text), [[('a', 109.), ('b', 125.)]]);

    // The element starts on the first line, with its right side if it goes from right to left. The
    // rectangle of an element is within its border, and that of one in it within its padding too.
    let border = |side, style, width: f32| {
        let width = V::Factor(width.to_bits());
        [(side, width), (style, V::Keyword(2))]
    };
    let borders = [
        border(P::BORDER_WIDTH_LEFT, P::BORDER_STYLE_LEFT, 2.),
        border(P::BORDER_WIDTH_RIGHT, P::BORDER_STYLE_RIGHT, 4.),
    ];
    let wrapped = |first, turns: &[bool]| {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", []);
        let rules = edges(first).into_iter().chain(borders.concat());
        let element = label(&mut session, text, "", rules);
        let inner = label(&mut session, element, "", []);
        label(&mut session, inner, "abcdef gh", []);
        for &turn in turns {
            let value = Some(StyleOperand::Value(direction(turn).1));
            session
                .turn(|t| t.set_style_value(element, P::DIRECTION, value))
                .unwrap();
        }
        let lines = lines(&session, text).into_iter();
        let starts = lines.map(|line| line[0]).collect::<Vec<_>>();
        let parts = session.run_fragments(text, &|id| [element, inner].contains(&id));
        let parts = parts.unwrap().into_iter().map(|(_, parts)| {
            let parts = parts.iter().map(|part| [part.x, part.width]);
            parts.collect::<Vec<_>>()
        });
        (starts, parts.collect::<Vec<_>>())
    };
    let ltr = (
        vec![('a', 10.), ('g', 0.)],
        vec![vec![[2., 104.], [0., 56.]], vec![[10., 96.], [0., 32.]]],
    );
    let rtl = (
        vec![('a', 0.), ('g', 10.)],
        vec![vec![[0., 120.], [2., 40.]], vec![[0., 96.], [10., 32.]]],
    );
    assert_eq!(wrapped(false, &[]), ltr);
    assert_eq!(wrapped(true, &[]), rtl);
    assert_eq!(wrapped(false, &[true]), rtl);
    assert_eq!(wrapped(true, &[false]), ltr);
}

/// The padding has to fit after the word before the line can break at the space.
#[test]
fn an_empty_text_does_not_hide_padding_from_the_word_before_it() {
    for empties in 0..3 {
        for texts in [&[" abc "][..], &[" abc ", "ab"]] {
            let (mut session, root) = label_session();
            let text = label(&mut session, root, "", [(P::WIDTH, px(96))]);
            label(&mut session, text, "ab abc", []);
            for _ in 0..empties {
                label(&mut session, text, "", []);
            }
            let element = label(&mut session, text, "", [(LEFT, px(8))]);
            for part in texts {
                label(&mut session, element, part, []);
            }
            let lines = lines(&session, text);
            let words = lines.iter().map(|line| line.iter().map(|(c, _)| c));
            let words: Vec<String> = words.map(Iterator::collect).collect();
            assert_eq!(words[..2], ["ab", "abc"], "{empties} empty, {texts:?}");
        }
    }
}

/// An element that starts with a space has its padding before its first word, which moves the
/// rectangle of that word and not that of the space.

/// The padding of an element that starts with a space moves the rectangle of that space.
#[test]
fn a_rectangle_starts_after_the_padding_beside_its_word() {
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    label(&mut session, text, "a", []);
    let element = label(&mut session, text, "", [(LEFT, px(8))]);
    let words = [" ", "b"].map(|word| label(&mut session, element, word, []));
    assert_eq!(lines(&session, text), [[('a', 0.), ('b', 40.)]]);
    let parts = session.run_fragments(text, &|id| words.contains(&id));
    let parts = parts.unwrap().into_iter().map(|(_, parts)| {
        assert_eq!(parts.len(), 1);
        [parts[0].x, parts[0].width]
    });
    assert_eq!(parts.collect::<Vec<_>>(), [[24., 16.], [40., 16.]]);
}

/// Both browsers lay out `<b> bc</b>` and `<b><i> </i>bc</b>` alike. Where the space is kept, the padding
/// is before it, and stays on the first line when the line breaks there.
#[test]
fn padding_is_before_the_space_that_starts_its_element() {
    let direction = |rtl| {
        let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
        (P::DIRECTION, V::Direction(direction))
    };
    let draw = |before: &str, texts: &[&str], [rtl, own, nested]: [bool; 3], width| {
        let (mut session, root) = label_session();
        let room = Option::map(width, |width| (P::WIDTH, px(width)));
        let text = label(
            &mut session,
            root,
            "",
            [direction(rtl)].into_iter().chain(room),
        );
        label(&mut session, text, before, []);
        let edges = [direction(own), (LEFT, px(5)), (RIGHT, px(7))];
        let mut element = label(&mut session, text, "", edges);
        let outer = element;
        if nested {
            element = label(&mut session, element, "", [direction(own), (LEFT, px(3))]);
        }
        for part in texts {
            label(&mut session, element, part, []);
        }
        label(&mut session, text, "d", []);
        let parts = session.run_fragments(text, &|id| [element, outer].contains(&id));
        (lines(&session, text), format!("{parts:?}"))
    };
    for number in 0..64 {
        let [rtl, nested, spaced, hebrew, against, other] =
            [1, 2, 4, 8, 16, 32].map(|bit| number & bit != 0);
        let own = rtl != against;
        for width in [None, Some(100), Some(80), Some(60), Some(45)] {
            let before = ["a", "\u{5d0}"][usize::from(hebrew != other)];
            let word = ["bc", "\u{5d1}\u{5d2}"][usize::from(hebrew)];
            // A space between letters of both directions reads like the paragraph.
            let space = if other { rtl } else { hebrew };
            let before = &format!("{before}{}", if spaced { " " } else { "" });
            let whole = format!(" {word}");
            let [one, two, three] = [&[&*whole][..], &[" ", word], &[" ", " ", word]]
                .map(|texts| draw(before, texts, [rtl, own, nested], width));
            let said =
                format!("rtl {rtl}, own {own}, nested {nested}, spaced {spaced}, Hebrew {hebrew} after other {other}, {width:?}");
            if own == space {
                assert_eq!(one, two, "{said}");
                assert_eq!(two, three, "{said}");
            } else if width.is_none() && !other {
                // The padding stays at the word where the space reads against the element.
                assert_eq!([&one.0; 2], [&two.0, &three.0], "{said}");
            }
        }
    }
    // A number reads like the letters before it.
    for (before, own) in [("a", true), ("a", false), ("\u{5d0}", true)] {
        let draw = |texts: &[&str]| draw(before, texts, [true, own, false], None).0;
        assert_eq!(draw(&[" 12"]), draw(&[" ", "12"]), "{before} {own}");
    }
    let draw = |texts: &[&str]| draw("", texts, [true, true, false], None).0;
    for words in [["12", "\u{5d0}"], ["a", "b"]] {
        assert_eq!(draw(&[" ", words[0], words[1]]), draw(&words));
    }

    // The padding is between the letter before and the space, whatever the last word reads like, if that
    // word is on another line.
    for last in [" \u{5d2}", " c"] {
        let (mut session, root) = label_session();
        let text = label(&mut session, root, "", [(P::WIDTH, px(60))]);
        label(&mut session, text, "\u{5d0}", []);
        let element = label(&mut session, text, "", [direction(true), (RIGHT, px(7))]);
        let space = label(&mut session, element, " ", []);
        label(&mut session, element, "\u{5d1}", []);
        label(&mut session, element, last, []);
        let parts = session.run_fragments(text, &|id| id == space).unwrap();
        let end = parts[0].1[0].x + parts[0].1[0].width;
        let line = &lines(&session, text)[0];
        let before = line.iter().find(|(c, _)| *c == '\u{5d0}').unwrap();
        assert_eq!(before.1 - end, 7., "{last}");
    }

    // At the start of a paragraph the box around the space still has its own padding only.
    let (mut session, root) = label_session();
    let text = label(&mut session, root, "", []);
    let element = label(&mut session, text, "", [(LEFT, px(8)), (RIGHT, px(3))]);
    let edges = [(LEFT, px(24)), (RIGHT, px(3))];
    let space = label(&mut session, element, "", edges);
    label(&mut session, space, " ", []);
    label(&mut session, element, "a", []);
    assert_eq!(lines(&session, text), [[('a', 35.)]]);
    let parts = session.run_fragments(text, &|id| id == space).unwrap();
    assert_eq!([parts[0].1[0].x, parts[0].1[0].width], [8., 27.]);
}

/// The box of an image from the corner of its paragraph, in points.
fn image_box(session: &CoreSession, image: SlotId) -> [f32; 4] {
    let rect = session.layout_output(image).unwrap().rect;
    [rect.x, rect.y, rect.width, rect.height].map(|side| side as f32 / 64.)
}

/// The letters stand on the baseline, where the lower edge of an image is.
#[test]
fn an_image_has_its_box_on_its_line() {
    let (mut session, root) = label_session_with(fragments::Square(true));
    let text = label(&mut session, root, "", []);
    let before = label(&mut session, text, "ab ", []);
    let element = label(&mut session, text, "", [(LEFT, px(8))]);
    let icon = image(&mut session, element, 30);
    let after = label(&mut session, element, "c", []);
    assert_eq!(image_box(&session, icon), [56., 0., 12., 30.]);
    let low = BASELINE - 8.;
    let mut set = |id, property, value: Option<V>, wanted| {
        let value = value.map(StyleOperand::Value);
        session
            .turn(|t| t.set_style_value(id, property, value))
            .unwrap();
        assert_eq!(image_box(&session, icon), wanted, "{property:?} {value:?}");
    };
    let none = V::Display(exact_core::style_ir::Display::None);
    for (id, property, value, wanted) in [
        (icon, P::HEIGHT, Some(px(8)), [56., low, 12., 8.]),
        (icon, P::WIDTH, Some(px(20)), [56., low, 20., 8.]),
        (element, LEFT, Some(px(2)), [50., low, 20., 8.]),
        (before, P::DISPLAY, Some(none), [2., low, 20., 8.]),
        (before, P::DISPLAY, None, [50., low, 20., 8.]),
        (icon, P::DISPLAY, Some(none), [0.; 4]),
        (icon, P::DISPLAY, None, [50., low, 20., 8.]),
        (element, P::DISPLAY, Some(none), [0.; 4]),
        (element, P::DISPLAY, None, [50., low, 20., 8.]),
        (text, P::DISPLAY, Some(none), [0.; 4]),
        (text, P::DISPLAY, None, [50., low, 20., 8.]),
    ] {
        set(id, property, value, wanted);
    }
    for (id, words, wanted) in [
        (after, "cd", [50., low, 20., 8.]),
        (before, "a ", [34., low, 20., 8.]),
        // 10 letters are 160px of 165px.
        (before, "abcdefghij", [2., LINE + low, 20., 8.]),
    ] {
        session.turn(|t| t.set_text(id, words)).unwrap();
        assert_eq!(image_box(&session, icon), wanted, "{words}");
    }
    let refused = session.turn(|t| {
        t.set_text(before, "a ")?;
        Err::<(), _>(exact_core::CoreFault::InvalidPhase)
    });
    assert!(refused.is_err());
    assert_eq!(image_box(&session, icon), [2., LINE + low, 20., 8.]);
}

/// On each line, the left padding is beside what is leftmost of the element and the right one beside
/// what is rightmost (CSS 2.2 §8.6). Letters and rectangles as in Chromium and Firefox.
#[test]
fn padding_is_at_the_sides_of_an_element_on_its_lines() {
    let turned = |rtl| {
        let direction = [Direction::Ltr, Direction::Rtl][usize::from(rtl)];
        (P::DIRECTION, V::Direction(direction))
    };
    // The elements by depth, each with its text, and its direction and sides if it has any.
    type Element<'a> = (usize, &'a str, Option<(bool, i32, i32)>);
    let draw = |rules: &[(P, V)], elements: &[Element]| {
        let (mut session, root) = label_session_with(fragments::Square(false));
        let text = label(&mut session, root, "", rules.iter().copied());
        let (mut around, mut padded, mut images) = (vec![text], vec![], vec![]);
        for &(depth, words, sides) in elements {
            around.truncate(depth + 1);
            let sides =
                sides.map(|(rtl, left, right)| [turned(rtl), (LEFT, px(left)), (RIGHT, px(right))]);
            let id = match words {
                "image" => image(&mut session, around[depth], 12),
                _ => label(
                    &mut session,
                    around[depth],
                    words,
                    sides.into_iter().flatten(),
                ),
            };
            padded.extend(sides.map(|_| id));
            images.extend((words == "image").then_some(id));
            around.push(id);
        }
        let parts = session.run_fragments(text, &|id| padded.contains(&id));
        let boxes = parts.unwrap().into_iter().flat_map(|(_, boxes)| boxes);
        let boxes = boxes.map(|at| [at.x, at.width]);
        let images = images.iter().map(|&id| image_box(&session, id));
        // The rectangles of the elements, then the boxes of the images.
        let boxes: Vec<_> = boxes
            .chain(images.map(|[x, _, wide, _]| [x, wide]))
            .collect();
        let places = lines(&session, text).concat();
        let places: Vec<_> = places.into_iter().map(|(_, x)| x).collect();
        (places, boxes)
    };
    let [ltr, rtl] = [false, true].map(turned);

    let against = [
        (0, "", Some((true, 8, 24))),
        (1, "a", None),
        (1, "bc", None),
    ];
    let boxes = vec![[0., 80.]];
    assert_eq!(draw(&[ltr], &against), (vec![8., 24., 40.], boxes));
    let centre = (P::TEXT_ALIGN, V::Keyword(2));
    let boxes = vec![[42.5, 80.]];
    assert_eq!(
        draw(&[ltr, centre], &against),
        (vec![50.5, 66.5, 82.5], boxes)
    );
    // An element that wraps has its start on the first line and its end on the last.
    let [narrow, wide] = [80, 90].map(|width| (P::WIDTH, px(width)));
    let words = [
        (0, "", Some((true, 8, 24))),
        (1, "a", None),
        (1, "b cd", None),
        (1, "e", None),
    ];
    let (places, boxes) = (vec![0., 16., 8., 24., 40.], vec![[0., 56.]; 2]);
    assert_eq!(draw(&[ltr, narrow], &words), (places, boxes));
    let (places, boxes) = (vec![12., 28., 20., 36., 52.], vec![[12., 56.]; 2]);
    assert_eq!(draw(&[ltr, narrow, centre], &words), (places, boxes));
    let hebrew = [
        (0, "", Some((false, 8, 24))),
        (1, "\u{5d0}", None),
        (1, "\u{5d1} \u{5d2}\u{5d3}", None),
        (1, "\u{5d4}", None),
    ];
    let (places, boxes) = (vec![48., 64., 8., 24., 40.], vec![[40., 40.], [8., 72.]]);
    assert_eq!(draw(&[rtl, narrow], &hebrew), (places, boxes));
    // It has neither on a line between them.
    let three = [&words[..], &[(1, " fg", None)]].concat();
    let places = vec![0., 16., 0., 16., 32., 8., 24.];
    let boxes = vec![[0., 56.], [0., 48.], [0., 40.]];
    assert_eq!(draw(&[ltr, narrow], &three), (places, boxes));
    // The line that a limit shows is the same one.
    let (limit, boxes) = ((P::LINE_CLAMP, V::Integer(1)), vec![[0., 56.]]);
    let long = [words[0], words[1], (1, "b cde", None)];
    for words in [&words[..], &long] {
        let shown = draw(&[ltr, narrow, limit], words);
        assert_eq!((&shown.0[..2], &shown.1), (&[0., 16.][..], &boxes));
    }
    // An element on one line of a paragraph that wraps.
    let second = [&[(0, "xyz ", None)], &against[..]].concat();
    let places = vec![0., 16., 32., 8., 24., 40.];
    let boxes = vec![[0., 80.]];
    let width = (P::WIDTH, px(100));
    assert_eq!(draw(&[ltr, width], &second), (places, boxes));
    // White space that hangs is not an edge of the element, and moves no word.
    let hangs = [
        (0, "", Some((false, 8, 4))),
        (1, "ab", None),
        (1, "c", None),
        (1, " d", None),
    ];
    let (places, boxes) = (vec![42., 58., 74., 70.], vec![[34., 56.], [70., 20.]]);
    assert_eq!(draw(&[rtl, wide], &hangs), (places, boxes));
    let alone = [
        (0, "abc", None),
        (0, "", Some((false, 8, 4))),
        (1, " ", None),
        (1, "\u{5d0}\u{5d1}", None),
    ];
    let places = [42., 58., 74., 54., 70.];
    assert_eq!(draw(&[rtl, wide], &alone).0, places);
    let hangs = [
        (0, "abc", None),
        (0, "", Some((false, 8, 4))),
        (1, "de", None),
        (1, " f", None),
    ];
    let (places, boxes) = (
        vec![12., 28., 44., 68., 84., 80.],
        vec![[60., 40.], [80., 20.]],
    );
    let width = (P::WIDTH, px(100));
    assert_eq!(draw(&[rtl, width], &hangs), (places, boxes));
    // A space that is a text of its own is an edge.
    let space = [
        (0, "a", None),
        (0, "", Some((true, 8, 24))),
        (1, "bc", None),
        (1, " ", None),
    ];
    let (places, boxes) = (vec![93., 109., 125.], vec![[85., 8.], [109., 56.]]);
    assert_eq!(draw(&[rtl], &space), (places, boxes));
    // An element without text is an edge.
    let empty = [
        (0, "\u{5d0}", None),
        (0, "12", Some((true, 0, 0))),
        (0, "", Some((false, 0, 24))),
        (1, "12", Some((false, 3, 0))),
        (1, "", Some((true, 0, 0))),
    ];
    assert_eq!(draw(&[ltr], &empty).0, [0., 16., 35., 51., 67.]);
    // A line that its box cuts off is whole.
    let cut = [
        (P::WHITE_SPACE, V::Keyword(2)),
        (P::OVERFLOW_X, V::Keyword(1)),
        (P::OVERFLOW_Y, V::Keyword(1)),
        (P::TEXT_OVERFLOW, V::Keyword(1)),
    ];
    let (places, boxes) = draw(&[&[ltr, (P::WIDTH, px(60))][..], &cut].concat(), &against);
    assert_eq!((places[0], boxes[0][0]), (8., 0.));

    // A sign at the end reads like the paragraph, so it is the leftmost part.
    let sign = [
        (0, "", Some((false, 8, 24))),
        (1, "a", None),
        (1, "-", None),
    ];
    let boxes = vec![[101., 64.]];
    assert_eq!(draw(&[rtl], &sign), (vec![109., 125.], boxes));
    // Between two words of the element stands one that is not in it.
    let apart = [
        (0, "\u{5d0}", None),
        (0, "", Some((false, 0, 7))),
        (1, "\u{5d1}", None),
        (1, "a", None),
    ];
    let boxes = vec![[0., 16.], [32., 23.]];
    assert_eq!(draw(&[ltr], &apart), (vec![0., 16., 32.], boxes));
    let apart = [
        (0, "\u{5d0}", None),
        (0, "", Some((true, 3, 7))),
        (1, "\u{5d1}", None),
        (1, "c", None),
    ];
    let boxes = vec![[0., 19.], [35., 23.]];
    assert_eq!(draw(&[ltr], &apart), (vec![3., 19., 35.], boxes));
    // Two elements of both directions around one letter, and one in another.
    let around = [
        (0, "", Some((true, 0, 8))),
        (1, "", Some((false, 0, 24))),
        (2, "a", None),
        (0, "b", None),
    ];
    let boxes = vec![[101., 48.], [101., 40.]];
    assert_eq!(draw(&[rtl], &around), (vec![101., 149.], boxes));
    for (depth, second, wide) in [(0, 48., 48.), (1, 40., 64.)] {
        let around = [
            (0, "", Some((true, 0, 8))),
            (1, "", Some((false, 0, 24))),
            (2, "a", None),
            (depth, "b", None),
        ];
        let boxes = vec![[0., wide], [0., 40.]];
        assert_eq!(draw(&[ltr], &around), (vec![0., second], boxes));
    }
    let nested = [
        (0, "a", None),
        (0, "", Some((false, 8, 8))),
        (1, "\u{5d0}", None),
        (1, "", Some((true, 3, 4))),
        (2, "b", None),
        (2, "\u{5d1}", None),
        (0, "c", None),
    ];
    let boxes = vec![[16., 71.], [40., 39.]];
    assert_eq!(draw(&[ltr], &nested), (vec![0., 24., 43., 59., 87.], boxes));
    // An accent of its own stays at its letter, though it stands where the element begins.
    let accent = |sides| {
        let words = [
            (0, "e\u{301}", None),
            (0, "", Some(sides)),
            (1, "a", None),
            (1, "b", None),
        ];
        draw(&[ltr], &words).0
    };
    let (plain, padded) = (accent((true, 0, 0)), accent((true, 8, 0)));
    assert_eq!(padded[..2], plain[..2]);
    assert_eq!(padded[2..], [24., 40.]);
    // An image and a space at the end are parts of the element too.
    let image = (1, "image", None);
    let element = (0, "", Some((true, 8, 24)));
    let boxes = vec![[0., 60.], [8., 12.]];
    let first = [element, image, (1, "a", None), (0, "b", None)];
    assert_eq!(draw(&[ltr], &first), (vec![20., 60.], boxes));
    let inner = [
        element,
        (1, "", Some((false, 3, 4))),
        (2, "image", None),
        (1, "a", None),
    ];
    let boxes = vec![[0., 67.], [8., 19.], [11., 12.]];
    assert_eq!(draw(&[ltr], &inner), (vec![27.], boxes));
    let narrow = (P::WIDTH, px(80));
    let boxes = vec![[0., 56.], [0., 52.], [40., 12.]];
    let last = [element, (1, "a", None), (1, "b cd", None), image];
    assert_eq!(draw(&[ltr, narrow], &last), (vec![0., 16., 8., 24.], boxes));
    let boxes = vec![[0., 52.], [0., 56.], [0., 12.]];
    let first = [element, image, (1, "b cd", None), (1, "e", None)];
    assert_eq!(
        draw(&[ltr, narrow], &first),
        (vec![12., 8., 24., 40.], boxes)
    );
    let element = (0, "", Some((false, 8, 24)));
    let boxes = vec![[89., 24.], [129., 36.], [129., 12.]];
    let first = [element, image, (1, "a", None), (0, "b", None)];
    assert_eq!(draw(&[rtl], &first), (vec![97., 113.], boxes));
    let boxes = vec![[89., 76.], [97., 12.]];
    let last = [element, (1, "ab", None), image];
    assert_eq!(draw(&[rtl], &last), (vec![109., 125.], boxes));
    for direction in [false, true] {
        let hebrew = [
            (0, "\u{5d0}", None),
            (0, "", Some((direction, 3, 7))),
            (1, "\u{5d1}", None),
            image,
            (0, "\u{5d2}", None),
        ];
        let boxes = vec![[16., 38.], [19., 12.]];
        assert_eq!(draw(&[ltr], &hebrew), (vec![0., 31., 54.], boxes));
    }
    let space = [
        (0, "", Some((true, 8, 24))),
        (1, "a", None),
        (1, " ", None),
        (0, "b", None),
    ];
    let boxes = vec![[0., 64.]];
    assert_eq!(draw(&[ltr], &space), (vec![8., 64.], boxes));
}
