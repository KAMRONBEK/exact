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
        for (size, code) in [("mini", 1), ("small", 2), ("regular", 3), ("large", 4)] {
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
    let add = contract::compile(
        r##"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    button press=add buttonStyle="prominent-glass" -exact-control-size="large" accent-color="#245c46":
      text "Add a little"
"##,
    )
    .unwrap();
    crate::admit_ios_plan(&add, dir.path(), false).unwrap();
    let mut registry = String::new();
    button_metrics::emit(
        &add,
        false,
        &mut Vec::new(),
        &mut String::new(),
        &mut registry,
    );
    assert!(
        registry.contains(r#"ButtonFace(style: 10, size: 4): ["Add", "a", "little"]"#),
        "{registry}"
    );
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
        assert!(!sel.config.button_metrics);
    }
    let mut non_standalone = Selected::of(&BuildAction::Link);
    non_standalone
        .select_app_providers(&plain, &serde_json::Value::Null, false)
        .unwrap();
    assert!(!non_standalone.config.button_metrics);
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
    button_metrics::emit(
        &plan,
        true,
        &mut Vec::new(),
        &mut String::new(),
        &mut registry,
    );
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
    assert!(!unsized_product.config.button_metrics);
    let mut promoted = Selected::of(&BuildAction::Link);
    promoted
        .select_app_providers(&button, &serde_json::Value::Null, true)
        .unwrap();
    assert!(promoted.is_core() && promoted.config.button_metrics);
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
    button_metrics::emit(
        &mixed,
        false,
        &mut Vec::new(),
        &mut String::new(),
        &mut registry,
    );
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
        assert_eq!(own.config.button_metrics, enabled);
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
        if own.config.button_metrics {
            button_metrics::emit(app, true, &mut sources, &mut header, &mut registry);
        }
        let catalogue = if enabled { "rust-native" } else { "rust" };
        let product = own.ios_plan(false, (catalogue, "aarch64-apple-ios", "session"), false);
        let args = core_archive_recipe("out", &product, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_button_metrics")),
            enabled
        );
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
