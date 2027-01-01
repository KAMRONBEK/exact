use super::*;
use exact_core::{
    layout_seam::driver::RunFragment,
    style_ir::{Direction, Display as CoreDisplay},
};

/// Every character is as wide as its font size, but an accent has no width. Says whether its glyphs
/// show every text.
pub(super) struct Square(pub(super) bool);

impl Shaper for Square {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        let em = req.font.size();
        let mut run = DeterministicShaper { em }.shape(req);
        let glyphs = run.glyphs.iter().cloned().map(|mut glyph| {
            if glyph.id == u32::from('\u{301}') {
                glyph.advance = 0.;
            }
            glyph
        });
        run.glyphs = glyphs.collect();
        run
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        DeterministicShaper { em: font.size() }.metrics(font)
    }
    fn primary(&mut self, style: &FontStyle) -> FontId {
        style.font.at_size(style.size)
    }
    fn fallback(&mut self, text: &str, style: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        vec![(0..text.len(), self.primary(style))]
    }
    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }
    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
    fn shows_every_text(&self) -> bool {
        self.0
    }
}

/// A baseline is rounded down to 1/64 and an ascent up. AppKit has whole pixels.
const TOP: f32 = if cfg!(exact_host_appkit) {
    0.
} else {
    -1. / 64.
};

/// Its left, right and top and whether it has the start and the end of the run.
fn edges(f: &RunFragment) -> (f32, f32, f32, bool, bool) {
    (f.x, f.x + f.width, f.y, f.start, f.end)
}

#[test]
fn runs_stand_on_each_line_in_the_height_of_their_own_font() {
    let (mut session, root) = label_session_with(Square(false));
    let text = label(&mut session, root, "", []);
    label(&mut session, text, "one ", []);
    let element = label(&mut session, text, "", []);
    label(&mut session, element, "two ", []);
    let large = (StylePropId::FONT_SIZE, StyleValue::Length(32 * 64));
    let strong = label(&mut session, element, "abc", [large]);
    label(&mut session, element, " xy", []);
    label(&mut session, text, " z", []);

    let none = session.run_fragments(text, &|_| false).unwrap();
    assert_eq!(none, []);
    let picks = |id| id == element || id == strong;
    let placed = session.run_fragments(text, &picks).unwrap();
    assert_eq!(placed[0].0, element);
    assert_eq!(placed[1].0, strong);
    // The strong text's ascent is 25.6, that of the others is 12.8. Both are rounded up to 1/64.
    // A line's height is rounded up too, so the second line starts at 16 + 1/64.
    // AppKit rounds to whole pixels: ascents of 26 and 13 in a line that starts at 16.
    let [height, large, apart, below] = match cfg!(exact_host_appkit) {
        true => [16., 32., 13., 0.],
        false => [1025. / 64., 2049. / 64., 819. / 64., 1. / 64.],
    };
    let top = 16. + below + TOP;
    let [first, second] = &placed[0].1[..] else {
        panic!("{placed:?}")
    };
    assert_eq!(edges(first), (64., 112., TOP, true, false));
    assert_eq!(edges(second), (0., 144., top + apart, false, true));
    assert_eq!([first.height, second.height], [height; 2]);
    let [only] = &placed[1].1[..] else {
        panic!("{placed:?}")
    };
    assert_eq!(edges(only), (0., 96., top, true, true));
    assert_eq!(only.height, large);
    let alone = session.run_fragments(text, &|id| id == strong).unwrap();
    assert_eq!(alone, placed[1..]);
}

/// Its texts read from left to right all the same, at the right of its box.
#[test]
fn a_run_from_right_to_left_starts_at_its_right() {
    let (mut session, root) = label_session_with(Square(false));
    let rtl = (
        StylePropId::DIRECTION,
        StyleValue::Direction(Direction::Rtl),
    );
    let text = label(&mut session, root, "", [rtl]);
    label(&mut session, text, "\u{5d0} ", []);
    let run = label(
        &mut session,
        text,
        "\u{5d1}\u{5d2} ef \u{5d3}\u{5d4}\u{5d5}",
        [],
    );
    let placed = session.run_fragments(text, &|id| id == run).unwrap();
    let parts: Vec<_> = placed[0].1.iter().map(edges).collect();
    let next = parts[1].2;
    assert_eq!(
        parts,
        [
            (53., 133., TOP, true, false),
            (117., 165., next, false, true)
        ]
    );
}

#[test]
fn a_run_in_two_directions_has_two_parts_on_its_line() {
    let (mut session, root) = label_session_with(Square(false));
    let text = label(&mut session, root, "", []);
    label(&mut session, text, "\u{5d0}\u{5d1}", []);
    let run = label(&mut session, text, "\u{5d2}\u{5d3} ef", []);
    let placed = session.run_fragments(text, &|id| id == run).unwrap();
    assert_eq!(placed.len(), 1);
    let parts: Vec<_> = placed[0].1.iter().map(edges).collect();
    assert_eq!(
        parts,
        [(0., 32., TOP, true, false), (64., 112., TOP, false, true)]
    );
}

/// The texts of a hidden element are not among those of the paragraph, so the numbers of the
/// texts after it are lower.
#[test]
fn a_hidden_element_has_no_part_and_moves_no_other() {
    let (mut session, root) = label_session_with(Square(false));
    let text = label(&mut session, root, "", []);
    let hidden = label(&mut session, text, "", []);
    label(&mut session, hidden, "ab", []);
    label(&mut session, hidden, "cd", []);
    let run = label(&mut session, text, "xyz", []);
    let mut parts = |display| {
        let value = StyleOperand::Value(StyleValue::Display(display));
        session
            .turn(|t| t.set_style_value(hidden, StylePropId::DISPLAY, Some(value)))
            .unwrap();
        let picks = |id| id == hidden || id == run;
        let placed = session.run_fragments(text, &picks).unwrap();
        let spans = placed
            .iter()
            .map(|(id, parts)| (*id, parts[0].x, parts[0].width));
        spans.collect::<Vec<_>>()
    };
    let shown = [(hidden, 0., 64.), (run, 64., 48.)];
    assert_eq!(parts(CoreDisplay::Block), shown);
    assert_eq!(parts(CoreDisplay::None), [(run, 0., 48.)]);
    assert_eq!(parts(CoreDisplay::Block), shown);
}

/// A negative line height is the platform's room between lines, which leaves the paragraph to the
/// host in an app where Exact breaks the others.
#[test]
fn a_paragraph_that_the_host_measures_has_no_parts() {
    let mut session = exact_core::layout_seam::SessionInputs {
        measure: Some(Rc::new(|_| [80., 20., 15.])),
        ..1.into()
    }
    .session();
    let driver = attach_shaper(driver_all_tier2(), Rc::new(RefCell::new(Square(false)))).unwrap();
    let driver = with_run_fragments(with_typography(driver).unwrap()).unwrap();
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let text = label(&mut session, root, "", []);
    let run = label(&mut session, text, "abc", []);
    for units in [24 * 64, !(4 * 64), 24 * 64] {
        let value = StyleOperand::Value(StyleValue::Length(units));
        session
            .turn(|t| t.set_style_value(text, StylePropId::LINE_HEIGHT, Some(value)))
            .unwrap();
        let placed = session.run_fragments(text, &|id| id == run).unwrap();
        assert_eq!(placed.is_empty(), units < 0);
    }
}

/// The letters are 12.8 above their baseline and 3.2 below it, in lines that are 30 or 16 high.
#[test]
fn runs_follow_lines_that_are_trimmed_or_stand_apart() {
    use exact_core::style_ir::StylePropId as P;
    let tall = (P::LINE_HEIGHT, StyleValue::Length(30 * 64));
    let apart = (P::LINE_HEIGHT, StyleValue::Length(!(4 * 64)));
    let trim = (P::TEXT_BOX_TRIM, StyleValue::Keyword(3));
    let edge = (P::TEXT_BOX_EDGE, StyleValue::Keyword(1));
    for (rules, tops) in [
        (&[tall][..], [7., 37.]),
        (&[tall, trim, edge], [0., 30.]),
        (&[apart], [0., 20.]),
    ] {
        let (mut session, root) = label_session_with(Square(true));
        let text = label(&mut session, root, "", rules.iter().copied());
        label(&mut session, text, "ab ", []);
        let run = label(&mut session, text, "cde fgh ij", []);
        let placed = session.run_fragments(text, &|id| id == run).unwrap();
        let [first, second] = &placed[0].1[..] else {
            panic!("{placed:?}")
        };
        assert_eq!([first.x, first.width], [48., 112.]);
        assert_eq!([second.x, second.width], [0., 32.]);
        for (part, top) in [first, second].into_iter().zip(tops) {
            assert!(
                (part.y - top).abs() < 0.04,
                "{part:?} and not {top}: {rules:?}"
            );
            assert!((part.height - 16.).abs() < 0.04, "{part:?}");
        }
    }
}

/// The box is 165 wide, so the first line ends after "fgh".
#[test]
fn a_run_that_goes_on_after_the_last_line_does_not_end_on_it() {
    use exact_core::style_ir::StylePropId as P;
    let clamp = (P::LINE_CLAMP, StyleValue::Integer(1));
    for (rules, end) in [(&[clamp][..], false), (&[], true)] {
        let (mut session, root) = label_session_with(Square(true));
        let text = label(&mut session, root, "", rules.iter().copied());
        let first = label(&mut session, text, "ab ", []);
        let second = label(&mut session, text, "cde fgh ij", []);
        let placed = session.run_fragments(text, &|_| true).unwrap();
        assert_eq!([placed[0].0, placed[1].0], [first, second]);
        assert_eq!(edges(&placed[0].1[0]), (0., 48., TOP, true, true));
        let parts = &placed[1].1;
        assert_eq!((parts[0].start, parts[0].end), (true, false), "{parts:?}");
        assert_eq!(
            (parts.len(), parts.last().unwrap().end),
            (2 - usize::from(!end), end)
        );
    }
}

/// The words after an ellipsis in the middle of a line stand elsewhere than on the line itself.
#[test]
fn a_line_that_is_cut_in_its_middle_has_no_parts() {
    use exact_core::style_ir::StylePropId as P;
    let [nowrap, clip, _] = super::ellipsis::ONE_LINE;
    let middle = (P::TEXT_OVERFLOW, StyleValue::Keyword(2));
    for (words, every, parts) in [
        ("abcdefghijkl", true, 0),
        ("abc", true, 1),
        ("abc", false, 0),
    ] {
        let (mut session, root) = label_session_with(Square(every));
        let text = label(&mut session, root, "", [nowrap, clip, middle]);
        label(&mut session, text, words, []);
        let placed = session.run_fragments(text, &|_| true).unwrap();
        assert_eq!(placed.len(), parts, "{words} {every}");
    }
}

/// Two runs of 64 and 96.
fn wednesdays(rules: &[(StylePropId, StyleValue)]) -> [(f32, f32); 2] {
    two_runs(["Wedn", "esdays"], rules)
}

fn two_runs(words: [&str; 2], rules: &[(StylePropId, StyleValue)]) -> [(f32, f32); 2] {
    let (mut session, root) = label_session_with(Square(true));
    let text = label(&mut session, root, "", rules.iter().copied());
    label(&mut session, text, words[0], []);
    label(&mut session, text, words[1], []);
    let placed = session.run_fragments(text, &|_| true).unwrap();
    let [first, second] = &placed[..] else {
        panic!("{placed:?} {rules:?}")
    };
    [first, second].map(|(_, parts)| {
        assert_eq!(parts.len(), 1, "{rules:?}");
        (parts[0].x, parts[0].x + parts[0].width)
    })
}

#[test]
fn runs_follow_letters_that_are_moved_closer_together() {
    use exact_core::style_ir::StylePropId as P;
    let [nowrap, clip, ellipsis] = super::ellipsis::ONE_LINE;
    let middle = (P::TEXT_OVERFLOW, StyleValue::Keyword(2));
    let closer = (P::ALLOWS_TIGHTENING, StyleValue::Keyword(2));
    let width = (P::WIDTH, StyleValue::Length(153 * 64));
    let rtl = (P::DIRECTION, StyleValue::Direction(Direction::Rtl));
    for cut in [ellipsis, middle] {
        for rules in [&[][..], &[rtl]] {
            let rules = [&[nowrap, clip, cut, closer, width][..], rules].concat();
            let [first, second] = wednesdays(&rules);
            // The fifth letter is four of the nine gaps along, which share the 7 that are too much.
            let between = 64. - 7. * 4. / 9.;
            let wanted = [(first.0, 0.), (first.1, between), (second.0, between)];
            for (is, wanted) in wanted.into_iter().chain([(second.1, 153.)]) {
                assert!((is - wanted).abs() < 0.02, "{is} not {wanted}: {rules:?}");
            }
        }
    }
}

#[test]
fn runs_follow_the_lines_of_a_text_that_is_a_flex_container() {
    use exact_core::style_ir::StylePropId as P;
    let flex = (P::DISPLAY, StyleValue::Display(CoreDisplay::Flex));
    let width = (P::WIDTH, StyleValue::Length(200 * 64));
    let justify = (P::JUSTIFY, StyleValue::Keyword(3));
    let align = (P::TEXT_ALIGN, StyleValue::Keyword(2));
    assert_eq!(wednesdays(&[width, align]), [(20., 84.), (84., 180.)]);
    assert_eq!(
        wednesdays(&[width, flex, justify]),
        [(20., 84.), (84., 180.)]
    );
    assert_eq!(wednesdays(&[width, flex, align]), [(0., 64.), (64., 160.)]);
}

/// Every letter is 16 wide.
#[test]
fn a_run_holds_its_padding_and_what_stands_beside_those_in_it() {
    use exact_core::style_ir::StylePropId as P;
    let px = |points: i32| StyleValue::Length(points * 64);
    let one = StyleValue::Factor(1f32.to_bits());
    let border = |side, style| [(side, one), (style, StyleValue::Keyword(2))];
    let left = border(P::BORDER_WIDTH_LEFT, P::BORDER_STYLE_LEFT);
    let right = border(P::BORDER_WIDTH_RIGHT, P::BORDER_STYLE_RIGHT);
    let rtl = [(P::DIRECTION, StyleValue::Direction(Direction::Rtl))];
    let (mut session, root) = label_session_with(Square(true));
    let mut parts =
        |rules: &[_], build: &dyn Fn(&mut exact_core::CoreSession, SlotId) -> Vec<SlotId>| {
            let text = label(&mut session, root, "", rules.iter().copied());
            let picked = build(&mut session, text);
            let placed = session
                .run_fragments(text, &|id| picked.contains(&id))
                .unwrap();
            let parts = placed.into_iter().map(|(id, parts)| {
                let parts = parts.iter().map(|f| (f.x, f.x + f.width, f.start, f.end));
                (
                    picked.iter().position(|p| *p == id).unwrap(),
                    parts.collect::<Vec<_>>(),
                )
            });
            parts.collect::<Vec<_>>()
        };
    let pads = [(P::PAD_LEFT, px(8)), (P::PAD_RIGHT, px(4))];
    let edges = [&pads[..], &left, &right].concat();

    // The border is around it, and the next word after that.
    let one = parts(&[], &|s, text| {
        label(s, text, "a", []);
        let run = label(s, text, "bc", edges.iter().copied());
        vec![run, label(s, text, "d", [])]
    });
    let wanted = [
        (0, vec![(17., 61., true, true)]),
        (1, vec![(62., 78., true, true)]),
    ];
    assert_eq!(one, wanted);

    // Each end is on one line alone.
    let two = parts(&[], &|s, text| vec![label(s, text, "ab cde fgh", pads)]);
    assert_eq!(
        two,
        [(0, vec![(0., 104., true, false), (0., 52., false, true)])]
    );

    // An element that nobody picks is in the one around it, and one around it is not in the element.
    let nested = parts(&[], &|s, text| {
        let far = label(s, text, "", pads);
        let outer = label(s, far, "", edges.iter().copied());
        label(s, outer, "a", edges.iter().copied());
        let inner = label(s, outer, "b", edges.iter().copied());
        vec![outer, inner]
    });
    let wanted = [
        (0, vec![(9., 81., true, true)]),
        (1, vec![(48., 76., true, true)]),
    ];
    assert_eq!(nested, wanted);

    // An image is a run without a part of its own.
    let image = parts(&[], &|s, text| {
        let run = label(s, text, "", pads);
        let site = text_site([]);
        let made = s.turn(|t| {
            let id = t.layout_node("", Some(run), LayoutKind::Image, Default::default(), site)?;
            t.set_style_value(id, P::WIDTH, Some(StyleOperand::Value(px(12))))?;
            Ok(id)
        });
        label(s, run, "a", []);
        vec![run, made.unwrap()]
    });
    assert_eq!(image, [(0, vec![(0., 40., true, true)])]);

    // A run that an ellipsis cuts ends at the edge of the box, and one after it is not shown.
    let cut = parts(&super::ellipsis::ONE_LINE, &|s, text| {
        let run = label(s, text, "abcdefghijk", edges.iter().copied());
        vec![run, label(s, text, "l", pads)]
    });
    assert_eq!(cut, [(0, vec![(1., 165., true, false)])]);

    let mirrored = parts(&rtl, &|s, text| {
        let run = label(s, text, "\u{5d0}\u{5d1}", edges.iter().copied());
        vec![run, label(s, text, "\u{5d2}", [])]
    });
    let wanted = [
        (0, vec![(120., 164., true, true)]),
        (1, vec![(103., 119., true, true)]),
    ];
    assert_eq!(mirrored, wanted);
}

/// A last line of 96 stands at the right of 120. The ellipsis takes 16, so the line begins 8 after
/// the padding of 8.
#[test]
fn runs_follow_letters_that_make_room_for_an_ellipsis() {
    use exact_core::style_ir::StylePropId as P;
    let width = (P::WIDTH, StyleValue::Length(136 * 64));
    let sides = [P::PAD_LEFT, P::PAD_RIGHT].map(|side| (side, StyleValue::Length(8 * 64)));
    let right = (P::TEXT_ALIGN, StyleValue::Keyword(3));
    let border = (P::BOX_SIZING, StyleValue::Keyword(1));
    for (lines, words, wanted) in [
        (1, ["Wedn", "es days"], [(16., 80.), (80., 112.)]),
        (2, ["Wedn es ", "days x more"], [(16., 128.), (16., 112.)]),
    ] {
        let clamp = (P::LINE_CLAMP, StyleValue::Integer(lines));
        let rules = [clamp, width, sides[0], sides[1], right, border];
        assert_eq!(two_runs(words, &rules), wanted, "{lines}");
    }
}

#[test]
#[cfg_attr(debug_assertions, should_panic(expected = "with_run_fragments"))]
fn a_host_that_reads_the_parts_without_asking_for_them_stops() {
    let mut session = exact_core::CoreSession::new(1);
    let driver = attach_shaper(driver_all_tier2(), Rc::new(RefCell::new(Square(false)))).unwrap();
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let text = label(&mut session, root, "", []);
    let run = label(&mut session, text, "abc", []);
    let placed = session.run_fragments(text, &|id| id == run);
    assert_eq!(placed, Err(exact_core::CoreFault::InvalidPhase));
}
