#![cfg(exact_native)]

use super::*;
use exact_scene::NativeEvent::{self, *};

const CONTROLS: &str = r#"component App
  state trace = "!"
  state turns = 0
  state mode = 0
  action next
    turns = turns + 1
  action swap
    mode = mode + 1
  action more
    showModal("other")
  action heard(name: string)
    trace = trace + name
  action typed(value: string)
    trace = trace + "I"
  action check(on: bool)
    trace = trace + "I"
  view
    column
      button "Next" press=next testId="next"
      button "Swap" press=swap testId="swap"
      button "More" press=more testId="more"
      text `${turns}`
      if mode == 0
        button "Act" press=heard("A") testId="act"
        input type="checkbox" aria-label="Check" change=check testId="check"
        input type="search" aria-label="Field" input=typed focus=heard("F") blur=heard("B") cancel=heard("C") keydown=typed submit=heard("S") testId="field"
        dialog id="ask" close=heard("D") cancel=heard("C") testId="ask"
          text "Ask"
      if mode == 1
        button "Act" press=heard("a") testId="act"
        input type="checkbox" aria-label="Check" change=check testId="check"
        input type="search" aria-label="Field" blur=heard("b") cancel=heard("c") testId="field"
        dialog id="ask" close=heard("d") cancel=heard("c") testId="ask"
          text "Ask"
      dialog id="other" testId="other"
        text "Other"
"#;

fn controls() -> Host {
    let mut h = Host::new(&contract::compile(CONTROLS).unwrap());
    assert!(h.engine.select_dialog_commands().unwrap());
    h.engine.install_field_submit();
    h.engine.install_field_policy();
    h.engine.install_key_receiver();
    h.engine.open("/").unwrap();
    h.apply(&Op::Present);
    h
}

fn target(h: &mut Host, name: &str) -> Target {
    let node = h.node(name);
    let generation = h.scene.item(node).unwrap().node.generation;
    Target::new(h.scene.header.revision, node, generation)
}

fn native(kind: NativeEvent) -> impl Fn(Target) -> Event {
    move |target| Event::Native {
        target,
        kind,
        request: 7,
        value: match kind {
            Key => "a\na\nfalse\nfalse".into(),
            ControlChange => "true".into(),
            _ => String::new(),
        },
    }
}

fn post(h: &mut Host, target: Target, input: Event) {
    let shown = h.engine.shown_identity();
    let posted = h
        .engine
        .post_shown(shown, target.revision, target.generation, input);
    assert_eq!(posted, Verdict::Queued);
}

fn trace(h: &Host) -> String {
    let trace = h.engine.session.as_ref().unwrap().slot_by_name("trace");
    trace.unwrap().as_str().unwrap().into()
}

type Input = Box<dyn Fn(Target) -> Event>;

#[test]
fn a_control_of_a_refused_frame_hears_nothing_after_the_next_frame() {
    let press = |t: Target| Event::Press { node: t.node };
    let text = |t: Target| Event::Text {
        node: t.node,
        text: "new".into(),
    };
    let submit = |target| Event::Submit { target };
    let cases: [(&str, Input, &str); 10] = [
        ("act", Box::new(press), "!A"),
        ("act", Box::new(native(Activate)), "!A"),
        ("check", Box::new(native(ControlChange)), "!I"),
        ("field", Box::new(text), "!I"),
        ("field", Box::new(submit), "!S"),
        ("field", Box::new(native(Focus)), "!F"),
        ("field", Box::new(native(Blur)), "!B"),
        ("field", Box::new(native(Key)), "!I"),
        ("field", Box::new(native(RequestClose)), "!C"),
        ("ask", Box::new(native(Close)), "!D"),
    ];
    for (index, (name, input, heard)) in cases.into_iter().enumerate() {
        let mut h = controls();
        let _ = h.engine.shown_identity();
        h.apply(&Op::Press("next"));
        let refused = h.engine.take_revision().unwrap().unwrap().header;
        let receipt = Acknowledgement::new(refused.session, refused.revision, refused.generation);
        assert_eq!(h.engine.refuse(receipt), Verdict::Accepted);
        h.apply(&Op::Present);
        let live = target(&mut h, name);
        let lost = Target::new(refused.revision, live.node, live.generation);
        assert!(lost.revision < live.revision);
        post(&mut h, lost, input(lost));
        post(&mut h, live, input(live));
        assert_eq!(h.engine.run(), Verdict::Dropped, "{index} {name}");
        assert_eq!(h.engine.run(), Verdict::Accepted, "{index} {name}");
        assert_eq!(trace(&h), heard, "{index} {name}");
    }
}

#[test]
fn a_queued_response_reaches_only_the_dialog_that_asked() {
    for (name, kind, heard) in [
        ("ask", RequestClose, "!c"),
        ("ask", Close, "!d"),
        ("field", RequestClose, "!c"),
    ] {
        let mut h = controls();
        let old = target(&mut h, name);
        let swap = target(&mut h, "swap");
        post(&mut h, swap, Event::Press { node: swap.node });
        post(&mut h, old, native(kind)(old));
        assert_eq!(h.engine.run(), Verdict::Accepted);
        assert_eq!(h.engine.run(), Verdict::Dropped, "{name} {kind:?}");
        h.apply(&Op::Present);
        let new = target(&mut h, name);
        assert_ne!((old.node, old.generation), (new.node, new.generation));
        // The old response arrives once more, now that a dialog can have its node again.
        post(&mut h, old, native(kind)(old));
        post(&mut h, new, native(kind)(new));
        assert_eq!(h.engine.run(), Verdict::Dropped, "{name} {kind:?}");
        assert_eq!(h.engine.run(), Verdict::Accepted, "{name} {kind:?}");
        assert_eq!(trace(&h), heard);
    }
}

#[test]
fn a_close_request_is_not_refused_by_the_opening_of_another_dialog() {
    use exact_engine_api::{DialogAction, DialogCommands};
    let mut h = controls();
    let (more, ask) = (target(&mut h, "more"), target(&mut h, "ask"));
    let other = h.node("other");
    h.engine.set_presented_dialogs(&[ask.node]);
    post(&mut h, more, Event::Press { node: more.node });
    post(&mut h, ask, native(RequestClose)(ask));
    assert_eq!(h.engine.run(), Verdict::Accepted);
    assert_eq!(h.engine.run(), Verdict::Accepted);
    let decision = h.engine.native_decision();
    assert_eq!((decision.request, decision.allowed), (7, 1));
    let frame = h.engine.take_revision().unwrap().unwrap().header;
    let receipt = Acknowledgement::new(frame.session, frame.revision, frame.generation);
    let commands = h.engine.acknowledge_dialogs(receipt).unwrap();
    let commands: Vec<_> = commands.iter().map(|c| (c.target, c.action)).collect();
    assert_eq!(commands, [(other, DialogAction::ShowModal)]);
}

const HELD: &str = r#"component App
  state trace = "!"
  state turns = 0
  action next
    turns = turns + 1
  action heard(name: string)
    trace = trace + name
  action let_go(e: ScrollDragEvent)
    trace = trace + "G"
  action rested(e: SnapEvent)
    trace = trace + "N"
  action over(name: string, on: bool)
    trace = trace + name
  action valued(name: string, value: string)
    trace = trace + name
  action moved(name: string, x: number, y: number)
    trace = trace + name
  action released(vx: number, vy: number)
    trace = trace + `${vx}`
  action pinched(name: string, scale: number, x: number, y: number)
    trace = trace + name
  action went(e: FrameNavigation)
    trace = trace + "W"
  view
    column
      button "Next" press=next testId="next"
      text `${turns}`
      ELEMENT testId="held" height=20
"#;

const HOVER: &str = r#"button "a" hover=over("H")"#;
const DROP: &str =
    r#"view dropAccept="x-exact/card" drop=heard("D") dragover=heard("o") dragleave=heard("L")"#;
const DRAG: &str = r#"link "a" href="/card" draggable=true dataTransfer=DataTransfer(text="Card") dragstart=heard("s") dragend=heard("E")"#;
const PINCH: &str = r#"view gesture="pinch" pinch=pinched("i") pinchrelease=pinched("Z")"#;
const COMPOSE: &str =
    r#"input aria-label="Field" compositionstart=valued("c") compositionend=valued("C")"#;
const KEYS: &str = r#"input aria-label="Keys" keydown=valued("k") keyup=valued("K")"#;
const SCROLL: &str = r#"scroll scrolldragstart=heard("d") scrolldragend=let_go"#;
const SNAP: &str = r#"scroll scroll-snap-type="y mandatory" scrollsnapchange=rested"#;
const PRESS: &str = r#"view pointerdown=heard("u") pointerup=heard("U") pointercancel=heard("X")"#;
const LIFT: &str = r#"view pointerdown=heard("u") pointerup=heard("U")"#;
const PAN: &str = r#"view pan=moved("p") panrelease=released pancancel=heard("Q")"#;
const SLIDE: &str = r#"view pan=moved("p") panrelease=released"#;
const PAGE: &str = r#"iframe src="data:text/html,Hello" sandbox="" navigate=went width=80"#;
const READ: &str = r#"view accessibilityfocuschange=over("V")"#;

#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    /// The frame on screen, while the frame after a refused one is still to come.
    Shown,
    /// The refused frame, before and after the next one is on screen.
    Refused,
    RefusedThenShown,
    /// The next frame, which is on screen.
    Next,
}

/// What the app heard of `event` when it follows `begun` and comes from a frame `from`. None if this
/// host has no such event.
fn after_refusal(
    element: &str,
    begun: Option<Payload>,
    event: Payload,
    from: From,
) -> Option<String> {
    let linked = match element {
        KEYS => cfg!(any(exact_host_appkit, exact_key_routes)),
        PAGE => cfg!(exact_host_appkit),
        _ => true,
    };
    if !linked {
        return None;
    }
    let plan = contract::compile(&HELD.replace("ELEMENT", element)).unwrap();
    let viewport = Viewport {
        width: 320.,
        height: 640.,
        font: 16.,
    };
    let mut h = Host {
        engine: CoreEngine::new(&plan, 7, crate::failure_tests::test_host(viewport)).ok()?,
        scene: Default::default(),
        last: None,
    };
    h.engine.install_key_receiver();
    h.engine.install_hover_receiver();
    h.engine.install_gesture_receiver();
    h.engine.open("/").unwrap();
    h.apply(&Op::Present);
    let _ = h.engine.shown_identity();
    let live = target(&mut h, "held");
    let make = |target, (kind, value): Payload| Event::Native {
        target,
        kind,
        // Navigation 0 of a page reports that the process of its document ended.
        request: u64::from(kind == Navigate),
        value: value.into(),
    };
    if let Some(begun) = begun {
        post(&mut h, live, make(live, begun));
        assert_eq!(h.engine.run(), Verdict::Accepted, "{element} {begun:?}");
        h.apply(&Op::Present);
    }
    let shown = target(&mut h, "held");
    h.apply(&Op::Press("next"));
    let frame = h.engine.take_revision().unwrap().unwrap().header;
    let receipt = Acknowledgement::new(frame.session, frame.revision, frame.generation);
    assert_eq!(h.engine.refuse(receipt), Verdict::Accepted);
    if matches!(from, From::RefusedThenShown | From::Next) {
        h.apply(&Op::Present);
    }
    let from = match from {
        From::Shown => shown,
        From::Next => target(&mut h, "held"),
        _ => Target::new(frame.revision, live.node, live.generation),
    };
    let before = trace(&h).len();
    post(&mut h, from, make(from, event));
    h.engine.run();
    Some(trace(&h)[before..].into())
}

type Payload = (NativeEvent, &'static str);

const CARD: &str = "x-exact/card\n1\n2\n3\n4\n5";
const DOWN: Payload = (PointerDown, "3,4,5,6,0,1,0");
const UP: Payload = (PointerUp, "3,4,5,6,0,0,0");

/// How many of the cases below this build's host has. Another host has the others.
fn on_this_host([plain, appkit, android]: [usize; 3]) -> usize {
    match (cfg!(exact_host_appkit), cfg!(exact_pointer_events)) {
        (true, _) => appkit,
        (_, true) => android,
        _ => plain,
    }
}

#[test]
fn an_end_of_a_refused_frame_ends_what_began_and_does_nothing_else() {
    let cancel = (PointerCancel, UP.1);
    let (key, key_up) = ("a\nKeyA\nfalse\nfalse", "a\nKeyA\nfalse\nfalse\nup");
    let mut ends = 0;
    for (element, begun, end, refused, shown) in [
        (HOVER, (HoverEnter, ""), (HoverLeave, ""), "H", "H"),
        (DROP, (LocalOver, CARD), (LocalLeave, CARD), "L", "L"),
        // The preview of a drop ends. The drop itself does not happen.
        (
            DROP,
            (LocalOver, CARD),
            (LocalDropPreviewed, CARD),
            "L",
            "L",
        ),
        (DRAG, (DragStart, ""), (DragEnd, ""), "E", "E"),
        (PINCH, (Pinch, "1,2,3"), (PinchRelease, "1,2,3"), "Z", "Z"),
        (
            COMPOSE,
            (CompositionStart, ""),
            (CompositionEnd, ""),
            "C",
            "C",
        ),
        (
            SCROLL,
            (ScrollDragStart, ""),
            (ScrollDragEnd, "0,1,0,2,0"),
            "G",
            "G",
        ),
        (KEYS, (Key, key), (Key, key_up), "K", "K"),
        // A lifted finger does not press.
        (PRESS, DOWN, UP, "X", "U"),
        (PRESS, DOWN, cancel, "X", "X"),
        (LIFT, DOWN, UP, "U", "U"),
        (PAN, (Pan, "1,2"), (PanRelease, "7,8"), "Q", "7"),
        (PAN, (Pan, "1,2"), (PanCancel, ""), "Q", "Q"),
        (SLIDE, (Pan, "1,2"), (PanRelease, "7,8"), "0", "7"),
    ] {
        for (from, heard) in [
            (From::Shown, shown),
            (From::Refused, refused),
            (From::RefusedThenShown, refused),
        ] {
            let Some(seen) = after_refusal(element, Some(begun), end, from) else {
                break;
            };
            assert_eq!(seen, heard, "{element} {end:?} {from:?}");
            ends += 1;
        }
    }
    let plain = 4 + usize::from(cfg!(exact_key_routes));
    assert_eq!(ends, 3 * on_this_host([plain, 14, 14]));
}

#[test]
fn everything_else_of_a_refused_frame_is_dropped() {
    let mut live = 0;
    for (element, event, heard) in [
        (SNAP, (ScrollSnapChange, "0,0,0,0"), "N"),
        (SCROLL, (ScrollDragStart, ""), "d"),
        (PAGE, (Navigate, "https://example.com/"), "W"),
        (READ, (AccessibilityFocus, ""), "V"),
        (HOVER, (HoverEnter, ""), "H"),
        (DRAG, (DragStart, ""), "s"),
        (COMPOSE, (CompositionStart, ""), "c"),
        (DROP, (LocalDrop, CARD), "D"),
        (PRESS, DOWN, "u"),
        (PAN, (Pan, "1,2"), "p"),
    ] {
        for from in [From::Refused, From::RefusedThenShown] {
            let seen = after_refusal(element, None, event, from);
            assert!(
                seen.is_none_or(|seen| seen.is_empty()),
                "{event:?} {from:?}"
            );
        }
        let Some(seen) = after_refusal(element, None, event, From::Next) else {
            continue;
        };
        assert_eq!(seen, heard, "{event:?}");
        live += 1;
    }
    assert_eq!(live, on_this_host([3, 9, 8]));
}

/// The host sends the text that a person composes as observations of the field.
#[test]
fn the_end_of_a_composition_in_a_refused_frame_releases_the_field() {
    use exact_scene::{Observed, Phase};
    for (shown, presents) in [(true, false), (false, false), (false, true)] {
        let mut h = controls();
        let _ = h.engine.shown_identity();
        let field = target(&mut h, "field");
        let head = h.scene.header;
        let observe = |h: &mut Host, revision, interaction, phase: Phase| {
            let mut record = Observation::new(
                head.session,
                revision,
                head.generation,
                field.node,
                field.generation,
                interaction,
                Observed::Composition as u32,
                phase as u32,
            );
            record.value_count = 3;
            let value = b"new".to_vec();
            let target = Target::new(revision, field.node, field.generation);
            post(h, target, Event::Observed { record, value });
            h.engine.run()
        };
        let began = observe(&mut h, field.revision, 1, Phase::Began);
        assert_eq!(began, Verdict::Accepted);
        assert!(h.engine.receiver.needs_text_comparison());
        h.apply(&Op::Press("next"));
        let frame = h.engine.take_revision().unwrap().unwrap().header;
        let receipt = Acknowledgement::new(frame.session, frame.revision, frame.generation);
        assert_eq!(h.engine.refuse(receipt), Verdict::Accepted);
        if presents {
            h.apply(&Op::Present);
        }
        let revision = if shown {
            field.revision
        } else {
            frame.revision
        };
        observe(&mut h, revision, 1, Phase::Completed);
        h.apply(&Op::Present);
        assert_eq!(trace(&h), "!", "the text of a refused frame is not an edit");
        // The next composition of the field is heard.
        let live = h.scene.header.revision;
        assert_eq!(observe(&mut h, live, 2, Phase::Began), Verdict::Accepted);
        observe(&mut h, live, 2, Phase::Completed);
        assert_eq!(trace(&h), "!I");
    }
}

#[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
#[test]
fn a_drain_preserves_each_control_key_decision() {
    for handler in ["keydown", "keycapture"] {
        let source = format!(
            r#"component App:
  action hear(key: string):
    if key == "Enter":
      preventDefault()
  view:
    button "Go" {handler}=hear testId="go"
"#
        );
        let mut h = Host::new(&contract::compile(&source).unwrap());
        h.engine.install_key_receiver();
        h.engine.open("/").unwrap();
        h.apply(&Op::Present);
        let button = target(&mut h, "go");
        for (request, value) in [(1, " \nSpace"), (2, "Enter\nEnter")] {
            post(
                &mut h,
                button,
                Event::Native {
                    target: button,
                    kind: Key,
                    request,
                    value: format!("{value}\nfalse\nfalse"),
                },
            );
        }
        h.engine.drain();
        for (request, allowed) in [(1, 1), (2, 0)] {
            let answer = h.engine.take_key_decision(request).unwrap();
            assert!(h.engine.take_key_decision(request).is_none());
            assert_eq!(
                (answer.request, answer.allowed),
                (request, allowed),
                "{handler}"
            );
        }
    }
}

#[cfg(all(exact_key_routes, not(any(exact_host_appkit, exact_android_canvas))))]
#[test]
fn unread_key_decisions_apply_backpressure_before_delivery() {
    let mut h = controls();
    let field = target(&mut h, "field");
    let send = |h: &mut Host, request| {
        post(
            h,
            field,
            Event::Native {
                target: field,
                kind: Key,
                request,
                value: "Enter\nEnter\nfalse\nfalse".into(),
            },
        );
        h.engine.run()
    };
    for request in 1..=crate::QUEUE_BOUND {
        assert_eq!(send(&mut h, request as u64), Verdict::Accepted);
    }
    assert_eq!(send(&mut h, 0), Verdict::Accepted);
    assert_eq!(send(&mut h, 100), Verdict::QueueFull);
    assert_eq!(
        trace(&h),
        format!("!{}", "I".repeat(crate::QUEUE_BOUND + 1))
    );
    assert!(h.engine.take_key_decision(1).is_some());
    assert!(h.engine.take_key_decision(100).is_none());
    assert_eq!(send(&mut h, 100), Verdict::Accepted);
}
