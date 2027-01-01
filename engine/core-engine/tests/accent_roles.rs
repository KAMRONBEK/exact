//! A colour role that follows `accent-color`, where the scene carries pairs (LLP 1172.023.000).

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::{native_tables::NativeTables, Links, StyleColumn};
use exact_engine_api::{Answered, Engine, Event, Question, StyledPlatform, Verdict, Viewport};
use exact_scene::{Acknowledgement, Metrics, Paint, Snapshot, TextColour};
use std::collections::BTreeSet;

struct Grid;
impl StyledPlatform for Grid {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40., 20., 15.)
    }
}

const APP: &str = r##"component App:
  state tint = "#8844cc"
  state title = "Board"
  action recolour:
    tint = "light-dark(#117733, #55dd88)"
  action reset:
    tint = "auto"
  action rename:
    title = "Boards"
  view:
    main:
      button "Colour" testId="recolour" press=recolour
      button "Reset" testId="reset" press=reset
      button "Rename" testId="rename" press=rename
      text "Outside" testId="outside" color="AccentColor"
      view testId="outside-fill" height=20 background-color="AccentColor"
      column accent-color=tint:
        text title testId="text" color="AccentColor" -webkit-text-stroke="2px"
        text "Linked" testId="link" color="LinkText"
        text "On" testId="ink" color="AccentColorText"
        view testId="fill" height=20 background-color="AccentColor"
        view testId="wash" height=20 background-color="Highlight"
        view testId="edge" height=20 border-width=2 border-style="solid" border-color="AccentColor"
        text "Edge" testId="current" color="AccentColor" border-bottom-width=1 border-bottom-style="solid"
        text "Red" testId="fixed" color="#ff0000"
        column color="AccentColor":
          text "Below" testId="inherited"
          column accent-color="#cc4411":
            text "Nested" testId="nested"
            view testId="nested-fill" height=20 background-color="AccentColor"
        column accent-color="auto":
          text "Auto" testId="auto" color="AccentColor"
"##;

const SYSTEM: [u32; 2] = [0x0088ffff, 0x0091ffff];
/// AppKit draws a link and a selection in system colours of their own, not in the tint.
const APPKIT: bool = cfg!(exact_host_appkit);
fn background(role: u32, pair: [u32; 2]) -> [u32; 2] {
    if APPKIT {
        [role << 8, 0]
    } else {
        pair
    }
}

fn open(app: &str) -> (CoreEngine, Snapshot) {
    open_plan(contract::compile(app).unwrap())
}

fn open_plan(plan: exact_plan::Plan) -> (CoreEngine, Snapshot) {
    let inputs = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        platform: Box::new(Grid),
        column: if APPKIT {
            StyleColumn::Web
        } else {
            StyleColumn::Ios
        },
    };
    let links = if APPKIT {
        exact_core_link::apple_development(true, true)
    } else {
        Links {
            native: Some(&NativeTables::UIKIT_TEST),
            ..exact_core_link::dynamic_images(StyleColumn::Ios)
        }
    };
    let mut engine = CoreEngine::product(plan, 1, inputs, links).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync(&mut engine, &mut scene);
    (engine, scene)
}

/// Applies the next revision and answers how many nodes it paints again.
fn sync(engine: &mut CoreEngine, scene: &mut Snapshot) -> usize {
    let revision = engine.take_revision().unwrap().unwrap();
    let header = &revision.header;
    let ack = Acknowledgement::new(header.session, header.revision, header.generation);
    scene.apply(&revision).unwrap();
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let texts = revision.colours.iter().map(|row| row.node);
    let boxes = revision.paints.iter().map(|row| row.node);
    texts.chain(boxes).collect::<BTreeSet<_>>().len()
}

fn node(engine: &mut CoreEngine, id: &str) -> u32 {
    let find = Question::Find { test_id: id.into() };
    match engine.sync(find).unwrap() {
        Answered::Node(Some(node)) => node,
        _ => panic!("no node has the test id {id}"),
    }
}

fn press(engine: &mut CoreEngine, scene: &mut Snapshot, id: &str) -> usize {
    let node = node(engine, id);
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    sync(engine, scene)
}

fn text(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> [u32; 2] {
    let row = scene.row::<TextColour>(node(engine, id)).unwrap().0;
    [row.light, row.dark]
}

fn paint(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> Paint {
    scene.row::<Paint>(node(engine, id)).unwrap().0
}

fn fill(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> [u32; 2] {
    let row = paint(engine, scene, id);
    [row.background_light, row.background_dark]
}

/// Every paint that follows the accent of the outer scope, and those that must not.
fn check(engine: &mut CoreEngine, scene: &Snapshot, accent: [u32; 2], ink: [u32; 2]) {
    for id in ["text", "current", "inherited"] {
        assert_eq!(text(engine, scene, id), accent, "{id}");
    }
    let stroke = scene
        .row::<exact_scene::TextStroke>(node(engine, "text"))
        .unwrap()
        .0;
    assert_eq!([stroke.light, stroke.dark], accent);
    let tint = if APPKIT { SYSTEM } else { accent };
    assert_eq!(text(engine, scene, "link"), tint);
    assert_eq!(text(engine, scene, "ink"), ink);
    assert_eq!(
        fill(engine, scene, "fill"),
        if accent == SYSTEM {
            background(7, SYSTEM)
        } else {
            accent
        }
    );
    let share = tint.map(|c| c & !255 | 51);
    assert_eq!(fill(engine, scene, "wash"), background(5, share));
    let edge = paint(engine, scene, "edge");
    for side in [
        [edge.top_light, edge.top_dark],
        [edge.right_light, edge.right_dark],
        [edge.bottom_light, edge.bottom_dark],
        [edge.left_light, edge.left_dark],
    ] {
        assert_eq!(side, accent);
    }
    let current = paint(engine, scene, "current");
    assert_eq!([current.bottom_light, current.bottom_dark], accent);
    assert_eq!(text(engine, scene, "fixed"), [0xff0000ff; 2]);
    assert_eq!(text(engine, scene, "nested"), [0xcc4411ff; 2]);
    assert_eq!(fill(engine, scene, "nested-fill"), [0xcc4411ff; 2]);
    for id in ["outside", "auto"] {
        assert_eq!(text(engine, scene, id), SYSTEM, "{id}");
    }
    assert_eq!(fill(engine, scene, "outside-fill"), background(7, SYSTEM));
}

#[test]
fn every_colour_in_an_accent_takes_it_and_follows_its_change() {
    let (mut engine, mut scene) = open(APP);
    let (black, white) = (0x000000ff, 0xffffffff);
    check(&mut engine, &scene, [0x8844ccff; 2], [white; 2]);
    // The paints that follow the scope, and no other.
    let named = press(&mut engine, &mut scene, "recolour");
    check(
        &mut engine,
        &scene,
        [0x117733ff, 0x55dd88ff],
        [white, black],
    );
    assert_eq!(named, if APPKIT { 6 } else { 8 });
    // A change of another property in the scope leaves the other rows alone.
    assert_eq!(press(&mut engine, &mut scene, "rename"), 0);
    check(
        &mut engine,
        &scene,
        [0x117733ff, 0x55dd88ff],
        [white, black],
    );
    press(&mut engine, &mut scene, "reset");
    check(&mut engine, &scene, SYSTEM, [white; 2]);
}

/// An app that sets no `accent-color` keeps the pairs of the platform.
#[test]
fn a_role_outside_every_accent_keeps_its_own_pair() {
    let app = APP
        .replace(" accent-color=tint", "")
        .replace(" accent-color=\"#cc4411\"", "")
        .replace(" accent-color=\"auto\"", "");
    let (mut engine, scene) = open(&app);
    for id in ["text", "link", "nested", "auto", "outside"] {
        assert_eq!(text(&mut engine, &scene, id), SYSTEM, "{id}");
    }
    assert_eq!(text(&mut engine, &scene, "ink"), [0xffffffff; 2]);
    assert_eq!(fill(&mut engine, &scene, "fill"), background(7, SYSTEM));
    let share = SYSTEM.map(|c| c & !255 | 51);
    assert_eq!(fill(&mut engine, &scene, "wash"), background(5, share));
}

#[test]
fn only_the_mode_that_selects_a_role_tracks_the_tint() {
    let dir = tempfile::tempdir().unwrap();
    let design = "forma modes\n\naxes\n  look = plain | tinted\n\ntheme\n  brand = #112233\n    when look=tinted: AccentColor\n";
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    let source = r##"component App:
  state tint = "#8844cc"
  action tinted:
    setMode("look", "tinted")
  action plain:
    setMode("look", "plain")
  action recolour:
    tint = "#cc5500"
  action reset:
    tint = "auto"
  view:
    main accent-color=tint:
      button "Tinted" testId="tinted" press=tinted
      button "Plain" testId="plain" press=plain
      button "Recolour" testId="recolour" press=recolour
      button "Reset" testId="reset" press=reset
      text "Direct" testId="direct" color="AccentColor"
      text "Inside" testId="text" color="brand"
      view testId="fill" height=20 background-color="brand"
"##;
    std::fs::write(&app, source).unwrap();
    let (mut engine, mut scene) = open_plan(contract::compile_path(&app).unwrap());
    let literal = [0x112233ff; 2];
    let purple = [0x8844ccff; 2];
    let orange = [0xcc5500ff; 2];
    for (action, accent, expected) in [
        ("", purple, literal),
        ("tinted", purple, purple),
        ("recolour", orange, orange),
        ("plain", orange, literal),
        ("reset", SYSTEM, literal),
        ("tinted", SYSTEM, SYSTEM),
    ] {
        if !action.is_empty() {
            press(&mut engine, &mut scene, action);
        }
        assert_eq!(text(&mut engine, &scene, "direct"), accent, "{action}");
        assert_eq!(text(&mut engine, &scene, "text"), expected, "{action}");
        let panel = if expected == SYSTEM {
            background(7, SYSTEM)
        } else {
            expected
        };
        assert_eq!(fill(&mut engine, &scene, "fill"), panel, "{action}");
    }
}

/// An `accent-color` that names a token takes the token's colour in the mode in force.
#[test]
fn a_mode_changes_the_accent_around_a_role() {
    let dir = tempfile::tempdir().unwrap();
    let design = "forma modes\n\naxes\n  look = plain | warm\n\ntheme\n  brand = #112233\n    when look=warm: #cc5500\n";
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    let source = r#"component App:
  action warm:
    setMode("look", "warm")
  view:
    main:
      button "Warm" testId="warm" press=warm
      text "Outside" testId="outside" color="AccentColor"
      column accent-color="brand":
        text "Inside" testId="text" color="AccentColor"
        view testId="fill" height=20 background-color="AccentColor"
"#;
    std::fs::write(&app, source).unwrap();
    let (mut engine, mut scene) = open_plan(contract::compile_path(&app).unwrap());
    for (mode, accent) in [("plain", [0x112233ff; 2]), ("warm", [0xcc5500ff; 2])] {
        if mode == "warm" {
            press(&mut engine, &mut scene, "warm");
        }
        assert_eq!(text(&mut engine, &scene, "text"), accent, "{mode}");
        assert_eq!(fill(&mut engine, &scene, "fill"), accent, "{mode}");
        assert_eq!(text(&mut engine, &scene, "outside"), SYSTEM, "{mode}");
    }
}

/// The colour that a design gives `AccentColor` stands outside every scope, and a scope wins.
#[test]
fn the_accent_of_a_design_yields_to_a_scope() {
    let app = format!("theme:\n  AccentColor=\"#aa5500\"\n\n{APP}").replace(
        "\"Red\" testId=\"fixed\" color=\"#ff0000\"",
        "\"Own\" testId=\"fixed\" color=\"#aa5500ff\"",
    );
    let (mut engine, mut scene) = open(&app);
    let design = [0xaa5500ff; 2];
    for (id, colour) in [
        ("outside", design),
        ("text", [0x8844ccff; 2]),
        ("nested", [0xcc4411ff; 2]),
    ] {
        assert_eq!(text(&mut engine, &scene, id), colour, "{id}");
        let id = if id == "text" {
            "fill"
        } else {
            &format!("{id}-fill")
        };
        assert_eq!(fill(&mut engine, &scene, id), colour, "{id}");
    }
    assert_eq!(text(&mut engine, &scene, "auto"), design);
    press(&mut engine, &mut scene, "reset");
    assert_eq!(text(&mut engine, &scene, "text"), design);
    press(&mut engine, &mut scene, "recolour");
    assert_eq!(text(&mut engine, &scene, "text"), [0x117733ff, 0x55dd88ff]);
    // A colour that the app writes itself stays, though the design has the same one.
    assert_eq!(text(&mut engine, &scene, "fixed"), design);
}

/// Without an `accent-color` of its own, an element is in the accent around it again.
#[test]
fn a_cleared_accent_gives_the_outer_one_back() {
    let app = r##"component App:
  state on = true
  action turn:
    on = !on
  view:
    main accent-color="#117733":
      button "Turn" testId="turn" press=turn
      column accent-color=(on ? "#8844cc" : none):
        text "Inside" testId="text" color="AccentColor"
        view testId="fill" height=20 background-color="AccentColor"
"##;
    let (mut engine, mut scene) = open(app);
    for accent in [0x8844ccff, 0x117733ff, 0x8844ccff] {
        assert_eq!(text(&mut engine, &scene, "text"), [accent; 2]);
        assert_eq!(fill(&mut engine, &scene, "fill"), [accent; 2]);
        press(&mut engine, &mut scene, "turn");
    }
}

/// The app writes the colour that its design gives `AccentColor`, in each row of a list.
#[test]
fn a_row_keeps_a_colour_that_the_accent_of_a_design_has_too() {
    let app = r##"theme:
  AccentColor="light-dark(#aa5500, #ffaa33)"

component App:
  state rows = [1, 2]
  view:
    main accent-color="#8844cc":
      for row in rows key=row:
        column:
          text "Own" testId=`fixed-${row}` color="light-dark(#aa5500, #ffaa33)"
          text "Role" testId=`accent-${row}` color="AccentColor"
"##;
    let (mut engine, scene) = open(app);
    for row in [1, 2] {
        let fixed = text(&mut engine, &scene, &format!("fixed-{row}"));
        assert_eq!(fixed, [0xaa5500ff, 0xffaa33ff], "{row}");
        let accent = text(&mut engine, &scene, &format!("accent-{row}"));
        assert_eq!(accent, [0x8844ccff; 2], "{row}");
    }
}

#[cfg(exact_canvas_images)]
#[test]
fn a_symbol_draws_in_the_tint_of_its_view_and_a_picture_in_a_pair() {
    use exact_scene::ImageStyle;
    let app = r##"component App:
  view:
    main accent-color="#8844cc":
      image "symbol:sf/star" testId="symbol" color="AccentColor"
      image "symbol:sf/star" testId="link" color="LinkText"
      image "symbol:sf/star" testId="fixed" color="#cc4411"
"##;
    let (mut engine, scene) = open(app);
    let mut style = |id| {
        let node = node(&mut engine, id);
        let row = scene.row::<ImageStyle>(node).unwrap().0;
        (row.symbol_ink != 0, row.tint, row.light)
    };
    if APPKIT {
        assert_eq!(style("symbol"), (false, 1, 0x8844ccff));
        assert_eq!(style("link"), (false, 1, SYSTEM[0]));
    } else {
        assert_eq!(style("symbol"), (true, 0, 0));
        assert_eq!(style("link"), (false, 1, 0x8844ccff));
    }
    assert_eq!(style("fixed"), (false, 1, 0xcc4411ff));
}

#[cfg(exact_vectors)]
#[test]
fn a_drawing_takes_the_accent_in_its_own_and_its_inherited_paint() {
    use exact_scene::VectorPaint;
    let app = r##"component App:
  state tint = "#8844cc"
  action recolour:
    tint = "#117733"
  view:
    main:
      button "Colour" testId="recolour" press=recolour
      column accent-color=tint:
        svg width=24 height=24 viewBox="0 0 24 24" color="AccentColor" fill="AccentColor" testId="drawing":
          rect testId="own" x=0 y=0 width=8 height=8 fill="AccentColorText" stroke="currentColor"
          rect testId="inherited" x=8 y=0 width=8 height=8
          rect testId="fixed" x=16 y=0 width=8 height=8 fill="#cc4411"
"##;
    let (mut engine, mut scene) = open(app);
    for accent in [0x8844ccff_u32, 0x117733ff] {
        if accent == 0x117733ff {
            press(&mut engine, &mut scene, "recolour");
        }
        let mut row = |id| {
            let node = node(&mut engine, id);
            let row = scene.row::<VectorPaint>(node).unwrap().0;
            [
                (row.current, row.light),
                (row.fill, row.fill_light),
                (row.stroke, row.stroke_light),
            ]
        };
        assert_eq!(row("own"), [(1, accent), (1, 0xffffffff), (1, accent)]);
        assert_eq!(row("inherited")[1], (1, accent));
        assert_eq!(row("fixed")[1], (1, 0xcc4411ff));
    }
}

const HUES: &str = r##"component App:
  state picked = 0
  action pick(value: number):
    picked = value
    setDial("hue", value)
  view:
    main testId="page":
      button "100" testId="100" press=pick(100)
      button "270" testId="270" press=pick(270)
      input type="checkbox" checked=true aria-label="On" testId="box"
      text "Outside" testId="text" color="AccentColor"
      text "On" testId="ink" color="AccentColorText"
      view testId="fill" height=20 background-color="AccentColor"
      view testId="edge" height=20 border-width=2 border-style="solid" border-color="AccentColor"
      view testId="same" height=20 background-color="same"
      view testId="shadow" height=20 box-shadow="0 1px 2px AccentColor"
      column testId="own" accent-color="#cc4411":
        text "Own" testId="own-text" color="AccentColor"
        column testId="auto" accent-color="AUTO":
          text "Auto" testId="auto-text" color="AccentColor"
          view testId="auto-fill" height=20 background-color="AccentColor"
"##;

/// `HUES` with a design. The first page has a dial, and the second one the accent at `hue` as
/// two fixed colours, which its root and its `auto` name.
fn hues(view: &str, hue: Option<f64>) -> exact_plan::Plan {
    let (dial, accent) = match hue {
        None => (
            "runtime",
            "light-dark(oklch(0.565 0.15 hue), oklch(0.8 0.15 hue))".to_owned(),
        ),
        Some(_) => ("", {
            let [light, dark] = hued(hue.unwrap()).map(|c| format!("#{c:08x}"));
            format!("light-dark({light}, {dark})")
        }),
    };
    let design = format!(
        "forma accent\n\ndials\n  hue: number = 295  in 0..360  step=1  {dial}\n\ntheme\n  AccentColor = {accent}\n  other = oklch(0.5 0.1 hue)\n  same = AccentColor\n"
    );
    let source = match hue {
        None => view.replace("AUTO", "auto"),
        Some(_) => view
            .replace("AUTO", &accent)
            .replace(
                "main testId",
                &format!("main accent-color=\"{accent}\" testId"),
            )
            .replace("    setDial(\"hue\", value)\n", ""),
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    contract::compile_path(&app).unwrap()
}

/// The accent at `hue`, from the formula written out by hand.
fn hued(hue: f64) -> [u32; 2] {
    [(0.565, 0.15), (0.8, 0.15)].map(|(l, c)| {
        let colour = exact_color::Wide::new(exact_color::Space::Oklch, [l, c, hue], 1.);
        colour.srgb8().packed()
    })
}

/// `auto` under another accent goes back to the design's at the hue in force.
#[test]
fn an_accent_that_follows_a_dial_moves_every_control_and_colour() {
    let (mut engine, mut scene) = open_plan(hues(HUES, None));
    for hue in [295., 100., 270.] {
        if hue != 295. {
            press(&mut engine, &mut scene, &hue.to_string());
        }
        let accent = hued(hue);
        for id in ["text", "auto-text"] {
            assert_eq!(text(&mut engine, &scene, id), accent, "{id} {hue}");
        }
        for id in ["fill", "same", "auto-fill"] {
            assert_eq!(fill(&mut engine, &scene, id), accent, "{id} {hue}");
        }
        assert_eq!(text(&mut engine, &scene, "own-text"), [0xcc4411ff; 2]);
        // The rest of the scene is the one of a design with these two colours.
        let (_, twin) = open_plan(hues(HUES, Some(hue)));
        let [ours, theirs] = [&scene, &twin].map(|scene| format!("{:#?}", scene.tables()));
        let lines = ours.lines().zip(theirs.lines());
        let differ: Vec<_> = lines.filter(|(a, b)| a != b).take(9).collect();
        assert!(differ.is_empty(), "{hue}: {differ:#?}");
    }
}

/// `AccentColorText` is black or white, whichever has more contrast with the accent of the hue.
#[test]
fn the_ink_on_an_accent_follows_its_hue() {
    let luminance = |colour: u32| {
        let [r, g, b, _] = colour.to_be_bytes().map(|v| {
            let v = f64::from(v) / 255.;
            match v <= 0.04045 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (mut engine, mut scene) = open_plan(hues(HUES, None));
    let mut inks = Vec::new();
    for hue in [100., 270.] {
        press(&mut engine, &mut scene, &hue.to_string());
        let ink = text(&mut engine, &scene, "ink");
        let expected = hued(hue).map(|accent| {
            let y = luminance(accent) + 0.05;
            if y / 0.05 >= 1.05 / y {
                0x000000ff
            } else {
                0xffffffff_u32
            }
        });
        assert_eq!(ink, expected, "{hue}");
        inks.push(ink);
    }
    assert_ne!(
        inks[0], inks[1],
        "the light accent is on both sides of the change"
    );
}

#[test]
fn clearing_the_root_accent_restores_the_current_hue() {
    for reset in [r#""auto""#, r#""inherit""#, r#""unset""#, "none"] {
        let view = HUES.replace(
            "main testId",
            &format!(r##"main accent-color=(picked == 0 ? "#e0218a" : {reset}) testId"##),
        );
        let (mut engine, mut scene) = open_plan(hues(&view, None));
        assert_eq!(text(&mut engine, &scene, "text"), [0xe0218aff; 2]);
        assert_eq!(text(&mut engine, &scene, "auto-text"), hued(295.));
        press(&mut engine, &mut scene, "100");
        assert_eq!(text(&mut engine, &scene, "text"), hued(100.), "{reset}");
        press(&mut engine, &mut scene, "270");
        assert_eq!(text(&mut engine, &scene, "text"), hued(270.), "{reset}");
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn appkit_pair_consumers_keep_both_backgrounds() {
    let (mut engine, scene) = open(
        r#"component App:
  view:
    column:
      scroll testId="scroll" background-color="-exact-system-green" height=50:
        text "Row"
      text:
        text "Read"
        text "More" testId="pill" background-color="-exact-system-green"
      list height=120:
        section:
          header position="sticky" top=0 testId="header" background-color="-exact-system-green":
            text "Section"
          text "Item"
"#,
    );
    let pairs = ["scroll", "pill", "header"].map(|id| fill(&mut engine, &scene, id));
    assert_eq!(pairs, [[0x34c759ff, 0x30d158ff]; 3]);
}

#[cfg(exact_host_appkit)]
#[test]
fn appkit_text_sharing_a_drawing_colour_keeps_its_ink() {
    let (mut engine, scene) = open(
        r#"component App:
  state on = true
  view:
    column:
      text "Green" testId="name" color=(on ? "-exact-system-green" : "AccentColor")
      svg width=20 height=20 testId="drawing" color=(on ? "-exact-system-green" : "AccentColor"):
        rect width=20 height=20 fill="currentColor"
"#,
    );
    assert_eq!(text(&mut engine, &scene, "name"), [0x34c759ff, 0x30d158ff]);
    #[cfg(exact_vectors)]
    {
        let drawing = node(&mut engine, "drawing");
        let row = scene.row::<exact_scene::VectorPaint>(drawing).unwrap().0;
        assert_eq!((row.current, row.light), (2, 34));
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn unscoped_appkit_background_with_a_sibling_scope() {
    let (mut engine, scene) = open(APP);
    assert_eq!(
        fill(&mut engine, &scene, "outside-fill"),
        background(7, SYSTEM)
    );
}

#[test]
fn a_repeated_headers_enum_field_selects_both_colours_of_its_token() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.forma"), "forma board\ntheme\n  warning.main = light-dark(#9e5209, #fb9d59)\n  info.main = light-dark(#0288d1, #4fc3f7)\n").unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, r#"enum Ink = "warning.main" | "info.main"
type Lane = { title: string, ink: Ink }
component App:
  view:
    column:
      for lane in [Lane(title="Waiting", ink="warning.main"), Lane(title="Active", ink="info.main")] key=lane.title:
        Header(lane=lane)
component Header(lane: Lane):
  view:
    text lane.title color=lane.ink testId=lane.title
"#).unwrap();
    let (mut engine, scene) = open_plan(contract::compile_path(&app).unwrap());
    assert_eq!(
        text(&mut engine, &scene, "Waiting"),
        [0x9e5209ff, 0xfb9d59ff]
    );
    assert_eq!(
        text(&mut engine, &scene, "Active"),
        [0x0288d1ff, 0x4fc3f7ff]
    );
}
