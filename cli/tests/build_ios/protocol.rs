use std::fs;
use tempfile::TempDir;

fn orders(background_audio: bool) -> TempDir {
    let app = TempDir::new().unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.orders", "name": "Orders"},
        "protocol_handlers": [{"protocol": "orders", "url": "/open?source=%s"}]
    });
    if background_audio {
        manifest["host"] = serde_json::json!({"ios": {"backgroundModes": ["audio"]}});
    }
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    app
}

fn declare(app: &TempDir, destination: &str) {
    let source = format!(
        r#"routes nav
  home "/"
  {destination}
component App
  view
    text top(nav).name
"#
    );
    fs::write(app.path().join("app.contract"), source).unwrap();
}

#[test]
fn seeded_protocol_handler_requires_a_declared_query_parameter() {
    let app = orders(false);
    for (destination, problem) in [
        (r#"order "/open""#, Some("UnknownParameter")),
        (r#"order "/open" ?source: int = 0"#, Some("Type")),
        (r#"notfound ?source: string = """#, Some("notfound")),
        (r#"order "/open" ?source: string = """#, None),
    ] {
        declare(&app, destination);
        for host in ["ios", "macos", "android"] {
            let check = ["check".into(), host.into()];
            let plan = ["build".into(), host.into(), "--plan".into()];
            for args in [check.as_slice(), plan.as_slice()] {
                let out = exact_cli::run(args, app.path());
                let Some(reason) = problem else {
                    assert_eq!(out.exit_code, 0, "{args:?}: {:?}", out.findings);
                    continue;
                };
                let expected = ["protocol_handlers", "orders", "/open?source=%s", reason];
                assert!(
                    out.exit_code != 0
                        && out
                            .findings
                            .iter()
                            .any(|f| expected.iter().all(|part| f.message.contains(part))),
                    "{args:?}: {:?}",
                    out.findings
                );
            }
        }
    }
}

#[test]
fn ios_reports_a_broken_protocol_handler_alongside_invalid_background_audio() {
    let app = orders(true);
    for (destination, errors) in [
        (r#"order "/open""#, 1),
        (r#"order "/open" ?source: string = """#, 0),
    ] {
        declare(&app, destination);
        let out = exact_cli::run(&["check".into(), "ios".into()], app.path());
        let count = |key: &str| {
            out.findings
                .iter()
                .filter(|f| f.message.contains(key))
                .count()
        };
        assert_eq!(count("host.ios.backgroundModes"), 1, "{:?}", out.findings);
        assert_eq!(
            count("UnknownParameter: source"),
            errors,
            "{:?}",
            out.findings
        );
    }
}
