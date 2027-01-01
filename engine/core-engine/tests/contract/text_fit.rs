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

/// Breaks a text at any character. Each is half its size wide, and each line is as high as the
/// largest size, or as the largest line height that is set. Layout never breaks a text of letters
/// and digits alone, so a text that wraps here has a hyphen.
struct Lines;
impl StyledPlatform for Lines {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let advance = |run: &exact_scene::text::TextRun<'_>| {
            run.style.font_size / 2. * run.text.chars().count() as f32
        };
        let tall = r.runs.iter().map(|run| {
            let style = &run.style;
            style.line_height.unwrap_or(style.font_size)
        });
        let (all, tall) = (
            r.runs.iter().map(advance).sum::<f32>(),
            tall.fold(0., f32::max),
        );
        let (width, lines) = match r.width {
            AxisOffer::Definite(width) => (all.min(width), (all / width - 0.0001).ceil().max(1.)),
            AxisOffer::MinContent => (0., 1.),
            _ => (all, 1.),
        };
        let breaks = r
            .runs
            .iter()
            .map(|run| run.text.matches('\n').count())
            .sum::<usize>();
        let lines = lines.max(1. + breaks as f32);
        let shown = match r.paragraph.line_clamp {
            0 => lines,
            most => lines.min(most as f32),
        };
        Metrics::new(width, shown * tall, tall)
    }
}

/// An app on iOS, where a text that wraps shrinks too.
fn open_ios(source: &str) -> Result<(CoreEngine, Snapshot), String> {
    let plan = contract::compile(source).unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.platform = Box::new(Lines);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut links = exact_core_link::dynamic(inputs.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::selected(&plan, 1, inputs, links)?;
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    Ok((engine, scene))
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
            // In a Mac app a line is a whole number of points wide.
            if cfg!(all(exact_native, exact_host_appkit)) {
                20.
            } else {
                20.09375
            },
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

/// `Even` reports this letter as 10 - 45 px wide.
#[test]
fn a_letter_narrower_than_its_spacing_takes_no_width_and_the_page_is_laid_out() {
    let (mut engine, scene) = open(
        r#"  view:
    column align-items="start":
      text "a" testId="letter" font-size=20 letter-spacing="-45px"
      text "after" testId="after" font-size=20
"#,
    );
    assert_eq!(drawn(&mut engine, &scene, "letter"), (20., [0., 25.]));
    assert_eq!(drawn(&mut engine, &scene, "after"), (20., [50., 25.]));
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
    // A Mac app also shrinks a text that wraps and a paragraph.
    let mac = cfg!(exact_host_appkit);
    for (view, admitted) in [
        (r#"text "A" text-fit="shrink 90%""#, mac),
        (r#"text "A" white-space="pre" text-fit="shrink 90%""#, mac),
        (
            r#"text "**A**" markup="markdown" white-space="nowrap" text-fit="shrink 90%""#,
            false,
        ),
        (
            "text white-space=\"nowrap\" text-fit=\"shrink 90%\":\n      text \"A\"",
            mac,
        ),
        (
            "column white-space=\"nowrap\" text-fit=\"shrink 90%\":\n      text \"A\"",
            false,
        ),
        ("text \"A \":\n      Day()", false),
        ("text:\n      Day()\n      Day()", false),
        ("column:\n      Day()\n      Day()", true),
    ] {
        // `Day` shrinks in a box and is one of several runs in a paragraph.
        let source = format!(
"component App:\n  view:\n    {view}\ncomponent Day:\n  view:\n    text \"B\" white-space=\"nowrap\" text-fit=\"shrink 90%\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let error = CoreEngine::new(&plan, 1, host(VIEWPORT)).err();
        assert_eq!(error.is_none(), admitted, "{view}: {error:?}");
        assert!(
            error.is_none_or(|e| e.contains("value.style.fit")),
            "{view}"
        );
    }
}

#[test]
fn a_text_that_wraps_follows_its_words_its_box_and_its_runs() {
    let (mut engine, mut scene) = open_ios(
        r#"component App:
  state long = true
  state narrow = false
  state big = true
  action words:
    long = !long
  action box:
    narrow = !narrow
  action run:
    big = !big
  view:
    column align-items="start":
      button "Words" press=words testId="words"
      button "Box" press=box testId="box"
      button "Run" press=run testId="run"
      text (long ? "abcdefghi-abcdefghi-abcdefghij" : "abc") testId="card" width=(narrow ? 50 : 100) font-size=20 line-clamp=2 line-height=1.5 text-fit="shrink 50%"
      column height=40:
        text "abcdefghi-abcdefghi-abcdefghij" testId="high" width=100 min-height=0 font-size=20 text-fit="shrink 50%"
      text testId="runs" width=40 line-clamp=1 font-size=20 text-fit="shrink 25%":
        text "abcd" testId="same"
        text "ef" testId="large" font-size=(big ? 40 : 20) line-height="30px"
"#,
    )
    .unwrap();
    let mut check = |press: &str, card: [f32; 2], runs: [f32; 3]| {
        if !press.is_empty() {
            let node = find(&mut engine, press).unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
        }
        let (font, [_, height]) = drawn(&mut engine, &scene, "card");
        assert_eq!([font, height], card, "after {press:?}");
        // 30 characters fit two lines of 40 px at 13.33, and no box of the page changed.
        assert_eq!(drawn(&mut engine, &scene, "high"), (13.328125, [100., 40.]));
        let sizes = ["runs", "same", "large"].map(|id| {
            let node = find(&mut engine, id).unwrap();
            scene.row::<Font>(node).unwrap().0.size
        });
        assert_eq!(sizes, runs, "after {press:?}");
    };
    // 30 characters at half their size fit two lines of 100 px at 13.33.
    let shrunk = [13.328125, 39.984375];
    check("", shrunk, [10., 10., 20.]);
    check("words", [20., 30.], [10., 10., 20.]);
    check("words", shrunk, [10., 10., 20.]);
    // The limit is 10, where the text needs three lines and shows two.
    check("box", [10., 30.], [10., 10., 20.]);
    check("box", shrunk, [10., 10., 20.]);
    // Six characters of 13.33 fit 40 px.
    check("run", shrunk, [13.328125, 13.328125, 13.328125]);
    check("run", shrunk, [10., 10., 20.]);
}

/// Any other property of its text makes a plan measure typography.
#[test]
fn a_text_shrinks_where_text_fit_is_the_only_property_of_its_text() {
    for other in ["", " white-space=\"normal\""] {
        let (mut engine, scene) = open_ios(&format!(
            "component App:\n  view:\n    text \"abcdefghi-abcdefghi-abcdefghij\" testId=\"card\" width=100 max-height=40 font-size=20 text-fit=\"shrink 50%\"{other}\n"
        ))
        .unwrap();
        // 30 characters at half their size fit two lines of 100 px at 13.33.
        let (font, [width, _]) = drawn(&mut engine, &scene, "card");
        assert_eq!((font, width), (13.328125, 100.), "{other:?}");
    }
}

#[test]
fn a_run_follows_the_share_when_its_paragraph_keeps_the_size_it_shrank_to() {
    let (mut engine, mut scene) = open_ios(
        r#"component App:
  state big = false
  action size:
    big = !big
  view:
    column align-items="start":
      button "Size" press=size testId="size"
      text testId="all" width=20 line-clamp=1 font-size=(big ? 40 : 20) text-fit=(big ? "shrink 25%" : "shrink 50%"):
        text "abcdef"
        text "gh" testId="own" font-size=20
"#,
    )
    .unwrap();
    for own in [10., 5., 10.] {
        let sizes = ["all", "own"].map(|id| {
            let node = find(&mut engine, id).unwrap();
            scene.row::<Font>(node).unwrap().0.size
        });
        assert_eq!(sizes, [10., own]);
        let node = find(&mut engine, "size").unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine, &mut scene);
    }
}

#[test]
fn ios_refuses_text_fit_where_a_size_cannot_follow() {
    for (text, admitted) in [
        (r#"text "A" text-fit="shrink 50%""#, true),
        (r#"text "A" white-space="pre-wrap" text-fit="shrink 50%""#, true),
        (r#"text "**A**" markup="markdown" text-fit="shrink 50%""#, false),
        (r#"column text-fit="shrink 50%""#, false),
        (
            "text text-fit=\"shrink 50%\":\n      text \"A\"\n      image \"symbol:star\" width=20 height=20",
            false,
        ),
    ] {
        let source = format!("component App:\n  view:\n    {text}\n");
        match open_ios(&source) {
            Ok(_) => assert!(admitted, "{text}"),
            Err(error) => {
                assert!(!admitted && error.contains("value.style.fit"), "{text}: {error}")
            }
        }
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

/// The least share of its size that UIKit and AppKit shrink the title of each button to.
#[cfg(exact_native)]
#[test]
fn a_native_button_tells_its_host_how_far_its_title_shrinks() {
    let (mut engine, mut scene) = open_ios(
        r#"component App:
  state on = true
  action flip:
    on = !on
  view:
    column:
      button "Own" testId="own" press=flip buttonStyle="bordered" white-space="nowrap" text-fit=(on ? "shrink 75%" : "none")
      button testId="text" buttonStyle="bordered":
        image "symbol:search"
        text "Text" white-space="nowrap" text-fit=(on ? "shrink 50%" : "none")
        text "joined" white-space="normal"
      button testId="none" buttonStyle="bordered" white-space="nowrap" text-fit="shrink 75%":
        text "None" text-fit="none"
      button testId="plain" buttonStyle="bordered" white-space="nowrap":
        text "Plain"
      button testId="stack" buttonStyle="bordered" white-space="nowrap" flex-direction="column":
        image "symbol:search"
        if on:
          text "A" text-fit="shrink 75%"
        else:
          text "B" text-fit="shrink 60%"
"#,
    )
    .unwrap();
    let scales = |engine: &mut CoreEngine, scene: &Snapshot| {
        ["own", "text", "none", "plain", "stack"].map(|id| {
            let node = find(engine, id).unwrap();
            let face = scene.row::<exact_scene::ButtonFace>(node).unwrap().0;
            face.title_scale
        })
    };
    let initial = [0.75, 0.5, 0., 0., 0.75];
    assert_eq!(scales(&mut engine, &scene), initial);
    for expected in [[0., 0., 0., 0., 0.6], initial] {
        let node = find(&mut engine, "own").unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine, &mut scene);
        assert_eq!(scales(&mut engine, &scene), expected);
    }
}

#[test]
fn a_stacked_button_can_shrink_alternative_titles() {
    let source = r#"component App:
  state on = true
  state picked = some(1)
  action flip:
    on = !on
  view:
    button press=flip buttonStyle="bordered" flex-direction="column" white-space="nowrap" text-fit="shrink 75%":
      image "symbol:search"
      if on:
        text "A"
      else:
        match picked:
          some(day):
            text "B"
          none:
            text "C"
"#;
    open_ios(source).unwrap();
    let subtitle = source.replace("text \"B\"", "text \"B\"\n            text \"Subtitle\"");
    assert!(open_ios(&subtitle)
        .err()
        .unwrap()
        .contains("value.style.fit"));
}

#[test]
fn ios_shrinks_a_native_title_only_on_one_line_of_its_own() {
    let title = |button: &str, text: &str| {
        format!("button buttonStyle=\"bordered\" {button}:\n      text \"A\" {text}")
    };
    let fit = r#"text-fit="shrink 75%""#;
    let line = r#"white-space="nowrap""#;
    let two = format!("{}\n      text \"B\"", title(&format!("{line} {fit}"), ""));
    for (view, admitted) in [
        (title(&format!("{line} {fit}"), ""), true),
        (title(line, fit), true),
        (title(fit, line), true),
        (title("", &format!("{line} {fit}")), true),
        (two.clone(), true),
        (
            format!("{}\n      text \"B\"", title("", &format!("{line} {fit}"))),
            true,
        ),
        (
            format!(
                "{}\n      text \"B\" white-space=\"normal\"",
                title(line, fit)
            ),
            true,
        ),
        (format!("{}\n      text \"B\"", title(fit, line)), true),
        (
            format!("{}\n      text \"B\"", title(fit, line))
                .replace("\"A\"", r#"(on ? "A" : "")"#),
            false,
        ),
        (format!("{}\n      text \"B\"", title(line, fit)), true),
        (
            format!("{}\n      text \"B\" {fit}", title(line, "")),
            false,
        ),
        // UIKit wraps a title that does not ask for one line, and does not shrink it.
        (title(fit, ""), false),
        (title("", fit), false),
        (
            title(&format!("{line} {fit}"), r#"white-space="normal""#),
            false,
        ),
        (
            two.replace(line, &format!(r#"{line} flex-direction="column""#)),
            false,
        ),
    ] {
        let source = format!("component App:\n  state on = true\n  view:\n    {view}\n");
        match open_ios(&source) {
            Ok(_) => assert!(admitted, "{view}"),
            Err(error) => {
                assert!(
                    !admitted && error.contains("value.style.fit"),
                    "{view}: {error}"
                )
            }
        }
    }
}

/// A button that names no look stays a box, whose text every host shrinks, and only a native
/// title that can shrink links the code that does it.
#[test]
fn only_a_named_look_links_a_shrinking_title() {
    let fit = r#"white-space="nowrap" text-fit="shrink 75%""#;
    let look = r#"buttonStyle="bordered""#;
    let choice = |floor| {
        format!(
            r#"button "A" {look} press=flip white-space="nowrap" text-fit=(on ? "none" : "shrink {floor}%")"#
        )
    };
    for (view, native, links) in [
        (format!(r#"button "A" {fit}"#), false, false),
        (format!("button:\n      text \"A\" {fit}"), false, false),
        (format!(r#"button "A" {fit} {look}"#), true, true),
        (format!(r#"button "A" {fit} appearance="auto""#), true, true),
        (
            format!("button {look}:\n      text \"A\" {fit}"),
            true,
            true,
        ),
        (format!(r#"button "A" text-fit="none" {look}"#), true, false),
        (
            format!(r#"button "A" {look} {fit}"#).replace("75%", "100%"),
            true,
            false,
        ),
        (choice(100), true, false),
        (choice(75), true, true),
        (
            format!("button \"A\" {look}\n    text \"B\" {fit}"),
            true,
            false,
        ),
    ] {
        let source = format!("component App:\n  state on = true\n  action flip:\n    on = !on\n  view:\n   column:\n    {view}\n");
        let plan = contract::compile(&source).unwrap();
        let buttons = plan
            .nodes
            .iter()
            .any(|node| exact_core_plan::button(&plan, &node));
        assert_eq!(buttons, native, "{view}");
        assert_eq!(exact_core_plan::shrinking_titles(&plan), links, "{view}");
    }
}

#[test]
fn scroll_reaches_the_last_line_at_the_fit_limit() {
    let (mut engine, mut scene) = open_ios(
        r#"component App:
  state high = 48
  action grow:
    high = 144
  view:
    column:
      button "Grow" testId="grow" press=grow
      scroll testId="panel" height=high:
        text "abcdefghi-abcdefghi-abcdefghi-abcdefghij" testId="card" font-size=24 min-height=high flex-shrink=0 text-fit="shrink 75%"
"#,
    )
    .unwrap();
    let panel = find(&mut engine, "panel").unwrap();
    let card = find(&mut engine, "card").unwrap();
    // Forty characters take four lines at 18 in 90 points, or two at 24 in 320.
    for (width, size, height) in [(90., 18., 72.), (320., 24., 48.), (90., 18., 72.)] {
        assert_eq!(
            engine.resize(super::super::sample(width)),
            Verdict::Accepted
        );
        present(&mut engine, &mut scene);
        assert_eq!(find(&mut engine, "card"), Some(card));
        assert_eq!(drawn(&mut engine, &scene, "card"), (size, [width, height]));
        let extent = scene
            .row::<exact_scene::ScrollExtent>(panel)
            .map_or(0., |row| row.0.height);
        assert_eq!(extent, if height > 48. { height } else { 0. });
    }
    super::assert_scroll_end(&mut engine, panel, 24.);
    let node = find(&mut engine, "grow").unwrap();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine, &mut scene);
    assert_eq!(drawn(&mut engine, &scene, "card"), (24., [90., 144.]));
}

#[test]
fn fitting_uses_the_content_height_and_respects_a_larger_box() {
    for (style, expected) in [
        ("min-height=40 height=160", 24.),
        ("min-height=40 flex-grow=1", 24.),
        ("min-height=48.1", 18.),
        (r#"min-height=48 line-height="22px" width=100"#, 18.),
        ("min-height=96 padding-top=16 padding-bottom=16", 19.203125),
        (
            r#"min-height=96 box-sizing="border-box" padding-top=16 padding-bottom=16"#,
            18.,
        ),
        (
            r#"min-height=96 box-sizing="border-box" border-top-width=32 border-style="solid""#,
            18.,
        ),
        ("min-height=\"3rem\"", 18.),
        ("min-height=\"25%\"", 24.),
        ("min-height=\"2lh\"", 24.),
    ] {
        let source = format!(
            r#"component App:
  view:
    column height=160 width=90:
      text "abcdefghi-abcdefghi-abcdefghi-abcdefghij" testId="card" font-size=24 {style} flex-shrink=0 text-fit="shrink 75%"
"#
        );
        let (mut engine, scene) = open_ios(&source).unwrap();
        let card = drawn(&mut engine, &scene, "card");
        assert_eq!(card.0, expected, "{style} {card:?}");
    }
}

#[test]
fn four_lines_in_a_fixed_box() {
    let (mut engine, scene) = open_ios(r#"component App:
  view:
    scroll width=120 height=96:
      text "a\nb\nc\nd" white-space="pre-wrap" testId="card" font-size=24 min-height=48 height=96 line-height="24px" text-fit="shrink 75%"
"#).unwrap();
    assert_eq!(drawn(&mut engine, &scene, "card"), (24., [120., 96.]));
}

#[test]
fn fit_counts_percentage_padding_at_the_containing_width() {
    let (mut engine, mut scene) = open_ios(
        r#"style Card:
  white-space="pre-wrap" line-height=1 font-size=24 text-fit="shrink 75%"
  box-sizing="border-box" padding="10% 0" width=120 min-height=96

component App:
  view:
    view width="100%":
      view width="50%":
        text "a\nb\nc\nd" class=Card testId="nested"
      view width=180:
        text "a\nb\nc\nd" class=Card testId="overflow"
        svg testId="drawing" width=120 viewBox="0 0 2 1" box-sizing="border-box" padding="10% 0"
      view width=100:
        text "a\nb\nc\nd" class=Card testId="ratio" aspect-ratio="5 / 4"
      row width=160 align-items="start":
        text "a\nb\nc\nd" class=Card testId="row"
      column width=120:
        text "a\nb\nc\nd" class=Card testId="column"
      view display="grid" grid-template-columns="100px 1fr":
        text "a\nb\nc\nd" class=Card testId="grid"
      view width=100 position="relative" padding="0 10px" height=96:
        text "a\nb\nc\nd" class=Card testId="absolute" position="absolute" left=8 top=0
      view width="min-content":
        text "a\nb\nc\nd" class=Card testId="min"
      view width="max-content":
        text "a\nb\nc\nd" class=Card testId="max"
      view width="fit-content":
        text "a\nb\nc\nd" class=Card testId="fit"
      view width=100:
        text "a\nb\nc\nd" class=Card testId="calc" padding-top="calc(6px + 4%)" border-bottom="4px solid black"
        text "a\nb\nc\nd" class=Card testId="content" box-sizing="content-box"
"#,
    )
    .unwrap();
    // The card stays 120 wide. Only the containing width changes the room for four lines.
    for (width, size, height) in [
        (200., 19., 96.),
        (160., 20., 96.),
        (360., 18., 108.),
        (240., 18., 96.),
    ] {
        assert_eq!(
            engine.resize(super::super::sample(width)),
            Verdict::Accepted
        );
        present(&mut engine, &mut scene);
        assert_eq!(drawn(&mut engine, &scene, "nested"), (size, [120., height]));
    }
    // Chromium at 240 wide. A 100-point grid area leaves (96 - 2 × 10) / 4 per line.
    for (id, size, height) in [
        ("nested", 18., 96.),
        ("overflow", 18., 108.),
        ("ratio", 19., 96.),
        ("row", 18., 104.),
        ("column", 18., 96.),
        ("grid", 19., 96.),
        ("absolute", 18., 96.),
        ("min", 18., 96.),
        ("max", 18., 96.),
        ("fit", 18., 96.),
        ("calc", 18., 96.),
        ("content", 24., 116.),
    ] {
        assert_eq!(
            drawn(&mut engine, &scene, id),
            (size, [120., height]),
            "{id}"
        );
    }
    let drawing = scene
        .item(find(&mut engine, "drawing").unwrap())
        .unwrap()
        .node;
    assert_eq!((drawing.width, drawing.height), (120., 96.));
}

#[test]
fn percentage_padding_matches_points_as_a_fitted_paragraph_resizes() {
    let (mut engine, mut scene) = open_ios(
        r#"style Card:
  white-space="pre-wrap" font-size=24 line-height=1 text-fit="shrink 75%"
  min-height=120 box-sizing="border-box" flex-shrink=0

component App:
  state words = "One\nTwo\nThree\nFour\nFive"
  view:
    column:
      scroll testId="panel" width="100%" height=120:
        text words class=Card testId="percent" padding-top="10%" padding-bottom="10%"
      scroll testId="narrow" width=120 height=120:
        text words class=Card testId="twelve" padding-top=12 padding-bottom=12
      scroll testId="wide" width=160 height=120:
        text words class=Card testId="sixteen" padding-top=16 padding-bottom=16
"#,
    )
    .unwrap();
    // One extra layout unit still fits the 96-point target. With only 88 points
    // available, five lines at the minimum size need 90.
    for (width, control, fixed, size, height) in [
        (120., "narrow", "twelve", 19.203125, 120. + 1. / 64.),
        (160., "wide", "sixteen", 18., 122.),
    ] {
        assert_eq!(
            engine.resize(super::super::sample(width)),
            Verdict::Accepted
        );
        present(&mut engine, &mut scene);
        for (panel, card) in [("panel", "percent"), (control, fixed)] {
            assert_eq!(
                drawn(&mut engine, &scene, card),
                (size, [width, height]),
                "{card}"
            );
            let node = find(&mut engine, panel).unwrap();
            let extent = scene.row::<exact_scene::ScrollExtent>(node).unwrap();
            assert_eq!(extent.0.height, height, "{panel}");
            super::assert_scroll_end(&mut engine, node, f64::from(height - 120.));
        }
    }
}
