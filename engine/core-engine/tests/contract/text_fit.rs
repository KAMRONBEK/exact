//! `text-fit` shrinks a line to its box, and the host draws it at the size layout measured.
use super::super::{find, host, present, VIEWPORT};
use exact_core_engine::CoreEngine;
use exact_engine_api::{Engine, Event, Metrics, StyledPlatform, Verdict};
use exact_scene::{text::AxisOffer, Font, Snapshot};

/// Each character is half its size wide, plus the letter spacing. A line without a line height
/// is 1.25 times its size tall.
struct Even;
impl StyledPlatform for Even {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let [run] = r.runs else {
            panic!("one run is measured");
        };
        let style = &run.style;
        let advance = style.font_size / 2. + style.letter_spacing;
        let line = advance * run.text.chars().count() as f32;
        let width = match r.width {
            AxisOffer::Definite(width) => line.min(width),
            _ => line,
        };
        let height = style.line_height.unwrap_or(style.font_size * 1.25);
        Metrics::new(width, height, style.font_size)
    }
}

fn open(view: &str) -> (CoreEngine, Snapshot) {
    let plan = contract::compile(&format!("component App:\n{view}")).unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.platform = Box::new(Even);
    let mut engine = CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    (engine, scene)
}

/// The size a text is drawn at, and the width and height of its box.
fn drawn(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> (f32, [f32; 2]) {
    let node = find(engine, id).unwrap();
    let item = scene.item(node).unwrap().node;
    (
        scene.row::<Font>(node).unwrap().0.size,
        [item.width, item.height],
    )
}

#[test]
fn a_line_shrinks_to_its_box_and_no_further_than_its_limit() {
    // The line "Wednesday!" is five times its size wide.
    let cases = [
        // It stops at the limit and overflows from there.
        (
            "20 limit",
            r#"font-size=20 width=80 text-fit="shrink 90%""#,
            18.,
        ),
        (
            "30 limit",
            r#"font-size=30 width=100 text-fit="shrink 90%""#,
            27.,
        ),
        (
            "fits",
            r#"font-size=20 width=75 text-fit="shrink 50%""#,
            15.,
        ),
        (
            "exact",
            r#"font-size=20 width=100 text-fit="shrink 50%""#,
            20.,
        ),
        (
            "wide",
            r#"font-size=20 width=200 text-fit="shrink 50%""#,
            20.,
        ),
        (
            "padded",
            r#"font-size=20 width=95 box-sizing="border-box" padding-left=12 padding-right=8 text-fit="shrink 50%""#,
            15.,
        ),
        // Letter spacing keeps its length: 10 of it is 20 px of the 90.
        (
            "spaced",
            r#"font-size=20 width=90 letter-spacing="2px" text-fit="shrink 50%""#,
            14.,
        ),
        // The limit is a share of the authored size, which has no whole number of 1/64 px.
        (
            "fraction",
            r#"font-size=20.16 width=20 text-fit="shrink 90%""#,
            18.15625,
        ),
        // 66.666% of 24 is just below 16, which is on the grid.
        (
            "third",
            r#"font-size=24 width=80 text-fit="shrink 66.666%""#,
            16.,
        ),
        // The host gets the smaller size with the ellipsis, so it cuts only what is still too wide.
        (
            "ellipsis",
            r#"font-size=20 width=75 overflow="hidden" text-overflow="ellipsis" text-fit="shrink 50%""#,
            15.,
        ),
        (
            "ellipsis at the limit",
            r#"font-size=20 width=80 overflow="hidden" text-overflow="ellipsis" text-fit="shrink 90%""#,
            18.,
        ),
        // An authored size between two steps of the grid: the step below it fits.
        (
            "between",
            r#"font-size=20.1 width=100.46875 text-fit="shrink 50%""#,
            20.09375,
        ),
        ("none", r#"font-size=20 width=75 text-fit="none""#, 20.),
        ("plain", "font-size=20 width=75", 20.),
    ];
    let mut view = String::from("  view:\n    column align-items=\"start\" text-fit=\" NONE \":\n");
    for (id, style, _) in cases {
        view +=
            &format!("      text \"Wednesday!\" testId=\"{id}\" white-space=\"nowrap\" {style}\n");
    }
    let (mut engine, scene) = open(&view);
    for (id, _, size) in cases {
        let (font, [_, height]) = drawn(&mut engine, &scene, id);
        let line = f32::ceil(size * 1.25 * 64.) / 64.;
        assert_eq!((font, height), (size, line), "{id}");
    }
}

#[test]
fn a_line_height_in_pixels_keeps_its_length() {
    // Both line heights are 30 px at the authored size.
    let (mut engine, mut scene) = open(
        r#"  state pixels = true
  action change:
    pixels = !pixels
  view:
    column align-items="start":
      button "Change" press=change testId="change"
      text "Wednesday!" testId="day" font-size=20 line-height=(pixels ? "30px" : 1.5) width=75 white-space="nowrap" text-fit="shrink 50%"
"#,
    );
    for height in [30., 22.5, 30.] {
        assert_eq!(drawn(&mut engine, &scene, "day"), (15., [75., height]));
        #[cfg(exact_typography)]
        {
            let node = find(&mut engine, "day").unwrap();
            let row = scene.row::<exact_scene::TextStyle>(node).unwrap().0;
            assert_eq!(row.line_height, height);
        }
        let node = find(&mut engine, "change").unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine, &mut scene);
    }
}

#[test]
fn a_live_time_shrinks_for_the_words_it_shows() {
    // Its box is as wide as the longest words it may show, which do not fit in the row.
    let (mut engine, scene) = open(
        r#"  view:
    column:
      row width=75 align-items="start":
        time datetime=0 format="relative" testId="short" min-width=0 font-size=20 white-space="nowrap" text-fit="shrink 50%"
      row width=75 align-items="start":
        time datetime=-119000 format="relative" testId="long" min-width=0 font-size=20 white-space="nowrap" text-fit="shrink 50%"
"#,
    );
    for (id, words, size) in [("short", "now", 20.), ("long", "1 min. ago", 15.)] {
        let node = find(&mut engine, id).unwrap();
        assert_eq!(scene.row::<exact_scene::Text>(node).unwrap().1, words);
        let (font, [width, _]) = drawn(&mut engine, &scene, id);
        assert_eq!((font, width), (size, 75.), "{id}");
    }
}

#[test]
fn a_shrunk_line_follows_its_box_and_its_words() {
    let (mut engine, mut scene) = open(
        r#"  state narrow = true
  state long = true
  state padded = false
  state shrinks = true
  action box:
    narrow = !narrow
  action words:
    long = !long
  action edge:
    padded = !padded
  action style:
    shrinks = !shrinks
  view:
    column align-items="start":
      button "Box" press=box testId="box"
      button "Words" press=words testId="words"
      button "Edge" press=edge testId="edge"
      button "Style" press=style testId="style"
      column width=(narrow ? 80 : 100):
        text (long ? "Wednesday!" : "Wed") testId="day" font-size=20 line-height=1.5 white-space="nowrap" text-fit=(shrinks ? "shrink 50%" : "none") padding-left=(padded ? 20 : 0)
      text (long ? "Wednesday!" : "Wed") testId="fixed" font-size=20 width=80 height=30 flex-shrink=0 overflow="hidden" white-space="nowrap" text-fit="shrink 50%"
      text "Wednesday!" testId="held" font-size=20 width=(narrow ? 80 : 100) height=30 flex-shrink=0 overflow="hidden" white-space="nowrap" text-fit="shrink 50%"
"#,
    );
    let mut check = |press: &str, day: f32, fixed: f32| {
        if !press.is_empty() {
            let node = find(&mut engine, press).unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
        }
        let (font, [_, height]) = drawn(&mut engine, &scene, "day");
        assert_eq!((font, height), (day, day * 1.5), "day after {press:?}");
        #[cfg(exact_typography)]
        {
            let node = find(&mut engine, "day").unwrap();
            let row = scene.row::<exact_scene::TextStyle>(node).unwrap().0;
            assert_eq!((row.line_height, row.baseline), (day * 1.5, day));
        }
        let (font, size) = drawn(&mut engine, &scene, "fixed");
        assert_eq!((font, size), (fixed, [80., 30.]), "fixed after {press:?}");
        let held = if press == "box" && day == 20. {
            20.
        } else {
            16.
        };
        assert_eq!(
            drawn(&mut engine, &scene, "held").0,
            held,
            "held after {press:?}"
        );
        #[cfg(exact_typography)]
        for (id, size) in [("fixed", fixed), ("held", held)] {
            let node = find(&mut engine, id).unwrap();
            let row = scene.row::<exact_scene::TextStyle>(node).unwrap().0;
            assert_eq!(row.baseline, size, "{id} after {press:?}");
        }
    };
    check("", 16., 16.);
    check("box", 20., 16.);
    check("box", 16., 16.);
    // The border box keeps its width; the line has 20 px less.
    check("edge", 12., 16.);
    check("edge", 16., 16.);
    check("words", 20., 20.);
    check("words", 16., 16.);
    check("style", 20., 16.);
    check("style", 16., 16.);
}

#[test]
fn a_parent_sizes_the_box_by_the_line_at_its_own_size() {
    let (mut engine, scene) = open(
        r#"  view:
    column:
      row:
        text "Wednesday!" testId="free" font-size=20 white-space="nowrap" text-fit="shrink 50%"
        text "Next" testId="next" font-size=20 white-space="nowrap"
      row width=100:
        text "Wednesday!" testId="squeezed" font-size=20 min-width=0 white-space="nowrap" text-fit="shrink 50%"
        text "Next" font-size=20 flex-shrink=0 white-space="nowrap"
"#,
    );
    assert_eq!(drawn(&mut engine, &scene, "free"), (20., [100., 25.]));
    assert_eq!(drawn(&mut engine, &scene, "next"), (20., [40., 25.]));
    let (font, [width, _]) = drawn(&mut engine, &scene, "squeezed");
    assert_eq!((font, width), (12., 60.));
}

#[test]
fn a_host_refuses_text_fit_where_it_cannot_shrink_one_line() {
    for (view, key) in [
        (r#"text "A" text-fit="shrink 90%""#, "value.style.fit"),
        (
            r#"text "A" white-space="pre" text-fit="shrink 90%""#,
            "value.style.fit",
        ),
        (
            r#"text "**A**" markup="markdown" white-space="nowrap" text-fit="shrink 90%""#,
            "value.style.fit",
        ),
        (
            "text white-space=\"nowrap\" text-fit=\"shrink 90%\":\n      text \"A\"",
            "value.style.fit",
        ),
        (
            "column white-space=\"nowrap\" text-fit=\"shrink 90%\":\n      text \"A\"",
            "value.style.fit",
        ),
        ("text \"A \":\n      Day()", "value.style.fit"),
    ] {
        // `Day` shrinks in a box and is one of several runs in a paragraph.
        let source = format!(
"component App:\n  view:\n    {view}\ncomponent Day:\n  view:\n    text \"B\" white-space=\"nowrap\" text-fit=\"shrink 90%\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let error = CoreEngine::new(&plan, 1, host(VIEWPORT)).err().expect(view);
        assert!(error.contains(key), "{view}: {error}");
    }
}

/// A terminal cell has one size, so its links refuse a plan that another host shrinks.
#[test]
fn a_terminal_refuses_text_fit() {
    let source = r#"component App:
  view:
    text "Wednesday!" white-space="nowrap" text-fit="shrink 90%"
"#;
    let plan = contract::compile(source).unwrap();
    let admission = exact_core_link::terminal().admit(&plan).unwrap();
    assert!(admission.missing.contains_key("style.fit"));
}

#[test]
fn a_line_shrinks_in_a_custom_button_and_in_a_link() {
    for owner in ["button press=go", "link href=\"/\""] {
        let (mut engine, scene) = open(&format!(
            "  state n = 0\n  action go:\n    n = n + 1\n  view:\n    column width=75:\n      {owner}:\n        text \"Wednesday!\" testId=\"day\" font-size=20 white-space=\"nowrap\" text-fit=\"shrink 50%\"\n"
        ));
        assert_eq!(
            drawn(&mut engine, &scene, "day"),
            (15., [75., 18.75]),
            "{owner}"
        );
    }
}
