use exact_macos::build::{emit_links, select_for_plan};
use exact_macos::MacosAppConfig;

#[test]
fn macos_links_announcements_only_for_live_regions() {
    let config = MacosAppConfig::defaults_for("Regions");
    for (attribute, live) in [
        ("aria-live=\"polite\"", true),
        ("role=\"alert\"", true),
        ("role=\"status\"", true),
        ("role=\"group\"", false),
        ("", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    box {attribute}:\n      text \"Saved\"\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let swift = emit_links(&selected).1;
        assert_eq!(
            swift.contains(".announcementRequested"),
            live,
            "{attribute}"
        );
    }
}

#[test]
fn macos_links_the_first_voiceover_target_only_for_a_marked_element() {
    let config = MacosAppConfig::defaults_for("Review");
    for (mark, linked) in [
        ("-exact-accessibility-default-focus=true", true),
        ("", false),
    ] {
        let source = format!("component App:\n  view:\n    text \"Question\" {mark}\n");
        let plan = contract::compile(&source).unwrap();
        let swift = emit_links(&select_for_plan(&plan, &config, true)).1;
        assert_eq!(swift.contains(".layoutChanged"), linked, "{mark}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn voiceover_announces_visible_changes_in_reading_order() {
    use exact_scene::state::{LIVEASSERTIVE, LIVEOFF, LIVEPOLITE};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    let masks = format!(
        "let macLivePoliteMask: UInt32 = {LIVEPOLITE}, macLiveAssertiveMask: UInt32 = {LIVEASSERTIVE}, macLiveOffMask: UInt32 = {LIVEOFF}"
    );
    std::fs::write(
        &source,
        [
            &masks,
            include_str!("../swift/LiveRegions.swift"),
            include_str!("LiveRegions.swift"),
        ]
        .join("\n"),
    )
    .unwrap();
    let result = std::process::Command::new("xcrun")
        .arg("swift")
        .arg(source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
