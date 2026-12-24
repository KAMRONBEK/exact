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

/// A paragraph of `runs`, in a `page` `width` characters wide. Its place is the same when the
/// paragraph gets its style in a later turn, since the core then sends the runs again.
fn place(width: i32, page: Style, paragraph: Style, runs: &[(&str, Style)]) -> Rect {
    let site = |style: Style| {
        let rules = style.iter().map(|&(property, value)| StyleRule {
            selector: Selector::default(),
            specificity: 1,
            order: 0,
            property,
            operand: StyleOperand::Value(value),
        });
        StyleSite::new(StyleIr::compile(&rules.collect::<Vec<_>>()).unwrap())
    };
    let placed = |first: Style| {
        let mut s = CoreSession::new(1);
        let shaper = Rc::new(RefCell::new(exact_layout::DeterministicShaper::default()));
        s.set_layout_driver(Some(exact_core_layout::driver_all_with_inline(shaper)));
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
