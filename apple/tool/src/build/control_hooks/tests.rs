use super::*;

#[path = "paste_tests.rs"]
mod paste;

fn emit(growing_textarea: bool, markdown: bool) -> String {
    let mut hooks = String::new();
    SwiftHooks {
        field: true,
        textarea: true,
        growing_textarea,
        markdown,
        ..SwiftHooks::default()
    }
    .emit(&mut hooks);
    hooks
}

#[test]
fn only_a_textarea_with_a_dismissal_mode_selects_the_adapter() {
    for (attr, selected) in [("", false), ("keyboardDismissMode=mode", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state mode = "interactive"
  view:
    scroll height=240 keyboardDismissMode=mode:
      textarea aria-label="Note" {attr}
"#
        ))
        .unwrap();
        assert_eq!(crate::selection::textarea_dismissal(&plan), selected);
    }
}

#[test]
fn only_a_scroller_that_can_drag_the_keyboard_selects_its_follower() {
    for (attr, selected) in [
        ("", false),
        (r#"keyboardDismissMode="none""#, false),
        (r#"keyboardDismissMode="on-drag""#, false),
        (r#"keyboardDismissMode="on-drag-with-accessory""#, false),
        (r#"keyboardDismissMode="interactive""#, true),
        (r#"keyboardDismissMode="interactive-with-accessory""#, true),
        ("keyboardDismissMode=mode", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state mode = "on-drag"
  view:
    column:
      list {attr}:
        text "Row"
      input aria-label="Message"
"#
        ))
        .unwrap();
        assert_eq!(crate::selection::keyboard_drag(&plan), selected, "{attr}");
    }
}

#[test]
fn the_text_area_class_matches_the_selected_host() {
    for enabled in [false, true] {
        let hooks = emit(enabled, false);
        assert_eq!(hooks.contains("GrowingTextArea.self"), enabled);
    }
}

#[test]
fn markdown_menu_links_only_for_source_editors() {
    for (props, expected) in [
        ("", false),
        (r#" markup="none" bind=body"#, false),
        (r#" markup="markdown" bind=body readonly=true"#, true),
        (r#" markup="markdown" value=body"#, true),
        (r#" markup="markdown" value="Preview" readonly=true"#, true),
        (
            " markup=\"markdown\" readonly=true\n      textarea bind=body aria-label=\"Plain\"",
            true,
        ),
        (r#" markup="markdown" bind=body disabled=true"#, true),
        (r#" markup="markdown" bind=body inert=true"#, true),
        (r#" markup="markdown" bind=body"#, true),
        (r#" markup="markdown""#, true),
        (r#" markup="markdown" value="Draft""#, true),
        (r#" markup="markdown" readonly=false"#, true),
        (r#" markup="markdown" readonly=styled bind=body"#, true),
        (r#" markup=(styled ? "markdown" : "none") bind=body"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  state styled = true\n  state body = \"\"\n  view\n    column\n      textarea aria-label=\"Body\"{props}\n"
        ))
        .unwrap();
        let textarea = crate::selection::textarea(&plan);
        let selected = markdown_source(&plan, textarea, false);
        assert!(markdown_source(&plan, textarea, true));
        assert!(!markdown_source(&plan, false, true));
        let (mut sources, mut header) = (Vec::new(), String::new());
        link_markdown(selected, false, false, &mut sources, &mut header);
        for (growing, base) in [(false, "SceneTextArea"), (true, "GrowingTextArea")] {
            let hooks = emit(growing, selected);
            assert_eq!(hooks.contains("MarkdownTextArea.self"), expected);
            let alias =
                format!("typealias MarkdownTextAreaBase = {base}\n@MainActor func installEditor");
            assert_eq!(hooks.contains(&alias), expected);
        }
        for file in [
            "MarkdownMenu.swift",
            "MarkdownEdit.swift",
            "MarkdownStyle.swift",
        ] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(file)),
                expected,
                "{props}"
            );
        }
        assert_eq!(header.contains("exact_mac_markdown("), expected);
        assert!(!sources.iter().any(|p| p.ends_with("BlockMove.swift")));
    }
}

#[test]
fn block_moves_link_only_for_an_action_that_names_one() {
    let source = |command: &str, handles: &str| {
        let plan = contract::compile(&format!(
            "component App\n  state body = \"moveBlock\"\n  action apply\n    {command}\n  view\n    column\n      textarea id=\"note\" markup=\"markdown\" bind=body aria-label=\"Body\"{handles}\n      button \"Apply\" press=apply\n"
        ))
        .unwrap();
        let (mut sources, mut header) = (Vec::new(), String::new());
        let moves = crate::selection::block_moves(&plan);
        link_markdown(true, false, moves, &mut sources, &mut header);
        sources
    };
    for (command, expected) in [
        (r#"format("note", "bold")"#, false),
        (r#"setRangeText("note", "moveBlockUp")"#, false),
        (r#"format("note", "moveBlockUp")"#, true),
        (r#"format("note", "moveBlockDown")"#, true),
    ] {
        let sources = source(command, "");
        let handled = source(command, " -exact-block-handles=true");
        assert_eq!(source(command, " -exact-block-handles=false"), sources);
        for file in [
            "apple/selection/BlockMove.swift",
            "apple/swift/BlockMoves.swift",
        ] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(file)),
                expected,
                "{command}"
            );
            assert!(handled.iter().any(|p| p.ends_with(file)), "{command}");
        }
        // The scene has this member only for a plan that sets `maxlength`.
        for path in handled {
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(!text.contains("max_length_plus_one"), "{path:?}");
        }
    }
}

#[test]
fn only_a_focus_listener_links_the_accessibility_observer() {
    for listens in [false, true] {
        let binding = if listens {
            "accessibilityfocuschange=hold"
        } else {
            ""
        };
        let plan = contract::compile(&format!(
            r#"component App:
  state active = false
  action hold(within: bool):
    active = within
  view:
    column {binding}:
      text (active ? "Reading" : "Ready")
"#
        ))
        .unwrap();
        crate::admit::admit_ios_plan(&plan, &crate::root(), false).unwrap();
        assert_eq!(crate::selection::native_hints(&plan), listens);
        let hooks = SwiftHooks {
            accessibility: crate::selection::accessibility(&plan),
            ..Default::default()
        };
        let out = tempfile::tempdir().unwrap();
        let mut sources = Vec::new();
        hooks
            .attach_accessibility(out.path(), &plan, (false, false), &mut sources)
            .unwrap();
        crate::build::captured_inputs::add_event_sources(&mut sources, &plan, false, false, false);
        for name in ["AccessFocus.swift", "NativeInput.swift"] {
            assert_eq!(sources.iter().any(|p| p.ends_with(name)), listens, "{name}");
        }
        let inputs = crate::build::CapturedInputs::for_plan(&plan, false, false, false, false);
        assert_eq!(inputs.is_some_and(|i| i.shown), listens);
    }
}

#[test]
fn a_control_description_links_just_the_hint_reader() {
    let reader = |element: &str, reloadable| {
        let plan = contract::compile(&format!("component App:\n  view:\n    {element}\n")).unwrap();
        assert!(!crate::selection::native_hints(&plan));
        if element.starts_with("button") || element.starts_with("column") {
            assert!(!crate::selection::accessibility(&plan));
        } else {
            assert!(crate::selection::switch_control(&plan, false, false));
        }
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&plan, false, false, false, false, reloadable);
        let mut source = String::new();
        hooks.emit(&mut source);
        let names = source.contains("applyAccessAdvice(");
        let options = [
            "-exact-input-labels",
            "-exact-accessibility-value",
            "-exact-accessibility-activation-point",
            "-exact-accessibility-drag-points",
            "-exact-accessibility-drop-points",
        ];
        let used = options.iter().any(|option| element.contains(option));
        assert_eq!(names, reloadable || used);
        names || source.contains(".accessibilityHint =")
    };
    let toggle = r#"input type="checkbox" switch aria-label="Daily reminder""#;
    assert!(reader(
        &format!(r#"{toggle} aria-description="Uses the default time""#),
        false
    ));
    assert!(!reader(toggle, false));
    assert!(reader(
        r#"button "Favorites" aria-description="Shows only favorites""#,
        false
    ));
    assert!(reader(r#"button "Favorites""#, true));
    assert!(!reader(r#"button "Favorites""#, false));
    assert!(reader(
        r#"button "Favorites" -exact-accessibility-value="Three""#,
        false
    ));
    assert!(reader(
        r#"button "Favorites" -exact-input-labels=["Starred"]"#,
        false
    ));
    assert!(reader(
        r#"button "Favorites" -exact-accessibility-activation-point="80% 50%""#,
        false
    ));
    for kind in ["drag", "drop"] {
        let points = format!(r#"-exact-accessibility-{kind}-points="center: Clip""#);
        assert!(reader(&format!(r#"button "Favorites" {points}"#), false));
        assert!(reader(
            &format!(r#"column role="button" aria-label="Clip" {points}"#),
            false
        ));
    }
    assert!(!reader(r#"button "Favorites" title="Favorites""#, false));
}

#[test]
fn hint_hooks_require_both_descriptions_and_the_corresponding_host() {
    for mask in 0..16 {
        let hooks = super::super::SwiftHooks {
            native_tab_bar: mask & 1 != 0,
            accessibility: mask & 2 != 0,
            row_recycle: mask & 4 != 0,
            button_hints: mask & 8 != 0,
            ..Default::default()
        };
        let mut source = String::new();
        hooks.emit(&mut source);
        for (name, selected) in [
            ("func withTabHints(", hooks.native_tab_bar),
            ("accessObjects[node.node]?.1", hooks.accessibility),
            ("view.accessibilityHint = nil", hooks.row_recycle),
        ] {
            assert_eq!(
                source.contains(name),
                selected && hooks.button_hints,
                "{name} at {mask}"
            );
        }
    }
}

#[test]
fn a_label_alone_selects_the_native_form_table() {
    for field in ["input", "textarea"] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    label:\n      text \"Name\"\n      {field}\n"
        ))
        .unwrap();
        assert!(crate::selection::control_label(&plan));
        assert!(crate::selection::native_hints(&plan), "{field}");
    }
}

#[test]
fn grouped_labels_respect_checkbox_roles_and_accept_time_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    let compile = |setting: &str| {
        let source = format!("component App:\n  view:\n    list listStyle=\"grouped\":\n      section:\n        {setting}\n");
        std::fs::write(&entry, source).unwrap();
        contract::compile_path_ported_for_target(&entry, "ios")
    };
    for (setting, switch) in [
        ("label:\n          text \"Chapter\"\n          input type=\"checkbox\" role=\"checkbox\"", false),
        ("label:\n          text \"Reminder\"\n          input type=\"checkbox\"", true),
        ("row:\n          label:\n            text \"Reminder\"\n            input type=\"checkbox\"", true),
    ] {
        let contract::PortCompiled::Ordinary(plan, _) = compile(setting).unwrap() else {
            unreachable!()
        };
        assert_eq!(exact_core_plan::needs_checkbox(&plan), !switch, "{setting}");
        assert_eq!(crate::selection::switch_control(&plan, false, false), switch, "{setting}");
        assert!(crate::selection::control_label(&plan), "{setting}");
    }
    compile("label:\n          text \"Time\"\n          input type=\"time\"").unwrap();
}

#[test]
fn only_page_shortcuts_and_reloadable_hosts_link_the_placement_reader() {
    for (placement, page) in [("", false), (r#"-exact-menu="shortcut only""#, true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state n = 0
  action act:
    n = 1
  view:
    button "Act" {placement} aria-keyshortcuts="Meta+S" press=act
"#
        ))
        .unwrap();
        assert_eq!(crate::selection::native_hints(&plan), page);
        for reloadable in [false, true] {
            let mut hooks = SwiftHooks::default();
            hooks.configure_window_hosts(&plan, false, false, false, false, reloadable);
            let mut source = String::new();
            hooks.emit(&mut source);
            assert_eq!(source.contains("func isShortcutOnly("), page || reloadable);
            assert_eq!(hooks.menu_commands, reloadable);
            if page && !reloadable {
                assert!(source.contains("Bool { scene.isShortcutOnly(id) }"));
            }
        }
    }
}

#[test]
fn a_selection_action_selects_no_other_menu() {
    for (menu, action, command) in [
        ("none", false, false),
        ("status", false, false),
        ("selection", true, false),
        ("selection only", true, false),
        ("shortcut only", false, false),
        ("app", false, true),
    ] {
        let source = format!(
            "component App\n  state n = 0\n  action act\n    n = 1\n  view\n    column\n      input id=\"word\" aria-label=\"Word\"\n      button \"Act\" aria-controls=\"word\" -exact-menu=\"{menu}\" aria-keyshortcuts=\"Meta+z\" press=act\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(crate::selection::selection_actions(&plan), action, "{menu}");
        assert_eq!(crate::selection::menu_commands(&plan), command, "{menu}");
        if menu == "selection only" {
            // A condition computes the placement, and links nothing more.
            let condition = "display=(n == 0 ? \"flex\" : \"none\") press=";
            let computed = contract::compile(&source.replace("press=", condition)).unwrap();
            assert!(crate::selection::selection_actions(&computed));
            assert!(!crate::selection::menu_commands(&computed));
            assert!(!crate::selection::icon_rows(&computed));
        }
    }
}

#[test]
fn writing_suggestions_link_only_where_a_field_sets_them() {
    for (attribute, linked) in [
        ("spellcheck=false", false),
        ("writingsuggestions=false", true),
        ("-exact-writing-tools=false", true),
    ] {
        let source =
            format!("component App:\n  view:\n    textarea aria-label=\"Answer\" {attribute}\n");
        let plan = contract::compile(&source).unwrap();
        let writing_suggestions = crate::selection::writing_suggestions(&plan);
        assert_eq!(writing_suggestions, linked, "{attribute}");
        assert!(crate::selection::native_hints(&plan), "{attribute}");
        let mut links = String::new();
        let hooks = SwiftHooks {
            field: true,
            native_hints: true,
            writing_suggestions,
            ..Default::default()
        };
        hooks.emit(&mut links);
        let call = "applyWritingSuggestions(";
        assert_eq!(links.contains(call), linked, "{attribute}");
    }
}

#[test]
fn smart_typing_links_only_for_quotes_dashes_and_spaces() {
    for (attribute, linked) in [
        ("", false),
        ("-exact-text-replacement=false", false),
        ("-exact-smart-quotes=curly", true),
        ("-exact-smart-dashes=false", true),
        ("-exact-smart-insert-delete=false", true),
    ] {
        let source = format!(
            r#"component App:
  state curly = false
  view:
    textarea aria-label="Draft" {attribute}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let smart_typing = crate::selection::smart_typing(&plan);
        assert_eq!(smart_typing, linked, "{attribute}");
        let mut links = String::new();
        let hooks = SwiftHooks {
            field: true,
            native_hints: true,
            smart_typing,
            ..Default::default()
        };
        hooks.emit(&mut links);
        assert_eq!(links.contains("applySmartTyping("), linked, "{attribute}");
    }
}

#[test]
fn popover_toggle_links_for_listeners_and_resident_hosts() {
    let emits = |hooks: SwiftHooks| {
        let mut swift = String::new();
        hooks.emit_host_hooks(&mut swift);
        swift.contains("func reportPopover(")
    };
    for listener in ["", "toggle=changed"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state opened = false
  action changed(e: ToggleEvent):
    opened = e.newState == "open"
  view:
    column:
      button "Show" popovertarget="panel"
      column id="panel" popover="auto" {listener}:
        text "Panel"
"#
        ))
        .unwrap();
        let mut hooks = SwiftHooks {
            alerts: true,
            ..SwiftHooks::default()
        };
        hooks.configure_window_hosts(&plan, false, false, false, false, false);
        assert_eq!(emits(hooks), !listener.is_empty());
        let host = crate::build::native_session::Host::default();
        let host = host.alerts().scene_content().accessibility();
        let host = host.appearance().native_hints().heading().button();
        let embedded = host.emit(&plan).unwrap();
        assert_eq!(
            embedded.swift.contains("func reportPopover("),
            !listener.is_empty()
        );
    }
    for resident in [false, true] {
        assert_eq!(
            emits(SwiftHooks::without_a_plan(false, false, resident)),
            resident
        );
    }
}
