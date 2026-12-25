#![cfg(target_os = "macos")]

use exact_apple_tool::build::{self, Options};
use std::fs;

fn compile_contract(name: &str, source: &str) -> exact_apple_tool::Result<()> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let app_dir = tmp.path().join(name);
    fs::create_dir_all(&app_dir).map_err(|e| e.to_string())?;
    let contract_path = app_dir.join("app.contract");
    fs::write(&contract_path, source).map_err(|e| e.to_string())?;
    build::compile_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        &contract_path,
    )
}

#[test]
fn ios_box_shadow_only_compiles() {
    compile_contract(
        "box-shadow-only",
        r##"component App:
  view:
    column width=200 height=120 border-radius=12 background-color="#ffffff" box-shadow="0 2px 6px rgba(0, 0, 0, 0.2), 0 8px 20px rgba(0, 0, 0, 0.12), inset 0 1px 2px rgba(0, 0, 0, 0.1)":
      text "Shadow"
"##,
    )
    .expect("box-shadow-only iOS app must compile");
}

#[test]
fn ios_box_shadow_with_translate_compiles() {
    compile_contract(
        "box-shadow-and-translate",
        r##"component App:
  state offset = 12
  view:
    column width=200 height=120 border-radius=12 background-color="#ffffff" translate=`${offset}px 4px` box-shadow="0 2px 6px rgba(0, 0, 0, 0.2), 0 8px 20px rgba(0, 0, 0, 0.12), inset 0 1px 2px rgba(0, 0, 0, 0.1)":
      text "Shadow + Translate"
"##,
    )
    .expect("box-shadow + translate iOS app must compile");
}

#[test]
fn ios_translate_without_box_shadow_compiles() {
    compile_contract(
        "translate-only",
        r##"component App:
  state offset = 12
  view:
    column width=200 height=120 background-color="#ffffff" translate=`${offset}px 4px`:
      text "Translate"
"##,
    )
    .expect("translate-only iOS app must compile");
}

#[test]
fn ios_scale_without_translation_compiles() {
    compile_contract(
        "scale-only",
        r#"component App
  state zoom = 2
  view
    column scale=zoom width=80 height=40
      text "Scaled"
"#,
    )
    .unwrap();
}

#[cfg(target_os = "macos")]
fn shadow_geometry(host: &str, style: &str) -> String {
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source.find(start).unwrap();
        &source[from..from + source[from..].find(end).unwrap()]
    }
    let dir = tempfile::tempdir().unwrap();
    let helpers = [
        between(style, "typealias Radii", "\n"),
        between(style, "func radiusScale(", "\n}\n"),
        between(style, "func roundedBoxPath(", "\n}\n"),
    ];
    let shadow = between(host, "  static func path(", "\n}\n");
    let lib = dir.path().join("Geometry.swift");
    let text = format!(
        "import UIKit\n{}\n{}\n}}\n{}\n}}\nenum BoxShadowHost {{\n{shadow}\n}}\n",
        helpers[0], helpers[1], helpers[2]
    );
    std::fs::write(&lib, text).unwrap();
    let sdk = String::from_utf8(
        std::process::Command::new("xcrun")
            .args(["--sdk", "macosx", "--show-sdk-path"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let ios = std::path::Path::new(sdk.trim()).join("System/iOSSupport");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let bin = dir.path().join("geometry");
    let status = std::process::Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-sdk", sdk.trim(), "-target"])
        .arg(format!("{arch}-apple-ios17.0-macabi"))
        .arg("-Fsystem")
        .arg(ios.join("System/Library/Frameworks"))
        .arg("-L")
        .arg(ios.join("usr/lib"))
        .arg(&lib)
        .arg(exact_apple_tool::root().join("apple/tool/tests/BoxShadowGeometry.swift"))
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(status.success());
    let out = std::process::Command::new(bin).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Each corner keeps its own radius, spread tapers small radii, and an inset leaves the
/// padding box shrunk by its spread (CSS Backgrounds 3 §7.1.1, LLP 1258.003 D2).
#[cfg(target_os = "macos")]
#[test]
fn seeded_box_shadow_corners_follow_css() {
    let host = include_str!("../../shadow/BoxShadowHost.swift");
    let style = include_str!("../../swift/Style.swift");
    let output = shadow_geometry(host, style);
    assert!(output.contains("box-shadow-geometry-ok"), "{output}");
    for (from, to, failure) in [
        (
            "r + s * (1 + pow(r / s - 1, 3))",
            "r == 0 ? 0 : r + s",
            "small radius grew by the whole spread",
        ),
        (
            "r.map { (spread($0.0 * fit, s), spread($0.1 * fit, s)) }",
            "r.map { _ in (spread(r[0].0 * fit, s), spread(r[0].1 * fit, s)) }",
            "square corner rounded",
        ),
        (
            "let s = inset ? -amount : amount",
            "let s = amount",
            "hole edge",
        ),
        (
            "let fit = radiusScale(r, size.width, size.height)",
            "let fit: CGFloat = 1",
            "fit before spread",
        ),
    ] {
        let seeded = host.replace(from, to);
        assert_ne!(seeded, host, "{from}");
        let out = shadow_geometry(&seeded, style);
        assert!(out.contains(failure), "{from}: {out}");
    }
}
