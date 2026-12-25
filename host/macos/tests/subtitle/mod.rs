use super::{exercise_window, workspace_root};
use std::path::Path;
use std::process::Command;

#[test]
#[ignore = "reads the title bar subtitle across pages and a sheet in an offscreen AppKit window"]
fn a_header_subtitle_follows_the_page_in_front() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/subtitle"),
        &workspace_root().join("target/macos-subtitle"),
        "StudyDeck",
        include_str!("SubtitleWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "opens an offscreen release AppKit window with a route sheet"]
fn a_header_subtitle_shows_without_navigation_chrome() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/subtitle/plain"),
        &workspace_root().join("target/macos-subtitle-plain"),
        "StudyCards",
        include_str!("PlainWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "presses header buttons in the toolbars of an offscreen AppKit window and its sheet"]
fn header_buttons_show_without_navigation_chrome() {
    let out = workspace_root().join("target/macos-header-controls");
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/subtitle/controls"),
        &out,
        "StudyBar",
        include_str!("ControlsWindow.swift"),
        false,
    );
    // The app opens windows, but none by its name, so it stores no frame.
    let nm = Command::new("/usr/bin/nm")
        .arg("-u")
        .arg(out.join("StudyBar.app/Contents/MacOS/StudyBar"))
        .output()
        .unwrap();
    let symbols = String::from_utf8(nm.stdout).unwrap();
    assert!(
        nm.status.success() && symbols.contains("_NSAccessibilityButtonRole"),
        "{symbols}"
    );
    assert!(!symbols.contains("_NSStringFromRect") && !symbols.contains("_NSRectFromString"));
}
