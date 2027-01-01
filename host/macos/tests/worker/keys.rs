use super::*;

#[test]
fn keyboard_navigation_is_opt_in_for_a_page_with_one_listener() {
    let plan = contract::compile(
        r#"component App:
  state rows = range(20)
  action hear(k: string):
    preventDefault()
  view:
    column keydown=hear:
      list virtualized=true height=100 estimated-item-height=20:
        for i in rows key=`row${i}`:
          text `Row ${i}`
"#,
    )
    .unwrap();
    for (settings, enabled) in [(r#"{}"#, false), (r#"{"keyboardNavigation":true}"#, true)] {
        let json = format!(r#"{{"host":{{"macos":{settings}}}}}"#);
        let config = MacosAppConfig::parse_json(&json, "Keys").unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(selected.worker_engine && !selected.editor_keys);
        assert_eq!(selected.keyboard_navigation, enabled);
        assert_eq!(selected.ordered_keys, enabled);
    }
    let bad = r#"{"host":{"macos":{"keyboardNavigation":"true"}}}"#;
    assert!(MacosAppConfig::parse_json(bad, "Keys").is_err());
}

#[test]
fn stopping_a_key_is_local_to_apple_keyboard_dispatch() {
    let config = MacosAppConfig::defaults_for("Keys");
    for (event, allowed) in [
        ("keydown", true),
        ("keyup", true),
        ("keycapture", true),
        ("press", false),
    ] {
        let arg = if allowed { "(k: string)" } else { "" };
        let plan = contract::compile(&format!(
            "component App:\n  action stop{arg}:\n    stopPropagation()\n  view:\n    button \"Run\" {event}=stop\n"
        )).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let result =
            exact_core_link::emit_appkit(&plan, false, false, true, selected.scene_admission);
        assert_eq!(result.is_ok(), allowed, "{event}: {:?}", result.err());
        assert_eq!(
            exact_core_link::admit_ios(&plan, false).is_ok(),
            allowed,
            "{event}"
        );
        assert!(!selected.host_commands);
    }
}

#[test]
fn mac_capture_links_for_a_panel_without_field_keydown() {
    let config = MacosAppConfig::defaults_for("Palette");
    for (tag, editor) in [
        (r#"input aria-label="Search""#, true),
        (r#"textarea aria-label="Notes""#, true),
        (r#"text "Palette""#, false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state log = \"\"\n  action capture(k: string):\n    log = k\n  view:\n    column keycapture=capture:\n      {tag}\n"
        )).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(
            selected.key_capture
                && selected.field_keys
                && selected.captured.is_some_and(|c| c.shown)
        );
        assert_eq!(selected.editor_keys, editor, "{tag}");
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("SceneFlag.keyCapture"), editor);
    }
}

#[test]
fn key_releases_link_only_for_a_keyup_action() {
    let config = MacosAppConfig::defaults_for("Peek");
    for (listener, expected) in [("keydown", false), ("keyup", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state log = \"\"\n  action hear(k: string):\n    log = k\n  view:\n    column {listener}=hear:\n      text log\n"
        )).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(selected.field_keys && selected.captured.is_some_and(|c| c.shown));
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("final class MacHeldKeys"), expected);
        assert_eq!(swift.contains(".rightMouseDown, .keyUp"), expected);
        assert!(
            swift.contains(", .flagsChanged]"),
            "{listener} hears a modifier key"
        );
        exact_core_link::emit_appkit(&plan, false, false, true, selected.scene_admission).unwrap();
    }
}

#[test]
fn focus_observers_receive_captured_input_without_keyboard_handlers() {
    let config = MacosAppConfig::defaults_for("Form");
    for listener in ["focusin", "focusout"] {
        let plan = contract::compile(&format!(
            r#"component App
  state log = ""
  action visit(e: FocusEvent)
    log = e.target
  view
    column {listener}=visit
      input id="recipient" aria-label="Recipient"
"#
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(selected.field_keys && selected.captured.is_some_and(|c| c.shown));
        assert!(!selected.editor_keys && !selected.key_capture);
        let (_, swift) = emit_links(&selected);
        assert!(!swift.contains(".flagsChanged"), "{listener} hears no key");
        exact_core_link::emit_appkit(&plan, false, false, true, selected.scene_admission).unwrap();
    }
}

#[test]
fn editor_accessibility_commits_only_without_a_shared_editor() {
    let field = include_str!("../../swift/Field.swift");
    assert!(field.contains("!macSameUTF8(text, field.draftText)"));
    assert!(field.contains("if !editing, let host = field.host"));
}

#[test]
fn editor_keys_link_only_for_fields_with_key_handlers() {
    let config = MacosAppConfig::defaults_for("Keys");
    for tag in ["input", "textarea"] {
        for (handler, expected) in [("", false), ("keydown=onKey", true)] {
            let plan = contract::compile(&format!(
                "component App:\n  state log = \"\"\n  action onKey(k: string):\n    log = k\n  view:\n    column keydown=onKey:\n      {tag} aria-label=\"Title\" {handler}\n"
            )).unwrap();
            let selected = select_for_plan(&plan, &config, true);
            let (_, swift) = emit_links(&selected);
            assert!(selected.field_keys);
            assert!(!selected.key_capture && !swift.contains("SceneFlag.keyCapture"));
            assert_eq!(selected.editor_keys, expected, "{tag} {handler}");
            assert_eq!(
                swift.contains("host.editorData.delivered = event"),
                expected
            );
        }
    }
}

#[test]
fn caret_paint_links_only_for_mac_fields_with_a_scope() {
    let config = MacosAppConfig::defaults_for("Caret");
    for (node, expected) in [
        (r#"input aria-label="Query""#, false),
        (r#"input aria-label="Query" color-scheme="dark""#, false),
        (
            r#"input aria-label="Query" caret-color="AccentColor""#,
            true,
        ),
        (
            r#"input type="password" aria-label="PIN" caret-color="transparent""#,
            true,
        ),
        (
            r##"column caret-color="#187c35":
      textarea aria-label="Draft""##,
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {node}\n")).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, swift) = emit_links(&selected);
        assert_eq!(
            swift.contains("editor.insertionPointColor"),
            expected,
            "{node}"
        );
        let emitted = exact_core_link::emit_appkit(
            &plan,
            false,
            false,
            selected.native_hints,
            selected.scene_admission,
        )
        .unwrap_or_else(|error| panic!("{node}: {error}"));
        assert_eq!(
            emitted.contains("PaintOp::caret_color("),
            expected,
            "{node}"
        );
        if expected {
            assert!(selected.scene_admission);
        }
    }
}

#[test]
fn idle_editor_preparation_requires_keyboard_focus_and_a_shared_editor() {
    let config = MacosAppConfig::defaults_for("Keys");
    let focus = r#"focus("query")"#;
    let select = r#"selectText("query")"#;
    let replace = r#"setRangeText("query", "lake")"#;
    for (tag, extra, command, shortcut, expect) in [
        ("input", "", focus, true, true),
        ("input", "", select, true, true),
        ("textarea", "", select, false, false),
        ("input", "", focus, false, false),
        ("textarea", "", focus, true, false),
        ("input", r#"type="password""#, focus, true, false),
        ("input", "", "blur()", true, false),
        ("textarea", "", replace, true, false),
    ] {
        let attr = if shortcut {
            r#"aria-keyshortcuts="Meta+K""#
        } else {
            ""
        };
        let source = format!(
            r#"component App:
  state query = ""
  action show:
    {command}
  view:
    column:
      button press=show {attr}:
        text "Find"
      {tag} id="query" bind=query aria-label="Find" {extra}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, swift) = emit_links(&selected);
        assert!(selected.host_commands && !selected.window_commands);
        for (symbol, linked) in [
            ("class MacEditorWait", expect),
            ("fieldEditor(true, for: nil)", expect),
            ("editor.selectAll(nil)", command == select),
            ("struct TextReplacement {", command == replace),
        ] {
            assert_eq!(swift.contains(symbol), linked, "{symbol} in {source}");
        }
    }
}

#[test]
fn only_possible_key_groups_link_navigation() {
    let config = MacosAppConfig::defaults_for("Groups");
    let passive = contract::compile(
        "component App:\n  view:\n    column role=\"listbox\":\n      text \"Tea\" role=\"option\"\n",
    ).unwrap();
    let flags = select_for_plan(&passive, &config, true).archive_plan;
    assert!(!flags.choice_keys && !flags.mac_key_groups);
    for (attr, linked) in [
        ("", false),
        (r#"role="group""#, false),
        (r#"role=(first ? "group" : "list")"#, false),
        (r#"role="listbox""#, true),
        (r#"role="listbox" aria-disabled=true"#, true),
        (r#"role="tree""#, true),
        (r#"role="toolbar""#, true),
        (r#"role="grid""#, true),
        (r#"role=(first ? "group" : "grid")"#, true),
        (r#"role=(first ? "toolbar" : "group")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state first = true\n  view:\n    column {attr}:\n      button \"Go\"\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (header, swift) = emit_links(&selected);
        let choices = attr.contains("listbox") || attr.contains("tree");
        assert_eq!(header.contains("exact_apple_choice_key"), choices, "{attr}");
        assert_eq!(
            selected
                .archive_plan
                .product_rustflags()
                .contains(&"exact_access_disabled"),
            attr.contains("aria-disabled"),
            "{attr}"
        );
        assert_eq!(header.contains("ExactFocusCell"), linked, "{attr}");
        assert_eq!(
            header.contains("exact_apple_recovery_order"),
            linked,
            "{attr}"
        );
        assert_eq!(selected.archive_plan.mac_key_groups, linked, "{attr}");
        assert_eq!(
            swift.contains(include_str!("../../swift/GroupKeys.swift").trim()),
            linked,
            "{attr}"
        );
        assert_eq!(swift.contains("struct Held {}"), !linked, "{attr}");
    }
}
