//! A shaper whose glyphs show every text leaves none to the host's paragraph.
use super::{ellipsis::ONE_LINE, *};
use exact_core::style_ir::{Direction, Language, StyleOperand, StylePropId as P, StyleValue as V};
use exact_scene::exgl::ExglDocument;

/// Each glyph is as wide as its font is large, until `LETTERS` changes.
struct Every;

std::thread_local! {
    /// The advance and the height of a letter, in parts of its font's size.
    static LETTERS: core::cell::Cell<[f32; 2]> = const { core::cell::Cell::new([1.; 2]) };
}

fn of(font: FontId) -> DeterministicShaper {
    letters(font, 0)
}

fn letters(font: FontId, side: usize) -> DeterministicShaper {
    DeterministicShaper {
        em: font.size() * LETTERS.get()[side],
    }
}

impl Shaper for Every {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        of(req.font).shape(req)
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        letters(font, 1).metrics(font)
    }
    fn fallback(
        &mut self,
        text: &str,
        style: &FontStyle,
        lang: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        of(style.font).fallback(text, style, lang)
    }
    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }
    fn capabilities(&self) -> ShaperCapabilities {
        of(FontId(0)).capabilities()
    }
    fn shows_every_text(&self) -> bool {
        true
    }
}

fn shown(text: &str, rules: &[(P, V)]) -> ExglDocument {
    let (mut session, root) = label_session_with(Every);
    let slot = label(&mut session, root, text, rules.iter().copied());
    lines(&session, slot)
}

fn lines(session: &exact_core::CoreSession, slot: SlotId) -> ExglDocument {
    let wire = session.glyph_lines(slot).expect("lines of glyphs");
    exact_scene::exgl::decode_base64(&wire).unwrap()
}

#[test]
fn lines_with_room_between_them_keep_their_height() {
    let text = "One two three four five";
    let plain = shown(text, &[]);
    let open = shown(text, &[(P::LINE_HEIGHT, V::Length(!(4 * 64)))]);
    assert_eq!((plain.lines.len(), open.lines.len()), (3, 3));
    for (at, (open, plain)) in open.lines.iter().zip(&plain.lines).enumerate() {
        assert_eq!(open.origin_y, plain.origin_y + at as f32 * 4.);
        assert_eq!((open.height, open.baseline), (plain.height, plain.baseline));
    }
}

#[test]
fn a_text_has_room_only_between_the_lines_that_it_shows() {
    let height = |text: &str, rules: &[(P, V)]| {
        let (mut session, root) = label_session_with(Every);
        let slot = label(&mut session, root, text, rules.iter().copied());
        session.layout_output(slot).unwrap().rect.height
    };
    let room = (P::LINE_HEIGHT, V::Length(!(4 * 64)));
    let clamp = (P::LINE_CLAMP, V::Integer(2));
    let balance = (P::TEXT_WRAP_STYLE, V::Keyword(1));
    let line = height("One", &[]);
    let three = "One two three four five";
    assert_eq!(height("One", &[room]), line);
    assert_eq!(height(three, &[room]), 3 * line + 2 * 4 * 64);
    assert_eq!(height(three, &[room, balance]), 3 * line + 2 * 4 * 64);
    assert_eq!(height(three, &[room, clamp]), 2 * line + 4 * 64);
}

#[test]
fn an_edited_text_with_room_has_the_lines_of_a_new_one() {
    let room = [(P::LINE_HEIGHT, V::Length(!(4 * 64)))];
    let (mut session, root) = label_session_with(Every);
    let slot = label(
        &mut session,
        root,
        "One two three four five six seven",
        room,
    );
    assert_eq!(lines(&session, slot).lines.len(), 4);
    for text in [
        "On two three four five six seven",
        "One and two three four five six seven",
        "Three four five six seven",
    ] {
        session.turn(|t| t.set_text(slot, text)).unwrap();
        assert_eq!(lines(&session, slot), shown(text, &room), "{text}");
    }
}

#[test]
fn a_line_is_cut_in_its_middle() {
    let check = |text: &str, extra: &[(P, V)], expected: &str| {
        let middle = (P::TEXT_OVERFLOW, V::Keyword(2));
        let rules = [&ONE_LINE[..2], &[middle], extra].concat();
        let document = shown(text, &rules);
        let line = &document.lines[0];
        let glyphs: Vec<_> = line.runs.iter().flat_map(|run| &run.glyphs).collect();
        let letters = glyphs
            .iter()
            .map(|it| char::from_u32(it.gid.into()).unwrap());
        assert_eq!(letters.collect::<String>(), expected);
        assert_eq!(document.source_text, text);
        assert_eq!(line.used, glyphs.len() as f32 * 16.);
        for (at, (glyph, letter)) in glyphs.iter().zip(expected.chars()).enumerate() {
            assert_eq!(glyph.x, line.origin_x + at as f32 * 16.);
            let source = &text[glyph.source_start as usize..glyph.source_end as usize];
            assert_eq!(source.chars().next(), Some(letter).filter(|it| *it != '…'));
        }
        line.origin_x
    };
    let width = |points| (P::WIDTH, V::Length(points * 64));
    let long = "abcdefghijklmnop";
    assert_eq!(check(long, &[], "abcd…lmnop"), 0.);
    assert_eq!(check("Coats", &[], "Coats"), 0.);
    assert_eq!(check(long, &[width(20)], "…"), 0.);
    assert_eq!(check(long, &[width(40)], "…p"), 0.);
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    assert_eq!(check("אבגדהוזחטיכלמנסע", &[rtl], "עסנמ…הדגבא"), 5.);
}

#[test]
fn the_words_of_a_text_that_is_a_row_stand_as_its_item() {
    use exact_core::style_ir::{Align, Display, FlexDirection};
    let height = (P::MIN_HEIGHT, V::Length(44 * 64));
    let place = |rules: &[(P, V)]| {
        let document = shown("Item", rules);
        let [line] = &document.lines[..] else {
            panic!("{document:?}")
        };
        [line.origin_x, line.origin_y]
    };
    let flex = (P::DISPLAY, V::Display(Display::Flex));
    let middle = (P::ALIGN, V::Align(Align::Center));
    let line = shown("Item", &[]).lines[0].height;
    assert_eq!(place(&[flex, height]), [0., 0.]);
    // In the layout's units, which are 1/64 of a point.
    let half = ((44. - line) * 32.).floor() / 64.;
    assert_eq!(place(&[flex, height, middle]), [0., half]);
    let justified = |code| (P::JUSTIFY, V::Keyword(code));
    assert_eq!(place(&[flex, justified(3)]), [(165. - 64.) / 2., 0.]);
    assert_eq!(place(&[flex, justified(5)]), [165. - 64., 0.]);
    let column = (P::FLEX_DIRECTION, V::FlexDirection(FlexDirection::Column));
    let stands = place(&[flex, column, height, middle, justified(3)]);
    assert_eq!(stands, [(165. - 64.) / 2., half]);
}

/// The places are those of Chromium, for one line of 64 pixels, for a text that wraps, and for lines of 96
/// and 48 pixels with a break between them.
#[test]
fn the_lines_of_a_text_that_is_a_row_stay_together() {
    use exact_core::style_ir::{Align, Display, FlexDirection};
    let place = |rules: &[(P, V)]| {
        ["aaaa", "aaaa aaaa aaaa", "aaaaaa\naaa"].map(|text| {
            let kept = [(P::WHITE_SPACE, V::Keyword(3))];
            let lines = shown(text, &[&kept, rules].concat()).lines;
            let glyphs = lines.iter().map(|line| line.runs[0].glyphs[0].x);
            assert!(glyphs.eq(lines.iter().map(|line| line.origin_x)));
            let places = lines.iter().map(|line| line.origin_x);
            places.collect::<Vec<_>>()
        })
    };
    let flex = (P::DISPLAY, V::Display(Display::Flex));
    let grid = (P::DISPLAY, V::Display(Display::Grid));
    let justified = |code| (P::JUSTIFY, V::Keyword(code));
    let aligned = |code| (P::TEXT_ALIGN, V::Keyword(code));
    let column = (P::FLEX_DIRECTION, V::FlexDirection(FlexDirection::Column));
    let reverse = (
        P::FLEX_DIRECTION,
        V::FlexDirection(FlexDirection::RowReverse),
    );
    let across = |align| (P::ALIGN, V::Align(align));
    let start = [vec![0.], vec![0.; 2], vec![0.; 2]];
    let centre = [vec![50.5], vec![0.; 2], vec![34.5; 2]];
    let end = [vec![101.], vec![0.; 2], vec![69.; 2]];
    assert_eq!(place(&[flex]), start);
    assert_eq!(place(&[flex, justified(3)]), centre);
    assert_eq!(place(&[flex, justified(5)]), end);
    assert_eq!(place(&[flex, reverse]), end);
    assert_eq!(place(&[flex, column]), start);
    assert_eq!(place(&[flex, column, across(Align::Center)]), centre);
    assert_eq!(place(&[flex, column, across(Align::FlexEnd)]), end);
    assert_eq!(place(&[grid, justified(3)]), centre);
    assert_eq!(place(&[grid, (P::JUSTIFY_ITEMS, V::Keyword(4))]), centre);
    // Inside the item, `text-align` places each line.
    let inside = |rules: &[(P, V)], one, two| {
        let [first, wrapped, broken] = place(rules);
        assert_eq!((first, broken), (vec![one], vec![two, two + 24.]));
        assert_eq!(wrapped, [10.5, 50.5]);
    };
    inside(&[flex, aligned(2)], 0., 0.);
    inside(&[flex, aligned(2), justified(3)], 50.5, 34.5);
    inside(&[flex, aligned(2), column], 50.5, 34.5);
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    let from_right = [vec![101.], vec![21., 101.], vec![69., 117.]];
    assert_eq!(place(&[flex, rtl]), from_right);
    assert_eq!(
        place(&[flex, rtl, justified(5)]),
        [vec![0.], vec![21., 101.], vec![0., 48.]]
    );
}

/// A German word is divided after each third letter, and no other.
const THIRDS: LabelBreaks = LabelBreaks {
    value: 2,
    divide: Some(|word, language| match language {
        "de" => (3..word.len()).step_by(3).collect(),
        _ => vec![],
    }),
};

fn german(tag: &[u8; 2]) -> (P, V) {
    let mut bytes = [0; 11];
    bytes[..2].copy_from_slice(tag);
    (P::LANGUAGE, V::Language(Language::new(bytes)))
}

/// What each line shows of a text, with a hyphen for each letter that the text does not have.
fn divided(document: &ExglDocument) -> Vec<String> {
    let text = &document.source_text;
    let mut next = 0;
    let mut lines = vec![];
    for line in &document.lines {
        let mut shown = String::new();
        for glyph in line.runs.iter().flat_map(|run| &run.glyphs) {
            let [start, end] = [glyph.source_start, glyph.source_end].map(|at| at as usize);
            assert!(start >= next, "{document:?}");
            match &text[start..end] {
                "" => shown.push('-'),
                own => shown.push_str(own),
            }
            next = end;
        }
        lines.push(shown.trim_end().to_owned());
    }
    lines
}

#[test]
fn the_hyphens_of_a_divided_text_are_no_part_of_it() {
    let shaper = Rc::new(RefCell::new(Every));
    let driver = attach_shaper_with_label_breaks(driver_all_tier2(), shaper, Some(THIRDS));
    let driver = crate::with_text_fit(driver.unwrap()).unwrap();
    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let auto = (P::HYPHENS, V::Keyword(2));
    let mut check = |rules: &[(P, V)], text: &str, expected: &[&str]| {
        let slot = label(&mut session, root, text, rules.iter().copied());
        let document = lines(&session, slot);
        assert_eq!(document.source_text, text);
        assert_eq!(divided(&document), expected);
        (slot, session.layout_output(slot).unwrap().rect)
    };
    let text = "Ein Donaudampfer kam";
    let (slot, _) = check(
        &[auto, german(b"de")],
        text,
        &["Ein Don-", "audampfer", "kam"],
    );
    check(&[german(b"de")], text, &["Ein", "Donaudampfer", "kam"]);

    let nowrap = (P::WHITE_SPACE, V::Keyword(2));
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    let clamp = |lines| (P::LINE_CLAMP, V::Integer(lines));
    let shrinks = [auto, german(b"de"), fit, clamp(2)];
    // 12 points large, 13 letters fit.
    check(&shrinks, text, &["Ein Donaud-", "ampfer kam"]);
    check(
        &[auto, german(b"de"), nowrap],
        "Donaudampfer",
        &["Donaudampfer"],
    );
    // The ellipsis, which is no letter of the text either, follows without a hyphen.
    let one = [
        auto,
        german(b"de"),
        clamp(1),
        (P::WIDTH, V::Length(180 * 64)),
    ];
    check(&one, text, &["Ein Donaud-"]);

    // An edit, another language and runs give what a new text would have.
    let shown = |session: &exact_core::CoreSession| divided(&lines(session, slot));
    session
        .turn(|t| t.set_text(slot, "Der Donaudampfer kam"))
        .unwrap();
    assert_eq!(shown(&session), ["Der Don-", "audampfer", "kam"]);
    session
        .turn(|t| {
            t.set_style_value(
                slot,
                P::LANGUAGE,
                Some(StyleOperand::Value(german(b"en").1)),
            )
        })
        .unwrap();
    assert_eq!(shown(&session), ["Der", "Donaudampfer", "kam"]);
    let mut check = |runs: &[&str], expected: &[&str]| {
        let V::Language(language) = german(b"de").1 else {
            unreachable!()
        };
        let run = |text: &&str| OwnedTextRun {
            text: text.to_string(),
            size: 16.,
            weight: 400,
            language,
            ..OwnedTextRun::default()
        };
        let runs: Vec<_> = runs.iter().map(run).collect();
        session
            .turn(|t| t.set_text_runs(slot, Some(runs.into())))
            .unwrap();
        assert_eq!(lines(&session, slot).source_text, "Der Donaudampfer kam");
        assert_eq!(shown(&session), expected);
    };
    check(
        &["Der ", "Donaudampfer", " kam"],
        &["Der Don-", "audampfer", "kam"],
    );
    check(
        &["Der Donau", "dampfer kam"],
        &["Der", "Donaudampfer", "kam"],
    );
}

#[test]
fn a_line_that_is_a_little_too_wide_has_its_letters_closer_together() {
    let closer = (P::ALLOWS_TIGHTENING, V::Keyword(2));
    let width = |points: i32| (P::WIDTH, V::Length(points * 64));
    let rtl = (P::DIRECTION, V::Direction(Direction::Rtl));
    // 10 letters of 16 points.
    let shown = |rules: &[(P, V)]| {
        let rules = [&ONE_LINE[..], rules].concat();
        let (mut session, root) = label_session_with(Every);
        let slot = label(&mut session, root, "Wednesdays", rules);
        let line = lines(&session, slot).lines.remove(0);
        let glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
        let places: Vec<_> = glyphs.map(|glyph| glyph.x).collect();
        (
            line.used,
            places,
            session.layout_driver().unwrap().cuts_text(slot),
        )
    };
    for rules in [&[closer, width(153)][..], &[closer, width(153), rtl]] {
        let (used, places, cut) = shown(rules);
        assert_eq!((used, places.len(), cut), (153., 10, false));
        for (at, x) in places.into_iter().enumerate() {
            let wanted = at as f32 * (153. - 16.) / 9.;
            assert!((x - wanted).abs() < 0.02, "{x} and not {wanted}: {rules:?}");
        }
    }
    // More than a twentieth too wide, or not asked for.
    for rules in [&[closer, width(150)][..], &[width(153)]] {
        let (_, places, cut) = shown(rules);
        assert!(cut && places.len() < 10, "{places:?}");
    }
}

#[test]
fn a_text_that_shrinks_has_lines_of_glyphs_at_the_size_that_fits() {
    let shaper = Rc::new(RefCell::new(Every));
    let driver = crate::with_text_fit(driver_all_with_inline(shaper)).unwrap();
    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let nowrap = (P::WHITE_SPACE, V::Keyword(2));
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    let padding = (P::PAD_LEFT, V::Length(5 * 64));
    let slot = label(
        &mut session,
        root,
        "Wednesday morning",
        [nowrap, fit, padding],
    );
    let one = |session: &exact_core::CoreSession| {
        let document = lines(session, slot);
        let [line] = &document.lines[..] else {
            panic!("{document:?}")
        };
        let [run] = &line.runs[..] else {
            panic!("{document:?}")
        };
        (
            line.origin_x,
            line.used,
            f32::from_bits(run.size_bits),
            line.height,
        )
    };
    // 17 letters, each as wide as the font is large.
    let (left, used, size, height) = one(&session);
    assert_eq!(left, 5.);
    assert!((159.0..=160.).contains(&used), "{used}");
    assert!((9.4..9.42).contains(&size), "{size}");
    let output = session.layout_output(slot).unwrap();
    assert_eq!(output.rect.height as f32 / 64., height);
    assert_eq!(output.font_size as f32 / 64., size);

    session.turn(|t| t.set_text(slot, "Friday")).unwrap();
    let (_, used, size, _) = one(&session);
    assert_eq!((used, size), (6. * 16., 16.));

    // At its smallest it stays one line, however long that is.
    session
        .turn(|t| t.set_text(slot, "A very long morning in September"))
        .unwrap();
    let (_, used, size, _) = one(&session);
    assert_eq!((used, size), (32. * 8., 8.));

    // Lines that wrap shrink until they fit their number.
    let clamp = (P::LINE_CLAMP, V::Integer(2));
    let slot = label(&mut session, root, "One two three four five", [clamp, fit]);
    let document = lines(&session, slot);
    assert_eq!(document.lines.len(), 2);
    let shown: usize = document
        .lines
        .iter()
        .map(|it| it.runs.iter().map(|run| run.glyphs.len()).sum::<usize>())
        .sum();
    assert_eq!(shown, "One two three four five".len() - 1);

    // A text that shrinks for a part of a turn only keeps its lines.
    let slot = label(&mut session, root, "Monday", []);
    let before = lines(&session, slot);
    let (property, value) = fit;
    session
        .turn(|t| {
            t.set_style_value(slot, property, Some(StyleOperand::Value(value)))?;
            t.set_style_value(slot, property, None)
        })
        .unwrap();
    assert_eq!(lines(&session, slot), before);

    // The box around it can be a popover for a part of the turn.
    let space = Constraints::default();
    let site = text_site([]);
    let around = session
        .turn(|t| t.layout_node("", Some(root), LayoutKind::Container, space, site))
        .unwrap();
    let slot = label(&mut session, around, "Monday", []);
    session
        .turn(|t| {
            t.popover_present(around, true)?;
            t.set_style_value(slot, property, Some(StyleOperand::Value(value)))?;
            t.set_style_value(slot, property, None)?;
            t.popover_present(around, false)
        })
        .unwrap();
    assert_eq!(lines(&session, slot), before);
}

/// A text can lose its trim or the room between its lines in the edit that lets it shrink.
#[test]
fn a_text_with_rare_lines_begins_to_shrink() {
    let shaper = Rc::new(RefCell::new(Every));
    let driver = crate::with_text_fit(driver_all_with_inline(shaper)).unwrap();
    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    let trim = (P::TEXT_BOX_TRIM, V::Keyword(3));
    let room = (P::LINE_HEIGHT, V::Length(!(4 * 64)));
    for style in [vec![trim], vec![room], vec![trim, room]] {
        let slot = label(&mut session, root, "One two three four", style);
        for rules in [vec![fit], vec![trim], vec![fit]] {
            session
                .turn(|t| t.set_layout_style(slot, text_site(rules.clone())))
                .unwrap();
            let new = label(&mut session, root, "One two three four", rules);
            assert_eq!(lines(&session, slot), lines(&session, new));
            let [kept, new] = [slot, new].map(|it| session.layout_output(it).unwrap().rect);
            assert_eq!([kept.width, kept.height], [new.width, new.height]);
        }
    }
}

/// The platform draws a field, so its size stays the platform's.
#[test]
fn text_fit_does_not_measure_a_field_by_the_letters_of_the_page() {
    let shaper = Rc::new(RefCell::new(Every));
    let driver = crate::with_text_fit(driver_all_with_inline(shaper)).unwrap();
    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    for kind in [LayoutKind::Field, LayoutKind::TextArea] {
        let [plain, fitted] = [vec![], vec![fit]].map(|style| {
            let space = Constraints::new(400 * 64, 600 * 64);
            let mounted = session.turn(|t| t.layout_node("", None, kind, space, text_site(style)));
            session.layout_output(mounted.unwrap()).unwrap().rect
        });
        assert_eq!(fitted, plain);
    }
}

/// A late font is wider, and a new text size makes the letters larger or smaller. A text that shrinks
/// or is trimmed has the box and the lines of a new page then, also where a refused turn came between.
#[test]
fn a_text_that_shrinks_or_is_trimmed_follows_the_letters_of_the_host() {
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    let trim = (P::TEXT_BOX_TRIM, V::Keyword(3));
    let styles = [
        vec![fit],
        vec![fit, (P::WHITE_SPACE, V::Keyword(2))],
        vec![fit, (P::LINE_CLAMP, V::Integer(2))],
        vec![fit, (P::HEIGHT, V::Length(40 * 64))],
        vec![trim],
        vec![trim, (P::TEXT_BOX_EDGE, V::Keyword(4))],
        vec![trim, fit],
    ];
    let page = Constraints::new(165 * 64, 600 * 64);
    let ids = [1, 2, 3].map(|slot| SlotId {
        slot,
        generation: 1,
    });
    let driver = || {
        let shaper = Rc::new(RefCell::new(Every));
        crate::with_text_fit(driver_all_with_inline(shaper)).unwrap()
    };
    let shown = |driver: &mut dyn LayoutDriver, boxes: &mut BTreeMap<_, _>| {
        driver
            .flush_sync(&TextSource::default(), &mut |delta| {
                boxes.insert(delta.id, (delta.rect, delta.baseline, delta.shrunk));
                Ok(())
            })
            .unwrap();
    };
    for (style, text) in styles
        .iter()
        .flat_map(|style| ["Friday", "Wednesday and Thursday"].map(|text| (style, text)))
    {
        let (mut session, root) = label_session_with(Every);
        let slot = label(&mut session, root, text, style.iter().copied());
        let style = session.computed_style(slot).unwrap().clone();
        let new = |boxes: &mut _| {
            let mut driver = driver();
            driver.begin();
            let [root, first, second] = ids;
            let plain = ComputedStyle::default();
            for (id, parent, kind, style, text, space) in [
                (root, None, LayoutKind::Container, &plain, "", Some(page)),
                (first, Some(root), LayoutKind::Text, &style, text, None),
                (second, Some(root), LayoutKind::Text, &plain, "after", None),
            ] {
                assert!(driver.mount(id, parent, kind, style, text, space).unwrap());
            }
            shown(&mut *driver, boxes);
            while !driver.commit() {}
            driver
        };
        for refused in [false, true] {
            let mut boxes = BTreeMap::new();
            let mut kept = new(&mut boxes);
            for (revision, letters) in [[1.5, 1.], [1.25; 2], [0.75; 2], [1.; 2]]
                .into_iter()
                .enumerate()
            {
                LETTERS.set(letters);
                let revision = revision as u64 + 1;
                kept.settle();
                kept.expect_env_revision(revision);
                kept.begin();
                kept.set_env_revision(revision);
                if refused {
                    shown(&mut *kept, &mut boxes.clone());
                    while kept.rollback().is_none() {}
                    kept.begin();
                    let words = ["after it", "after"][revision as usize % 2];
                    assert!(kept.set_text(ids[2], words).unwrap());
                }
                shown(&mut *kept, &mut boxes);
                while !kept.commit() {}
                let mut expected = BTreeMap::new();
                let fresh = new(&mut expected);
                let at = format!("{text} {style:?} {letters:?} {refused}");
                assert_eq!(boxes[&ids[1]], expected[&ids[1]], "{at}");
                assert_eq!(kept.glyph_lines(ids[1]), fresh.glyph_lines(ids[1]), "{at}");
            }
        }
    }
}

#[test]
fn a_trimmed_text_ends_at_the_edges_of_its_letters() {
    let shaper = Rc::new(RefCell::new(Every));
    let driver = crate::with_text_fit(driver_all_with_inline(shaper)).unwrap();
    let mut session = exact_core::CoreSession::new(1);
    session.set_layout_driver(Some(driver));
    let space = Constraints::new(165 * 64, 600 * 64);
    let root = session
        .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])))
        .unwrap();
    let line = (P::LINE_HEIGHT, V::Length(30 * 64));
    // 12.8 above the baseline and 3.2 below it, in a line of 30: 7 on both sides of them.
    let mut check = |text: &str, rules: &[(P, V)], first: f32, height: f32| {
        let rules = [&[line], rules].concat();
        let slot = label(&mut session, root, text, rules.clone());
        let document = lines(&session, slot);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.04, "{a} and not {b}: {rules:?}");
        near(document.lines[0].origin_y, first);
        for at in document.lines.windows(2) {
            assert_eq!(at[1].origin_y - at[0].origin_y, 30.);
        }
        let rect = session.layout_output(slot).unwrap().rect;
        near(rect.height as f32 / 64., height);
    };
    let trim = |which| (P::TEXT_BOX_TRIM, V::Keyword(which));
    let [text, alphabetic] = [1, 4].map(|edge| (P::TEXT_BOX_EDGE, V::Keyword(edge)));
    let two = "One two three";
    // AppKit has whole pixels above the baseline: 13, and 6 where the letters are half as large.
    let [above, half_above] = match cfg!(exact_host_appkit) {
        true => [13., 6.],
        false => [12.8, 6.4],
    };
    check(two, &[], 0., 60.);
    check(two, &[trim(1), text], -7., 53.);
    check(two, &[trim(2), text], 0., 53.);
    check(two, &[trim(3), text], -7., 46.);
    check(two, &[trim(3), alphabetic], -7., 30. + above);
    let clamp = (P::LINE_CLAMP, V::Integer(1));
    check(two, &[trim(3), text, clamp], -7., 16.);
    let nowrap = (P::WHITE_SPACE, V::Keyword(2));
    let fit = (P::TEXT_FIT, V::Factor(50_f32.to_bits()));
    let half = (P::WIDTH, V::Length(24 * 64));
    // Half as large, and the line is as high as it was.
    let rules = [trim(3), alphabetic, nowrap, fit, half];
    check("One", &rules, -11., half_above);
}

#[test]
fn a_trimmed_text_that_changes_has_the_lines_of_a_new_one() {
    let long = "One two three four five six seven";
    let rules = |width: i32| {
        [
            (P::LINE_HEIGHT, V::Length(30 * 64)),
            (P::TEXT_BOX_TRIM, V::Keyword(3)),
            (P::TEXT_BOX_EDGE, V::Keyword(4)),
            (P::WIDTH, V::Length(width * 64)),
        ]
    };
    let shown = |session: &exact_core::CoreSession, slot| {
        let height = session.layout_output(slot).unwrap().rect.height;
        (lines(session, slot), height)
    };
    let new = |text: &str, width| {
        let (mut session, root) = label_session_with(Every);
        let slot = label(&mut session, root, text, rules(width));
        shown(&session, slot)
    };
    let (mut session, root) = label_session_with(Every);
    let slot = label(&mut session, root, long, rules(160));
    assert_eq!(shown(&session, slot).0.lines.len(), 4);
    // In its last line, by one line more and less, in its first line, and to one line and back.
    for text in [
        "One two three four five six eight",
        "One two three four five six eight nine",
        "One two three four five six",
        "Two two three four five six",
        "One",
        long,
    ] {
        session.turn(|t| t.set_text(slot, text)).unwrap();
        assert_eq!(shown(&session, slot), new(text, 160), "{text}");
    }
    for width in [100, 160, 600, 161, 100, 160] {
        let rule = StyleOperand::Value(V::Length(width * 64));
        session
            .turn(|t| t.set_style_value(slot, P::WIDTH, Some(rule)))
            .unwrap();
        assert_eq!(shown(&session, slot), new(long, width), "{width}");
    }
}

/// A size of 0 is a size (CSS Fonts 4 §2.5), also for the runs of a text.
#[test]
fn a_run_can_have_the_size_zero() {
    let size = |points: i32| V::Length(points * 64);
    let page = |points: i32, measured: bool| {
        let (mut session, root) = if measured {
            let mut session = exact_core::CoreSession::new(1);
            session.set_layout_driver(Some(crate::drivers::driver_all_tier2()));
            let space = Constraints::new(165 * 64, 600 * 64);
            let root = session
                .turn(|t| t.layout_node("", None, LayoutKind::Container, space, text_site([])));
            (session, root.unwrap())
        } else {
            label_session_with(Every)
        };
        let text = label(&mut session, root, "", [(P::FONT_SIZE, size(points))]);
        let runs = session.turn(|t| {
            let space = Constraints::default();
            t.layout_node("ab", Some(text), LayoutKind::Text, space, text_site([]))?;
            let own = text_site([(P::FONT_SIZE, size(16))]);
            t.layout_node("cd", Some(text), LayoutKind::Text, space, own)
        });
        runs.unwrap();
        (session, text)
    };
    let shows = |session: &exact_core::CoreSession, text| {
        let rect = session.layout_output(text).unwrap().rect;
        (rect, session.glyph_lines(text))
    };
    for measured in [false, true] {
        let (mut kept, text) = page(16, measured);
        for points in [0, 16, 0] {
            let to = Some(StyleOperand::Value(size(points)));
            kept.turn(|t| t.set_style_value(text, P::FONT_SIZE, to))
                .unwrap();
            let (new, of_new) = page(points, measured);
            assert_eq!(shows(&kept, text), shows(&new, of_new), "{points}");
        }
    }
}
