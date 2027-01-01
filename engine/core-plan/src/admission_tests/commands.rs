use super::*;

#[test]
fn commands_and_shortcuts_are_found_in_small_and_large_pools() {
    // A pool with more strings than bytes of code is not searched for a command.
    for large in [false, true] {
        let plan = |command: &str, keys: &str| {
            let mut plan = contract::compile(&format!(
                r#"component App:
  state keys = "Mod+H"
  action go:
    {command}
  view:
    column:
      text "openURL"
      button aria-keyshortcuts={keys} press=go:
        text "GamepadA"
"#
            ))
            .unwrap();
            while large && plan.strings.len() <= plan.code_len() {
                plan.strings.push("Label");
            }
            assert_eq!(plan.strings.len() > plan.code_len(), large);
            plan
        };
        let open = plan(r#"openURL("https://example.com")"#, "keys");
        let text = plan(r#"keys = "Mod+J""#, r#""Mod+H""#);
        assert!(calls_command(&open, "openURL") && open_url_required(&open));
        assert!(!calls_command(&text, "openURL"), "a label is no command");
        // A computed shortcut can hold any string of the plan.
        assert!(names_shortcut(&open, |keys| keys == "GamepadA"));
        assert!(!names_shortcut(&open, |keys| keys == "GamepadB"));
        assert!(!names_shortcut(&text, |keys| keys == "GamepadA"));
        assert!(names_shortcut(&text, |keys| keys.ends_with(['H', 'h'])));
    }
}

#[test]
fn restart_session_requires_a_terminal_local_route_and_a_window_owner() {
    let source = r#"routes nav:
  home "/"
  login "/login"
component App:
  action leave:
    restartSession(path("login"))
  view:
    button "Leave" press=leave
"#;
    for (before, after) in [
        ("path(\"login\")", "\"https://example.com\""),
        ("path(\"login\")", "\"/login\""),
        ("path(\"login\"))", "path(\"login\"))\n    blur()"),
    ] {
        let error = contract::compile(&source.replace(before, after))
            .err()
            .unwrap();
        assert_eq!(error.id, "type-restart-session", "{error:?}");
    }
    assert!(contract::compile(&source.replace("path(\"login\")", "path(\"missing\")")).is_err());
    let plan = contract::compile(source).unwrap();
    for host in [
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
        AdmissionHost::Portable,
        AdmissionHost::AndroidCanvas,
    ] {
        let mut links = DYNAMIC;
        let accepts = |links: Links| {
            !links
                .admit_on(host, &plan, |_, _| {})
                .unwrap()
                .missing
                .contains_key("command.restartSession")
        };
        links.property_mask |= HOST_COMMANDS;
        assert!(!accepts(links));
        links.native = Some(&const { native_tables::NativeTables::DYNAMIC.with_session_restart() });
        assert_eq!(
            accepts(links),
            matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        );
        links.property_mask &= !HOST_COMMANDS;
        assert!(!accepts(links));
    }
}

#[test]
fn a_caret_side_requires_an_apple_editor() {
    use AdmissionHost::*;
    let plan = contract::compile(
        r#"component App:
  action go:
    setSelectionRange("note", 1, 1, affinity="upstream")
  view:
    column:
      button "Go" press=go
      textarea id="note" value="word" aria-label="Note"
"#,
    )
    .unwrap();
    for host in [UIKit, AppKit, Gtk, AndroidCanvas] {
        let missing = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap().missing;
        assert_eq!(
            missing.contains_key("command.setSelectionRange.affinity"),
            matches!(host, Gtk | AndroidCanvas),
            "{missing:?}"
        );
    }
}

#[test]
fn android_popover_actions_take_an_element_but_no_rectangle_or_text_range() {
    let source = r#"component App:
  action open:
    CALL
  view:
    column:
      input id="source" aria-label="Draft"
      button "Open" press=open
      column id="panel" popover="manual":
        text "Note"
"#;
    for (call, refusal) in [
        (r#"showPopover("panel", source="source")"#, None),
        (r#"togglePopover("panel", source="source")"#, None),
        (r#"togglePopover("panel")"#, None),
        (r#"hidePopover("panel")"#, None),
        (
            r#"showPopover("panel", source="source", sourceRect=DOMRect(x=0, y=0, width=8, height=8))"#,
            Some("command.showPopover.sourceRect"),
        ),
        (
            r#"togglePopover("panel", source="source", sourceRect=DOMRect(x=0, y=0, width=8, height=8))"#,
            Some("command.togglePopover.sourceRect"),
        ),
        (
            r#"showPopover("panel", source="source", selectionStart=0, selectionEnd=1)"#,
            Some("command.showPopover.selectionStart"),
        ),
    ] {
        let plan = contract::compile(&source.replace("CALL", call)).unwrap();
        let missing = DYNAMIC
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap()
            .missing;
        assert_eq!(
            missing.keys().map(String::as_str).collect::<Vec<_>>(),
            refusal.into_iter().collect::<Vec<_>>()
        );
    }
}
