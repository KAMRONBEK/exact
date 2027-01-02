use super::{probe_texts, run_with_probe_and_script, Path};

pub(super) fn check_script(out: &Path, home: &Path) {
    // Each step depends on the preceding local turn, including the app reply to Tab.
    let probe = run_with_probe_and_script(
        &out.join("MailBench.app/Contents/MacOS/MailBench"),
        &home.join("script.json"),
        Some(concat!(
            "key:Tab:48;key:j:38;key:s:1;range:batch:50;",
            "wait-for:count:1000;contextmenu:count;contextmenu:secondary;contextmenu:batch-info"
        )),
    );
    // Only the count has no handler. The parent of secondary listens without showing a menu.
    assert_eq!(
        probe["script"]["missed"],
        serde_json::json!(["contextmenu:count"])
    );
    assert_eq!(probe["script"]["steps"], 7);
    assert_eq!(
        probe["last_context_menu"],
        serde_json::json!([
            "Archive 197",
            "Select thread",
            "Archive",
            "Archive",
            "Rename folder",
            "Delete"
        ])
    );
    let texts = probe_texts(&probe);
    for text in ["Updates", "Thread 50001", "later unread 50"] {
        assert!(texts.contains(&text), "missing {text}");
    }
}

#[test]
#[ignore = "builds the uniform mailbox and requests a menu through its text"]
fn a_context_menu_on_text_drawn_by_the_uniform_renderer() {
    use super::{build_app, fs, release_in, workspace_root};
    let ws = workspace_root();
    let source = ws.join("host/macos/tests/mail");
    let app = tempfile::tempdir().unwrap();
    fs::create_dir(app.path().join("assets")).unwrap();
    for file in ["app.contract", "store.rs", "assets/sender.png"] {
        fs::copy(source.join(file), app.path().join(file)).unwrap();
    }
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!("app.json")).unwrap();
    manifest["renderer"] = "uniform".into();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let out = ws.join("target/macos-uniform-mail-probe");
    build_app(app.path(), &release_in(out.clone())).unwrap();
    check_script(&out, app.path());
}
