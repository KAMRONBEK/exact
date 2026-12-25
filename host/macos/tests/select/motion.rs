use exact_macos::{
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};

#[test]
fn transform_and_hover_reads_follow_the_selected_scene() {
    let config = MacosAppConfig::defaults_for("hello");
    let common = [
        include_str!("../../swift/Applier.swift"),
        include_str!("../../swift/Placement.swift"),
        include_str!("../../swift/ViewRecycling.swift"),
        include_str!("../../swift/Input.swift"),
    ];
    for (attrs, transform, hover) in [
        ("", false, false),
        ("scale=0.5", true, false),
        ("hover=point", false, true),
        ("scale=0.5 hover=point", true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state over = false\n  action point(inside: bool):\n    over = inside\n  view:\n    view width=40 height=40 {attrs}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.native_hints, transform || hover, "{attrs}");
        let (_, links) = emit_links(&selected);
        assert_eq!(
            links.contains("let macosHasHover: Bool = true"),
            hover,
            "{attrs}"
        );
        assert_eq!(links.contains("typealias MacHoverPath"), hover, "{attrs}");
        let reads = |name: &str| links.contains(name) || common.iter().any(|s| s.contains(name));
        assert_eq!(
            (reads("transforms"), reads("SceneNativeEvent")),
            (transform, hover),
            "{attrs}"
        );
    }
}

#[test]
fn mac_scale_pivot_uses_the_native_transform_and_only_links_when_needed() {
    let config = MacosAppConfig::defaults_for("Cover");
    for (style, expected) in [
        (r#"scale=(small ? 0.5 : 1) transform-origin="0 0""#, true),
        ("scale=1", false),
        (r#"rotate="45deg""#, true),
        (r#"rotate="0deg""#, false),
        (r#"rotate="2turn""#, false),
        (r#"rotate="0 0 -1 90deg""#, true),
        (r#"rotate=(small ? "90deg" : "0deg")"#, true),
        (r#"rotate=(small ? "0.5turn" : "none")"#, true),
        (r#"scale=0.5"#, true),
        (r#"translate="10% 5%""#, true),
        (
            r#"background-color=(small ? "red" : "blue") transition="background-color 350ms ease""#,
            true,
        ),
        ("", false),
    ] {
        let source = format!("component App:\n  state small = true\n  view:\n    view width=180 height=120 {style}\n");
        let plan = contract::compile(&source).unwrap();
        let admission = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(&plan)
            .unwrap();
        assert!(
            admission.missing.is_empty(),
            "{style}: {:?}",
            admission.missing
        );
        for release in [false, true] {
            let selected = select_for_plan(&plan, &config, release);
            let (_, links) = emit_links(&selected);
            assert_eq!(links.contains("ExactSceneTransform"), expected, "{style}");
            if expected {
                assert!(selected.native_hints);
            }
        }
    }
    for rotate in [
        r#""x 45deg""#,
        r#"(small ? "1 0 0 45deg" : "0deg")"#,
        "angle",
    ] {
        let source = format!(
            "component App:\n  state small = true\n  state angle = \"45deg\"\n  view:\n    text \"Tilt\" rotate={rotate}\n"
        );
        let admission = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(&contract::compile(&source).unwrap())
            .unwrap();
        assert!(
            admission.missing.contains_key("value.style.rotate"),
            "{rotate}: {:?}",
            admission.missing
        );
    }
    let chevron = contract::compile(
        "component App:\n  state on = false\n  view:\n    view rotate=(on ? \"90deg\" : \"none\")\n",
    )
    .unwrap();
    let android = |plan| {
        exact_core_link::dynamic(exact_core_plan::StyleColumn::Web)
            .admit_on(
                exact_core_plan::AdmissionHost::AndroidCanvas,
                plan,
                |_, _| {},
            )
            .unwrap()
            .missing
    };
    assert!(android(&chevron).is_empty());
    let free = contract::compile(
        "component App:\n  state angle = \"45deg\"\n  view:\n    view rotate=angle\n",
    )
    .unwrap();
    assert!(android(&free).contains_key("value.style.rotate"));
    let product = exact_core_link::emit_appkit(&chevron, false, false, true, true).unwrap();
    assert!(product.contains(".with_rotation::<true, false>()"));
}

#[test]
fn mac_mounts_select_their_own_transition_gate() {
    let config = MacosAppConfig::defaults_for("Cover");
    let source = r#"component App:
  state still = false
  view:
    view width=200 height=120 scale=0.5 transform-origin="0 0" transition=(still ? "none" : "scale 350ms ease")
"#;
    let plan = contract::compile(source).unwrap();
    let code = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(false)"));
    let layout = source
        .replace(
            "scale=0.5 transform-origin=\"0 0\" transition=",
            "-exact-layout-transition=",
        )
        .replace("scale 350ms ease", "-exact-spring(438.6, 41.9, 1)");
    let spring = contract::compile(&layout).unwrap();
    let code = exact_core_link::emit_appkit(&spring, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(true)"));
    let selection = select_for_plan(&spring, &config, true);
    assert!(selection.layout_transitions);
    let (_, links) = emit_links(&selection);
    assert!(links.contains("layout_timing"));
    let stepped =
        contract::compile(&layout.replace("-exact-spring(438.6, 41.9, 1)", "1s steps(3)")).unwrap();
    assert!(exact_core_link::emit_appkit(&stepped, false, false, true, true).is_err());
    let base = source.split(" transition=").next().unwrap();
    let immediate = contract::compile(base).unwrap();
    let off = contract::compile(&format!("{base} transition=\"none\"\n")).unwrap();
    let fixed = contract::compile(&format!("{base} -exact-layout-transition=\"none\"\n")).unwrap();
    for (p, enabled) in [
        (&plan, true),
        (&immediate, false),
        (&off, false),
        (&fixed, false),
    ] {
        let selection = select_for_plan(p, &config, true);
        assert!(!selection.layout_transitions);
        let (_, links) = emit_links(&selection);
        assert_eq!(links.contains("scale_timing"), enabled);
    }
    let rotating = source
        .replace(
            r#"scale=0.5 transform-origin="0 0""#,
            r#"rotate=(still ? "none" : "90deg")"#,
        )
        .replace("scale 350ms ease", "rotate 240ms linear");
    let turn = contract::compile(&rotating).unwrap();
    exact_core_link::emit_appkit(&turn, false, false, true, true).unwrap();
    let selection = select_for_plan(&turn, &config, true);
    assert!(!selection.layout_transitions);
    assert!(emit_links(&selection).1.contains("rotate_timing"));
    for bad in [
        "rotate -exact-spring(438.6, 41.9, 1)",
        "rotate 240ms linear, scale 240ms linear",
        "rotate 240ms linear, translate 240ms linear",
        "height 200ms ease",
        "scale 1s, height 250ms",
        "scale 1s steps(3)",
    ] {
        let plan = contract::compile(&source.replace("scale 350ms ease", bad)).unwrap();
        assert!(
            exact_core_link::emit_appkit(&plan, false, false, true, true).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn mac_layout_transition_selects_among_closed_durations() {
    let config = MacosAppConfig::defaults_for("Panel");
    let source = r#"component App:
  state ms = 0
  state label = "slow"
  view:
    view width=200 height=120 -exact-layout-transition=(ms > 0 ? (ms <= 100 ? "100ms ease-out" : ms <= 200 ? "200ms ease-out" : "400ms ease-out") : "none")
"#;
    let plan = contract::compile(source).unwrap();
    let code = exact_core_link::emit_appkit(&plan, false, false, true, true).unwrap();
    assert!(code.contains("skip_transition(true)"));
    for seconds in [0.1f32, 0.2, 0.4] {
        let op = format!("layout_duration({})", seconds.to_bits());
        assert!(code.contains(&op), "{op}");
    }
    let selection = select_for_plan(&plan, &config, true);
    assert!(selection.layout_transitions);
    let (_, links) = emit_links(&selection);
    assert!(links.contains("layout_timing"));
    // Arms that differ in more than duration, or that the build cannot bound, stay refused.
    for bad in [
        "\"400ms linear\"",
        "\"400ms ease-out 20ms\"",
        "\"400ms steps(3)\"",
        "\"opacity 400ms ease-out\"",
        "label",
    ] {
        let source = source.replace("\"400ms ease-out\"", bad);
        let plan = contract::compile(&source).unwrap();
        assert!(
            exact_core_link::emit_appkit(&plan, false, false, true, true).is_err(),
            "{bad}"
        );
    }
}
