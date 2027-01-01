#![cfg(exact_native)]
//! End-to-end hostless CoreEngine verification for app-owned `NativeView` (`LLP 1024`):
//! - Admits a Contract plan placing a hyphenated custom element (`map-view`) declared in `app.json` `"modules"`.
//! - Projects `Kind::NativeView` and `Table::NativeViewData` (`"{tag}\0{props_json}"`) in Scene revisions.
//! - Updates `Table::NativeViewData` reactively when state-backed props change.
//! - Dispatches `NativeEvent::Load`, `NativeEvent::Message`, `NativeEvent::Submit`, and `NativeEvent::ControlChange`
//!   back into Contract actions and updates state.
//! - W1 negative control: an undeclared module tag is refused by Contract compilation.

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn;
use exact_engine_api::{Answered, Engine, Event, Question, StyledPlatform, Verdict, Viewport};
use exact_plan::Plan;
use exact_scene::{Acknowledgement, Kind, Metrics, NativeEvent, NativeViewData, Snapshot, Target};

pub(crate) struct FixedMeasure;
impl StyledPlatform for FixedMeasure {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
        Metrics::new((text.len() as f32 * 8.0).max(8.0), 20.0, 15.0)
    }
}

pub(crate) fn compile_app(manifest_json: &str, contract_src: &str) -> Result<Plan, String> {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("app.json"), manifest_json).unwrap();
    std::fs::write(app.join("app.contract"), contract_src).unwrap();
    let plan =
        contract::compile_path(&app.join("app.contract")).map_err(|errs| format!("{errs:?}"))?;
    Ok(Plan::decode(&plan.encode()).unwrap())
}

pub(crate) fn apply_next(engine: &mut CoreEngine, snapshot: &mut Snapshot) {
    let Some(rev) = engine.take_revision().unwrap() else {
        return;
    };
    snapshot.apply(&rev).unwrap();
    assert_eq!(
        engine.acknowledge(Acknowledgement {
            session: rev.header.session,
            generation: rev.header.generation,
            revision: rev.header.revision,
        }),
        Verdict::Accepted
    );
}

#[test]
fn appkit_gets_a_swipe_beside_the_transform_and_no_other_gesture() {
    use exact_scene::{Gesture, Transform};
    let plan = contract::compile(
        r#"component App:
  action done:
    haptic("success")
  view:
    column:
      box testId="swipe" translate="30px 0px" gesture="tap(taps=2); swipe(both)" swiperight=done width=80 height=40
      box testId="drawer" translate="30px 0px" gesture="detents(translate, 0, 300)" width=80 height=40
"#,
    )
    .unwrap();
    let mut engine = CoreEngine::new(
        &plan,
        1,
        HostInputs {
            viewport: Viewport {
                width: 390.,
                height: 844.,
                font: 17.,
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        },
    )
    .unwrap();
    engine.open("/").unwrap();
    let mut snapshot = Snapshot::default();
    apply_next(&mut engine, &mut snapshot);
    let rows = ["swipe", "drawer"].map(|id| {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("missing {id}");
        };
        (
            snapshot.row::<Gesture>(node).is_some(),
            snapshot.row::<Transform>(node).map(|(row, _)| row.tx),
        )
    });
    let (appkit, swipes) = (cfg!(exact_host_appkit), cfg!(exact_mac_swipes));
    let other = (!appkit, appkit.then_some(30.0));
    assert_eq!(rows[0], if swipes { (true, Some(30.0)) } else { other });
    assert_eq!(rows[1], other);
}

#[test]
fn native_surface_overflow_uses_the_padding_edge_even_without_contract_children() {
    let plan = compile_app(
        r#"{"name":"Panel","app":{"id":"dev.exact.panel","name":"Panel"},"modules":["clip-panel"]}"#,
        r##"component App:
  view:
    column:
      clip-panel testId="plain" width=120 height=80
      clip-panel testId="visible" width=120 height=80 overflow="visible"
      clip-panel testId="hidden" width=120 height=80 box-sizing="border-box" overflow="hidden" border-style="solid" border-width=4 border-color="#000000"
      clip-panel testId="clip" width=120 height=80 overflow="clip"
"##,
    ).unwrap();
    let mut engine = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: Viewport {
                width: 390.,
                height: 844.,
                font: 17.,
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        },
    )
    .unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);
    for (name, expected) in [
        ("plain", None),
        ("visible", None),
        ("hidden", Some((4., 4., 112., 72.))),
        ("clip", Some((0., 0., 120., 80.))),
    ] {
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name} surface");
        };
        let item = snapshot.item(id).unwrap();
        assert_eq!(item.node.kind, Kind::NativeView as u32);
        assert!(item.children.is_empty());
        let clip = snapshot
            .row::<exact_scene::ClipRect>(id)
            .map(|(r, _)| (r.x, r.y, r.width, r.height));
        assert_eq!(clip, expected, "{name}");
    }
}

#[test]
fn native_view_projects_payload_updates_props_and_dispatches_events() {
    let manifest =
        r#"{"name":"MapApp","app":{"id":"dev.exact.map","name":"MapApp"},"modules":["map-view"]}"#;
    let source = r#"component App
  state level = 10
  state loaded = 0
  state last = ""
  action onLoad
    loaded = loaded + 1
  action onMsg(payload: string)
    last = payload
  action bump
    level = level + 1
  view
    column
      map-view city="sf" level=level load=onLoad message=onMsg width=240 height=160 testId="map"
      button press=bump testId="bump"
        text "Bump"
      text `${loaded}|${last}|${level}` testId="status"
"#;
    let plan = compile_app(manifest, source).expect("plan with declared module tag compiles");
    assert!(exact_core_link::plan_uses_native_views(&plan));
    assert!(!exact_core_link::plan_uses_video(&plan));
    let admission = exact_core_link::admit(&plan).unwrap();
    assert!(admission.missing.is_empty(), "{:?}", admission.missing);

    let host = HostInputs {
        viewport: Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);

    let Ok(Answered::Node(Some(map_node))) = engine.sync(Question::Find {
        test_id: "map".into(),
    }) else {
        panic!("missing map node");
    };
    let item = snapshot.item(map_node).expect("map item in snapshot");
    assert_eq!(item.node.kind, Kind::NativeView as u32);
    assert_eq!(item.node.width, 240.0);
    assert_eq!(item.node.height, 160.0);
    let (_, payload) = snapshot
        .row::<NativeViewData>(map_node)
        .expect("NativeViewData side row projected");
    assert_eq!(payload, "map-view\0{\"city\":\"sf\",\"level\":\"10\"}");

    // Dispatch Load and Message native events back into Contract actions.
    let target = Target::new(snapshot.header.revision, map_node, item.node.generation);
    assert_eq!(
        engine.post(Event::Native {
            target,
            kind: NativeEvent::Load,
            request: 0,
            value: String::new(),
        }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);

    let target = Target::new(
        snapshot.header.revision,
        map_node,
        snapshot.item(map_node).unwrap().node.generation,
    );
    assert_eq!(
        engine.post(Event::Native {
            target,
            kind: NativeEvent::Message,
            request: 0,
            value: "pin:37.77".into(),
        }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);

    // Bump reactive prop -> NativeViewData payload updates cleanly in place.
    let Ok(Answered::Node(Some(bump_node))) = engine.sync(Question::Find {
        test_id: "bump".into(),
    }) else {
        panic!("missing bump button");
    };
    assert_eq!(
        engine.post(Event::Press { node: bump_node }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);

    let (_, updated_payload) = snapshot
        .row::<NativeViewData>(map_node)
        .expect("updated NativeViewData side row");
    assert_eq!(
        updated_payload,
        "map-view\0{\"city\":\"sf\",\"level\":\"11\"}"
    );

    let Ok(Answered::Node(Some(status_node))) = engine.sync(Question::Find {
        test_id: "status".into(),
    }) else {
        panic!("missing status node");
    };
    let (_, status_text) = snapshot
        .row::<exact_scene::Text>(status_node)
        .expect("status text");
    assert_eq!(status_text, "1|pin:37.77|11");

    // W1 negative control: undeclared custom tag fails closed at compile time.
    let undeclared = compile_app(
        r#"{"name":"MapApp","app":{"id":"dev.exact.map","name":"MapApp"}}"#,
        source,
    );
    assert!(
        undeclared.is_err(),
        "undeclared custom module tag must be refused"
    );
}

#[test]
fn field_insets_follow_the_content_box_through_restyle() {
    let manifest = r#"{"name":"Fields","app":{"id":"org.example.fields","name":"Fields"}}"#;
    let fields = include_str!("../../../apps/apple-fields/app.contract")
        .replace("use Roles from \"./roles.contract\" by platform\n", "")
        .replace("      Roles(stage=stage)\n", "");
    check_field_insets(compile_app(manifest, &fields).unwrap());
    let area = fields.replacen("input value=", "textarea value=", 1);
    assert_ne!(fields, area);
    check_field_insets(compile_app(manifest, &area).unwrap());
}

#[test]
fn content_insets_include_borders_and_clear_in_place() {
    let manifest = r#"{"name":"Labels","app":{"id":"org.example.labels","name":"Labels"}}"#;
    let attributes = r##"testId="name" width=200 height=64 box-sizing="border-box"
        border-style="solid" border-color="#123456" border-width=(stage < 2 ? 1 : 0)
        padding-top=(stage == 0 ? 13 : stage == 1 ? 2 : 0)
        padding-right=(stage == 0 ? 13 : stage == 1 ? 6 : 0)
        padding-bottom=(stage == 0 ? 13 : stage == 1 ? 4 : 0)
        padding-left=(stage == 0 ? 13 : stage == 1 ? 18 : 0)"##
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for control in [
        #[cfg(exact_select_control)]
        format!(
            r#"select aria-label="Size" {attributes}:
        option "Small" value="s""#
        ),
        format!(r#"text "Caption" {attributes}"#),
        format!(
            r##"text {attributes}:
        text "Caption"
        text "*" color="#cc0000""##
        ),
    ] {
        let source = format!(
            r#"component App:
  state stage = 0
  action advance:
    stage = stage + 1
  view:
    column:
      button "Next" press=advance testId="advance"
      {control}
"#
        );
        check_field_insets(compile_app(manifest, &source).unwrap());
    }
}

fn check_field_insets(plan: Plan) {
    let host = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Ios,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let field = find("name");
    let advance = find("advance");
    for (i, expected) in [Some([14.; 4]), Some([3., 7., 5., 19.]), None]
        .into_iter()
        .enumerate()
    {
        if i != 0 {
            assert_eq!(engine.post(Event::Press { node: advance }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut snapshot);
        }
        let row = snapshot.row::<exact_scene::FieldInsets>(field);
        assert_eq!(
            row.map(|(r, _)| [r.top, r.right, r.bottom, r.left]),
            expected
        );
    }
}

#[test]
fn completed_field_value_dispatches_change_once_without_repeating_input() {
    use exact_engine_api::ShownInput;
    use exact_scene::{Observation, Observed, Phase};
    let source = r#"component App:
  state edits = 0
  state changes = 0
  state last = ""
  action edit(value: string):
    edits = edits + 1
  action finish(value: string):
    last = value
    changes = changes + 1
  view:
    column:
      input aria-label="Editor" input=edit change=finish testId="editor"
      text `${edits}|${changes}|${last}` testId="status"
"#;
    let plan = contract::compile(source).unwrap();
    let host = HostInputs {
        viewport: exact_engine_api::DEFAULT_VIEWPORT,
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    engine.install_field_policy();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let mut find = |id: &str| {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("missing {id}")
        };
        node
    };
    let node = find("editor");
    let status = find("status");
    for (phase, start, settled, expected) in [
        (Phase::Changed, "", "café", "1|0|"),
        (Phase::Completed, "tea", "café", "1|1|café"),
        (Phase::Completed, "café", "café", "1|1|café"),
        (Phase::Completed, "café", "", "1|2|"),
    ] {
        let record = Observation {
            session: scene.header.session,
            generation: scene.header.generation,
            revision: scene.header.revision,
            node,
            node_generation: scene.item(node).unwrap().node.generation,
            interaction: 1,
            kind: Observed::Value as u32,
            phase: phase as u32,
            value_offset: start.len() as u32,
            value_count: settled.len() as u32,
        };
        let value = [start.as_bytes(), settled.as_bytes()].concat();
        assert_eq!(
            engine.post_observation(ShownInput::observation(record, value, false)),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.row::<exact_scene::Text>(status).unwrap().1, expected);
    }
    // A malformed starting value and an unclaimed suffix both leave the field alone.
    for value in [vec![0xff, b'x'], b"axy".to_vec()] {
        let record = Observation {
            session: scene.header.session,
            generation: scene.header.generation,
            revision: scene.header.revision,
            node,
            node_generation: scene.item(node).unwrap().node.generation,
            interaction: 2,
            kind: Observed::Value as u32,
            phase: Phase::Completed as u32,
            value_offset: 1,
            value_count: 1,
        };
        assert_eq!(
            engine.post_observation(ShownInput::observation(record, value, false)),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Dropped);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.row::<exact_scene::Text>(status).unwrap().1, "1|2|");
    }
}

#[test]
fn scale_origin_tracks_the_mounted_border_box() {
    let plan = contract::compile(r#"component App:
  state wide = false
  action resize:
    wide = !wide
  view:
    column:
      button "Resize" press=resize testId="resize"
      view testId="drawer" width=120 height=(wide ? 80 : 40) scale=(wide ? 2 : 1.5) transform-origin="left top" transition="height 200ms linear"
      view testId="panel" width=(wide ? 240 : 180) height=100 scale=0.5 transform-origin="left center" transition="scale 200ms ease-in"
      view testId="badge" width=120 height=80 scale=1.25 transform-origin="75% 10px"
      view testId="default" width=120 height=80 scale=1.25
      view testId="meter" width=120 height=80 scale="1 0.5" transform-origin="left top"
"#).unwrap();
    let host = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        platform: Box::new(FixedMeasure),
        column: StyleColumn::Ios,
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    let mut snapshot = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut snapshot);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let resize = find("resize");
    let drawer = find("drawer");
    let panel = find("panel");
    let badge = find("badge");
    let centered = find("default");
    let meter = find("meter");
    let row = |s: &Snapshot, id| s.row::<exact_scene::Transform>(id).unwrap().0;
    let initial = row(&snapshot, panel);
    assert_eq!((initial.tx, initial.ty, initial.scale), (-45., 0., 0.5));
    assert_eq!(initial.transitions, 1 | 32);
    assert_eq!(initial.scale_timing.duration, 0.2);
    assert_eq!(initial.scale_timing.curve, 2);
    // The host applies the new scale to the height shown in each frame.
    let still = row(&snapshot, drawer);
    assert_eq!(
        (still.tx, still.ty, still.ty_pct, still.transitions),
        (30., 0., 25., 8 | 32)
    );
    let corner = row(&snapshot, badge);
    assert_eq!(corner.transitions, 0);
    assert_eq!((corner.tx, corner.ty), (-7.5, 7.5));
    let middle = row(&snapshot, centered);
    assert_eq!((middle.tx, middle.ty), (0., 0.));
    // Half of the lost height is above the centre, and no width is lost.
    let level = row(&snapshot, meter);
    assert_eq!((level.tx, level.ty), (0., -20.));
    assert_eq!((level.scale, level.scale_y), (1., 0.5));
    assert_eq!(engine.post(Event::Press { node: resize }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut snapshot);
    assert_eq!(row(&snapshot, panel).tx, -60.);
    assert_eq!(row(&snapshot, drawer).ty_pct, 50.);
}

include!("native_views/accessibility.rs");

fn uikit_engine(plan: Plan) -> CoreEngine {
    let host = HostInputs {
        column: StyleColumn::Ios,
        platform: Box::new(FixedMeasure),
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
    };
    let mut links = exact_core_link::dynamic(host.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::selected(plan, 1, host, links).unwrap();
    engine.open("/").unwrap();
    engine
}

#[test]
fn transition_gates_keep_the_current_pose_for_release() {
    let plan = contract::compile(r#"style Fade:
  transition="opacity 125ms linear"
  -exact-layout-transition="250ms ease"

component App:
  state dragging = false
  action move(dx: number, dy: number):
    dragging = dx != 0 || dy != 0
  action toggle:
    dragging = !dragging
  view:
    column:
      button "Toggle" testId="trigger" press=toggle
      view testId="optional" width=(dragging ? 40 : 60) height=12 opacity=(dragging ? 0.5 : 1) style=[dragging ? Fade : none]
      view testId="panel" pan=move width=(dragging ? 220 : 100) height=80 opacity=(dragging ? 0.7 : 1) translate=(dragging ? "31px 0px" : "100px 0px") transition=(dragging ? "none" : "translate 220ms ease-out, rotate 250ms linear, opacity 100ms linear, background-color 350ms ease") -exact-layout-transition=(dragging ? "none" : "300ms ease-in")
      for name in ["badge", "peer"] key=name:
        view testId=name width=12 height=12 scale=(dragging ? 1.2 : 1)
          transition=(dragging == (name == "badge") ? "scale 450ms ease-in" : "none")
          -exact-layout-transition=(dragging ? "none" : "180ms ease")
"#).unwrap();
    let mut engine = uikit_engine(plan);
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let trigger = find("trigger");
    let panel = find("panel");
    let badge = find("badge");
    let peer = find("peer");
    let optional = find("optional");
    for drag in [false, true, false] {
        let fade = scene.row::<exact_scene::Transform>(optional).unwrap().0;
        assert_eq!(fade.opacity_timing.duration, if drag { 0.125 } else { 0. });
        assert_eq!(fade.layout_timing.duration, if drag { 0.25 } else { 0. });
        let row = scene.row::<exact_scene::Transform>(panel).unwrap().0;
        let scale = scene.row::<exact_scene::Transform>(badge).unwrap().0;
        assert_eq!(row.transitions, 2 | 4 | 16 | 64 | 128);
        assert_eq!(row.rotate_timing.duration, if drag { 0. } else { 0.25 });
        assert_eq!(row.background_timing.duration, if drag { 0. } else { 0.35 });
        assert_eq!(row.touch_action, 4);
        assert_eq!(row.tx, if drag { 31. } else { 100. });
        assert_eq!(row.translate_timing.duration, if drag { 0. } else { 0.22 });
        assert_eq!(row.opacity_timing.duration, if drag { 0. } else { 0.1 });
        assert_eq!(row.opacity_timing.curve, if drag { u32::MAX } else { 0 });
        assert_eq!(row.background_timing.curve, if drag { u32::MAX } else { 1 });
        assert_eq!(row.layout_timing.duration, if drag { 0. } else { 0.3 });
        let other = scene.row::<exact_scene::Transform>(peer).unwrap().0;
        assert_eq!(scale.scale_timing.duration, if drag { 0.45 } else { 0. });
        assert_eq!(other.scale_timing.duration, if drag { 0. } else { 0.45 });
        assert_eq!(scale.layout_timing.duration, if drag { 0. } else { 0.18 });
        assert_eq!(other.layout_timing, scale.layout_timing);
        assert_eq!(engine.post(Event::Press { node: trigger }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
}

#[test]
fn layout_transition_publishes_the_duration_its_state_selects() {
    let plan = contract::compile(r#"component App:
  state ms = 0
  action step:
    ms = ms >= 400 ? 0 : ms + 100
  view:
    column:
      button "Step" testId="step" press=step
      view testId="panel" width=(100 + ms) height=80 -exact-layout-transition=(ms > 0 ? (ms <= 100 ? "100ms ease-out" : ms <= 200 ? "200ms ease-out" : "400ms ease-out") : "none")
"#).unwrap();
    let mut engine = uikit_engine(plan);
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let (step, panel) = (find("step"), find("panel"));
    for duration in [0., 0.1, 0.2, 0.4, 0.4, 0.] {
        let row = scene.row::<exact_scene::Transform>(panel).unwrap().0;
        assert_eq!(row.transitions, 16);
        assert_eq!(row.layout_timing.duration, duration);
        assert_eq!(row.layout_timing.curve, if duration == 0. { 0 } else { 3 });
        assert_eq!(engine.post(Event::Press { node: step }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
}

#[test]
fn native_view_callbacks_keep_field_submit_and_refused_revisions_separate() {
    use exact_engine_api::{ShownInput, ShownInputs};
    let manifest =
        r#"{"name":"MapApp","app":{"id":"dev.exact.map","name":"MapApp"},"modules":["map-view"]}"#;
    let source = r#"component App:
  state log = ""
  action fieldSubmit:
    log = "field"
  action loaded:
    log = log + "L"
  action message(value: string):
    log = log + value
  action viewSubmit:
    log = log + "S"
  view:
    column:
      input aria-label="Search" submit=fieldSubmit testId="field"
      map-view load=loaded message=message submit=viewSubmit width=240 height=160 testId="map"
      text log testId="log"
"#;
    for captured in [false, true] {
        let plan = compile_app(manifest, source).unwrap();
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let identity = captured.then(|| engine.shown_identity());
        let mut scene = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut scene);
        let mut find = |id: &str| {
            let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
            else {
                panic!("missing {id}")
            };
            node
        };
        let field = find("field");
        let map = find("map");
        let log = find("log");
        let target = |scene: &Snapshot, node| {
            Target::new(
                scene.header.revision,
                node,
                scene.item(node).unwrap().node.generation,
            )
        };
        let send = |engine: &mut CoreEngine, target: Target, kind| {
            let event = Event::Native {
                target,
                kind,
                request: 0,
                value: "M".into(),
            };
            let post = match identity {
                Some(identity) => engine.post_shown(
                    identity,
                    target.revision,
                    target.generation,
                    ShownInput::from(event),
                ),
                None => engine.post(event),
            };
            assert_eq!(post, Verdict::Queued);
            engine.run()
        };
        // A Return from the input belongs to Event::Submit and requires a
        // field receiver. These callbacks belong to the app-owned view.
        let callbacks = [NativeEvent::Load, NativeEvent::Message, NativeEvent::Submit];
        for kind in callbacks {
            assert_eq!(
                send(&mut engine, target(&scene, field), kind),
                Verdict::Dropped
            );
            assert_eq!(
                send(&mut engine, target(&scene, map), kind),
                Verdict::Accepted
            );
            apply_next(&mut engine, &mut scene);
        }
        assert_eq!(scene.row::<exact_scene::Text>(log).unwrap().1, "LMS");
        if !captured {
            continue;
        }
        // A refused frame can leave the same view mounted through recovery.
        let mut refused = target(&scene, map);
        assert_eq!(
            send(&mut engine, refused, NativeEvent::Submit),
            Verdict::Accepted
        );
        let frame = engine.take_revision().unwrap().unwrap();
        refused.revision = frame.header.revision;
        assert_eq!(
            engine.refuse(Acknowledgement {
                session: frame.header.session,
                generation: frame.header.generation,
                revision: refused.revision,
            }),
            Verdict::Accepted
        );
        apply_next(&mut engine, &mut scene);
        assert_eq!(target(&scene, map).generation, refused.generation);
        for kind in callbacks.into_iter().chain([
            NativeEvent::Activate,
            NativeEvent::Focus,
            NativeEvent::Blur,
            NativeEvent::ControlChange,
        ]) {
            assert_eq!(
                send(&mut engine, refused, kind),
                Verdict::Dropped,
                "{kind:?}"
            );
        }
        assert_eq!(
            send(&mut engine, target(&scene, map), NativeEvent::Submit),
            Verdict::Accepted
        );
    }
}

#[test]
fn linear_background_keeps_the_alpha_ramp_and_removes_it_on_none() {
    let plan = contract::compile(r#"component App:
  state enabled = true
  action toggle:
    enabled = !enabled
  view:
    column:
      button "Toggle" testId="trigger" press=toggle
      view testId="panel" width=240 height=120 background-image=(enabled ? "linear-gradient(to top, rgba(0,0,0,0.8) 0%, transparent 50%)" : "none")
"#).unwrap();
    let host = HostInputs {
        column: StyleColumn::Ios,
        platform: Box::new(FixedMeasure),
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let trigger = find("trigger");
    let panel = find("panel");
    for enabled in [true, false, true] {
        let row = scene.row::<exact_scene::LinearGradient>(panel);
        assert_eq!(row.is_some(), enabled);
        if let Some((line, _)) = row {
            assert_eq!(
                [line.start_x, line.start_y, line.end_x, line.end_y],
                [0.5, 1., 0.5, 0.]
            );
            assert_eq!(line.light.count, 3);
            assert_eq!(
                line.light.stops[..3],
                [(0., 204), (0.5, 0), (1., 0)].map(|(at, c)| exact_scene::GradientStop::new(at, c))
            );
            assert_eq!(line.light, line.dark);
        }
        assert_eq!(engine.post(Event::Press { node: trigger }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
}

#[test]
fn selectable_paragraph_survives_a_text_update_without_affecting_other_labels() {
    let plan = contract::compile(
        r#"component App:
  state enabled = true
  action toggle:
    enabled = !enabled
  view:
    column:
      button "Toggle" testId="trigger" press=toggle
      text (enabled ? "One mountain" : "Two lakes") testId="reader" user-select="text"
      text "Title" testId="label" user-select="none"
"#,
    )
    .unwrap();
    let host = HostInputs {
        column: StyleColumn::Ios,
        platform: Box::new(FixedMeasure),
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
    };
    let mut engine = CoreEngine::new(plan, 1, host).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let mut find = |name: &str| match engine
        .sync(Question::Find {
            test_id: name.into(),
        })
        .unwrap()
    {
        Answered::Node(Some(id)) => id,
        _ => panic!("missing {name}"),
    };
    let trigger = find("trigger");

    let reader = find("reader");
    let label = find("label");
    for expected in ["One mountain", "Two lakes", "One mountain"] {
        let (row, value) = scene.row::<exact_scene::Text>(reader).unwrap();
        assert_eq!(value, expected);
        assert_eq!(row.selectable, 1);
        assert_eq!(
            scene.row::<exact_scene::Text>(label).unwrap().0.selectable,
            0
        );
        assert_eq!(engine.post(Event::Press { node: trigger }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
}

#[cfg(exact_native_measure)]
fn measured_field(source: &str) -> CoreEngine {
    let plan = compile_app(
        r#"{"name":"Panel","app":{"id":"dev.exact.panel","name":"Panel"},"modules":["native-toggle"]}"#,
        source,
    ).unwrap();
    CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: Viewport {
                width: 260.,
                ..exact_engine_api::DEFAULT_VIEWPORT
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        },
    )
    .unwrap()
}

#[cfg(exact_native_measure)]
#[path = "native_views/destination.rs"]
mod destination;

#[cfg(exact_native_measure)]
#[test]
fn native_view_fits_the_offer_before_the_first_placement() {
    let mut engine = measured_field(
        r#"component App:
  view:
    column align-items="flex-start":
      row align-items="baseline":
        native-toggle testId="field" width=130 note="Wrap"
        text "suffix" testId="suffix"
      native-toggle testId="next" width="100%" note="Wrap"
      native-toggle testId="fixed" width=260 height=40 note="Wrap"
"#,
    );
    engine.set_native_view_measure(|tag, props, width| {
        assert_eq!(tag, "native-toggle");
        props.contains("Wrap").then_some((8320. / width, Some(25.)))
    });
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    for (width, expected) in [(130., 168.), (260., 136.), (130., 168.)] {
        assert_eq!(
            engine.measure_view(width, |_, _, _| Ok([0; 4])),
            Some(expected)
        );
    }
    apply_next(&mut engine, &mut scene);
    let mut rect = |name: &str| {
        let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}")
        };
        let node = &scene.item(id).unwrap().node;
        (node.y, node.height)
    };
    assert_eq!(rect("field"), (0., 64.));
    assert_eq!(rect("suffix"), (10., 20.));
    assert_eq!(rect("next"), (64., 32.));
    assert_eq!(rect("fixed"), (96., 40.));
}

#[cfg(exact_native_measure)]
#[test]
fn native_view_reuses_fits_and_declines_until_props_or_fonts_change() {
    let mut engine = measured_field(
        r#"component App:
  state note = "Wrap"
  action edit(value: string):
    note = value
  view:
    column:
      native-toggle testId="field" width=130 note=note message=edit min-height=1
"#,
    );
    engine.set_native_view_measure(|_, props, width| {
        assert_eq!(width, 130.);
        if props.contains("Async") {
            return None;
        }
        Some((if props.contains("Wrap") { 64. } else { 32. }, None))
    });
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut scene);
    let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
        test_id: "field".into(),
    }) else {
        panic!("missing native field")
    };
    assert_eq!(scene.item(id).unwrap().node.height, 64.);
    assert_eq!(engine.work().unwrap().1.host_measurements, 1);
    for (note, height) in [("Short", 32.), ("Async", 1.)] {
        let target = Target::new(
            scene.header.revision,
            id,
            scene.item(id).unwrap().node.generation,
        );
        assert_eq!(
            engine.post(Event::Native {
                target,
                kind: NativeEvent::Message,
                request: 0,
                value: note.into()
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.item(id).unwrap().node.height, height);
        assert_eq!(engine.work().unwrap().1.host_measurements, 1, "{note}");
        assert!(engine.fonts_changed(exact_core_layout::refresh_fonts));
        assert_eq!(
            engine.work().unwrap().1.host_measurements,
            1,
            "refresh {note}"
        );
        apply_next(&mut engine, &mut scene);
    }
}

#[test]
fn native_view_uses_reported_size_only_on_the_current_mount_and_auto_axes() {
    use exact_engine_api::{ShownInput, ShownInputs};
    let plan = compile_app(
        r#"{"name":"Panel","app":{"id":"dev.exact.panel","name":"Panel"},"modules":["native-toggle"]}"#,
        r#"component App:
  view:
    column align-items="flex-start":
      native-toggle testId="toggle"
      native-toggle testId="fixed" width=82 height=38
      native-toggle testId="wide" inert=true width=122
      text "Other" testId="label"
      row align-items="baseline":
        native-toggle testId="word"
        text "suffix" testId="suffix"
"#,
    ).unwrap();
    let mut engine = CoreEngine::new(
        plan,
        1,
        HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        },
    )
    .unwrap();
    #[cfg(exact_native_measure)]
    engine.set_native_view_measure(|_, _, _| None);
    let mut scene = Snapshot::default();
    engine.open("/").unwrap();
    apply_next(&mut engine, &mut scene);
    let identity = engine.shown_identity();
    let mut find = |id: &str| {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("missing {id}")
        };
        node
    };
    let toggle = find("toggle");
    let fixed = find("fixed");
    let wide = find("wide");
    let label = find("label");
    let (word, suffix) = (find("word"), find("suffix"));
    let target = |scene: &Snapshot, node| {
        Target::new(
            scene.header.revision,
            node,
            scene.item(node).unwrap().node.generation,
        )
    };
    let size = |scene: &Snapshot, node| {
        let n = &scene.item(node).unwrap().node;
        (n.width, n.height)
    };
    let send = |engine: &mut CoreEngine, target: Target, request, value: &str| {
        let post = engine.post_shown(
            identity,
            target.revision,
            target.generation,
            ShownInput::from(Event::Native {
                target,
                kind: NativeEvent::IntrinsicSize,
                request,
                value: value.into(),
            }),
        );
        if post == Verdict::Queued {
            engine.run()
        } else {
            post
        }
    };
    let initial = target(&scene, toggle);
    assert_eq!(size(&scene, toggle), (0., 0.));
    assert_eq!(send(&mut engine, initial, 0, "61,28"), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    assert_eq!(size(&scene, toggle), (61., 28.));
    assert_eq!(send(&mut engine, initial, 0, "90,30"), Verdict::Dropped);
    let mut stale = target(&scene, toggle);
    stale.generation += 1;
    assert_eq!(send(&mut engine, stale, 0, "90,30"), Verdict::Dropped);
    assert_eq!(
        send(&mut engine, target(&scene, label), 0, "90,30"),
        Verdict::Dropped
    );
    for malformed in [
        "",
        "61",
        "61,28,",
        "61,28,NaN",
        "61,28,-0.5",
        "61,28,28.5",
        "61,28,1,1",
        "0,0,0",
        "NaN,28",
        "61,inf",
        "-1,2",
        "0,28",
        "61,0",
        &"7".repeat(65),
    ] {
        assert_eq!(
            send(&mut engine, target(&scene, toggle), 0, malformed),
            Verdict::AppRefused,
            "{malformed}"
        );
    }
    assert_eq!(
        send(&mut engine, target(&scene, toggle), 1, "61,28"),
        Verdict::AppRefused
    );
    apply_next(&mut engine, &mut scene);
    assert_eq!(size(&scene, toggle), (61., 28.));
    for (node, value, expected) in [
        (fixed, "61,28", (82., 38.)),
        (wide, "61,28", (122., 56.)),
        (toggle, "71.5,32.25", (71.5, 32.25)),
        (toggle, "0,0", (0., 0.)),
    ] {
        assert_eq!(
            send(&mut engine, target(&scene, node), 0, value),
            Verdict::Accepted
        );
        apply_next(&mut engine, &mut scene);
        assert_eq!(size(&scene, node), expected);
    }
    // The text's own baseline is 15 below its top. A size alone clears the view's baseline.
    for (value, top) in [("64,48,25.5", 10.5), ("64,48,30.25", 15.25), ("64,48", 33.)] {
        assert_eq!(
            send(&mut engine, target(&scene, word), 0, value),
            Verdict::Accepted
        );
        apply_next(&mut engine, &mut scene);
        assert_eq!(size(&scene, word), (64., 48.));
        assert_eq!(scene.item(suffix).unwrap().node.y, top, "{value}");
    }
}

#[path = "native_views/file_picker.rs"]
mod file_picker;

#[path = "native_views/files.rs"]
mod files;

#[path = "native_views/audio.rs"]
mod audio;
#[cfg(exact_vectors)]
#[path = "native_views/vectors.rs"]
mod vectors;

const VOICE: &str = include_str!("fixtures/voice/app.contract");

#[test]
fn transition_through_a_derive() {
    check_voice(VOICE, &["voice"]);
}

#[test]
fn transition_inline() {
    let source = VOICE.replace(
        "transition=motion",
        r#"transition=(pressed ? "opacity 110ms linear" : "opacity 500ms ease-out")"#,
    );
    check_voice(&source, &["voice"]);
}

#[test]
fn transition_through_two_styles() {
    let styles = r#"style Active:
  transition="opacity 110ms linear"
style Rest:
  transition="opacity 500ms ease-out"

"#;
    let source = VOICE.replace("transition=motion", "class=(pressed ? Active : Rest)");
    check_voice(&format!("{styles}{source}"), &["voice"]);
}

#[test]
fn transition_per_keyed_row() {
    check_voice(
        r#"component App:
  state pressed = false
  action toggle:
    pressed = !pressed
  view:
    column:
      for name in ["voice", "peer"] key=name:
        button "Voice" testId=name press=toggle opacity=(pressed ? 0.5 : 1)
          transition=(pressed == (name == "voice") ? "opacity 110ms linear" : "opacity 500ms ease-out")
"#,
        &["voice", "peer"],
    );
}

#[test]
fn transition_tracks_reduce_motion_without_changing_the_target() {
    let source = VOICE
        .replace("component App:", "type Media = { prefersReducedMotion: bool }\ncomponent App:\n  resource media = exactViewport() as shape Media")
        .replace("motion = ", r#"motion = media.prefersReducedMotion ? "none" : "#);
    let (mut engine, mut scene, nodes) = mount_voice(&source, &["voice"]);
    let node = nodes[0];
    let mut sample = engine.viewport_sample();
    for (preference, opacity, duration, curve) in [
        (Some(1), 1., 0., u32::MAX),
        (None, 0.5, 0., u32::MAX),
        (Some(0), 0.5, 0.11, 0),
        (None, 1., 0.5, 3),
    ] {
        if let Some(bits) = preference {
            sample.preferences = bits;
            assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
        } else {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        apply_next(&mut engine, &mut scene);
        let target = scene
            .row::<exact_scene::Effect>(node)
            .map_or(1., |e| e.0.opacity);
        assert_eq!(target, opacity);
        let row = scene.row::<exact_scene::Transform>(node).unwrap().0;
        assert_eq!(row.transitions, 2);
        let t = row.opacity_timing;
        assert_eq!((t.duration, t.curve), (duration, curve));
    }
}

fn mount_voice(source: &str, names: &[&str]) -> (CoreEngine, Snapshot, Vec<u32>) {
    let plan =
        contract::compile(&source.replace(r#""Voice" press"#, r#""Voice" testId="voice" press"#))
            .unwrap();
    mount(plan, names)
}

fn mount(plan: Plan, names: &[&str]) -> (CoreEngine, Snapshot, Vec<u32>) {
    let mut engine = uikit_engine(plan);
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let nodes: Vec<_> = names
        .iter()
        .map(|&name| {
            match engine
                .sync(Question::Find {
                    test_id: name.into(),
                })
                .unwrap()
            {
                Answered::Node(Some(id)) => id,
                _ => panic!("missing {name}"),
            }
        })
        .collect();
    (engine, scene, nodes)
}

fn check_voice(source: &str, names: &[&str]) {
    let (mut engine, mut scene, nodes) = mount_voice(source, names);
    for pressed in [false, true, false] {
        for (i, &node) in nodes.iter().enumerate() {
            let row = scene.row::<exact_scene::Transform>(node).unwrap().0;
            let opacity = scene
                .row::<exact_scene::Effect>(node)
                .map_or(1., |e| e.0.opacity);
            assert_eq!(opacity, if pressed { 0.5 } else { 1. });
            assert_eq!(row.transitions, 2);
            let t = row.opacity_timing;
            let fast = pressed == (i == 0);
            assert_eq!(
                (t.duration, t.curve),
                if fast { (0.11, 0) } else { (0.5, 3) }
            );
        }
        assert_eq!(
            engine.post(Event::Press { node: nodes[0] }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
    }
}

#[path = "native_views/pickers.rs"]
mod pickers;
#[path = "native_views/search.rs"]
mod search;

#[test]
fn placeholder_size_selects_the_field_reader_and_reaches_the_scene() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    for (style, size) in [
        ("", 0),
        (":\n      ::placeholder:\n        font-size=16", 16),
    ] {
        let source = format!(
            "component App:\n  view:\n    textarea aria-label=\"Notes\" testId=\"note\"{style}\n"
        );
        std::fs::write(&path, source).unwrap();
        let plan = contract::CompileSession::for_target(Some("ios"))
            .compile_path(&path)
            .unwrap();
        let mask = exact_core_plan::native_tables::selection_for_native(&plan, true);
        assert_eq!(mask & 1 != 0, size != 0);
        let (_, scene, nodes) = mount(plan, &["note"]);
        let row = scene.row::<exact_scene::FieldHints>(nodes[0]);
        assert_eq!(
            row.map_or(0, |(hint, _)| hint.editor_events >> 9 & 127),
            size
        );
    }
}

#[test]
fn grapheme_boundary_keeps_the_utf16_budget_per_field() {
    let plan = contract::compile(r#"component App:
  state draft = ""
  view:
    column:
      textarea bind=draft maxlength=2 -exact-maxlength-boundary="grapheme" aria-label="Answer" testId="area"
      textarea bind=draft maxlength=2 -exact-keyboard-accessory="done" aria-label="Done" testId="done"
      textarea bind=draft maxlength=2 -exact-keyboard-accessory="done" -exact-maxlength-boundary="grapheme" aria-label="Both" testId="both"
      input bind=draft maxlength=2 aria-label="Code" testId="plain"
      input bind=draft maxlength=0 -exact-maxlength-boundary="grapheme" aria-label="Name" testId="field"
"#).unwrap();
    let (_, scene, nodes) = mount(plan, &["area", "done", "both", "plain", "field"]);
    let fields = [(3, 32), (3, 16), (3, 48), (3, 0), (1, 32)];
    for (node, expected) in nodes.into_iter().zip(fields) {
        let (row, _) = scene.row::<exact_scene::FieldHints>(node).unwrap();
        assert_eq!((row.max_length_plus_one, row.editor_events), expected);
    }
}

#[test]
fn markdown_return_mode_tracks_the_live_editor() {
    let manifest = r#"{"name":"Notes","app":{"id":"org.example.notes","name":"Notes"},"data":["markdown-paragraphs"]}"#;
    let source = r#"component App:
  state body = "A note"
  state step = 0
  action advance:
    step = step + 1
  view:
    column:
      textarea bind=body testId="body" aria-label="Body" markup=(step == 2 ? "none" : "markdown") data-markdown-paragraphs=(step == 0 ? none : some(step == 3 ? "false" : "true"))
      textarea bind=body testId="blocks" aria-label="Blocks" markup="markdown" -exact-block-handles=true data-markdown-paragraphs=(step == 1 ? some("true") : none)
      textarea bind=body testId="smart" aria-label="Smart" markup="markdown" -exact-smart-dashes=true
      input bind=body testId="split" aria-label="Draft" writingsuggestions=(step > 1) -exact-writing-tools=(step == 1 || step == 3)
      textarea bind=body testId="own" aria-label="Own words" writingsuggestions=(step == 1) -exact-smart-insert-delete=(step == 1)
      button "Next" testId="next" press=advance
"#;
    let names = ["body", "blocks", "smart", "own", "split", "next"];
    let (mut engine, mut snapshot, nodes) = mount(compile_app(manifest, source).unwrap(), &names);
    let [body, blocks, smart, own, split, next] = nodes[..] else {
        unreachable!()
    };
    for (step, expected) in [1, 2, 0, 1, 2].into_iter().enumerate() {
        if step > 0 {
            assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut snapshot);
        }
        let (row, _) = snapshot.row::<exact_scene::FieldHints>(body).unwrap();
        assert_eq!(row.markdown, expected, "step {step}");
        // The system replaces neither quotes nor dashes in Markdown source.
        let off = if expected == 0 { 0 } else { 3 };
        assert_eq!(row.substitutions_off, off, "step {step}");
        let (row, _) = snapshot.row::<exact_scene::FieldHints>(own).unwrap();
        assert_eq!(
            row.substitutions_off,
            if step == 1 { 0 } else { 56 },
            "step {step}"
        );
        let (row, _) = snapshot.row::<exact_scene::FieldHints>(split).unwrap();
        assert_eq!(row.substitutions_off, [40, 8, 32, 0, 32][step]);
        let (row, _) = snapshot.row::<exact_scene::FieldHints>(blocks).unwrap();
        assert_eq!(row.markdown, if step == 1 { 6 } else { 5 }, "step {step}");
    }
    let (row, _) = snapshot.row::<exact_scene::FieldHints>(smart).unwrap();
    assert_eq!(row.substitutions_off, 1);
}

#[test]
fn keyboard_context_follows_the_editor_role() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      input aria-label="Word" testId="word" -exact-keyboard-context="word"
      textarea aria-label="Definition" testId="meaning" -exact-keyboard-context="definition"
      input aria-label="Other" testId="other"
"#,
    )
    .unwrap();
    let (_, scene, nodes) = mount(plan, &["word", "meaning", "other"]);
    for (id, role) in nodes
        .into_iter()
        .zip([Some("word"), Some("definition"), None])
    {
        assert_eq!(
            scene
                .row::<exact_scene::KeyboardContext>(id)
                .map(|(_, s)| s.as_str()),
            role
        );
    }
}

#[test]
fn placeholder_choices_reach_one_native_field() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let app = |tag: &str, hints: &str| {
        format!("component App:\n  view:\n    {tag} testId=\"q\" aria-label=\"Catalog\" placeholder={hints}\n")
    };
    let choices = r#"["Search by title\nor author", "\n", "Search"]"#;
    std::fs::write(&path, app("input type=\"search\"", choices)).unwrap();
    let compile = |host| contract::CompileSession::for_target(Some(host)).compile_path(&path);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let plan = compile(host).unwrap();
        let (_, scene, nodes) = mount(plan, &["q"]);
        let (row, words) = scene.row::<exact_scene::FieldHints>(nodes[0]).unwrap();
        assert_eq!(words, "Search by title or author\n \nSearch");
        assert_ne!(row.editor_events & (1 << 17), 0);
    }
    for host in ["tvos", "watchos"] {
        let (_, scene, nodes) = mount(compile(host).unwrap(), &["q"]);
        let (row, words) = scene.row::<exact_scene::FieldHints>(nodes[0]).unwrap();
        assert_eq!(words, "Search");
        assert_eq!(row.editor_events & (1 << 17), 0);
    }
    for (tag, hints) in [
        ("textarea", choices),
        ("input field-sizing=\"content\"", choices),
        ("input", "[]"),
        ("input", r#"["ok", ""]"#),
        ("input", r#"["one", 2]"#),
    ] {
        std::fs::write(&path, app(tag, hints)).unwrap();
        assert!(compile("ios").is_err(), "{tag} {hints}");
    }
}
