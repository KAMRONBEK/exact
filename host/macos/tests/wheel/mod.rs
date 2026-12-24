use super::{exercise_window, workspace_root};
use std::path::Path;

#[test]
#[ignore = "turns a mouse wheel over a scroll view in an offscreen AppKit window"]
fn line_wheel_moves_and_reports_points() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/wheel"),
        &workspace_root().join("target/macos-line-wheel"),
        "WheelLine",
        include_str!("Window.swift"),
        false,
    );
}
