use super::*;

fn button_plan(attributes: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        "component App:\n  view:\n    button \"Go\" appearance=\"auto\" {attributes}\n"
    ))
    .unwrap()
}

#[test]
fn button_metrics_admit_supported_uikit_faces() {
    use exact_core_plan::{AdmissionHost, StyleColumn};
    let dir = tempfile::tempdir().unwrap();
    let glass = [
        ("glass", 9),
        ("prominent-glass", 10),
        ("clear-glass", 11),
        ("prominent-clear-glass", 12),
    ];
    for (name, _) in glass {
        let style = format!(r#"buttonStyle="{name}""#);
        crate::admit_ios_plan(&button_plan(&style), dir.path(), false).unwrap();
        let sized = button_plan(&format!(r#"{style} -exact-control-size="regular""#));
        let errors = crate::admit_ios_plan(&sized, dir.path(), false).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.key.as_deref() == Some("style.control_size")
                    && e.binding.is_some()
                    && e.message.contains("minimumOS")),
            "{style}: {errors:?}"
        );
    }
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.exact.buttons","name":"Buttons"},"host":{"ios":{"minimumOS":"26.0"}}}"#,
    )
    .unwrap();
    let standard = [
        ("plain", 1),
        ("gray", 2),
        ("tinted", 3),
        ("filled", 4),
        ("borderless", 5),
        ("bordered", 6),
        ("bordered-tinted", 7),
        ("bordered-prominent", 8),
    ];
    for (name, style) in standard.into_iter().chain(glass) {
        for (size, code) in [
            ("mini", 1),
            ("small", 2),
            ("regular", 3),
            ("large", 4),
            ("extra-large", 4),
        ] {
            let plan = button_plan(&format!(
                r#"buttonStyle="{name}" -exact-control-size="{size}""#
            ));
            crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
            exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
            assert_eq!(
                button_metrics::content(&plan)
                    .titles
                    .into_keys()
                    .collect::<std::collections::BTreeSet<_>>(),
                std::collections::BTreeSet::from([(style, code)])
            );
            for host in [
                AdmissionHost::AppKit,
                AdmissionHost::AndroidCanvas,
                AdmissionHost::Portable,
            ] {
                let admission = exact_core_link::dynamic(StyleColumn::Web)
                    .admit_on(host, &plan, |_, _| {})
                    .unwrap();
                assert!(!admission.missing.contains_key("style.control_size"));
            }
        }
    }
    let add = contract::compile(include_str!("../../tests/buttons/glass.contract")).unwrap();
    crate::admit_ios_plan(&add, dir.path(), false).unwrap();
    let mut registry = String::new();
    button_metrics::content(&add).emit(false, &mut Vec::new(), &mut String::new(), &mut registry);
    assert!(
        registry.contains(r#"ButtonFace(style: 10, size: 4): ["Add", "a", "little"]"#),
        "{registry}"
    );
    assert!(registry.contains(r#"ButtonFace(style: 11, size: 4): ["Add"]"#));
    assert!(registry.contains(r#"ButtonFace(style: 12, size: 4): ["Increment"]"#));
    // Custom face overrides admit cleanly without pre-captured ButtonMetrics.
    let custom = button_plan(r#"font-size=20 -exact-control-size="large""#);
    crate::admit_ios_plan(&custom, dir.path(), false).unwrap();
    assert!(!button_metrics::sized(&custom));
    let plain = button_plan(r#"-exact-control-size="large""#);
    crate::admit_ios_plan(&plain, dir.path(), false).unwrap();
    assert_eq!(
        button_metrics::content(&plain)
            .titles
            .into_keys()
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([(1, 4)])
    );
    // Resident / non-standalone hosts admit -exact-control-size without ButtonMetrics refusal.
    crate::admit_ios_plan(&plain, dir.path(), true).unwrap();
    for own in [Own::Seed, Own::DynamicCore] {
        let mut sel = Selected::of(&BuildAction::LinkOwn(own));
        sel.select_app_providers(&plain, &serde_json::Value::Null, true)
            .unwrap();
        assert!(!sel.config.uikit.button_metrics);
    }
    let mut non_standalone = Selected::of(&BuildAction::Link);
    non_standalone
        .select_app_providers(&plain, &serde_json::Value::Null, false)
        .unwrap();
    assert!(!non_standalone.config.uikit.button_metrics);
}

#[test]
fn button_metrics_refuse_unqualified_faces_at_check_and_link() {
    let dir = tempfile::tempdir().unwrap();
    for node in [
        r#"button "Go" -exact-control-size=mode"#,
        r#"button "Go" -exact-control-size="giant""#,
        r#"button "Go" appearance="none" -exact-control-size="small""#,
        r#"text "Go" -exact-control-size="small""#,
    ] {
        let source = format!("component App:\n  state mode = \"small\"\n  state active = true\n  action update(value: string):\n    mode = value\n  view:\n    {node}\n");
        // Some combinations are already refused by the contract front end.
        if let Ok(plan) = contract::compile(&source) {
            assert!(
                crate::admit_ios_plan(&plan, dir.path(), false).is_err(),
                "{node}"
            );
            assert!(
                exact_core_link::emit_uikit(&plan, false, false, true, false).is_err(),
                "{node}"
            );
        }
    }
}

#[test]
fn button_metrics_prepare_all_closed_captions_and_fall_back_on_runtime_text() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"component App:
  state changed = false
  state title = "Start"
  action toggle:
    changed = !changed
    title = title + "!"
  view:
    column:
      button press=toggle -exact-control-size=(title == "regular" ? "regular" : "large") buttonStyle=(changed ? "plain" : "bordered"):
        text (changed ? "Done" : "العربية")
      button "Other" -exact-control-size="small"
      button:
        text title
"#;
    let plan = contract::compile(source).unwrap();
    crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
    let mut registry = String::new();
    button_metrics::content(&plan).emit(true, &mut Vec::new(), &mut String::new(), &mut registry);
    for style in [1, 6] {
        for size in [3, 4] {
            assert!(
                registry.contains(&format!(
                    r#"ButtonFace(style: {style}, size: {size}): ["Done", "العربية"]"#
                )),
                "{registry}"
            );
        }
    }
    assert!(registry.contains(r#"ButtonFace(style: 1, size: 2): ["Other"]"#));
    // Runtime-titled sized buttons are admitted and skip ButtonMetrics rather than refusing.
    let open =
        contract::compile(&source.replace("button:", r#"button -exact-control-size="large":"#))
            .unwrap();
    crate::admit_ios_plan(&open, dir.path(), false).unwrap();
    let manifest = contract::Manifest::read(dir.path()).unwrap();
    assert!(button_metrics::target_error(&open, &manifest).is_none());
    assert!(!button_metrics::content(&open)
        .titles
        .get(&(1, 4))
        .is_some_and(|words| words.contains("Start")));
}

#[test]
fn button_metrics_capture_each_case_a_caption_can_show() {
    let words = |transform: &str| {
        let plan = contract::compile(&format!(
            r#"component App:
  state mode = "none"
  action change(next: string):
    mode = next
  view:
    column text-transform={transform}:
      text "Aside" text-transform="lowercase"
      Save(change=change)
component Save(change: action(string)):
  view:
    button "No" press=change("uppercase")
      -exact-control-size="regular" -exact-sizing-titles=["No", "Straße"]
"#
        ))
        .unwrap();
        let content = button_metrics::content(&plan);
        let words = content.titles[&(1, 3)].iter().cloned();
        words.collect::<Vec<_>>().join(" ")
    };
    for (transform, captured) in [
        (r#""none""#, "No Straße"),
        (r#""uppercase""#, "NO No STRASSE Straße"),
        (
            r#"(mode == "none" ? "none" : "uppercase")"#,
            "NO No STRASSE Straße",
        ),
        ("mode", "NO No STRASSE Straße no straße"),
    ] {
        assert_eq!(words(transform), captured, "{transform}");
    }
}

#[test]
fn button_metrics_leave_hello_links_sources_and_archive_recipe_unchanged() {
    let hello = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let button = button_plan(r#"-exact-control-size="regular""#);
    let mut unsized_product = Selected::of(&BuildAction::LinkOwn(Own::Core));
    unsized_product
        .select_app_providers(
            &button_plan(r#"buttonStyle="plain""#),
            &serde_json::Value::Null,
            true,
        )
        .unwrap();
    assert!(!unsized_product.config.uikit.button_metrics);
    let mut promoted = Selected::of(&BuildAction::Link);
    promoted
        .select_app_providers(&button, &serde_json::Value::Null, true)
        .unwrap();
    assert!(promoted.is_core() && promoted.config.uikit.button_metrics);
    let mixed = contract::compile(
        r#"component App:
  view:
    button buttonStyle="bordered" -exact-control-size="small":
      image "symbol:star-fill"
      text "Save"
"#,
    )
    .unwrap();
    let mut registry = String::new();
    button_metrics::content(&mixed).emit(false, &mut Vec::new(), &mut String::new(), &mut registry);
    assert!(registry.contains("exact_session_button_metrics"));
    assert!(
        registry.contains(r#"ButtonFace(style: 6, size: 2): ["Save"]"#),
        "{registry}"
    );
    assert!(registry.contains(r#"("star-fill", "star.fill")"#));
    for (app, enabled) in [(&hello, false), (&button, true)] {
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let before = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
        own.select_app_providers(app, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(own.config.uikit.button_metrics, enabled);
        let mut sources = Vec::new();
        swift_link::select_opt_in_hosts(
            app,
            &root().join("apps/hello"),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        let (mut header, mut registry) = register(&mut own, app, false, enabled, false, ("", ""));
        if own.config.uikit.button_metrics {
            button_metrics::content(app).emit(true, &mut sources, &mut header, &mut registry);
        }
        let catalogue = if enabled { "rust-native" } else { "rust" };
        let product = own.ios_plan(false, (catalogue, "aarch64-apple-ios", "session"), false);
        let args = core_archive_recipe("out", &product, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_button_metrics")),
            enabled
        );
        assert_eq!(
            registry.contains("typealias SessionButtonSnapshot = ButtonSnapshot"),
            enabled
        );
        assert!(!sources.iter().any(|p| p.ends_with("ButtonTextSizes.swift")));
        assert!(!registry.contains("admittedButtonLimits"));
        assert_eq!(header.contains("exact_worker_button_metrics"), enabled);
        assert_eq!(registry.contains("ButtonFace(style: 1, size: 3)"), enabled);
        for file in [
            "ButtonMetrics.swift",
            "ButtonEnvironment.swift",
            "ButtonConfiguration.swift",
        ] {
            assert_eq!(sources.iter().any(|p| p.ends_with(file)), enabled, "{file}");
        }
        // Plain/sized buttons without backgroundMaterial never pull GlassHost.swift.
        assert!(!sources.iter().any(|p| p.ends_with("GlassHost.swift")));
        if !enabled {
            assert_eq!(
                args,
                core_archive_recipe("out", &before, Some("links.rs")).unwrap()
            );
            assert_eq!(own.links.unwrap(), registered_links(&hello, Own::Core));
        }
    }
}

#[test]
fn only_products_with_keyboard_controls_link_focus_recovery() {
    for (view, controls, events) in [
        (r#"text "Hello""#, false, false),
        (r#"button "Bold""#, true, false),
        (r##"link "Help" href="#help""##, true, false),
        (r#"button "Open""#, true, true),
        (
            "column role=\"listbox\":\n      button \"One\" role=\"option\"",
            true,
            false,
        ),
        (
            "column role=\"tree\":\n      button \"One\" role=\"treeitem\"",
            true,
            false,
        ),
    ] {
        let listener = if events { " focusin=go" } else { "" };
        let plan = contract::compile(&format!(
            r#"component App:
  state open = false
  action go:
    open = true
  view:
    column{listener}:
      Pane()

component Pane:
  view:
    {view}
"#
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        let flags = own.config.product_rustflags();
        assert_eq!(flags.contains(&"exact_control_focus"), controls, "{view}");
        assert_eq!(flags.contains(&"exact_control_events"), events, "{view}");
        assert_eq!(
            flags.contains(&"exact_choice_keys"),
            view.contains("role="),
            "{view}"
        );
    }
}

#[test]
fn only_page_toolbars_link_toolbar_keys() {
    for (attributes, toolbar, groups, access) in [
        (r#"role="toolbar""#, true, true, true),
        (r#"role=(open ? "toolbar" : "group")"#, true, true, true),
        (
            r#"role="toolbar" toolbarPlacement="bottom""#,
            true,
            true,
            true,
        ),
        (r#"role="group""#, false, false, true),
        (r#"role="grid""#, false, true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state open = false\n  view:\n    row {attributes}:\n      button \"Bold\"\n"
        )).unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.select_event_fields(&plan, false);
        for effects in [false, true] {
            hooks.visual_effects = effects;
            let mut files = Vec::new();
            let mut links = String::new();
            hooks.link_control_focus(&mut files, &mut String::new(), &mut links);
            let linked = |name: &str| files.iter().any(|path| path.ends_with(name));
            assert_eq!(linked("GridKeys.swift"), groups, "{attributes}");
            assert_eq!(linked("ToolbarKeys.swift"), toolbar, "{attributes}");
            assert_eq!(
                linked("ToolbarGates.swift"),
                toolbar && effects,
                "{attributes}"
            );
            assert_eq!(
                links.contains("func changedToolbarEntries"),
                groups && !(toolbar && effects),
                "{attributes}"
            );
        }
        assert_eq!(selection::accessibility(&plan), access, "{attributes}");
    }
}

#[test]
fn only_the_last_row_of_a_route_can_be_a_native_bottom_toolbar() {
    for (appearance, after, inline) in [
        ("", "", false),
        ("", r#"button "After" press=toggle"#, true),
        (r#"appearance="none""#, "", true),
        (r#"appearance=(on ? "none" : "auto")"#, "", true),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/" Home
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet
component Home(visitId: string):
  state on = false
  action toggle:
    on = !on
  view:
    column:
      row role="toolbar" toolbarPlacement="bottom" {appearance}:
        button "Bold" press=toggle
      {after}
"#
        ))
        .unwrap();
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.select_event_fields(&plan, false);
        assert_eq!(hooks.toolbar_keys, inline, "{appearance} {after}");
        assert_eq!(
            selection::accessibility(&plan),
            inline,
            "{appearance} {after}"
        );
    }
}

#[test]
fn resident_hosts_link_date_metrics() {
    let sample = contract::compile(
        r#"component App:
  view:
    column:
      input type="date" aria-label="Day"
      input type="checkbox" aria-label="Agree"
"#,
    )
    .unwrap();
    assert!(button_metrics::select(&sample, false, false).is_none());
    for action in [
        BuildAction::LinkOwn(Own::DynamicCore),
        BuildAction::ModuleHost(Path::new("kit"), false),
    ] {
        let host = Selected::of(&action);
        let args = ios_dynamic_recipe(
            "out",
            "aarch64-apple-ios",
            ("rust-vectors-admission-images", "session"),
            &host,
        );
        for flag in [
            "exact_date_metrics",
            "exact_button_metrics",
            "exact_checkbox_control",
            "exact_control_focus",
            "exact_control_events",
        ] {
            assert!(args.iter().any(|arg| arg.contains(flag)), "{flag}");
        }
        let (mut sources, mut header, mut links) = (Vec::new(), String::new(), String::new());
        button_metrics::select(&sample, host.links_every_reader(false), false)
            .unwrap()
            .emit(false, &mut sources, &mut header, &mut links);
        assert!(!sources
            .iter()
            .any(|source| source.ends_with("FormMetrics.swift")));
        assert!(!links.contains("ButtonFace(style:"));
        for file in [
            "DateMetrics.swift",
            "SessionDates.swift",
            "ButtonTextSizes.swift",
            "ButtonEnvironment.swift",
        ] {
            assert!(
                sources.iter().any(|source| source.ends_with(file)),
                "{file}"
            );
        }
        assert!(header.contains("exact_session_date_languages"));
        assert!(links.contains("exact_session_button_metrics"));
        assert!(!links.contains("let dateLanguages"));
    }
    for recipe in [
        prebuilt::Recipe::LIVE,
        prebuilt::Recipe::new(prebuilt::ResidentKind::Core),
        prebuilt::Recipe::new(prebuilt::ResidentKind::Calls),
    ] {
        let flags = recipe.rust_flags(true, None);
        for flag in ["exact_date_metrics", "exact_button_metrics"] {
            assert!(flags.contains(flag), "{flag}");
        }
    }
    for kind in [
        prebuilt::ResidentKind::Canvas,
        prebuilt::ResidentKind::CanvasCalls,
    ] {
        assert!(!prebuilt::Recipe::new(kind)
            .rust_flags(true, None)
            .contains("exact_date_metrics"));
    }
}

#[test]
fn only_an_app_with_a_glass_union_links_the_shared_glass() {
    let app = root().join("apps/hello");
    let own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    for (source, linked) in [
        (
            include_str!("../../tests/scene_admission/glass-union.contract"),
            true,
        ),
        (
            include_str!("../../tests/scene_admission/glass-pair.contract"),
            false,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut sources = vec![];
        swift_link::select_opt_in_hosts(&plan, &app, false, false, false, &mut sources, &own)
            .unwrap();
        assert_eq!(
            sources
                .iter()
                .any(|p| p.ends_with("glass/GlassUnions.swift")),
            linked
        );
    }
}

#[test]
fn a_sized_glass_button_needs_ios_26_whatever_titles_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let error = |title: &str, attributes: &str| {
        let source = format!(
            r#"component App:
  state count = 0
  state labels = ["Go"]
  action rename:
    count = count + 1
    labels = ["Stop"]
  view:
    button {title} press=rename {attributes} -exact-control-size="regular"
"#
        );
        let manifest = contract::Manifest::read(dir.path()).unwrap();
        button_metrics::target_error(&contract::compile(&source).unwrap(), &manifest)
    };
    let glass = r#"buttonStyle="glass""#;
    for titles in [
        "",
        r#"-exact-sizing-titles=["Stop"]"#,
        "-exact-sizing-titles=labels",
    ] {
        assert!(
            error("\"Go\"", &format!("{glass} {titles}")).is_some(),
            "{titles}"
        );
        assert!(error("\"Go\"", titles).is_none(), "{titles}");
        // A button with a computed title is never captured.
        assert!(
            error("`Go ${count}`", &format!("{glass} {titles}")).is_none(),
            "{titles}"
        );
    }
}

#[test]
fn embedded_control_keys_link_the_listener_decision() {
    for listener in ["keydown=hear", "keycapture=hear", ""] {
        let plan = contract::compile(&format!(
            "component App:\n  action hear(key: string):\n    preventDefault()\n  view:\n    button \"Go\" press=hear(\"\") {listener}\n"
        )).unwrap();
        let host = native_session::Host::default()
            .appearance()
            .heading()
            .native_hints()
            .button()
            .command_drain();
        let host = if listener.is_empty() {
            host
        } else {
            host.field_keys()
        };
        let bindings = host.emit(&plan).unwrap();
        let linked = bindings
            .required_sources
            .iter()
            .any(|file| file.ends_with("ControlKey.swift"));
        assert_eq!(linked, !listener.is_empty());
        assert_eq!(bindings.required_cfgs.contains(&"exact_key_routes"), linked);
    }
}
