//! The look of a text's lines, from the box that draws each line (CSS Text Decoration 3 §2.2).
use super::modes::{compile, Shown};
use super::{find, host, present, VIEWPORT};
use exact_core_engine::CoreEngine;
use exact_engine_api::{Engine, Event, Verdict, Viewport};
use exact_scene::{Snapshot, TextLineInk};

const PAGE: &str = r##"theme
  accent="light-dark(#245c46, #8fd6b5)"

component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      button "Next" press=next testId="next"
      text testId="green" text-decoration="underline #00ff00":
        text "before" testId="plain" color="#000000"
        text "link" testId="link" text-decoration="underline"
        text "struck" testId="struck" text-decoration="line-through #ff0000"
        text "quiet" testId="none" text-decoration="none"
      text "token" testId="token" text-decoration="accent underline"
      text "unlined" testId="unlined" text-decoration-color="#ff0000"
      text "state" testId="state" text-decoration-line=(step < 3 ? "underline line-through" : "none") text-decoration-color=(step == 0 ? "#0000ff" : step == 1 ? "currentcolor" : "accent")
"##;

fn inks(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> [Option<[u32; 2]>; 2] {
    let node = find(engine, id).unwrap();
    let Some((row, _)) = scene.row::<TextLineInk>(node) else {
        return [None; 2];
    };
    [
        (row.lines & 1 != 0).then_some([row.underline_light, row.underline_dark]),
        (row.lines & 2 != 0).then_some([row.through_light, row.through_dark]),
    ]
}

#[test]
fn each_line_has_the_colour_of_the_box_that_draws_it() {
    let plan = contract::compile(PAGE).unwrap();
    let mut engine = CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    const GREEN: Option<[u32; 2]> = Some([0x00ff00ff; 2]);
    const TOKEN: Option<[u32; 2]> = Some([0x245c46ff, 0x8fd6b5ff]);
    for (id, lines) in [
        ("green", [GREEN, None]),
        ("plain", [GREEN, None]),
        ("link", [None; 2]),
        ("struck", [GREEN, Some([0xff0000ff; 2])]),
        ("none", [GREEN, None]),
        ("token", [TOKEN, None]),
        ("unlined", [None; 2]),
    ] {
        assert_eq!(inks(&mut engine, &scene, id), lines, "{id}");
    }
    assert_eq!(
        inks(&mut engine, &scene, "state"),
        [Some([0x0000ffff; 2]); 2]
    );
    for lines in [[None; 2], [TOKEN; 2], [None; 2]] {
        let node = find(&mut engine, "next").unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(&mut engine, &mut scene);
        assert_eq!(inks(&mut engine, &scene, "state"), lines);
    }
}

// The hosts that show UIKit or AppKit views have no distance for a line.
#[cfg(not(exact_native))]
fn offset(app: &mut Shown, id: &str) -> Option<f32> {
    let node = app.node(id);
    let (row, _) = app.scene.row::<TextLineInk>(node)?;
    (row.lines & 4 != 0).then_some(row.underline_offset)
}

#[cfg(not(exact_native))]
#[test]
fn an_underline_has_the_distance_that_the_box_drawing_it_gives() {
    let plan = contract::compile(
        r##"component App:
  state step = 0
  state far = "auto"
  action next:
    far = step == 0 ? "0.5em" : "-10%"
    step = step + 1
  view:
    column text-underline-offset="10%" font-size=20:
      button "Next" press=next testId="next"
      text "share" testId="share" text-decoration="underline" font-size=30
      text testId="outer" text-decoration="underline" text-underline-offset="0.25em":
        text "small" testId="small" font-size=10 text-underline-offset=9
        text "link" testId="link" font-size=10 text-decoration="underline"
      text "auto" testId="auto" text-decoration="underline" text-underline-offset="auto"
      text "struck" testId="struck" text-decoration="line-through"
      text "sum" testId="sum" text-decoration="underline" text-underline-offset="calc(10% - 3px)"
      text "arm" testId="arm" text-decoration="underline" text-underline-offset=(step == 0 ? 3 : "auto")
      text "open" testId="open" text-decoration="underline" text-underline-offset=far
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    for (id, wanted) in [
        // An inherited percentage is of each box's own size, and an inherited `em` is a length.
        ("share", Some(3.)),
        ("outer", Some(5.)),
        ("small", Some(5.)),
        ("link", Some(5.)),
        ("auto", None),
        ("struck", None),
        ("sum", Some(-1.)),
        ("arm", Some(3.)),
        ("open", None),
    ] {
        assert_eq!(offset(&mut app, id), wanted, "{id}");
    }
    for (arm, open) in [(None, Some(10.)), (None, Some(-2.))] {
        assert!(app.press("next"));
        assert_eq!(
            [offset(&mut app, "arm"), offset(&mut app, "open")],
            [arm, open]
        );
    }
}

#[cfg(not(exact_native))]
#[test]
fn an_underline_distance_can_be_a_calculation() {
    let plan = contract::compile(
        r##"component App:
  view:
    column font-size=20 text-underline-offset="max(1px, 10%)":
      text "width" testId="width" text-decoration="underline" text-underline-offset="1vw"
      text "lift" testId="lift" text-decoration="underline" text-underline-offset="min(-4px, 1vw)"
      text "cap" testId="cap" text-decoration="underline" text-underline-offset="clamp(1px, 1rem, 9px)"
      text "third" testId="third" text-decoration="underline" text-underline-offset="calc(10% - 0.3px)"
      text "share" testId="share" text-decoration="underline" font-size=30
      text testId="outer" text-decoration="underline" text-underline-offset="2vw":
        text "small" testId="small" font-size=10
        text "inner" testId="inner" text-decoration="underline" text-underline-offset="6px"
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    for (width, font) in [(VIEWPORT.width, 16.), (200., 4.)] {
        let next = Viewport {
            width,
            font,
            ..VIEWPORT
        };
        assert_eq!(app.engine.resize(next), Verdict::Accepted);
        app.take();
        for (id, wanted) in [
            ("width", width / 100.),
            ("lift", -4.),
            ("cap", font.min(9.)),
            ("third", 1.7),
            // A percentage in an inherited calculation is of each box's own size.
            ("share", 3.),
            ("outer", width / 50.),
            ("small", width / 50.),
            // A row holds one underline, that of the innermost box.
            ("inner", 6.),
        ] {
            let at = offset(&mut app, id).unwrap();
            assert!((at - wanted).abs() < 1e-5, "{id}: {at} for {wanted}");
        }
    }
}

#[test]
fn a_line_keeps_the_mode_of_the_box_that_draws_it_and_follows_a_dial() {
    let design = "forma lines

dials
  hue: number = 0  in 0..360  step=1  runtime

axes
  tone = calm | loud

theme
  moded = #112233
    when tone=loud: light-dark(#445566, #778899)
  dialled = light-dark(oklch(0.5 0.1 hue), #010203)
";
    let source = r##"component App:
  action loud:
    setMode("tone", "loud")
  action turn:
    setDial("hue", 120)
  view:
    column:
      button "Loud" press=loud testId="loud"
      button "Turn" press=turn testId="turn"
      text testId="outer" text-decoration="underline moded":
        text "inner" testId="inner" -exact-mode="tone=loud"
        text "own" testId="own" -exact-mode="tone=loud" text-decoration="line-through moded"
      text testId="dialled" text-decoration="underline dialled":
        text "within" testId="within"
"##;
    let mut app = Shown::open(&compile(design, source));
    let lines = |app: &mut Shown, id: &str| {
        let Shown { engine, scene } = app;
        inks(engine, scene, id)
    };
    let (calm, loud) = (Some([0x112233ff; 2]), Some([0x445566ff, 0x778899ff]));
    assert_eq!(lines(&mut app, "outer"), [calm, None]);
    assert_eq!(lines(&mut app, "inner"), [calm, None]);
    assert_eq!(lines(&mut app, "own"), [calm, loud]);
    assert!(app.press("loud"));
    assert_eq!(lines(&mut app, "inner"), [loud, None]);
    assert_eq!(lines(&mut app, "own"), [loud, loud]);

    let before = lines(&mut app, "dialled");
    assert!(app.press("turn"));
    let after = lines(&mut app, "dialled");
    let [[was, dark], [is, still]] = [before, after].map(|lines| lines[0].unwrap());
    assert_ne!(was, is);
    assert_eq!([dark, still], [0x010203ff; 2]);
    assert_eq!(lines(&mut app, "within"), after);
}

#[test]
fn a_text_says_that_its_underline_lies_over_that_of_a_box_around_it() {
    let plan = contract::compile(
        r##"component App:
  state lined = true
  action toggle:
    lined = !lined
  view:
    column text-decoration=(lined ? "underline" : "none"):
      button "Toggle" press=toggle testId="toggle"
      text "plain" testId="plain"
      text testId="outer" text-decoration="underline":
        text "inner" testId="inner" text-decoration="underline"
        text "struck" testId="struck" text-decoration="line-through"
      text "apart" testId="apart" position="absolute" text-decoration="underline"
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    let again = |app: &mut Shown, id: &str| {
        let node = app.node(id);
        let row = app.scene.row::<TextLineInk>(node);
        row.is_some_and(|(row, _)| row.lines & 8 != 0)
    };
    let lines =
        |app: &mut Shown| ["plain", "outer", "inner", "struck", "apart"].map(|id| again(app, id));
    assert_eq!(lines(&mut app), [false, true, true, false, false]);
    assert!(app.press("toggle"));
    assert_eq!(lines(&mut app), [false, false, true, false, false]);
    assert!(app.press("toggle"));
    assert_eq!(lines(&mut app), [false, true, true, false, false]);
}

#[test]
fn a_box_out_of_the_flow_of_an_underlined_one_says_that_it_shows_its_own_line_alone() {
    let plan = contract::compile(
        r##"component App:
  state off = true
  action toggle:
    off = !off
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      column position="relative" text-decoration="underline":
        text "a" testId="absolute" position=(off ? "absolute" : "relative") text-decoration="underline"
        text testId="outer" position="absolute" text-decoration="underline":
          text "b" testId="inside"
          text "c" testId="again" text-decoration="underline"
        text "d" testId="bare" position="absolute"
      text "e" testId="alone" position="absolute" text-decoration="underline"
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    let start = |app: &mut Shown| {
        ["absolute", "outer", "inside", "again", "bare", "alone"].map(|id| {
            let node = app.node(id);
            let row = app.scene.row::<TextLineInk>(node);
            row.map_or(0, |(row, _)| row.lines)
        })
    };
    assert_eq!(start(&mut app), [16, 16, 0, 8, 0, 0]);
    assert!(app.press("toggle"));
    assert_eq!(start(&mut app), [8, 16, 0, 8, 0, 0]);
    assert!(app.press("toggle"));
    assert_eq!(start(&mut app), [16, 16, 0, 8, 0, 0]);
}

#[test]
#[cfg(any(exact_text_line_ink, not(exact_native)))]
fn boxes_keep_the_underline_owner_across_wrappers_and_out_of_flow_children() {
    use exact_scene::{Font, TextColour};
    let plan = contract::compile(
        r##"component App:
  view:
    column testId="box" font-size=48 font-family="serif" font-style="italic" font-weight=700 color="#00ff00" text-decoration="underline" text-underline-offset=4:
      column testId="wrap" position="relative":
        text "Small" testId="small" font-size=20 color="#000000" text-decoration="underline #0000ff" text-underline-offset=10
        text "Apart" testId="apart" position="absolute"
      button testId="button" text-decoration="underline #ff0000" text-underline-offset=6:
        text "Caption" text-decoration="underline"
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    let [owner, wrapper, inner, apart, button] =
        ["box", "wrap", "small", "apart", "button"].map(|id| app.node(id));
    let scene = &app.scene;
    assert_eq!(scene.row::<Font>(owner).unwrap().0.size, 48.);
    assert_eq!(scene.row::<TextColour>(owner).unwrap().0.light, 0x00ff00ff);
    let line = |id| {
        scene
            .row::<TextLineInk>(id)
            .map(|(row, _)| (row.lines, row.underline_offset))
    };
    assert_eq!(line(owner), Some((4, 4.)));
    assert_eq!(line(inner), Some((13, 10.)));
    assert_eq!(line(button), Some((13, 6.)));
    assert_eq!(line(apart), None);
    assert_eq!(line(wrapper), Some((4, 4.)));
    #[cfg(exact_typography)]
    {
        let face = |id| {
            let (row, _) = scene.row::<exact_scene::TextStyle>(id).unwrap();
            (row.family, row.weight, row.slant)
        };
        let (family, weight, slant) = face(inner);
        assert_ne!(family, 0);
        assert_eq!((weight, slant), (700, 1));
        assert_eq!(face(owner), face(inner));
        let underlined = |id| {
            scene
                .row::<exact_scene::TextStyle>(id)
                .is_some_and(|(row, _)| row.decoration & 1 != 0)
        };
        assert!(underlined(owner) && underlined(wrapper) && underlined(button));
        assert!(!underlined(apart));
    }
}

#[test]
fn strike_and_underline_owners_are_independent() {
    let plan = contract::compile(
        r##"component App:
  view:
    column testId="owner" font-size=48 color="#00ff00" text-decoration="line-through":
      text testId="under" text-decoration="underline":
        text "first" testId="first" text-decoration="line-through"
        text "second" testId="second" text-decoration="underline"
      text "apart" testId="apart" position="absolute" text-decoration="line-through"
"##,
    )
    .unwrap();
    let mut app = Shown::open(&plan);
    let owner = app.node("owner");
    let starts = ["under", "first", "second", "apart"].map(|id| {
        let node = app.node(id);
        app.scene
            .row::<TextLineInk>(node)
            .map_or(0, |(row, _)| row.lines)
    });
    assert_eq!(starts, [0, 32, 8, 64]);
    assert_eq!(
        app.scene.row::<exact_scene::Font>(owner).unwrap().0.size,
        48.
    );
    assert_eq!(
        app.scene
            .row::<exact_scene::TextColour>(owner)
            .unwrap()
            .0
            .light,
        0x00ff00ff
    );
}
