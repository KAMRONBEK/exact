use super::android_open_url;
use std::path::Path;

#[test]
fn origins_and_canvas_elements_cannot_request_the_hybrid_url_bridge() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello");
    for (command, key) in [
        ("openURL(\"app-settings:\")", "command.openURL"),
        ("share(text=\"Hi\")", "command.share"),
    ] {
        let source = format!(
            r#"component App:
  action go:
    {command}
  view:
    column:
      button press=go:
        text "Go"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let canvas = contract::compile(&format!(
            "{source}      canvas surface=rectangle(20) width=40 height=32\n"
        ))
        .unwrap();
        assert_eq!(android_open_url(&plan, &app, false).unwrap(), Some(vec![]));
        assert_eq!(android_open_url(&plan, &app, true).unwrap_err().0, key);
        assert_eq!(android_open_url(&canvas, &app, false).unwrap_err().0, key);
    }
}

#[test]
fn android_canvas_links_select_frame_commands_and_refuse_open_url_and_share_without_the_bridge() {
    let canvas = Some(super::NativeTarget {
        host: exact_core_plan::AdmissionHost::AndroidCanvas,
        scene_admission: None,
    });
    let emit = |body: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 0\n  action go:\n    {body}\n  view:\n    column:\n      iframe id=\"tab\" src=\"data:text/html,Hi\" height=100\n      button \"Open\" press=go\n"
        ))
        .unwrap();
        super::emit_for(&plan, false, false, false, canvas, false, false).map(|(links, _)| links)
    };
    // The same button and action without a command emits, so only the command decides.
    let drain = |links: &str| {
        let mask = links
            .lines()
            .find_map(|line| line.trim().strip_prefix("property_mask: "))
            .unwrap()
            .trim_end_matches(',')
            .parse::<u32>()
            .unwrap();
        mask & exact_core_plan::HOST_COMMANDS != 0
    };
    assert!(!drain(&emit("n = n + 1").unwrap()));
    for command in [
        r#"reload("tab")"#,
        r#"navigate("tab", "https://example.com/")"#,
        r#"traverseHistory("tab", -1)"#,
        r#"stopLoading("tab")"#,
    ] {
        assert!(drain(&emit(command).unwrap()), "{command}");
    }
    for command in ["openURL(\"https://example.com\")", "share(text=\"Hi\")"] {
        let links = emit(command);
        if exact_core_plan::ANDROID_URL_BRIDGE {
            assert!(drain(&links.unwrap()), "{command}");
        } else {
            let reason = links.unwrap_err();
            assert!(reason.contains("exact_android_open_url"), "{reason}");
        }
    }
}
