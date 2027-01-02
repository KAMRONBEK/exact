use super::super::{super::compile, program};
use std::fs;

#[test]
fn only_an_app_that_shares_has_a_windows_program_with_the_panel() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let app = tempfile::tempdir().unwrap();
    for (command, share) in [
        ("copyText(\"Walk\")", false),
        ("share(text=\"Walk\")", true),
        ("send outcome = share(text=\"Walk\")", true),
    ] {
        let manifest =
            r#"{"app":{"id":"org.example.walk","name":"Walk"},"grants":["clipboard.write"]}"#;
        fs::write(app.path().join("app.json"), manifest).unwrap();
        let source = format!(
            "component App:\n  mutation outcome as shape string\n  action go:\n    {command}\n  view:\n    button \"Go\" press=go\n"
        );
        let source = match command.starts_with("send") {
            true => source,
            false => source.replace("  mutation outcome as shape string\n", ""),
        };
        fs::write(app.path().join("app.contract"), source).unwrap();
        let package = compile(app.path(), false).unwrap();
        assert_eq!(package.modules.is_some(), share, "{command}");
        if let Some((stage, _)) = package.modules {
            let selected = (&stage, false, false);
            let (_, manifest) = program(selected, root, package.runner, "share", None).unwrap();
            assert!(manifest.contains(r#", "share""#), "{manifest}");
        }
    }
}

#[test]
fn a_share_with_a_preview_for_another_system_builds_for_windows() {
    let app = tempfile::tempdir().unwrap();
    let build = |host: &str| {
        let source = format!(
            r##"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  action go:
    if page.platform == "{host}":
      share(text="Walk", preview="#card")
    else:
      share(text="Walk")
  view:
    button "Go" id="card" press=go
"##
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        compile(app.path(), false)
    };
    assert!(build("ios").unwrap().modules.is_some());
    let error = build("windows").err().unwrap();
    assert!(error.contains("`preview=`"), "{error}");
}

#[test]
fn an_app_without_an_id_shares_text() {
    let app = tempfile::tempdir().unwrap();
    let source =
        "component App:\n  action go:\n    share(text=\"Walk\")\n  view:\n    button \"Go\" press=go\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    let package = compile(app.path(), false).unwrap();
    assert!(package.modules.is_some(), "it still links the panel");
}
