use super::*;

#[test]
fn a_timeline_source_alone_needs_the_animation_wire() {
    use exact_plan::code_links::KEYFRAME_WIRE;
    for (attrs, linked) in [("", false), (r#"scroll-timeline="--page y""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    scroll height=80 {attrs}:\n      view height=100\n"
        ))
        .unwrap();
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(KEYFRAME_WIRE), linked);
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(KEYFRAME_WIRE).count(), 1);
    }
}

#[test]
fn apple_scroll_timelines_keep_point_offsets() {
    let source = r#"keyframes fade
  from opacity=0
  to opacity=1
component App
  view
    column timeline-scope=" --unused, --swipe "
      scroll height=100 scroll-timeline="--swipe x"
        text "Food" animation="fade 1s linear both" animation-timeline="--swipe" animation-range="0px 16px"
      box animation="fade 1s linear(0, .8 50%, 1) both" animation-timeline="--swipe" animation-range="4px 80%"
"#;
    let plan = contract::compile(source).unwrap();
    admit_ios(&plan, false).unwrap();
    let links = emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(links.contains("PiecewiseLinear"));
    use exact_core_plan::{paint::Timeline, Declaration};
    let timeline = |id| {
        let b = plan.bindings.iter().find(|b| b.is_style(id)).unwrap();
        let value = exact_core_plan::literal_value(&plan, &b).unwrap();
        crate::parse_style(&plan, &b, &value).unwrap()
    };
    let Declaration::Timeline(Timeline::Scope(names)) = timeline(StyleId::TimelineScope) else {
        panic!("missing scope")
    };
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    assert_eq!(
        timeline(StyleId::ScrollTimelineName),
        Declaration::Timeline(Timeline::Source(names[1]))
    );
    assert_eq!(
        timeline(StyleId::AnimationTimeline),
        Declaration::Timeline(Timeline::Consumer(names[1]))
    );
    let mac = emit_appkit(&plan, false, false, true, false).unwrap();
    for value in [16f32, 4., 80.] {
        assert!(
            links.contains(&value.to_bits().to_string())
                && mac.contains(&value.to_bits().to_string()),
            "missing range edge {value}"
        );
    }
    assert!(emit_android(&plan).is_err());
}

#[test]
fn apple_hosts_drive_a_view_timeline_from_the_nearest_scroller() {
    let source = r#"keyframes fade:
  from opacity=0.6
  to opacity=1
component App:
  view:
    scroll height=240:
      box height=300
      text "Example" animation="fade 1s linear both" animation-timeline="view()"
      box height=300
"#;
    let plan = |value: &str| contract::compile(&source.replace("view()", value)).unwrap();
    use exact_scene::motion::{VIEW_X, VIEW_Y};
    for (value, axis) in [
        ("view()", VIEW_Y),
        ("view(y)", VIEW_Y),
        ("view(block)", VIEW_Y),
        ("view(x)", VIEW_X),
        ("view(inline)", VIEW_X),
    ] {
        let p = plan(value);
        admit_ios(&p, false).unwrap();
        let links = emit_uikit(&p, false, false, true, false).unwrap();
        let mac = emit_appkit(&p, false, false, true, false).unwrap();
        assert!(
            [links, mac]
                .iter()
                .all(|s| s.contains(&format!("Timeline::Consumer({axis})"))),
            "{value}"
        );
        let android = emit_android(&p).unwrap_err();
        assert!(android.contains("animation_timeline"), "{android}");
    }
    let mut timed = emit_uikit(&plan("auto"), false, false, true, false).unwrap();
    let marker = exact_plan::code_links::VIEW_TIMELINES;
    assert!(!timed.contains(marker));
    assert!(timed.contains(exact_plan::code_links::KEYFRAME_WIRE));
    enable_plan_updates(&mut timed);
    assert!(timed.contains(marker));
    let named =
        plan(r#"--card" view-timeline="--card x 10% 4px" animation-range="entry 0% exit 100%"#);
    admit_ios(&named, false).unwrap();
    let links = emit_uikit(&named, false, false, true, false).unwrap();
    let mac = emit_appkit(&named, false, false, true, false).unwrap();
    for field in [
        marker,
        "ViewName(",
        "ViewHorizontal(true)",
        "ViewInset([1092616192, 1082130432], 1)",
        "Range([0, 1120403456], 107)",
    ] {
        assert!(links.contains(field) && mac.contains(field), "{field}");
    }
    assert!(emit_android(&named).is_err());
    for value in ["scroll()", "view(10%)", "view(y 4px auto)"] {
        let error = admit_ios(&plan(value), false).unwrap_err();
        assert!(error.contains("animation_timeline"), "{error}");
    }
}

#[test]
fn a_plan_without_a_scroller_omits_the_view_source_from_the_motion_wire() {
    let p = contract::compile(
        r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    column view-timeline="--card" animation="fade 1s linear both":
      box animation="fade 1s linear both" animation-timeline="--card"
"#,
    )
    .unwrap();
    let binding = p
        .bindings
        .iter()
        .find(|b| b.is_style(StyleId::ViewTimelineName))
        .unwrap();
    let name = exact_core_plan::literal_value(&p, &binding).unwrap();
    assert!(matches!(
        crate::parse_style(&p, &binding, &name),
        Some(exact_core_plan::Declaration::Timeline(
            exact_core_plan::paint::Timeline::ViewName(0)
        ))
    ));
}

#[test]
fn ios_drag_timeline_shares_its_name_with_the_animation_it_drives() {
    use exact_core_plan::{paint::Timeline, Declaration};
    let source = r#"keyframes fade
  from opacity=0
  to opacity=1
component App
  view
    box gesture="swipe(right)" -exact-drag-timeline="--grade x"
      text "Good" animation="fade 1s linear both" animation-timeline="--grade" animation-range="0px 64px"
"#;
    let parsed = |source: &str, id| {
        let plan = contract::compile(source).unwrap();
        admit_ios(&plan, false).unwrap();
        let b = plan.bindings.iter().find(|b| b.is_style(id)).unwrap();
        let value = exact_core_plan::literal_value(&plan, &b).unwrap();
        crate::parse_style(&plan, &b, &value).unwrap()
    };
    let knee = source.replace("0px 64px", "knee 0% knee -20%");
    assert_eq!(
        parsed(&knee, StyleId::AnimationRange),
        Declaration::Timeline(Timeline::Range(
            [0, (-20f32).to_bits()],
            exact_scene::motion::KNEE_MASK
        ))
    );
    for (axis, horizontal) in [(" x", true), (" y", false), ("", false)] {
        let source = source.replace(" x\"", &format!("{axis}\""));
        let Declaration::Timeline(Timeline::Consumer(name)) =
            parsed(&source, StyleId::AnimationTimeline)
        else {
            panic!("missing name")
        };
        assert_eq!(
            parsed(&source, StyleId::DragTimeline),
            Declaration::Timeline(Timeline::Drag(name, horizontal)),
            "{axis}"
        );
    }
}
