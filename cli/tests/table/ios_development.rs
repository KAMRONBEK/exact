//! What `exact check ios` says about the app that `exact dev ios` runs.
use super::run;

#[test]
fn ios_warns_about_the_sources_its_development_app_refuses_beside_swift() {
    let app = br#"use read from "local/meter"
source word() -> string:
  url "https://example.org/word"
component App:
  resource answer = word() as shape string
  mutation level as shape string
  action start:
    send level = read()
  view:
    column:
      button "Read" press=start
      text (pending(answer) ? "Wait" : "Ready")
"#;
    let files: &[(&str, &[u8])] = &[
        (
            "app.json",
            br#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter"]}"#,
        ),
        ("app.contract", app),
        (
            "modules/meter/module.contract",
            b"module:\n  async read() -> string\n",
        ),
        ("modules/meter/ios/Meter.swift", b"import ExactAppModules\n"),
    ];
    let warned = |argv: &str| {
        let out = run(argv, files).0;
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let wanted = "`exact dev ios` cannot send requests for HTTP source `word`";
        out.findings.iter().any(|f| f.message.contains(wanted))
    };
    assert!(warned("exact check ios"));
    assert!(!warned("exact check ios --strict"));
}

#[test]
fn ios_warns_about_the_styles_its_development_app_refuses() {
    let app = br#"component App:
  view:
    column overflow-wrap="anywhere":
      text "Unbreakable" overflow-wrap="anywhere"
      text "Two even lines" text-wrap-style="balance"
"#;
    let out = run("exact check ios", &[("app.contract", app)]).0;
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let warnings: Vec<_> = out
        .findings
        .iter()
        .filter(|f| f.message.contains("The iOS development app cannot present"))
        .map(|f| {
            assert!(f.message.contains("build simulator --app"), "{}", f.message);
            let range = f.range.as_ref().unwrap();
            (f.id.as_str(), range.line, &app[range.start..range.end])
        })
        .collect();
    assert_eq!(
        warnings,
        [
            ("check.warning", 3, b"overflow-wrap".as_slice()),
            ("check.warning", 5, b"text-wrap-style".as_slice()),
        ]
    );
    let out = run("exact check ios --strict", &[("app.contract", app)]).0;
    assert_eq!(
        (out.exit_code, out.findings.len()),
        (0, 0),
        "{:?}",
        out.findings
    );
}
