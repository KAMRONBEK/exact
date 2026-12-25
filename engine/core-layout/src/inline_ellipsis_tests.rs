use super::*;

const ONE_LINE: [(StylePropId, StyleValue); 3] = [
    (StylePropId::WHITE_SPACE, StyleValue::Keyword(2)),
    (StylePropId::OVERFLOW_X, StyleValue::Keyword(1)),
    (StylePropId::TEXT_OVERFLOW, StyleValue::Keyword(1)),
];

#[test]
fn tier2_ellipsis_fits_the_resolved_content_box() {
    use exact_core::style_ir::{Direction, StylePropId as P, StyleValue as V};

    let (mut session, root) = label_session();
    // Each glyph, including the ellipsis, advances 16 points.
    let mut check = |text: &str, extra: &[(P, V)], expected: &str, x| {
        let rules = ONE_LINE.into_iter().chain(extra.iter().copied());
        let slot = label(&mut session, root, text, rules);
        let wire = session.glyph_lines(slot).unwrap();
        let doc = exact_scene::exgl::decode_base64(&wire).unwrap();
        assert_eq!(doc.source_text, text);
        assert_eq!(doc.lines.len(), 1);
        let line = &doc.lines[0];
        let glyphs = line.runs.iter().flat_map(|r| &r.glyphs);
        let shown: String = glyphs
            .clone()
            .map(|g| char::from_u32(g.gid.into()).unwrap())
            .collect();
        assert_eq!(shown, expected, "{extra:?}");
        assert_eq!(line.origin_x, x);
        assert_eq!(line.used, expected.chars().count() as f32 * 16.);
        for (i, (g, c)) in glyphs.zip(expected.chars()).enumerate() {
            assert_eq!(g.x, x + i as f32 * 16.);
            // Selection reads these ranges: the marker selects nothing.
            let source = &text[g.source_start as usize..g.source_end as usize];
            assert_eq!(source.chars().next(), Some(c).filter(|c| *c != '…'));
        }
    };
    let long = "abcdefghijklmnop";
    let left = |n| (P::PAD_LEFT, V::Length(n * 64));
    let right = |n| (P::PAD_RIGHT, V::Length(n * 64));
    let width = |n| (P::WIDTH, V::Length(n * 64));
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    let hebrew = "אבגדהוזחטיכלמנסעפצקרשת";
    check(long, &[], "abcdefghi…", 0.);
    check("Coats", &[], "Coats", 0.);
    check("W", &[width(8)], "…", 0.);
    check("W", &[width(0)], "W", 0.);
    // Chromium cuts a line at the end edge of its paragraph, whatever the direction of the text.
    check(hebrew, &[rtl], "…טחזוהדגבא", 5.);
    check(hebrew, &[rtl, width(135)], "…זוהדגבא", 7.);
    check(hebrew, &[rtl, width(40)], "…א", 8.);
    check(hebrew, &[rtl, width(40), right(8)], "…א", 0.);
    let align_left = (P::TEXT_ALIGN, V::Keyword(1));
    check(hebrew, &[rtl, align_left], "…טחזוהדגבא", 5.);
    check("אבגד abc הוזחטיכ", &[rtl], "… abc דגבא", 5.);
    check("אבג abcdefghijkl", &[rtl], "…hijkl גבא", 5.);
    check(long, &[rtl], "…hijklmnop", 5.);
    check(hebrew, &[], "תשרקצפעסנ…", 0.);
    // A box too narrow for a letter and the marker keeps the first letter at its start edge.
    check(hebrew, &[rtl, width(8)], "…א", -24.);
    check(hebrew, &[rtl, width(38), left(30)], "…א", 6.);
    let clamp = [
        rtl,
        width(200),
        (P::WHITE_SPACE, V::Keyword(0)),
        (P::LINE_CLAMP, V::Integer(1)),
    ];
    check("אבגד הוזח טיכלמנסעפצ", &clamp, "…חזוה דגבא", 40.);
    check("Coats", &[right(30)], "Coats", 0.);
    check("W", &[width(10), right(30)], "W", 0.);
    check("W", &[width(38), right(30)], "W…", 0.);
    check(long, &[right(165)], long, 0.);
    check(long, &[right(150)], "a…", 0.);
    check("abcdefgh", &[right(37)], "abcdefgh", 0.);
    check("abcdefghi", &[right(30)], "abcdefg…", 0.);
    check(long, &[left(30)], "abcdefg…", 30.);
    check(long, &[left(10), right(20)], "abcdefg…", 10.);
    for align in [2, 6] {
        check(
            long,
            &[right(30), (P::TEXT_ALIGN, V::Keyword(align))],
            "abcdefg…",
            0.,
        );
    }
    let border = [
        right(20),
        (P::BORDER_STYLE_RIGHT, V::Keyword(2)),
        (P::BORDER_WIDTH_RIGHT, V::Factor(2f32.to_bits())),
    ];
    check(long, &border, "abcdefg…", 0.);
    check(hebrew, &[left(10), right(20), rtl], "…זוהדגבא", 17.);
}

#[test]
fn an_ellipsis_ends_within_the_box_after_spaced_and_larger_glyphs() {
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    struct Square(DeterministicShaper);
    impl Shaper for Square {
        fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
            let em = req.font.size();
            DeterministicShaper { em }.shape(req)
        }
        fn metrics(&mut self, font: FontId) -> FontMetrics {
            self.0.metrics(font)
        }
        fn fallback(
            &mut self,
            text: &str,
            style: &FontStyle,
            lang: Lang,
        ) -> Vec<(core::ops::Range<usize>, FontId)> {
            self.0.fallback(text, style, lang)
        }
        fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
            None
        }
        fn capabilities(&self) -> ShaperCapabilities {
            self.0.capabilities()
        }
    }

    // The pinned browser fits these glyphs and a 16 px marker into 100 px of a
    // 16 px square face, whether or not the box has padding.
    for padding in [0, 10] {
        let mut session = label_session_with(Square(Default::default()));
        let mut add = |text, rules: &[(P, V)]| {
            let own = [
                (P::WHITE_SPACE, V::Keyword(2)),
                (P::OVERFLOW_X, V::Keyword(1)),
                (P::TEXT_OVERFLOW, V::Keyword(1)),
                (P::WIDTH, V::Length((100 + padding) * 64)),
                (P::PAD_RIGHT, V::Length(padding * 64)),
            ];
            let rules = own.iter().chain(rules).copied();
            label(&mut session.0, session.1, text, rules)
        };
        let spacing = |n: f32| (P::LETTER_SPACING, V::Factor(n.to_bits()));
        let tight = add("aaaaaaaaaaaaaaaa", &[spacing(-4.)]);
        let loose = add("aaaaaaaaaaaaaaaa", &[spacing(4.)]);
        let larger = add("aa bbbbb", &[]);
        let run = |text: &str, size| OwnedTextRun {
            text: text.into(),
            size,
            weight: 400,
            whitespace: 2,
            ..Default::default()
        };
        let runs = [run("aa ", 16.), run("bbbbb", 32.)];
        session
            .0
            .turn(|t| t.set_text_runs(larger, Some(Box::new(runs))))
            .unwrap();
        for (slot, kept, start) in [(tight, 7, 84.), (loose, 4, 80.), (larger, 4, 80.)] {
            let wire = session.0.glyph_lines(slot).unwrap();
            let doc = exact_scene::exgl::decode_base64(&wire).unwrap();
            let line = &doc.lines[0];
            let count: usize = line.runs.iter().map(|r| r.glyphs.len()).sum();
            let last = line.runs.last().unwrap();
            let marker = last.glyphs.last().unwrap();
            assert_eq!(
                (count - 1, marker.gid, marker.x, line.used),
                (kept, '…' as u16, start, start + 16.),
                "{padding} {}",
                doc.source_text
            );
            assert_eq!(f32::from_bits(last.size_bits), 16.);
        }
    }
}

#[test]
fn rtl_ellipsis_touches_letter_spaced_text() {
    use exact_core::style_ir::{Direction, StylePropId as P, StyleValue as V};

    let (mut session, root) = label_session();
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    let spacing = (P::LETTER_SPACING, V::Factor(4f32.to_bits()));
    let rules = ONE_LINE.into_iter().chain([rtl, spacing]);
    let slot = label(&mut session, root, "אבגדהוזחטיכלמנסעפצקרשת", rules);
    let wire = session.glyph_lines(slot).unwrap();
    let doc = exact_scene::exgl::decode_base64(&wire).unwrap();
    let glyphs = doc.lines[0].runs.iter().flat_map(|r| &r.glyphs);
    let xs: Vec<_> = glyphs.map(|g| g.x).collect();
    // The box is 165 points wide. Each letter takes 16 points and 4 of spacing, the marker 16.
    assert_eq!(xs, [9., 25., 45., 65., 85., 105., 125., 145.]);
}
