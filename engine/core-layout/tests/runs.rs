//! Where a paragraph of styled runs breaks, by the run's style and the paragraph's.
#![forbid(unsafe_code)]
use exact_core::{
    layout_seam::{Constraints, LayoutKind, Rect},
    style_ir::*,
    CoreSession,
};
use std::{cell::RefCell, rc::Rc};

/// A character of the test font at 16 px, in units.
const EM: i32 = 16 * 64;
const NOWRAP: (StylePropId, StyleValue) = (StylePropId::WHITE_SPACE, StyleValue::Keyword(2));
const PRE_WRAP: (StylePropId, StyleValue) = (StylePropId::WHITE_SPACE, StyleValue::Keyword(1));
const ANYWHERE: (StylePropId, StyleValue) = (StylePropId::OVERFLOW_WRAP, StyleValue::Keyword(2));

type Style = &'static [(StylePropId, StyleValue)];

fn run(text: &str, style: Style) -> (&str, Style) {
    (text, style)
}

fn site(style: &[(StylePropId, StyleValue)]) -> StyleSite {
    let rules = style.iter().map(|&(property, value)| StyleRule {
        selector: Selector::default(),
        specificity: 1,
        order: 0,
        property,
        operand: StyleOperand::Value(value),
    });
    StyleSite::new(StyleIr::compile(&rules.collect::<Vec<_>>()).unwrap())
}

/// A paragraph of `runs`, in a `page` `width` characters wide. Its place is the same when the
/// paragraph gets its style in a later turn, since the core then sends the runs again.
fn place(width: i32, page: Style, paragraph: Style, runs: &[(&str, Style)]) -> Rect {
    let placed = |first: Style| {
        let mut s = session_with_lines();
        let text = s
            .turn(|t| {
                let offer = Constraints::new(width * EM, 800 * 64);
                let page = t.layout_node("", None, LayoutKind::Container, offer, site(page))?;
                let kind = LayoutKind::AbsentText;
                let text = t.layout_node("", Some(page), kind, offer, site(first))?;
                for &(run, style) in runs {
                    t.layout_node(run, Some(text), LayoutKind::Text, offer, site(style))?;
                }
                Ok(text)
            })
            .unwrap();
        s.turn(|t| t.set_layout_style(text, site(paragraph)))
            .unwrap();
        s.reader().get(text).unwrap().layout.unwrap().rect
    };
    let rect = placed(paragraph);
    assert_eq!(placed(&[]), rect);
    rect
}

fn lines(width: i32, paragraph: Style, runs: &[(&str, Style)]) -> i32 {
    let line = place(100, &[], &[], &[run("a", &[])]);
    place(width, &[], paragraph, runs).height / line.height
}

/// Chromium and Firefox give these lines, and those of each test below.
#[test]
fn a_run_wraps_by_its_own_white_space() {
    assert_eq!(lines(4, &[NOWRAP], &[run("ab cd ef", &[])]), 1);
    assert_eq!(lines(4, &[NOWRAP], &[run("ab cd ef", &[PRE_WRAP])]), 3);
}

#[test]
fn the_paragraph_decides_between_two_runs() {
    let end = run("cd", &[]);
    assert_eq!(lines(4, &[], &[run("ab-", &[NOWRAP]), end]), 2);
    // Two nowrap runs can be in one nowrap box, so they stay together.
    let both = [run("ab-", &[NOWRAP]), run("cd", &[NOWRAP])];
    assert_eq!(lines(4, &[], &both), 1);
    assert_eq!(lines(4, &[NOWRAP], &[run("ab-", &[]), end]), 1);
    // A space of the nowrap run is no place to break.
    assert_eq!(lines(4, &[], &[run("abc ", &[NOWRAP]), end]), 1);
    assert_eq!(lines(4, &[ANYWHERE], &[run("abcde", &[NOWRAP]), end]), 2);
}

#[test]
fn a_run_breaks_by_its_own_overflow_wrap() {
    let end = run("gh", &[]);
    assert_eq!(lines(4, &[], &[run("abcdef", &[]), end]), 1);
    assert_eq!(lines(4, &[], &[run("abcdef", &[ANYWHERE]), end]), 2);
}

/// The lines are `a`, `bbb cc` and `d`, not `a bbb` and `cc d`.
#[test]
fn a_break_at_a_word_is_the_last_choice_before_a_nowrap_run() {
    let runs = [run("a bbb", &[]), run(" cc", &[NOWRAP]), run(" d", &[])];
    assert_eq!(lines(6, &[], &runs), 3);
    assert_eq!(lines(6, &[ANYWHERE], &runs), 3);
}

#[test]
fn a_run_sets_a_property_of_the_paragraph_back() {
    const WRAPS: Style = &[(StylePropId::WHITE_SPACE, StyleValue::Keyword(0))];
    assert_eq!(lines(4, &[NOWRAP], &[run("ab cd", WRAPS)]), 2);
    const WHOLE: Style = &[(StylePropId::OVERFLOW_WRAP, StyleValue::Keyword(0))];
    assert_eq!(lines(4, &[ANYWHERE], &[run("abcdef", WHOLE)]), 1);
    const UPPER: Style = &[(StylePropId::TEXT_TRANSFORM, StyleValue::Keyword(1))];
    const AS_IS: Style = &[(StylePropId::TEXT_TRANSFORM, StyleValue::Keyword(0))];
    assert_eq!(lines(4, UPPER, &[run("ßß ß", &[])]), 2, "SSSS SS");
    assert_eq!(lines(4, UPPER, &[run("ßß ß", AS_IS)]), 1);
}

/// The lines after the limit are hidden, so a row can make the text narrower than a word.
#[test]
fn a_clamped_text_shrinks_in_a_row() {
    const CLAMP: Style = &[(StylePropId::LINE_CLAMP, StyleValue::Integer(1))];
    const ROW: Style = &[(StylePropId::DISPLAY, StyleValue::Display(Display::Flex))];
    let text = |style| place(4, ROW, style, &[run("ab abcdef", &[])]).width;
    assert_eq!(text(CLAMP), 4 * EM);
    assert_eq!(text(&[]), 6 * EM);
}

/// A word of a hidden line counts for the width.
#[test]
fn a_clamped_text_is_as_wide_as_its_longest_word() {
    const LEAST: Style = &[
        (StylePropId::LINE_CLAMP, StyleValue::Integer(1)),
        (StylePropId::WIDTH, StyleValue::Keyword(0)),
    ];
    let text = place(20, &[], LEAST, &[run("ab abcdef", &[])]);
    assert_eq!(text.width, 6 * EM);
}

const FLEX: (StylePropId, StyleValue) = (StylePropId::DISPLAY, StyleValue::Display(Display::Flex));
const GRID: (StylePropId, StyleValue) = (StylePropId::DISPLAY, StyleValue::Display(Display::Grid));
const COLUMN: (StylePropId, StyleValue) = (
    StylePropId::FLEX_DIRECTION,
    StyleValue::FlexDirection(FlexDirection::Column),
);

/// A host that shows a page acknowledges it, and the layout then records what it asked.
fn shown(s: &mut CoreSession) {
    while let Some(revision) = s.take_revision() {
        s.acknowledge(revision.epoch).unwrap();
    }
}

fn room(width: i32) -> Constraints {
    Constraints::new(width * 64, 800 * 64)
}

fn session_with_lines() -> CoreSession {
    let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(exact_core_layout::driver_all_with_inline(shaper)));
    s
}

/// The page, the box and the text are equally high, on a new page and after a resize.
#[test]
fn a_box_holds_the_lines_of_a_text_whose_content_limits_its_width() {
    const PAGES: [Style; 4] = [&[], &[FLEX], &[FLEX, COLUMN], &[GRID]];
    let line = place(100, &[], &[], &[run("a", &[])]).height;
    let offer = |width: i32| Constraints::new(width * EM, 800 * 64);
    let boxes = |page: Style, limit, widths: &[i32]| {
        let mut s = session_with_lines();
        let first = offer(widths[0]);
        let ids = s.turn(|t| {
            let page = t.layout_node("", None, LayoutKind::Container, first, site(page))?;
            let around = t.layout_node("", Some(page), LayoutKind::Container, first, site(&[]))?;
            let limit = site(&[limit]);
            let text = t.layout_node("ab cde", Some(around), LayoutKind::Text, first, limit)?;
            Ok([page, around, text])
        });
        let ids = ids.unwrap();
        for &width in &widths[1..] {
            shown(&mut s);
            s.turn(|t| t.constrain_root(ids[0], offer(width))).unwrap();
        }
        ids.map(|id| s.reader().get(id).unwrap().layout.unwrap().rect.height / line)
    };
    // The lines in pages 20, 4 and 2 characters wide.
    let limits = [
        (StylePropId::MAX_WIDTH, [[2, 2, 2], [1, 2, 2], [1, 2, 2]]),
        (StylePropId::MIN_WIDTH, [[1, 2, 2], [1, 1, 1], [1, 2, 2]]),
    ];
    for (property, keywords) in limits {
        for (keyword, lines) in (0..).zip(keywords) {
            for (width, lines) in [20, 4, 2].into_iter().zip(lines) {
                for page in PAGES {
                    let limit = (property, StyleValue::Keyword(keyword));
                    let new = boxes(page, limit, &[width]);
                    let resized = boxes(page, limit, &[30, width]);
                    assert_eq!(
                        [new, resized],
                        [[lines; 3]; 2],
                        "{limit:?} {page:?} {width}"
                    );
                }
            }
        }
    }
}

/// The fast paths ask the solver of lines for each text. After a resize, an edit, an undone turn or
/// another font size the boxes are those of a new page.
#[test]
fn a_page_with_lines_keeps_the_boxes_of_a_new_page() {
    const PAD: (StylePropId, StyleValue) = (StylePropId::PADDING, StyleValue::Length(3 * 64));
    const WRAP: (StylePropId, StyleValue) = (StylePropId::WRAP, StyleValue::Keyword(1));
    const BASELINE: (StylePropId, StyleValue) =
        (StylePropId::ALIGN, StyleValue::Align(Align::Baseline));
    const CLAMP: (StylePropId, StyleValue) = (StylePropId::LINE_CLAMP, StyleValue::Integer(2));
    const BALANCE: (StylePropId, StyleValue) =
        (StylePropId::TEXT_WRAP_STYLE, StyleValue::Keyword(1));
    const WORDS: [&str; 4] = ["some words", "three lines of words", "a few more", "ab"];
    const PLAIN: [Style; 4] = [
        &[PAD],
        &[PAD, FLEX, BASELINE],
        &[PAD, FLEX, WRAP],
        &[PAD, GRID, BASELINE],
    ];
    const CARDS: [Style; 3] = [&[PAD], &[PAD, FLEX, COLUMN], &[PAD, FLEX, BASELINE]];
    const START: Style = &[
        FLEX,
        COLUMN,
        (StylePropId::ALIGN, StyleValue::Align(Align::Start)),
    ];
    let large = (StylePropId::FONT_SIZE, StyleValue::Rem(1.5f32.to_bits()));
    let texts: [&[_]; 4] = [&[], &[CLAMP], &[BALANCE, PAD], &[large]];
    let font = |points| BodyFont::from_points(points).unwrap();
    let new = |width, points, words: &[&str; 4]| {
        let mut s = session_with_lines();
        let mut ids = vec![];
        s.turn(|t| {
            let mut mount = |t: &mut exact_core::Turn<'_>, text: &str, above, kind, style: &[_]| {
                ids.push(t.layout_node(text, above, kind, room(width), site(style))?);
                Ok::<_, exact_core::CoreFault>(ids[ids.len() - 1])
            };
            let page = mount(t, "", None, LayoutKind::Container, &[])?;
            for row in PLAIN {
                let row = mount(t, "", Some(page), LayoutKind::Container, row)?;
                for card in CARDS {
                    let card = mount(t, "", Some(row), LayoutKind::Container, card)?;
                    for (&style, words) in texts.iter().zip(words) {
                        mount(t, words, Some(card), LayoutKind::Text, style)?;
                    }
                    mount(t, "", Some(card), LayoutKind::Container, &[PAD])?;
                    // Its runs are boxes inside it.
                    let styled = mount(t, "", Some(card), LayoutKind::AbsentText, &[PAD])?;
                    for style in [&[][..], &[large]] {
                        let (kind, room) = (LayoutKind::Text, room(width));
                        t.layout_node("two runs ", Some(styled), kind, room, site(style))?;
                    }
                }
            }
            // The solver of lines gives a table here its first layout.
            let above = mount(t, "", Some(page), LayoutKind::Container, START)?;
            let above = mount(t, "", Some(above), LayoutKind::Container, &[])?;
            mount(t, WORDS[1], Some(above), LayoutKind::Text, &[NOWRAP])?;
            let above = mount(t, "", Some(above), LayoutKind::Container, &[FLEX, COLUMN])?;
            mount(t, "", Some(above), LayoutKind::Table, &[])?;
            t.set_body_font(&[page], font(points))
        })
        .unwrap();
        shown(&mut s);
        (s, ids)
    };
    let boxes = |s: &CoreSession, ids: &[exact_core::SlotId]| {
        let place = |&id| s.reader().get(id).unwrap().layout.unwrap();
        ids.iter().map(place).collect::<Vec<_>>()
    };
    // At each step the width, the size of the font, the first text, and whether the turn fails.
    let steps = [
        (180, 16., "some words", true),
        (260, 16., "some words", false),
        (140, 16., "some words", false),
        (140, 16., "many more words than before", false),
        (420, 16., "many more words than before", false),
        (420, 16., "one", true),
        (90, 16., "one", true),
        (420, 21., "many more words than before", false),
        (260, 21., "many more words than before", false),
        (260, 21., "one", false),
        (300, 16., "some words", false),
        (420, 16., "some words", false),
    ];
    let (mut s, ids) = new(420, 16., &WORDS);
    let mut kept = (420, 16., WORDS[0]);
    let mut resizes = 0;
    for (at, (width, points, first, fails)) in steps.into_iter().enumerate() {
        let allowed = s.limits().committed_effects;
        s.limits().committed_effects = allowed * usize::from(!fails);
        let turn = s.turn(|t| {
            if fails {
                t.propose_effect(1)?;
            }
            if width != kept.0 {
                t.constrain_root(ids[0], room(width))?;
            }
            if points != kept.1 {
                t.set_body_font(&[ids[0]], font(points))?;
            }
            if first != kept.2 {
                // The first text of each card, which is the fourth box of the page.
                for card in 0..PLAIN.len() * CARDS.len() {
                    t.set_text(ids[3 + card * 7 + card / CARDS.len()], first)?;
                }
            }
            t.into_view(|_| Ok(()))
        });
        s.limits().committed_effects = allowed;
        assert_eq!(turn.is_err(), fails, "step {at}");
        if (points, first) == (kept.1, kept.2) {
            resizes += s.layout_counters().solver_work;
        }
        shown(&mut s);
        if !fails {
            kept = (width, points, first);
        }
        let mut words = WORDS;
        words[0] = kept.2;
        let (fresh, same) = new(kept.0, kept.1, &words);
        assert_eq!(boxes(&s, &ids), boxes(&fresh, &same), "step {at}");
    }
    // The general solvers alone take 11,496 steps.
    assert!(resizes < 10_800, "{resizes}");
}

/// A growing block is measured, then laid out. The fast paths do both, and leave the row in it,
/// which holds texts, to the general solver. An edit of the text in the row still ends there. The
/// new text is as wide as the old one, so no box around it is asked for its widths.
#[test]
fn an_edit_after_a_resize_costs_what_one_before_it_does() {
    const GROW: Style = &[(StylePropId::FLEX_GROW, StyleValue::Factor(0x3f80_0000))];
    let boxes: [Style; 6] = [&[FLEX, COLUMN], &[FLEX], GROW, &[FLEX], &[FLEX], &[]];
    let mut s = session_with_lines();
    let mut ids = vec![];
    s.turn(|t| {
        let mut above = None;
        for (at, style) in boxes.into_iter().enumerate() {
            let kind = LayoutKind::Container;
            above = Some(t.layout_node("", above, kind, room(420), site(style))?);
            ids.extend(above);
            if at == 3 {
                t.layout_node("a title", above, LayoutKind::Text, room(420), site(&[]))?;
            }
        }
        ids.push(t.layout_node("cd", above, LayoutKind::Text, room(420), site(&[]))?);
        Ok(())
    })
    .unwrap();
    shown(&mut s);
    let edit = |s: &mut CoreSession, width, text| {
        s.turn(|t| {
            t.constrain_root(ids[0], room(width))?;
            t.set_text(ids[6], text)?;
            t.into_view(|_| Ok(()))
        })
        .unwrap();
        let work = s.layout_counters().solver_work;
        shown(s);
        work
    };
    let before = edit(&mut s, 420, "ab");
    assert!(before < 19, "{before}");
    for width in [400, 380, 360] {
        edit(&mut s, width, "ab");
        assert_eq!(edit(&mut s, width, "cd"), before, "{width}");
        assert_eq!(edit(&mut s, width, "ab"), before, "{width}");
    }
}

/// A resize asks the text for its height at its content and then as it grows, and the edit of the
/// grid asks both again.
#[test]
fn an_edit_of_a_grid_after_a_resize_keeps_the_boxes_of_a_new_page() {
    const P: fn(StylePropId, StyleValue) -> (StylePropId, StyleValue) = |p, v| (p, v);
    let grow = P(StylePropId::FLEX_GROW, StyleValue::Factor(1f32.to_bits()));
    let height = |h: i32| P(StylePropId::HEIGHT, StyleValue::Length(h * 64));
    let scrolls = P(StylePropId::OVERFLOW_Y, StyleValue::Keyword(2));
    let hidden = P(StylePropId::OVERFLOW_Y, StyleValue::Keyword(1));
    let grid = P(StylePropId::DISPLAY, StyleValue::Display(Display::Grid));
    for (tall, own, below) in [(200, grow, 20), (40, hidden, 120)] {
        let new = |width: i32, gap: i32| {
            let mut s = session_with_lines();
            let mut ids = vec![];
            s.turn(|t| {
                let kind = LayoutKind::Container;
                let gap = P(StylePropId::GAP, StyleValue::Length(gap * 64));
                let page = t.layout_node("", None, kind, room(width), site(&[grid, gap]))?;
                let port = &[FLEX, COLUMN, height(tall), scrolls];
                let port = t.layout_node("", Some(page), kind, room(width), site(port))?;
                let words = "three lines of words in here";
                let own = site(&[own]);
                let text = t.layout_node(words, Some(port), LayoutKind::Text, room(width), own)?;
                let last = site(&[height(below)]);
                let last = t.layout_node("", Some(port), kind, room(width), last)?;
                ids = vec![page, port, text, last];
                Ok(())
            })
            .unwrap();
            shown(&mut s);
            (s, ids)
        };
        let boxes = |s: &CoreSession, ids: &[exact_core::SlotId]| {
            let place = |&id| s.reader().get(id).unwrap().layout.unwrap();
            ids.iter().map(place).collect::<Vec<_>>()
        };
        let (mut s, ids) = new(90, 0);
        for (width, gap) in [(120, 0), (120, 2), (150, 2), (150, 0), (100, 0), (100, 3)] {
            s.turn(|t| {
                t.constrain_root(ids[0], room(width))?;
                let gap = StyleOperand::Value(StyleValue::Length(gap * 64));
                t.set_style_value(ids[0], StylePropId::GAP, Some(gap))?;
                t.into_view(|_| Ok(()))
            })
            .unwrap();
            shown(&mut s);
            let (fresh, same) = new(width, gap);
            assert_eq!(boxes(&s, &ids), boxes(&fresh, &same), "{width} {gap}");
        }
    }
}

/// The column lays its texts out at the height of their lines, then grown. An edit that keeps those
/// lines as high ends at the text, before a resize and after it.
#[test]
fn an_edit_of_a_grown_text_costs_the_same_after_a_resize() {
    const GROW: Style = &[(StylePropId::FLEX_GROW, StyleValue::Factor(0x3f80_0000))];
    let column = [
        FLEX,
        COLUMN,
        (StylePropId::HEIGHT, StyleValue::Length(200 * 64)),
    ];
    let mut s = session_with_lines();
    let mut ids = vec![];
    s.turn(|t| {
        let kind = LayoutKind::Container;
        let page = t.layout_node("", None, kind, room(420), site(&[]))?;
        let above = t.layout_node("", Some(page), kind, room(420), site(&column))?;
        ids.push(page);
        for text in ["cd", "beside"] {
            let kind = LayoutKind::Text;
            ids.push(t.layout_node(text, Some(above), kind, room(420), site(GROW))?);
        }
        Ok(())
    })
    .unwrap();
    shown(&mut s);
    let edit = |s: &mut CoreSession, width, text| {
        s.turn(|t| {
            t.constrain_root(ids[0], room(width))?;
            t.set_text(ids[1], text)?;
            t.into_view(|_| Ok(()))
        })
        .unwrap();
        let work = s.layout_counters().solver_work;
        shown(s);
        work
    };
    let before = edit(&mut s, 420, "ab");
    edit(&mut s, 420, "cd");
    for width in [400, 380, 360] {
        edit(&mut s, width, "cd");
        for text in ["ab", "cd"] {
            assert_eq!(edit(&mut s, width, text), before, "{width} {text}");
        }
    }
}

/// The resize back to the first width finds the grid's first layout again. The text that was edited
/// since is hidden, or in a hidden box, so that layout still holds until it is shown.
#[test]
fn a_page_keeps_its_boxes_when_a_hidden_text_was_edited_before_a_resize() {
    use exact_core_layout::templates::{install, Breadth, Track};
    type Rule = (StylePropId, StyleValue);
    let session = || {
        let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
        let driver = exact_core_layout::driver_all_with_inline(shaper);
        let lane = Track::MinMax(Breadth::Px(0.), Breadth::Fr(1.));
        let mut s = CoreSession::new(1);
        s.set_layout_driver(Some(install(driver, [(1, vec![lane; 2])].into()).unwrap()));
        s
    };
    let grid: &[Rule] = &[GRID, (StylePropId::GRID_COLUMNS, StyleValue::GridTracks(1))];
    let centered = (StylePropId::ALIGN, StyleValue::Align(Align::Center));
    let absolute = (StylePropId::POSITION, StyleValue::Keyword(2));
    let wide = (StylePropId::WIDTH, StyleValue::Length(160 * 64));
    let whole = (StylePropId::HEIGHT, StyleValue::Percent(10_000));
    let padded = (StylePropId::PAD_BOTTOM, StyleValue::Length(4 * 64));
    const LONG: &str = "ab ab ab ab ab ab ab ab ab";
    // Each box in the page with the one around it, its style and its text.
    let in_a_hidden_box: &[(usize, &[Rule], &str)] = &[
        (0, grid, ""),
        (1, &[], ""),
        (2, &[FLEX, COLUMN, centered], ""),
        (3, &[absolute], ""),
        (4, &[], LONG),
        (3, &[wide], "ab ab ab ab ab ab ab ab"),
        (2, &[], ""),
        (7, &[], "ab ab ab ab ab"),
    ];
    let hidden_itself: &[(usize, &[Rule], &str)] = &[
        (0, grid, ""),
        (1, &[], ""),
        (2, &[whole], ""),
        (2, &[], ""),
        (4, &[padded], ""),
        (5, &[absolute], LONG),
    ];
    // The width of each turn, and the text that it gives to a box.
    let far = [
        (320, 5, "ab ab"),
        (280, 5, LONG),
        (90, 5, LONG),
        (90, 5, "ab ab"),
        (320, 5, "ab ab"),
        (320, 8, "ab"),
    ];
    let near = [
        (200, 6, LONG),
        (200, 6, "ab"),
        (320, 6, "ab"),
        (320, 6, LONG),
    ];
    for (page, hides, turns) in [
        (in_a_hidden_box, 4, &far[..]),
        (hidden_itself, 6, &near[..]),
    ] {
        let new = |width, texts: &[&str], shows: bool| {
            let mut s = session();
            let mut ids = vec![];
            s.turn(|t| {
                let kind = LayoutKind::Container;
                ids.push(t.layout_node("", None, kind, room(width), site(&[]))?);
                for (&(above, style, _), text) in page.iter().zip(texts) {
                    let mut style = style.to_vec();
                    if ids.len() == hides && !shows {
                        let none = StyleValue::Display(Display::None);
                        style.push((StylePropId::DISPLAY, none));
                    }
                    let kind = if text.is_empty() {
                        LayoutKind::Container
                    } else {
                        LayoutKind::Text
                    };
                    let above = Some(ids[above]);
                    ids.push(t.layout_node(text, above, kind, room(width), site(&style))?);
                }
                Ok(())
            })
            .unwrap();
            shown(&mut s);
            (s, ids)
        };
        let boxes = |s: &CoreSession, ids: &[exact_core::SlotId]| {
            let place = |&id| s.reader().get(id).unwrap().layout;
            ids.iter().map(place).collect::<Vec<_>>()
        };
        let mut texts: Vec<_> = page.iter().map(|&(.., text)| text).collect();
        let (mut s, ids) = new(320, &texts, false);
        let (_, at, text) = turns[turns.len() - 1];
        let hidden = turns.iter().map(|&turn| (turn, false));
        let visible = [320, 90, 320].map(|width| ((width, at, text), true));
        for (n, ((width, at, text), shows)) in hidden.chain(visible).enumerate() {
            texts[at - 1] = text;
            s.turn(|t| {
                t.constrain_root(ids[0], room(width))?;
                t.set_text(ids[at], text)?;
                let display = if shows { Display::Block } else { Display::None };
                let display = StyleOperand::Value(StyleValue::Display(display));
                t.set_style_value(ids[hides], StylePropId::DISPLAY, Some(display))?;
                t.into_view(|_| Ok(()))
            })
            .unwrap();
            shown(&mut s);
            let (fresh, same) = new(width, &texts, shows);
            assert_eq!(boxes(&s, &ids), boxes(&fresh, &same), "{hides} {n}");
        }
    }
}

/// A row measures its item and then stretches it, and the general solvers answer for a box in it
/// both times. An edit makes the text there longer, and the next one makes it as short as before.
#[test]
fn an_item_that_a_row_stretched_follows_the_next_edit_too() {
    const LONG: &str = "ab ab ab ab ab ab ab ab ab ab";
    const WHOLE: StyleValue = StyleValue::Percent(10_000);
    let px = |property, n: i32| (property, StyleValue::Length(n * 64));
    let narrow = [FLEX, COLUMN, px(StylePropId::WIDTH, 160)];
    let low = [
        px(StylePropId::HEIGHT, 16),
        (StylePropId::FLEX_BASIS, WHOLE),
    ];
    let limited = [FLEX, px(StylePropId::MAX_WIDTH, 40)];
    let wide = [px(StylePropId::MIN_WIDTH, 80)];
    // Each box in the page, with the one around it.
    type Tree<'a> = &'a [(usize, &'a [(StylePropId, StyleValue)])];
    let column: Tree<'_> = &[(0, &[FLEX]), (1, &narrow), (2, &low), (3, &[]), (4, &[])];
    let row: Tree<'_> = &[
        (0, &[FLEX]),
        (1, &[]),
        (2, &limited),
        (3, &[]),
        (3, &[]),
        (5, &wide),
    ];
    for (tree, text, first, width) in [(column, 5, 320, 280), (row, 4, 90, 160)] {
        let new = |width, words: &str| {
            let mut s = session_with_lines();
            let mut ids = vec![];
            s.turn(|t| {
                ids.push(t.layout_node("", None, LayoutKind::Container, room(width), site(&[]))?);
                for (at, &(above, style)) in tree.iter().enumerate() {
                    let (words, kind) = if at + 1 == text {
                        (words, LayoutKind::Text)
                    } else {
                        ("", LayoutKind::Container)
                    };
                    let above = Some(ids[above]);
                    ids.push(t.layout_node(words, above, kind, room(width), site(style))?);
                }
                Ok(())
            })
            .unwrap();
            shown(&mut s);
            (s, ids)
        };
        let boxes = |s: &CoreSession, ids: &[exact_core::SlotId]| {
            let place = |&id| s.reader().get(id).unwrap().layout.unwrap();
            ids.iter().map(place).collect::<Vec<_>>()
        };
        let (mut s, ids) = new(first, "ab ab");
        for words in ["ab ab", LONG, "ab ab"] {
            s.turn(|t| {
                t.constrain_root(ids[0], room(width))?;
                t.set_text(ids[text], words)?;
                t.into_view(|_| Ok(()))
            })
            .unwrap();
            shown(&mut s);
            let (fresh, same) = new(width, words);
            assert_eq!(boxes(&s, &ids), boxes(&fresh, &same), "{width} {words}");
        }
    }
}

/// A later style that changes the case of a text alone gives the letters and the width of a new
/// page, and so does the one that takes it back.
#[test]
fn a_text_gets_new_letters_when_only_its_case_changes() {
    const UPPER: Style = &[(StylePropId::TEXT_TRANSFORM, StyleValue::Keyword(1))];
    let shows = |styles: &[Style]| {
        let mut s = session_with_lines();
        let text = s.turn(|t| {
            let page = t.layout_node("", None, LayoutKind::Container, room(320), site(&[FLEX]))?;
            t.layout_node(
                "ß b",
                Some(page),
                LayoutKind::Text,
                room(320),
                site(styles[0]),
            )
        });
        let text = text.unwrap();
        for style in &styles[1..] {
            shown(&mut s);
            s.turn(|t| t.set_layout_style(text, site(style))).unwrap();
        }
        let width = s.reader().get(text).unwrap().layout.unwrap().rect.width;
        (width / EM, s.glyph_lines(text).unwrap())
    };
    let [plain, upper] = [&[], UPPER].map(|style| shows(&[style]));
    assert_eq!([plain.0, upper.0], [3, 4], "ß b, SS B");
    assert_eq!(shows(&[&[], UPPER]), upper);
    assert_eq!(shows(&[UPPER, &[]]), plain);
}
