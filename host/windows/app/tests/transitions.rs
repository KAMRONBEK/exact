//! `transition` between two frames of the window, on a clock of its own (LLP 1271.005 D5).
#![cfg(feature = "standard")]
#[path = "transitions/clock.rs"]
mod clock;
#[path = "transitions/held.rs"]
mod held;
#[path = "transitions/retimed.rs"]
mod retimed;
#[path = "transitions/returning.rs"]
mod returning;
mod support;
use exact_motion::{
    engine::TransformTrack, transform::TransformList, Change, Engine, Property, Transitions, Value,
};
use exact_windows::{Button, Held, Input::*};
use exact_windows_app::Standard;
use std::{cell::Cell, rc::Rc};
use support::{click, open, pixel, send};

type Display = exact_windows::Display<Standard>;

const RED: u32 = 0xff0000;
const NONE: Held = Held::NONE;
/// How long the display of these tests shows a frame, in milliseconds.
const FRAME: f64 = 10.;

/// A page on a clock that only the test moves.
struct Window {
    display: Display,
    now: Rc<Cell<f64>>,
}

impl Window {
    fn open(source: &str) -> Self {
        Self::with_display(open(source))
    }

    fn with_display(mut display: Display) -> Self {
        let now = Rc::new(Cell::new(1e6));
        let clock = now.clone();
        display.motion_clock(move || clock.get());
        Self { display, now }
    }

    fn wait(&mut self, ms: f64) {
        // The window asks for its next frame before it sleeps.
        self.display.motion_due(|| FRAME.min(ms));
        self.now.set(self.now.get() + ms);
        send(&mut self.display, Tick);
    }

    /// How many milliseconds the window sleeps until it draws the next frame.
    fn due(&mut self) -> Option<f64> {
        let due = self.display.motion_due(|| FRAME);
        due.map(|wait| (wait.as_secs_f64() * 1e6).round() / 1e3)
    }

    fn click(&mut self, name: &str) {
        click(&mut self.display, name);
    }

    fn press(&mut self, x: i32, y: i32) {
        send(&mut self.display, MouseDown(x, y, NONE));
        send(&mut self.display, MouseUp(x, y, NONE));
    }

    fn text(&self, name: &str) -> String {
        self.display.host.text(name).unwrap_or_default()
    }

    /// The first and the last column of a row in which `color` shows.
    fn row(&self, y: i32, color: impl Fn(u32) -> bool) -> Option<[i32; 2]> {
        let mut found = (0..support::SIZE.0 as i32).filter(|&x| color(pixel(&self.display, x, y)));
        let first = found.next()?;
        Some([first, found.last().unwrap_or(first)])
    }
}

/// An awning of 200 by 80 pixels at (100, 50) that hangs from its top edge, over a black square
/// at (20, 200) that fades with it.
fn page(timing: &str) -> String {
    format!(
        r##"component App:
  state swung = false
  state log = ""
  action swing:
    swung = !swung
  action go:
    log = `${{log}}hit `
  view:
    column width=400 height=400 background-color="white":
      box aria-label="Awning" role="button" press=go position="absolute" left=100 top=50 width=200 height=80 background-color="#ff0000" transform=(swung ? "skewX(-3deg) scaleY(1.06)" : "none") transform-origin="50% 0" transition="transform {timing}"
      box position="absolute" left=20 top=200 width=40 height=40 background-color="black" opacity=(swung ? 0 : 1) transition="opacity {timing}"
      button press=swing testId="swing" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
"##
    )
}

/// What the motion engine of the Linux window gives for the same page.
struct Linux {
    engine: Engine,
    list: TransformTrack,
}

impl Linux {
    fn new(timing: &str) -> Self {
        let mut engine = Engine::new();
        let rows = format!("transform {timing}, opacity {timing}");
        let rows = Transitions::parse(&rows).unwrap();
        engine.set_transitions(1, rows).unwrap();
        let mut linux = Self {
            engine,
            list: TransformTrack::new(TransformList::default()),
        };
        linux.swing(false);
        linux
    }

    fn swing(&mut self, swung: bool) {
        let list = if swung {
            "skewX(-3deg) scaleY(1.06)"
        } else {
            "none"
        };
        let list = TransformList::parse(list).unwrap();
        self.list.observe(&mut self.engine, 1, list);
        let change = Change {
            node: 1,
            property: Property::Opacity,
            value: Value::scalar(f64::from(!swung)),
            velocity: None,
        };
        self.engine.observe(change).unwrap();
    }

    fn advance(&mut self, ms: f64) {
        self.engine.advance(self.engine.now() + ms / 1e3).unwrap();
        self.list.present(&self.engine);
    }

    /// Compare the pixels: the awning's edges 78 pixels down, and the gray of the square.
    fn check(&self, window: &Window, at: &str) {
        let [a, b, c, d, e, f] = self.list.sample(&self.engine, 1).matrix().map(f64::from);
        assert_eq!([a, b, e, f], [1., 0., 0., 0.], "{at}");
        // The corner at (100, 0) from the box's own is the origin.
        let y = 78.5;
        let left = 100. + c / d * y;
        let shown = window.row(128, |color| color == RED).unwrap();
        for (edge, wanted) in [(shown[0], left), (shown[1] + 1, left + 200.)] {
            let off = f64::from(edge) - wanted;
            assert!(off.abs() <= 1.1, "{at}: {edge} for {wanted}");
        }
        let bottom = (50..300).filter(|&y| pixel(&window.display, 200, y) == RED);
        let off = f64::from(bottom.last().unwrap() + 1) - (50. + 80. * d);
        assert!(off.abs() <= 1.1, "{at}: the bottom is off by {off}");
        let opacity = self.engine.sampled_value(1, Property::Opacity).unwrap().x;
        let gray = pixel(&window.display, 40, 220);
        let [_, r, g, b] = gray.to_be_bytes();
        assert_eq!([r, g], [g, b], "{at}");
        let off = f64::from(r) - 255. * (1. - opacity);
        assert!(off.abs() <= 1.1, "{at}: {r} for an opacity of {opacity}");
    }
}

#[test]
fn an_awning_and_a_fade_show_what_the_linux_engine_gives() {
    for timing in ["1s linear", "1s ease-out"] {
        let mut window = Window::open(&page(timing));
        let mut linux = Linux::new(timing);
        linux.check(&window, "rest");
        assert_eq!(window.due(), None, "a page at rest draws nothing");
        window.click("swing");
        linux.swing(true);
        for part in 0..=4 {
            linux.check(&window, &format!("{timing} at {}%", part * 25));
            let due = (part < 4).then_some(FRAME);
            assert_eq!(window.due(), due, "{timing} at {}%", part * 25);
            if part < 4 {
                window.wait(250.);
                linux.advance(250.);
            }
        }
        // The lower left corner is where only the skew brings the awning.
        window.press(97, 131);
        assert_eq!(window.text("log"), "hit ");
        window.press(299, 131);
        assert_eq!(window.text("log"), "hit ");
        assert_eq!(window.due(), None);
    }
}

#[test]
fn a_change_in_the_middle_turns_around_in_the_time_that_it_took() {
    let timing = "1s linear";
    let mut window = Window::open(&page(timing));
    let mut linux = Linux::new(timing);
    window.click("swing");
    linux.swing(true);
    window.wait(500.);
    linux.advance(500.);
    linux.check(&window, "the middle");
    window.click("swing");
    linux.swing(false);
    linux.check(&window, "the turn");
    window.wait(250.);
    linux.advance(250.);
    linux.check(&window, "half the way back");
    assert_eq!(pixel(&window.display, 40, 220) & 0xff, 0x40);
    assert_eq!(window.due(), Some(FRAME));
    window.wait(250.);
    linux.advance(250.);
    linux.check(&window, "the start");
    assert_eq!(pixel(&window.display, 40, 220), 0);
    assert_eq!(window.due(), None);
}

/// One box at (100, 50) of 40 by 20 pixels, with `style`, which `on` can change.
fn boxed(style: &str) -> String {
    format!(
        r##"component App:
  state on = false
  state log = ""
  state ended = 0
  action turn:
    on = !on
  action turnThen:
    on = !on
    motion("box", then=count)
  action count:
    ended = ended + 1
  action go:
    log = `${{log}}hit `
  action over(inside: bool):
    log = `${{log}}${{inside ? "in" : "out"}} `
  view:
    column width=400 height=400 background-color="white":
      button id="box" aria-label="Box" press=go hover=over position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" {style}
      button press=turn testId="turn" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      button press=turnThen testId="then" position="absolute" top=300 left=50 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
      text `${{ended}}` testId="ended" position="absolute" top=360
"##
    )
}

#[test]
fn each_transform_property_moves_the_pixels_and_the_reader_bounds() {
    // The box in the middle and at the end: left, top, right and bottom.
    for (style, middle, end) in [
        (
            r#"translate=(on ? "40px 20px" : "0px 0px") transition="translate 1s linear""#,
            [120, 60, 160, 80],
            [140, 70, 180, 90],
        ),
        (
            r#"translate=(on ? "100%" : "0%") transition="translate 1s linear""#,
            [120, 50, 160, 70],
            [140, 50, 180, 70],
        ),
        (
            r#"scale=(on ? 3 : 1) transition="scale 1s linear""#,
            [80, 40, 160, 80],
            [60, 30, 180, 90],
        ),
        (
            r#"scale=(on ? 3 : 1) transform-origin="0 0" transition="scale 1s linear""#,
            [100, 50, 180, 90],
            [100, 50, 220, 110],
        ),
        (
            r#"rotate=(on ? 180 : 0) transition="rotate 1s linear""#,
            [110, 40, 130, 80],
            [100, 50, 140, 70],
        ),
        (
            r#"transform=(on ? "translate(40px, 0px)" : "translate(0px, 0px)") transition="transform 1s linear""#,
            [120, 50, 160, 70],
            [140, 50, 180, 70],
        ),
        (
            r#"scale=2 translate=(on ? "40px 0px" : "0px 0px") transition="all 1s linear""#,
            [100, 40, 180, 80],
            [120, 40, 200, 80],
        ),
    ] {
        let mut window = Window::open(&boxed(style));
        let watch = window.display.targets().watch();
        window.click("turn");
        for (wanted, due) in [(middle, Some(FRAME)), (end, None)] {
            window.wait(500.);
            let [l, t, r, b] = wanted;
            let bounds = watch
                .tree()
                .items
                .iter()
                .find(|e| e.name == "Box")
                .unwrap()
                .bounds;
            assert_eq!(
                [bounds.x, bounds.y, bounds.w, bounds.h],
                [l, t, r - l, b - t],
                "{style}"
            );
            for (x, y) in [(l, t), (r - 1, t), (l, b - 1), (r - 1, b - 1)] {
                assert_eq!(pixel(&window.display, x, y), RED, "{style}: {x},{y}");
            }
            for (x, y) in [(l - 1, t), (l, t - 1), (r, b - 1), (r - 1, b)] {
                assert_eq!(pixel(&window.display, x, y), 0xffffff, "{style}: {x},{y}");
            }
            assert_eq!(window.due(), due, "{style}");
        }
    }
}

#[test]
fn a_color_turns_into_another() {
    let style = r##"background-color=(on ? "#0000ff" : "#ff0000") transition="background-color 1s linear""##;
    let page = boxed(style).replace("background-color=\"#ff0000\" ", "");
    let mut window = Window::open(&page);
    window.click("turn");
    assert_eq!(pixel(&window.display, 120, 60), RED);
    window.wait(500.);
    let [_, r, _, b] = pixel(&window.display, 120, 60).to_be_bytes();
    assert!((60..200).contains(&r) && (60..200).contains(&b), "{r} {b}");
    window.wait(500.);
    assert_eq!(pixel(&window.display, 120, 60), 0xff);
}

#[test]
fn a_delay_sleeps_until_the_motion_starts() {
    let style = r#"translate=(on ? "40px 0px" : "0px 0px") transition="translate 1s linear 3s""#;
    let mut window = Window::open(&boxed(style));
    window.click("turn");
    assert_eq!(window.due(), Some(3000.));
    window.wait(3500.);
    assert_eq!(window.row(60, |c| c == RED), Some([120, 159]));
    window.wait(500.);
    assert_eq!(window.due(), None);
}

#[test]
fn a_press_and_the_pointer_follow_the_box() {
    let style = r#"translate=(on ? "100px 0px" : "0px 0px") transition="translate 1s linear""#;
    let mut window = Window::open(&boxed(style));
    window.click("turn");
    window.wait(500.);
    send(&mut window.display, MouseMove(180, 60, NONE, Button::Up));
    assert_eq!(window.text("log"), "in ");
    window.press(110, 60);
    // A press outside ends the hover. Only a move enters the button again.
    send(&mut window.display, MouseMove(180, 60, NONE, Button::Up));
    assert_eq!(window.text("log"), "in out in ");
    window.press(180, 60);
    // A person pressed on the last frame, and the next one came first.
    let targets = window.display.targets();
    let [down, up] = [MouseDown(180, 60, NONE), MouseUp(180, 60, NONE)].map(|i| targets.capture(i));
    window.wait(FRAME);
    for message in [down, up] {
        window
            .display
            .deliver(message, |frame, _| Ok(frame))
            .unwrap();
    }
    assert_eq!(window.text("log").matches("hit").count(), 2);
    // The box leaves a pointer that rests.
    window.wait(500.);
    assert!(
        window.text("log").ends_with("out "),
        "{}",
        window.text("log")
    );
}

#[test]
fn a_queued_press_goes_to_the_target_that_the_person_saw() {
    let source = r##"component App:
  state on = false
  state log = ""
  action turn:
    on = !on
  action above:
    log = `${log}above `
  action below:
    log = `${log}below `
  view:
    column width=400 height=400 background-color="white":
      button aria-label="Below" press=below position="absolute" left=100 top=50 width=40 height=20 background-color="#0000ff"
      button aria-label="Above" press=above position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" translate=(on ? "200px 0px" : "0px 0px") transition="translate 20ms linear"
      button press=turn testId="turn" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
"##;
    let mut window = Window::open(source);
    window.click("turn");
    let targets = window.display.targets();
    let queued = [MouseDown(105, 60, NONE), MouseUp(105, 60, NONE)].map(|i| targets.capture(i));
    window.wait(FRAME);
    assert_eq!(pixel(&window.display, 105, 60), 0xff);
    for message in queued {
        let shown = window.display.deliver(message, |frame, _| Ok(frame));
        assert!(shown.unwrap());
    }
    assert_eq!(window.text("log"), "above ");
    // A press on the frame that shows now goes to what it shows.
    window.press(105, 60);
    assert_eq!(window.text("log"), "above below ");
}

#[test]
fn an_awaited_motion_ends_once() {
    let style = r#"opacity=(on ? 0 : 1) transition="opacity 1s linear""#;
    let mut window = Window::open(&boxed(style));
    window.click("then");
    window.wait(990.);
    assert_eq!(window.text("ended"), "0");
    window.wait(FRAME);
    assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
    // Another change takes the motion over, and only its own end counts.
    window.click("then");
    window.wait(500.);
    window.click("turn");
    window.wait(5000.);
    window.wait(FRAME);
    assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
}

/// The box of [`boxed`], which moves for a second and fades for `fade`, and whose name a button
/// can change meanwhile.
fn fading(fade: &str) -> String {
    let style = format!(
        r#"translate=(on ? "40px 0px" : "0px 0px") opacity=(on ? 0.5 : 1) transition="translate 1s linear, opacity {fade} linear""#
    );
    boxed(&style)
        .replace("  state log", "  state name = \"Box\"\n  action rename:\n    name = \"Renamed\"\n  state log")
        .replace("aria-label=\"Box\"", "aria-label=name")
        .replace(
            "      text log",
            "      button press=rename testId=\"rename\" position=\"absolute\" top=300 left=100 width=40 height=20:\n        text \"x\"\n      text log",
        )
}

#[test]
fn an_awaited_motion_ends_with_the_last_of_its_properties() {
    let mut window = Window::open(&fading("200ms"));
    window.click("then");
    for ms in [200., 790.] {
        window.wait(ms);
        assert_eq!(window.text("ended"), "0");
    }
    window.wait(FRAME);
    assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
}

#[test]
fn an_awaited_motion_ends_after_another_change_of_its_box() {
    // The name changes in the middle, and in the turn that finds the motion over.
    for before in [500., 1000.] {
        let mut window = Window::open(&fading("1s"));
        window.click("then");
        window.due();
        window.now.set(window.now.get() + before);
        window.click("rename");
        window.wait(1000. - before + FRAME);
        assert_eq!(window.text("ended"), "1", "after {before} ms");
    }
    // The person turns animation off, or minimizes the window.
    for (reduced, hidden) in [(true, false), (false, true)] {
        let mut window = Window::open(&fading("1s"));
        window.click("then");
        window.wait(500.);
        window.click("rename");
        window.display.reduce_motion(reduced, hidden).unwrap();
        window.wait(FRAME);
        assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
    }
}

#[test]
fn an_awaited_motion_that_plays_nothing_ends_at_once() {
    let mut window = Window::open(&boxed(r#"opacity=(on ? 0 : 1)"#));
    window.click("then");
    window.wait(FRAME);
    assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
}

#[test]
fn a_chain_of_motions_without_animation_leaves_time_for_input() {
    let source = r#"component App:
  state n = 0
  action go:
    n = n + 1
    motion("box", then=go)
  view:
    column width=400 height=400:
      column id="box" width=40 height=40 opacity=(n % 2) transition="opacity 1s"
      button press=go testId="go" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      text `${n}` testId="n"
"#;
    let mut window = Window::open(source);
    window.display.reduce_motion(true, false).unwrap();
    window.press(20, 310);
    assert_eq!(window.text("n"), "2");
    assert_eq!(window.due(), Some(FRAME));
    window.wait(FRAME);
    assert_eq!(window.text("n"), "3");
}

#[test]
fn a_person_who_turned_animation_off_sees_the_end_at_once() {
    let style = r#"translate=(on ? "40px 0px" : "0px 0px") transition="translate 1s linear""#;
    let mut window = Window::open(&boxed(style));
    let at = |window: &Window| window.row(60, |c| c == RED).unwrap()[0];
    window.click("then");
    window.wait(500.);
    assert_eq!(at(&window), 120);
    // It is turned off in the middle.
    window.display.reduce_motion(true, false).unwrap();
    window.wait(FRAME);
    assert_eq!(at(&window), 140);
    window.wait(FRAME);
    assert_eq!((window.text("ended").as_str(), window.due()), ("1", None));
    window.click("turn");
    assert_eq!((at(&window), window.due()), (100, None));
    window.display.reduce_motion(false, false).unwrap();
    window.click("turn");
    assert_eq!((at(&window), window.due()), (100, Some(FRAME)));
    // A minimized window draws no frames, and the motion does not wait for it.
    window.display.reduce_motion(false, true).unwrap();
    window.wait(FRAME);
    assert_eq!((at(&window), window.due()), (140, None));
}

/// The awning of four stops, sampled by the motion engine of the Linux window.
#[test]
fn keyframes_swing_an_awning_from_its_top_edge() {
    const RULE: &str = r#"  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"
"#;
    let page = format!(
        r##"keyframes awningSway:
{RULE}component App:
  state open = false
  state log = ""
  action show:
    open = true
  action go:
    log = `${{log}}hit `
  view:
    column width=400 height=400 background-color="white":
      if open:
        box aria-label="Awning" role="button" press=go position="absolute" left=100 top=50 width=200 height=80 background-color="#ff0000" transform-origin="50% 0" animation="awningSway 1500ms ease-out"
      button press=show testId="show" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
"##
    );
    let mut window = Window::open(&page);
    window.click("show");
    let mut engine = Engine::new();
    let mut list = exact_motion::Animations::parse("awningSway 1500ms ease-out").unwrap();
    let css = [
        "0% { transform: skewX(-3deg) scaleY(1.06) }",
        "35% { transform: skewX(2deg) scaleY(1) }",
        "65% { transform: skewX(-1deg) scaleY(1) }",
        "100% { transform: skewX(0deg) scaleY(1) }",
    ];
    list.0[0].keyframes = exact_motion::Keyframes::parse(&css.join(" ")).unwrap();
    engine.set_animations(1, &list).unwrap();
    let mut track = TransformTrack::new(TransformList::default());
    track.observe(&mut engine, 1, TransformList::default());
    let mut lefts = Vec::new();
    for step in 0..=10 {
        let [_, _, c, d, ..] = track.sample(&engine, 1).matrix().map(f64::from);
        let shown = window.row(128, |color| color == RED).unwrap();
        let wanted = 100. + c / d * 78.5;
        let off = f64::from(shown[0]) - wanted;
        assert!(off.abs() <= 1.1, "step {step}: {shown:?} for {wanted}");
        lefts.push(shown[0]);
        assert_eq!(window.due(), (step < 10).then_some(FRAME), "step {step}");
        if step == 0 {
            window.press(97, 131);
            window.press(299, 131);
            assert_eq!(window.text("log"), "hit ");
        }
        window.wait(150.);
        engine.advance(engine.now() + 0.15).unwrap();
    }
    assert!(lefts[0] < 98 && lefts.iter().any(|&x| x > 101), "{lefts:?}");
    assert_eq!(lefts.last(), Some(&100));
}

#[test]
fn keyframes_of_a_list_play_from_a_choice_with_none() {
    for choice in [
        r#"(on ? none : some("slide 1s linear"))"#,
        r#"(!on ? some("slide 1s linear") : none)"#,
    ] {
        let page = format!(
            "keyframes slide:\n  from transform=\"translate(40px, 0px) skewX(0deg)\"\n{}",
            boxed(&format!("animation={choice}"))
        );
        let mut window = Window::open(&page);
        window.click("turn");
        assert_eq!(window.row(60, |c| c == RED), Some([100, 139]), "{choice}");
        window.click("turn");
        assert_eq!(window.row(60, |c| c == RED), Some([140, 179]), "{choice}");
        window.wait(500.);
        assert_eq!(window.row(60, |c| c == RED), Some([120, 159]), "{choice}");
    }
}

#[test]
fn keyframes_play_each_property_and_stop_for_less_motion() {
    let source = r##"keyframes come:
  from opacity=0 translate="0px 20px" scale="0.5 1" background-color="#0000ff"
keyframes pulse:
  50% opacity=0
component App:
  view:
    column width=400 height=400 background-color="white":
      box position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" animation="come 1s linear"
      box position="absolute" left=200 top=50 width=40 height=20 background-color="#000000" animation="pulse 1s linear infinite"
"##;
    let mut window = Window::open(source);
    window.wait(500.);
    // It opened at the start of its own clock, so only the order of the colors is certain.
    assert!(window.due().is_some());
    window.wait(2000.);
    assert_eq!(pixel(&window.display, 101, 51), RED);
    assert_eq!(window.due(), Some(FRAME));
    window.display.reduce_motion(true, false).unwrap();
    window.wait(FRAME);
    assert_eq!((pixel(&window.display, 220, 60), window.due()), (0, None));
}

#[test]
fn a_chosen_transition_plays_only_while_the_app_asks_for_it() {
    let style = r#"translate=(on ? "40px 0px" : "0px 0px") transition=(on ? "translate 1s linear" : "none")"#;
    let mut window = Window::open(&boxed(style));
    let at = |window: &Window| window.row(60, |c| c == RED).unwrap()[0];
    window.click("turn");
    window.wait(500.);
    assert_eq!(at(&window), 120);
    window.click("turn");
    assert_eq!((at(&window), window.due()), (100, None));
}

/// "Below" under "Above", which moves away in `ms` while a box beside them fades for a second.
fn stack(ms: u32) -> String {
    let source = r##"component App:
  state on = false
  state log = ""
  action turn:
    on = !on
  action above:
    log = `${log}above `
  action below:
    log = `${log}below `
  view:
    column width=400 height=400 background-color="white":
      button aria-label="Below" press=below position="absolute" left=100 top=50 width=40 height=20 background-color="#0000ff"
      button aria-label="Above" press=above position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" translate=(on ? "200px 0px" : "0px 0px") transition="translate MSms linear"
      box position="absolute" left=20 top=200 width=40 height=40 background-color="black" opacity=(on ? 0 : 1) transition="opacity 1s linear"
      button press=turn testId="turn" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      text log testId="log" position="absolute" top=340
"##;
    source.replace("MS", &ms.to_string())
}

#[test]
fn a_press_that_waited_for_several_frames_goes_to_what_the_person_saw() {
    // Once the move of 40 ms is over, each frame only fades the other box. A press that waited
    // for more moves than the window remembers goes nowhere.
    for (ms, frames, wanted) in [
        (40, 2, true),
        (40, 7, true),
        (400, 15, true),
        (400, 30, false),
    ] {
        let mut window = Window::open(&stack(ms));
        window.click("turn");
        let targets = window.display.targets();
        let queued = [MouseDown(105, 60, NONE), MouseUp(105, 60, NONE)].map(|i| targets.capture(i));
        for _ in 0..frames {
            window.wait(FRAME);
        }
        assert_eq!(pixel(&window.display, 105, 60), 0xff);
        for message in queued {
            let shown = window.display.deliver(message, |frame, _| Ok(frame));
            assert!(shown.unwrap());
        }
        let wanted = if wanted { "above " } else { "" };
        assert_eq!(window.text("log"), wanted, "{ms} ms after {frames} frames");
        window.press(105, 60);
        assert_eq!(window.text("log"), format!("{wanted}below "));
    }
}

#[test]
fn a_color_that_comes_over_a_field_covers_its_editor() {
    let source = r##"keyframes flash:
  from background-color="#ff0000"
  to background-color="#0000ff"
component App:
  state on = false
  action turn:
    on = !on
  view:
    column width=400 height=400 background-color="white":
      input aria-label="Name" testId="field" position="absolute" left=100 top=50 width=200 height=30
      box position="absolute" left=150 top=40 width=40 height=60 animation=(on ? "flash 1s linear" : "none")
      button press=turn testId="turn" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
"##;
    let mut window = Window::open(source);
    let covers = |window: &Window| window.display.forms().active.expect("the field").covers;
    window.click("field");
    assert_eq!(covers(&window), []);
    window.click("turn");
    window.click("field");
    window.wait(500.);
    assert_ne!(pixel(&window.display, 170, 60), 0xffffff);
    assert_eq!(covers(&window).len(), 1);
    window.wait(600.);
    assert_eq!(covers(&window), []);
}

#[test]
fn a_color_comes_to_a_run_of_text_that_has_none() {
    let source = r##"keyframes flash:
  from background-color="#ff0000"
  to background-color="#ff0000"
component App:
  view:
    column width=400 height=400 background-color="white":
      text position="absolute" left=100 top=50:
        text "Plain "
        text "Marked" animation="flash 1s linear"
"##;
    let window = Window::open(source);
    assert!((50..70).any(|y| window.row(y, |c| c == RED).is_some()));
}

#[test]
fn a_dialog_with_a_color_fades_whole() {
    let source = r##"component App:
  state on = false
  action show:
    showModal("d")
  action turn:
    on = !on
  view:
    column width=400 height=400 background-color="white":
      button press=show testId="show":
        text "x"
      dialog id="d" aria-label="D" width=200 height=100 background-color="#ff0000" opacity=(on ? 0 : 1) transition="opacity 1s linear":
        button press=turn testId="turn" width=40 height=20:
          text "x"
"##;
    let mut window = Window::open(source);
    window.click("show");
    let behind = pixel(&window.display, 5, 390) & 0xff;
    assert_eq!(pixel(&window.display, 200, 230), RED);
    window.click("turn");
    window.wait(500.);
    let blue = pixel(&window.display, 200, 230) & 0xff;
    assert!(blue.abs_diff(behind / 2) <= 1, "{blue} over {behind}");
}

#[test]
fn visibility_keeps_the_drawer_interactive_until_the_last_frame() {
    let page = r##"component Drawer:
  state open = true
  state log = ""
  action toggle:
    open = !open
  action hit:
    log = `${log}x`
  view:
    column background-color="white":
      button "Menu" testId="menu" press=toggle height=40
      column(width=200, height=80, background-color="#ff0000", visibility=(open ? "visible" : "hidden"), translate=(open ? "0 0" : "min(100px, 50%) 0"), transition=(open ? "translate 600ms linear" : "translate 600ms linear, visibility 0s 600ms")):
        button "Settings" press=hit width=100 height=40
      button "After" press=toggle height=40
      text log testId="log"
"##;
    for timing in ["0s 600ms", "600ms", "0s"] {
        let mut w = Window::open(&page.replace("0s 600ms", timing));
        let watch = w.display.targets().watch();
        let item = |name: &str| {
            watch
                .tree()
                .items
                .iter()
                .find(|i| i.name == name)
                .map(|i| i.bounds)
        };
        w.click("menu");
        if timing != "0s" {
            w.wait(599.);
            assert_eq!(pixel(&w.display, 150, 100), RED);
            assert_eq!(item("Settings").unwrap().x, 99);
            w.press(140, 60);
            assert_eq!(w.text("log"), "x");
            assert!(watch
                .tree()
                .items
                .iter()
                .any(|i| i.name == "Settings" && i.focused));
            w.wait(1.);
        }
        assert_eq!(pixel(&w.display, 150, 100), 0xffffff);
        assert!(item("Settings").is_none());
        assert_eq!(item("After").unwrap().y, 120);
        assert!(w.display.host.focus().is_none() || timing == "0s");
        let log = w.text("log");
        w.press(140, 60);
        assert_eq!(w.text("log"), log);
        w.click("menu");
        w.wait(600.);
        assert!(item("Settings").is_some());
        w.click("menu");
        w.wait(300.);
        if timing != "0s" {
            assert_eq!(item("Settings").unwrap().x, 50);
        }
        w.click("menu");
        w.wait(300.);
        assert_eq!(pixel(&w.display, 150, 100), RED);
        assert!(item("Settings").is_some());
    }
}

#[test]
fn visibility_keyframes_hide_a_button_until_the_animation_ends() {
    let mut w = Window::open(
        r#"keyframes late:
  from visibility="hidden"
  to visibility="hidden"
component App:
  state start = false
  action play:
    start = true
  view:
    column:
      button "Menu" testId="menu" press=play
      button "Settings" press=play animation=(start ? "late 600ms" : "none")
"#,
    );
    let watch = w.display.targets().watch();
    let shown = || watch.tree().items.iter().any(|i| i.name == "Settings");
    w.click("menu");
    w.wait(599.);
    assert!(!shown());
    w.wait(1.);
    assert!(shown());
}

#[test]
fn visibility_alone_needs_no_frame_clock() {
    let mut w = Window::open(
        r#"component Drawer:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button "Menu" testId="menu" press=toggle
      column visibility=(open ? "visible" : "hidden"):
        button "Settings" press=toggle
"#,
    );
    let watch = w.display.targets().watch();
    for visible in [true, false, true] {
        w.click("menu");
        assert_eq!(
            watch.tree().items.iter().any(|i| i.name == "Settings"),
            visible
        );
        assert_eq!(w.due(), None);
    }
}

#[test]
fn visibility_removes_the_last_accessible_element() {
    let mut w = Window::open(
        r#"component App:
  state shown = true
  action hide:
    shown = false
  view:
    button "Hide" testId="hide" press=hide visibility=(shown ? "visible" : "hidden")
"#,
    );
    let watch = w.display.targets().watch();
    send(&mut w.display, Expose);
    assert!(watch.tree().items.iter().any(|i| i.name == "Hide"));
    w.click("hide");
    assert!(watch.tree().items.is_empty());
}

#[test]
fn visibility_delay_on_a_label_without_other_paint() {
    let mut w = Window::open(
        r#"component App:
  state open = true
  action close:
    open = false
  view:
    column:
      button "Close" testId="close" press=close
      text "x" visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms"
"#,
    );
    let watch = w.display.targets().watch();
    let shown = || watch.tree().items.iter().any(|i| i.name == "x");
    w.click("close");
    w.wait(599.);
    assert!(shown());
    w.wait(1.);
    assert!(!shown());
}

#[test]
fn visibility_literal_keyframes_start_on_mount() {
    let mut w = Window::open(
        r#"keyframes late:
  from visibility="hidden"
  to visibility="hidden"
component App:
  state active = false
  action play:
    active = true
  view:
    column:
      button "Menu" testId="menu" press=play
      button "First" press=play animation="late 600ms"
      if active:
        button "Settings" press=play animation="late 600ms"
"#,
    );
    let watch = w.display.targets().watch();
    let shown = |name: &str| watch.tree().items.iter().any(|i| i.name == name);
    // Read the opening frame before the test clock advances past the first animation.
    w.now.set(0.);
    send(&mut w.display, Expose);
    assert!(shown("Menu"));
    assert!(!shown("First"));
    w.now.set(1e6);
    w.click("menu");
    w.wait(599.);
    assert!(shown("First"));
    assert!(!shown("Settings"));
    w.wait(1.);
    assert!(shown("Settings"));
}

#[test]
fn visibility_of_an_opaque_overlay_controls_coverage() {
    let mut w = Window::open(
        r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column width=300 height=200:
      button "Page" press=toggle testId="page"
      column position="absolute" inset=0 z-index=1 background-color="white" visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms":
        button "Close" press=toggle testId="close"
"#,
    );
    let watch = w.display.targets().watch();
    w.click("close");
    w.wait(599.);
    assert!(watch.tree().items.iter().any(|i| i.name == "Close"));
    assert!(!watch.tree().items.iter().any(|i| i.name == "Page"));
    w.wait(1.);
    assert!(watch.tree().items.iter().any(|i| i.name == "Page"));
    w.click("page");
    w.wait(600.);
    assert!(watch.tree().items.iter().any(|i| i.name == "Close"));
}

#[test]
fn visibility_hides_a_painted_color_input() {
    let mut w = Window::open(
        r#"component App:
  state open = true
  action hide:
    open = false
  view:
    column:
      button "Hide" testId="hide" press=hide
      column visibility=(open ? "visible" : "hidden"):
        input type="color" aria-label="Accent"
      input type="color" aria-label="Tint" visibility=(open ? "visible" : "hidden")
"#,
    );
    let watch = w.display.targets().watch();
    send(&mut w.display, Expose);
    let shown = |name: &str| watch.tree().items.iter().any(|i| i.name == name);
    assert!(shown("Accent") && shown("Tint"));
    w.click("hide");
    assert!(!shown("Accent") && !shown("Tint"));
}

#[test]
fn visibility_reveal_keeps_the_inactive_tab_covered() {
    let mut w = Window::open(
        r#"routes nav:
  tab people "/"
  tab places "/places"
component App:
  state shown = false
  action reveal:
    shown = true
  view:
    main navigationKey=`${top(nav).id}` position="absolute" inset=0:
      column:
        button "Reveal" testId="reveal" press=reveal
        row role="tablist" aria-label="Sections":
          for tab in nav.tabs key=tab.name:
            button tab.name role="tab" aria-controls=`panel-${tab.name}` aria-selected=(nav.tab == tab.name) press=reveal
        for tab in nav.tabs key=tab.name:
          column role="tabpanel" id=`panel-${tab.name}` visibility=(shown ? "visible" : "hidden") transition="visibility 0s 600ms":
            h1 `About ${tab.name}`
"#,
    );
    let watch = w.display.targets().watch();
    w.click("reveal");
    w.wait(599.);
    assert!(!watch
        .tree()
        .items
        .iter()
        .any(|i| i.name.starts_with("About")));
    w.wait(1.);
    let tree = watch.tree();
    assert!(tree.items.iter().any(|i| i.name == "About people"));
    assert!(!tree.items.iter().any(|i| i.name == "About places"));
}

#[test]
fn visibility_leaves_hidden_words_out_of_accessible_names() {
    let mut w = Window::open(
        r#"component App:
  state busy = false
  action toggle:
    busy = !busy
  view:
    column:
      button testId="save" press=toggle aria-describedby="help":
        text "Save"
        text "now" visibility=(busy ? "visible" : "hidden") transition="visibility 0s 600ms"
      row role="heading" aria-level=2:
        text "Files"
        row visibility=(busy ? "visible" : "hidden") transition="visibility 0s 600ms":
          box role="img" aria-label="Busy" width=8 height=8
          text "2 left"
      column id="help":
        text "Saves the file"
        text "Wait" visibility=(busy ? "visible" : "hidden") transition="visibility 0s 600ms"
"#,
    );
    let watch = w.display.targets().watch();
    send(&mut w.display, Expose);
    let read = || {
        let tree = watch.tree();
        let name = |start: &str| {
            let mut items = tree.items.iter();
            let item = items.find(|i| i.name.starts_with(start)).unwrap();
            [item.name.clone(), item.description.clone()]
        };
        [name("Save"), name("Files")].concat()
    };
    let hidden = ["Save", "Saves the file", "Files", ""];
    let shown = ["Save now", "Saves the file Wait", "Files Busy 2 left", ""];
    assert_eq!(read(), hidden);
    w.click("save");
    w.wait(599.);
    assert_eq!(read(), hidden);
    w.wait(1.);
    assert_eq!(read(), shown);
    w.click("save");
    w.wait(599.);
    assert_eq!(read(), shown);
    w.wait(1.);
    assert_eq!(read(), hidden);
}

#[test]
fn a_removed_button_leaves_only_its_picture() {
    let source = format!(
        r#"keyframes leave:
  to opacity=0 translate="100px 0px"
{}"#,
        boxed(r#"-exact-exit-animation="leave 1s linear both""#)
            .replace("      button id=", "      if !on:\n        button id=")
    );
    for reduced in [false, true] {
        let mut window = Window::open(&source);
        let watch = window.display.targets().watch();
        window.display.reduce_motion(reduced, false).unwrap();
        window.click("then");
        assert!(!watch.tree().items.iter().any(|item| item.name == "Box"));
        if !reduced {
            window.wait(500.);
            assert_eq!(window.text("ended"), "0");
            let pink = pixel(&window.display, 160, 60);
            assert!(matches!(pink, 0xff8080 | 0xff7f7f), "{pink:06x}");
            window.press(160, 60);
            assert_eq!(window.text("log"), "");
            window.wait(500.);
            assert_eq!(window.text("ended"), "1");
            assert_eq!(window.due(), None);
            assert_eq!(pixel(&window.display, 210, 60), 0xffffff);
            window.click("turn");
            window.click("turn");
            window.wait(250.);
            window.click("turn");
            // It goes on from its place in the exit, and takes a press there.
            assert_eq!(pixel(&window.display, 120, 60), 0xffffff);
            assert_ne!(pixel(&window.display, 150, 60), 0xffffff);
            window.press(150, 60);
            assert_eq!(window.text("log"), "hit ");
            window.wait(250.);
            assert_eq!(pixel(&window.display, 120, 60), RED);
            assert_eq!(pixel(&window.display, 150, 60), 0xffffff);
        } else {
            assert_eq!(pixel(&window.display, 120, 60), 0xffffff);
        }
        assert_eq!(window.due(), None);
    }
}

#[test]
fn one_action_skips_only_its_transitions() {
    let source =
        boxed(r#"translate=(on ? "100px 0px" : "0px 0px") transition="translate 1s linear""#)
            .replace(
                "  action turnThen:",
                "  action turnThen:\n    motion(transition=\"none\")",
            );
    let mut window = Window::open(&source);
    window.click("then");
    assert_eq!(pixel(&window.display, 220, 60), RED);
    assert_eq!(window.text("ended"), "1");
    assert_eq!(window.due(), None);
    window.click("turn");
    window.wait(500.);
    assert_eq!(pixel(&window.display, 170, 60), RED);
}

#[test]
fn the_outer_exit_holds_its_children_only_while_the_parent_stays() {
    let source = r##"keyframes leave:
  to translate="100px 50%" background-color="#0000ff"
keyframes vanish:
  to opacity=0
component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=400 background-color="white":
      if step < 2:
        column width=200:
          if step == 0:
            box width=100 height=40 background-color="#ff0000" -exact-exit-animation="leave 1s linear":
              box width=100 height=20 background-color="#00ff00" -exact-exit-animation="vanish 100ms linear"
          else:
            box width=200 height=100 background-color="black"
      button "Next" press=next testId="next" position="absolute" top=300
"##;
    let mut window = Window::open(source);
    window.click("next");
    window.wait(500.);
    assert_eq!(pixel(&window.display, 25, 20), 0);
    assert_eq!(pixel(&window.display, 125, 20), 0x00ff00);
    assert_eq!(pixel(&window.display, 125, 40), 0x800080);
    window.click("next");
    assert_eq!(pixel(&window.display, 125, 20), 0xffffff);
    assert_eq!(window.due(), None);
}

#[test]
fn a_departing_box_keeps_its_icons_drawing_and_photo() {
    let source = r##"keyframes leave:
  to translate="100px 0"
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=400 height=400 background-color="white":
      if shown:
        row -exact-exit-animation="leave 1s linear" align-items="start":
          image "symbol:sf/star.fill" width=30 height=30 color="red" testId="star"
          button width=40 height=40 testId="add" aria-label="Add":
            image "symbol:sf/star.fill" -exact-tint-color="#008000"
          svg width=24 height=24 viewBox="0 0 24 24" fill="blue" testId="drawing":
            rect x=0 y=0 width=24 height=24
          image "assets/sample.png" width=40 height=20 testId="photo"
      button "Hide" testId="hide" press=hide position="absolute" top=300
"##;
    let mut window = Window::open(source);
    let boxes = ["star", "add", "drawing", "photo"].map(|id| support::bounds(&window.display, id));
    let ink = |window: &Window, shift| {
        std::array::from_fn::<_, 4, _>(|i| {
            let [x, y, w, h] = boxes[i];
            let colors = support::colours(&window.display, [x + shift, y, w, h]);
            colors
                .into_iter()
                .find(|(c, _)| *c == [RED, 0x008000, 0xff, RED][i])
                .map_or(0, |(_, n)| n)
        })
    };
    let seen = ink(&window, 0);
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
    window.click("hide");
    window.wait(500.);
    assert_eq!(ink(&window, 50), seen);
    window.wait(500.);
    assert_eq!(ink(&window, 100), [0; 4]);
}

#[test]
fn a_departing_box_covers_the_live_editor_until_its_last_frame() {
    for change in [r#"translate="100px 0""#, r#"transform="skewX(10deg)""#] {
        let source = format!(
            r##"keyframes leave:
  to {change}
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=400 height=400 background-color="white":
      input aria-label="Name" testId="field" position="absolute" left=100 top=50 width=200 height=30
      if shown:
        box position="absolute" left=120 top=40 width=40 height=60 background-color="red" -exact-exit-animation="leave 1s linear"
      button "Hide" testId="hide" press=hide position="absolute" top=300
"##
        );
        let mut window = Window::open(&source);
        let covers = |window: &Window| window.display.forms().active.expect("the field").covers;
        window.click("hide");
        window.click("field");
        window.wait(500.);
        let x = if change.starts_with("translate") {
            190
        } else {
            140
        };
        assert_eq!(pixel(&window.display, x, 60), RED);
        assert_eq!(covers(&window).len(), 1, "{change}");
        window.wait(500.);
        assert_eq!(covers(&window), []);
    }
}

#[test]
fn a_still_update_keeps_an_unchanged_transition_and_keyframes_running() {
    let source = r##"keyframes slide:
  to translate="100px 0"
component App:
  state moving = false
  state shifted = false
  action start:
    moving = true
  action jump:
    motion(transition="none")
    shifted = true
  view:
    column width=400 height=400 background-color="white":
      box width=20 height=20 background-color="red" translate=(moving ? "100px 0" : "0 0") transition="translate 1s linear"
      box width=20 height=20 background-color="red" animation=(moving ? "slide 1s linear both" : "none")
      box width=20 height=20 background-color="red" translate=(shifted ? "100px 0" : "0 0") transition="translate 1s linear"
      button "Start" press=start testId="start"
      button "Jump" press=jump testId="jump"
"##;
    let mut window = Window::open(source);
    let left = |w: &Window| [10, 30, 50].map(|y| w.row(y, |c| c == RED).unwrap()[0]);
    window.click("start");
    window.wait(250.);
    assert_eq!(left(&window), [25, 25, 0]);
    window.click("jump");
    assert_eq!(left(&window), [25, 25, 100]);
    window.wait(500.);
    assert_eq!(left(&window), [75, 75, 100]);
}

#[cfg(feature = "video")]
#[test]
fn a_departing_box_covers_native_windows_where_it_is_drawn() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../web/tests/fixtures/video-part");
    for change in [r#"translate="200px 0""#, r#"transform="translateX(200px)""#] {
        let source = format!(
            r##"keyframes leave:
  to {change}
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=400 height=400:
      iframe src="data:text/html,<p>Page" sandbox="" width=50 height=40 position="absolute" left=100 top=0
      video "assets/numbers.mp4" width=50 height=40 position="absolute" left=100 top=50
      if shown:
        box position="absolute" left=0 top=0 width=40 height=100 background-color="red" -exact-exit-animation="leave 1s linear"
      button "Hide" testId="hide" press=hide position="absolute" top=300
"##
        );
        let plan = contract::compile(&source).unwrap();
        let mut window = Window::with_display(support::launch(
            &root,
            Default::default(),
            plan,
            None,
            || {},
        ));
        let covered = |window: &Window| {
            let painted = window.display.host.presented().unwrap();
            (
                !painted.pages[0].above.is_empty(),
                painted.video.unwrap().covered,
            )
        };
        window.click("hide");
        assert_eq!(covered(&window), (false, false));
        window.wait(500.);
        assert_eq!(covered(&window), (true, true), "{change}");
        window.wait(500.);
        assert_eq!(covered(&window), (false, false));
    }
}

#[test]
fn hiding_an_ancestor_retires_a_departing_picture() {
    let source = r#"keyframes leave:
  to opacity=0
component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=400 background-color="white":
      column display=(step == 2 ? "none" : "flex"):
        column width=100 height=100:
          if step == 0:
            box width=40 height=40 background-color="red" -exact-exit-animation="leave 1s linear"
      button "Next" testId="next" press=next position="absolute" top=300
"#;
    let visibility = source.replace(
        r#"display=(step == 2 ? "none" : "flex")"#,
        r#"visibility=(step == 2 ? "hidden" : "visible")"#,
    );
    for source in [source, &visibility] {
        let mut window = Window::open(source);
        window.click("next");
        window.wait(250.);
        assert_ne!(pixel(&window.display, 10, 10), 0xffffff);
        window.click("next");
        let due = window.due();
        window.click("next");
        assert_eq!((due, pixel(&window.display, 10, 10)), (None, 0xffffff));
    }
}

#[test]
fn closing_a_dialog_retires_exits_inside_it() {
    let source = r#"keyframes leave:
  to opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column:
      button "Open" testId="open" commandfor="d" command="show-modal"
      dialog id="d" aria-label="Draft" width=200 height=200:
        button "Hide" testId="hide" press=hide
        button "Close" testId="close" commandfor="d" command="close"
        if shown:
          box width=40 height=40 background-color="red" -exact-exit-animation="leave 1s linear"
"#;
    let mut window = Window::open(source);
    window.click("open");
    window.click("hide");
    window.wait(250.);
    assert!(window.due().is_some());
    window.click("close");
    assert_eq!(window.due(), None);
}

#[test]
fn a_departing_picture_keeps_covered_children_hidden() {
    let source = r#"keyframes leave:
  to translate="100px 0"
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column width=400 height=400 background-color="white":
      if shown:
        column width=40 height=40 -exact-exit-animation="leave 1s linear":
          box width=80 height=40 background-color="red"
          box position="absolute" inset=0 z-index=1 background-color="blue"
      button "Hide" testId="hide" press=hide position="absolute" top=300
"#;
    let mut window = Window::open(source);
    let colors = |w: &Window, x| [10, 60].map(|dx| pixel(&w.display, x + dx, 10));
    assert_eq!(colors(&window, 0), [0xff, 0xffffff]);
    window.click("hide");
    window.wait(500.);
    assert_eq!(colors(&window, 50), [0xff, 0xffffff]);
}

#[test]
fn visibility_in_a_departing_picture() {
    let mut window = Window::open(
        r#"keyframes leave:
  from visibility="visible"
  40% visibility="hidden"
  to visibility="hidden"
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column background-color="white":
      if shown:
        row width=80 height=40 -exact-exit-animation="leave 1s linear":
          box width=40 height=40 background-color="red"
          box width=40 height=40 background-color="blue" visibility="hidden"
      button "Hide" testId="hide" press=hide position="absolute" top=300
"#,
    );
    window.click("hide");
    window.wait(200.);
    assert_eq!(pixel(&window.display, 10, 10), RED);
    assert_eq!(pixel(&window.display, 60, 10), 0xffffff);
    window.wait(300.);
    assert_eq!(pixel(&window.display, 10, 10), 0xffffff);
}

#[test]
fn a_press_and_pointer_name_the_child_in_the_frame_that_was_pressed() {
    let mut window = Window::open(
        r##"component App:
  state on = false
  state log = ""
  action turn:
    on = !on
  action down(e: PointerEvent):
    log = `${log}down ${e.target} `
  action hit(e: MouseEvent):
    log = `${log}press ${e.target} `
  view:
    column width=400 height=400:
      button aria-label="Card" id="card" width=300 height=120 padding=0 border-width=0 align-items="start" justify-content="start" pointerdown=down press=hit:
        box id="handle" width=40 height=40 background-color="#ff0000" translate=(on ? "100px 0px" : "0px 0px") transition="translate 1s linear"
      button "Turn" press=turn testId="turn"
      text log testId="log"
"##,
    );
    window.click("turn");
    window.wait(500.);
    assert_eq!(window.row(60, |c| c == RED), Some([50, 89]));
    let targets = window.display.targets();
    let queued = [MouseDown(60, 60, NONE), MouseUp(60, 60, NONE)].map(|i| targets.capture(i));
    window.wait(500.);
    assert_eq!(window.row(60, |c| c == RED), Some([100, 139]));
    for message in queued {
        assert!(window
            .display
            .deliver(message, |frame, _| Ok(frame))
            .unwrap());
    }
    window.press(60, 60);
    window.press(110, 60);
    assert_eq!(
        window.text("log"),
        "down handle press handle down card press card down handle press handle "
    );
}
