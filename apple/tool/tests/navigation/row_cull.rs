//! A plain vertical list hides its far rows from the render tree only (LLP 1172.002 E6).
use super::{acquire_simulator, compile_swift, repo_root, run_on_sim, style_harness};
use std::{fs, process::Command};

const PROBE: &str = include_str!("RowCullProbe.swift");
// Each replacement is a Swift expression. Only the mutated build reads the fault number.
const SEEDS: &[(&str, &str, &str)] = &[
    (
        "super.isHidden && RowCull.owner(layer) == nil",
        "super.isHidden",
        "a culled row left accessibility",
    ),
    ("RowCull.release(layer)", "()", "the scene's hide was lost"),
    (
        "child.animationKeys() == nil",
        "true",
        "an animating row was hidden",
    ),
    (
        "previous != nil || !child.isHidden",
        "true",
        "a row the scene hid read as shown",
    ),
    (
        "frame.height > band.height",
        "false",
        "a far row stayed in the render tree",
    ),
    (
        "down > 1 && down > across",
        "down <= 1 || down > across",
        "a list that fits stayed culled",
    ),
    (
        "port.insetBy(dx: 0, dy: -200)",
        "port",
        "the band missed 200 pt",
    ),
    (
        "skipHiddenLayer(view)",
        "false",
        "a culled row answered its own hit",
    ),
    (
        "child.animationKeys() == nil",
        "child.animationKeys() == nil || child.bounds.height > band.height",
        "a moving section's rows were culled",
    ),
    (
        "scroll.window != nil",
        "true",
        "a list that left the window kept its rows culled",
    ),
    (
        "pictures == 0",
        "true",
        "a shared picture lost its culled rows",
    ),
    (
        "show(child)",
        "previous === self ? show(child) : ()",
        "a row moved into another list stayed culled",
    ),
    (
        "hiddenForHit(view)",
        "view.isHidden",
        "mayHit visited a culled descendant",
    ),
    (
        "down > across",
        "across <= 1",
        "26 pt of sideways overflow disabled culling",
    ),
    (
        "down > across",
        "down >= across",
        "a two-axis list stayed culled",
    ),
    (
        "scroll.contentSize.height + inset.top + inset.bottom - port.height",
        "scroll.contentSize.height - port.height",
        "vertical insets did not count toward travel",
    ),
    (
        "scroll.contentSize.width + inset.left + inset.right - port.width",
        "scroll.contentSize.width - port.width",
        "horizontal insets did not count toward travel",
    ),
    (
        "visit(view)",
        "visit(view.window ?? view)",
        "sharing paused another session",
    ),
    (
        "include(ancestor)",
        "ancestor is SessionView ? visit(ancestor) : include(ancestor)",
        "sharing paused a sibling list",
    ),
    (
        "show(child)",
        "previous?.scroll == nil ? () : show(child)",
        "a moved paint layer stayed culled",
    ),
];
const VISUAL_SEEDS: &[(&str, &str, &str)] = &[
    (
        "skipHiddenLayer(view)",
        "false",
        "a culled pass-through row accepted hits",
    ),
    (
        "!view.isHidden",
        "!view.layer.isHidden",
        "a culled pass-through row blocked focus",
    ),
    (
        "hiddenForPicture($0)",
        "$0.isHidden",
        "a viewless picture dropped culled paint",
    ),
    (
        "showForPicture(layer)",
        "()",
        "a viewless picture drew blank paint",
    ),
    (
        "view != nil && frame.height > band.height",
        "frame.height > band.height",
        "a tall picture lost its bottom border",
    ),
    (
        "releaseRowCull(layer)",
        "()",
        "a reused layer kept its cull record",
    ),
];
const REASON: &str = "sideways travel equals or exceeds vertical travel";
const PLAIN: &str = r#"
import UIKit
@main @MainActor struct Plain {
  static func main() {
    for cls in [SceneBox.self, SceneControl.self] as [UIView.Type] {
      for method in [#selector(getter: UIView.isHidden), #selector(setter: UIView.isHidden)] {
        precondition(class_getMethodImplementation(cls, method) == class_getMethodImplementation(class_getSuperclass(cls), method))
      }
    }
    print("sizes", class_getInstanceSize(SceneBox.self), class_getInstanceSize(SceneControl.self))
  }
}
"#;

#[test]
fn row_cull_leaves_only_the_render_tree_with_w1_seeds() {
    let apple = repo_root().join("apple");
    let tmp = tempfile::tempdir().unwrap();
    let stubs = tmp.path().join("Stubs.swift");
    // Replace the style harness's disposable layers with the presenter's paint pool.
    let recycle = include_str!("../../../swift/RowRecycle.swift");
    let pool = &recycle[recycle.find("private final class RecyclePool").unwrap()
        ..recycle.find("  private func resetRecycledCommon").unwrap()];
    let methods = &recycle[recycle.find("  func poolRemovedLayer").unwrap()
        ..recycle.find("  func canPairView").unwrap()];
    let plain_harness = style_harness::source().replacen("@main\n", "", 1);
    let mut harness = plain_harness.clone();
    harness.replace_range(
        harness.find("  func takePooledLayer").unwrap()..harness.find("  func frameLayer").unwrap(),
        "  var recyclePool: AnyObject?\n  func canPoolLayer(_: CALayer) -> Bool { true }\n",
    );

    let style = fs::read_to_string(apple.join("swift/Style.swift")).unwrap();
    let cull = fs::read_to_string(apple.join("row-cull/RowCull.swift")).unwrap();
    // Use the sheet's picture source without presenting a sheet.
    let share = include_str!("../../../swift/Share.swift");
    let pictures = &share[share.find("@MainActor private func shareLayer").unwrap()
        ..share.find("extension AppleShareDecoder.Request").unwrap()];
    let mut pictures = format!("{pictures}\n{pool}{methods}}}\n");
    for hook in [
        "resetRowPlacement",
        "resetPooledLayerMotion",
        "cancelFoldPaintTree",
        "releaseRowCull",
    ] {
        let prefix = format!("private func {hook}(");
        let stub = recycle.lines().find(|s| s.contains(&prefix)).unwrap();
        pictures += &format!("{stub}\n");
    }
    let pictures = pictures.as_str();
    let parts = include_str!("../../../swift/ShareRequest.swift");
    let parts = &parts[parts.find("extension Snapshot {").unwrap()..];
    let paint = include_str!("../../../appearance/SessionAppearance.swift")
        .lines()
        .find(|line| line.contains("func shareLayer("))
        .unwrap();
    let appearance = include_str!("../../../swift/NativeAppearance.swift");
    let build = |name: &str, style: &str, cull: Option<&str>, visual: Option<(&str, &str)>| {
        let s = tmp.path().join("Style.swift");
        let c = tmp.path().join("RowCull.swift");
        let probe = tmp.path().join("Probe.swift");
        let mut files = vec![
            s.clone(),
            stubs.clone(),
            probe.clone(),
            apple.join("clipboard/MountedPicture.swift"),
            apple.join("development/Visibility.swift"),
            apple.join("controls/ControlLabel.swift"),
            apple.join("swift/Snap.swift"),
            apple.join("swift/Reveal.swift"),
            apple.join("reveal/RevealOffset.swift"),
        ];
        fs::write(&s, style).unwrap();
        let mut flags = vec!["BOX_PAINT", "NAV_CHROME", "VIEWPORT", "SCROLL"];
        let mut source = format!("let rowCullDevelopment = true\n{PROBE}");
        if let Some((appearance, pictures)) = visual {
            fs::write(&stubs, &harness).unwrap();
            flags.push("VISUAL_STYLE");
            let native = tmp.path().join("NativeAppearance.swift");
            fs::write(&native, format!("{appearance}\n{paint}")).unwrap();
            files.extend([native, apple.join("swift/TakeFocus.swift")]);
            source += &format!("\n{pictures}\n{parts}");
        } else {
            fs::write(&stubs, &plain_harness).unwrap();
        }
        if let Some(cull) = cull {
            fs::write(&c, cull).unwrap();
            files.extend([c, apple.join("row-cull/Hooks.swift")]);
            fs::write(probe, source).unwrap();
        } else {
            fs::write(probe, PLAIN).unwrap();
        }
        let bin = tmp.path().join(name);
        compile_swift(
            &files.iter().map(|p| p.as_path()).collect::<Vec<_>>(),
            &flags,
            &bin,
        );
        bin
    };
    let plain = build("plain", &style, None, None);
    let clean = build("row_cull", &style, Some(&cull), None);
    let visual = build("visual", &style, Some(&cull), Some((appearance, pictures)));
    let seeded = |name, seeds: &[(&str, &str, &str)], visual: bool| {
        let mut style = style.clone();
        let mut cull = cull.clone();
        let mut pictures = pictures.to_owned();
        let mut appearance = appearance.to_owned();
        for (i, &(anchor, fault, _)) in seeds.iter().enumerate() {
            let choice = format!("(fault == {i} ? {fault} : ({anchor}))");
            let source = [&mut appearance, &mut pictures, &mut style, &mut cull]
                .into_iter()
                .find(|source| source.contains(anchor))
                .unwrap_or_else(|| panic!("missing seed anchor {anchor}"));
            *source = source.replace(anchor, &choice);
        }
        let cull = cull.replace("explained = true", "explained = fault != -1");
        let cull = format!("let fault = Int(CommandLine.arguments[1])!\n{cull}");
        build(
            name,
            &style,
            Some(&cull),
            visual.then_some((&appearance, &pictures)),
        )
    };
    let visual_seeded = seeded("visual_seeded", VISUAL_SEEDS, true);
    let seeded = seeded("seeded", SEEDS, false);
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let off = run_on_sim(&sim, &plain);
    assert!(
        off.status.success(),
        "{}",
        String::from_utf8_lossy(&off.stderr)
    );
    for bin in [&clean, &visual] {
        let out = run_on_sim(&sim, bin);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("ROW_CULL_PASSED"),
            "{stderr}"
        );
        assert_eq!(
            stdout.lines().next(),
            String::from_utf8_lossy(&off.stdout).lines().next()
        );
        eprintln!("{stdout}");
        assert_eq!(stderr.matches(REASON).count(), 1, "{stderr}");
    }
    let run = |bin: &std::path::Path, fault: &str| {
        Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(bin)
            .arg(fault)
            .output()
            .unwrap()
    };
    let repeated = run(&seeded, "-1");
    assert!(
        repeated.status.success()
            && String::from_utf8_lossy(&repeated.stderr)
                .matches(REASON)
                .count()
                > 1,
        "{}",
        String::from_utf8_lossy(&repeated.stderr)
    );
    for (bin, seeds) in [(&seeded, SEEDS), (&visual_seeded, VISUAL_SEEDS)] {
        for (i, &(_, _, expected)) in seeds.iter().enumerate() {
            let out = run(bin, &i.to_string());
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                !out.status.success() && stderr.contains(expected),
                "seed ({expected}): {stderr}"
            );
            eprintln!("refused: {expected}");
        }
    }
}
