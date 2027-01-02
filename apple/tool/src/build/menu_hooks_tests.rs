use super::*;

#[test]
fn tier2_hooks_keep_standalone_glyph_text_interactive_and_control_labels_non_interactive() {
    let mut plain = String::new();
    swift_hooks::SwiftHooks::default().emit(&mut plain);
    assert!(
        plain.contains("func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }")
    );
    assert!(plain.contains("func hasMenuInteraction(_ view: UIView) -> Bool { false }"));
    assert!(
        !plain.contains("UIContextMenuInteraction") && !plain.contains("UIEditMenuInteraction")
    );

    let mut selected = String::new();
    swift_hooks::SwiftHooks {
        tier2_text: true,
        selected_labels: true,
        ..Default::default()
    }
    .emit(&mut selected);
    assert!(selected.contains("if showsSelection(view) { return false }"));

    let mut tier2 = String::new();
    swift_hooks::SwiftHooks {
        tier2_text: true,
        ..Default::default()
    }
    .emit(&mut tier2);
    assert!(tier2.contains("if view is UILabel { return true }"));
    assert!(tier2.contains("guard view is GlyphTextView else { return false }"));
    assert!(tier2.contains("if ancestor is UIControl { return true }"));
    assert!(tier2.contains("if ancestor === self { return false }"));
    assert!(
        !tier2.contains("UIContextMenuInteraction") && !tier2.contains("UIEditMenuInteraction")
    );
}

#[test]
fn menu_interaction_predicate_only_scans_when_a_provider_is_selected() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    for tier2 in [false, true] {
        let mut plain = String::new();
        let mut sources = Vec::new();
        let mut hooks = swift_hooks::SwiftHooks {
            tier2_text: tier2,
            ..Default::default()
        };
        let mut no_menus = String::new();
        hooks.select_menus(&mut no_menus, &mut sources, true, false, false);
        assert!(sources.is_empty() && !no_menus.contains("settleBarSelection"));
        assert!(no_menus.contains("func bindButtonMenu"));
        hooks.select_menus(&mut plain, &mut sources, false, true, false);
        assert!(!plain.contains("BarPop"));
        assert!(!plain.contains("SceneKind.image"));
        assert_eq!(
            sources,
            [crate::root().join("apple/swift/ButtonMenu.swift")]
        );
        let mut routed = String::new();
        sources.clear();
        (hooks.images, hooks.button) = (true, true);
        hooks.select_menus(&mut routed, &mut sources, true, true, false);
        (hooks.images, hooks.button) = (false, false);
        let stands_in = |swift: &str| swift.contains("class SceneButton");
        assert!(stands_in(&plain) && !stands_in(&routed));
        assert!(routed.contains("host.styledButtonSymbol"));
        assert!(!plain.contains("host.styledButtonSymbol"));
        assert!(routed.contains("BarPop.settle(host, accepted)"));
        for file in ["BarMenu.swift", "BarSelection.swift", "ButtonMenu.swift"] {
            assert!(sources.iter().any(|s| s.ends_with(file)), "{file}");
        }
        hooks.emit(&mut plain);
        assert!(plain.contains("func hasMenuInteraction(_ view: UIView) -> Bool { false }"));
        assert!(
            !plain.contains("UIContextMenuInteraction") && !plain.contains("UIEditMenuInteraction")
        );
        assert!(!plain.contains("view.interactions.contains"));

        let cases: &[(&str, fn(&mut swift_hooks::SwiftHooks, &exact_plan::Plan))] = &[
            ("native_views", |h, _| h.native_views = true),
            ("app_modules", |h, _| h.app_modules = true),
            ("worlds", |h, _| h.worlds = true),
            ("resident", |h, _| h.resident = true),
            ("dynamic_core", |h, p| {
                h.configure_window_hosts(p, false, false, false, false, true);
            }),
            ("context_menus", |h, _| {
                let mut reg = String::new();
                let mut srcs = Vec::new();
                h.select_menus(&mut reg, &mut srcs, false, true, true);
            }),
        ];
        for (name, enable) in cases {
            let mut out = String::new();
            let mut hooks = swift_hooks::SwiftHooks {
                tier2_text: tier2,
                ..Default::default()
            };
            enable(&mut hooks, &plan);
            hooks.emit(&mut out);
            assert!(
                out.contains("@MainActor func hasMenuInteraction(_ view: UIView) -> Bool { view.interactions.contains { $0 is UIContextMenuInteraction || $0 is UIEditMenuInteraction } }"),
                "{name} (tier2={tier2}):\n{out}"
            );
            let expected = if tier2 {
                "if view is UILabel { return !hasMenuInteraction(view) }"
            } else {
                "func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel && !hasMenuInteraction(view) }"
            };
            assert!(out.contains(expected), "{name} (tier2={tier2}):\n{out}");
        }
    }
}

#[test]
fn only_a_picture_in_a_menu_links_the_thumbnail_reader() {
    for (image, linked) in [
        (r#""symbol:star""#, false),
        (r#""assets/mark.png""#, true),
        (r#"(picked ? "symbol:star" : "assets/other.png")"#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    column:
      button "Info" popovertarget="panel"
      column id="panel" popover="auto":
        image "assets/banner.png" alt=""
      button "Open" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button press=pick popovertarget="more" popovertargetaction="hide":
          image {image} alt=""
          text "Choose"
"#
        ))
        .unwrap();
        let mut config = CoreArchivePlan::default();
        config.uikit.bar_menus = true;
        let mut hooks = swift_hooks::SwiftHooks {
            alerts: true,
            images: true,
            ..Default::default()
        };
        let mut out = String::new();
        hooks.select_plan_chrome(&mut out, &mut Vec::new(), &plan, &mut config, false, false);
        assert_eq!(out.contains("class MenuPictures"), linked, "{image}");
    }
}

#[test]
fn link_menus_use_drag_parameters_only_with_an_offer() {
    for menu_interactions in [false, true] {
        for drag_links in [false, true] {
            let mut links = String::new();
            swift_hooks::SwiftHooks {
                hrefs: true,
                menu_interactions,
                drag_links,
                ..Default::default()
            }
            .emit(&mut links);
            assert_eq!(
                links.matches("func linkLiftParameters(").count(),
                usize::from(menu_interactions || drag_links)
            );
            assert_eq!(links.contains("UIDragPreviewParameters"), drag_links);
        }
    }
}

#[test]
fn filled_button_without_effects_omits_visual_style_and_disabled_styled_selects_it() {
    let plain = contract::compile(
        "component App:\n  view:\n    button buttonStyle=\"filled\":\n      text \"Save\"\n",
    )
    .unwrap();
    let styled_disabled = contract::compile(
        "component App:\n  view:\n    button buttonStyle=\"filled\" disabled=true opacity=1:\n      text \"Save\"\n",
    )
    .unwrap();
    assert!(!crate::selection::visual_effects(&plain));
    assert!(crate::selection::visual_effects(&styled_disabled));
}

#[test]
fn a_pressable_box_that_can_be_disabled_selects_its_fade() {
    for (button, fades) in [
        (r##"background-color="#06f" disabled=true"##, true),
        (r##"background-color="#06f""##, false),
        ("disabled=true", false),
    ] {
        let source =
            format!("component App:\n  view:\n    button {button}:\n      text \"Save\"\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(swift_hooks::fades_disabled(&plan), fades, "{button}");
    }
}

#[test]
fn invoker_code_is_selected_independently_of_dialogs() {
    for (button, target, selected) in [
        ("", "dialog", false),
        (r#"commandfor="m""#, "dialog", true),
        (r#"popovertarget="m""#, r#"column popover="auto""#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column:
      button "Go" {button}
      {target} id="m":
        text "Contents"
"#
        ))
        .unwrap();
        let mut archive = CoreArchivePlan {
            target: "aarch64-apple-ios".into(),
            catalogue: "rust-native".into(),
            piece: "session".into(),
            ..Default::default()
        };
        archive
            .emit_links(&plan, false, Some(true), &mut Default::default())
            .unwrap();
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|s| s.contains("exact_invokers")),
            selected,
            "{button}"
        );
    }
}

#[test]
fn a_header_default_needs_no_button_face() {
    let editor = include_str!("../../tests/navigation_forms/back_guards.contract");
    for enabled in [false, true] {
        let plain = editor.replace(r#" -exact-return-presses="default""#, "");
        let plan = contract::compile(if enabled { editor } else { &plain }).unwrap();
        let mut hooks = swift_hooks::SwiftHooks {
            button: true,
            ..Default::default()
        };
        hooks.select_chrome_extras(true, &plan, false, &mut Vec::new());
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("item.style = .prominent"), enabled);
        assert!(!links.contains("ButtonFaceOverride.borderedProminent"));
    }
}

/// Contract accepts the role in a stack that the app walks itself, so a release links its button.
#[test]
fn a_header_button_with_a_role_is_linked_for_any_routes() {
    let editor = r#"routes nav:
  home "/"
component App:
  action finish:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            text "Editor" role="heading"
            button press=finish aria-label="Done" -exact-button-role="confirm"
"#;
    for (source, linked) in [
        (editor.to_owned(), true),
        (
            editor.replace(r#" -exact-button-role="confirm""#, " width=44 height=44"),
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        assert!(crate::selection::navigation_chrome(&plan) == linked && plan.router.is_some());
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.select_chrome_extras(true, &plan, false, &mut Vec::new());
        assert_eq!(hooks.header_default, linked);
    }
}

#[test]
fn a_paragraph_that_owns_its_selection_takes_touches() {
    for (source, owns) in [
        ("text user-select=\"text\":\n      text \"Run\"", true),
        ("text \"Run\" user-select=\"text\"", false),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {source}\n")).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        let sources = &mut Vec::new();
        swift_hooks::window_hooks::attach_effect_hosts(&mut hooks, &plan, false, false, sources);
        let mut out = String::new();
        hooks.emit(&mut out);
        let label = if owns {
            " && !showsSelection(view)"
        } else {
            ""
        };
        let expected = format!(
            "func isNonInteractiveTextView(_ view: UIView) -> Bool {{ view is UILabel{label} }}"
        );
        assert!(out.contains(&expected), "{source}");
    }
}

#[test]
fn a_symbol_in_a_paragraph_selects_its_room() {
    let hints = |parent: &str| {
        let source = format!(
            "component App:\n  view:\n    {parent}:\n      text \"Uses \"\n      image \"symbol:star\" width=12 height=10 aria-hidden=true\n"
        );
        crate::selection::native_hints(&contract::compile(&source).unwrap())
    };
    assert!(hints("text") && !hints("row"));
}

#[test]
fn bar_setters_follow_each_request() {
    let source = include_str!("../../tests/duo_panes/axis/app.contract");
    let plain = source
        .replace(r#" -exact-bar-axis="horizontal-only""#, "")
        .replace(
            r#" -exact-bar-axis=(reset ? "automatic" : "vertical-preferred")"#,
            "",
        );
    let with = |attr: &str| plain.replacen("press=play", &format!("press=play {attr}"), 1);
    let group = plain.replace(
        r#"button "12 of 40" press=play"#,
        r#"row role="group" aria-label="Text size":
              button "Smaller" press=play
              button "Reset" press=play"#,
    );
    for (source, axis, priority, placement) in [
        (group.clone(), false, false, false),
        (
            group.replace("row role", "column role"),
            false,
            false,
            false,
        ),
        (
            group.replace("header:", r#"header appearance="none":"#),
            false,
            false,
            false,
        ),
        (plain.clone(), false, false, false),
        (source.to_owned(), true, false, false),
        (
            with(r#"-exact-visibility-priority="high""#),
            false,
            true,
            false,
        ),
        (
            with(r#"toolbarPlacement="center""#)
                .replace("header:", r#"header toolbarPlacement="browser":"#),
            false,
            false,
            true,
        ),
        (with(r#"toolbarPlacement="overflow""#), false, false, true),
        (with(r#"toolbarPlacement="title-menu""#), false, false, true),
        (
            with(r#"toolbarPlacement="pinned-trailing""#),
            false,
            false,
            true,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        let mut config = CoreArchivePlan::default();
        let mut links = String::new();
        let mut sources = Vec::new();
        hooks.select_plan_chrome(&mut links, &mut sources, &plan, &mut config, true, false);
        hooks.emit(&mut links);
        assert_eq!(links.contains("item.axisBehavior ="), axis);
        assert_eq!(config.bar_priority, priority);
        assert_eq!(config.bar_groups, source == group);
        assert_eq!(config.bar_placement, placement);
        assert_eq!(
            sources
                .iter()
                .any(|file| file.ends_with("title/TitleMenu.swift")),
            source.contains("title-menu")
        );
        assert_eq!(
            links.contains(include_str!("../../../panes/BarGroups.swift")),
            source == group
        );
        assert_eq!(
            links.contains(include_str!("../../../panes/BarPriority.swift")),
            priority
        );
        assert_eq!(
            links.contains(include_str!("../../../panes/BarPlacement.swift")),
            placement
        );
    }
}

fn menu_plan(container: &str, other_list: bool, preview: bool) -> exact_plan::Plan {
    let other = if other_list {
        r#"
      list listStyle="inset-grouped":
        section:
          row:
            text "Other""#
    } else {
        ""
    };
    let marker = if preview { "contextPreview=true" } else { "" };
    let indent = "  ".repeat(container.lines().count());
    contract::compile(&format!(
        r#"component App:
  state count = 0
  action aim:
    count = count + 1
  view:
    column:
      {container}
      {indent}link href="/" contextmenu=aim contextPopover="actions":
      {indent}  text "Open"{other}
      column id="actions" popover="auto" role="menu":
        button appearance="none" {marker} press=aim:
          text "Preview"
"#
    ))
    .unwrap()
}

#[test]
fn only_links_in_rows_select_the_row_preview() {
    for (container, other, row) in [
        ("column:", false, false),
        ("column:", true, false),
        ("list:\n        row:", false, true),
        (
            r#"list listStyle="inset-grouped":
        section:
          row:"#,
            false,
            true,
        ),
    ] {
        for preview in [false, true] {
            let plan = menu_plan(container, other, preview);
            for appearance in [false, true] {
                let mut config = CoreArchivePlan::default();
                config.uikit.bar_menus = true;
                let mut hooks = swift_hooks::SwiftHooks {
                    alerts: true,
                    hrefs: true,
                    appearance,
                    ..Default::default()
                };
                let mut out = String::new();
                let mut sources = Vec::new();
                hooks.select_plan_chrome(&mut out, &mut sources, &plan, &mut config, false, false);
                let linked = |name: &str| sources.iter().any(|path| path.ends_with(name));
                assert!(linked("LinkMenu.swift"));
                assert!(!linked("ListMenu.swift"));
                assert!(!linked("ListActionRows.swift"));
                assert_eq!(linked("LinkContentPreview.swift"), preview);
                assert_eq!(linked("RowPreview.swift"), row, "{container}");
                assert_eq!(out.contains("func independentPaint("), row && !appearance);
            }
        }
    }
}

#[test]
fn only_a_back_title_links_its_reader() {
    let source = include_str!("../../tests/navigation/bar_options.contract");
    let plain = source.replace(r#" navigationBackDisplay="text""#, "");
    let automatic = source.replace(r#"="text""#, r#"="automatic""#);
    let choice = source.replace(r#"="text""#, r#"=(draft == "" ? "automatic" : "text")"#);
    for (source, linked) in [
        (source, true),
        (&plain, false),
        (&choice, true),
        (&automatic, false),
    ] {
        let plan = contract::compile(source).unwrap();
        assert_eq!(crate::selection::navigation_chrome(&plan), linked);
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.select_chrome_extras(true, &plan, false, &mut Vec::new());
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("decodeChromeItemSpec(host"), linked);
    }
}

#[test]
fn list_menu_links_row_interactions() {
    use exact_core_plan::BindingKey;
    let source = include_str!("../../tests/gestures/list-menu/app.contract");
    let plan = contract::compile(source).unwrap();
    for value in ["Archive", "symbol:archive"] {
        let copies = plan
            .bindings
            .iter()
            .filter(|b| b.direct_text(&plan) == Some(value))
            .count();
        assert_eq!(copies, 2, "{value} in the menu and swipe");
    }
    let dir = root().join("apple/tool/tests/gestures/list-menu");
    crate::admit::admit_ios_plan(&plan, &dir, false).unwrap();
    let mut config = CoreArchivePlan::default();
    config.uikit.bar_menus = true;
    let mut hooks = swift_hooks::SwiftHooks {
        alerts: true,
        context_events: crate::selection::context_events(&plan),
        ..Default::default()
    };
    let mut sources = Vec::new();
    hooks.select_plan_chrome(
        &mut String::new(),
        &mut sources,
        &plan,
        &mut config,
        false,
        false,
    );
    // A recycled label must drop its old actions even without swipe support.
    assert!(!hooks.swipe_actions);
    hooks.row_recycle = true;
    let mut links = String::new();
    hooks.emit(&mut links);
    assert!(links.contains("view.accessibilityCustomActions = nil"));

    sources.element_actions();
    for name in [
        "LinkMenu.swift",
        "ListMenu.swift",
        "ListActionRows.swift",
        "ElementActions.swift",
    ] {
        assert!(sources.iter().any(|path| path.ends_with(name)), "{name}");
    }
}

#[test]
fn customization_links_only_for_editable_bars_and_reloadable_hosts() {
    let source = include_str!("../../tests/navigation/customizable/app.contract");
    let plain = source.replace(r#" toolbarPlacement="customizable""#, "");
    for (app, reloadable, linked) in [
        (source, false, true),
        (&plain, false, false),
        (&plain, true, true),
    ] {
        let plan = contract::compile(app).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        let mut config = CoreArchivePlan::default();
        let mut links = String::new();
        hooks.select_plan_chrome(
            &mut links,
            &mut Vec::new(),
            &plan,
            &mut config,
            true,
            reloadable,
        );
        hooks.emit(&mut links);
        assert_eq!(config.uikit.bar_customization, linked);
        assert_eq!(links.contains("creatingOptionalGroup("), linked);
    }
}

#[test]
fn a_menu_toggle_links_only_for_a_menu_that_hears_it() {
    for (panel, menu, role) in [
        (false, false, r#""menu""#),
        (true, false, r#""menu""#),
        (false, true, r#""menu""#),
        (false, true, r#"(open ? "menu" : "menu")"#),
    ] {
        let heard = |on: bool| if on { " toggle=changed" } else { "" };
        let plan = contract::compile(&format!(
            r#"component App:
  state open = false
  action changed(e: ToggleEvent):
    open = e.newState == "open"
  action pick:
    open = false
  view:
    column:
      button "Panel" popovertarget="panel"
      column id="panel" popover="auto"{}:
        text "Panel"
      button "Menu" popovertarget="menu"
      column id="menu" popover="auto" role={role}{}:
        button "Pick" press=pick popovertarget="menu" popovertargetaction="hide"
"#,
            heard(panel),
            heard(menu)
        ))
        .unwrap();
        crate::admit::admit_ios_plan(&plan, &root(), false).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.configure_window_hosts(&plan, false, false, false, false, false);
        let mut sources = Vec::new();
        hooks.select_menus(&mut String::new(), &mut sources, false, true, false);
        let linked = sources.iter().any(|s| s.ends_with("MenuToggle.swift"));
        assert_eq!((hooks.popover_toggle, linked), (panel, menu));
    }
}
