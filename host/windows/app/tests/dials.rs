//! A dial of the design recolours the window while the app runs (LLP 1172.020).
#[cfg(feature = "standard")]
mod support;
use exact_plan::Plan;
use exact_windows::Display;
use exact_windows_api::App;
#[cfg(feature = "standard")]
use {exact_windows_app::Standard, std::path::Path, support::*};

const DESIGN: &str = "forma dials

dials
  hue: number = 295  in 0..360  step=1  runtime persist

theme
  surface.page = light-dark(oklch(0.985 0.005 hue), oklch(0.17 0.015 hue))
  hint = light-dark(oklch(0.17 0.015 hue), oklch(0.985 0.005 hue))
  brand.ink = light-dark(oklch(0.54 calc(0.11 + 0.1 * pow(max(0, cos((hue - 295) * 1deg)), 3)) hue), oklch(0.8 0.15 hue))
  AccentColor = light-dark(oklch(0.565 0.15 hue), oklch(0.8 0.15 hue))
";

#[cfg(feature = "standard")]
/// The middle of the slider is 120.
const PLACES: &str = r##"component App:
  state name = ""
  action pick(value: number):
    setDial("hue", value)
  action type(value: string):
    name = value
  view:
    column gap=6 align-items="start" padding=10 background-color="surface.page" testId="page":
      input type="range" min=0 max=240 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue" width=200 height=20
      row gap=6 height=20:
        text "Accent" color="AccentColor" testId="accent"
        column background-color="AccentColor" width=40 height=20 testId="accent-fill":
          text "On" color="AccentColorText"
        column accent-color="#cc4411":
          column background-color="AccentColor" width=20 height=10 testId="own"
          column accent-color="auto":
            column background-color="AccentColor" width=20 height=10 testId="auto"
      text "Words" color="brand.ink" testId="words"
      text testId="paragraph":
        text "Plain "
        text "run" color="brand.ink"
      column background-color="brand.ink" width=40 height=20 testId="fill"
      column border="4px solid brand.ink" width=40 height=20 testId="edge"
      svg width=20 height=20 viewBox="0 0 20 20" testId="drawing":
        rect width=20 height=20 fill="brand.ink"
      image "assets/sample.png" width=30 height=30 -exact-tint-color="brand.ink" testId="tint"
      input type="text" value=name input=type placeholder="Name" aria-label="Name" color="surface.page" background-color="brand.ink" testId="field" width=180 height=28:
        ::placeholder:
          color="hint"
      input value="Entry" aria-label="Entry" color="surface.page" background-color="brand.ink" testId="entry" width=180 height=28
      button press=pick(120) background-color="brand.ink" color="surface.page" padding=10 testId="button":
        text "Press"
      column background-color="#123456" width=40 height=20 testId="literal"
"##;

fn compile(design: &str, source: &str) -> Plan {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.forma"), design).unwrap();
    contract::compile_path_source(&app.path().join("app.contract"), source).unwrap()
}

#[cfg(feature = "standard")]
fn start(folder: &Path) -> Display<Standard> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let keep = Some((folder, (|_| ()) as fn(&str)));
    launch(&root, App::default(), compile(DESIGN, PLACES), keep, || {})
}

/// The page and the ink in light and in dark. Every architecture gives these bits.
const DEFAULT: [[u32; 2]; 2] = [[0xfaf9fd, 0x7c47d9], [0x100e15, 0xc5a9ff]];
const CHOSEN: [[u32; 2]; 2] = [[0xf9fbf7, 0x677823], [0x0e1009, 0xb2cb52]];

/// The accent in light and in dark, at the default and at 120.
#[cfg(feature = "standard")]
const ACCENTS: [[u32; 2]; 2] = [[0x7e60c3, 0xc5a9ff], [0x6c8100, 0xb2cb52]];

#[cfg(feature = "standard")]
fn shows(display: &mut Display<Standard>, colours: [[u32; 2]; 2]) {
    let accents = ACCENTS[usize::from(colours == CHOSEN)];
    for (dark, [page, ink]) in [false, true].into_iter().zip(colours) {
        let accent = accents[usize::from(dark)];
        display.host.set_dark(dark);
        show(display);
        for (name, colour, least) in [
            ("page", page, 1000),
            ("words", ink, 5),
            ("paragraph", ink, 5),
            ("fill", ink, 800),
            ("edge", ink, 400),
            ("drawing", ink, 300),
            ("tint", ink, 100),
            ("field", ink, 100),
            ("field", colours[usize::from(!dark)][0], 5),
            ("entry", page, 5),
            ("button", ink, 100),
            ("button", page, 5),
            ("literal", 0x123456, 800),
            ("accent", accent, 5),
            ("accent-fill", accent, 400),
            ("own", 0xcc4411, 200),
            ("auto", accent, 200),
        ] {
            let shown = count(display, name, colour);
            assert!(
                shown >= least,
                "{shown} of {colour:06x} on {name}, dark {dark}"
            );
        }
    }
    display.host.set_dark(false);
    show(display);
}

#[cfg(feature = "standard")]
#[test]
fn seeded_every_place_follows_the_slider_and_a_restart_opens_in_the_saved_colours() {
    let folder = tempfile::tempdir().unwrap();
    let mut display = start(folder.path());
    shows(&mut display, DEFAULT);
    click(&mut display, "hue");
    shows(&mut display, CHOSEN);
    let everything = [0, 0, SIZE.0 as i32, SIZE.1 as i32];
    let left = colours(&display, bounds(&display, "fill"));
    drop(display);
    // `launch` draws one frame.
    let display = start(folder.path());
    assert_eq!(colours(&display, bounds(&display, "fill")), left);
    let first = colours(&display, everything);
    for colour in DEFAULT[0] {
        assert!(
            first.iter().all(|(shown, _)| *shown != colour),
            "{colour:06x}"
        );
    }
}

#[cfg(feature = "standard")]
#[test]
fn a_focused_editor_follows_a_preset_without_losing_focus() {
    for dark in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let mut display = start(folder.path());
        display.host.set_dark(dark);
        let field = display.host.find("field").unwrap();
        display.host.set_focus(Some(field));
        show(&mut display);
        let held = display.forms().active.unwrap().face.field;
        let check = |display: &Display<Standard>, colours: [[u32; 2]; 2]| {
            let face = display.forms().active.unwrap().face;
            let [text, fill] = colours[usize::from(dark)];
            let hint = colours[usize::from(!dark)][0];
            let rgba = |rgb: u32| rgb << 8 | 255;
            assert_eq!(face.field, held);
            assert_eq!(face.colors, Some((rgba(fill), rgba(text))));
            let shown = face.placeholder.unwrap();
            assert_eq!((shown.text.as_str(), shown.colour), ("Name", rgba(hint)));
        };
        check(&display, DEFAULT);
        let preset = display.host.find("button").unwrap();
        display.host.press(preset).unwrap();
        show(&mut display);
        check(&display, CHOSEN);
    }
}

#[test]
fn a_preset_without_persistence_runs_in_the_plain_program() {
    use exact_windows::{Input, Program};
    use exact_windows_api::{admit, encode, Art, Runner};
    let source = r##"component App:
  action pick:
    setDial("hue", 120)
  view:
    column:
      column height=30 background-color="brand.ink"
      column height=30 background-color="#123456"
      button "Choose" press=pick testId="choose"
"##;
    let plan = compile(&DESIGN.replace(" persist", ""), source);
    let app = App {
        start: "/".into(),
        ..App::default()
    };
    let runner = admit(&plan, &app).unwrap();
    assert_eq!(runner, Runner::Plain);
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let (app, plan, _) = exact_windows_app::check(&bytes, runner).unwrap();
    let program = Program::admit(plan, &app.start).unwrap();
    let mut display = Display::open(&program, (180, 120), 96, || {}).unwrap();
    let check = |display: &mut Display, ink| {
        let expose = display.targets().capture(Input::Expose);
        assert!(display.deliver(expose, |frame, _| Ok(frame)).unwrap());
        let frame = &display.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(10, 10).unwrap() & 0xffffff, ink);
        assert_eq!(frame.pixel(10, 40).unwrap() & 0xffffff, 0x123456);
    };
    check(&mut display, DEFAULT[0][1]);
    let preset = display.host.find("choose").unwrap();
    display.host.press(preset).unwrap();
    check(&mut display, CHOSEN[0][1]);
}
