use super::*;
use exact_plan::BindingKind;
use std::fs;

fn compile_ios_plan(source: &str) -> (tempfile::TempDir, exact_plan::Plan) {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    fs::write(&entry, source).unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    let compiled = contract::compile_path_ported_for_target(&entry, "ios").unwrap();
    let plan = match compiled {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(_) => panic!("expected ordinary plan"),
    };
    (dir, plan)
}

#[path = "blur_tests.rs"]
mod blur;

#[test]
fn uikit_optional_gesture_keeps_the_translation_presenter() {
    let (app, plan) = compile_ios_plan(
        r#"component App:
  state spec: string? = none
  view:
    view gesture=spec translate="8px 0px"
"#,
    );
    assert!(crate::selection::uses_box_transforms(&plan));
    assert!(exact_apple_stamp::gesture::needs_gesture_bridge(&plan));
    check_ios_plan(&plan, app.path(), false, true).unwrap();
}

#[path = "rotation_tests.rs"]
mod rotation;

#[test]
fn select_uses_the_native_control_catalogue_during_admission() {
    let (dir, plan) = compile_ios_plan(
        r#"component App:
  state sort = "a"
  action choose(v: string):
    sort = v
  view:
    select value=sort change=choose aria-label="Sort":
      option "A" value="a"
      option "B" value="b"
"#,
    );
    assert!(exact_core_link::plan_uses_select(&plan));
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    check_ios_plan(&plan, dir.path(), false, false).unwrap();

    let (_dir, canvas) = compile_ios_plan(
        r##"component App:
  view:
    main:
      select aria-label="Sort":
        option "A" value="a"
      canvas surface=rectangle(20,"#14954a") width=40 height=32
"##,
    );
    assert!(inspect_scene(&plan, false, false).refusals.is_empty());
    let build = inspect_scene(&canvas, true, false).refusals;
    assert_eq!(build.len(), 1);
    assert!(build[0].message.contains("select"), "{build:?}");
    let drawers = crate::root().join("apple/tool/tests/canvas/resident");
    let refusals = admit_ios_plan(&canvas, &drawers, false).unwrap_err();
    assert_eq!(refusals.len(), 1);
    assert_eq!(
        refusals[0].key.as_deref(),
        Some("host.ios.unpresented-control.select")
    );
    assert_eq!(refusals[0].nodes, [NodesId(1)]);

    let (dir, mixed) = compile_ios_plan(
        r#"component App:
  view:
    main:
      select aria-label="Sort":
        option "A" value="a"
      row role="combobox":
        text "Other"
"#,
    );
    let rejected = admit_ios_plan(&mixed, dir.path(), false).unwrap_err();
    assert_eq!(rejected.len(), 1);
    assert_eq!(
        rejected[0].key.as_deref(),
        Some("host.ios.unpresented-role.combobox")
    );
    assert_eq!(rejected[0].nodes, [NodesId(3)]);
}

#[test]
fn checked_buttons_use_accessibility_without_linking_the_native_switch() {
    let switch = r#"component App:
  state on = false
  action toggle(v: bool):
    on = v
  view:
    main:
      input type="checkbox" switch checked=on change=toggle aria-label="Wi-Fi"
"#;
    let (dir, plan) = compile_ios_plan(switch);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    check_ios_plan(&plan, dir.path(), false, false).unwrap();
    assert!(inspect_scene(&plan, false, false).refusals.is_empty());
    let build = inspect_scene(&plan, true, false).refusals;
    assert!(
        build.len() == 1 && build[0].message.contains("Switch"),
        "{build:?}"
    );

    for source in [
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    button "Include" role="checkbox" aria-checked=on press=flip
"#,
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    button "Include" role=(on ? "checkbox" : "radio") appearance="none" aria-checked=on press=flip
"#,
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    button "Enabled" role="switch" aria-checked=on press=flip
"#,
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    main:
      button role="switch" aria-checked=on press=flip:
        text "Wi-Fi"
"#,
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    main:
      button role="switch" aria-checked=on appearance="none" press=flip:
        text "Wi-Fi"
"#,
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    button "Enabled" role=(on ? "switch" : "button") aria-checked=on press=flip
"#,
    ] {
        let (dir, button) = compile_ios_plan(source);
        admit_ios_plan(&button, dir.path(), false).unwrap();
        check_ios_plan(&button, dir.path(), false, false).unwrap();
        assert!(inspect_scene(&button, true, false).refusals.is_empty());
        assert!(!crate::selection::switch_control(&button, false, false));
        assert!(crate::selection::accessibility(&button));
        assert!(!crate::selection::status_announcements(&button));
    }

    let (dir, mixed) = compile_ios_plan(
        r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    button "Enabled" role=(on ? "switch" : "article") aria-checked=on press=flip
"#,
    );
    let refused = admit_ios_plan(&mixed, dir.path(), false).unwrap_err();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(
        refused[0].key.as_deref(),
        Some("host.ios.unpresented-role.article")
    );
}

#[test]
fn labelled_artwork_uses_accessibility_without_image_assets() {
    for role in ["img", "image", "unknown IMG heading"] {
        let (dir, plan) = compile_ios_plan(&format!(
            "component App:\n  view:\n    column role=\"{role}\" aria-label=\"Chart\":\n      text \"Example\"\n"
        ));
        check_ios_plan(&plan, dir.path(), false, false).unwrap();
        assert!(crate::selection::accessibility(&plan));
        assert!(!crate::selection::native(&plan, "Image"));
    }
}

#[test]
fn paragraph_repairs_distinguish_the_tag_from_a_written_role() {
    let (dir, plan) = compile_ios_plan(
        r#"component App:
  view:
    column:
      p "First"
      text "Second" role="paragraph"
      p "Third"
"#,
    );
    let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    let [implicit, explicit] = errors.as_slice() else {
        panic!("{errors:?}");
    };
    assert_eq!(implicit.nodes, [NodesId(1), NodesId(3)]);
    assert!(implicit.message.contains("`p`"));
    assert!(implicit.guidance.as_deref().unwrap().contains("`text`"));
    assert_eq!(explicit.nodes, [NodesId(2)]);
    assert!(explicit
        .guidance
        .as_deref()
        .unwrap()
        .contains("remove `role=\"paragraph\"`"));
}

#[test]
fn refuses_uikit_unpresented_aria_roles_and_admits_presented_roles() {
    let (dir, alert_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      row(role=\"alert\"):\n        text(\"Failed\")\n",
    );
    admit_ios_plan(&alert_plan, dir.path(), false).unwrap();
    let (dir, article_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      row(role=\"article\"):\n        text(\"Read\")\n",
    );
    let refusals = admit_ios_plan(&article_plan, dir.path(), false).unwrap_err();
    assert!(
        refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-role.article")),
        "expected unpresented-role.article refusal, got: {refusals:?}"
    );

    let (dir_dyn, dyn_plan) = compile_ios_plan(
        "component App:\n  state urgent = false\n  view:\n    main:\n      row(role=(urgent ? \"article\" : \"status\")):\n        text(\"Notice\")\n",
    );
    let dyn_refusals = admit_ios_plan(&dyn_plan, dir_dyn.path(), false).unwrap_err();
    assert!(
        dyn_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-role.article")),
        "dynamic ternary role reaching article must be refused, got: {dyn_refusals:?}"
    );

    let (dir_invalid, invalid_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      row(role=\"doc-noteref\"):\n        text(\"Note\")\n",
    );
    let invalid_refusals = admit_ios_plan(&invalid_plan, dir_invalid.path(), false).unwrap_err();
    assert!(
        invalid_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.invalid-role")),
        "excluded role must be refused, got: {invalid_refusals:?}"
    );

    let (dir_ok, status_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      text(\"Saved\", role=\"status\")\n",
    );
    admit_ios_plan(&status_plan, dir_ok.path(), false).unwrap();
}

#[test]
fn ios_admits_grabber_on_keyed_sheet_routes() {
    let source = r#"routes nav:
  home "/":
    detail "/detail" modal
component App:
  state show = true
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationGrabber=(show ? "visible" : "auto"):
          text "Content"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for invalid in [
        source.replace(" modal", ""),
        source
            .replace(
                " navigationGrabber=",
                ":\n          column navigationGrabber=",
            )
            .replace("          text", "            text"),
    ] {
        let (dir, plan) = compile_ios_plan(&invalid);
        let refused = admit_ios_plan(&plan, dir.path(), false).expect_err(&invalid);
        assert!(
            refused
                .iter()
                .any(|r| r.key.as_deref() == Some("prop.navigationGrabber")),
            "{refused:?}"
        );
    }
}

#[test]
fn ios_names_the_remedy_for_a_stop_outside_the_route_line() {
    let source = r#"routes nav:
  home "/":
    detail "/detail" modal detents="120 medium large"
component App:
  state editing = false
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationDetent=(editing ? "medium large" : "120 medium"):
          text "Content"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for (from, to, key, fix) in [
        (
            r#""120 medium""#,
            r#""90 medium""#,
            "value.prop.navigationDetent-stops",
            "`detents` line",
        ),
        (
            r#" detents="120 medium large""#,
            "",
            "prop.navigationDetent",
            "detents=\"120 medium large\"",
        ),
    ] {
        let (dir, plan) = compile_ios_plan(&source.replace(from, to));
        let refused = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        let refusal = refused.iter().find(|r| r.key.as_deref() == Some(key));
        let guidance = refusal.and_then(|r| r.guidance.as_deref());
        assert!(guidance.is_some_and(|g| g.contains(fix)), "{refused:?}");
    }
}

#[test]
fn ios_accepts_dialog_sheet_options_and_refuses_plain_columns() {
    let source = r#"component App:
  view:
    main:
      button commandfor="sheet" command="show-modal":
        text "Open"
      dialog id="sheet" aria-label="Sheet" navigationDetent="medium large" navigationGrabber="visible":
        text "Contents"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    let (dir, column) = compile_ios_plan(
        r#"component App:
  view:
    main:
      column navigationDetent="medium large" navigationGrabber="visible":
        text "Contents"
"#,
    );
    let refused = admit_ios_plan(&column, dir.path(), false).unwrap_err();
    assert!(
        refused
            .iter()
            .any(|r| r.key.as_deref() == Some("prop.navigationDetent")
                && r.message.contains("prop.navigationGrabber")),
        "{refused:?}"
    );
}

#[test]
fn a_panel_can_request_adaptive_sheet_heights_without_a_route() {
    let panel = r#"component App:
  view:
    column:
      button "Open" popovertarget="detail"
      column id="detail" popover="manual" navigationDetent="medium large" navigationGrabber="visible":
        button "Close" popovertarget="detail" popovertargetaction="hide"
"#;
    let (dir, plan) = compile_ios_plan(panel);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for bad in [
        panel.replace("medium large", "fit-content"),
        panel.replace("medium large", ""),
        panel.replace(r#"popovertarget="detail""#, r#"popovertarget="absent""#),
    ] {
        let (dir, plan) = compile_ios_plan(&bad);
        admit_ios_plan(&plan, dir.path(), false).expect_err(&bad);
    }
}

#[path = "popover_tests.rs"]
mod popover;

#[test]
fn uikit_admits_anchored_panels_and_rejects_unresolved_popover_targets() {
    let (dir, popover_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      button(popovertarget=\"menu\"):\n        text(\"Open\")\n      column(id=\"menu\", popover=\"auto\"):\n        text(\"Item\")\n",
    );
    admit_ios_plan(&popover_plan, dir.path(), false).unwrap();

    let anchored = r#"component App:
  view:
    main:
      button "Open" popovertarget="details" popovertargetaction="show"
      column id="details" popover="manual" position-area="bottom span-right" width=240 height=120:
        text "Details"
        button "Done" popovertarget="details" popovertargetaction="hide"
"#;
    let (dir, plan) = compile_ios_plan(anchored);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert!(!crate::selection::appearance(&plan));
    let custom = anchored.replace("popovertarget=", "appearance=\"none\" popovertarget=");
    let (dir, plan) = compile_ios_plan(&custom);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for role in ["status", "alert"] {
        let panel = anchored.replace("popover=", &format!("role=\"{role}\" popover="));
        let (dir, plan) = compile_ios_plan(&panel);
        admit_ios_plan(&plan, dir.path(), false).unwrap();
    }
    for invalid in [
        anchored.replace(
            "Open\" popovertarget=\"details",
            "Open\" popovertarget=\"missing",
        ),
        anchored.replace(
            "    main:",
            "    main:\n      row id=\"details\":\n        text \"Shadow\"",
        ),
        anchored.replace("action=\"show\"", "action=\"hide\""),
    ] {
        let (dir, plan) = compile_ios_plan(&invalid);
        let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        assert!(errors.iter().any(|r| r.message.contains("position-area")));
        assert!(errors
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")));
    }

    // Popover root with mixed-case "AlertDialog" does not match native.rs exact `== "alertdialog"`.
    let (dir_case, case_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=\"AlertDialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n",
    );
    let case_refusals = admit_ios_plan(&case_plan, dir_case.path(), false).unwrap_err();
    assert!(
        case_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "mixed-case AlertDialog popover must be refused to match Dialogs::entry, got: {case_refusals:?}"
    );

    // `popovertarget` + `popovertargetaction="hide"` without an alertdialog popover target must fail.
    let (dir_orphan, orphan_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      button(popovertarget=\"missing\", popovertargetaction=\"hide\"):\n        text(\"Hide\")\n",
    );
    let orphan_refusals = admit_ios_plan(&orphan_plan, dir_orphan.path(), false).unwrap_err();
    assert!(
        orphan_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "popovertarget hide targeting missing/non-alertdialog must be refused, got: {orphan_refusals:?}"
    );

    // `popovertarget` combined with `commandfor` is refused by native.rs (`popover_close_of` returns None).
    let (dir_both, both_plan) = compile_ios_plan(
        "component App:\n  state closed = false\n  action dismiss:\n    closed = true\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n        button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\", commandfor=\"warn\", command=\"close\"):\n          text(\"Dismiss\")\n",
    );
    let both_refusals = admit_ios_plan(&both_plan, dir_both.path(), false).unwrap_err();
    assert!(
        both_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "popovertarget + commandfor must be refused to match Dialogs::publish, got: {both_refusals:?}"
    );

    // `popovertargetaction="hide"` targeting a declared alertdialog popover without commandfor is admitted.
    let (dir_alert_hide, alert_hide_plan) = compile_ios_plan(
        "component App:\n  state closed = false\n  action dismiss:\n    closed = true\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n        button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n          text(\"OK\")\n",
    );
    admit_ios_plan(&alert_hide_plan, dir_alert_hide.path(), false).unwrap();

    // `command="toggle-popover"` (static or dynamic branch) is refused.
    let (dir_cmd, cmd_plan) = compile_ios_plan(
        "component App:\n  state pop = false\n  view:\n    main:\n      button(commandfor=\"d\", command=(pop ? \"toggle-popover\" : \"show-modal\")):\n        text(\"Toggle\")\n      dialog(id=\"d\", aria-label=\"Details\"):\n        text(\"Body\")\n",
    );
    let cmd_refusals = admit_ios_plan(&cmd_plan, dir_cmd.path(), false).unwrap_err();
    assert!(
        cmd_refusals
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "dynamic command reaching toggle-popover must be refused, got: {cmd_refusals:?}"
    );

    let (dir_dlg, dlg_plan) = compile_ios_plan(
        "component App:\n  view:\n    main:\n      button(commandfor=\"d\", command=\"show-modal\"):\n        text(\"Open\")\n      dialog(id=\"d\", aria-label=\"Details\"):\n        text(\"Body\")\n",
    );
    admit_ios_plan(&dlg_plan, dir_dlg.path(), false).unwrap();

    // Conditional empty/non-matching arms on popover role, action, and target fail closed (`closed_string_words`).
    let (dir_null_role, null_role_plan) = compile_ios_plan(
        "component App:\n  state active = true\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=(active ? \"alertdialog\" : \"\")):\n        text(\"Warn\")\n",
    );
    assert!(
        admit_ios_plan(&null_role_plan, dir_null_role.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "conditional empty role on popover root must be refused"
    );

    let (dir_null_act, null_act_plan) = compile_ios_plan(
        "component App:\n  state active = true\n  action dismiss:\n    active = false\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n        button(press=dismiss, popovertarget=\"warn\", popovertargetaction=(active ? \"hide\" : \"\")):\n          text(\"OK\")\n",
    );
    assert!(
        admit_ios_plan(&null_act_plan, dir_null_act.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "conditional empty popovertargetaction must be refused"
    );

    let (dir_null_tgt, null_tgt_plan) = compile_ios_plan(
        "component App:\n  state active = true\n  action dismiss:\n    active = false\n  view:\n    main:\n      column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n        button(press=dismiss, popovertarget=(active ? \"warn\" : \"\"), popovertargetaction=\"hide\"):\n          text(\"OK\")\n",
    );
    assert!(
        admit_ios_plan(&null_tgt_plan, dir_null_tgt.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "conditional empty popovertarget must be refused"
    );

    // Conditional multi-branch alertdialog ID, shadowed ID, and out-of-scope conditional alertdialog must be refused.
    let (dir_branch_id, branch_id_plan) = compile_ios_plan(
        "component App:\n  state active = false\n  action dismiss:\n    active = true\n  view:\n    main:\n      column(id=(active ? \"warn\" : \"other\"), popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n      button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n        text(\"OK\")\n",
    );
    assert!(
        admit_ios_plan(&branch_id_plan, dir_branch_id.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "multi-branch conditional alertdialog ID must be refused"
    );

    let (dir_shadow, shadow_plan) = compile_ios_plan(
        "component App:\n  state closed = false\n  action dismiss:\n    closed = true\n  view:\n    main:\n      row(id=\"warn\"):\n        text(\"Shadow\")\n      column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n        button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n          text(\"OK\")\n",
    );
    assert!(
        admit_ios_plan(&shadow_plan, dir_shadow.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "shadowed alertdialog ID must be refused"
    );

    let (dir_scope_bad, scope_bad_plan) = compile_ios_plan(
        "component App:\n  state show = false\n  action dismiss:\n    show = false\n  view:\n    main:\n      if show:\n        column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n          text(\"Warn\")\n          button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n            text(\"Inside\")\n      button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n        text(\"Outside\")\n",
    );
    assert!(
        admit_ios_plan(&scope_bad_plan, dir_scope_bad.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "unconditional button targeting conditional alertdialog must be refused"
    );

    let (dir_scope_ok, scope_ok_plan) = compile_ios_plan(
        "component App:\n  state show = false\n  action dismiss:\n    show = false\n  view:\n    main:\n      if show:\n        column(id=\"warn\", popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n          text(\"Warn\")\n          button(press=dismiss, popovertarget=\"warn\", popovertargetaction=\"hide\"):\n            text(\"OK\")\n",
    );
    admit_ios_plan(&scope_ok_plan, dir_scope_ok.path(), false).unwrap();

    // Unproven dynamic role, open command domain, and orphan literal hide target alongside dynamic alertdialog ID.
    let (dir_open_role, open_role_plan) = compile_ios_plan(
        "component App:\n  state raw = \"status\"\n  action edit(v: string):\n    raw = v\n  view:\n    main:\n      input(aria-label=\"Role\", value=raw, input=edit)\n      row(role=raw):\n        text(\"Body\")\n",
    );
    assert!(
        admit_ios_plan(&open_role_plan, dir_open_role.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unproven-role")),
        "open dynamic role domain must be refused"
    );

    let (dir_open_cmd, open_cmd_plan) = compile_ios_plan(
        "component App:\n  state raw = \"show-modal\"\n  action edit(v: string):\n    raw = v\n  view:\n    main:\n      input(aria-label=\"Cmd\", value=raw, input=edit)\n      button(commandfor=\"d\", command=raw):\n        text(\"Open\")\n      dialog(id=\"d\", aria-label=\"Details\"):\n        text(\"Body\")\n",
    );
    assert!(
        admit_ios_plan(&open_cmd_plan, dir_open_cmd.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "open dynamic command domain must be refused"
    );

    let (dir_dyn_orphan, dyn_orphan_plan) = compile_ios_plan(
        "component App:\n  state dyn_id = \"warn\"\n  action edit(v: string):\n    dyn_id = v\n  view:\n    main:\n      input(aria-label=\"Id\", value=dyn_id, input=edit)\n      column(id=dyn_id, popover=\"auto\", role=\"alertdialog\", aria-label=\"Warning\"):\n        text(\"Warn\")\n      button(popovertarget=\"orphan\", popovertargetaction=\"hide\"):\n        text(\"Hide\")\n",
    );
    assert!(
        admit_ios_plan(&dyn_orphan_plan, dir_dyn_orphan.path(), false)
            .unwrap_err()
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "orphan literal popovertarget alongside dynamic alertdialog ID must be refused"
    );
}

#[test]
fn file_picker_selects_only_uikit_and_delivers_a_typed_list() {
    let (dir, plan) = compile_ios_plan(
        r#"component App:
  state n = 0
  action picked(files: Picked[]):
    n = files.length
  view:
    input type="file" accept="image/*" multiple change=picked aria-label="Choose Photos"
"#,
    );
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert!(crate::selection::file_picker(&plan, false, false));
    assert!(!crate::selection::file_picker(&plan, true, false));
    let (_, plain) = compile_ios_plan("component App:\n  view:\n    text \"hello\"\n");
    assert!(!crate::selection::file_picker(&plain, false, false));
}

#[path = "bar_menu_tests.rs"]
mod bar_menu;
#[path = "page_menu_tests.rs"]
mod page_menu;

#[test]
fn context_popover_refusal_locates_the_button_even_without_a_menu() {
    let (dir, plan) = compile_ios_plan(
        r#"component App:
  state aimed = false
  action aim:
    aimed = true
  view:
    button "Hold me" contextmenu=aim contextPopover="menu"
"#,
    );
    for origin in [false, true] {
        let refusals = check_ios_plan(&plan, dir.path(), origin, false).unwrap_err();
        assert!(
            refusals.iter().any(|r| {
                r.key.as_deref() == Some("host.ios.unpresented-popover") && r.nodes == [NodesId(0)]
            }),
            "{refusals:?}"
        );
    }
}

#[test]
fn context_preview_is_a_single_read_only_component() {
    let source = r#"routes nav:
  home "/"
  detail "/words/:word"
component App:
  state aimed = ""
  action aim(word: string):
    aimed = word
  action open(word: string):
    nav = push(nav, path("detail", word))
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          link href="/words/lake" contextmenu=aim("lake") contextPopover="wordMenu":
            text "Lake"
          column id="wordMenu" popover="auto" role="menu":
            button appearance="none" contextPreview=true press=open(aimed):
              WordPreview(word=aimed)
            button press=open(aimed) popovertarget="wordMenu" popovertargetaction="hide":
              text "Open"
component WordPreview:
  props:
    word: string
  view:
    column:
      text `${word} · /leɪk/`
      text "We swam in the lake."
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for invalid in [
        source.replace(
            "          column id=",
            "          button \"More\" popovertarget=\"wordMenu\"\n          column id=",
        ),
        source.replace(
            "button press=open",
            "button appearance=\"none\" contextPreview=true press=open",
        ),
        source
            .replace(
                "text \"We swam in the lake.\"",
                "button \"Play\" press=play",
            )
            .replace(
                "    word: string",
                "    word: string\n  state plays = 0\n  action play:\n    plays = plays + 1",
            ),
    ] {
        let (dir, plan) = compile_ios_plan(&invalid);
        let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        assert!(errors
            .iter()
            .any(|r| r.message.contains("Only routed links")
                && r.message.contains("contextPreview")
                && r.guidance
                    .as_deref()
                    .unwrap_or_default()
                    .contains("ordinary menu rows")));
    }
}

#[test]
fn context_menu_requires_an_action_and_actionable_submenu() {
    let source = r#"routes nav:
  home "/"
component App:
  state aimed = ""
  state saved = ""
  action aim(item: string):
    aimed = item
  action save:
    saved = aimed
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          for item in ["Lake", "City"] key=item:
            link href="/" contextmenu=aim(item) contextPopover=`card-${e.id}` testId=item:
              text item
          column:
            column id=`card-${e.id}` popover="auto" role="menu" testId="root":
              button press=save popovertarget=`card-${e.id}` popovertargetaction="hide":
                image "symbol:heart"
                text "Save"
                text "Personal"
              button popovertarget=`inner-${e.id}` testId="opener":
                text "Collections"
              column id=`inner-${e.id}` popover="auto" role="menu" testId="inner":
                for trip in ["Lake", "City"] key=trip:
                  button role="menuitemcheckbox" aria-checked=(saved == aimed) press=save popovertarget=`inner-${e.id}` popovertargetaction="hide" testId=trip:
                    text trip
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for tag in ["row", "column"] {
        let rows = source.replace(r#"link href="/""#, tag);
        let (dir, plan) = compile_ios_plan(&rows);
        admit_ios_plan(&plan, dir.path(), false).unwrap();
    }
    for (from, to) in [
        (r#"link href="/" contextmenu=aim(item)"#, "row"),
        ("contextPopover=`card-${e.id}`", "contextPopover=\"other\""),
        (
            "contextPopover=`card-${e.id}`",
            "contextPopover=`other-${e.id}`",
        ),
        (
            "button popovertarget=`inner-${e.id}`",
            "button popovertarget=`card-${e.id}`",
        ),
        (
            "press=save popovertarget=`inner-${e.id}`",
            "press=save popovertarget=`other-${e.id}`",
        ),
        ("contextmenu=aim(item) ", ""),
        ("action=\"hide\"", "action=\"show\""),
        ("press=save ", ""),
        ("button popovertarget=", "button press=save popovertarget="),
        (
            "text trip",
            "text trip\n                    text \"Other\"\n                    text \"More\"",
        ),
    ] {
        let (dir, plan) = compile_ios_plan(&source.replace(from, to));
        assert!(
            admit_ios_plan(&plan, dir.path(), false).is_err(),
            "{from} -> {to}"
        );
    }
}

#[test]
fn an_own_spinbutton_needs_the_focus_and_the_arrow_keys() {
    let spinbutton = r#"role="spinbutton""#;
    let choice = r#"role=(on ? "spinbutton" : "group")"#;
    for (role, attributes, admitted) in [
        (spinbutton, "tabindex=0 keydown=adjust", true),
        (choice, "tabindex=0 keydown=adjust", true),
        (spinbutton, "keydown=adjust", false),
        (choice, "tabindex=0", false),
        (spinbutton, "tabindex=0 keydown=adjust press=reset", false),
    ] {
        let (dir, plan) = compile_ios_plan(&format!(
            r#"component App:
  state on = true
  state quantity = 1
  action adjust(key: string):
    quantity = key == "ArrowUp" ? quantity + 1 : quantity - 1
  action reset:
    on = !on
  view:
    column {role} {attributes} aria-label="Boxes" aria-valuenow=quantity:
      text `${{quantity}}`
"#
        ));
        let refused = admit_ios_plan(&plan, dir.path(), false)
            .err()
            .unwrap_or_default();
        assert_eq!(
            refused.is_empty(),
            admitted,
            "{role} {attributes}: {refused:?}"
        );
        for refusal in refused {
            let key = refusal.key.as_deref();
            assert_eq!(key, Some("host.ios.unpresented-role.spinbutton"));
            assert_eq!(refusal.guidance.as_deref(), Some(SPINBUTTON_REPAIR));
        }
    }
}

#[test]
fn ios_presents_collection_items_but_keeps_menu_items_in_menus() {
    for (group, item) in [
        ("tree", "treeitem"),
        ("grid", "gridcell"),
        ("treegrid", "gridcell"),
        ("listbox", "option"),
        ("group", "menuitem"),
    ] {
        let (dir, plan) = compile_ios_plan(&format!(
            r#"component App:
  state picked = false
  action choose:
    picked = true
  view:
    column role="{group}" aria-label="Days":
      row role="{item}" press=choose:
        text "Monday"
"#
        ));
        let result = admit_ios_plan(&plan, dir.path(), false);
        if item == "menuitem" {
            assert!(result
                .unwrap_err()
                .iter()
                .any(|r| r.key.as_deref() == Some("host.ios.unpresented-role.menuitem")));
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn range_requires_the_native_slider_and_its_own_role() {
    let (dir, plan) = compile_ios_plan(
        r#"component App:
  state level = 4
  view:
    input type="range" min=2 max=9 step=2 bind=level aria-label="Level"
"#,
    );
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    check_ios_plan(&plan, dir.path(), false, false).unwrap();
    assert!(inspect_scene(&plan, false, false).refusals.is_empty());

    let (_, canvas) = compile_ios_plan(
        r##"component App:
  view:
    main:
      input type="range" aria-label="Level"
      canvas surface=rectangle(20,"#14954a") width=40 height=32
"##,
    );
    assert!(inspect_scene(&canvas, true, false)
        .refusals
        .iter()
        .any(|r| r.message.contains("range")));
    let drawers = crate::root().join("apple/tool/tests/canvas/resident");
    let refused = admit_ios_plan(&canvas, &drawers, false).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].key.as_deref(),
        Some("host.ios.unpresented-control.range")
    );
    assert_eq!(refused[0].nodes, [NodesId(1)]);

    let (dir, mixed) = compile_ios_plan(
        r#"component App:
  view:
    main:
      input type="range" aria-label="Level"
      row role="slider" aria-label="Other":
        text "Other"
"#,
    );
    let refused = admit_ios_plan(&mixed, dir.path(), false).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].key.as_deref(),
        Some("host.ios.unpresented-role.slider")
    );
    assert_eq!(refused[0].nodes, [NodesId(2)]);
}

#[test]
fn a_stepper_needs_no_slider_and_a_slider_brings_no_stepper() {
    let stepper = r#"input type="range" appearance="-exact-stepper" aria-label="Cards""#;
    let slider = r#"input type="range" aria-label="Level""#;
    for (rows, steps, slides) in [
        ([stepper, "text \"Cards\""], true, false),
        ([slider, "text \"Level\""], false, true),
        ([slider, stepper], true, true),
    ] {
        let [first, second] = rows;
        let (dir, plan) = compile_ios_plan(&format!(
            "component App:\n  view:\n    column:\n      {first}\n      {second}\n"
        ));
        admit_ios_plan(&plan, dir.path(), false).unwrap();
        check_ios_plan(&plan, dir.path(), false, false).unwrap();
        assert_eq!(crate::selection::stepper(&plan, false, false), steps);
        assert_eq!(crate::selection::slider(&plan, false, false), slides);
    }
}

#[test]
fn a_color_input_needs_the_native_well() {
    let (dir, plan) =
        compile_ios_plan("component App:\n  view:\n    input type=\"color\" aria-label=\"Tint\"\n");
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    check_ios_plan(&plan, dir.path(), false, false).unwrap();
    let canvas = inspect_scene(&plan, true, false).refusals;
    let keys: Vec<_> = canvas.iter().filter_map(|r| r.key.as_deref()).collect();
    assert_eq!(keys, ["host.ios.unpresented-control.color"]);
}

#[test]
fn range_with_default_bounds_still_selects_the_form_control_row() {
    let (_, plan) = compile_ios_plan(
        "component App:\n  view:\n    input type=\"range\" value=33 aria-label=\"Level\"\n",
    );
    assert!(exact_core_plan::needs_columns(&plan));
}

#[test]
fn check_ios_refuses_url_opens_the_build_cannot_run() {
    let source = |call: &str| {
        format!(
            "component App:\n  action go:\n    {call}\n  view:\n    column:\n      text \"Status\" id=\"status\"\n      button press=go:\n        text \"Open\"\n"
        )
    };
    let keys = |refusals: Vec<IosAdmissionRefusal>| {
        refusals
            .into_iter()
            .filter_map(|r| r.key)
            .collect::<Vec<_>>()
    };
    let (dir, open) = compile_ios_plan(&source("openURL(\"https://example.com/\")"));
    check_ios_plan(&open, dir.path(), false, false).unwrap();
    let origin = keys(check_ios_plan(&open, dir.path(), true, false).unwrap_err());
    assert!(origin.iter().any(|k| k == "command.openURL"), "{origin:?}");
    let (_, canvas) = compile_ios_plan(&format!(
        "{}      canvas surface=rectangle(20,\"#14954a\") width=40 height=32\n",
        source("openURL(\"https://example.com/\")")
    ));
    let drawers = crate::root().join("apple/tool/tests/canvas/resident");
    let canvas = keys(check_ios_plan(&canvas, &drawers, false, false).unwrap_err());
    assert!(canvas.iter().any(|k| k == "command.openURL"), "{canvas:?}");
    let (dir, reply) = compile_ios_plan(&source("openURL(\"https://example.com/\", \"status\")"));
    check_ios_plan(&reply, dir.path(), false, false).unwrap();
    let reply = keys(check_ios_plan(&reply, dir.path(), true, false).unwrap_err());
    assert!(
        reply.iter().any(|k| k == "command.openURL.reply"),
        "{reply:?}"
    );
}

#[test]
fn svg_path_admission_accepts_bound_data_with_and_without_paint() {
    for paint in ["", " fill=\"gray\""] {
        let source = format!(
            "component App:\n  state pathData = \"M0 0 L100 100\"\n  view:\n    svg width=40 height=40 viewBox=\"0 0 100 100\":\n      path d=pathData{paint}\n"
        );
        let (dir, plan) = compile_ios_plan(&source);
        admit_ios_plan(&plan, dir.path(), false).unwrap();
        let (dir, fixed) = compile_ios_plan(&source.replace("d=pathData", "d=\"M0 0 L100 100\""));
        admit_ios_plan(&fixed, dir.path(), false).unwrap();
    }
}

#[test]
fn linked_fresh_window_entry() {
    let (dir, plan) = compile_ios_plan(
        r#"routes nav:
  home "/"
  gallery "/gallery"
component App:
  view:
    text "Entry"
"#,
    );
    for (raw, allowed) in [
        ("/", true),
        ("/gallery", true),
        ("/missing", false),
        ("//foreign.example/gallery", false),
        ("https://foreign.example/gallery", false),
        ("/\\foreign.example/gallery", false),
    ] {
        let app = serde_json::json!({
            "app":{"id":"org.exact.test","name":"Test"},
            "start_url":raw
        });
        fs::write(dir.path().join("app.json"), app.to_string()).unwrap();
        let result = admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(result.is_ok(), allowed, "{raw}: {result:?}");
        if let Err(errors) = result {
            assert!(errors.iter().any(|e| e.key.as_deref() == Some("start_url")));
        }
    }
}

#[test]
fn a_development_launch_opens_the_start_url_of_an_app_with_routes() {
    let app = tempfile::tempdir().unwrap();
    let routes = "routes nav\n  home \"/\"\n  log \"/log\"\n";
    for (routes, start, url) in [
        (routes, "/log", "/log"),
        (routes, "/", "exact3:///"),
        ("", "/log", "exact3:///"),
    ] {
        let source = format!("{routes}component App\n  view\n    text \"Trips\"\n");
        let plan = contract::compile(&source).unwrap();
        fs::write(app.path().join("hello.plan"), plan.encode()).unwrap();
        let manifest =
            serde_json::json!({"app":{"id":"org.example.log","name":"Log"}, "start_url":start});
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        assert_eq!(
            crate::interactive::first_url(app.path(), app.path()).unwrap(),
            url
        );
    }
}

#[test]
fn uikit_admits_popover_panels_alongside_disjoint_dynamic_template_ids_and_refuses_collisions() {
    // Disjoint template ids (tab panels, per-visit dialogs) cannot shadow constant popover or source ids
    let disjoint = r#"component App:
  state tab = "status"
  state visit = 1
  state prefix = "session-"
  state on = true
  action edit(v: string):
    tab = v
    prefix = v
  action openFromAnchor:
    showPopover("sync-details", source="anchor-status")
  action dismiss:
    on = false
  view:
    main:
      input aria-label="Tab" value=tab input=edit
      column role="tabpanel" id=`panel-${tab}`:
        button id=`trigger-${visit}` "Info" popovertarget="sync-details"
        button id="anchor-status" "Show" press=openFromAnchor
      dialog id=`confirm-${tab}-${visit}` role="alertdialog" aria-label="Confirm":
        text "Proceed?"
        button commandfor=`confirm-${tab}-${visit}` command="close":
          text "OK"
      dialog id=`${prefix}maps-chooser` role="alertdialog" aria-label="Maps":
        text "Choose"
        button commandfor=`${prefix}maps-chooser` command="close":
          text "OK"
      column id=`a-${tab}-b`:
        text "Suffix"
      column id="sync-details" popover="auto":
        text "Sync details"
      column id="a-foo-c" popover="auto":
        text "Suffix-disjoint"
      button "Open C" popovertarget="a-foo-c"
      column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
        text "Warn"
        button press=dismiss popovertarget="warn" popovertargetaction="hide":
          text "Dismiss"
"#;
    let (dir, plan) = compile_ios_plan(disjoint);
    admit_ios_plan(&plan, dir.path(), false).unwrap();

    // Mutually exclusive if/else alertdialog popovers sharing a constant id are admitted alongside disjoint open ids
    let mutex_alerts = r#"component App:
  state tab = "status"
  state alt = false
  action edit(v: string):
    tab = v
  action dismiss:
    alt = !alt
  view:
    main:
      input aria-label="Tab" value=tab input=edit
      row id=`row-${tab}`:
        text "Row"
      if alt:
        column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
          text "Alt"
          button press=dismiss popovertarget="warn" popovertargetaction="hide":
            text "OK"
      else:
        column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
          text "Main"
          button press=dismiss popovertarget="warn" popovertargetaction="hide":
            text "OK"
"#;
    let (dir_m, plan_m) = compile_ios_plan(mutex_alerts);
    admit_ios_plan(&plan_m, dir_m.path(), false).unwrap();

    // Colliding with panel, named source, alert hide, suffix literal, duplicate sibling alerts, or open id must refuse
    let dup_alerts = r#"component App:
  state tab = "status"
  action edit(v: string):
    tab = v
  action dismiss:
    tab = "done"
  view:
    main:
      input aria-label="Tab" value=tab input=edit
      row id=`row-${tab}`:
        text "Row"
      column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
        text "First"
        button press=dismiss popovertarget="warn" popovertargetaction="hide":
          text "OK"
      column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
        text "Second"
        button press=dismiss popovertarget="warn" popovertargetaction="hide":
          text "OK"
"#;
    let renamed_alerts = dup_alerts
        .replacen("id=\"warn\"", "id=\"warn-a\"", 1)
        .replacen("popovertarget=\"warn\"", "popovertarget=\"warn-a\"", 1);
    let (dir_r, plan_r) = compile_ios_plan(&renamed_alerts);
    admit_ios_plan(&plan_r, dir_r.path(), false).unwrap();

    for colliding in [
        disjoint.replace("sync-details", "panel-status"),
        disjoint.replace("sync-details", "confirm-lock-1"),
        disjoint.replace("sync-details", "session-maps-chooser"),
        disjoint.replace("a-foo-c", "a-foo-b"),
        disjoint.replace("anchor-status", "panel-anchor"),
        disjoint
            .replace("id=\"warn\"", "id=\"panel-warn\"")
            .replace("popovertarget=\"warn\"", "popovertarget=\"panel-warn\""),
        disjoint.replace(
            "      column id=\"sync-details\"",
            "      row id=tab:\n        text \"Open\"\n      column id=\"sync-details\"",
        ),
        dup_alerts.to_owned(),
    ] {
        let (dir, plan) = compile_ios_plan(&colliding);
        let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
            "colliding, duplicate, or open dynamic id must be refused: {errors:?}"
        );
    }

    // Repeated component slot and duplicated slot outlet must refuse ambiguous alert targets
    let slot_in_loop = r#"component App:
  state tab = "status"
  action edit(v: string):
    tab = v
  action dismiss:
    tab = "done"
  view:
    main:
      input aria-label="Tab" value=tab input=edit
      row id=`row-${tab}`:
        text "Row"
      for i in [1, 2] key=i:
        Wrapper():
          column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
            text "Warn"
            button press=dismiss popovertarget="warn" popovertargetaction="hide":
              text "OK"
        Wrapper():
          text "Other"

component Wrapper:
  slot
  view:
    column:
      children
"#;
    let (dir_loop, plan_loop) = compile_ios_plan(slot_in_loop);
    fn framed_slot_use(plan: &exact_plan::Plan) -> Option<&exact_plan::ComponentUsesRow> {
        plan.nodes.iter().enumerate().find_map(|(i, n)| {
            let id = exact_plan::NodesId(i as u32);
            let is_warn =
                exact_apple_stamp::popovers::last_prop(plan, &n, exact_schema::PropId::Id)
                    .and_then(|b| exact_apple_stamp::popovers::single_constant_word(plan, &b))
                    .as_deref()
                    == Some("warn");
            if !is_warn {
                return None;
            }
            let (_, arms) = exact_apple_stamp::popovers::node_scope(plan, id)?;
            arms.into_iter().find_map(|arm| {
                plan.component_use_frames
                    .iter()
                    .find(|f| f.slot_arm == Some(arm))
                    .map(|f| plan.component_use(f.use_id))
            })
        })
    }
    let loop_use = framed_slot_use(&plan_loop).expect("expected alert in framed shared slot");
    assert!(
        loop_use.arm.is_some_and(
            |a| plan_loop.region(plan_loop.arm(a).region).kind == exact_plan::RegionKind::Each
        ),
        "expected Each region directly above looped Wrapper call"
    );
    let loop_errs = admit_ios_plan(&plan_loop, dir_loop.path(), false).unwrap_err();
    assert!(
        loop_errs
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "alert inside looped component slot must be refused: {loop_errs:?}"
    );
    let slot_single = r#"component App:
  state tab = "status"
  action edit(v: string):
    tab = v
  action dismiss:
    tab = "done"
  view:
    main:
      input aria-label="Tab" value=tab input=edit
      row id=`row-${tab}`:
        text "Row"
      Wrapper():
        column id="warn" popover="auto" role="alertdialog" aria-label="Warning":
          text "Warn"
          button press=dismiss popovertarget="warn" popovertargetaction="hide":
            text "OK"
      Wrapper():
        text "Other"

component Wrapper:
  slot
  view:
    column:
      children
"#;
    let (dir_single, plan_single) = compile_ios_plan(slot_single);
    assert!(
        framed_slot_use(&plan_single).is_some(),
        "expected framed shared slot outside loop"
    );
    admit_ios_plan(&plan_single, dir_single.path(), false).unwrap();
    let slot_dup_outlet =
        slot_single.replace("      children\n", "      children\n      children\n");
    let (dir_dup_out, plan_dup_out) = compile_ios_plan(&slot_dup_outlet);
    let dup_use = framed_slot_use(&plan_dup_out).expect("expected framed shared slot for dup");
    assert_eq!(
        plan_dup_out
            .component_slots
            .iter()
            .filter(|s| s.def == dup_use.def)
            .count(),
        2
    );
    let dup_out_errs = admit_ios_plan(&plan_dup_out, dir_dup_out.path(), false).unwrap_err();
    assert!(
        dup_out_errs
            .iter()
            .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
        "alert inside duplicated slot outlet must be refused: {dup_out_errs:?}"
    );
}

#[test]
fn popover_commands_use_the_panel_opener_rules() {
    let source = r#"component App
  view
    column
      button "Show" commandfor="m" command="show-popover"
      button "Toggle" commandfor="m" command="toggle-popover"
      column id="m" popover="auto"
        button "Done" commandfor="m" command="hide-popover"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for bad in [
        source
            .replace("show-popover", "hide-popover")
            .replace("toggle-popover", "hide-popover"),
        source.replace("commandfor=\"m\"", "commandfor=\"missing\""),
    ] {
        let (dir, plan) = compile_ios_plan(&bad);
        assert!(admit_ios_plan(&plan, dir.path(), false).is_err());
    }
}

#[test]
fn a_style_that_uikit_lacks_is_named_with_its_place_and_what_works() {
    let source = "component App:\n  view:\n    button \"Save the whole list\" overflow-wrap=\"break-word\" corner-shape=\"bevel\"\n";
    let (dir, plan) = compile_ios_plan(source);
    let refused = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    for (style, fix) in [
        ("overflow-wrap", "In a button, that is a `text` inside it."),
        ("corner-shape", "remove `corner-shape` from this node"),
    ] {
        let message = format!("UIKit cannot present `{style}` here");
        let refusal = refused.iter().find(|r| r.message == message);
        let refusal = refusal.unwrap_or_else(|| panic!("{style}: {refused:?}"));
        assert!(refusal.binding.is_some(), "{refusal:?}");
        assert!(refusal.guidance.as_deref().unwrap().ends_with(fix));
    }
    let works = "component App:\n  view:\n    button:\n      text \"Save the whole list\" overflow-wrap=\"break-word\"\n";
    let (dir, plan) = compile_ios_plan(works);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
}

#[path = "atom_tests.rs"]
mod atom_tests;
#[path = "decoration_tests.rs"]
mod decoration_tests;
#[path = "picker_tests.rs"]
mod picker_tests;
#[path = "role_tests.rs"]
mod role_tests;

#[test]
fn a_fitted_page_needs_a_height_its_children_can_set() {
    for (stop, height, accepted) in [
        ("large", r#"height="100%""#, true),
        ("fit-content", "inset=0", true),
        ("fit-content", r#"height="100%""#, false),
        ("fit-content large", r#"min-height="100%""#, false),
        ("fit-content", r#"min-height="100vh""#, false),
        ("fit-content", r#"min-height="100dvh""#, false),
        ("fit-content", r#"min-height="50vh""#, true),
        ("fit-content", "min-height=120", true),
        ("fit-content", r#"class=Tall height="auto""#, true),
        ("fit-content", "class=Tall", false),
    ] {
        let source = format!(
            r#"style Tall:
  height="100%"
component App:
  view:
    main:
      column navigationKey="details" navigationPresentation="modal" navigationDetent="{stop}" position="absolute" {height}:
        text "Details"
"#
        );
        let (dir, plan) = compile_ios_plan(&source);
        let result = admit_ios_plan(&plan, dir.path(), false);
        if accepted {
            result.unwrap();
        } else {
            let refused = result.unwrap_err();
            assert!(
                refused
                    .iter()
                    .any(|r| r.key.as_deref() == Some("navigationDetent.page-height")),
                "{refused:?}"
            );
        }
    }
}

#[test]
fn canvas_refuses_local_traits_by_name() {
    let drawers = crate::root().join("apple/tool/tests/canvas/resident");
    let check = |fields: &str, text: &str, expected: &[&str]| {
        let plan = contract::compile(&format!(
            r#"type Box = {{ {fields} }}
component App:
  resource card = exactGeometry("card") as shape Box
  view:
    column id="card":
      canvas surface=rectangle(20,"red") width=40 height=32
      text ({text})
"#
        ))
        .unwrap();
        let errors = admit_ios_plan(&plan, &drawers, false).unwrap_err();
        for &field in expected {
            assert!(
                errors.iter().any(|e| e.message.contains(field)),
                "{errors:?}"
            );
            for resident in [false, true] {
                assert!(canvas_hosts(&plan, resident).any(|message| message.contains(field)));
            }
        }
    };
    for field in [
        "horizontalSizeClass",
        "verticalSizeClass",
        "tabBarPlacement",
    ] {
        check(
            &format!("{field}: string?, tabAccessoryEnvironment: string?"),
            &format!(r#"card.{field} ?? "unknown""#),
            &[field, "tabAccessoryEnvironment"],
        );
    }
    check(
        "isTabBarShowingSections: bool?",
        r#"(card.isTabBarShowingSections ?? false) ? "groups" : "flat""#,
        &["isTabBarShowingSections"],
    );
}

#[test]
fn keyboard_context_needs_an_app_owned_text_editor() {
    for (view, refused) in [
        (r#"input type="checkbox""#, true),
        (r#"input type="date""#, true),
        (
            r#"dialog id="prompt" role="alertdialog" aria-label="Prompt":
      button "Cancel" commandfor="prompt" command="close"
      button "Save" press=save commandfor="prompt" command="close"
      input"#,
            true,
        ),
        ("header:\n      input type=\"search\"", true),
        (
            r#"row role="toolbar" toolbarPlacement="bottom":
      input type="search""#,
            true,
        ),
        (r#"input type="search""#, false),
        ("textarea", false),
    ] {
        let (_, plan) = compile_ios_plan(&format!(
            "routes nav:\n  home \"/\"\ncomponent App:\n  state saved = false\n  action save:\n    saved = true\n  view:\n    {view} aria-label=\"Word\" -exact-keyboard-context=\"word\"\n"
        ));
        let rows = inspect_scene(&plan, false, false).refusals;
        assert_eq!(
            rows.iter()
                .any(|r| r.message.contains("-exact-keyboard-context")),
            refused,
            "{view}"
        );
    }
}

#[test]
fn ios_explains_visibility_keyframe_conflicts() {
    let (dir, plan) = compile_ios_plan(
        r#"keyframes fadeAway:
  from visibility="visible"
  to visibility="hidden"
component App:
  view:
    column:
      text "x" transition="opacity 1s" animation="fadeAway 600ms both"
"#,
    );
    let refused = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    assert!(
        refused
            .iter()
            .any(|r| r.key.as_deref() == Some("value.style.animation")
                && r.guidance.as_deref().is_some_and(|g| g.contains("Remove")
                    && g.contains("visibility")
                    && g.contains("easing"))),
        "{refused:?}"
    );
}

#[test]
fn popover_toggle_guidance_names_the_supported_panel_roles() {
    let hint = format_refusal_guidance("handlers.toggle-target").1.unwrap();
    for role in ["dialog", "alertdialog", "group", "alert", "status", "menu"] {
        assert!(hint.contains(&format!("`{role}`")), "{hint}");
    }
    // UIKit refuses to present this role in any panel.
    assert!(!hint.contains("generic"), "{hint}");
}
