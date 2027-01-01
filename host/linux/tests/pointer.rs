//! A pointer and a finger (LLP 1231 D11), by the cases exact2 holds its own presenter to
//! (`host/painted/src/presenter/touch_tests.rs`): what a press focuses and shows, what a
//! tap is and what a pan is, and what the wheel moves.
mod support;
use exact_linux::{Host, Keys, Rect, Typed, TOUCH_SLOP};
use std::cell::RefCell;
use std::rc::Rc;
use support::text;

/// A page: a field, two buttons one over the other's corner, a disabled button, a list
/// of buttons in a scroller with a second scroller inside it, and a dialog.
const PAGE: &str = r#"component App
  state log = ""
  state name = ""
  action rename(v: string)
    name = v
  action press(which: string)
    log = `${log}${which};`
  action ask
    showModal("sure")
  view
    box position="relative" width=320 height=400
      input value=name input=rename aria-label="Name" testId="name" position="absolute" left=10 top=10 width=140 height=30
      button "Under" press=press("under") testId="under" position="absolute" left=10 top=50 width=100 height=40
      button "Over" press=press("over") testId="over" position="absolute" left=90 top=70 width=100 height=40
      button "Off" press=press("off") disabled=true testId="off" position="absolute" left=120 top=60 width=100 height=40
      button "Ask" press=ask testId="ask" position="absolute" left=200 top=10 width=100 height=30
      scroll testId="outer" position="absolute" left=10 top=130 width=300 height=120
        button "Row 1" press=press("row1") testId="row1" height=40
        scroll testId="inner" height=60
          text "a" height=40
          text "b" height=40
          text "c" height=40
        button "Row 2" press=press("row2") testId="row2" height=40
        button "Row 3" press=press("row3") testId="row3" height=40
        button "Row 4" press=press("row4") testId="row4" height=40
      text log testId="log" position="absolute" left=10 top=260
      text name testId="shown" position="absolute" left=10 top=290
      dialog id="sure" width=160 padding=8
        button "Yes" press=press("yes") testId="yes"
"#;

fn boot() -> Host {
    support::boot(PAGE, (320, 400))
}

/// The box the presented frame shows the control named `name` in.
fn shown(host: &Host, name: &str) -> Rect {
    let node = host.find(name).unwrap();
    let controls = &host.presented().unwrap().controls;
    let control = controls.iter().find(|control| control.node == node);
    control
        .unwrap_or_else(|| panic!("`{name}` is not shown"))
        .rect
}

fn centre(host: &Host, name: &str) -> (f32, f32) {
    let rect = shown(host, name);
    (
        rect.x as f32 + rect.w as f32 / 2.0,
        rect.y as f32 + rect.h as f32 / 2.0,
    )
}

fn click(host: &mut Host, at: (f32, f32)) {
    host.pointer_down(at.0, at.1).unwrap();
    host.pointer_up(at.0, at.1).unwrap();
    host.frame().unwrap();
}

fn click_on(host: &mut Host, name: &str) {
    let at = centre(host, name);
    click(host, at);
}

/// A finger down at `from`, moved through each of `through`, and lifted.
fn finger(host: &mut Host, from: (f32, f32), through: &[(f32, f32)]) {
    host.touch_down(1, from.0, from.1);
    for &(x, y) in through {
        host.touch_move(1, x, y).unwrap();
    }
    host.touch_up(1).unwrap();
    host.frame().unwrap();
}

fn focused(host: &Host) -> String {
    let meta = host
        .focus()
        .and_then(|focus| host.companion().nodes.get(&focus));
    meta.and_then(|m| m.test_id.clone()).unwrap_or_default()
}

fn port(host: &Host, name: &str) -> exact_linux::paint::Scroller {
    let node = host.find(name).unwrap();
    let scrollers = &host.presented().unwrap().scrollers;
    *scrollers.iter().find(|s| s.node == node).unwrap()
}

/// Whether the frame shows the focus on the control named `name`: its ground is ink.
fn ringed(host: &Host, name: &str) -> bool {
    let rect = shown(host, name);
    let frame = &host.presented().unwrap().frame;
    frame.pixel(rect.x + 3, rect.y + 3).unwrap() & 0xff < 0x10
}

#[test]
fn seeded_keyboard_focus_after_a_click_survives_prevent_default() {
    let source = r#"component App:
  action move(key: string):
    if key == "ArrowDown":
      focus("second")
      preventDefault()
  view:
    column keydown=move:
      button "First" testId="first" width=100 height=40
      button "Second" testId="second" width=100 height=40
"#;
    let mut host = support::boot(source, (160, 100));
    host.keys_are(Keys::Keyboard);
    click_on(&mut host, "first");
    assert!(!ringed(&host, "first"));
    host.stroke("Control", Default::default(), false).unwrap();
    host.frame().unwrap();
    assert!(!ringed(&host, "first"));
    host.stroke("ArrowDown", Default::default(), false).unwrap();
    host.frame().unwrap();
    assert_eq!(focused(&host), "second");
    assert!(ringed(&host, "second"));
    click_on(&mut host, "first");
    assert!(!ringed(&host, "first"));
}

#[test]
fn seeded_a_held_button_needs_the_same_id_until_release() {
    let source = r#"component App:
  state turn = 0
  state count = 0
  action add:
    count = count + 1
  action step(key: string):
    if key == "ArrowDown" || key == "ArrowUp":
      turn = turn == 0 ? 1 : 0
      preventDefault()
    if key == "ArrowLeft":
      preventDefault()
  view:
    column keydown=step:
      button "Add" id=`add-${turn}` press=add testId="add" width=100 height=40
      button "Next" press=add aria-keyshortcuts="F3"
      text `${count}` testId="count"
"#;
    let mut host = support::boot(source, (160, 100));
    host.keys_are(Keys::Keyboard);
    let (x, y) = centre(&host, "add");
    let first = host.find("add-0").unwrap();
    host.pointer_down(x, y).unwrap();
    for (key, id) in [("ArrowDown", "add-1"), ("ArrowUp", "add-0")] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
        assert_eq!(host.focus(), Some(first));
        assert_eq!(host.find(id), Some(first));
        assert!(host.pointer_pressed());
    }
    host.pointer_up(x, y).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "count"), "0");
    host.pointer_down(x, y).unwrap();
    for key in ["Control", "ArrowLeft", "F3"] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
    }
    host.pointer_up(x, y).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "count"), "2");

    host.touch_down(1, x, y);
    for key in ["ArrowDown", "ArrowUp"] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
    }
    host.touch_up(1).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "count"), "2");
}

#[test]
fn a_click_presses_the_button_under_it_and_a_key_then_shows_the_focus() {
    let mut host = boot();
    let at = centre(&host, "ask");
    host.pointer_down(at.0, at.1).unwrap();
    assert_eq!(
        focused(&host),
        "ask",
        "the focus moves as the button goes down"
    );
    assert!(
        host.companion().open_modals.is_empty(),
        "and the press waits for the lift"
    );
    host.pointer_up(at.0, at.1).unwrap();
    assert_eq!(host.companion().open_modals, ["sure"]);
    let mut host = boot();
    host.keys_are(Keys::Keyboard);
    click_on(&mut host, "under");
    assert_eq!(
        (text(&host, "log").as_str(), focused(&host).as_str()),
        ("under;", "under")
    );
    assert!(
        !ringed(&host, "under"),
        "a focus the pointer placed is not shown"
    );
    host.key_down(42, false).unwrap();
    host.frame().unwrap();
    assert!(!ringed(&host, "under"), "nor by a modifier alone");
    host.key_down(108, false).unwrap();
    host.frame().unwrap();
    assert!(ringed(&host, "under"), "a key shows it");
}

#[test]
fn a_press_that_lifts_off_its_button_presses_nothing() {
    let mut host = boot();
    let (under, off) = (centre(&host, "under"), centre(&host, "ask"));
    host.pointer_down(10.0 + 5.0, 50.0 + 5.0).unwrap();
    host.pointer_up(off.0, off.1).unwrap();
    host.pointer_up(under.0, under.1).unwrap();
    host.frame().unwrap();
    assert_eq!(
        text(&host, "log"),
        "",
        "neither the button left nor the one lifted on"
    );
    assert!(host.companion().open_modals.is_empty());
}

#[test]
fn the_topmost_control_at_a_point_takes_the_click() {
    let mut host = boot();
    click(&mut host, (100.0, 80.0));
    assert_eq!(
        text(&host, "log"),
        "over;",
        "where two overlap, the one painted last"
    );
    click(&mut host, (20.0, 60.0));
    assert_eq!(text(&host, "log"), "over;under;");
}

#[test]
fn the_pointer_passes_through_a_control_that_ignores_it() {
    let page = PAGE.replace(r#"button "Over""#, r#"button "Over" pointer-events="none""#);
    let mut host = support::boot(&page, (320, 400));
    let at = (100., 80.);
    click(&mut host, at);
    finger(&mut host, at, &[]);
    assert_eq!(text(&host, "log"), "under;under;");
    assert_eq!(focused(&host), "under");
    host.keys_are(Keys::Keyboard);
    host.key_down(15, false).unwrap(); // Tab
    assert_eq!(focused(&host), "over", "keys still reach the upper button");
}

#[test]
fn inherited_pointer_changes_take_effect_when_presented() {
    let page = PAGE
        .replace(
            "box position",
            r#"box pointer-events=(log == "" ? "none" : "auto") position"#,
        )
        .replace(
            r#"button "Under""#,
            r#"button "Under" pointer-events="auto""#,
        );
    let mut host = support::boot(&page, (320, 400));
    host.press(host.find("under").unwrap()).unwrap();
    let over = host.find("over").unwrap();
    assert!(!host.companion().nodes[&over].pointer_ignored);
    host.pointer_down(100., 80.).unwrap();
    assert_eq!(focused(&host), "under", "only Under opted back in");
    host.frame().unwrap();
    host.pointer_up(100., 80.).unwrap();
    click(&mut host, (100., 80.));
    assert_eq!(text(&host, "log"), "under;over;");
}

#[test]
fn a_click_on_a_field_shows_its_focus_and_one_on_nothing_takes_the_focus_away() {
    let mut host = boot();
    host.keys_are(Keys::Keyboard);
    click_on(&mut host, "name");
    assert_eq!(focused(&host), "name");
    assert!(
        ringed(&host, "name"),
        "a field shows the focus a pointer gave it"
    );
    host.key_down(23, false).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "shown"), "i", "and the keys type into it");
    click(&mut host, (300.0, 380.0));
    assert_eq!(host.focus(), None);
}

#[test]
fn a_disabled_button_shields_the_button_below_and_leaves_the_focus() {
    let mut host = boot();
    click_on(&mut host, "under");
    let at = centre(&host, "off");
    assert!(shown(&host, "over").contains(at.0 as i32, at.1 as i32));
    click(&mut host, at);
    finger(&mut host, at, &[]);
    assert_eq!(
        (text(&host, "log").as_str(), focused(&host).as_str()),
        ("under;", "under")
    );
}

#[test]
fn a_click_reaches_only_what_an_open_dialog_shows() {
    let mut host = boot();
    click_on(&mut host, "ask");
    assert_eq!(host.companion().open_modals, ["sure"]);
    click(&mut host, (20.0, 60.0));
    assert_eq!(text(&host, "log"), "", "the page behind takes no click");
    click_on(&mut host, "yes");
    assert_eq!(text(&host, "log"), "yes;");
}

#[test]
fn a_tap_that_drifts_inside_the_slop_still_presses_at_its_lift() {
    let mut host = boot();
    let at = centre(&host, "under");
    host.touch_down(1, at.0, at.1);
    host.touch_move(1, at.0 + 3.0, at.1 + 4.0).unwrap();
    assert_eq!(
        (text(&host, "log").as_str(), host.focus()),
        ("", None),
        "nothing until the lift"
    );
    // A drift that leaves the button and stays in the slop is still that button's tap.
    host.touch_move(1, at.0, at.1 + TOUCH_SLOP).unwrap();
    host.touch_up(1).unwrap();
    host.frame().unwrap();
    assert_eq!(
        (text(&host, "log").as_str(), focused(&host).as_str()),
        ("under;", "under")
    );
    assert!(!ringed(&host, "under"));
}

#[test]
fn a_tap_cannot_press_a_button_that_scrolled_away() {
    let mut host = boot();
    let (x, y) = centre(&host, "row1");
    host.touch_down(1, x, y);
    host.wheel(x, y, 80.).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (0., 80.));
    host.touch_up(1).unwrap();
    assert_eq!(text(&host, "log"), "");
    assert_eq!(host.focus(), None);
}

#[test]
fn seeded_with_no_slop_a_drifting_tap_presses_nothing() {
    let mut host = boot();
    host.slop_with(0.0);
    let at = centre(&host, "under");
    finger(&mut host, at, &[(at.0 + 3.0, at.1 + 4.0)]);
    assert_eq!(text(&host, "log"), "");
}

#[test]
fn a_pan_moves_its_scroller_and_neither_presses_nor_focuses_the_button_it_began_on() {
    let mut host = boot();
    let at = centre(&host, "row1");
    // The first move past the slop begins the pan, and the scroller follows from there.
    finger(&mut host, at, &[(at.0, at.1 - 12.0), (at.0, at.1 - 42.0)]);
    assert_eq!(port(&host, "outer").offset, 30.0);
    assert_eq!((text(&host, "log").as_str(), host.focus()), ("", None));
    finger(&mut host, at, &[(at.0, at.1 + 12.0), (at.0, at.1 + 200.0)]);
    assert_eq!(
        port(&host, "outer").offset,
        0.0,
        "and stops at its content's start"
    );
}

#[test]
fn a_pan_and_the_wheel_move_the_innermost_scroller_that_can_move_that_way() {
    let mut host = boot();
    let inner = port(&host, "inner").port;
    let at = (inner.x as f32 + 20.0, inner.y as f32 + 30.0);
    host.wheel(at.0, at.1, 25.0).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (25.0, 0.0));
    host.wheel(at.0, at.1, 500.0).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (60.0, 0.0), "to its end");
    // At its end the inner scroller has no room that way, and the outer one moves.
    host.wheel(at.0, at.1, 25.0).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (60.0, 25.0));
    host.wheel(at.0, at.1 - 25.0, -10.0).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (50.0, 25.0), "back up");
    let inner = port(&host, "inner").port;
    let at = (inner.x as f32 + 20.0, inner.y as f32 + 30.0);
    finger(&mut host, at, &[(at.0, at.1 + 10.0), (at.0, at.1 + 30.0)]);
    assert_eq!(nested(&host), (30.0, 25.0));
    host.wheel(5.0, 5.0, 40.0).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (30.0, 25.0), "no scroller there");
}

fn nested(host: &Host) -> (f32, f32) {
    (port(host, "inner").offset, port(host, "outer").offset)
}

#[test]
fn a_second_finger_is_not_followed_and_a_finger_taken_away_presses_nothing() {
    let mut host = boot();
    let (under, ask) = (centre(&host, "under"), centre(&host, "ask"));
    host.touch_down(1, under.0, under.1);
    host.touch_down(2, ask.0, ask.1);
    host.touch_up(2).unwrap();
    assert!(
        host.companion().open_modals.is_empty(),
        "the second finger taps nothing"
    );
    host.touch_up(1).unwrap();
    assert_eq!(text(&host, "log"), "under;");
    host.touch_down(3, under.0, under.1);
    host.touch_cancel();
    host.touch_up(3).unwrap();
    assert_eq!(text(&host, "log"), "under;");
}

#[test]
fn on_a_keypad_a_tap_on_a_field_asks_the_systems_keyboard() {
    let mut host = boot();
    let asked: Rc<RefCell<Vec<(String, Typed)>>> = Rc::default();
    let record = asked.clone();
    host.keyboard_with(Box::new(move |title, _, typed| {
        record.borrow_mut().push((title.to_string(), typed));
    }));
    let at = centre(&host, "name");
    finger(&mut host, at, &[]);
    assert_eq!(asked.borrow().len(), 1);
    assert_eq!(asked.borrow()[0].0, "Name");
    let (_, typed) = asked.borrow_mut().pop().unwrap();
    typed.give(Some("flipper".into()));
    host.settle().unwrap();
    assert_eq!(text(&host, "shown"), "flipper");
    // With a keyboard to type on, the field is typed into and the system is not asked.
    host.keys_are(Keys::Keyboard);
    host.frame().unwrap();
    finger(&mut host, at, &[]);
    assert!(asked.borrow().is_empty());
}

#[test]
fn a_press_repaints_only_when_the_visible_focus_changes() {
    let mut host = boot();
    let (x, y) = centre(&host, "ask");
    host.pointer_down(x, y).unwrap();
    assert_eq!(focused(&host), "ask");
    assert!(!host.stale(), "a hidden focus should not cost a frame");
    assert_eq!(host.stage().frame, host.presented().unwrap().frame);
    host.pointer_leave();

    let (fx, fy) = centre(&host, "name");
    host.pointer_down(fx, fy).unwrap();
    assert!(host.stale(), "a field shows its focus");
    host.frame().unwrap();
    host.pointer_down(fx, fy).unwrap();
    assert!(!host.stale(), "the same field is still focused");
    host.pointer_down(x, y).unwrap();
    assert!(host.stale(), "remove the field's focus");
    host.pointer_down(x, y).unwrap();
    assert!(host.stale(), "a second press must preserve pending work");
    host.frame().unwrap();

    host.keys_are(Keys::Keyboard);
    host.key_down(108, false).unwrap();
    host.frame().unwrap();
    assert!(ringed(&host, "ask"));
    host.pointer_down(x, y).unwrap();
    assert!(host.stale(), "remove the keyboard focus ring");
    host.frame().unwrap();
    assert!(!ringed(&host, "ask"));
}

#[test]
fn seeded_nested_wheel_retargets_each_turn_at_the_inner_limit() {
    let mut host = boot();
    let inner = port(&host, "inner").port;
    let x = inner.x as f32 + 20.;
    let y = inner.y as f32 + 30.;
    for (step, outer) in [(25., 0.), (500., 0.), (25., 25.)] {
        let more = std::iter::from_fn(|| panic!("read past a nested port"));
        host.wheel_series(x, y, step, more).unwrap();
        host.frame().unwrap();
        assert_eq!(port(&host, "outer").offset, outer);
    }
    assert_eq!(port(&host, "inner").offset, 60.);
}

#[test]
fn wheel_pan_and_keys_chain_to_ancestors_not_overlapping_siblings() {
    let page = r#"component App
  view
    scroll testId="page" width=160 height=100
      box position="relative" height=140
        scroll testId="list" position="absolute" width=160 height=100
          text "Books" height=240
        scroll testId="panel" position="absolute" left=60 width=100 height=100
          button "Shelves" height=40
          text "Rows" height=100
"#;
    let mut host = support::boot(page, (160, 100));
    let offsets = |h: &Host| ["panel", "list", "page"].map(|id| port(h, id).offset);
    for expected in [[20., 0., 0.], [40., 0., 0.], [40., 0., 20.]] {
        let more = std::iter::from_fn(|| panic!("read past overlapping ports"));
        host.wheel_series(80., 50., 20., more).unwrap();
        host.frame().unwrap();
        assert_eq!(offsets(&host), expected);
    }
    finger(&mut host, (80., 50.), &[(80., 40.), (80., 20.)]);
    assert_eq!(offsets(&host), [40., 0., 40.]);

    // At both limits a pan can still reverse on the panel.
    host.wheel(80., 50., 10.).unwrap();
    host.frame().unwrap();
    assert_eq!(offsets(&host), [40., 0., 40.]);
    finger(&mut host, (80., 50.), &[(80., 40.), (80., 30.), (20., 40.)]);
    assert_eq!(offsets(&host), [30., 0., 40.]);
    host.wheel(20., 50., 10.).unwrap();
    host.frame().unwrap();
    assert_eq!(offsets(&host), [30., 10., 40.]);

    let mut host = support::boot(page, (160, 100));
    host.stroke("Tab", Default::default(), false).unwrap();
    for (key, expected) in [
        ("PageDown", [40., 0., 0.]),
        ("PageDown", [40., 0., 40.]),
        ("PageDown", [40., 0., 40.]),
        ("PageUp", [0., 0., 40.]),
        ("Home", [0., 0., 0.]),
        ("End", [40., 0., 0.]),
        ("ArrowUp", [22., 0., 0.]),
        ("ArrowDown", [40., 0., 0.]),
    ] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
        assert_eq!(offsets(&host), expected, "{key}");
    }
}

#[test]
fn wheel_starts_at_the_visible_position_after_resize() {
    let mut host = support::boot(
        r#"component App
  view
    scroll testId="port" width=100 height="100%"
      text "Rows" height=200
"#,
        (100, 100),
    );
    host.wheel(5., 5., 48.).unwrap();
    for (height, shown) in [(100, 48.), (180, 20.), (100, 48.), (180, 20.)] {
        host.resize((100, height)).unwrap();
        host.frame().unwrap();
        assert_eq!(port(&host, "port").offset, shown);
    }
    host.wheel(5., 5., -12.).unwrap();
    host.frame().unwrap();
    assert_eq!(port(&host, "port").offset, 8.);
}

#[test]
fn focus_keys_and_pan_use_the_visible_inner_offset_after_resize() {
    let mut host = support::boot(
        r#"component App
  view
    scroll testId="outer" width=100 height="100%"
      text "Header" height=60
      scroll testId="inner" height="100%"
        text "Before" height=130
        button "Target" testId="target" height=30
        text "After" height=40
"#,
        (100, 100),
    );
    host.wheel(5., 70., 48.).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (48., 0.));
    host.resize((100, 180)).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (20., 0.));
    host.wheel(5., 70., 10.).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (20., 10.));

    // The button ends at 200 in the outer content. Tab reveals the last 10 pixels.
    host.stroke("Tab", Default::default(), false).unwrap();
    host.frame().unwrap();
    assert_eq!(focused(&host), "target");
    assert_eq!(nested(&host), (20., 20.));
    host.stroke("ArrowDown", Default::default(), false).unwrap();
    host.frame().unwrap();
    assert_eq!(nested(&host), (20., 38.));
    finger(&mut host, (5., 70.), &[(5., 80.), (5., 92.)]);
    assert_eq!(nested(&host), (8., 38.));
}

fn split() -> Host {
    support::boot(include_str!("split.contract"), (667, 200))
}

#[test]
fn split_rtl_places_the_sidebar_on_the_right() {
    let source = r##"routes nav:
  home "/" split Folders width=240 empty=Empty:
    item "/item" Empty
component App:
  view:
    main direction="rtl" width="100%" height="100%":
      outlet
component Folders:
  view:
    box position="absolute" inset=0 background-color="#aa2200"
component Empty:
  view:
    box position="absolute" inset=0 background-color="#003399"
"##;
    let host = support::boot(source, (667, 200));
    let frame = &host.presented().unwrap().frame;
    assert_eq!(frame.pixel(427, 50), Some(0xffaa2200));
    assert_eq!(frame.pixel(426, 50), Some(0xff003399));
}

#[test]
fn split_paints_both_sides_of_the_divider() {
    let host = split();
    let frame = &host.presented().unwrap().frame;
    assert_eq!(
        [319, 320, 666].map(|x| frame.pixel(x, 150).unwrap()),
        [0xffaa2200, 0xff003399, 0xff003399]
    );
}

#[test]
fn split_clicks_reach_the_placeholder_and_the_selected_detail() {
    let mut host = split();
    click(&mut host, (400., 20.));
    assert_eq!(text(&host, "total"), "Total 1");
    click(&mut host, (80., 20.));
    assert_eq!(host.url(), "/item");
    click(&mut host, (400., 20.));
    assert_eq!(host.url(), "/");
}

#[test]
fn split_wheel_only_scrolls_the_pane_under_the_pointer() {
    let mut host = split();
    for (x, offset) in [(400., 30.), (80., 30.)] {
        host.wheel(x, 80., 30.).unwrap();
        host.frame().unwrap();
        assert_eq!(port(&host, "port").offset, offset);
    }
    assert_eq!(shown(&host, "add"), Rect::snap(320., -30., 347., 44.));
}

#[test]
fn split_focus_follows_the_displayed_columns() {
    use exact_linux::{Direction, Key};
    let mut host = split();
    for (direction, name) in [
        (Direction::Right, "list"),
        (Direction::Right, "add"),
        (Direction::Left, "list"),
    ] {
        support::key(&mut host, Key::Arrow(direction));
        assert_eq!(focused(&host), name);
    }
}

#[test]
fn split_button_names_and_bounds_follow_reading_order() {
    let host = split();
    let scene = host.snapshot();
    let buttons: Vec<_> = scene
        .reading_order()
        .into_iter()
        .filter(|&id| scene.role(id) == Some(exact_scene::Role::Button))
        .map(|id| (scene.name(id).unwrap(), scene.window_frame(id).unwrap()))
        .collect();
    assert_eq!(
        buttons,
        [
            ("List".into(), (0., 0., 320., 44.)),
            ("Add".into(), (320., 0., 347., 44.))
        ]
    );
}

#[test]
fn split_collapsed_placeholder_skips_tab_and_enter() {
    let mut host = split();
    host.resize((599, 200)).unwrap();
    host.frame().unwrap();
    for key in ["Tab", "Tab", "Enter"] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
    }
    assert_eq!(host.url(), "/item");
    assert_eq!(shown(&host, "close"), Rect::snap(0., 0., 599., 44.));
}

#[test]
fn split_placeholder_loses_focus_and_keeps_its_state_while_collapsed() {
    let mut host = split();
    let add = host.find("add").unwrap();
    let scroll = host.find("port").unwrap();
    click_on(&mut host, "add");
    assert_eq!(host.focus(), Some(add));

    host.resize((599, 200)).unwrap();
    host.frame().unwrap();
    let scene = host.snapshot();
    assert!(scene.inert(add));
    assert!(!scene.reading_order().contains(&scroll));
    assert_eq!(host.focus(), None);
    let shown = host.presented().unwrap();
    assert!(shown.controls.iter().all(|c| c.node != add));
    assert!(shown.scrollers.is_empty());
    host.set_focus(Some(add));
    assert_eq!(host.focus(), None);
    host.wheel(400., 80., 30.).unwrap();
    host.press(add).unwrap();
    host.frame().unwrap();

    host.resize((667, 200)).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "total"), "Total 1");
    assert_eq!(port(&host, "port").offset, 0.);
    assert!(host.snapshot().reading_order().contains(&add));
    click_on(&mut host, "add");
    assert_eq!(text(&host, "total"), "Total 2");
}

#[cfg(feature = "drag-source")]
#[test]
fn seeded_lift_owns_one_visible_press_and_keeps_the_original_text() {
    let mut host = support::boot(
        r##"component App:
  state name = "朝 ☕"
  state clicked = false
  action edit:
    name = "New text"
  action open:
    clicked = true
  view:
    column:
      link href="#detail" testId="card" id=name press=open draggable=true dataTransfer=DataTransfer(text=name) width=160 height=32:
        text name
      button "Edit" testId="edit" press=edit height=32
      if clicked:
        text "Reader" testId="opened"
"##,
        (320, 240),
    );
    let at = centre(&host, "card");
    let other = centre(&host, "edit");
    let down = |host: &mut Host| {
        host.pointer_down(at.0, at.1).unwrap();
        host.frame().unwrap();
    };
    let up = |host: &mut Host| {
        host.pointer_up(at.0, at.1).unwrap();
        host.frame().unwrap();
    };
    assert!(host.take_drag_source(at).is_none());
    host.pointer_down(at.0, f32::NAN).unwrap();
    up(&mut host);
    assert!(host.find("opened").is_none());
    down(&mut host);
    assert!(host.take_drag_source(other).is_none());
    assert!(host.take_drag_source((f32::NAN, at.1)).is_none());
    host.pointer_leave();
    assert!(host.take_drag_source(at).is_none());
    down(&mut host);
    let held = host.take_drag_source(at).unwrap();
    assert!(host.take_drag_source(at).is_none());
    up(&mut host);
    assert!(host.find("opened").is_none());
    down(&mut host);
    host.press(host.find("edit").unwrap()).unwrap();
    assert!(host.take_drag_source(at).is_none());
    host.frame().unwrap();
    assert!(host.take_drag_source(at).is_none());
    assert_eq!(held.text(), "朝 ☕");
    down(&mut host);
    assert_eq!(host.take_drag_source(at).unwrap().text(), "New text");
    down(&mut host);
    up(&mut host);
    assert!(host.find("opened").is_some());
}

#[test]
fn seeded_pointer_count_and_point_belong_to_the_pressed_button() {
    let mut host = support::boot(
        r#"component App:
  state result = ""
  action pick(e: MouseEvent):
    result = `${e.detail} ${e.offsetX} ${e.offsetY}`
  view:
    column:
      button "Chart" appearance="none" height=48 margin-left=8 press=pick testId="chart"
      text result testId="result"
"#,
        (320, 200),
    );
    let rect = shown(&host, "chart");
    let (x, y) = (rect.x as f32 + 10., rect.y as f32 + 15.);
    let start = std::time::Instant::now();
    for (time, count) in [(100, 1), (250, 2), (1250, 1)] {
        let at = start + std::time::Duration::from_millis(time);
        host.pointer_down_at(x, y, at).unwrap();
        host.pointer_up(x, y).unwrap();
        host.frame().unwrap();
        assert_eq!(text(&host, "result"), format!("{count} 10 15"), "at {time}");
    }
    host.touch_down(7, x, y);
    host.touch_move(7, x + 2., y + 3.).unwrap();
    host.touch_up(7).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "result"), "1 12 18");
    finger(&mut host, (x, y), &[]);
    assert_eq!(text(&host, "result"), "1 10 15");
    host.pointer_down_at(x, y, start + std::time::Duration::from_millis(1300))
        .unwrap();
    host.pointer_up(x, y).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "result"), "1 10 15");
}

/// A display has no lock keys, so they are off.
#[test]
fn a_press_names_its_element_and_its_pointer() {
    let mut host = support::boot(
        r#"component App:
  state result = ""
  action pick(e: MouseEvent):
    result = `${e.target} ${e.pointerType}${e.getModifierState("CapsLock") ? " caps" : ""}`
  view:
    column:
      button press=pick testId="save" id="save" appearance="none" height=48 width=200:
        text "Save" id="label" width=80 height=30
      text result testId="result"
"#,
        (320, 200),
    );
    let save = shown(&host, "save");
    let edge = (save.x as f32 + 1., save.y as f32 + 1.);
    let label = (save.x as f32 + 20., save.y as f32 + 24.);
    click(&mut host, label);
    assert_eq!(text(&host, "result"), "label mouse");
    finger(&mut host, label, &[]);
    assert_eq!(text(&host, "result"), "label touch");
    click(&mut host, edge);
    assert_eq!(text(&host, "result"), "save mouse");
    host.press(host.find("save").unwrap()).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "result"), "save ");
}

#[cfg(feature = "dialogs")]
#[test]
fn seeded_click_uses_the_centered_dialog() {
    let source = PAGE.replace(
        "action press(which: string)\n    log = `${log}${which};`",
        "action press(which: string, e: MouseEvent)\n    log = `${e.offsetX} ${e.offsetY}`",
    );
    let mut host = support::boot(&source, (400, 480));
    click_on(&mut host, "ask");
    let r = shown(&host, "yes");
    click(&mut host, ((r.x + 5) as f32, (r.y + 6) as f32));
    assert_eq!(text(&host, "log"), "5 6");
}

#[test]
fn a_backdrop_covers_the_page_in_the_scheme_of_its_dialog() {
    let source = |scheme: &str, rows: &str, id: &str| {
        format!(
            r##"theme:
  veil="light-dark(#0000ff80, #00ff0080)"
component App:
  view:
    column width="100%" height="100%" background-color="#ff0000":
      button "Ask" command="show-modal" commandfor="{id}" testId="ask"
      dialog id="sure" closedby="any" width=100 height=60 {scheme} aria-label="Sure":
{rows}        text "Sure?" testId="sure-text"
      dialog id="plain" width=100 height=60 aria-label="Plain":
        text "Plain"
"##
        )
    };
    let block = |rows: &str| format!("        ::backdrop:\n          {rows}\n");
    let color = block("background-color=\"veil\"");
    let blur = block("backdrop-filter=\"blur(8px)\"");
    // The page is red. What covers it is half blue, half green, or the 30% black of the host.
    let (blue, green) = (0xff7f_0080, 0xff7f_8000);
    let host_dim = if cfg!(feature = "dialogs") {
        0xffb2_0000
    } else {
        0xffff_bfbf
    };
    for (scheme, rows, id, light, dark) in [
        ("", color.as_str(), "sure", blue, green),
        ("color-scheme=\"dark\"", &color, "sure", green, green),
        ("color-scheme=\"light\"", &color, "sure", blue, blue),
        ("", &blur, "sure", host_dim, host_dim),
        ("", &color, "plain", host_dim, host_dim),
    ] {
        let mut host = support::boot(&source(scheme, rows, id), (300, 200));
        let corner = |host: &mut Host| *host.stage().frame.pixels.last().unwrap();
        assert_eq!(
            corner(&mut host),
            0xffff_0000,
            "a closed dialog covers nothing"
        );
        click_on(&mut host, "ask");
        assert_eq!(corner(&mut host), light, "{scheme} {rows} {id}");
        host.set_dark(true);
        host.frame().unwrap();
        assert_eq!(corner(&mut host), dark, "{scheme} {rows} {id}, dark");
    }
}

fn right_to_left_rail(snap: &str) -> Host {
    let source = format!(
        r#"component App
  view
    column direction="rtl" width=320
      scroll display="flex" flex-direction="row" width=160 height=50 overflow-x="auto" overflow-y="hidden" scroll-snap-type="{snap}"
        for i in range(4) key=i
          button `Card ${{i}}` appearance="none" width=100 height=50 flex-shrink=0 scroll-snap-align="start" testId=`card-${{i}}`
"#
    );
    support::boot(&source, (320, 200))
}

#[test]
fn a_right_to_left_rail_starts_at_its_right_edge() {
    let host = right_to_left_rail("none");
    // The port ends at 320, and its content continues to the left.
    assert_eq!(shown(&host, "card-0").x, 220);
    assert_eq!(shown(&host, "card-1").x, 120);
}

#[cfg(feature = "pointing")]
#[test]
fn a_right_to_left_rail_scrolls_to_its_last_card() {
    use exact_linux::bars::Axis;
    let mut host = right_to_left_rail("none");
    host.wheel_turn(240., 20., Axis::Across, -45.).unwrap();
    host.frame().unwrap();
    assert_eq!(shown(&host, "card-0").x, 265);
    host.wheel_turn(240., 20., Axis::Across, -900.).unwrap();
    host.frame().unwrap();
    assert_eq!(shown(&host, "card-3").x, 160);

    // A card rests with its right edge at the right of the port.
    let mut host = right_to_left_rail("x mandatory");
    host.wheel_turn(240., 20., Axis::Across, -120.).unwrap();
    host.frame().unwrap();
    assert_eq!(shown(&host, "card-1").x, 220);
}

#[cfg(feature = "pointing")]
#[test]
fn seeded_click_after_scrolling_sideways() {
    let mut host = support::boot(
        r#"component App
  state log = ""
  action pick(e: MouseEvent)
    log = `${e.clientX} ${e.offsetX}`
  view
    column
      scroll width=160 height=80
        button "Chart" appearance="none" width=400 height=50 press=pick testId="chart"
      text log testId="log"
"#,
        (320, 200),
    );
    host.wheel_turn(40., 20., exact_linux::bars::Axis::Across, 45.)
        .unwrap();
    host.frame().unwrap();
    assert_eq!(shown(&host, "chart").x, -45);
    click(&mut host, (30., 20.));
    assert_eq!(text(&host, "log"), "30 75");
}

/// A painted slider marks what a GTK slider marks: each enabled suggestion that it can hold,
/// under the place of its thumb, while the marks have room.
#[cfg(feature = "slider")]
#[test]
fn a_painted_slider_marks_its_suggestions() {
    let source = |max: i32, list: &str, width, rtl| {
        let goal = max - 10;
        let turn = if rtl { r#" direction="rtl""# } else { "" };
        format!(
            r##"component App:
  state goal = {goal}
  view:
    column width=320 height=60 background-color="#ffffff"{turn}:
      input type="range" min=5 max={max} step=5 bind=goal testId="goal" aria-label="Minutes" width={width} height=40{list}
      datalist id="goals":
        option "5"
        option "10" disabled=true
        option "12"
        option "20"
        option "25"
        option "900"
"##
        )
    };
    // The columns below the rail that the slider paints outside its thumb.
    let marks = |source: String| {
        let plan = contract::compile(&source).unwrap();
        let mut host: Host = Host::boot(plan, "/", (), (), (320, 60)).unwrap();
        host.frame().unwrap();
        let slider = shown(&host, "goal");
        // Half a thumb is left free at each end of the rail.
        let (start, y) = (slider.x + 12, slider.y + slider.h / 2 + 6);
        let frame = &host.presented().unwrap().frame;
        let ink = |x: &i32| frame.pixel(*x, y) != frame.pixel(319, 59);
        let columns: Vec<_> = (0..320).filter(ink).map(|x| x - start).collect();
        (columns, slider.w - 24)
    };
    let list = r#" list="goals""#;
    let thumb = |at: i32| move |x: &i32| (x - at).abs() > 9;
    let (columns, w) = marks(source(25, list, 224, false));
    assert_eq!(w, 200);
    let seen: Vec<_> = columns.into_iter().filter(thumb(100)).collect();
    assert_eq!(seen, [-1, 0, 149, 150, 199, 200]);
    let (columns, _) = marks(source(25, list, 224, true));
    let seen: Vec<_> = columns.into_iter().filter(thumb(100)).collect();
    assert_eq!(seen, [-1, 0, 49, 50, 199, 200]);
    // Two marks would be closer than 8 pixels, and a slider without `list` has none.
    for (max, list, at) in [(500, list, 196), (25, "", 100)] {
        let (columns, _) = marks(source(max, list, 224, false));
        let seen: Vec<_> = columns.into_iter().filter(thumb(at)).collect();
        assert_eq!(seen, [0; 0], "{max}");
    }
}

/// A slider that sets a dial of the design draws the page in the colour of its value.
#[cfg(feature = "slider")]
#[test]
fn a_dragged_slider_moves_the_colours_that_follow_its_dial() {
    let boot = |plan| {
        let mut host: Host = Host::boot(plan, "/", (), (), (320, 100)).unwrap();
        host.frame().unwrap();
        host
    };
    let page = |host: &Host| host.presented().unwrap().frame.pixel(310, 90);
    let mut host = boot(support::dial::app());
    assert_eq!(page(&host), page(&boot(support::dial::fixed(295))));
    for (part, hue) in [(0.5, 180), (1., 360), (0., 0)] {
        let track = shown(&host, "hue");
        let y = track.y as f32 + track.h as f32 / 2.;
        // The press starts elsewhere on the track, and the release past its end counts as the end.
        host.pointer_down(track.x as f32 + track.w as f32 * 0.25, y)
            .unwrap();
        let x = track.x as f32 + track.w as f32 * part;
        host.pointer_up(x, y).unwrap();
        host.frame().unwrap();
        assert_eq!(page(&host), page(&boot(support::dial::fixed(hue))), "{hue}");
    }
}

/// A slider in an open dialog follows the pointer when an element before the dialog has the
/// dialog's `id` as its `testId`.
#[cfg(feature = "slider")]
#[test]
fn a_slider_moves_in_a_dialog_that_shares_its_name() {
    let source = r#"component App:
  state level = 0
  action pick(value: number):
    level = value
  view:
    column:
      text "Label" testId="sound"
      text `${level}` testId="level"
      button "Open" command="show-modal" commandfor="sound" testId="open"
      dialog id="sound" width=220 height=60 aria-label="Sound":
        input type="range" min=0 max=100 value=level input=pick aria-label="Level" testId="range" width=200 height=20
"#;
    let mut host = support::boot(source, (320, 200));
    host.press(host.find("open").unwrap()).unwrap();
    host.frame().unwrap();
    let track = shown(&host, "range");
    let y = track.y as f32 + track.h as f32 / 2.;
    host.pointer_down(track.x as f32 + track.w as f32 / 2., y)
        .unwrap();
    host.pointer_up((track.x + track.w) as f32, y).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "level"), "100");
}

/// Each control and each paint in the design's accent has it at the value of the dial, in a light
/// and a dark window: the frame is the one of an app that names the two colours.
#[cfg(feature = "slider")]
#[test]
fn controls_take_the_accent_that_follows_a_dial() {
    let boot = |plan, dark| {
        let mut host: Host = Host::boot(plan, "/", (), (), (320, 400)).unwrap();
        host.set_dark(dark);
        host.frame().unwrap();
        host
    };
    let slide = |host: &mut Host, part: f32| {
        let track = shown(host, "hue");
        let y = track.y as f32 + track.h as f32 / 2.;
        host.pointer_down(track.x as f32 + track.w as f32 * 0.25, y)
            .unwrap();
        host.pointer_up(track.x as f32 + track.w as f32 * part, y)
            .unwrap();
        host.frame().unwrap();
    };
    let frame = |host: &Host| host.presented().unwrap().frame.clone();
    for dark in [false, true] {
        let mut host = boot(support::dial::accents(None), dark);
        for (part, hue) in [(0.5, 180), (1., 360)] {
            let mut twin = boot(support::dial::accents(Some(hue)), dark);
            slide(&mut host, part);
            slide(&mut twin, part);
            let [ours, theirs] = [&host, &twin].map(frame);
            let same = ours.pixels.iter().zip(&theirs.pixels);
            let differ = same.filter(|(a, b)| a != b).count();
            assert_eq!(differ, 0, "pixels at {hue}, dark {dark}");
        }
        // A design that no dial changes gives its controls the accent too.
        let [designed, named] = [
            support::dial::designed(180),
            support::dial::accents(Some(180)),
        ];
        let [designed, named] = [designed, named].map(|plan| frame(&boot(plan, dark)).pixels);
        assert!(designed == named, "a fixed accent, dark {dark}");
    }
}

fn windows_host(source: &str) -> Host {
    const LINKS: exact_core_plan::Links =
        exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
    let links = exact_core_plan::Links {
        native: Some(&const { LINKS.native.unwrap().with_windows_display(false) }),
        ..LINKS.with_windows_events()
    };
    let plan = contract::compile(source).unwrap();
    let mut host = Host::boot_product(plan, "/", (), (), (320, 240), links).unwrap();
    host.frame().unwrap();
    host
}

#[test]
fn windows_parent_can_cancel_a_popover_button_without_a_handler() {
    let mut host = windows_host(
        r#"component App:
  state calls = 0
  action parent:
    if calls == 0:
      preventDefault()
    calls = calls + 1
  view:
    column:
      button press=parent aria-label="Parent":
        button "Open" popovertarget="menu" testId="open"
      column id="menu" popover="auto" role="menu" position="absolute" width=140:
        button "Choice" role="menuitem" testId="choice" height=44
      text `${calls}` testId="calls"
"#,
    );
    let choice = host.find("choice").unwrap();
    for (calls, visible) in [("1", false), ("2", true)] {
        click_on(&mut host, "open");
        let shown = host
            .presented()
            .unwrap()
            .controls
            .iter()
            .any(|c| c.node == choice);
        assert_eq!(
            (host.text("calls").as_deref(), shown),
            (Some(calls), visible)
        );
    }
}

#[test]
fn windows_a_dialog_with_the_menu_role_opens_as_a_menu_and_as_a_modal() {
    let mut host = windows_host(
        r#"component App:
  state picks = 0
  action pick:
    picks = picks + 1
  action review:
    showModal("menu")
  view:
    column:
      button "Open" popovertarget="menu" testId="open"
      button "Review" press=review testId="review"
      text `Picked ${picks}` testId="picks"
      dialog id="menu" popover="auto" role="menu" position="absolute" width=140:
        button "Choice" role="menuitem" testId="choice" height=44 press=pick popovertarget="menu" popovertargetaction="hide"
        button "Toggle" role="menuitem" testId="toggle" height=44 popovertarget="menu"
        button "Done" role="menuitem" testId="done" height=44 commandfor="menu" command="close"
"#,
    );
    let [open, choice] = ["open", "choice"].map(|id| host.find(id).unwrap());
    // Whether a press reaches the page and the choice.
    let shown = |host: &Host| {
        let controls = &host.presented().unwrap().controls;
        [open, choice].map(|node| controls.iter().any(|c| c.node == node))
    };
    assert_eq!(shown(&host), [true, false]);
    click_on(&mut host, "open");
    assert_eq!(shown(&host), [true, true]);
    click_on(&mut host, "done");
    assert_eq!(shown(&host), [true, true]);
    click_on(&mut host, "choice");
    assert_eq!(text(&host, "picks"), "Picked 1");
    assert_eq!(shown(&host), [true, false]);
    click_on(&mut host, "review");
    assert_eq!(shown(&host), [false, true]);
    // A popover command leaves an open modal dialog.
    click_on(&mut host, "choice");
    assert_eq!(shown(&host), [false, true]);
    assert_eq!(text(&host, "picks"), "Picked 2");
    assert!(!host.stale());
    host.press(host.find("toggle").unwrap()).unwrap();
    assert!(
        !host.stale(),
        "a popover command on a modal changed the frame"
    );
    click_on(&mut host, "done");
    assert_eq!(shown(&host), [true, false]);
}

#[test]
fn windows_parent_can_cancel_a_link_without_a_handler() {
    let mut host = windows_host(
        r#"routes nav:
  home "/"
  item "/item"
component App:
  state calls = 0
  action parent:
    if calls == 0:
      preventDefault()
    calls = calls + 1
  view:
    column:
      button press=parent aria-label="Parent":
        link "Next" href="/item" testId="next"
      text `${calls}` testId="calls"
"#,
    );
    for (calls, url) in [("1", "/"), ("2", "/item")] {
        click_on(&mut host, "next");
        assert_eq!(
            (host.text("calls").as_deref(), host.url().as_str()),
            (Some(calls), url)
        );
    }
}

#[test]
fn a_box_with_a_press_takes_a_click_and_the_keys() {
    let source = r#"component App
  state n = 0
  action press
    n = n + 1
  action inner
    n = n + 100
  view
    column width=160
      row role="option" press=press testId="song" width=160 height=40
        text "Song" width=60
        button "Share" press=inner testId="share" width=60 height=40
      text `${n}` testId="count"
"#;
    let mut host = support::boot(source, (160, 100));
    click(&mut host, (10., 10.));
    assert_eq!(text(&host, "count"), "1");
    assert_eq!(focused(&host), "song");
    host.key(exact_linux::Key::Ok).unwrap();
    host.frame().unwrap();
    assert_eq!(text(&host, "count"), "2");
    click_on(&mut host, "share");
    assert_eq!(text(&host, "count"), "102");
}

#[test]
fn seeded_space_presses_no_link() {
    let source = r#"component App
  state n = 0
  action press
    n = n + 1
  view
    column width=160
      row role="link" press=press testId="album" width=160 height=30
        text "Album"
      text "Artist" role="link" press=press testId="artist" height=20
      a "Site" href="https://example.com" press=press testId="site" height=20
      row role="button" press=press testId="play" width=160 height=30
        text "Play"
      text "Next" role="button" press=press testId="next" height=20
      text `${n}` testId="count"
"#;
    let mut host = support::boot(source, (160, 200));
    for (key, focus, count) in [
        ("Tab", "album", 0),
        (" ", "album", 0),
        ("Enter", "album", 1),
        ("Tab", "artist", 1),
        (" ", "artist", 1),
        ("Enter", "artist", 2),
        ("Tab", "site", 2),
        (" ", "site", 2),
        ("Enter", "site", 3),
        ("Tab", "play", 3),
        (" ", "play", 4),
        ("Tab", "next", 4),
        (" ", "next", 5),
    ] {
        host.stroke(key, Default::default(), false).unwrap();
        host.frame().unwrap();
        assert_eq!(focused(&host), focus, "{key:?}");
        assert_eq!(
            text(&host, "count"),
            count.to_string(),
            "{key:?} on {focus}"
        );
    }
}

/// A run that ignores the pointer hears it over a run in it that takes it, as in a browser.
#[cfg(all(feature = "pointing", feature = "text-links"))]
#[test]
fn a_run_that_ignores_the_pointer_hears_it_over_a_run_in_it() {
    let mut host = support::boot(
        r#"component App
  state log = ""
  action over(id: string, inside: bool)
    log = `${log}${id} ${inside}; `
  view
    column
      text font-size=20 height=40
        text "Page "
        text pointer-events="none" hover=over("run")
          text "ignores "
          text "takes" pointer-events="auto"
          text " ignores "
          text "hears" pointer-events="auto" hover=over("word")
      text log testId="log"
"#,
        (400, 200),
    );
    for x in 0..400 {
        host.pointer_move(x as f32, 15.).unwrap();
    }
    host.frame().unwrap();
    assert_eq!(
        text(&host, "log"),
        "run true; run false; run true; word true; word false; run false; "
    );
}
