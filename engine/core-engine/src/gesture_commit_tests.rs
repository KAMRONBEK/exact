use super::*;
use exact_scene::NativeEvent;

#[test]
fn press_records_require_four_modifier_bits_and_a_positive_click_count() {
    let mouse = |s: &str| super::mouse(s, [4., 6.]).map(|(record, ..)| record);
    for value in [
        "",
        "1,2,0",
        "1,2,3,4,5",
        "1,2,48,1,0,0",
        "1,2,256,1,0,0",
        "1,2,0,0,0,0",
        "1,2,0,1,1e80,0",
    ] {
        assert!(mouse(value).is_none(), "{value}");
    }
    assert_eq!(
        mouse("1,2,0,1"),
        Some(exact_core_plan::mouse_record(0, 1., 2., 1., [0.; 2]))
    );
    for invalid in ["-1", "1.5", "NaN", "1e80"] {
        assert!(mouse(&format!("1,2,{invalid},1,0,0")).is_none());
        assert!(mouse(&format!("1,2,0,{invalid},0,0")).is_none());
    }
    assert!(mouse("1,NaN,0,1,0,0").is_none());
    assert!(mouse("1e80,2,1,1,0,0").is_none());
    assert_eq!(
        mouse("-17,2.5,6,2,12,5"),
        Some(exact_core_plan::mouse_record(6, -17., 2.5, 2., [8., -1.]))
    );
}

#[test]
#[cfg(exact_host_appkit)]
fn pointer_records_refuse_invalid_edges_and_coordinates() {
    use NativeEvent::{Contextmenu, PointerDown, PointerMove, PointerUp};
    for (kind, payload) in [
        (PointerDown, "3,4,5,6,0,0,0"),
        (PointerUp, "3,4,5,6,0,1,0"),
        (PointerMove, "NaN,4,5,6,0,1,0"),
        (PointerDown, "3,4,5,6,0,1,0;1,0"),
        (PointerMove, "3,4,5,6,0,1,0;NaN,2"),
        (PointerMove, "3,4,5,6,0,1,0;1,1e80"),
        (PointerMove, "3,4,5,6,0,1,112;0,1"),
        (Contextmenu, "3,4,5,6,0,2,0;0,0"),
        (PointerDown, "3,4,5,6,0,1,0!7"),
        (Contextmenu, "3,4,5,6,0,2,0!7"),
        (PointerUp, "3,4,5,6,0,0,0!-7"),
        (PointerUp, "3,4,5,6,0,0,0!7;1,1"),
        (PointerMove, "3,4,5,6,1.5,1,0"),
        (PointerMove, "3,4,5,6,0,-1,0"),
        (PointerMove, "3,4,5,6,0,1.5,0"),
        (PointerMove, "3,4,5,6,0,65536,0"),
        (Contextmenu, "3,4,5,6,0,0,0"),
        (Contextmenu, "3,4,5,6,0,2,0,-1,1"),
        (Contextmenu, "3,4,5,6,0,2,0,3,3"),
        (Contextmenu, "3,4,5,6"),
        (Contextmenu, "3,4,5,6,0,2,16"),
        (Contextmenu, "3,4,5,6,0,0,48"),
        (PointerMove, "3,4,5,6,0,0,16"),
    ] {
        assert!(parse_core_gesture_commit(kind, payload, [0.; 2], [false, true, false]).is_none());
    }
    for buttons in [0, 1, 2, 4, 7, 32, u16::MAX] {
        let sample = format!("-120,4,5,6,0.5,{buttons},3");
        assert!(
            parse_core_gesture_commit(PointerMove, &sample, [0.; 2], [false, true, false])
                .is_some(),
            "{sample}"
        );
    }
    let click = |pointer, button, buttons, flags, character| {
        super::super::pointer_record(
            (pointer, 1.),
            [3., 4.],
            [5., 6.],
            button,
            buttons,
            0.,
            flags,
            character,
        )
    };
    let character = Value::record(vec![Value::Number(2.), Value::Number(3.)]);
    for (payload, record) in [
        ("3,4,5,6,0,2,1", click("mouse", 2., 2., 1, None)),
        ("3,4,5,6,0,2,96", click("pen", 2., 2., 96, None)),
        ("3,4,5,6,0,1,2", click("mouse", 0., 1., 2, None)),
        ("3,4,5,6,0,0,17", click("touch", -1., 0., 17, None)),
        ("3,4,5,6,0,0,32", click("pen", -1., 0., 32, None)),
        (
            "3,4,5,6,0,2,0,2,3",
            click("mouse", 2., 2., 0, Some(Value::some(character))),
        ),
        (
            "3,4,5,6,0,2,0,-1,-1",
            click("mouse", 2., 2., 0, Some(Value::NONE)),
        ),
    ] {
        assert_eq!(
            parse_core_gesture_commit(Contextmenu, payload, [0.; 2], [false, true, false]),
            Some(vec![record])
        );
    }
    // The development host measures for every plan, and this one does not name the field.
    assert_eq!(
        parse_core_gesture_commit(Contextmenu, "3,4,5,6,0,2,0,2,3", [0.; 2], [false; 3]),
        Some(vec![click("mouse", 2., 2., 0, None)])
    );
    // A menu's event has no primary pointer, as in a browser.
    for (kind, payload, primary) in [
        (PointerDown, "3,4,5,6,0,1,0", true),
        (Contextmenu, "3,4,5,6,0,1,0", false),
    ] {
        let at = ([3., 4.], [5., 6.]);
        let record = super::super::pointer_record(
            ("mouse", 1.),
            at.0,
            at.1,
            0.,
            1.,
            0.,
            0,
            [Value::Bool(primary)],
        );
        assert_eq!(
            parse_core_gesture_commit(kind, payload, [0.; 2], [true, false, false]),
            Some(vec![record])
        );
    }
}

#[test]
fn gesture_commit_core_parser_validates_domains_and_bounds() {
    use exact_plan::EventKind as E;
    use NativeEvent::*;

    for (kind, payload, event, args) in [
        (
            TransformGeometry,
            "320,480,600,800",
            E::Transformgeometry,
            &[320., 480., 600., 800.][..],
        ),
        (SwipeRight, "", E::Swiperight, &[]),
        (DoubleTap, "", E::Dblclick, &[]),
        (
            DetentRelease,
            "-220,-12.5",
            E::Detentrelease,
            &[-220., -12.5],
        ),
        (
            TransformRelease,
            "10,20,1.5,1,2,0.1",
            E::Transformrelease,
            &[10., 20., 1.5, 1., 2., 0.1],
        ),
    ] {
        assert_eq!(super::super::native_kind(kind), Some(event));
        let expected = args.iter().copied().map(Value::Number).collect();
        assert_eq!(
            parse_core_gesture_commit(kind, payload, [0.; 2], [false, true, false]),
            Some(expected)
        );
    }
    assert_eq!(
        parse_core_gesture_commit(DoubleTap, "100.5,-7", [0.; 2], [false, true, false]),
        Some(vec![Value::record(vec![
            Value::Number(100.5),
            Value::Number(-7.)
        ])])
    );
    let record = [40., 146., 1.].map(Value::Number).to_vec();
    assert_eq!(
        parse_core_gesture_commit(PanRelease, "0,-7.5,40,146,1", [0.; 2], [false, true, false]),
        Some(vec![
            Value::Number(0.),
            Value::Number(-7.5),
            Value::record(record)
        ])
    );
    for (kind, payload) in [
        (PanRelease, "1"),
        (PanRelease, "1,2,3"),
        (PanRelease, "1,2,3,4"),
        (PanRelease, "1,2,3,4,5,6"),
        (PanRelease, "1,2,3,inf,0"),
        (PanRelease, "0,0,10,20,-1"),
        (PanRelease, "0,0,10,20,1.5"),
        (PanRelease, "0,0,10,20,4294967296"),
        (Pan, "1,2,3,4,0"),
        (DoubleTap, "1"),
        (DoubleTap, "1,2,3"),
        (DoubleTap, "NaN,2"),
        (DoubleTap, "3,1e80"),
        (TransformGeometry, "0,-1,2,3"),
        (TransformGeometry, "1,2,3"),
        (TransformGeometry, "1,2,3,4,5"),
        (TransformGeometry, "1,2,3,NaN"),
        (SwipeLeft, "extra"),
        (HeightRelease, "-1,0"),
        (TransformRelease, "10,20,0,1,2,0.1"),
    ] {
        assert!(
            parse_core_gesture_commit(kind, payload, [0.; 2], [false, true, false]).is_none(),
            "{kind:?} {payload}"
        );
    }
}

#[test]
fn a_positionless_double_tap_runs_only_a_fully_bound_action() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state result = 0
  action edit(id: number):
    result = id
  action zoom(e: TapEvent):
    result = e.offsetX
  view:
    column:
      button "Edit" testId="row" dblclick=edit(7)
      view testId="photo" border="6px solid red" height=80 gesture="tap(taps=2)" dblclick=zoom
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    for (name, value, verdict, result) in [
        ("row", "", Verdict::Accepted, 7.),
        ("photo", "", Verdict::CommitRefused, 7.),
        ("photo", "100,75", Verdict::Accepted, 94.),
    ] {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind: NativeEvent::DoubleTap,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), verdict, "{name} {value}");
        assert_eq!(
            host.engine.slot_by_name("result"),
            Some(&Value::Number(result))
        );
    }
}

#[test]
#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
fn uikit_hover_delivers_the_record_of_the_mounted_handler() {
    use NativeEvent::{HoverEnter, HoverLeave};
    let mut host = crate::measured_tests::open(
        r#"component App:
  state log = ""
  action point(tag: string, inside: bool, e: PointerEvent):
    log = `${tag} ${inside} ${e.target} ${e.pointerType} ${e.offsetX} ${e.clientY} ${e.button} ${e.buttons} ${e.pressure} ${e.isPrimary} ${e.shiftKey} ${e.getModifierState("CapsLock")} ${e.movementX} ${e.width}`
  action touch(e: PointerEvent):
    log = e.pointerType
  action box(inside: bool, e: HoverEvent):
    log = `${inside} ${e.width}`
  action plain(inside: bool):
    log = `${inside}`
  view:
    column id="bar":
      view testId="tool" width=80 height=40 hover=point("tool") pointerdown=touch
      view testId="box" height=40 hover=box
      view testId="plain" height=40 hover=plain
"#,
    );
    host.engine.install_hover_receiver();
    let enter = "4,5,80,40,1|11,12,15,17,0,0,97";
    let pen = "tool true bar pen 11 17 -1 0 0 true true true 0 1";
    for (name, kind, value, verdict, log) in [
        ("tool", HoverEnter, enter, Verdict::Accepted, pen),
        ("tool", HoverEnter, "", Verdict::AppRefused, pen),
        ("tool", HoverEnter, "4,5,80,40,1", Verdict::AppRefused, pen),
        (
            "tool",
            HoverEnter,
            "|NaN,2,3,4,0,0,0",
            Verdict::AppRefused,
            pen,
        ),
        (
            "tool",
            HoverEnter,
            "|1,2,3,4,0,0,16",
            Verdict::AppRefused,
            pen,
        ),
        (
            "tool",
            HoverEnter,
            "|1,2,3,4,0,0,0;1,2",
            Verdict::AppRefused,
            pen,
        ),
        (
            "tool",
            HoverLeave,
            "|81,12,85,17,0.5,1,0",
            Verdict::Accepted,
            "tool false bar mouse 81 17 -1 1 0.5 true false false 0 1",
        ),
        (
            "tool",
            HoverLeave,
            "",
            Verdict::Accepted,
            "tool false bar mouse 0 0 -1 0 0 true false false 0 1",
        ),
        ("box", HoverEnter, enter, Verdict::Accepted, "true 80"),
        (
            "box",
            HoverLeave,
            "|81,12,85,17,0,0,0",
            Verdict::Accepted,
            "false 0",
        ),
        ("plain", HoverEnter, enter, Verdict::Accepted, "true"),
        #[cfg(exact_pointer_events)]
        (
            "tool",
            NativeEvent::PointerDown,
            "2,3,4,5,1,1,16,1",
            Verdict::Accepted,
            "touch",
        ),
    ] {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), verdict, "{name} {value}");
        assert_eq!(
            host.engine.slot_by_name("log"),
            Some(&Value::str(log)),
            "{name} {value}"
        );
    }
}

// The core refuses the event for a host other than AppKit and UIKit.
#[test]
#[cfg(exact_host_appkit)]
fn a_hover_hands_its_box_only_to_an_action_that_takes_it() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state result = 0
  action enter(inside: bool):
    result = inside ? 1 : 2
  action show(id: number, inside: bool, e: HoverEvent):
    result = inside && e.pointerType == "pen" ? id + e.x + e.width : e.width
  view:
    column:
      view testId="plain" height=80 hover=enter
      view testId="photo" height=80 hover=show(1000)
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.install_hover_receiver();
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    for (name, kind, value, verdict, result) in [
        ("plain", NativeEvent::HoverEnter, "", Verdict::Accepted, 1.),
        ("plain", NativeEvent::HoverLeave, "", Verdict::Accepted, 2.),
        (
            "photo",
            NativeEvent::HoverEnter,
            "4,5,30,20,1",
            Verdict::Accepted,
            1034.,
        ),
        (
            "photo",
            NativeEvent::HoverEnter,
            "4,5,30",
            Verdict::AppRefused,
            1034.,
        ),
        (
            "photo",
            NativeEvent::HoverEnter,
            "4,5,30,20,0",
            Verdict::Accepted,
            30.,
        ),
        ("photo", NativeEvent::HoverLeave, "", Verdict::Accepted, 0.),
    ] {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), verdict, "{name} {value}");
        assert_eq!(
            host.engine.slot_by_name("result"),
            Some(&Value::Number(result)),
            "{name} {value}"
        );
    }
}

#[test]
fn a_pan_release_hands_its_event_only_to_an_action_that_takes_it() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state result = 0
  action speed(vx: number, vy: number):
    result = vx + vy
  action choose(id: number, vx: number, vy: number, e: PanEvent):
    result = e.clause == 1 ? id + e.dy : e.dx
  view:
    column:
      view testId="plain" height=80 gesture="pan" panrelease=speed
      view testId="photo" height=80 gesture="pan(x); pan(y)" panrelease=choose(1000)
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    for (name, value, result) in [
        ("plain", "3,4,40,146,0", 7.),
        ("photo", "0,0,-4,180,0", -4.),
        ("photo", "0,0,40,146,1", 1146.),
    ] {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind: NativeEvent::PanRelease,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), Verdict::Accepted, "{name} {value}");
        assert_eq!(
            host.engine.slot_by_name("result"),
            Some(&Value::Number(result))
        );
    }
}

#[test]
#[cfg(exact_pointer_events)]
fn contact_ids_are_nonzero_u32s_and_preserve_the_optional_character_slot() {
    let parse = |id: &str, character| {
        parse_core_gesture_commit(
            NativeEvent::PointerDown,
            &format!("3,4,5,6,0.5,1,16,{id}"),
            [0.; 2],
            [true, character, false],
        )
    };
    for id in ["0", "-1", "1.5", "4294967296", "NaN"] {
        assert!(parse(id, true).is_none(), "{id}");
    }
    for (id, character) in [(1, false), (42, true), (u32::MAX, true)] {
        let expected = super::super::pointer_record(
            ("touch", f64::from(id)),
            [3., 4.],
            [5., 6.],
            0.,
            1.,
            0.5,
            16,
            [Value::Bool(true)]
                .into_iter()
                .chain(character.then_some(Value::NONE)),
        );
        assert_eq!(parse(&id.to_string(), character), Some(vec![expected]));
    }
}

#[test]
#[cfg(all(exact_pointer_samples, exact_pointer_events))]
fn touch_batches_preserve_the_corner_and_refuse_malformed_points() {
    use NativeEvent::{PointerCancel, PointerDown, PointerMove, PointerUp};
    let parse =
        |kind, value: &str| parse_core_gesture_commit(kind, value, [2., 3.], [true, true, true]);
    let sample = |x, y, t| Value::record([x, y, t].map(Value::Number).into());
    let pen = |button, buttons, points| {
        Some(vec![super::super::pointer_record(
            ("pen", 17.),
            [6., 7.],
            [40., 50.],
            button,
            buttons,
            0.,
            32,
            [Value::Bool(true), Value::NONE, Value::list(points)],
        )])
    };
    let header = "8,10,40,50,0,1,32,17";
    let end = "8,10,40,50,0,0,32,17";
    let batch = format!("{header};6,10,2;8,10,3");
    // A reloadable host can send history to a plan that does not read it.
    let plain = |value| parse_core_gesture_commit(PointerMove, value, [2., 3.], [false; 3]);
    assert_eq!(plain(&batch).unwrap(), plain(header).unwrap());
    assert_eq!(
        parse(PointerMove, &batch),
        pen(-1., 1., vec![sample(4., 7., 2.), sample(6., 7., 3.)])
    );
    assert_eq!(
        parse(PointerDown, &format!("{header};8,10,3")),
        pen(0., 1., vec![sample(6., 7., 3.)])
    );
    assert_eq!(
        parse(PointerUp, &format!("{end};8,10,3")),
        pen(0., 0., vec![sample(6., 7., 3.)])
    );
    assert_eq!(parse(PointerCancel, end), pen(0., 0., vec![]));
    assert_eq!(parse(PointerCancel, &format!("{end};8,10,3")), None);
    assert_eq!(parse(PointerDown, &batch), None);
    for bad in [
        "",
        ";6,10,2",
        ";6,10,2;8,10,1",
        ";8,NaN,2",
        ";8,10,-1",
        ";8,10",
    ] {
        assert_eq!(parse(PointerMove, &format!("{header}{bad}")), None, "{bad}");
    }
    let full = format!("{header}{}", ";8,10,2".repeat(64));
    assert!(parse(PointerMove, &full).is_some());
    assert_eq!(parse(PointerMove, &format!("{full};8,10,3")), None);
}

#[test]
#[cfg(all(exact_pointer_samples, exact_pointer_events))]
fn a_bordered_pad_receives_local_samples_and_cancellation_clears_them() {
    use NativeEvent::{PointerCancel, PointerDown, PointerUp};

    let mut host = crate::measured_tests::open(
        r#"component Pad:
  state locked = false
  state result = -1
  action over(inside: bool, e: PointerEvent):
    result = e.width
  action read(e: PointerEvent):
    result = match e.samples.at(0) { case some(p) => p.offsetX + 100 * p.offsetY, case none => -2 }
  action lock:
    locked = true
  action end(tag: number, e: PointerEvent):
    result = tag + e.samples.length
  view:
    column:
      button "Pad" testId="pad" disabled=locked pointerdown=lock pointerup=end(10) pointercancel=end(20)
      button "Fallback" testId="fallback" disabled=locked pointerup=end(30)
      view testId="border" width=50 height=50 border="3px solid black" hover=over pointerdown=read pointermove=read pointerup=read
"#,
    );
    for (name, kind, value, result) in [
        ("border", PointerDown, "8,10,40,50,1,1,32,17;8,10,1", 705.),
        (
            "border",
            NativeEvent::PointerMove,
            "9,11,41,51,1,1,32,17;9,11,2",
            806.,
        ),
        ("border", PointerUp, "10,12,42,52,0,0,32,17;10,12,3", 907.),
        ("fallback", PointerCancel, "8,10,40,50,0,0,32,17", 30.),
        ("fallback", PointerUp, "8,10,40,50,0,0,32,18;8,10,3", 31.),
        ("pad", PointerDown, "8,10,40,50,1,1,32,19;8,10,4", 31.),
        ("pad", PointerUp, "8,10,40,50,0,0,32,19;8,10,5", 20.),
        ("fallback", PointerUp, "8,10,40,50,0,0,32,20;8,10,6", 30.),
    ] {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), Verdict::Accepted, "{name} {kind:?}");
        assert_eq!(
            host.engine.slot_by_name("result"),
            Some(&Value::Number(result)),
            "{name} {kind:?}"
        );
    }
}

#[test]
#[cfg(all(exact_pointer_samples, exact_context_events))]
fn a_context_menu_carries_no_stroke_samples() {
    let mut host = crate::measured_tests::open(
        r#"component Pad:
  state count = -1
  action over(inside: bool, e: PointerEvent):
    count = e.movementX
  action menu(e: PointerEvent):
    count = e.samples.length
  view:
    text "Pad" testId="pad" hover=over contextmenu=menu
"#,
    );
    let node = host.node("pad");
    let generation = host.scene.item(node).unwrap().node.generation;
    let event = Event::Native {
        target: Target::new(host.scene.header.revision, node, generation),
        kind: NativeEvent::Contextmenu,
        request: 0,
        value: "8,10,40,50,0,0,16".into(),
    };
    assert_eq!(host.engine.post(event), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
    assert_eq!(host.engine.slot_by_name("count"), Some(&Value::Number(0.)));
}

#[test]
#[cfg(all(
    exact_touch_facts,
    exact_pointer_samples,
    exact_pointer_events,
    exact_context_events
))]
fn a_contact_reports_the_hit_and_then_the_holder_with_each_batch() {
    use NativeEvent::{Contextmenu, PointerCancel, PointerDown, PointerMove, PointerUp};
    let mut host = crate::measured_tests::open(
        r#"component App:
  state log = ""
  action read(e: PointerEvent):
    log = `${e.target} ${e.width} ${e.height} ${e.movementX} ${e.movementY} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")} ${e.samples.length} ${e.characterRange?.start ?? -1}`
  view:
    box width=160 height=120 id="pad" testId="pad" pointerdown=read pointermove=read pointerup=read pointercancel=read contextmenu=read:
      box width=50 height=50 id="child"
"#,
    );
    let node = host.node("pad");
    let generation = host.scene.item(node).unwrap().node.generation;
    for (kind, value, result) in [
        (
            PointerDown,
            "8,10,40,50,1,1,80,17|12,0,0,8,10;8,10,1",
            "child 12 12 0 0 true false 1 -1",
        ),
        (
            PointerMove,
            "18,4,50,44,1,1,16,17|14,10,-6,8,10;12,7,2;18,4,3",
            "child 14 14 10 -6 false false 2 -1",
        ),
        (
            PointerUp,
            "20,4,52,44,0,0,16,17|1,2,0;20,4,4",
            "pad 1 1 2 0 false false 1 -1",
        ),
        (
            PointerCancel,
            "8,10,40,50,0,0,80,18|12,0,0,8,10",
            "child 12 12 0 0 true false 0 -1",
        ),
        (
            Contextmenu,
            "8,10,40,50,0,0,80,2,3|11,0,0",
            "child 11 11 0 0 true false 0 2",
        ),
        (
            Contextmenu,
            "8,10,40,50,0,0,16|11,0,0",
            "child 11 11 0 0 false false 0 -1",
        ),
    ] {
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), Verdict::Accepted, "{value}");
        assert_eq!(
            host.engine.slot_by_name("log"),
            Some(&Value::str(result)),
            "{value}"
        );
    }
    for bad in [
        "1,0,0",
        "0,0,0,0,0",
        "1,1,0,0,0",
        "-1,0,0,0,0",
        "NaN,0,0,0,0",
        "1,0,1e90,0,0",
        "1,0,0,3",
        "1,0,0,NaN,0",
    ] {
        let value = format!("8,10,40,50,1,1,16,17|{bad};8,10,1");
        assert!(
            parse_core_gesture_commit(PointerDown, &value, [0.; 2], [false; 3]).is_none(),
            "{value}"
        );
    }
}

#[test]
#[cfg(all(exact_touch_facts, exact_pointer_events))]
fn touch_keeps_the_empty_character_slot_before_the_target() {
    let mut host = crate::measured_tests::open(
        r#"component Pad:
  state log = ""
  action read(e: PointerEvent):
    log = `${e.characterRange?.start ?? -1} ${e.target}`
  view:
    box id="pad" width=100 height=100 testId="pad" pointerdown=read
"#,
    );
    let node = host.node("pad");
    let generation = host.scene.item(node).unwrap().node.generation;
    let event = Event::Native {
        target: Target::new(host.scene.header.revision, node, generation),
        kind: NativeEvent::PointerDown,
        request: 0,
        value: "8,10,40,50,1,1,16,1|12,0,0,8,10".into(),
    };
    assert_eq!(host.engine.post(event), Verdict::Queued);
    assert_eq!(host.engine.run(), Verdict::Accepted);
    assert_eq!(host.engine.slot_by_name("log"), Some(&Value::str("-1 pad")));
}

#[cfg(all(exact_native, exact_pointer_events, not(exact_host_appkit)))]
#[test]
fn only_capture_listeners_carry_the_capture_bit() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::Engine;
    let plan = contract::compile(
        r#"component App:
  state n = 0
  action hear:
    n = n + 1
  view:
    column:
      column testId="capture" pointerdowncapture=hear:
        box testId="inside" pointermove=hear
      box testId="outside" pointermove=hear
      text `${n}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let downs = ["capture", "inside", "outside"].map(|name| {
        let node = host.node(name);
        host.scene
            .row::<exact_scene::PointerTarget>(node)
            .unwrap()
            .0
            .down
    });
    assert_eq!(downs, [2, 0, 0]);
}
