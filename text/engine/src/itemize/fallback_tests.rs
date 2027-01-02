use super::*;
use exact_layout::{
    DeterministicShaper, FontMetrics, FontStyle, Lang, Segmentation, ShapeRequest, ShapedRun,
    ShaperCapabilities,
};
use std::{
    cell::RefCell,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

struct Fallback<'a> {
    calls: &'a RefCell<Vec<Range<usize>>>,
    context: &'a str,
}

impl Shaper for Fallback<'_> {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        DeterministicShaper::default().shape(req)
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        DeterministicShaper::default().metrics(font)
    }
    fn fallback(
        &mut self,
        text: &str,
        style: &FontStyle,
        lang: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        self.fallback_window(text, 0..text.len(), style, lang)
    }
    fn fallback_window(
        &mut self,
        text: &str,
        target: Range<usize>,
        _: &FontStyle,
        _: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        assert!(
            std::ptr::eq(text, self.context),
            "the target lost its context"
        );
        self.calls.borrow_mut().push(target.clone());
        let mut at = target.start;
        let mut ranges = Vec::new();
        while at < target.end {
            let font = at / 6;
            let end = (6 * (font + 1)).min(target.end);
            ranges.push((
                at - target.start..end - target.start,
                FontId((font % 2) as u32),
            ));
            at = end;
        }
        ranges
    }
    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }
    fn capabilities(&self) -> ShaperCapabilities {
        ShaperCapabilities::default()
    }
}

fn read_fallback(text: &str) -> (usize, Vec<Range<usize>>) {
    let style = [TextStyle::default()];
    let flow = crate::whitespace::phase_one(&crate::items::Items::plain(text), &style);
    let levels = crate::bidi::resolve(text, None);
    let calls = RefCell::new(Vec::new());
    let mut shaper = Fallback {
        calls: &calls,
        context: &flow.text,
    };
    let mut work = crate::work::Work::scheduled(Default::default());
    let bounds = crate::work::finish(GraphemeBounds::for_flow(&flow, &mut Default::default()));
    let mut task = pin!(itemize_steps(
        &flow,
        &style,
        &levels,
        &bounds,
        &mut shaper,
        &mut work
    ));
    let mut cx = Context::from_waker(Waker::noop());
    for polls in 1.. {
        let before = calls.borrow().len();
        let answer = task.as_mut().poll(&mut cx);
        let seen = calls.borrow();
        assert!(
            seen.len() - before <= 1,
            "more than one fallback call in a poll"
        );
        if let Some(window) = seen.get(before) {
            assert!(
                window.len() <= 4096,
                "fallback requested {} bytes",
                window.len()
            );
        }
        if let Poll::Ready(items) = answer {
            let items = items.unwrap();
            assert_eq!(items.runs.len(), text.len().div_ceil(6));
            for (i, run) in items.runs.iter().enumerate() {
                assert_eq!(
                    (run.bytes.clone(), run.font),
                    (6 * i..(6 * (i + 1)).min(text.len()), FontId((i % 2) as u32))
                );
            }
            assert_eq!(seen.first().unwrap().start, 0);
            assert_eq!(seen.last().unwrap().end, text.len());
            assert!(seen.windows(2).all(|pair| pair[0].end == pair[1].start));
            return (polls, seen.clone());
        }
    }
    unreachable!()
}

#[test]
fn fallback_windows_keep_context_and_stitch_font_runs() {
    for runs in [8192usize, 65_536] {
        let start = std::time::Instant::now();
        let (polls, windows) = read_fallback(&"Ḋ".repeat(2 * runs));
        let calls = windows.len();
        assert_eq!(calls, (runs * 6).div_ceil(4095));
        println!(
            "{runs} runs, {polls} itemization polls, {calls} fallback calls, {} ns",
            start.elapsed().as_nanos()
        );
    }
}

#[test]
fn default_fallback_limit_yields_between_ascii_windows() {
    let (_, windows) = read_fallback(&"a".repeat(10_000));
    assert_eq!(windows, [0..4096, 4096..8192, 8192..10_000]);
    let (_, windows) = read_fallback(&("a".repeat(8192) + "\u{301}"));
    assert_eq!(windows, [0..4096, 4096..8191, 8191..8194]);
}

#[test]
fn an_edit_keeps_the_hosts_fallback_windows() {
    use crate::{
        edit::{EditReceipt, ParagraphState},
        lines::Settings,
    };
    use exact_layout::Epoch;

    let mut shaper = PrefixFace {
        limit: 8,
        calls: vec![],
    };
    let assert_targets = |shaper: &PrefixFace| {
        assert!(shaper
            .calls
            .iter()
            .map(|(_, target)| target.clone())
            .eq([0..8, 8..16, 16..24]));
    };
    let mut state = ParagraphState::new(
        "a".repeat(24),
        TextStyle::default(),
        Settings::default(),
        Epoch(1),
        &mut shaper,
        None,
    )
    .unwrap();
    assert_targets(&shaper);
    shaper.calls.clear();
    state
        .apply(
            EditReceipt {
                range: 0..1,
                new_text: "b".into(),
                epoch: Epoch(2),
            },
            &mut shaper,
            None,
        )
        .unwrap();
    assert_targets(&shaper);
}

struct PrefixFace {
    limit: usize,
    calls: Vec<(String, Range<usize>)>,
}

impl Shaper for PrefixFace {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        DeterministicShaper::default().shape(req)
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        DeterministicShaper::default().metrics(font)
    }

    fn fallback(&mut self, _: &str, _: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        panic!("expected paragraph fallback")
    }

    fn fallback_window_limit(&self) -> usize {
        self.limit
    }

    fn fallback_window(
        &mut self,
        paragraph: &str,
        target: Range<usize>,
        _: &FontStyle,
        _: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        assert!(target.len() <= self.limit);
        self.calls.push((paragraph.to_owned(), target.clone()));
        let face = if paragraph.starts_with("HEADER") {
            9
        } else {
            7
        };
        vec![(0..target.len(), FontId(face))]
    }

    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }

    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

#[test]
fn a_one_byte_fallback_window_accepts_ascii() {
    use crate::{items::Items, lines::Prepared};
    let mut shaper = PrefixFace {
        limit: 1,
        calls: vec![],
    };
    let p = Prepared::new(
        &Items::plain("a"),
        &[TextStyle::default()],
        Default::default(),
        &mut shaper,
    )
    .unwrap();
    assert_eq!(shaper.calls, [("a".into(), 0..1)]);
    assert_eq!(p.itemization.runs[0].font, FontId(7));
}

#[test]
fn a_window_that_fits_only_the_first_scalar_keeps_the_grapheme_in_one_face() {
    use crate::{items::Items, lines::Prepared};
    let text = "e\u{301}a";
    let mut shaper = PrefixFace {
        limit: 1,
        calls: vec![],
    };
    let p = Prepared::new(
        &Items::plain(text),
        &[TextStyle::default()],
        Default::default(),
        &mut shaper,
    )
    .unwrap();
    assert_eq!(shaper.calls, [(text.into(), 0..1), (text.into(), 3..4)]);
    assert_eq!(p.itemization.runs.len(), 1);
    assert_eq!(p.itemization.runs[0].bytes, 0..4);
    assert_eq!(p.itemization.runs[0].font, FontId(7));
}

#[test]
fn a_one_byte_fallback_window_refuses_a_multibyte_scalar() {
    use crate::{items::Items, lines::Prepared};
    let mut shaper = PrefixFace {
        limit: 1,
        calls: vec![],
    };
    let result = Prepared::new(
        &Items::plain("é"),
        &[TextStyle::default()],
        Default::default(),
        &mut shaper,
    );
    assert!(matches!(
        result,
        Err(exact_layout::LayoutRefusal::Leaf(
            exact_layout::LeafFailure::Unavailable
        ))
    ));
    assert!(shaper.calls.is_empty());

    let mut job = crate::lines::Preparation::new(
        Items::plain("é"),
        std::rc::Rc::new(vec![TextStyle::default()]),
        Default::default(),
        shaper,
        None,
        &exact_layout::CalcTable::default(),
        None,
        exact_layout::FragmentArena::default(),
    )
    .unwrap();
    loop {
        if let Poll::Ready(answer) = job.step(&mut exact_layout::Budget::new(1)) {
            assert!(matches!(
                answer,
                Err(exact_layout::LayoutRefusal::Leaf(
                    exact_layout::LeafFailure::Unavailable
                ))
            ));
            break;
        }
    }
}

#[test]
fn an_edit_that_cannot_fit_a_scalar_keeps_the_accepted_paragraph() {
    use crate::edit::{EditError, EditReceipt, ParagraphState};
    use exact_layout::{Epoch, LayoutRefusal, LeafFailure};

    let mut shaper = PrefixFace {
        limit: 1,
        calls: vec![],
    };
    let mut state = ParagraphState::new(
        "a".into(),
        TextStyle::default(),
        Default::default(),
        Epoch(1),
        &mut shaper,
        None,
    )
    .unwrap();
    let accepted = state.lines().to_vec();
    let refused = state.apply(
        EditReceipt {
            range: 0..1,
            new_text: "é".into(),
            epoch: Epoch(2),
        },
        &mut shaper,
        None,
    );
    assert_eq!(
        refused,
        Err(EditError::Layout(LayoutRefusal::Leaf(
            LeafFailure::Unavailable
        )))
    );
    assert_eq!(state.text(), "a");
    assert_eq!(state.lines(), accepted);
    assert_eq!(state.epoch(), Epoch(1));
}

#[test]
fn contextual_fallback_edits_match_fresh_layout() {
    use crate::edit::{EditReceipt, ParagraphState};
    use crate::lines::Settings;
    use exact_layout::Epoch;

    let original = format!("HEADER {}", "word ".repeat(32).trim_end());
    let suffix = original.len() - 13;
    for (range, replacement) in [(suffix..suffix + 1, "X"), (0..6, "PREFIX")] {
        let mut shaper = PrefixFace {
            limit: 8,
            calls: vec![],
        };
        let build = |text, epoch, shaper: &mut PrefixFace| {
            ParagraphState::new(
                text,
                TextStyle::default(),
                Settings {
                    width: LayoutUnit::from_raw(120 * 64),
                    ..Default::default()
                },
                Epoch(epoch),
                shaper,
                None,
            )
            .unwrap()
        };
        let mut state = build(original.clone(), 1, &mut shaper);
        assert!(state.lines().len() > 5);
        let mut expected = original.clone();
        expected.replace_range(range.clone(), replacement);
        shaper.calls.clear();
        state
            .apply(
                EditReceipt {
                    range,
                    new_text: replacement.into(),
                    epoch: Epoch(2),
                },
                &mut shaper,
                None,
            )
            .unwrap();
        let calls = std::mem::take(&mut shaper.calls);
        let fresh = build(expected, 2, &mut shaper);
        assert_eq!(
            calls, shaper.calls,
            "fallback paragraph and absolute ranges"
        );
        assert_eq!(
            state.lines(),
            fresh.lines(),
            "settled glyph faces and geometry"
        );
    }
}

/// Each scalar takes the first face that has a glyph for it. Face 1 has the Latin
/// letters, face 2 the Hebrew point and face 3 the virama and the accents.
struct ScalarFaces;

impl Shaper for ScalarFaces {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        // The browser's rounded advances at 100 px in Nimbus Sans, whose letters
        // keep their face while the marks add nothing.
        let mut run = DeterministicShaper::default().shape(req);
        for glyph in &mut run.glyphs {
            glyph.advance = match char::from_u32(glyph.id) {
                Some('\u{94d}' | '\u{5b8}' | '\u{300}' | '\u{301}') => 0.,
                _ => 56.,
            };
        }
        run
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        DeterministicShaper::default().metrics(font)
    }

    fn fallback(&mut self, text: &str, _: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        text.char_indices()
            .map(|(at, ch)| {
                let face = match ch {
                    '\u{5b8}' => 2,
                    '\u{94d}' | '\u{300}' | '\u{301}' => 3,
                    _ => 1,
                };
                (at..at + ch.len_utf8(), FontId(face))
            })
            .collect()
    }

    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }

    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

#[test]
fn a_grapheme_takes_the_face_of_its_base_when_its_marks_have_others() {
    use crate::{
        items::Items,
        lines::{Prepared, Settings},
    };
    use Script::{Devanagari, Hebrew, Latin};
    let grave = script_extensions('\u{300}')[0];
    for (text, width, expected) in [
        (
            "a\u{94d}b",
            112,
            &[(0..1, Latin, 1), (1..4, Devanagari, 1), (4..5, Latin, 1)][..],
        ),
        (
            "a\u{5b8}\u{300}",
            56,
            &[(0..1, Latin, 1), (1..3, Hebrew, 1), (3..5, grave, 1)],
        ),
        (
            "a\u{5b8}\u{300}b",
            112,
            &[(0..1, Latin, 1), (1..3, Hebrew, 1), (3..6, Latin, 1)],
        ),
        (
            "ab\u{300}\u{5b8}",
            112,
            &[(0..4, Latin, 1), (4..6, Hebrew, 1)],
        ),
        (
            "\u{5b8}\u{300}b",
            56,
            &[(0..2, Hebrew, 2), (2..4, Latin, 2), (4..5, Latin, 1)],
        ),
        ("a\u{300}b", 112, &[(0..4, Latin, 1)]),
    ] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let settings = Settings {
                direction,
                ..Default::default()
            };
            let p = Prepared::new(
                &Items::plain(text),
                &[TextStyle::default()],
                settings,
                &mut ScalarFaces,
            )
            .unwrap();
            assert_eq!(
                p.max_content_width(&mut ScalarFaces),
                LayoutUnit::from_raw(width * 64),
                "{text:?} {direction:?}"
            );
            let runs = &p.itemization.runs;
            assert_eq!(runs.len(), expected.len(), "{text:?} {direction:?}");
            for (run, (bytes, script, face)) in runs.iter().zip(expected) {
                assert_eq!(
                    (&run.bytes, run.script, run.font),
                    (bytes, *script, FontId(*face)),
                    "{text:?} {direction:?}"
                );
            }
        }
    }
}

#[test]
fn fallback_stops_at_a_style_change_inside_a_grapheme() {
    let mut items = crate::items::Items::plain("a\u{300}");
    items.push_text("\u{301}", 3, 1);
    let mut styles = [TextStyle::default(), TextStyle::default()];
    styles[1].font.weight = 700;
    let flow = crate::whitespace::phase_one(&items, &styles);
    let levels = crate::bidi::resolve(&flow.text, None);
    let runs = itemize(&flow, &styles, &levels, &mut ScalarFaces)
        .unwrap()
        .runs;
    assert_eq!(runs.len(), 2);
    assert_eq!(
        (&runs[0].bytes, runs[0].style, runs[0].font),
        (&(0..3), 0, FontId(1))
    );
    assert_eq!(
        (&runs[1].bytes, runs[1].style, runs[1].font),
        (&(3..5), 1, FontId(3))
    );
}
