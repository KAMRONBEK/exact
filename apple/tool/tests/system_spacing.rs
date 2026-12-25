//! The distances of `-exact-system` against SwiftUI's own (`exact_schema::spacing`).
#![cfg(target_os = "macos")]

use exact_schema::metrics::{column_index, Column};
use exact_schema::spacing::{Edge, Face, BETWEEN_BOXES, IOS, MACOS, PADDING};
use exact_schema::TEXT_STYLES;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn probe(directory: &Path, sdk: &str, target: &str) -> PathBuf {
    let binary = directory.join("Spacing");
    let arch = std::env::consts::ARCH.replace("aarch64", "arm64");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/system_spacing/Probe.swift");
    let compiled = Command::new("xcrun")
        .args(["--sdk", sdk, "swiftc", "-parse-as-library", "-target"])
        .arg(format!("{arch}-apple-{target}"))
        .arg(source)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&compiled.stderr);
    assert!(compiled.status.success(), "{errors}");
    binary
}

/// Every line of the probe, `CATEGORY SCALE NAME A B C HEIGHT`, against the table. The answer is the
/// number of lines and the first differences.
fn compare(printed: &str, face: Face, column: Column) -> (usize, Vec<String>) {
    // SwiftUI can ask a layout for its size more than once.
    let lines: BTreeSet<&str> = printed.lines().collect();
    let mut wrong = Vec::new();
    for line in &lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [category, scale, name, swiftui @ ..] = &words[..] else {
            panic!("{line}");
        };
        let scale: f32 = scale.parse().unwrap();
        // The ramp starts with the Mac's body size. The twelve of iOS follow it.
        let category: usize = category.parse().unwrap();
        let body = category + usize::from(column == Column::Ios);
        let edge = |name: &str| match TEXT_STYLES.iter().find(|s| s.name == name) {
            Some(style) => {
                let size = style.sizes[body];
                let line = match column {
                    Column::Ios => Some(style.ios_pitches[body]),
                    _ => style.leadings[column_index(column)].map(|ratio| ratio * size),
                };
                Edge::Text {
                    size,
                    line,
                    laid: line,
                }
            }
            None => Edge::Text {
                size: name.parse().unwrap(),
                line: None,
                laid: None,
            },
        };
        let exact = match *name {
            "box" => [BETWEEN_BOXES, BETWEEN_BOXES, 0., 0.],
            "padding" => [PADDING as f32, 0., 0., 0.],
            name => {
                let text = edge(name);
                // On macOS a text style never gives the line box of another size.
                let height = match text {
                    Edge::Text { size, line, .. } if line.is_some() || column == Column::Ios => {
                        face.text_height(size, scale)
                    }
                    _ => swiftui[3].parse().unwrap(),
                };
                [
                    face.distance(Edge::Box, text, scale),
                    face.distance(text, Edge::Box, scale),
                    face.distance(edge("large-title"), text, scale),
                    height,
                ]
            }
        };
        let same = swiftui
            .iter()
            .zip(exact)
            .all(|(swiftui, exact)| (swiftui.parse::<f32>().unwrap() - exact).abs() < 0.001);
        if !same {
            wrong.push(format!("{line}, and the table has {exact:?}"));
        }
    }
    (lines.len(), wrong)
}

#[test]
fn the_mac_table_is_what_swiftui_does() {
    let directory = tempfile::tempdir().unwrap();
    let binary = probe(directory.path(), "macosx", "macos26.0");
    let printed = Command::new(binary).output().unwrap().stdout;
    let printed = String::from_utf8(printed).unwrap();
    assert_eq!(compare(&printed, MACOS, Column::Mac), (39, vec![]));
    // The iPhone's font has other extents.
    assert!(!compare(&printed, IOS, Column::Mac).1.is_empty());
}

#[test]
#[ignore = "requires an iOS simulator"]
fn the_ios_table_is_what_swiftui_does_at_every_text_size() {
    use exact_apple_tool::simulator::{simctl, Simulator};
    let directory = tempfile::tempdir().unwrap();
    let binary = probe(directory.path(), "iphonesimulator", "ios26.0-simulator");
    let device = Simulator::fresh_named("system-spacing").unwrap();
    let printed = simctl(&["spawn", &device.id, binary.to_str().unwrap()]).unwrap();
    assert_eq!(compare(&printed, IOS, Column::Ios), (12 * 58, vec![]));
}

/// The table needs the display's scale, and each kind of build opens its session another way.
#[test]
#[ignore = "builds three iOS apps and requires a simulator"]
fn an_ios_app_stands_its_boxes_apart_as_swiftui_does() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build, root, simulator::Simulator};
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    std::fs::copy(
        root().join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(
        &source,
        r#"component App:
  view:
    column gap="-exact-system" padding="-exact-system" align-items="start":
      view width=96 height=96
      text "Headline" font-size="-exact-headline"
      text "Caption" font-size="-exact-caption1"
      view width=96 height=30
"#,
    )
    .unwrap();
    let release = || build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    build::prebuild_resident()?;
    let out = app.path().join("resident");
    let resident = build::build_resident_from("system-spacing-resident", &out, &source)?;
    let archive = build::build_app_from(release(), "system-spacing", &source)?;
    let core = build::build_app_core_from(release(), "system-spacing-core", &source)?;
    let mut device = Simulator::fresh_named("system-spacing-app")?;
    for (name, product) in [
        ("resident", &*resident),
        ("archive", &archive),
        ("core", &core),
    ] {
        device.install(product)?;
        let (tree, pid) = device.launch(product, &format!("spacing-{name}.json"), &[])?;
        device.stop(pid)?;
        let frame = |height: f64| -> Vec<f64> {
            let nodes = tree["sessions"][0]["nodes"].as_array().unwrap();
            let frames = nodes.iter().map(|node| {
                let frame = node["sceneFrame"].as_array().unwrap();
                frame.iter().map(|v| v.as_f64().unwrap()).collect()
            });
            let is = |f: &Vec<f64>| f[2] == 96. && f[3] == height;
            frames.into_iter().find(is).unwrap()
        };
        let (upper, lower) = (frame(96.), frame(30.));
        assert_eq!(upper[0], 16., "{name}: padding");
        // The distances 6.434, 2 and 7.532, and SwiftUI's text heights 20.333 and 14.333.
        let apart = lower[1] - upper[1] - upper[3];
        assert!((apart - 50.632).abs() < 0.1, "{name}: {apart}");
    }
    device.delete()
}
