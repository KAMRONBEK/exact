#![cfg(target_os = "macos")]

//! Simulator regression checks for published-layout animation joins, real paint carriers
//! (`Style.swift`, `BoxShadowHost.swift`, `UIKitGradient.swift`, generated `frameLayer`),
//! retained navigation/split/inspector/search containers, `placedViewport`, and
//! `ApplierTake.swift` acknowledgement re-entry (`LLP 1245.000`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "navigation/applier_helpers.rs"]
mod applier_helpers;
#[path = "support/own_simulator.rs"]
mod own_simulator;

use own_simulator::{acquire_simulator, SimulatorLease};

fn sim_sdk() -> String {
    let out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --sdk iphonesimulator --show-sdk-path");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

fn run_on_sim(sim: &SimulatorLease, bin: &Path) -> std::process::Output {
    Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .output()
        .expect("simctl spawn")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn compile_swift(sdk: &str, triple: &str, files: &[&Path], defines: &[&str], out: &Path) {
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-parse-as-library",
        "-sdk",
        sdk,
        "-target",
        triple,
        "-swift-version",
        "5",
    ]);
    for flag in defines {
        cmd.args(["-D", flag]);
    }
    cmd.args(files).arg("-o").arg(out);
    let result = cmd.output().expect("run swiftc");
    assert!(
        result.status.success(),
        "swiftc failed for {out:?}:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn join_layout_slice() -> String {
    let viewport = include_str!("../../swift/Viewport.swift");
    let (_, joins) = viewport
        .split_once("// A retained frame moves with")
        .unwrap();
    let (joins, _) = joins.split_once("\nextension SessionView").unwrap();
    format!("import UIKit\n// A retained frame moves with{joins}\n")
}

fn generated_frame_layer_hook() -> String {
    format!(
        "import QuartzCore\nimport UIKit\nextension SessionView {{\n{}}}\n",
        exact_apple_tool::build::frame_layer_hook(true, true)
    )
}

#[test]
fn layers_without_views_join_a_published_layout() {
    for (viewport, transform) in [(false, false), (false, true), (true, false), (true, true)] {
        let frame = exact_apple_tool::build::frame_layer_hook(viewport, transform);
        let joins = frame
            .matches("joinLayout(self, l, [\"position\", \"bounds\"]) { ")
            .count();
        assert_eq!(joins, usize::from(viewport) * (1 + usize::from(transform)));
        if transform {
            assert!(frame.contains("if l.bounds.size != f.size || l.position != c"));
        }
    }
}

#[test]
fn layout_join_verifies_real_paint_containers_and_ack_reentry() {
    let root = repo_root();
    let sdk = sim_sdk();
    let triple = sim_target();
    let tmp = tempfile::tempdir().unwrap();

    let join_path = tmp.path().join("JoinLayout.swift");
    fs::write(&join_path, join_layout_slice()).unwrap();
    let clock = root.join("apple/tool/tests/navigation/FoldClock.swift");

    // 1. Real paint carriers probe (Style + BoxShadowHost + ShadowWire + NativeGradient + UIKitGradient + generated frameLayer).
    let shadow_wire = tmp.path().join("ShadowWire.swift");
    fs::write(&shadow_wire, exact_scene::SHADOW_SWIFT).unwrap();
    let frame_hook_src = generated_frame_layer_hook();
    let frame_hook_path = tmp.path().join("FrameLayerHook.swift");
    fs::write(&frame_hook_path, &frame_hook_src).unwrap();
    let style_path = root.join("apple/swift/Style.swift");
    let shadow_path = root.join("apple/shadow/BoxShadowHost.swift");
    let alpha_shadow_path = root.join("apple/shadow/AlphaShadows.swift");
    let native_grad_path = root.join("apple/gradient/NativeGradient.swift");
    let uikit_grad_path = root.join("apple/gradient/UIKitGradient.swift");
    let paint_probe = root.join("apple/tool/tests/navigation/LayoutJoinPaintProbe.swift");

    let paint_bin = tmp.path().join("paint_join");
    compile_swift(
        &sdk,
        &triple,
        &[
            &style_path,
            &shadow_wire,
            &shadow_path,
            &native_grad_path,
            &uikit_grad_path,
            &join_path,
            &frame_hook_path,
            &clock,
            &paint_probe,
            &alpha_shadow_path,
        ],
        &["BOX_PAINT"],
        &paint_bin,
    );

    // 2. Real container probe (Navigation + SplitHost + Inspector + SearchResults + ContentPane + OwnerReport).
    let (owner_report, _) = include_str!("../../swift/ContentOwners.swift")
        .split_once("\nextension OwnerReport")
        .unwrap();
    let owner_report_path = tmp.path().join("OwnerReport.swift");
    fs::write(&owner_report_path, owner_report).unwrap();
    let nav_path = root.join("apple/swift/Navigation.swift");
    let modal_path = root.join("apple/swift/ModalPresent.swift");
    let anim_path = tmp.path().join("ApplierHelpers.swift");
    fs::write(
        &anim_path,
        applier_helpers::extract_applier_animation_helpers(include_str!(
            "../../swift/Applier.swift"
        )),
    )
    .unwrap();
    let split_path = root.join("apple/panes/SplitHost.swift");
    let inspector_path = root.join("apple/panes/Inspector.swift");
    let search_path = root.join("apple/search/SearchResults.swift");
    let pane_path = root.join("apple/panes/ContentPane.swift");
    let container_probe = root.join("apple/tool/tests/navigation/LayoutJoinContainerProbe.swift");

    let container_bin = tmp.path().join("container_join");
    compile_swift(
        &sdk,
        &triple,
        &[
            &nav_path,
            &modal_path,
            &anim_path,
            &split_path,
            &inspector_path,
            &search_path,
            &pane_path,
            &owner_report_path,
            &join_path,
            &clock,
            &container_probe,
        ],
        &["VIEWPORT", "NAVIGATION"],
        &container_bin,
    );

    // 3. Real ApplierTake probe (acknowledgement re-entry guard + placedViewport).
    let take_path = root.join("apple/swift/ApplierTake.swift");
    let ack_probe = root.join("apple/tool/tests/navigation/AckReentryProbe.swift");
    let ack_bin = tmp.path().join("ack_reentry");
    compile_swift(
        &sdk,
        &triple,
        &[&take_path, &ack_probe],
        &["VIEWPORT"],
        &ack_bin,
    );

    // 4. Real ApplierApply probe (joining(joins) around layoutEntries() with and without ROUTED_PAINT).
    let apply_path = root.join("apple/swift/ApplierApply.swift");
    let no_test_ids = root.join("apple/swift/NoTestIdentifiers.swift");
    let apply_nav_probe = root.join("apple/tool/tests/navigation/ApplyLayoutEntriesProbe.swift");
    let apply_nav_bin = tmp.path().join("apply_nav_join");
    compile_swift(
        &sdk,
        &triple,
        &[&apply_path, &no_test_ids, &join_path, &apply_nav_probe],
        &["NAVIGATION"],
        &apply_nav_bin,
    );
    let apply_routed_bin = tmp.path().join("apply_routed_join");
    compile_swift(
        &sdk,
        &triple,
        &[&apply_path, &no_test_ids, &join_path, &apply_nav_probe],
        &["NAVIGATION", "ROUTED_PAINT"],
        &apply_routed_bin,
    );

    // Compile W1 negative-control seeds for all four probes before booting the simulator.
    let mut seeds: Vec<(&str, PathBuf, &str)> = Vec::new();
    let shadow_src = fs::read_to_string(&shadow_path).unwrap();
    let uikit_grad_src = fs::read_to_string(&uikit_grad_path).unwrap();
    let nav_src = fs::read_to_string(&nav_path).unwrap();
    let split_src = fs::read_to_string(&split_path).unwrap();
    let inspector_src = fs::read_to_string(&inspector_path).unwrap();
    let search_src = fs::read_to_string(&search_path).unwrap();
    let take_src = fs::read_to_string(&take_path).unwrap();
    let apply_src = fs::read_to_string(&apply_path).unwrap();

    for (name, target_idx, src, old, new, expected) in [
        (
            "snap_frame_layer",
            6usize,
            &frame_hook_src,
            "joinLayout(self, l, [\"position\", \"bounds\"]) { l.frame = f }",
            "l.frame = f",
            "background paint layer snapped to final width",
        ),
        (
            "spurious_transformed_anim",
            6,
            &frame_hook_src,
            "if l.bounds.size != f.size || l.position != c",
            "if true",
            "unchanged transformed layer attached spurious animation",
        ),
        (
            "snap_outer_shadow_path",
            2,
            &shadow_src,
            "        if layer.shadowPath != path {\n          joinLayout(session, layer, [\"shadowPath\"]) { layer.shadowPath = path }\n        }",
            "        layer.shadowPath = path",
            "outer shadow path snapped to final width",
        ),
        (
            "snap_inset_shadow_path",
            2,
            &shadow_src,
            "        if layer.shadowPath != cgPath {\n          joinLayout(session, layer, [\"shadowPath\"]) { layer.shadowPath = cgPath }\n        }",
            "        layer.shadowPath = cgPath",
            "inset shadow path snapped to final width",
        ),
        (
            "snap_gradient",
            4,
            &uikit_grad_src,
            "joinLayout(host, gradient.layer, [\"position\", \"bounds\"], paint)",
            "paint()",
            "gradient layer snapped to final width",
        ),
        (
            "spurious_gradient_anim",
            4,
            &uikit_grad_src,
            "guard gradient.layer.superlayer === owner, gradient.layer.frame != bounds else { return paint() }",
            "guard true else { return paint() }",
            "unchanged gradient attached spurious animation",
        ),
    ] {
        assert_eq!(src.matches(old).count(), 1, "paint seed {name}: {old:?}");
        let mutant_src = tmp.path().join(format!("{name}.swift"));
        fs::write(&mutant_src, src.replacen(old, new, 1)).unwrap();
        let mut files = vec![
            style_path.as_path(),
            shadow_wire.as_path(),
            shadow_path.as_path(),
            native_grad_path.as_path(),
            uikit_grad_path.as_path(),
            join_path.as_path(),
            frame_hook_path.as_path(),
            clock.as_path(),
            paint_probe.as_path(),
            alpha_shadow_path.as_path(),
        ];
        files[target_idx] = mutant_src.as_path();
        let out = tmp.path().join(name);
        compile_swift(&sdk, &triple, &files, &["BOX_PAINT"], &out);
        seeds.push((name, out, expected));
    }

    for (name, target_idx, src, old, new, expected) in [
        (
            "held_revision_clip",
            0usize,
            &nav_src,
            "frame.size == placedViewport,",
            "frame.size == viewport,",
            "a held revision combined two window sizes",
        ),
        (
            "snap_outlet",
            0,
            &nav_src,
            "joinLayout(self, place)",
            "place()",
            "retained outlet snapped to final width",
        ),
        (
            "snap_split_column",
            3,
            &split_src,
            "        joinLayout(view) {\n          host.view.frame = frame\n          host.view.layoutIfNeeded()\n        }",
            "        host.view.frame = frame\n        host.view.layoutIfNeeded()",
            "retained split column snapped to final width",
        ),
        (
            "snap_inspector_split",
            4,
            &inspector_src,
            "    if retained { joinLayout(host, apply) } else { apply() }",
            "    apply()",
            "retained inspector split snapped to final width",
        ),
        (
            "snap_search_pane",
            5,
            &search_src,
            "      joinLayout(host) { view.frame = frame }",
            "      view.frame = frame",
            "retained search result pane snapped to final width",
        ),
    ] {
        assert_eq!(src.matches(old).count(), 1, "container seed {name}: {old:?}");
        let mutant_src = tmp.path().join(format!("{name}.swift"));
        fs::write(&mutant_src, src.replacen(old, new, 1)).unwrap();
        let mut files = vec![
            nav_path.as_path(),
            modal_path.as_path(),
            anim_path.as_path(),
            split_path.as_path(),
            inspector_path.as_path(),
            search_path.as_path(),
            pane_path.as_path(),
            owner_report_path.as_path(),
            join_path.as_path(),
            clock.as_path(),
            container_probe.as_path(),
        ];
        files[target_idx] = mutant_src.as_path();
        let out = tmp.path().join(name);
        compile_swift(&sdk, &triple, &files, &["VIEWPORT", "NAVIGATION"], &out);
        seeds.push((name, out, expected));
    }

    for (name, old, new, expected) in [
        (
            "ack_reentry_guard",
            "guard self.acknowledgement === observer else { return }",
            "",
            "stale acknowledgement observer acknowledged revision 2 prematurely",
        ),
        (
            "refused_apply_placed_viewport",
            "placedViewport = priorPlaced",
            "_ = priorPlaced",
            "refused revision overwrote placedViewport",
        ),
        (
            "failed_empty_take_placed_viewport",
            "if error.isEmpty { placedViewport = viewport }",
            "placedViewport = viewport",
            "failed empty turn overwrote placedViewport",
        ),
    ] {
        assert_eq!(take_src.matches(old).count(), 1, "ack seed {name}: {old:?}");
        let mutant_src = tmp.path().join(format!("{name}.swift"));
        fs::write(&mutant_src, take_src.replacen(old, new, 1)).unwrap();
        let out = tmp.path().join(name);
        compile_swift(
            &sdk,
            &triple,
            &[&mutant_src, &ack_probe],
            &["VIEWPORT"],
            &out,
        );
        seeds.push((name, out, expected));
    }

    // Advancing placedViewport only after guard let raw = taken leaves empty turns stale.
    let placed_block = "    #if VIEWPORT\n      let priorPlaced = placedViewport\n      if error.isEmpty { placedViewport = viewport }\n    #endif\n";
    let before_guard = format!("{placed_block}    guard let raw = taken else {{");
    assert_eq!(take_src.matches(&before_guard).count(), 1);
    let after_guard =
        "      return\n    }\n    #if CANVAS\n      let canvasFrame = CanvasFrame(raw)";
    assert_eq!(take_src.matches(after_guard).count(), 1);
    let empty_take_mutant = take_src
        .replacen(&before_guard, "    guard let raw = taken else {", 1)
        .replacen(
            after_guard,
            &format!("      return\n    }}\n{placed_block}    #if CANVAS\n      let canvasFrame = CanvasFrame(raw)"),
            1,
        );
    let empty_take_src = tmp.path().join("empty_take_placed_viewport.swift");
    fs::write(&empty_take_src, empty_take_mutant).unwrap();
    let empty_take_out = tmp.path().join("empty_take_placed_viewport");
    compile_swift(
        &sdk,
        &triple,
        &[&empty_take_src, &ack_probe],
        &["VIEWPORT"],
        &empty_take_out,
    );
    seeds.push((
        "empty_take_placed_viewport",
        empty_take_out,
        "empty turn did not advance placedViewport",
    ));

    for (name, defines, old, new) in [
        (
            "apply_nav_layout_entries",
            &["NAVIGATION"][..],
            "if needsLayout { joining(joins) { layoutEntries() } }",
            "if needsLayout { layoutEntries() }",
        ),
        (
            "apply_routed_layout_entries",
            &["NAVIGATION", "ROUTED_PAINT"][..],
            "            joining(joins) { layoutEntries() }\n",
            "            layoutEntries()\n",
        ),
    ] {
        assert_eq!(
            apply_src.matches(old).count(),
            1,
            "apply seed {name}: {old:?}"
        );
        let mutant_src = tmp.path().join(format!("{name}.swift"));
        fs::write(&mutant_src, apply_src.replacen(old, new, 1)).unwrap();
        let out = tmp.path().join(name);
        compile_swift(
            &sdk,
            &triple,
            &[&mutant_src, &no_test_ids, &join_path, &apply_nav_probe],
            defines,
            &out,
        );
        seeds.push((name, out, "apply layoutEntries missed layout join"));
    }

    let Some(sim) = acquire_simulator() else {
        eprintln!("no iOS Simulator runtime available; verified compilation only");
        return;
    };

    for (bin, marker) in [
        (&paint_bin, "LAYOUT_JOIN_PAINT_PASSED"),
        (&container_bin, "LAYOUT_JOIN_CONTAINER_PASSED"),
        (&ack_bin, "ACK_REENTRY_PASSED"),
        (&apply_nav_bin, "APPLY_LAYOUT_ENTRIES_PASSED"),
        (&apply_routed_bin, "APPLY_LAYOUT_ENTRIES_PASSED"),
    ] {
        let out = run_on_sim(&sim, bin);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains(marker),
            "{bin:?} expected {marker}, got {}:\n{stdout}\n{stderr}",
            out.status
        );
    }

    for (name, bin, expected) in seeds {
        let out = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(expected),
            "seed {name} expected {expected:?}, got {}:\n{stderr}",
            out.status
        );
    }
}
