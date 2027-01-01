use exact_macos::build::{emit_links, select_for_plan};
use exact_macos::MacosAppConfig;

#[test]
fn kept_mutations_share_an_app_without_opening_more_windows() {
    use exact_macos::admit::admit_plan;
    use std::path::Path;
    let source = include_str!("../mail/unload.contract").replace(
        "component App:",
        "component App:\n  mutation bought as shape string keep 5m",
    );
    let plan = contract::compile(&source).unwrap();
    assert!(plan.has_kept_mutations(), "{source}");
    admit_plan(&plan, Path::new("."), false).unwrap();
    let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("kept"), false);
    assert!(!selected.multi_window);
    let (_, swift) = emit_links(&selected);
    assert!(swift.contains("exact_app_create("));
}

/// A reminder's tap is compiled into an app that keeps its window and into one that does not.
#[test]
fn macos_reminder_tap_reads_only_what_every_app_declares() {
    let tap = include_str!("../../../../modules/packages/notifications/swift/MacReminderTap.swift");
    let reads: Vec<&str> = tap
        .split("keptWindow.")
        .skip(1)
        .map(|rest| rest.split(|c: char| !c.is_alphanumeric()).next().unwrap())
        .collect();
    assert!(!reads.is_empty());
    let plan = contract::compile("component App:\n  view:\n    text \"Tea\"\n").unwrap();
    for keeps in [true, false] {
        let config = format!(r#"{{"host":{{"macos":{{"window":{{"keepRunning":{keeps}}}}}}}}}"#);
        let config = MacosAppConfig::parse_json(&config, "tea").unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.keep_running, keeps);
        let (_, swift) = emit_links(&selected);
        let (_, kept) = swift.split_once("struct MacKeptWindow {").unwrap();
        let (kept, _) = kept.split_once("\n}\n").unwrap();
        for name in &reads {
            assert!(
                kept.contains(&format!("var {name}: ")),
                "keepRunning {keeps} declares no `{name}`"
            );
        }
    }
}

#[test]
fn beforeunload_requires_a_permanent_root_in_a_standalone_app() {
    use exact_macos::admit::admit_plan;
    use std::path::Path;
    let source = include_str!("../mail/unload.contract");
    let plan = contract::compile(source).unwrap();
    admit_plan(&plan, Path::new("."), false).unwrap();
    let config = MacosAppConfig::defaults_for("review");
    for release in [false, true] {
        let (_, swift) = emit_links(&select_for_plan(&plan, &config, release));
        assert!(swift.contains("class MacUnloadReview"));
    }
    let nested = source.replace(
        "column beforeunload=before:",
        "column:\n      row beforeunload=before:\n        text \"Nested\"",
    );
    let errors =
        admit_plan(&contract::compile(&nested).unwrap(), Path::new("."), false).unwrap_err();
    assert!(format!("{errors:?}").contains("permanent root"));
}

#[test]
fn beforeunload_requires_ownership_of_the_window_and_session() {
    use exact_macos::admit::check_macos_product;
    let source = include_str!("../mail/unload.contract");
    let app = tempfile::tempdir().unwrap();
    let refused = |source: &str, origin, account, reason: &str| {
        let plan = contract::compile(source).unwrap();
        let errors =
            check_macos_product(&plan, app.path(), None, origin, account, true, true).unwrap_err();
        assert!(format!("{errors:?}").contains(reason), "{errors:?}");
    };
    refused(source, true, false, "a standalone app");
    refused(source, false, true, "a standalone app");
    refused(
        &source.replace(" beforeunload=before", ""),
        false,
        false,
        "command.cancelClose",
    );
    for command in ["openWindow", "restartSession"] {
        let routed = format!(
            "routes nav:\n  home \"/\"\n{}",
            source.replace(
                "dirty = false\n  view:",
                &format!("dirty = false\n    {command}(path(\"home\"))\n  view:")
            )
        );
        if command == "openWindow" {
            let plan = contract::compile(&routed).unwrap();
            check_macos_product(&plan, app.path(), None, false, false, true, true).unwrap();
        } else {
            refused(&routed, false, false, "a standalone app");
        }
    }
    let manifest = serde_json::json!({"host":{"macos":{"workspace":{
        "panes":["source","items","detail"], "dividers":["left","right"],
        "documentField":"body","documentTitle":"title","rows":"rows"
    }}}});
    std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    refused(source, false, false, "a standalone app");
}

#[test]
fn beforeunload_leaves_package_save_review_to_appkit() {
    use exact_macos::admit::check_macos_product;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/document");
    let path = dir.join("app.contract");
    let source = include_str!("../document/app.contract").replace(
        "  view:\n    column:",
        "  action before:\n    preventDefault()\n  view:\n    column beforeunload=before:",
    );
    let plan = contract::compile_path_source(&path, &source).unwrap();
    let errors = check_macos_product(&plan, &dir, None, false, false, true, true).unwrap_err();
    assert!(
        errors[0].key.as_deref() == Some("handlers.event.beforeunload")
            && errors[0].message.contains("host.macos.document"),
        "{errors:?}"
    );
}

#[test]
fn embedded_session_cannot_review_application_quit() {
    let source = include_str!("../mail/unload.contract");
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    for source in [
        source.replace("    cancelClose()\n", ""),
        source.replace(" beforeunload=before", ""),
    ] {
        let plan = contract::compile(&source).unwrap();
        let out = app.path().join("host");
        let error = exact_macos::build::embedded_swift(app.path(), &plan, &out).unwrap_err();
        assert!(
            error.contains("beforeunload") && error.contains("cancelClose"),
            "{error}"
        );
        assert!(!out.exists());
    }
}

#[test]
fn beforeunload_links_reports_only_when_it_can_read_them() {
    let config = MacosAppConfig::defaults_for("review");
    let source = r#"component App:
  collect:
    dirty: bool = any
  action before:
    if dirty:
      preventDefault()
  view:
    column beforeunload=before:
      Draft()
component Draft:
  report:
    dirty = true
  view:
    text "Draft"
"#;
    for (handler, report) in [(true, true), (true, false), (false, true)] {
        let mut src = source.to_owned();
        if !handler {
            src = src
                .replace(" beforeunload=before", "")
                .replace("if dirty:", "if false:");
        }
        if !report {
            src = src.replace("  report:\n    dirty = true\n", "");
        }
        let plan = contract::compile(&src).unwrap();
        let (_, args) = exact_macos::build::preview_recipe_args(&plan, &config, true).unwrap();
        assert_eq!(
            args.iter()
                .any(|arg| arg.contains("exact_mac_before_unload")),
            handler
        );
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_mac_reports")),
            handler && report
        );
    }
}
