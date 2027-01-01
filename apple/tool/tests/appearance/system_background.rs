#![cfg(target_os = "macos")]

use super::solid_direct_corner_radius::{compile_scene_with_defines, BOX_HOST};
use exact_apple_tool::root;
use std::{fs, process::Command};

#[test]
fn a_system_background_follows_the_contrast_and_refuses_the_seed() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let wire = temp.path().join("ExglWire.swift");
    fs::write(&wire, exact_scene::EXGL_SWIFT).unwrap();
    let source = include_str!("../../../swift/Style.swift");
    let glyph = include_str!("../../../swift/GlyphTextView.swift");
    let no_box = source.replacen("    resolveSystemBackground(self, &p)\n", "", 1);
    let no_ink = glyph.replacen(
        "systemPair(host, ink.light, ink.dark)",
        "(ink.light, ink.dark)",
        1,
    );
    assert_ne!(no_box, source);
    assert_ne!(no_ink, glyph);
    for (name, style, runs) in [
        ("followed", source, glyph),
        ("box", &no_box, glyph),
        ("ink", source, &no_ink),
    ] {
        let path = temp.path().join("Style.swift");
        fs::write(&path, style).unwrap();
        fs::write(
            &harness,
            [
                BOX_HOST,
                runs,
                include_str!("../../../controls/TextControl.swift"),
                include_str!("../../../swift/Control.swift"),
                include_str!("../../../swift/Button.swift"),
                include_str!("../../../swift/ButtonCaption.swift"),
                include_str!("../../../glass/ButtonConfiguration.swift"),
                include_str!("../../../glass/ButtonSubtitle.swift"),
                include_str!("../../../fonts/InlinePill.swift"),
                include_str!("../../../colours/PlatformPaint.swift"),
                include_str!("../../../colours/DetailPaint.swift"),
                include_str!("../../../colours/UIKitPaint.swift"),
                include_str!("../../../colours/ScopedTint.swift"),
                include_str!("../../../swift/ChromeBadge.swift"),
                include_str!("SystemBackgroundProbe.swift"),
            ]
            .join("\n"),
        )
        .unwrap();
        let bin = temp.path().join(name);
        compile_scene_with_defines(
            &[
                &path,
                &wire,
                &root().join("apple/fonts/PillShape.swift"),
                &root().join("apple/swift/TextSelectionLayout.swift"),
                &harness,
                &root().join("apple/selection/GlyphInks.swift"),
                &root().join("apple/selection/GlyphLayout.swift"),
                &root().join("apple/accent/SystemBackground.swift"),
            ],
            &bin,
            true,
            true,
            &["TIER2", "HREFS"],
        );
        let run = Command::new(bin).output().unwrap();
        let error = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.success(), name == "followed", "{name}: {error}");
        if name == "ink" {
            assert!(error.contains("stale run"), "{error}");
        }
    }
}
