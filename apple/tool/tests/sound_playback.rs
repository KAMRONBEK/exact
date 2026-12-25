//! The Apple sound player renders scheduled clips without a device (LLP 1096 D8).
#![cfg(target_os = "macos")]

use std::process::Command;

fn render(target: &str, flags: &[String]) {
    let apple = exact_apple_tool::root().join("apple");
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("render");
    let built = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "5",
            "-parse-as-library",
            "-warnings-as-errors",
            "-target",
            target,
        ])
        .args(flags)
        .arg(apple.join("sound/SoundPlayer.swift"))
        .arg(apple.join("tool/tests/sound/Render.swift"))
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    let run = Command::new(bin).arg(tmp.path()).output().unwrap();
    let output = [run.stdout, run.stderr].concat();
    let output = String::from_utf8_lossy(&output);
    assert!(run.status.success(), "{output}");
}

#[test]
fn scheduled_sounds_keep_time_pitch_and_silence() {
    render("arm64-apple-macos15.0", &[]);
}

/// Mac Catalyst compiles the iOS half and runs it here, with its audio session and notifications.
#[test]
fn a_lost_output_stays_lost_until_it_returns_or_a_new_sound() {
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let ios = format!("{}/System/iOSSupport", sdk.trim());
    render(
        "arm64-apple-ios18.0-macabi",
        &[
            "-Fsystem".into(),
            format!("{ios}/System/Library/Frameworks"),
            format!("-I{ios}/usr/lib/swift"),
            format!("-L{ios}/usr/lib/swift"),
        ],
    );
}
