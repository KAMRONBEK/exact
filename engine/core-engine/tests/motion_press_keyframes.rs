//! Regression tests for tactile press feedback (`Table::PressFeedback`) and CSS keyframe
//! animations (`Table::KeyframeAnim`), covering `exact-core-plan` admission, `exact-core-link`
//! P9 predicates & product emission, and `exact-core-engine` scene projection.

use exact_plan::Plan;
use std::path::Path;

fn compile(src: &str) -> Plan {
    let plan = contract::compile(src).unwrap_or_else(|e| panic!("compile failed: {e}\n{src}"));
    Plan::decode(&plan.encode()).unwrap()
}

#[test]
fn hello_uses_neither_press_feedback_nor_animations() {
    let hello_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    let compiled = contract::compile_path(&hello_path).expect("compile apps/hello");
    let plan = Plan::decode(&compiled.encode()).unwrap();
    assert!(!exact_core_link::plan_uses_press_feedback(&plan));
    assert!(!exact_core_link::plan_uses_animations(&plan));
}

#[test]
fn admits_press_feedback_and_closed_conditional_keyframes_and_emits_product_links() {
    let src = r##"keyframes onboardingIn
  from opacity=0 translate="0 12px"
  to opacity=1 translate="0 0"

keyframes cardExit
  from opacity=1 scale=1
  to opacity=0 scale=0.92

component App
  state still = false
  state firm = false
  action toggle
    still = !still
    firm = !firm
  view
    column
      box animation=(still ? "none" : "onboardingIn 400ms ease-out 120ms both") -exact-exit-animation="cardExit 200ms ease-in forwards" testId="hero"
        text "Welcome"
      button press=toggle -exact-press-opacity=0.72 testId="cta"
        :active
          scale=(firm ? 1 : 0.96)
          background-color="light-dark(#e5e7eb, #374151)"
        text "Continue"
"##;
    let plan = compile(src);
    assert!(exact_core_link::plan_uses_press_feedback(&plan));
    assert!(exact_core_link::plan_uses_animations(&plan));

    let admission = exact_core_link::admit(&plan).unwrap();
    assert!(
        admission.missing.is_empty(),
        "unexpected admission refusals: {:?}",
        admission.missing
    );

    let ios_admission = exact_core_link::admit_ios(&plan, false).unwrap();
    assert!(
        ios_admission.missing.is_empty(),
        "unexpected iOS admission refusals: {:?}",
        ios_admission.missing
    );

    let non_native_err = exact_core_link::emit(&plan).unwrap_err();
    assert!(
        non_native_err.contains("Table::PressFeedback") && non_native_err.contains("fix:"),
        "non-native emit must refuse press feedback with actionable fix, got: {non_native_err}"
    );
    let emitted = exact_core_link::emit_native(&plan, false, false, true, false)
        .expect("emit native product links");
    assert!(
        emitted.contains("KeyframeAnims(") && emitted.contains("EmptyAnim("),
        "expected KeyframeAnims and EmptyAnim arms in emitted links:\n{emitted}"
    );
    assert!(
        emitted.contains("press_opacity(")
            && emitted.contains("press_scale(")
            && emitted.contains("press_background_color("),
        "expected press feedback paint ops in emitted links:\n{emitted}"
    );
}

#[test]
fn refuses_unsupported_keyframe_property_fail_closed() {
    let src = r##"keyframes badBorder
  from border-top-color="#ff0000"
  to border-top-color="#0000ff"

component App
  view
    box animation="badBorder 300ms linear"
      text "Bad"
"##;
    let plan = compile(src);
    let admission = exact_core_link::admit(&plan).unwrap();
    assert!(
        admission.missing.contains_key("value.style.animation"),
        "unsupported keyframe property must be refused fail-closed, got: {:?}",
        admission.missing
    );
}

#[test]
fn static_default_press_and_none_animation_keep_predicates_false() {
    let src = r##"component App
  view
    column
      box animation="none"
        text "Still"
      button -exact-press-opacity=1
        :active
          scale=1
        text "Default"
      button -exact-press-opacity=0.9999995
        text "NearOne"
"##;
    let plan = compile(src);
    assert!(!exact_core_link::plan_uses_press_feedback(&plan));
    assert!(!exact_core_link::plan_uses_animations(&plan));
}

#[test]
fn refuses_unresolved_keyframes_over_limits_and_f32_overflow_fail_closed() {
    let base = compile(
        r##"keyframes a
  from opacity=0
  to opacity=1

component App
  view
    box animation="a 100ms linear"
      text "Target"
"##,
    );
    // Helper: parse a direct `Value::str(...)` through `exact_core_link::parse_style` on `base`'s animation binding.
    let anim_binding = base
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::Animation as u16
        })
        .expect("animation binding");

    // 1. >8 animations refused fail-closed at plan link time (even if bypassing Contract frontend).
    let nine_anims = exact_plan::Value::str(
        "a 100ms, a 100ms, a 100ms, a 100ms, a 100ms, a 100ms, a 100ms, a 100ms, a 100ms",
    );
    assert!(
        exact_core_link::parse_style(&base, &anim_binding, &nine_anims).is_none(),
        ">8 animations must be refused fail-closed"
    );

    // 2. >32 stops refused fail-closed at admission / link time.
    let mut dense_css = String::new();
    for i in 0..33 {
        dense_css.push_str(&format!("{}%{{opacity:{:.3}}}", i * 3, (i as f32) / 33.0));
    }
    let mut dense_plan = base.clone();
    let css_id = exact_plan::StrId(dense_plan.strings.len() as u32);
    dense_plan.strings.push(dense_css);
    dense_plan.keyframes[0].css = css_id;
    let admission = exact_core_link::admit(&dense_plan).unwrap();
    assert!(
        admission.missing.contains_key("value.style.animation"),
        ">32 stops must be refused fail-closed, got: {:?}",
        admission.missing
    );

    // 3. Unresolved @keyframes name in closed plan refused fail-closed.
    let mut unresolved = base.clone();
    unresolved.keyframes.clear();
    let admission = exact_core_link::admit(&unresolved).unwrap();
    assert!(
        admission.missing.contains_key("value.style.animation"),
        "unresolved @keyframes name must be refused fail-closed, got: {:?}",
        admission.missing
    );

    // 4. f64 -> f32 overflow on duration*1000, delay*1000, iterations, scale, translate, rotate.
    for (label, anim_val) in [
        ("duration overflow", "a 1e38s linear"),
        ("delay overflow", "a 1s linear 1e38s"),
        ("iterations overflow", "a 1s linear 1e40"),
    ] {
        assert!(
            exact_core_link::parse_style(&base, &anim_binding, &exact_plan::Value::str(anim_val))
                .is_none(),
            "{label} must be refused fail-closed"
        );
    }
    for (label, css) in [
        ("scale overflow", "from{scale:1}to{scale:1e40}"),
        ("second scale overflow", "from{scale:1}to{scale:1 1e40}"),
        (
            "translate overflow",
            "from{translate:0 0}to{translate:1e40px 0}",
        ),
        ("rotate overflow", "from{rotate:0deg}to{rotate:1e40deg}"),
    ] {
        let mut p = base.clone();
        let id = exact_plan::StrId(p.strings.len() as u32);
        p.strings.push(css);
        p.keyframes[0].css = id;
        let admission = exact_core_link::admit(&p).unwrap();
        assert!(
            admission.missing.contains_key("value.style.animation"),
            "{label} must be refused fail-closed, got: {:?}",
            admission.missing
        );
    }
}

#[cfg(exact_native)]
mod native_projection {
    use super::compile;
    use exact_core_engine::{CoreEngine, HostInputs};
    use exact_core_plan::StyleColumn;
    use exact_engine_api::{
        Answered, Deadlines, Engine, Event, Question, StyledPlatform, Verdict, Viewport,
    };
    use exact_scene::{
        motion::{anim_flag, press_flag},
        Acknowledgement, KeyframeAnim, Metrics, PressFeedback, Snapshot,
    };

    struct FixedMeasure;
    impl StyledPlatform for FixedMeasure {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
            let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
            Metrics::new((text.len() as f32 * 8.0).max(8.0), 20.0, 15.0)
        }
    }

    fn apply_next(engine: &mut CoreEngine, snapshot: &mut Snapshot) {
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

    fn find_by_test_id(engine: &mut CoreEngine, id: &str) -> u32 {
        match engine.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            other => panic!("node with testId={id:?} not found: {other:?}"),
        }
    }

    #[test]
    fn a_returning_exit_follows_its_condition_and_key_across_recycled_numbers() {
        let source = r#"keyframes leave
  to opacity=0

component App
  state step = 0
  action next
    step = step + 1
  view
    column
      button "Next" press=next testId="next"
      if step != 1
        text "Tooltip" testId="tip" -exact-exit-animation="leave 2s linear both"
      for name in (step == 0 ? ["a"] : step == 1 ? ["b"] : ["b", "a"]) key=name
        text name testId=name -exact-exit-animation="leave 2s linear both"
"#;
        let open = |source| {
            let plan = compile(source);
            let host = HostInputs {
                viewport: exact_engine_api::DEFAULT_VIEWPORT,
                platform: Box::new(FixedMeasure),
                column: StyleColumn::Web,
            };
            let mut engine = CoreEngine::new(plan, 1, host).unwrap();
            let mut scene = Snapshot::default();
            engine.open("/").unwrap();
            apply_next(&mut engine, &mut scene);
            (engine, scene)
        };
        let (mut engine, mut scene) = open(source);
        let next = find_by_test_id(&mut engine, "next");
        let read = |engine: &mut CoreEngine, scene: &Snapshot, id| {
            let node = find_by_test_id(engine, id);
            let (_, wire) = scene.row::<KeyframeAnim>(node).unwrap();
            let generation = scene.item(node).unwrap().node.generation;
            let address = exact_scene::motion::decode_base64_wire(wire)
                .unwrap()
                .exit_address
                .unwrap();
            assert_eq!(
                engine.exit_address(node, generation).as_ref(),
                Some(&address)
            );
            assert_eq!(engine.exit_address(node, generation.wrapping_add(1)), None);
            (node, address)
        };
        let advance = |engine: &mut CoreEngine, scene: &mut Snapshot| {
            assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(engine, scene);
        };
        let tip = read(&mut engine, &scene, "tip");
        let a = read(&mut engine, &scene, "a");
        advance(&mut engine, &mut scene);
        let b = read(&mut engine, &scene, "b");
        advance(&mut engine, &mut scene);
        let back = read(&mut engine, &scene, "tip");
        let again = read(&mut engine, &scene, "a");
        // Force the same number at the same declaration with a different first key.
        let (mut other, display) = open(&source.replace(r#"["a"]"#, r#"["b"]"#));
        let recycled = read(&mut other, &display, "b");
        assert_eq!(a.0, recycled.0);
        assert_ne!(a.1, recycled.1);
        assert_eq!(b.1, recycled.1);
        assert_ne!(tip.0, back.0);
        assert_ne!(tip.1, a.1);
        assert_eq!(back.1, tip.1);
        assert_eq!(again.1, a.1);
    }

    #[cfg(exact_host_appkit)]
    #[test]
    fn appkit_rotation_keeps_the_signed_axis_on_every_mounted_box() {
        let plan = compile(
            r#"component App:
  view:
    column:
      for name in ["First", "Second"] key=name:
        text name testId=name rotate="0 0 -1 90deg"
      view testId="shared" gesture="pan" rotate="0 0 -1 90deg"
      text "Still" testId="still" rotate="none"
"#,
        );
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut scene = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut scene);
        for label in ["First", "Second", "shared"] {
            let node = find_by_test_id(&mut engine, label);
            let (row, _) = scene
                .row::<exact_scene::Transform>(node)
                .unwrap_or_else(|| panic!("missing box transform on {label}"));
            assert_eq!(
                [row.axis_x, row.axis_y, row.axis_z, row.angle],
                [0., 0., -1., 90.]
            );
            assert!(scene.row::<exact_scene::Gesture>(node).is_none());
        }
        let still = find_by_test_id(&mut engine, "still");
        assert!(scene.row::<exact_scene::Transform>(still).is_none());
    }

    #[cfg(exact_host_appkit)]
    #[test]
    fn appkit_closed_computed_rotation_follows_its_state() {
        let plan = compile(
            r#"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      button "Next" press=next testId="next"
      text "Chevron" testId="chevron" rotate=(step == 1 ? "0 0 -1 0.25turn" : step == 2 ? "none" : "0deg")
"#,
        );
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Web,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut scene = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut scene);
        let [next, chevron] = ["next", "chevron"].map(|id| find_by_test_id(&mut engine, id));
        let mut poses = Vec::new();
        for press in 0..3 {
            let row = scene.row::<exact_scene::Transform>(chevron);
            poses.push(row.map(|(r, _)| [r.axis_x, r.axis_y, r.axis_z, r.angle]));
            if press < 2 {
                assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                apply_next(&mut engine, &mut scene);
            }
        }
        assert_eq!(poses[1], Some([0., 0., -1., 90.]));
        for still in [poses[0], poses[2]] {
            assert!(still.is_none_or(|pose| pose[3] == 0.), "{poses:?}");
        }
    }

    #[cfg(not(exact_host_appkit))]
    mod rotations;

    #[test]
    fn projects_press_feedback_and_keyframe_anim_and_toggles_cleanly() {
        let src = r##"keyframes onboardingIn
  from opacity=0 translate="0 12px"
  to opacity=1 translate="0 0"

keyframes fadeOut
  from opacity=1 scale=1
  to opacity=0 scale="0.4 0.55"

component App
  state still = false
  state firm = false
  action toggle
    still = !still
    firm = !firm
  view
    column
      box animation=(still ? "none" : "onboardingIn 400ms ease-out 120ms both") testId="animated"
        text "Hero"
      box -exact-exit-animation="fadeOut 200ms ease-in forwards" testId="exiting"
        text "Modal"
      button press=toggle -exact-press-opacity=0.75 testId="cta"
        :active
          scale=(firm ? 1 : 0.96)
          background-color="light-dark(#e5e7eb, #374151)"
        text "Tap"
      button -exact-press-opacity=1 testId="plain"
        :active
          scale=1
        text "Plain"
"##;
        let plan = compile(src);
        let host = HostInputs {
            viewport: Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut snapshot = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut snapshot);

        let animated = find_by_test_id(&mut engine, "animated");
        let exiting = find_by_test_id(&mut engine, "exiting");
        let cta = find_by_test_id(&mut engine, "cta");
        let plain = find_by_test_id(&mut engine, "plain");

        // Plain pressable with default opacity=1, scale=1 emits NO Table::PressFeedback row.
        assert!(
            snapshot.row::<PressFeedback>(plain).is_none(),
            "default press styles must not emit Table::PressFeedback"
        );

        // CTA emits Table::PressFeedback with opacity, scale, and light/dark bg.
        let (pf, _) = snapshot
            .row::<PressFeedback>(cta)
            .expect("cta emits Table::PressFeedback");
        assert_eq!(
            pf.flags,
            press_flag::HAS_OPACITY | press_flag::HAS_SCALE | press_flag::HAS_BG
        );
        assert!((pf.opacity - 0.75).abs() < 1e-4);
        assert!((pf.scale - 0.96).abs() < 1e-4);
        assert_eq!(pf.bg_light, 0xe5e7ebff);
        assert_eq!(pf.bg_dark, 0x374151ff);

        // Animated box emits Table::KeyframeAnim with HAS_ENTER and valid EXKA base64 wire.
        let (ka, wire) = snapshot
            .row::<KeyframeAnim>(animated)
            .expect("animated emits Table::KeyframeAnim");
        assert_eq!(ka.flags, anim_flag::HAS_ENTER);
        assert!(
            wire.starts_with("RVhLQQ"),
            "expected EXKA base64 prefix, got {wire}"
        );

        // Exiting box emits Table::KeyframeAnim with HAS_EXIT.
        let (xka, xwire) = snapshot
            .row::<KeyframeAnim>(exiting)
            .expect("exiting emits Table::KeyframeAnim");
        assert_eq!(xka.flags, anim_flag::HAS_EXIT);
        assert!(
            xwire.starts_with("RVhLQQ"),
            "expected EXKA base64 prefix, got {xwire}"
        );
        let exit = exact_scene::motion::decode_base64_wire(xwire).unwrap().exit;
        let factors: Vec<_> = exit[0].stops.iter().map(|stop| stop.scale).collect();
        assert_eq!(factors, [Some([1.0, 1.0]), Some([0.4, 0.55])]);

        // Press CTA to toggle `still = true` and `firm = true`.
        assert_eq!(engine.post(Event::Press { node: cta }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut snapshot);

        // `still == true` -> animation="none" removes Table::KeyframeAnim row cleanly.
        assert!(
            snapshot.row::<KeyframeAnim>(animated).is_none(),
            "animation=none must remove Table::KeyframeAnim row"
        );
        // `firm == true` -> press_scale=1 clears HAS_SCALE while keeping HAS_OPACITY and HAS_BG.
        let (pf2, _) = snapshot
            .row::<PressFeedback>(cta)
            .expect("cta retains PressFeedback for opacity + bg");
        assert_eq!(pf2.flags, press_flag::HAS_OPACITY | press_flag::HAS_BG);
        assert!((pf2.scale - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_shared_background_selects_press_feedback_without_styling_the_buttons() {
        let plan = compile(
            r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    row testId="row":
      :has(:active):
        background-color="light-dark(#b9ddff, #123456)"
      button "Go" press=flip testId="button"
"##,
        );
        assert!(exact_core_link::plan_uses_press_feedback(&plan));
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
        let row = find_by_test_id(&mut engine, "row");
        let button = find_by_test_id(&mut engine, "button");
        let (fill, _) = snapshot.row::<PressFeedback>(row).unwrap();
        assert_eq!(
            fill.flags,
            press_flag::HAS_BG | press_flag::FOLLOWS_CONTROLS
        );
        assert_eq!((fill.bg_light, fill.bg_dark), (0xb9ddffff, 0x123456ff));
        assert!(snapshot.row::<PressFeedback>(button).is_none());
    }

    #[test]
    fn a_press_paints_each_child_that_the_control_names() {
        let src = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    view press=flip role="button" aria-label="Pick" testId="pick":
      :active:
        opacity=0.5
        #dot:
          scale=1
          background-color="light-dark(#e5e7eb, #374151)"
        #name:
          opacity=0.25
      Card():
        if on:
          view#dot testId="dot"
        else:
          view#dot testId="dot" scale=0
      text "Name" id="name" testId="name"
component Card():
  slot
  view:
    column:
      view:
        children
"##;
        let plan = compile(src);
        assert!(exact_core_link::plan_uses_press_feedback(&plan));
        let admission = exact_core_link::admit_ios(&plan, false).unwrap();
        assert!(admission.missing.is_empty(), "{:?}", admission.missing);
        // The links of an app select the reader of such rows, and nobody else's do.
        let own = "component App:\n  view:\n    button \"A\":\n      :active:\n        scale=0.9\n";
        let own = compile(own);
        let selects = |links: &str| {
            let units = links.split("paint::fixed_with::<").skip(1);
            let units = units.map(|rest| rest.split('>').next().unwrap());
            let mut units = units.map(|bits| bits.parse::<u32>().unwrap());
            units.any(|bits| bits & exact_core_plan::paint::PRESSED_CHILDREN != 0)
        };
        for (plan, named) in [(&plan, true), (&own, false)] {
            let host = exact_core_plan::AdmissionHost::UIKit;
            let mut gaps = exact_core_link::ProductGaps::default();
            let reach = exact_core_link::Reach::Plan;
            let ios = exact_core_link::emit_apple_with_sites(
                plan,
                false,
                false,
                host,
                Some(true),
                reach,
                &mut gaps,
            );
            for links in [ios.unwrap().0, exact_core_link::emit_android(plan).unwrap()] {
                assert_eq!(selects(&links), named, "{links}");
                assert!(links.contains("press_scale("), "{links}");
                assert_eq!(links.contains("press_background_color("), named, "{links}");
            }
        }
        let host = HostInputs {
            viewport: Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut snapshot = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut snapshot);
        let pick = find_by_test_id(&mut engine, "pick");
        for _ in 0..2 {
            // Each arm has a dot of its own, two boxes of the card inside the control.
            let dot = find_by_test_id(&mut engine, "dot");
            let (press, _) = snapshot.row::<PressFeedback>(dot).unwrap();
            let shown = press_flag::HAS_SCALE | press_flag::HAS_BG;
            assert_eq!(press.flags, shown | 3 << press_flag::UP_SHIFT);
            assert_eq!((press.scale, press.bg_light), (1., 0xe5e7ebff));
            let above = |id| snapshot.parent(id);
            let card = above(dot).and_then(above).and_then(above);
            assert_eq!(card, Some(pick));
            let name = find_by_test_id(&mut engine, "name");
            let (press, _) = snapshot.row::<PressFeedback>(name).unwrap();
            let shown = press_flag::HAS_OPACITY | press_flag::OPACITY_ABSOLUTE;
            assert_eq!(press.flags, shown | 1 << press_flag::UP_SHIFT);
            assert_eq!(press.opacity, 0.25);
            let (own, _) = snapshot.row::<PressFeedback>(pick).unwrap();
            assert_eq!((own.flags, own.opacity), (shown, 0.5));
            assert_eq!(engine.post(Event::Press { node: pick }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut snapshot);
        }
    }

    #[test]
    fn press_opacity_near_one_and_inline_animation_none_override_match_predicates() {
        let src = r##"keyframes pulse
  from opacity=0.2
  to opacity=1

style Pulsing
  animation="pulse 300ms linear"

component App
  state clear = false
  action flip
    clear = !clear
  view
    column
      button press=flip -exact-press-opacity=0.9999995 testId="nearOne"
        text "Near"
      box class=Pulsing animation="none" testId="inlineNone"
        text "Cleared"
      box class=Pulsing animation=(clear ? "none" : "pulse 300ms linear") testId="dynNone"
        text "Dynamic"
"##;
        let plan = compile(src);
        assert!(!exact_core_link::plan_uses_press_feedback(&plan));
        let host = HostInputs {
            viewport: Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut snapshot = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut snapshot);

        let near_one = find_by_test_id(&mut engine, "nearOne");
        let inline_none = find_by_test_id(&mut engine, "inlineNone");
        let dyn_none = find_by_test_id(&mut engine, "dynNone");

        assert!(
            snapshot.row::<PressFeedback>(near_one).is_none(),
            "-exact-press-opacity=0.9999995 must agree with plan_uses_press_feedback (no row)"
        );
        assert!(
            snapshot.row::<KeyframeAnim>(inline_none).is_none(),
            "inline animation=none must clear earlier animation declaration"
        );
        assert!(
            snapshot.row::<KeyframeAnim>(dyn_none).is_some(),
            "dynamic animation starts active"
        );

        assert_eq!(
            engine.post(Event::Press { node: near_one }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut snapshot);
        assert!(
            snapshot.row::<KeyframeAnim>(dyn_none).is_none(),
            "switching dynamic animation to none must clear Table::KeyframeAnim"
        );
    }

    #[test]
    fn unread_view_timeline_sends_no_keyframes_with_press_feedback() {
        let plan = compile(
            r#"component App:
  state on = false
  action toggle:
    on = !on
  view:
    scroll height=200:
      button "Toggle" press=toggle testId="card" -exact-press-opacity=0.75 view-timeline="--card"
"#,
        );
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut snapshot = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut snapshot);
        let card = find_by_test_id(&mut engine, "card");
        assert!(snapshot.row::<PressFeedback>(card).is_some());
        assert!(snapshot.row::<KeyframeAnim>(card).is_none());
    }

    #[test]
    fn a_named_card_and_child_share_geometry_but_have_independent_ranges() {
        let plan = compile(
            r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    scroll height=200 timeline-scope="--hero":
      box testId="hero" view-timeline="--hero"
      box testId="sibling" animation="fade 1s linear both" animation-timeline="--hero"
      column testId="card" view-timeline="--card x 10% 4px" animation="fade 1s linear both" animation-timeline="--card" animation-range="entry":
        text "Caption" testId="child" animation="fade 1s linear both" animation-timeline="--card" animation-range="exit"
"#,
        );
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
        let [hero, sibling, card, child] = ["hero", "sibling", "card", "child"].map(|id| {
            let node = find_by_test_id(&mut engine, id);
            let (_, wire) = snapshot.row::<KeyframeAnim>(node).unwrap();
            exact_scene::motion::decode_base64_wire(wire)
                .unwrap()
                .timeline
                .unwrap()
        });
        assert_eq!(hero.view.unwrap().name, sibling.consumer);
        let source = card.view.unwrap();
        assert!(source.horizontal);
        assert_eq!((source.inset, source.percent_mask), ([10., 4.], 1));
        assert_eq!(source.name, card.consumer);
        assert_eq!(source.name, child.consumer);
        assert_eq!((card.percent_mask, child.percent_mask), (75, 111));
    }

    #[test]
    fn a_start_time_reaches_the_host_and_leaves_the_session_idle() {
        // Later than 2^32 ms, where the row wraps and an f32 would lose half a second. The row
        // takes the nearest millisecond.
        let plan = compile(
            r#"type Note = { at: number }
keyframes pass:
  from translate="200px 0px"
  to translate="-200px 0px"
component App:
  state start: number? = none
  state notes = [Note(at=1000), Note(at=60000)]
  action play:
    start = some(4294968295.6)
  action before:
    start = some(-0.6)
  action stop:
    start = none
  view:
    column:
      button "Play" press=play testId="play"
      button "Before" press=before testId="before"
      button "Stop" press=stop testId="stop"
      box testId="fixed" animation="pass 2s linear both" -exact-animation-start-time=16777217
      box testId="chosen" animation="pass 2s linear both" -exact-animation-start-time=(start == none ? none : 60000)
      box testId="still" -exact-animation-start-time=start
      for note in notes key=note.at:
        box testId=`note-${note.at}` animation="pass 2s linear both" -exact-animation-start-time=(start == none ? none : some((start ?? 0) + note.at - 1000))
"#,
        );
        let admission = exact_core_link::admit_ios(&plan, false).unwrap();
        assert!(admission.missing.is_empty(), "{:?}", admission.missing);
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(FixedMeasure),
            column: StyleColumn::Ios,
        };
        let mut engine = CoreEngine::new(plan, 1, host).unwrap();
        let mut snapshot = Snapshot::default();
        engine.open("/").unwrap();
        apply_next(&mut engine, &mut snapshot);
        let boxes = ["fixed", "chosen", "note-1000", "note-60000"]
            .map(|id| find_by_test_id(&mut engine, id));
        let still = find_by_test_id(&mut engine, "still");
        let timed = anim_flag::HAS_ENTER | anim_flag::HAS_START;
        let at = |start| (timed, start);
        let unset = (anim_flag::HAS_ENTER, 0);
        for (press, notes) in [
            (None, [unset; 2]),
            (Some("play"), [at(1000), at(60_000)]),
            (Some("before"), [at(u32::MAX), at(58_999)]),
            (Some("stop"), [unset; 2]),
        ] {
            if let Some(press) = press {
                let node = find_by_test_id(&mut engine, press);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                apply_next(&mut engine, &mut snapshot);
            }
            let rows = boxes.map(|node| {
                let (row, _) = snapshot.row::<KeyframeAnim>(node).unwrap();
                (row.flags, row.start)
            });
            let chosen = if notes == [unset; 2] {
                unset
            } else {
                at(60_000)
            };
            assert_eq!(
                rows,
                [at(16_777_217), chosen, notes[0], notes[1]],
                "{press:?}"
            );
            // A start without an animation asks the host for nothing.
            assert!(snapshot.row::<KeyframeAnim>(still).is_none());
            // The host moves the notes, so the session arms no turn for them.
            assert!(engine.armed_deadline().is_none(), "{press:?}");
            assert!(engine.take_revision().unwrap().is_none(), "{press:?}");
        }
    }

    #[test]
    fn a_drag_timeline_of_none_leaves_the_scroll_timeline_of_its_element() {
        for styles in [
            r#"scroll-timeline="--feed x" -exact-drag-timeline="none""#,
            r#"-exact-drag-timeline="none" scroll-timeline="--feed x""#,
        ] {
            let plan = compile(&format!(
                "component App\n  view\n    scroll height=100 testId=\"feed\" {styles}\n      text \"Row\"\n"
            ));
            let host = HostInputs {
                viewport: Viewport {
                    width: 390.0,
                    height: 844.0,
                    font: 16.0,
                },
                platform: Box::new(FixedMeasure),
                column: StyleColumn::Ios,
            };
            let mut engine = CoreEngine::new(plan, 1, host).unwrap();
            let mut snapshot = Snapshot::default();
            engine.open("/").unwrap();
            apply_next(&mut engine, &mut snapshot);
            let feed = find_by_test_id(&mut engine, "feed");
            let (_, wire) = snapshot.row::<KeyframeAnim>(feed).expect(styles);
            let timeline = exact_scene::motion::decode_base64_wire(wire)
                .unwrap()
                .timeline
                .unwrap();
            assert_ne!(timeline.source, 0, "{styles}");
            assert!(timeline.horizontal && !timeline.drag, "{styles}");
        }
    }
}
