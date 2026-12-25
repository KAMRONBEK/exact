#![cfg(target_os = "macos")]
//! Radial and layered backgrounds, drawn by the Core Animation layers both Apple hosts use.
use exact_apple_tool::root;
use std::{fs, process::Command};

#[test]
fn layers_match_css_colours_and_clip_through_a_resize() {
    let dir = tempfile::tempdir().unwrap();
    let (header, swift) = exact_scene::ADMISSION_HEADERS[0];
    fs::write(dir.path().join("Scene.h"), header).unwrap();
    fs::write(dir.path().join("Scene.swift"), swift).unwrap();
    let reader = fs::read_to_string(root().join("apple/gradient/BackgroundLayers.swift")).unwrap();
    let cases = [
        ("", "", ""),
        (
            "row.radial & 1 == 0",
            "true",
            "100x60 colours, 160x60 colours",
        ),
        (
            "layer.frame = bottom.bounds",
            "",
            "100x60 colours, 160x60 colours",
        ),
        (
            "layer.aim(source.start_x, source.start_y, source.end_x, source.end_y)",
            "",
            "100x60 colours, 160x60 colours",
        ),
        (
            "layer.cornerRadius = bottom.cornerRadius",
            "",
            "100x60 corner, 160x60 corner",
        ),
        ("layers.count > count", "layers.count > 1", "leftover"),
        (
            "min(Int(row.above_count), room)",
            "Int(row.above_count)",
            "count",
        ),
    ];
    std::thread::scope(|scope| {
        for (i, (from, to, failures)) in cases.into_iter().enumerate() {
            let (dir, reader) = (dir.path(), &reader);
            scope.spawn(move || {
                assert!(reader.contains(from));
                let case = dir.join(i.to_string());
                fs::create_dir(&case).unwrap();
                fs::write(
                    case.join("BackgroundLayers.swift"),
                    reader.replace(from, to),
                )
                .unwrap();
                fs::copy(
                    root().join("apple/tool/tests/BackgroundLayers.swift"),
                    case.join("main.swift"),
                )
                .unwrap();
                let built = Command::new("xcrun")
                    .args(["swiftc", "-swift-version", "5", "-Xcc"])
                    .arg("-DEXACT_BACKGROUND_LAYERS")
                    .args(["-import-objc-header", "../Scene.h", "../Scene.swift"])
                    .arg(root().join("apple/gradient/NativeGradient.swift"))
                    .args(["BackgroundLayers.swift", "main.swift", "-o", "draw"])
                    .current_dir(&case)
                    .output()
                    .unwrap();
                let errors = String::from_utf8_lossy(&built.stderr);
                assert!(built.status.success(), "{errors}");
                let drawn = Command::new(case.join("draw")).output().unwrap();
                assert!(drawn.status.success());
                assert_eq!(
                    String::from_utf8_lossy(&drawn.stdout).trim(),
                    failures,
                    "{from}"
                );
            });
        }
    });
}
