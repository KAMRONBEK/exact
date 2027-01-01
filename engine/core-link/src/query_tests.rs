use super::{material_sp, plan_summary};

#[test]
fn only_named_text_selects_material_samples() {
    let samples = |node| {
        let source = format!("component App:\n  state flag = true\n  view:\n    {node}\n");
        material_sp(&contract::compile(&source).unwrap())
    };
    for node in [
        r#"text "a""#,
        r#"text "a" font-size=16"#,
        r#"text "a" font-size="1rem""#,
    ] {
        assert_eq!(samples(node), "0", "{node}");
    }
    for node in [
        r#"h1 "a""#,
        r#"text "a" font="-exact-title1""#,
        r#"text "a" font-size="min(-exact-title1, 32px)""#,
        r#"text "a" font-size=(flag ? "-exact-caption2" : "12px")"#,
    ] {
        assert_eq!(samples(node), "11,12,14,16,20,22,24,28,32,36,44", "{node}");
    }
}

#[test]
fn rounded_clips_require_both_a_clip_and_corners_on_its_owner() {
    let selects = |node: &str| {
        let source =
            format!("component App:\n  state r = 12\n  view:\n    {node}:\n      text \"Row\"\n");
        crate::plan_uses_android_rounded_clips(&contract::compile(&source).unwrap())
    };
    assert!(!selects("box"));
    assert!(!selects("box border-radius=12"));
    assert!(!selects(r#"box border-radius=12 overflow="visible""#));
    assert!(!selects("scroll height=80"));
    for radius in ["0", r#""0px""#, r#""0%""#, r#""0.0em""#, r#""0rem""#] {
        let node = format!("scroll height=80 border-radius={radius}");
        assert!(!selects(&node), "{node}");
    }
    assert!(selects(r#"scroll height=80 border-radius="0.5%""#));
    assert!(!selects(r#"box overflow="hidden""#));
    assert!(selects(r#"box border-radius=12 overflow="hidden""#));
    assert!(selects("scroll height=80 border-top-left-radius=r"));
}

#[test]
fn android_opens_the_menu_of_a_held_button_and_links_that_only_where_asked() {
    let answers = |button: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action back:\n    n = n + 1\n  view:\n    column:\n      button \"Back\" {button}\n      column id=\"history\" popover=\"auto\" role=\"menu\":\n        button \"First\" press=back\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut refusals = crate::android_presenter_refusals(&plan);
        assert!(refusals.next().is_none(), "{button}");
        crate::plan_uses_context_menus(&plan)
    };
    assert!(answers(r#"press=back contextPopover="history""#));
    assert!(answers("contextmenu=back"));
    assert!(!answers(r#"press=back popovertarget="history""#));
}

#[test]
fn plan_summary_reports_app_id_and_component_counts() {
    let mut b = exact_plan::builder::PlanBuilder::new(1, 2);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let _ = b.node(1, Some(root), None, 0, &[], &[], None);
    let mut plan = b.finish().unwrap();
    plan.app_id = "app.example.demo".into();
    let parsed: serde_json::Value = serde_json::from_str(&plan_summary(&plan, false)).unwrap();
    assert_eq!(parsed["appId"], "app.example.demo");
    assert_eq!(parsed["nodes"], 2);
    assert_eq!(parsed["bindings"], 0);
    assert_eq!(parsed["componentDefs"], 0);
    assert_eq!(parsed["componentUses"], 0);
    assert!(parsed.get("componentDefNames").is_none());

    let with_names: serde_json::Value = serde_json::from_str(&plan_summary(&plan, true)).unwrap();
    assert_eq!(with_names["componentDefNames"], serde_json::json!([]));
}

#[test]
fn plan_summary_sorts_definition_names_and_counts_each_use() {
    let mut plan = contract::compile(
        r#"component App:
  view:
    column:
      Badge()
      Label()
      Badge()
      Label()
component Badge:
  view:
    text "New"
component Label:
  view:
    text "Inbox"
"#,
    )
    .unwrap();
    plan.component_defs.reverse();
    let mut expected = serde_json::json!({
        "appId": plan.app_id,
        "nodes": plan.nodes.len(),
        "bindings": plan.bindings.len(),
        "componentDefs": 2,
        "componentUses": 4,
    });
    let summary = |name| {
        let render = super::value_query(name).unwrap();
        serde_json::from_str::<serde_json::Value>(&render(&plan)).unwrap()
    };
    assert_eq!(summary("--plan-summary"), expected);
    expected["componentDefNames"] = serde_json::json!(["Badge", "Label"]);
    assert_eq!(summary("--plan-summary-names"), expected);
}

#[test]
fn any_hit_slop_edge_selects_the_android_reader() {
    let selects = |style: &str| {
        let source = format!("component App:\n  view:\n    button \"Add\" {style}\n");
        let plan = contract::compile(&source).unwrap();
        assert!(
            crate::android_presenter_refusals(&plan).next().is_none(),
            "{style}"
        );
        crate::plan_uses_hit_slop(&plan)
    };
    assert!(!selects("padding=8"));
    assert!(selects(r#"-exact-hit-slop="8px""#));
    assert!(selects(r#"-exact-hit-slop="0 0 0 4px""#));
}

#[test]
fn each_plan_flag_has_one_searchable_name() {
    for pair in super::FLAGS.windows(2) {
        assert!(pair[0].0 < pair[1].0, "{} before {}", pair[0].0, pair[1].0);
    }
}

#[test]
fn android_refuses_caret_affinity_and_requires_field_presenters() {
    for command in [
        "blur()",
        r#"setSelectionRange("note", 1, 1)"#,
        r#"setSelectionRange("note", 1, 2, "forward")"#,
        r#"setSelectionRange("note", 1, 1, affinity="upstream")"#,
        r#"format("note", "bold")"#,
        r#"setRangeText("note", "…")"#,
    ] {
        let source = format!(
            r#"component App:
  state note = ""
  action go:
    {command}
  view:
    column:
      button "Go" press=go
      textarea id="note" bind=note markup="markdown" aria-label="Note"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let check = |fields, replacements| {
            crate::check_android_commands(&plan, fields, replacements, false, false)
        };
        if command.contains("affinity") {
            assert!(check(true, true).unwrap_err().contains("affinity"));
            continue;
        }
        assert_eq!(check(true, true), Ok(()), "{command}");
        assert_eq!(
            check(true, false).is_err(),
            command.starts_with("setRangeText")
        );
        let error = check(false, false).expect_err(command);
        assert!(error.contains("exact_field_commands"), "{command}: {error}");
    }
}

#[test]
fn android_selects_markdown_independently_of_pills() {
    for (markup, field) in [
        ("", false),
        (r#"markup="none""#, false),
        (r#"markup="markdown""#, true),
        (r#"markup=(styled ? "markdown" : "none")"#, true),
        (r#"atoms="who" atomFaces=[]"#, false),
        (r#"markup="markdown" atoms="who" atomFaces=[]"#, true),
    ] {
        let source = format!(
            r#"atom who link="who:"
component App:
  state styled = true
  state page = "- [ ] Send the notes"
  view:
    column:
      text page markup="markdown"
      textarea bind=page aria-label="Page" {markup}
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(crate::plan_uses_markdown_field(&plan), field, "{markup}");
        let gaps: Vec<_> = crate::android_presenter_refusals(&plan).collect();
        assert!(gaps.is_empty(), "{markup}");
        crate::emit_android(&plan).unwrap();
    }
}

#[test]
fn android_visibility_selects_only_drawn_subtrees() {
    let panel = |style, child| {
        contract::compile(&format!("component Drawer:\n  state open = true\n  view:\n    column:\n      column {style}:\n        {child}\n")).unwrap()
    };
    let bound = r#"visibility=(open ? "visible" : "hidden")"#;
    let passive =
        contract::compile("component App:\n  view:\n    text \"Never\" visibility=\"hidden\"\n")
            .unwrap();
    let source = crate::emit_android(&passive).unwrap();
    assert!(!source.contains("Some(exact_core_eval::run)"));
    assert!(!source.contains("with_canvas_visibility"));
    assert_eq!(super::answer(&passive, "--has-visibility"), Some(false));
    let inherited = panel(
        bound,
        r#"text "Settings" visibility=(open ? some("hidden") : none)"#,
    );
    crate::emit_android(&inherited).unwrap();
    for style in ["", bound] {
        let plan = panel(style, r#"text "Settings""#);
        let source = crate::emit_android(&plan).unwrap();
        assert_eq!(source.contains("with_canvas_visibility"), style == bound);
        assert_eq!(
            super::answer(&plan, "--has-visibility"),
            Some(style == bound)
        );
    }
    for (child, repair) in [
        (r#"text "Settings" visibility="visible""#, "unset"),
        (r#"input aria-label="Name" value="Settings""#, "input"),
    ] {
        let plan = panel(bound, child);
        let refusal = crate::android_presenter_refusals(&plan)
            .find(|r| r.key == "host.android.visibility")
            .unwrap();
        assert!(refusal.repair.contains(repair), "{}", refusal.repair);
    }
}

#[test]
fn android_visibility_reports_every_independent_child_and_surface() {
    let source = r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden"):
      text "A" visibility="visible"
      text "B" visibility="visible"
      canvas surface=world() width=40 height=40
      progress value=1 id="options" popover="auto"
      text:
        text "Run" visibility="hidden"
"#;
    let plan = contract::compile(source).unwrap();
    let gaps: Vec<_> = crate::android_presenter_refusals(&plan)
        .filter(|r| r.key == "host.android.visibility")
        .map(|r| (r.repair, r.sites.len()))
        .collect();
    for (repair, count) in [
        ("unset", 2),
        ("canvas", 1),
        ("popover", 1),
        ("paragraph", 1),
    ] {
        assert!(
            gaps.iter()
                .any(|(text, sites)| text.contains(repair) && *sites == count),
            "{gaps:?}"
        );
    }
}

#[test]
fn android_visibility_allows_fields_when_the_parent_cannot_hide() {
    for word in ["visible", "unset"] {
        let plan = contract::compile(&format!(
            r#"component Drawer:
  view:
    column visibility="{word}":
      input aria-label="Name" value="Settings"
"#
        ))
        .unwrap();
        crate::emit_android(&plan).unwrap();
    }
}

/// On iOS, macOS and Android, `display="none"` hides an input that `showPicker` opens. A `visibility`
/// is refused by name.
#[test]
fn a_file_input_is_hidden_by_display_and_not_by_visibility() {
    for (style, admitted) in [
        (r#"display="none""#, true),
        (r#"visibility="hidden""#, false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  action choose:
    showPicker("docs")
  view:
    column:
      button "Import" press=choose
      input type="file" id="docs" {style} aria-label="Documents"
"#
        ))
        .unwrap();
        let android = crate::android_presenter_refusals(&plan)
            .any(|r| r.key == "host.android.visibility" && r.repair.contains("input"));
        assert_eq!(android, !admitted, "{style}");
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            let refusal = emit(&plan, false, false, true, false).err();
            assert_eq!(refusal.is_none(), admitted, "{style}: {refusal:?}");
            assert!(refusal.is_none_or(|e| e.contains("value.style.visibility")));
        }
    }
}

#[test]
fn android_visibility_checks_the_values_written_to_state() {
    let plan = contract::compile(
        r#"component Drawer:
  state word = "visible"
  action hide:
    word = "bogus"
  view:
    button "Hide" press=hide visibility=word
"#,
    )
    .unwrap();
    let refusal = crate::emit_android(&plan).unwrap_err();
    assert!(
        refusal.contains("visibility") && refusal.contains("hidden"),
        "{refusal}"
    );
}

#[test]
fn only_a_transition_on_a_box_with_a_list_selects_the_android_player() {
    for (node, selected) in [
        (r#"box transition="transform 1s""#, false),
        (
            r#"column:
      box transform="skewX(10deg)"
      svg width=100 height=100 transform="skewX(10)" transition="transform 1s":
        rect width=10 height=10"#,
            false,
        ),
        (
            r#"box transform="skewX(10deg)" transition="transform 1s" animation="none""#,
            true,
        ),
        (
            r#"svg width=100 height=100 transform="skewX(10)" transition="transform 1s, rotate 1s":
      rect width=10 height=10"#,
            false,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {node}\n")).unwrap();
        assert_eq!(
            super::answer(&plan, "--has-list-transitions"),
            Some(selected),
            "{node}"
        );
        assert!(
            !crate::android_presenter_refusals(&plan)
                .any(|gap| gap.key == "host.android.transition.transform"),
            "{node}"
        );
    }
}

#[test]
fn android_visibility_alert_dialog() {
    let plan = contract::compile(
        r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden"):
      view role="alertdialog" aria-label="Alert"
"#,
    )
    .unwrap();
    assert!(crate::emit_android(&plan).unwrap_err().contains("dialog"));
}

#[test]
fn android_visibility_uses_the_last_matching_time() {
    for (tail, immediate) in [
        ("visibility 0s", true),
        ("visibility 600ms, visibility 0s", true),
        ("visibility 0s, visibility 600ms", false),
        ("visibility 0s 600ms", false),
        ("all 600ms", false),
    ] {
        let plan = contract::compile(&format!(r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden") translate=(open ? "0 0" : "100px 0") transition="translate 600ms, {tail}"
"#)).unwrap();
        let links = crate::emit_android(&plan).unwrap();
        assert_eq!(super::answer(&plan, "--has-clock"), Some(true));
        assert_eq!(
            links.contains(exact_plan::code_links::LIVE_TIME),
            !immediate,
            "{tail}"
        );
        assert_eq!(
            links.contains(exact_plan::code_links::VISIBILITY_MOTION),
            !immediate,
            "{tail}"
        );
    }
}

#[test]
fn apple_visibility_links_a_clock_only_for_timed_changes() {
    use exact_plan::code_links::VISIBILITY_MOTION;
    let label = contract::compile(
        r#"component App:
  view:
    text "Label" visibility="hidden" transition="visibility 600ms"
"#,
    )
    .unwrap();
    for emit in [crate::emit_uikit, crate::emit_appkit] {
        assert!(emit(&label, false, false, true, false)
            .unwrap()
            .contains(VISIBILITY_MOTION));
    }
    for (list, timed) in [
        ("translate 600ms", false),
        ("visibility 0s", false),
        ("translate 600ms, visibility 0s", false),
        ("visibility 600ms, visibility 0s", false),
        ("visibility 0s, visibility 600ms", true),
        ("translate 600ms, visibility 0s 600ms", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden") transition="{list}"
"#
        ))
        .unwrap();
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            let links = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(links.contains(VISIBILITY_MOTION), timed, "{list}");
        }
    }
}

#[test]
fn android_checks_the_easing_of_cancelled_visibility_before_playing_a_slide() {
    let plan = contract::compile(
        r#"component Drawer:
  view:
    column transition="translate 600ms, visibility 600ms steps(2), visibility 0s"
"#,
    )
    .unwrap();
    assert!(crate::android_presenter_refusals(&plan)
        .any(|r| r.key == "host.android.transition.translate" && r.repair.contains("easing")));
}

#[test]
fn apple_visibility_requires_a_closed_target_and_reports_bad_slide_timing() {
    use exact_core_plan::{presentation::refused_transitions, BindingKey};
    for (attributes, list, names) in [
        ("", "\"visibility 0s 600ms\"", vec!["visibility"]),
        (
            "visibility=word",
            "\"visibility 0s 600ms\"",
            vec!["visibility"],
        ),
        (
            "visibility=\"visible\"",
            r#"(open ? "translate 600ms" : "translate 600ms 100ms, visibility 0s 600ms")"#,
            vec![],
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component Drawer:
  state word = "visible"
  state open = true
  action change:
    open = !open
    word = word + " "
  view:
    column {attributes} transition={list}:
      button "Change" press=change
"#
        ))
        .unwrap();
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            let error = emit(&plan, false, false, true, false).unwrap_err();
            assert!(error.contains("transition"), "{error}");
        }
        let binding = plan
            .bindings
            .iter()
            .find(|b| b.is_style(exact_core_plan::vocab::StyleId::Transition))
            .unwrap();
        assert_eq!(refused_transitions(&plan, &binding), names);
    }
}

#[test]
fn apple_visibility_cannot_complete_as_a_layer_animation() {
    for target in ["drawer", "slide"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state open = true
  action advance:
    open = true
  action close:
    open = false
    motion("{target}", then=advance)
  view:
    column:
      button "Close" id="slide" press=close
      column id="drawer" visibility=(open ? "visible" : "hidden") transition="visibility 600ms"
"#
        ))
        .unwrap();
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            assert_eq!(
                emit(&plan, false, false, true, false).is_err(),
                target == "drawer"
            );
        }
    }
}

#[test]
fn android_visibility_drawer_reads_motion_preferences() {
    let plan = contract::compile(r#"component Drawer:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden") translate=(open ? "0 0" : "100px 0") transition=(open ? "translate 600ms" : "translate 600ms, visibility 0s 600ms")
"#).unwrap();
    crate::emit_android(&plan).unwrap();
    assert_eq!(super::answer(&plan, "--has-reduced-motion"), Some(true));
}

#[test]
fn android_visibility_constant_needs_no_live_time() {
    let plan = contract::compile(
        r#"component App:
  view:
    column visibility="visible" transition="all 600ms"
"#,
    )
    .unwrap();
    let links = crate::emit_android(&plan).unwrap();
    assert!(!links.contains(exact_plan::code_links::VISIBILITY_MOTION));
    assert!(!links.contains(exact_plan::code_links::LIVE_TIME));
    assert_eq!(super::answer(&plan, "--has-reduced-motion"), Some(false));
}

#[test]
fn android_visibility_all_keeps_rotation_when_transform_is_immediate() {
    use exact_core_plan::{presentation::resolve_for, AdmissionHost};
    let plan = contract::compile(r#"component App:
  state open = true
  view:
    column visibility=(open ? "visible" : "hidden") rotate=(open ? "90deg" : "0deg") transition="all 600ms, transform 0s"
"#).unwrap();
    crate::emit_android(&plan).unwrap();
    let policies = resolve_for(
        &plan,
        Some(crate::open_colours::android),
        AdmissionHost::AndroidCanvas,
    );
    assert_eq!(policies[0].1.rotate.duration, 0.6);
}

#[test]
fn android_visibility_all_reserves_the_rotation_clock() {
    let plan = contract::compile(r#"component App:
  state open = true
  view:
    box transform="skewX(10deg)" visibility=(open ? "visible" : "hidden") transition="all 600ms, transform 300ms"
"#).unwrap();
    assert!(crate::android_presenter_refusals(&plan)
        .any(|gap| gap.key == "host.android.transition.transform"));
}

#[test]
fn android_visibility_requires_a_target_on_each_box_sharing_a_transition() {
    use exact_core_plan::{vocab::StyleId, BindingKey};
    let mut plan = contract::compile(
        r#"component App:
  view:
    column:
      box visibility="visible" transition="visibility 600ms"
      box
"#,
    )
    .unwrap();
    // The wire can share the transition without sharing its visibility target.
    let index = plan
        .bindings
        .iter()
        .position(|b| b.is_style(StyleId::Transition))
        .unwrap();
    plan.nodes.to_mut().last_mut().unwrap().bindings = exact_plan::BindingsRange {
        start: index as u32,
        len: 1,
    };
    plan.validate_semantics().unwrap();
    assert!(crate::emit_android(&plan)
        .unwrap_err()
        .contains("visibility"));
}

#[test]
fn visibility_keyframes_select_the_column_without_a_binding() {
    let source = r#"keyframes fadeAway:
  from opacity=1 visibility="visible"
  to opacity=0 visibility="hidden"

component Repro:
  view:
    column:
      text "x" animation="fadeAway 600ms both"
"#;
    let plan = contract::compile(source).unwrap();
    let plain = contract::compile(
        &source
            .replace(" visibility=\"hidden\"", "")
            .replace(" visibility=\"visible\"", ""),
    )
    .unwrap();
    for query in ["--has-visibility", "--has-reduced-motion"] {
        assert_eq!(super::answer(&plan, query), Some(true), "{query}");
        assert_eq!(super::answer(&plain, query), Some(false), "{query}");
    }
    let links = crate::emit_android(&plan).unwrap();
    assert!(links.contains("with_canvas_visibility"));
    assert!(links.contains(exact_plan::code_links::VISIBILITY_KEYFRAMES));
    assert!(links.contains(exact_plan::code_links::VISIBILITY_MOTION));
    assert!(links.contains(exact_plan::code_links::LIVE_TIME));
    assert!(!crate::emit_android(&plain)
        .unwrap()
        .contains(exact_plan::code_links::VISIBILITY_KEYFRAMES));
    for emit in [crate::emit_uikit, crate::emit_appkit] {
        let links = emit(&plan, false, false, true, false).unwrap();
        assert!(links.contains("with_apple_visibility"));
        assert!(links.contains(exact_plan::code_links::VISIBILITY_KEYFRAMES));
        let mut links = emit(&plain, false, false, true, false).unwrap();
        assert!(!links.contains(exact_plan::code_links::VISIBILITY_KEYFRAMES));
        crate::enable_plan_updates(&mut links);
        assert!(links.contains(exact_plan::code_links::VISIBILITY_KEYFRAMES));
    }
    for play in ["both steps(2)", "reverse both", "2 both"] {
        let mixed = contract::compile(&source.replace("both", play)).unwrap();
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            emit(&mixed, false, false, true, false).unwrap();
        }
        assert!(crate::emit_android(&mixed).is_err(), "{play}");
    }
    for bad in ["both paused", "both infinite", "both steps(2, start)"] {
        let refused = contract::compile(&source.replace("both", bad)).unwrap();
        for emit in [crate::emit_uikit, crate::emit_appkit] {
            assert!(emit(&refused, false, false, true, false).is_err());
        }
        assert!(crate::emit_android(&refused).is_err());
    }
    for child in [
        r#"text "Stays" visibility="visible""#,
        r#"input aria-label="Name""#,
    ] {
        let panel = source.replace(r#"text "x""#, "column");
        let nested = format!("{}:\n        {child}\n", panel.trim_end());
        let refused = contract::compile(&nested).unwrap();
        assert!(crate::emit_android(&refused)
            .unwrap_err()
            .contains("visibility"));
    }
}

#[test]
fn android_only_restricts_content_when_a_stop_can_hide_it() {
    for body in [
        r#"column animation="stay 600ms both":
        input aria-label="Name""#,
        r#"text:
        text "x" animation="stay 600ms both""#,
    ] {
        for stop in ["visible", "hidden"] {
            let plan = contract::compile(&format!(
                r#"keyframes stay:
  from visibility="visible"
  50% visibility="{stop}"
  to visibility="visible"
component App:
  view:
    column:
      {body}
"#
            ))
            .unwrap();
            let result = crate::emit_android(&plan);
            if stop == "visible" {
                result.unwrap();
            } else {
                assert!(result.unwrap_err().contains("visibility"));
            }
        }
    }
}

#[test]
fn android_refuses_visibility_keyframes_inside_a_drawing() {
    for part in [
        r#"rect width=30 height=30 animation="hide 600ms both""#,
        r#"g animation="hide 600ms both":
          rect width=30 height=30"#,
    ] {
        let plan = contract::compile(&format!(
            r#"keyframes hide:
  from visibility="visible"
  to visibility="hidden"
component App:
  view:
    column:
      svg width=48 height=48 viewBox="0 0 48 48":
        {part}
"#
        ))
        .unwrap();
        let error = crate::emit_android(&plan).unwrap_err();
        assert!(error.contains("value.style.animation"), "{part}: {error}");
    }
}

#[test]
fn large_text_and_rotation_have_independent_window_readers() {
    for (field, large, turn) in [
        ("accessibilityTextSize: bool", true, false),
        ("orientationAngle: number", false, true),
        ("width: number", false, false),
    ] {
        let source = format!(
            "type Screen = {{ {field} }}\ncomponent App:\n  resource screen = exactViewport() as shape Screen\n  view:\n    text \"Page\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(super::answer(&plan, "--has-large-text"), Some(large));
        assert_eq!(super::answer(&plan, "--has-screen-turn"), Some(turn));
    }
}
