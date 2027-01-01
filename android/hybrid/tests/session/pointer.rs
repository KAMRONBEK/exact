//! The pointer events of an element on the canvas, from the wire flag to the action.

use super::*;
use exact_scene::NativeEvent::{
    self, PointerCancel as CANCEL, PointerDown as DOWN, PointerMove as MOVE, PointerUp as UP,
};

const TALKS: &str = r#"component App:
  state log = ""
  state locked = false
  state gone = false
  state covered = false
  state hidden = false
  action down(e: PointerEvent):
    log = `${log}down ${e.pointerType} ${e.offsetX},${e.offsetY} ${e.clientX},${e.clientY} ${e.buttons} ${e.pressure} ${e.pointerId} ${e.isPrimary} ${e.shiftKey};`
  action move(e: PointerEvent):
    log = `${log}move ${e.offsetX};`
  action up(e: PointerEvent):
    log = `${log}up ${e.offsetX} ${e.buttons};`
  action cancel(e: PointerEvent):
    log = `${log}cancel ${e.offsetX} ${e.buttons};`
  action over(inside: bool, e: PointerEvent):
    log = `${log}${inside} ${e.buttons};`
  action lock:
    locked = true
  action remove:
    gone = true
  action cover:
    covered = true
  action hide:
    hidden = true
  view:
    main width=390 height="100%":
      text log testId="log"
      button "Lock" press=lock testId="lock"
      button "Remove" press=remove testId="remove"
      button "Cover" press=cover testId="cover"
      button "Hide" press=hide testId="hide"
      column inert=covered display=(hidden ? "none" : "flex"):
        if !gone:
          button "Talk" hover=over pointerdown=down pointermove=move pointerup=up pointercancel=cancel disabled=locked testId="talk"
        button "Plain" pointerdown=down pointerup=up disabled=locked testId="plain"
        button "Ends" pointercancel=cancel disabled=locked testId="ends"
        button "Tap" press=lock testId="tap"
"#;

struct App {
    session: Session,
    scene: wire::Mirror,
    now: u64,
}

impl App {
    fn open() -> Self {
        let plan = contract::compile(TALKS).unwrap();
        Self::boot(&plan)
    }

    fn boot(plan: &exact_plan::Plan) -> Self {
        let mut session = Session::boot(
            &plan.encode(),
            1,
            exact_engine_api::DEFAULT_VIEWPORT,
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut scene = wire::Mirror::default();
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
        Self {
            session,
            scene,
            now: 1,
        }
    }

    fn show(&mut self) {
        while let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.scene.apply(&delta);
        }
    }

    fn node(&self, name: &str) -> (u32, u32) {
        let id = self.scene.by_test_id(name).unwrap();
        (id, self.scene.nodes[&id].generation)
    }

    fn send(&mut self, (id, generation): (u32, u32), kind: NativeEvent, value: &str) -> bool {
        self.now += 1;
        let revision = self.scene.revision;
        let (kind, now) = (kind as u32, self.now);
        let sent = self
            .session
            .native_event(revision, id, generation, kind, value.into(), now);
        self.show();
        sent
    }

    fn press(&mut self, name: &str) {
        let (id, generation) = self.node(name);
        self.now += 1;
        assert!(self
            .session
            .press(self.scene.revision, id, generation, self.now));
        self.show();
    }

    fn text(&self, name: &str) -> String {
        self.scene.texts_under(self.node(name).0).concat()
    }

    #[cfg(any(exact_android_canvas, exact_field_commands))]
    fn button_states(&self) -> [String; 2] {
        ["btn-a-state", "btn-b-state"].map(|name| self.text(name))
    }

    /// What the actions heard since the last call.
    fn heard(&self, before: &str) -> String {
        let log = self.text("log");
        log.strip_prefix(before).unwrap().to_owned()
    }
}

const HELD: &str = "3,4,23,24,0.25,1,17";
const LIFTED: &str = "5,4,25,24,0,0,16";

#[test]
fn a_hold_reports_the_finger_and_ends_with_a_release_or_a_cancel() {
    let mut app = App::open();
    let hears = |name| app.scene.nodes[&app.node(name).0].pointer;
    assert_eq!(
        ["talk", "plain", "ends", "tap"].map(hears),
        [Some(true), Some(false), Some(false), None]
    );
    let talk = app.node("talk");
    assert!(app.send(talk, DOWN, HELD));
    assert!(app.send(talk, MOVE, "4,4,24,24,0.5,1,16"));
    assert!(app.send(talk, UP, LIFTED));
    let held = "down touch 3,4 23,24 1 0.25 1 true true;";
    let first = format!("{held}move 4;up 5 0;");
    assert_eq!(app.heard(""), first);
    assert!(app.send(talk, DOWN, HELD));
    assert!(app.send(talk, CANCEL, LIFTED));
    let second = format!("{first}{held}cancel 5 0;");
    assert_eq!(app.heard(&first), format!("{held}cancel 5 0;"));
    // Without a `pointercancel` action the press ends with `pointerup`.
    let plain = app.node("plain");
    assert!(!app.send(plain, MOVE, "4,4,24,24,0.5,1,16"));
    assert!(app.send(plain, CANCEL, LIFTED));
    assert_eq!(app.heard(&second), "up 5 0;");
    let ends = app.node("ends");
    assert!(!app.send(ends, UP, LIFTED));
    assert!(app.send(ends, CANCEL, "6,4,26,24,0,0,16"));
    assert_eq!(app.heard(&second), "up 5 0;cancel 6 0;");
}

#[test]
fn a_hold_ends_once_on_an_element_that_the_app_disabled_covered_or_hid() {
    for (change, kind) in [
        ("lock", UP),
        ("lock", CANCEL),
        ("cover", CANCEL),
        ("cover", UP),
        ("hide", CANCEL),
    ] {
        let mut app = App::open();
        let (talk, plain, tap) = (app.node("talk"), app.node("plain"), app.node("tap"));
        app.press(change);
        assert!(app.send(talk, kind, LIFTED), "{change} {kind:?}");
        assert_eq!(app.heard(""), "cancel 5 0;", "{change} {kind:?}");
        assert!(app.send(plain, kind, LIFTED), "{change} {kind:?}");
        assert_eq!(app.heard("cancel 5 0;"), "up 5 0;", "{change} {kind:?}");
        // It starts no other press, and an element without an action hears nothing. The canvas
        // finds no hidden element under a finger.
        if change != "hide" {
            app.send(talk, DOWN, HELD);
        }
        app.send(tap, kind, LIFTED);
        assert_eq!(app.heard("cancel 5 0;up 5 0;"), "", "{change} {kind:?}");
    }
}

#[test]
fn an_element_that_left_hears_nothing_and_a_broken_record_is_refused() {
    let mut app = App::open();
    let talk = app.node("talk");
    for (kind, record) in [
        (DOWN, ""),
        (DOWN, "3,4,23,24,0.5,0,16"),
        (DOWN, "3,4,23,24,0.5,1,48"),
        (UP, "3,4,23,24,0.5,1,16"),
        (CANCEL, "3,4,23,24,0.5,1,16"),
        (MOVE, "3,4,23,24,2,1,16"),
    ] {
        assert!(!app.send(talk, kind, record), "{kind:?} {record}");
    }
    app.press("remove");
    assert!(!app.send(talk, CANCEL, LIFTED));
    assert_eq!(app.heard(""), "");
}

#[cfg(any(exact_android_canvas, exact_field_commands))]
#[path = "../../../../engine/core-engine/tests/fixtures/button_core.rs"]
mod button_core;

#[cfg(exact_android_canvas)]
#[test]
fn button_core_android_pointer_down_up_cancel_disabled_parity() {
    for plan in button_core::plans(false, true) {
        assert!(exact_core_plan::pointer_events(&plan));
        let mut app = App::boot(&plan);
        let (a, b) = (app.node("btn-a"), app.node("btn-b"));
        for id in [a.0, b.0] {
            assert_eq!(app.scene.nodes[&id].pointer, Some(false));
        }
        let mut counts = String::from("A:0 B:0 ");
        for (node, kind, value, note, states) in [
            (a, DOWN, HELD, "A:down:1;", ["D:B", "U:B"]),
            (a, UP, LIFTED, "A:up:0;", ["U:B", "U:B"]),
            (b, DOWN, HELD, "B:down:1;", ["U:B", "D:B"]),
            (b, CANCEL, LIFTED, "B:cancel:0;", ["U:B", "U:B"]),
            (a, DOWN, HELD, "A:down:1;", ["D:B", "U:B"]),
        ] {
            assert!(app.send(node, kind, value));
            counts.push_str(note);
            assert_eq!(app.text("counts"), counts);
            assert_eq!(app.button_states(), states);
        }
        app.press("toggle-load-a");
        assert!(app.send(a, CANCEL, LIFTED));
        assert!(!app.send(a, DOWN, HELD));
        counts.push_str("A:cancel:0;");
        assert_eq!(app.text("counts"), counts);
        assert_eq!(app.button_states(), ["U:B", "U:B"]);
        assert!(app.send(b, DOWN, HELD));
        assert!(app.send(b, UP, LIFTED));
        assert_eq!(app.text("counts"), format!("{counts}B:down:1;B:up:0;"));
        assert_eq!(app.button_states(), ["U:B", "U:B"]);
    }
}

#[cfg(exact_field_commands)]
#[test]
fn button_core_android_focus_and_disabled_parity() {
    for plan in button_core::plans(true, false) {
        let mut app = App::boot(&plan);
        let (a, b) = (app.node("btn-a"), app.node("btn-b"));
        for (command, kind) in [("cmd-focus-a", 3), ("cmd-blur-a", 4)] {
            app.press(command);
            assert_eq!(app.scene.reveals, [[a.0, kind, 0, 0, 0, 0]]);
        }
        assert!(app.send(a, NativeEvent::Focus, ""));
        assert_eq!(app.button_states(), ["U:F", "U:B"]);
        assert!(app.send(a, NativeEvent::Blur, ""));
        assert!(app.send(b, NativeEvent::Focus, ""));
        assert_eq!(app.button_states(), ["U:B", "U:F"]);
        app.press("toggle-load-a");
        app.now += 1;
        assert!(!app.session.press(app.scene.revision, a.0, a.1, app.now));
        app.press("btn-b");
        assert_eq!(app.text("counts"), "A:0 B:1 B;");
        assert_eq!(app.button_states(), ["U:B", "D:F"]);
    }
}

#[test]
fn hover_reports_the_crossing_pointer() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action over(inside: bool, e: PointerEvent):
    log = `${inside} ${e.pointerType} ${e.offsetX},${e.offsetY} ${e.clientX},${e.clientY} ${e.shiftKey} ${e.isPrimary} ${e.button}`
  action down(e: PointerEvent):
    log = e.pointerType
  view:
    column id="row":
      box testId="pad" width=160 height=80 border="4px solid red" hover=over pointerdown=down
      text log testId="log"
"#,
    ).unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert_ne!(app.scene.nodes[&pad.0].flags & flag::NATIVEHOVER, 0);
    assert!(app.send(pad, DOWN, "20,20,40,130,0.5,1,1"));
    assert_eq!(app.text("log"), "mouse");
    for bad in [
        "",
        "20,20,40,130,0,0,49",
        "20,20,40,130,0,0,16",
        "20,20,40,130,0,0,1,2",
    ] {
        assert!(!app.send(pad, NativeEvent::HoverEnter, bad));
    }
    for (kind, flags, expected) in [
        (NativeEvent::HoverEnter, 1, "true mouse"),
        (NativeEvent::HoverLeave, 1, "false mouse"),
        (NativeEvent::HoverEnter, 33, "true pen"),
        (NativeEvent::HoverLeave, 33, "false pen"),
    ] {
        assert!(app.send(pad, kind, &format!("20,20,40,130,0,0,{flags}")));
        assert_eq!(
            app.heard(""),
            format!("{expected} 16,16 40,130 true true -1")
        );
    }
}

#[test]
fn boolean_hover_does_not_subscribe_a_canvas_to_crossings() {
    let plan = contract::compile(
        r#"component App:
  state seen = false
  action down(e: PointerEvent):
    seen = e.shiftKey
  action over(inside: bool):
    seen = inside
  view:
    box testId="pad" width=40 height=40 hover=over pointerdown=down
"#,
    )
    .unwrap();
    assert!(!plan.reads_event_facts());
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert_eq!(app.scene.nodes[&pad.0].flags & flag::NATIVEHOVER, 0);
    assert!(app.send(pad, DOWN, "20,20,40,130,0.5,1,1"));
}

#[test]
fn hover_leave_reaches_only_a_mounted_handler() {
    for (change, buttons) in [("lock", 2), ("cover", 4), ("remove", 32)] {
        let mut app = App::open();
        let talk = app.node("talk");
        let sample = format!("20,20,40,130,0.5,{buttons},32");
        assert!(app.send(talk, NativeEvent::HoverEnter, &sample));
        app.press(change);
        let delivered = app.send(talk, NativeEvent::HoverLeave, &sample);
        assert_eq!(delivered, change != "remove");
        let mut expected = format!("true {buttons};");
        if delivered {
            expected.push_str(&format!("false {buttons};"));
        }
        assert_eq!(app.text("log"), expected);
    }
}

#[cfg(all(
    exact_android_canvas,
    exact_android_pointer_facts,
    exact_context_events,
    exact_pointer_events
))]
#[test]
fn contact_facts_reach_the_card_and_hover_names_the_card_itself() {
    let plan = contract::compile(r#"component App:
  state log = ""
  action drag(e: PointerEvent):
    log = `${e.target} ${e.width} ${e.height} ${e.movementX} ${e.movementY} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")} ${e.getModifierState("ScrollLock")}`
  action over(inside: bool, e: PointerEvent):
    log = `${e.target} ${e.width} ${e.movementX} ${e.getModifierState("NumLock")} ${e.getModifierState("ScrollLock")}`
  view:
    column:
      box id="card" testId="pad" width=160 height=80 hover=over pointerdown=drag pointermove=drag pointerup=drag pointercancel=drag contextmenu=drag:
        box id="handle" width=60 height=40
      text log testId="log"
"#).unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    for bad in ["0,9,0,0", "6,NaN,0,0", "6,9,1,0", "6,9,0", "6,9,0,0,0"] {
        assert!(!app.send(pad, DOWN, &format!("10,10,10,10,0.5,1,16|{bad}")));
    }
    for suffix in ["!", "@10,10", "|6,9,0,0!", "|6,9,0,0@10,10"] {
        assert!(!app.send(pad, DOWN, &format!("10,10,10,10,0.5,1,16{suffix}")));
        assert!(!app.send(
            pad,
            NativeEvent::Contextmenu,
            &format!("10,10,10,10,0,0,16{suffix}")
        ));
    }
    for (kind, sample, expected) in [
        (
            NativeEvent::HoverEnter,
            "10,10,10,10,0,0,384",
            "card 1 0 true true",
        ),
        (
            DOWN,
            "10,10,10,10,0.5,1,80|6,9,0,0",
            "handle 6 9 0 0 true false false",
        ),
        (
            MOVE,
            "13,8,13,8,0.5,1,400|5,7,3,-2@10,10",
            "handle 5 7 3 -2 false true true",
        ),
        (
            MOVE,
            "90,8,90,8,0.5,1,16|1,1,77,0@10,10",
            "handle 1 1 77 0 false false false",
        ),
        (
            CANCEL,
            "90,8,90,8,0,0,16!@10,10",
            "card 1 1 0 0 false false false",
        ),
        (
            DOWN,
            "10,10,10,10,0.5,1,0",
            "handle 1 1 0 0 false false false",
        ),
        (
            MOVE,
            "14,10,14,10,0.5,1,0|1,1,4,0",
            "handle 1 1 4 0 false false false",
        ),
        (
            MOVE,
            "15,10,15,10,0.5,1,0|1,1,1,0",
            "handle 1 1 1 0 false false false",
        ),
        (UP, "15,10,15,10,0,0,0!", "card 1 1 0 0 false false false"),
        (
            NativeEvent::Contextmenu,
            "10,10,10,10,0,0,464|6,9,0,0",
            "handle 6 9 0 0 true true true",
        ),
    ] {
        assert!(app.send(pad, kind, sample), "{kind:?}");
        assert_eq!(app.text("log"), expected);
    }
}

#[cfg(all(exact_android_canvas, exact_context_events))]
#[test]
fn pen_secondary_button_opens_a_menu_without_optional_fields() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action menu(e: PointerEvent):
    log = `${e.pointerType} ${e.button}`
  view:
    column:
      box testId="pad" width=160 height=80 contextmenu=menu
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert!(app.send(pad, NativeEvent::Contextmenu, "10,10,10,10,0,2,32"));
    assert_eq!(app.text("log"), "pen 2");
}

#[cfg(all(exact_android_canvas, exact_pointer_events, exact_event_facts))]
#[test]
fn pointer_suffix_requires_pointer_facts() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action drag(e: PointerEvent):
    log = e.pointerType
  action key(key: string, e: KeyboardEvent):
    log = e.target
  view:
    column keydown=key:
      box testId="pad" width=160 height=80 pointerdown=drag
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert_eq!(
        app.send(pad, DOWN, "1,1,1,1,0.5,1,16|6,9,0,0"),
        cfg!(exact_android_pointer_facts)
    );
}

#[cfg(all(
    exact_android_canvas,
    exact_pointer_events,
    exact_android_pointer_facts
))]
#[test]
fn before_capture_the_mouse_hits_visible_boxes() {
    let plan = contract::compile(r#"component App:
  state log = ""
  action drag(e: PointerEvent):
    log = e.target
  view:
    column:
      row:
        box id="card" testId="pad" width=160 height=80 pointerdown=drag pointermove=drag pointerup=drag:
          box width=60 height=40 border-radius=20 overflow="hidden":
            box id="child" width=60 height=40
        box id="next" width=60 height=80
      text log testId="log"
"#).unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    let mut hits = Vec::new();
    for (kind, x) in [
        (DOWN, 1),
        (UP, 1),
        (DOWN, 20),
        (UP, 20),
        (DOWN, 159),
        (MOVE, 161),
    ] {
        assert!(app.send(
            pad,
            kind,
            &format!("{x},1,{x},1,0,{},0", u8::from(kind != UP))
        ));
        hits.push(app.text("log"));
    }
    assert_eq!(hits, ["card", "card", "child", "child", "card", "next"]);
}

#[cfg(all(
    exact_android_canvas,
    exact_android_pointer_facts,
    exact_pointer_events
))]
#[test]
fn three_listeners_hear_the_down_before_the_button() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/gestures/down-capture/app.contract"
    ))
    .unwrap();
    let mut app = App::boot(&plan);
    for (target, y, client_y, expected) in [
        ("card", 25, 105, "card M I D"),
        ("stop", 25, 155, "stop M"),
        ("prevent", 25, 205, "prevent M I D"),
        // A disabled button cannot take the touch. The canvas sends it to its container.
        ("inner", 175, 255, "off M I D"),
        ("inner", 225, 305, "plain M I"),
    ] {
        let sample = format!("80,{y},92,{client_y},0.5,1,16|6,9,0,0");
        assert!(app.send(app.node(target), DOWN, &sample));
        assert_eq!(app.text("log"), expected);
    }
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn capture_inside_a_drag_leaves_the_contact_with_the_pad() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action capture:
    log = "capture"
  action down(owner: string):
    log = log + " " + owner
  action motion:
    log = log + " move"
  action up:
    log = log + " up"
  view:
    column:
      column testId="pad" pointerdown=down("pad") pointermove=motion pointerup=up:
        box testId="child" width=80 height=60 pointerdowncapture=capture:
          box testId="nested" width=30 height=30 pointerdown=down("nested")
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert_eq!(app.scene.nodes[&app.node("child").0].pointer, Some(false));
    assert!(app.send(app.node("nested"), DOWN, "10,10,10,10,0.5,1,16"));
    assert_eq!(app.text("log"), "capture nested");
    assert!(app.send(pad, DOWN, "50,10,50,10,0.5,1,16"));
    assert!(app.send(pad, MOVE, "120,10,120,10,0.5,1,16"));
    assert!(app.send(pad, UP, "120,10,120,10,0,0,16"));
    assert_eq!(app.text("log"), "capture pad move up");
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn capture_only_visits_children_inside_the_clip() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action outer:
    log = "outer"
  action inside:
    log = log + " inner"
  view:
    column:
      box testId="pad" width=100 height=100 pointerdowncapture=outer:
        box width=60 height=40 border-radius=20 overflow="hidden":
          button "Child" width=60 height=40 disabled=true pointerdown=inside
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    for (x, expected) in [(1, "outer"), (20, "outer inner")] {
        assert!(app.send(app.node("pad"), DOWN, &format!("{x},1,{x},1,0.5,1,16")));
        assert_eq!(app.text("log"), expected);
    }
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn capture_measures_each_listener_from_its_padding_edge() {
    let source = r#"component App:
  state log = ""
  action record(e: PointerEvent):
    log = log + `[${e.offsetX},${e.offsetY}]`
  view:
    column:
      column border="3px solid red" pointerdowncapture=record:
        box testId="pad" width=100 height=100 transform="translateX(20px)" border="4px solid red" pointerdowncapture=record pointerdown=record
      text log testId="log"
"#;
    let check = |source: &str, sample, expected: &str| {
        let plan = contract::compile(source).unwrap();
        let mut app = App::boot(&plan);
        assert!(app.send(app.node("pad"), DOWN, sample));
        assert_eq!(app.text("log"), expected);
    };
    let plain = source.replace(r#" transform="translateX(20px)""#, "");
    check(&plain, "20,15,23,18,0.5,1,16", "[20,15][16,11][16,11]");
    #[cfg(exact_transforms)]
    check(source, "20,15,43,18,0.5,1,16", "[40,15][16,11][16,11]");
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn capture_around_a_move_listener() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action outer:
    log = "capture"
  action down:
    log = log + " down"
  action motion:
    log = log + " move"
  view:
    column:
      column pointerdowncapture=outer pointerdown=down:
        box testId="move" width=80 height=60 pointermove=motion
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("move");
    assert!(app.send(pad, DOWN, "10,10,10,10,0.5,1,16"));
    assert!(app.send(pad, MOVE, "12,10,12,10,0.5,1,16"));
    assert_eq!(app.text("log"), "capture down move");
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn capture_needs_the_offset_during_a_drag_even_without_a_target_reader() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action observe(e: PointerEvent):
    log = `${e.offsetY}`
  action identify(label: string, e: PointerEvent):
    log = `${log} ${label} ${e.offsetY}`
  view:
    column:
      scroll height=100 testId="list" pointerdowncapture=observe:
        column:
          box height=100 pointerdown=identify("first")
          box height=100 pointerdown=identify("second")
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let port = app.node("list");
    assert_eq!(app.session.quiet_interval(port.0), None);
    assert!(app.session.scroll(port.0, 100., app.now));
    app.show();
    assert!(app.send(port, DOWN, "20,36,20,36,0.5,1,16"));
    assert_eq!(app.text("log"), "36 second 36");
}

#[cfg(all(exact_android_canvas, exact_pointer_events))]
#[test]
fn a_disabled_parent_cannot_take_the_childs_capture() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action hear:
    log = "capture"
  action down:
    log = log + " down"
  view:
    column:
      column disabled=true pointerdown=down:
        box testId="pad" width=100 height=50 pointerdowncapture=hear
      text log testId="log"
"#,
    )
    .unwrap();
    let mut app = App::boot(&plan);
    let pad = app.node("pad");
    assert_eq!(app.scene.nodes[&pad.0].pointer, Some(false));
    assert!(app.send(pad, DOWN, "20,15,20,15,0.5,1,16"));
    assert_eq!(app.text("log"), "capture down");
}
