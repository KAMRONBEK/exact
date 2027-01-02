use super::*;

#[test]
fn clipboard_guide_pastes_at_the_selection_and_copies_both_formats() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let formats_only = r#"use clipboardKinds, ClipboardKinds from "@exact/clipboard"
component App:
  resource kinds = clipboardKinds() as shape ClipboardKinds
  view:
    column:
      if kinds.text:
        text "There is text to paste"
"#;
    for (source, grants, read, rich, kinds) in [
        (
            guide_block("use readText, ClipboardText, clipboardKinds"),
            &["clipboard.read"][..],
            true,
            false,
            true,
        ),
        (
            guide_block("use writeHtml, writeUrl from"),
            &["clipboard.write"],
            false,
            true,
            false,
        ),
        (
            guide_block("use clipboardKinds, ClipboardKinds, writeUrl"),
            &["clipboard.write", "clipboard.read"],
            true,
            true,
            true,
        ),
        (formats_only, &[], false, false, true),
    ] {
        let manifest = serde_json::json!({"app":{"id":"dev.exact.copy","name":"Copy"},"packages":["@exact/clipboard"],"grants":grants});
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        fs::write(root.join("app.contract"), source).unwrap();
        let package = super::super::super::compile(root, false).unwrap();
        let (stage, _) = package.modules.unwrap();
        assert_eq!(
            (
                stage.clipboard_read_text,
                stage.clipboard_rich,
                stage.clipboard_kinds
            ),
            (read, rich, kinds)
        );
        assert!(!stage.clipboard_read_image && !stage.clipboard_write_image);
    }
}

#[test]
fn clipboard_plain_copy_uses_the_standard_runner() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        include_bytes!("../../../../../../modules/packages/clipboard/tests/sensitive/app.json"),
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"use writeText as put from "@exact/clipboard"
component App:
  action copy:
    put(text="Tea")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    let package = super::super::super::compile(app.path(), false).unwrap();
    assert_eq!(package.runner, super::super::api::Runner::Standard);
    assert!(package.modules.is_none());
    assert!(package.app.providers.is_none());
}

#[test]
fn display_fits_only_a_call_the_app_uses() {
    let app = reader();
    let package = super::super::super::compile_for(&app.path().join("app"), false, true).unwrap();
    assert!(package.display_calls.is_empty());
}

#[test]
fn only_the_installed_app_can_read_the_desktop() {
    let app = reader();
    let root = &app.path().join("app");
    for (name, text) in exact_module_schema::local::install::files("screen-capture").unwrap() {
        let file = root.join("modules/screen-capture").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let entry = root.join("app.contract");
    let app_source = r#"use Snapshot, captureScreens as snap from "local/screen-capture"

component App:
  resource count = articles(1) as shape number
  mutation taken as shape Snapshot
  action take:
    send taken = snap()
  view:
    button count.toString() press=take
"#;
    fs::write(&entry, app_source).unwrap();
    fs::write(root.join("app.json"),r#"{"app":{"id":"dev.exact.shot","name":"Shot"},"rust":{"module":{"package":"reader-logic"}},"packages":["local/screen-capture"],"grants":["device.screen-capture"]}"#).unwrap();
    for testing in [false, true] {
        let package = super::super::super::compile_for(root, false, testing).unwrap();
        let (stage, plan) = package.modules.unwrap();
        assert!(stage.queries.is_some());
        super::super::verify_providers(root, &plan, &package.app, package.testing).unwrap();
        let stage_dir = tempfile::tempdir().unwrap();
        let entries =
            super::super::screen_capture_test_provider(testing, root, &plan, stage_dir.path())
                .unwrap();
        assert_eq!(entries.len(), usize::from(testing));
        let entry = if testing {
            entries["local/screen-capture"].clone()
        } else {
            root.join("modules/screen-capture/windows/app.rs")
        };
        let source = fs::read_to_string(entry.with_file_name("capture.rs")).unwrap();
        assert_eq!(source.contains("BitBlt"), !testing);
        assert_eq!(source.contains("display.png"), testing);
        let calls = package.display_calls;
        if testing {
            assert_eq!(calls["snap"], Ok(()));
            assert_eq!(calls["captureScreens"], Ok(()));
        } else {
            assert!(calls.is_empty());
        }
    }

    let conflict = app_source
        .replace("snap from", "snap, releaseScreens as captureScreens from")
        .replace(
            "  action take:",
            "  mutation freed as shape bool\n  action take:\n    send freed = captureScreens()",
        );
    fs::write(&entry, conflict).unwrap();
    let package = super::super::super::compile_for(root, false, true).unwrap();
    assert_eq!(package.display_calls["snap"], Ok(()));
    let why = package.display_calls["captureScreens"]
        .as_ref()
        .unwrap_err();
    assert!(
        why.contains("ambiguous") && why.contains("releaseScreens"),
        "{why}"
    );
    fs::write(&entry, app_source).unwrap();

    let contract = root.join("modules/screen-capture/module.contract");
    let original = fs::read_to_string(&contract).unwrap();
    fs::write(
        &contract,
        original.replace("  async releaseScreens() -> bool", ""),
    )
    .unwrap();
    let refusal = super::super::super::compile_for(root, false, true)
        .and_then(|package| {
            let (_, plan) = package.modules.unwrap();
            super::super::screen_capture_test_provider(true, root, &plan, app.path())
        })
        .unwrap_err();
    assert!(
        refusal.contains("screen-capture/module.contract"),
        "{refusal}"
    );
}
