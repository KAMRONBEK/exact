//! Scroll bars, sideways travel, snapping and hover in the display library (LLP 1271.005).
use exact_windows::{Display, Held, Input, Input::*};

fn open(source: &str) -> Display<()> {
    let plan = contract::compile(source).unwrap();
    let mut display = Display::boot(plan, (200, 200), 96).unwrap();
    send(&mut display, Expose);
    display
}

fn send(display: &mut Display<()>, input: Input) {
    assert!(display.dispatch(input, |frame, _| Ok(frame)).unwrap());
}

fn press(display: &mut Display<()>, name: &str) {
    let node = display.host.find(name).unwrap();
    let shown = display.host.presented().unwrap();
    let at = shown.controls.iter().find(|c| c.node == node).unwrap().rect;
    send(display, Down(at.x + 4, at.y + 4));
    send(display, Up(at.x + 4, at.y + 4));
}

fn pixel(display: &Display<()>, x: i32, y: i32) -> u32 {
    let frame = &display.host.presented().unwrap().frame;
    frame.pixel(x, y).unwrap() & 0xffffff
}

fn offsets(display: &Display<()>) -> (f32, f32) {
    let port = display.host.presented().unwrap().scrollers[0];
    (port.across, port.offset)
}

const TALL: &str = r##"component App:
  view:
    scroll width=200 height=200:
      column width=200:
        box width=200 height=300 background-color="#ff0000"
        box width=200 height=500 background-color="#0000ff"
"##;

#[test]
fn seeded_a_scroll_bar_shows_drags_and_pages() {
    let mut display = open(TALL);
    // The thumb covers a quarter of the track. The page shows through below it.
    assert_ne!(pixel(&display, 194, 20), 0xff0000);
    assert_eq!(pixel(&display, 194, 120), 0xff0000);
    send(&mut display, Down(194, 20));
    send(&mut display, Move(194, 95));
    assert_eq!(offsets(&display).1, 300.);
    assert_eq!(pixel(&display, 20, 10), 0x0000ff);
    // The thumb keeps the pointer outside the window and stops at the end.
    send(&mut display, Move(500, 900));
    assert_eq!(offsets(&display).1, 600.);
    send(&mut display, Up(500, 900));
    send(&mut display, Move(194, 20));
    assert_eq!(offsets(&display).1, 600.);
    // A press beside the thumb pages toward the pointer.
    send(&mut display, Down(194, 20));
    send(&mut display, Up(194, 20));
    assert_eq!(offsets(&display).1, 420.);
}

#[test]
fn seeded_a_scroll_bar_starts_at_the_visible_position_after_a_resize() {
    let tall = TALL.replace("height=200:", r#"height="100%":"#);
    let grown = || {
        let mut display = open(&tall);
        send(&mut display, Wheel(20, 20, 900.));
        assert_eq!(offsets(&display).1, 600.);
        send(&mut display, Size(200, 400));
        assert_eq!(offsets(&display).1, 400.);
        display
    };
    // Dragging past the end moves nothing, so the smaller window shows its old place.
    let mut display = grown();
    send(&mut display, Down(194, 300));
    send(&mut display, Move(194, 390));
    send(&mut display, Up(194, 390));
    assert_eq!(offsets(&display).1, 400.);
    send(&mut display, Size(200, 200));
    assert_eq!(offsets(&display).1, 600.);
    // A page up starts at the end.
    let mut display = grown();
    send(&mut display, Down(194, 20));
    send(&mut display, Up(194, 20));
    assert_eq!(offsets(&display).1, 40.);
}

const STRIP: &str = r##"component App:
  view:
    column:
      scroll width=200 height=100 overflow="scroll" scroll-snap-type="x mandatory":
        row:
          box width=150 height=80 background-color="#ff0000" flex-shrink=0 scroll-snap-align="start"
          box width=150 height=80 background-color="#00ff00" flex-shrink=0 scroll-snap-align="start"
          box width=150 height=80 background-color="#0000ff" flex-shrink=0 scroll-snap-align="start"
"##;

#[test]
fn seeded_sideways_travel_rests_on_snap_positions() {
    let mut display = open(STRIP);
    send(&mut display, Wheel(20, 20, 48.));
    assert_eq!(offsets(&display).0, 0., "the other axis does not move it");
    send(&mut display, Pan(20, 20, 48.));
    assert_eq!(offsets(&display).0, 150.);
    assert_eq!(pixel(&display, 5, 5), 0x00ff00);
    // A touchpad reaches a step with several small moves.
    send(&mut display, Pan(20, 20, 20.));
    assert_eq!(offsets(&display).0, 150.);
    send(&mut display, Pan(20, 20, 30.));
    assert_eq!(offsets(&display).0, 250.);
    send(&mut display, Pan(20, 20, -48.));
    assert_eq!(offsets(&display).0, 150.);
}

#[test]
fn seeded_sideways_travel_starts_at_the_visible_position_after_a_resize() {
    let strip = STRIP.replace(r#" scroll-snap-type="x mandatory""#, "");
    let mut display = open(&strip.replace("width=200", r#"width="100%""#));
    send(&mut display, Pan(20, 20, 500.));
    for (width, shown) in [(200, 250.), (300, 150.), (200, 250.), (300, 150.)] {
        send(&mut display, Size(width, 200));
        assert_eq!(offsets(&display).0, shown);
    }
    send(&mut display, Pan(20, 20, -12.));
    assert_eq!(offsets(&display).0, 138.);
}

#[test]
fn seeded_sideways_travel_repaints_a_window_that_only_scrolls() {
    let source = r##"component App:
  view:
    scroll width="100%" height="100%" overflow="scroll":
      row width=400 height=400:
        box width=200 height=400 background-color="#ff0000"
        box width=200 height=400 background-color="#0000ff"
"##;
    let mut display = open(source);
    send(&mut display, Pan(20, 20, 150.));
    assert_eq!(offsets(&display).0, 150.);
    assert_eq!(
        [40, 60].map(|x| pixel(&display, x, 20)),
        [0xff0000, 0x0000ff]
    );
}

const HOVER: &str = r##"component App:
  state over = false
  action enter(now: bool):
    over = now
  view:
    column:
      scroll width=200 height=200:
        column width=200:
          box width=200 height=60 background-color=(over ? "#00ff00" : "#ff0000") hover=enter
          box width=200 height=500
"##;

#[test]
fn seeded_hover_follows_the_pointer_and_the_content() {
    let mut display = open(HOVER);
    send(&mut display, Move(20, 20));
    assert_eq!(pixel(&display, 100, 30), 0x00ff00);
    send(&mut display, Move(20, 100));
    assert_eq!(pixel(&display, 100, 30), 0xff0000);
    send(&mut display, Move(20, 20));
    send(&mut display, Leave);
    assert_eq!(pixel(&display, 100, 30), 0xff0000);
    // The box scrolls away from a pointer that stays still.
    send(&mut display, Move(20, 50));
    send(&mut display, Wheel(20, 50, 48.));
    assert_eq!(pixel(&display, 100, 5), 0xff0000);
}

const STICKY: &str = r##"component App:
  view:
    scroll width=200 height=200:
      column width=200:
        column width=200 height=300:
          box position="sticky" top=0 width=150 height=40 background-color="#ff0000"
          box width=150 height=260 background-color="#ffffff"
        column width=200 height=300:
          box position="sticky" top=0 width=100 height=40 background-color="#0000ff"
          box width=150 height=260 background-color="#ffffff"
"##;

#[test]
fn seeded_a_sticky_header_stays_until_its_section_ends() {
    let mut display = open(STICKY);
    send(&mut display, Wheel(20, 20, 100.));
    assert_eq!(pixel(&display, 20, 5), 0xff0000);
    assert_eq!(pixel(&display, 20, 45), 0xffffff);
    // The end of its section carries the header out.
    send(&mut display, Wheel(20, 20, 180.));
    assert_eq!(pixel(&display, 20, 10), 0xff0000);
    assert_eq!(pixel(&display, 20, 25), 0x0000ff);
    assert_eq!(pixel(&display, 120, 10), 0xff0000);
    assert_eq!(pixel(&display, 120, 25), 0xffffff);
    send(&mut display, Wheel(20, 20, 100.));
    assert_eq!(pixel(&display, 20, 5), 0x0000ff);
}

#[test]
fn seeded_a_released_bar_rests_on_a_snap_position() {
    let mut display = open(STRIP);
    send(&mut display, Down(20, 94));
    send(&mut display, Move(70, 94));
    let held = offsets(&display).0;
    assert!(held > 80. && held < 145., "{held} follows the pointer");
    send(&mut display, Up(70, 94));
    assert_eq!(offsets(&display).0, 150.);
}

const BEHIND: &str = r##"component App:
  state over = false
  action enter(now: bool):
    over = now
  view:
    column align-items="start":
      box width=300 height=60 background-color=(over ? "#00ff00" : "#ff0000") hover=enter testId="behind"
      button commandfor="ask" command="show-modal" testId="open":
        text "Ask"
      dialog id="ask" aria-label="Sure?":
        text "Sure?"
"##;

#[test]
fn seeded_a_dialog_ends_and_blocks_hover_behind_it() {
    let mut display = open(BEHIND);
    press(&mut display, "open");
    assert!(display.host.presented().unwrap().card.is_some());
    let before = pixel(&display, 20, 20);
    send(&mut display, Move(20, 20));
    assert_eq!(pixel(&display, 20, 20), before);
}

const SIDEWAYS: &str = r##"component App:
  action go:
    focus("far")
  view:
    column align-items="start":
      scroll width=200 height=60 overflow="scroll":
        row:
          button press=go width=180 flex-shrink=0 testId="near":
            text "Near"
          button press=go width=180 flex-shrink=0 testId="far" id="far":
            text "Far"
"##;

#[test]
fn seeded_a_modal_route_blocks_hover_and_scrolling_beside_it() {
    let source = r##"routes nav:
  home "/" Home:
    edit "/edit" modal Edit
component App:
  state log = ""
  action over(now: bool):
    log = `${log}${now ? "in " : "out "}`
  action edit:
    nav = push(nav, "/edit")
  view:
    row width=200 height=200:
      column width=100 hover=over:
        scroll width=100 height=100 overflow="scroll":
          button "Edit" press=edit width=400 height=400 flex-shrink=0 testId="edit"
      column width=100:
        outlet
        text log testId="log"
component Home:
  view:
    text "Home"
component Edit:
  view:
    button "Close" testId="close"
"##;
    let mut display = open(source);
    let log = |display: &Display<()>| display.host.text("log").unwrap();
    send(&mut display, Move(20, 20));
    assert_eq!(log(&display), "in ");
    press(&mut display, "edit");
    assert_eq!(display.host.url(), "/edit");
    // The pointer leaves the sidebar when the sheet blocks it.
    assert_eq!(log(&display), "in out ");
    for input in [
        Move(30, 20),
        Wheel(20, 20, 30.),
        Pan(20, 20, 30.),
        // A press on the track of each bar.
        Down(94, 80),
        Up(94, 80),
        Down(80, 94),
        Up(80, 94),
        Move(30, 20),
        Stroke("PageDown", Held::default(), false),
        Stroke("ArrowRight", Held::default(), false),
    ] {
        send(&mut display, input);
        assert_eq!(offsets(&display), (0., 0.));
    }
    assert_eq!(log(&display), "in out ");

    send(&mut display, Stroke("BrowserBack", Held::default(), false));
    assert_eq!(log(&display), "in out in ");
    send(&mut display, Wheel(20, 20, 30.));
    send(&mut display, Pan(20, 20, 30.));
    assert_eq!(offsets(&display), (30., 30.));
}

#[test]
fn seeded_focus_brings_a_control_into_view_sideways() {
    let mut display = open(SIDEWAYS);
    for name in ["Tab", "Tab"] {
        send(&mut display, Stroke(name, Default::default(), false));
    }
    assert_eq!(display.host.focus(), display.host.find("far"));
    assert_eq!(offsets(&display).0, 160.);
    let mut display = open(SIDEWAYS);
    press(&mut display, "near");
    assert_eq!(offsets(&display).0, 160.);
}

const LIST: &str = r##"component App:
  view:
    list width="100%" height="100%" listStyle="none":
      for n in range(100) key=n:
        text `Row ${n}` height=30
"##;

#[test]
fn seeded_a_moved_list_leaves_no_old_scroll_bar() {
    let mut display = open(LIST);
    for by in [48., 100., -60., 900.] {
        send(&mut display, Wheel(20, 20, by));
        let moved = display.host.presented().unwrap().frame.pixels.clone();
        for dark in [true, false] {
            display.host.set_dark(dark);
            send(&mut display, Tick);
        }
        let whole = &display.host.presented().unwrap().frame.pixels;
        assert!(&moved == whole, "a scroll of {by} left old pixels");
    }
}

const NESTED: &str = r##"component App:
  view:
    scroll width=200 height=200 testId="outer":
      scroll width=200 height=300 testId="inner":
        box width=200 height=900 background-color="#ff0000"
      box width=200 height=500 background-color="#0000ff"
"##;

#[test]
fn seeded_the_bar_on_top_takes_the_press() {
    let mut display = open(NESTED);
    let offsets = |display: &Display<()>| {
        let shown = display.host.presented().unwrap();
        ["outer", "inner"].map(|name| {
            let node = display.host.find(name).unwrap();
            shown
                .scrollers
                .iter()
                .find(|s| s.node == node)
                .unwrap()
                .offset
        })
    };
    send(&mut display, Down(194, 10));
    send(&mut display, Move(194, 40));
    send(&mut display, Up(194, 40));
    let [outer, inner] = offsets(&display);
    assert!(outer > 0., "{outer}");
    assert_eq!(inner, 0.);
    // The outer track shows nothing here, so the inner thumb takes the press.
    let mut display = open(NESTED);
    send(&mut display, Wheel(100, 100, 300.));
    send(&mut display, Down(194, 90));
    send(&mut display, Move(194, 100));
    send(&mut display, Up(194, 100));
    let [outer, inner] = offsets(&display);
    assert_eq!(outer, 0.);
    assert!(inner > 300., "{inner}");
    // The part of the outer thumb that takes a press reaches past what is drawn of it.
    let mut display = open(NESTED);
    send(&mut display, Down(194, 48));
    send(&mut display, Move(194, 58));
    send(&mut display, Up(194, 58));
    let [outer, inner] = offsets(&display);
    assert_eq!(outer, 0.);
    assert!(inner > 0., "{inner}");
}

#[test]
fn seeded_a_key_starts_at_the_end_of_a_list_that_became_shorter() {
    let mut display = open(
        r##"component App:
  state rows = [1, 2, 3, 4, 5, 6]
  action cut:
    rows = [1, 2]
  view:
    column align-items="start":
      button press=cut testId="cut" height=30:
        text "Cut"
      scroll width=200 height=100 testId="list" scroll-snap-type="y mandatory":
        for n in rows key=n:
          box width=200 height=100 flex-shrink=0 scroll-snap-align="start"
        box width=200 height=20 flex-shrink=0
"##,
    );
    let offset = |display: &Display<()>| display.host.presented().unwrap().scrollers[0].offset;
    send(&mut display, Wheel(100, 80, 5000.));
    assert!(offset(&display) >= 500., "{}", offset(&display));
    press(&mut display, "cut");
    display.host.set_focus(None);
    let end = offset(&display);
    send(&mut display, Stroke("ArrowDown", Default::default(), false));
    assert_eq!(offset(&display), end);
    send(&mut display, Stroke("ArrowUp", Default::default(), false));
    assert_eq!((end, offset(&display)), (120., 100.));
}

#[test]
fn seeded_a_sideways_key_starts_at_the_offset_shown() {
    let mut display = open(
        r##"component App:
  state width = 100
  action grow:
    width = 150
  view:
    column align-items="start":
      button press=grow testId="grow":
        text "Grow"
      scroll width=width height=40 overflow="scroll":
        row:
          box width=200 height=40 flex-shrink=0
      box height=300 flex-shrink=0
      scroll width=100 height=40 overflow="scroll":
        row:
          box width=300 height=40 flex-shrink=0
"##,
    );
    let across = |display: &Display<()>| {
        let shown = &display.host.presented().unwrap().scrollers;
        shown.iter().map(|s| s.across).collect::<Vec<_>>()
    };
    let key = |display: &mut Display<()>, name| {
        send(display, Stroke(name, Default::default(), false));
    };
    // The second strip is below the window, so it stays when the first is at its end.
    for _ in 0..8 {
        key(&mut display, "ArrowRight");
    }
    assert_eq!(across(&display), [100., 0.]);
    press(&mut display, "grow");
    display.host.set_focus(None);
    key(&mut display, "ArrowLeft");
    assert_eq!(across(&display), [32., 0.]);
}

const PAGES: &str = r##"component App:
  view:
    scroll width=200 height=200 scroll-snap-type="y mandatory":
      column width=200:
        box width=200 height=150 flex-shrink=0 scroll-snap-align="start"
        box width=200 height=150 flex-shrink=0 scroll-snap-align="start"
        box width=200 height=600 flex-shrink=0 scroll-snap-align="start"
"##;

#[test]
fn seeded_a_key_rests_on_a_snap_position() {
    let mut display = open(PAGES);
    send(&mut display, Stroke("ArrowDown", Default::default(), false));
    assert_eq!(offsets(&display).1, 150.);
    send(&mut display, Stroke("ArrowDown", Default::default(), false));
    assert_eq!(offsets(&display).1, 300.);
}

#[test]
fn seeded_keys_move_a_long_list_whose_next_stop_is_not_mounted() {
    let mut display = open(
        r##"component App:
  view:
    list width="100%" height="100%" listStyle="none" virtualized=true estimated-item-height=1000 scroll-snap-type="y mandatory":
      for n in range(1000) key=n:
        column width=200 height=1000 flex-shrink=0:
          box width=200 height=10 scroll-snap-align="start"
"##,
    );
    let line = exact_linux::font::LINE as f32;
    for (name, offset) in [
        ("ArrowDown", line),
        ("End", 999_800.),
        ("PageUp", 999_600. + line),
        ("Home", 0.),
    ] {
        send(&mut display, Stroke(name, Default::default(), false));
        assert_eq!(offsets(&display).1, offset, "{name}");
    }
}

#[test]
fn seeded_keys_rest_on_the_rows_of_a_list_that_holds_them_all() {
    let mut display = open(
        r##"component App:
  view:
    list width="100%" height="100%" listStyle="none" scroll-snap-type="y mandatory":
      for n in range(9) key=n:
        box width=200 height=100 flex-shrink=0 scroll-snap-align="start"
"##,
    );
    for (name, offset) in [("ArrowDown", 100.), ("End", 700.), ("ArrowUp", 600.)] {
        send(&mut display, Stroke(name, Default::default(), false));
        assert_eq!(offsets(&display).1, offset, "{name}");
    }
}

#[test]
fn seeded_a_key_goes_on_from_the_control_that_the_focus_shows() {
    let mut display = open(
        r##"component App:
  state n = 0
  action more:
    n = n + 1
  view:
    scroll width=200 height=200 scroll-snap-type="y mandatory":
      column width=200:
        box width=200 height=200 flex-shrink=0 scroll-snap-align="start"
        column height=600 flex-shrink=0 scroll-snap-align="start" align-items="start":
          button press=more height=40 testId="second":
            text "Second"
"##,
    );
    send(&mut display, Stroke("Tab", Default::default(), false));
    let shown = offsets(&display).1;
    assert!(shown > 0. && shown < 100., "{shown}");
    send(&mut display, Stroke("ArrowDown", Default::default(), false));
    assert_eq!(offsets(&display).1, 200.);
}

#[test]
fn seeded_a_sideways_key_passes_a_strip_on_its_last_stop() {
    let mut display = open(
        r##"component App:
  view:
    column align-items="start":
      scroll width=100 height=40 overflow="scroll" scroll-snap-type="x mandatory":
        row:
          box width=100 height=40 flex-shrink=0 scroll-snap-align="start"
          box width=100 height=40 flex-shrink=0 scroll-snap-align="start"
          box width=20 height=40 flex-shrink=0
      scroll width=100 height=40 overflow="scroll":
        row:
          box width=300 height=40 flex-shrink=0
"##,
    );
    let across = |display: &Display<()>| {
        let shown = &display.host.presented().unwrap().scrollers;
        shown.iter().map(|s| s.across).collect::<Vec<_>>()
    };
    send(
        &mut display,
        Stroke("ArrowRight", Default::default(), false),
    );
    assert_eq!(across(&display), [100., 0.]);
    send(
        &mut display,
        Stroke("ArrowRight", Default::default(), false),
    );
    let shown = across(&display);
    assert_eq!(shown[0], 100.);
    assert!(shown[1] > 0., "{shown:?}");
}

#[test]
fn seeded_a_small_step_reaches_the_first_stop_after_it() {
    let source = r##"component App:
  view:
    scroll width=200 height=SIZE scroll-snap-type="y KIND":
      column width=200:
        for n in range(ROWS) key=n:
          box width=200 height=EACH flex-shrink=0 scroll-snap-align="start"
"##;
    let after = |[size, kind, rows, each]: [&str; 4], name| {
        let source = source.replace("SIZE", size).replace("KIND", kind);
        let mut display = open(&source.replace("ROWS", rows).replace("EACH", each));
        send(&mut display, Stroke(name, Default::default(), false));
        offsets(&display).1
    };
    // A twentieth of this port is longer than a row.
    assert_eq!(after(["1000", "mandatory", "100", "40"], "ArrowDown"), 40.);
    assert_eq!(after(["1000", "mandatory", "100", "40"], "End"), 3000.);
    // A stop holds a third of the port around it. The page rests freely past that.
    assert_eq!(after(["180", "proximity", "8", "150"], "ArrowDown"), 61.);
}

#[test]
fn seeded_the_wheel_passes_a_scroller_on_its_last_stop() {
    let mut display = open(
        r##"component App:
  view:
    scroll width=200 height=200:
      column width=200:
        scroll width=200 height=100 flex-shrink=0 scroll-snap-type="y mandatory":
          column width=200:
            box width=200 height=100 flex-shrink=0 scroll-snap-align="start"
            box width=200 height=100 flex-shrink=0 scroll-snap-align="start"
            box width=200 height=20 flex-shrink=0
        box width=200 height=900 flex-shrink=0
"##,
    );
    let down = |display: &Display<()>| {
        let shown = &display.host.presented().unwrap().scrollers;
        shown.iter().map(|s| s.offset).collect::<Vec<_>>()
    };
    send(&mut display, Wheel(20, 20, 100.));
    assert_eq!(down(&display), [0., 100.]);
    send(&mut display, Wheel(20, 20, 60.));
    assert_eq!(down(&display), [60., 100.]);
}
