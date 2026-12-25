//! Exercise the UIKit button, menu and trait updates without booting a simulator.
#![cfg(target_os = "macos")]

use std::{fs, path::Path, process::Command};

#[test]
fn select_uses_the_native_popup_and_resets_on_reuse() {
    probe(
        "swift/Select.swift",
        "select/Probe.swift",
        &["--fixed", "--live"],
    );
}

#[test]
fn list_selection_reuses_cells_and_posts_once_per_row_crossing() {
    probe(
        "list-selection/ListSelection.swift",
        "list/Cells.swift",
        &["--list"],
    );
}

fn probe(source: &str, test: &str, modes: &[&str]) {
    let apple = exact_apple_tool::root().join("apple");
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("SelectProbe");
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    assert!(sdk.status.success());
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let ios = Path::new(sdk.trim()).join("System/iOSSupport");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let header = dir.path().join("Scene.h");
    let scene = dir.path().join("Scene.swift");
    fs::write(&header, exact_scene::NATIVE_C_HEADER).unwrap();
    fs::write(
        &scene,
        [exact_scene::NATIVE_SWIFT, exact_scene::ACCESSIBILITY_SWIFT].concat(),
    )
    .unwrap();
    let build = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-parse-as-library",
            "-target",
            &format!("{arch}-apple-ios17.0-macabi"),
        ])
        .arg("-Fsystem")
        .arg(ios.join("System/Library/Frameworks"))
        .arg("-L")
        .arg(ios.join("usr/lib"))
        .arg("-import-objc-header")
        .arg(header)
        .arg(scene)
        .arg(apple.join(source))
        .arg(apple.join("tool/tests").join(test))
        .arg("-o")
        .arg(&probe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for mode in modes {
        let run = Command::new(&probe).arg(mode).output().unwrap();
        assert!(
            run.status.success(),
            "{mode}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
