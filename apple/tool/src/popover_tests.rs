use super::*;

#[test]
fn popover_range_needs_a_plain_editor() {
    let source = r#"component App:
  action invoke:
    showPopover("reading", source="sentence", selectionStart=2, selectionEnd=4)
  view:
    column:
      textarea id="sentence" aria-label="Sentence" value="😀漢字"
      button "Invoke" press=invoke
      column id="reading" popover="auto":
        text "Reading"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for bad in [r#"input type="password""#, r#"textarea markup="markdown""#] {
        let (dir, plan) = compile_ios_plan(&source.replace("textarea", bad));
        let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|r| r
                .guidance
                .as_deref()
                .is_some_and(|s| s.contains("selectionStart"))),
            "{errors:?}"
        );
    }
}

#[test]
fn a_button_opener_cannot_mask_an_invalid_popover_command() {
    for command in [
        r#"showPopover("details", source="absent")"#,
        r#"showPopover("details", source=(on ? "absent" : "anchor"))"#,
        r#"showPopover(on ? "missing" : "details")"#,
        r#"hidePopover("missing")"#,
    ] {
        let source = format!(
            r#"component App:
  state on = true
  action invoke:
    {command}
  view:
    main:
      button "Open" popovertarget="details"
      button "Invoke" id="anchor" press=invoke
      column id="details" popover="manual":
        text "Details"
"#
        );
        let (dir, plan) = compile_ios_plan(&source);
        let errors = admit_ios_plan(&plan, dir.path(), false).expect_err(command);
        assert!(
            errors
                .iter()
                .any(|r| r.key.as_deref() == Some("host.ios.unpresented-popover")),
            "{command}: {errors:?}"
        );
    }
}

#[test]
fn interestfor_keeps_only_panels_with_an_explicit_opener() {
    let source = r#"component App:
  action open:
    showPopover("action")
  view:
    column:
      link "Help" href="/help" interestfor="help" aria-describedby="help"
      text "Read more" id="help" role="tooltip" popover="manual"
      button "Save" interestfor="save" popovertarget="save" aria-describedby="save"
      box id="save" role="tooltip" popover="hint":
        text "Save the draft"
      button "Show" interestfor="action" press=open
      column id="action" role="tooltip" popover="manual":
        text "Details"
      button "Share" interestfor="share" commandfor="share" command="show-popover"
      box id="share" role="tooltip" popover="manual":
        text "Share this page"
      Toolbar()

component Toolbar:
  view:
    row:
      button "Save" interestfor="save" aria-describedby="save"
      text "Save a copy" id="save" role="tooltip" popover="manual"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    let count = |key| {
        plan.nodes
            .iter()
            .filter(|node| last_prop(&plan, node, key).is_some())
            .count()
    };
    assert_eq!(count(PropId::Popover), 3);
    assert_eq!(count(PropId::AccessibilityHint), 3);
    assert_eq!(count(PropId::Interestfor), 0);
}

#[test]
fn interestfor_keeps_an_action_target_separate_from_another_components_hint() {
    let source = r#"component App:
  action open:
    showPopover("tip")
  view:
    column:
      button "Show" interestfor="tip" press=open
      text "Show the draft" id="tip" popover="hint"
      Help()
component Help:
  view:
    row:
      button "Save" interestfor="tip" aria-describedby="tip"
      text "Save a copy" id="tip" popover="hint"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert_eq!(
        plan.nodes
            .iter()
            .filter(|n| last_prop(&plan, n, PropId::Popover).is_some())
            .count(),
        1
    );
}

#[test]
fn interestfor_retains_only_the_copy_named_by_the_opener() {
    let source = r#"component App:
  view:
    column:
      Tool(open="tip")
      Tool(open="other")
      text "Other" id="other" popover="auto"
component Tool(open: string):
  view:
    row:
      button "Save" interestfor="tip" aria-describedby="tip"
      button "Show" popovertarget=open
      text "Save a draft" id="tip" role="tooltip" popover="hint"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert_eq!(
        plan.nodes
            .iter()
            .filter(|n| last_prop(&plan, n, PropId::Popover).is_some())
            .count(),
        2
    );
}

#[test]
fn a_panel_with_overflow_scrolls_and_a_native_menu_stays_a_menu() {
    let source = |panel: &str| {
        format!(
            r#"component App:
  state on = false
  action turn:
    on = !on
  view:
    main:
      button "Open" popovertarget="details"
      {panel} id="details" popover="auto" max-height=300:
        button "Turn" press=turn popovertarget="details" popovertargetaction="hide"
"#
        )
    };
    for (panel, kind) in [
        (
            r#"column overflow="auto" role="group""#,
            NodeType::ScrollView,
        ),
        (r#"column overflow="auto" role="menu""#, NodeType::View),
        (
            r#"column overflow="auto" position-area="bottom span-left""#,
            NodeType::ScrollView,
        ),
        (
            r#"column overflow="auto" navigationDetent="medium large" navigationGrabber="visible""#,
            NodeType::ScrollView,
        ),
        (r#"scroll position-area="top""#, NodeType::ScrollView),
        (r#"list role="group" position-area="top""#, NodeType::List),
        (r#"scroll navigationDetent="medium""#, NodeType::ScrollView),
        (
            r#"list role="group" navigationDetent="medium""#,
            NodeType::List,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.contract");
        let (mut plan, map) = contract::compile_path_source_mapped(&path, &source(panel)).unwrap();
        select_scroll_views(&mut plan, &map);
        admit_ios_plan(&plan, dir.path(), false).unwrap_or_else(|e| panic!("{panel}: {e:?}"));
        let popover = plan
            .nodes
            .iter()
            .find(|n| last_prop(&plan, n, PropId::Popover).is_some());
        assert_eq!(popover.unwrap().node_type, kind as u8, "{panel}");
    }
}

#[test]
fn android_popover_guidance_points_to_the_whole_source() {
    for key in [
        "command.showPopover.sourceRect",
        "command.togglePopover.sourceRect",
        "command.showPopover.selectionStart",
    ] {
        let hint = format_refusal_guidance(key).1.unwrap();
        assert!(hint.contains("Android") && hint.contains("omit"), "{hint}");
    }
}

#[test]
fn a_native_menu_does_not_stop_its_openers_column_from_scrolling() {
    let source = r#"component App:
  state on = false
  action turn:
    on = !on
  view:
    main:
      column height=60 overflow-y="auto":
        button "Open" popovertarget="details"
        view height=120
      column id="details" popover="auto" role="menu" max-height=300:
        button "Turn" press=turn popovertarget="details" popovertargetaction="hide"
"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    select_scroll_views(&mut plan, &map);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    let opener = plan
        .nodes
        .iter()
        .find(|n| last_prop(&plan, n, PropId::Popovertarget).is_some())
        .unwrap();
    let column = plan.node(opener.parent.unwrap());
    assert_eq!(column.node_type, NodeType::ScrollView as u8);
    let menu = plan
        .nodes
        .iter()
        .find(|n| last_prop(&plan, n, PropId::Popover).is_some())
        .unwrap();
    assert_eq!(menu.node_type, NodeType::View as u8);
}

/// UIKit tells only the delegate of a page button when its menu closes.
#[test]
fn a_menu_reports_its_toggle_only_from_page_buttons() {
    let page = r#"      button "Sort" popovertarget="sort"
      MENU
"#;
    let held = r#"      button "Sort" press=pick contextPopover="sort"
      MENU
"#;
    let bar = r#"      header:
        h1 "Books"
        button "Sort" popovertarget="sort"
      MENU
"#;
    let row = r#"      box contextmenu=pick contextPopover="sort":
        text "Book"
      MENU
"#;
    let submenu = r#"      button "More" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button "Sort" popovertarget="sort"
      MENU
"#;
    let menu = r#"column id="sort" popover="auto" role="menu" toggle=changed:
        button "Name" press=pick popovertarget="sort" popovertargetaction="hide""#;
    for (name, view, reports) in [
        ("page", page, true),
        ("held", held, true),
        ("bar", bar, false),
        ("row", row, false),
        ("submenu", submenu, false),
    ] {
        let view = view.replace("MENU", menu);
        let source = |menu: &str| {
            format!(
                r#"routes nav:
  home "/" Home
  notfound Home

component App:
  view:
    main width="100%" height="100%":
      outlet

component Home:
  state open = false
  action pick:
    open = false
  action changed(e: ToggleEvent):
    open = e.newState == "open"
  view:
    column width="100%" height="100%":
{menu}"#
            )
        };
        let keys = |source: &str| {
            let plan = contract::compile(source).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let admission = popovers::inspect(&plan, inactive_site);
            assert!(
                admission.refused.is_empty(),
                "{name}: {:?}",
                admission.refused
            );
            admission.silent_menus.len()
        };
        assert_eq!(keys(&source(&view)), usize::from(!reports), "{name}");
        assert_eq!(keys(&source(&view.replace(" toggle=changed", ""))), 0);
    }
}
