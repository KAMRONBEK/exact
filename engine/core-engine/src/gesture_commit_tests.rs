use super::*;
use exact_scene::NativeEvent;

#[test]
fn press_records_require_four_modifier_bits_and_a_positive_click_count() {
    let mouse = |s: &str| super::mouse(s, [4., 6.]);
    for value in [
        "",
        "1,2,0",
        "1,2,3,4,5",
        "1,2,16,1,0,0",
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
        (PointerMove, "3,4,5,6,1.5,1,0"),
        (PointerMove, "3,4,5,6,0,2,0"),
        (Contextmenu, "3,4,5,6,0,0,0"),
        (Contextmenu, "3,4,5,6,0,2,0,-1,1"),
        (Contextmenu, "3,4,5,6,0,2,0,3,3"),
        (Contextmenu, "3,4,5,6"),
        (Contextmenu, "3,4,5,6,0,2,16"),
        (Contextmenu, "3,4,5,6,0,0,48"),
        (PointerMove, "3,4,5,6,0,0,16"),
    ] {
        assert!(parse_core_gesture_commit(kind, payload, [0.; 2], true).is_none());
    }
    assert!(parse_core_gesture_commit(PointerMove, "-120,4,5,6,0.5,1,3", [0.; 2], true).is_some());
    let click = |pointer, button, buttons, flags, character| {
        super::super::pointer_record(
            pointer,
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
            parse_core_gesture_commit(Contextmenu, payload, [0.; 2], true),
            Some(vec![record])
        );
    }
    // The development host measures for every plan, and this one does not name the field.
    assert_eq!(
        parse_core_gesture_commit(Contextmenu, "3,4,5,6,0,2,0,2,3", [0.; 2], false),
        Some(vec![click("mouse", 2., 2., 0, None)])
    );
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
            parse_core_gesture_commit(kind, payload, [0.; 2], true),
            Some(expected)
        );
    }
    assert_eq!(
        parse_core_gesture_commit(DoubleTap, "100.5,-7", [0.; 2], true),
        Some(vec![Value::record(vec![
            Value::Number(100.5),
            Value::Number(-7.)
        ])])
    );
    for (kind, payload) in [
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
            parse_core_gesture_commit(kind, payload, [0.; 2], true).is_none(),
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
