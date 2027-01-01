#![cfg(target_os = "macos")]

//! Box paint and style changes in the production UIKit reader.
//!
//! The pattern probe checks retained layers offscreen on Mac Catalyst.
//! The simulator probe compiles the production `apple/swift/Style.swift` for `iphonesimulator` and verifies that a
//! borderless `SceneBox` with uniform `border-radius` and no `ClipRect` retains its layer
//! `cornerRadius` and clears it when paint is removed or replaced by a bordered painted layer,
//! paired with a W1 negative-control seed. A third probe dims an accent paint with the tint
//! of its view and refuses the style that never asks the accent reader.

use exact_apple_tool::{
    root,
    simulator::{simctl, Simulator},
};
use std::fs;
use std::path::Path;
use std::process::Command;

fn target(catalyst: bool) -> String {
    let swift_arch = if std::env::consts::ARCH == "aarch64" {
        "arm64"
    } else {
        "x86_64"
    };
    if catalyst {
        format!("{swift_arch}-apple-ios17.0-macabi")
    } else {
        format!("{swift_arch}-apple-ios16.0-simulator")
    }
}

pub(super) fn compile_swift(files: &[&Path], out: &Path, catalyst: bool) {
    compile_scene(files, out, catalyst, false);
}

pub(super) fn compile_scene(files: &[&Path], out: &Path, catalyst: bool, native: bool) {
    compile_scene_with_defines(files, out, catalyst, native, &[]);
}

pub(super) fn compile_scene_with_defines(
    files: &[&Path],
    out: &Path,
    catalyst: bool,
    native: bool,
    defines: &[&str],
) {
    let platform = if catalyst {
        "macosx"
    } else {
        "iphonesimulator"
    };
    let sdk = String::from_utf8(
        Command::new("xcrun")
            .args(["--sdk", platform, "--show-sdk-path"])
            .output()
            .expect("xcrun --show-sdk-path")
            .stdout,
    )
    .unwrap();
    let target = target(catalyst);
    let header = out.with_extension("h");
    let scene = out.with_extension("swift");
    let (c, swift) = if defines.contains(&"IMAGES") {
        exact_scene_images::scene_headers(false, false, native, true, false)
    } else if defines.contains(&"COLOUR_SCOPES") {
        exact_scene::scene_headers(true, false, true, false, false)
    } else if defines.contains(&"TIER2") {
        exact_scene::scene_headers(true, false, true, false, true)
    } else if native {
        (exact_scene::NATIVE_C_HEADER, exact_scene::NATIVE_SWIFT)
    } else {
        (exact_scene::C_HEADER, exact_scene::SWIFT)
    };
    fs::write(&header, c).unwrap();
    fs::write(&scene, swift).unwrap();
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-sdk",
        sdk.trim(),
        "-target",
        &target,
        "-parse-as-library",
        "-o",
        out.to_str().unwrap(),
    ]);
    if catalyst {
        let ios = Path::new(sdk.trim()).join("System/iOSSupport");
        cmd.arg("-Fsystem")
            .arg(ios.join("System/Library/Frameworks"));
        cmd.arg("-L").arg(ios.join("usr/lib"));
    }
    if native {
        cmd.arg("-DAPPEARANCE");
    }
    for def in defines {
        cmd.arg(format!("-D{def}"));
    }
    cmd.args(["-DBOX_PAINT", "-import-objc-header"])
        .arg(header)
        .arg(scene)
        .args(files);
    let res = cmd.output().expect("swiftc");
    assert!(
        res.status.success(),
        "swiftc failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
}

pub(super) const BOX_HOST: &str = r#"
import Foundation
import UIKit

typealias SceneScrollBase = UIScrollView
typealias SceneControlBase = UIControl
func isSceneScrollSurface(_ view: UIView) -> Bool { view is SceneScroll }
func hasGestureBridge(_ view: UIView) -> Bool { false }

#if !COLOUR_SCOPES
  extension SceneBox {
    func refreshScopedPaint(after _: UITraitCollection?) {}
  }
#endif
final class Snapshot {
  var extra: [UInt32: [SceneTable: Any]] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  var clips: [UInt32: ExactSceneClipRect] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  #if APPEARANCE
    var inks: [UInt32: ExactSceneTextColour] = [:]
    var gradient: ExactSceneLinearGradient?
    var materials: [UInt32: ExactSceneMaterial] = [:]
    var effects: [UInt32: ExactSceneEffect] = [:]
    var transform: ExactSceneTransform?
  #endif
  #if COLOUR_SCOPES
    var scopes: [UInt32: ExactSceneColourScope] = [:]
  #endif
  var accents: [UInt32: ExactSceneBorderPattern] = [:]
  var pattern: ExactSceneBorderPattern?
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if let value = extra[id]?[table] { return value as? T }
    switch table {
    #if APPEARANCE
      case .textcolour: return inks[id] as? T
      case .lineargradient: return gradient as? T
      case .material: return materials[id] as? T
      case .effect: return effects[id] as? T
      case .transform: return transform as? T
    #endif
    #if COLOUR_SCOPES
      case .colourscope: return scopes[id] as? T
    #endif
    case .cliprect: return clips[id] as? T
    case .paint: return paints[id] as? T
    case .borderpattern: return (pattern?.node == id ? pattern : accents[id]) as? T
    default: return nil
    }
  }
  func parent(_ id: UInt32) -> Int64 {
    childIDs.first { $0.value.contains(id) }.map { Int64($0.key) } ?? -1
  }
  var childIDs: [UInt32: [UInt32]] = [:]
  func children(_ id: UInt32) -> [UInt32] { childIDs[id] ?? [] }
  func firstChild(_ id: UInt32) -> UInt32? { children(id).first }
}
final class SessionView: UIView {
  var projectedBarItems: [UInt32: UIBarButtonItem] = [:]
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: LayerPaint] = [:]
  var inkCache: [UInt64: UIColor] = [:]
  var paintOrderNodes = Set<UInt32>()
  var recyclePool: AnyObject?
  var installedColourScopes = Set<UInt32>()
  var barChanges = Set<UInt32>()
  var mountedRoots: [UInt32] = []
  var viewportGroundUpdates = 0
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    snapshot?.node(id).map { (self, $0.frame) }
  }
  #if !COLOUR_SCOPES
    func takePooledLayer() -> CALayer? { nil }
    func poolRemovedLayer(_ layer: CALayer) { layer.removeFromSuperlayer() }
  #endif
  func frameLayer(_ layer: CALayer, _ rect: CGRect) { layer.frame = rect }
  func placeLayer(_ layer: CALayer, below: CALayer, in parent: CALayer) {
    parent.insertSublayer(layer, below: below)
  }
}

"#;

const SOLID_DIRECT_HARNESS: &str = r#"
@main
@MainActor
struct SolidDirectCornerMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let s = host.snapshot!

    let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    box.host = host
    box.tag = 1
    host.views[1] = box
    host.addSubview(box)
    var node = ExactSceneNode()
    node.node = 1
    node.width = 120
    node.height = 80
    s.nodes[1] = node

    var rounded = ExactScenePaint()
    rounded.background_light = 0x153f6aff
    rounded.background_dark = 0x153f6aff
    rounded.top_left_x = 16; rounded.top_left_y = 16
    rounded.top_right_x = 16; rounded.top_right_y = 16
    rounded.bottom_right_x = 16; rounded.bottom_right_y = 16
    rounded.bottom_left_x = 16; rounded.bottom_left_y = 16
    s.paints[1] = rounded
    host.style(1)

    check(
      box.layer.cornerRadius == 16 && box.layer.cornerCurve == .circular,
      "unclipped solidDirect SceneBox must preserve cornerRadius=16; got \(box.layer.cornerRadius)"
    )

    // Transitioning from solidDirect to a bordered painted CALayer clears view.layer.cornerRadius.
    var bordered = rounded
    bordered.top = 1; bordered.right = 1; bordered.bottom = 1; bordered.left = 1
    bordered.top_light = 0x000000ff; bordered.top_dark = 0x000000ff
    bordered.right_light = 0x000000ff; bordered.right_dark = 0x000000ff
    bordered.bottom_light = 0x000000ff; bordered.bottom_dark = 0x000000ff
    bordered.left_light = 0x000000ff; bordered.left_dark = 0x000000ff
    s.paints[1] = bordered
    host.style(1)
    check(
      box.layer.cornerRadius == 0,
      "bordered painted SceneBox without ClipRect must clear view.layer.cornerRadius; got \(box.layer.cornerRadius)"
    )

    // Restoring solidDirect reapplies cornerRadius=16, and removing paint clears it back to 0.
    s.paints[1] = rounded
    host.style(1)
    check(box.layer.cornerRadius == 16, "restored solidDirect SceneBox must have cornerRadius=16")
    s.paints[1] = nil
    host.style(1)
    check(box.layer.cornerRadius == 0, "removing paint must clear SceneBox cornerRadius")

    print("SOLID_DIRECT_CORNER_RADIUS_PASSED")
    exit(0)
  }
}
"#;

#[test]
fn opacity_composites_box_paint_and_contents_once() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let link = include_str!("../../../controls/LinkFeedbackControl.swift");
    let reorder = include_str!("../../../motion/AppleReorder.swift");
    let preview = &reorder[reorder
        .find("/// The uniform renderer has its own in place of this.")
        .unwrap()
        ..reorder
            .find("  func cancel(_ session: GestureSessionHost)")
            .unwrap()];
    let host = BOX_HOST.replace(
        "SceneControlBase = UIControl",
        "SceneControlBase = LinkFeedbackControl",
    );
    let probe = include_str!("OpacityProbe.swift");
    fs::write(&harness, format!("{link}\n{host}{preview}}}\n{probe}")).unwrap();
    let bin = temp.path().join("opacity");
    compile_scene_with_defines(
        &[
            &root().join("apple/swift/Style.swift"),
            &root().join("apple/swift/NativeAppearance.swift"),
            &root().join("apple/shadow/GroupOpacity.swift"),
            &root().join("apple/swift/FitSheet.swift"),
            &root().join("apple/transform/TransitionTiming.swift"),
            &root().join("apple/transform/TransformHost.swift"),
            &root().join("apple/transform/PanDirections.swift"),
            &root().join("apple/swift/GestureScroll.swift"),
            &harness,
        ],
        &bin,
        true,
        true,
        &["VISUAL_STYLE"],
    );
    let run = Command::new(bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn only_the_pressed_glass_gets_room_outside_the_scroll_clip() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let host = BOX_HOST
        .replace(
            "SceneScrollBase = UIScrollView",
            "SceneScrollBase = SceneTapScroll",
        )
        .replace("typealias SceneControlBase = UIControl", "");
    fs::write(&harness, host + include_str!("GlassScrollProbe.swift")).unwrap();
    let bin = temp.path().join("glass_scroll");
    compile_scene(
        &[
            &root().join("apple/swift/Style.swift"),
            &root().join("apple/swift/ScrollTouch.swift"),
            &root().join("apple/controls/LinkFeedbackControl.swift"),
            &root().join("apple/glass/GlassHost.swift"),
            &root().join("apple/clip/ScrollPaint.swift"),
            &root().join("apple/image-pipeline/EdgeBands.swift"),
            &root().join("apple/image-pipeline/BoxEdges.swift"),
            &harness,
        ],
        &bin,
        true,
        true,
    );
    let run = Command::new(&bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let direct = Command::new(bin).arg("direct").output().unwrap();
    let error = String::from_utf8_lossy(&direct.stderr);
    assert!(
        !direct.status.success() && error.contains("the material scrolled"),
        "{error}"
    );
}

#[test]
fn an_extended_border_needs_no_effect_table() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Chart.swift");
    let bin = temp.path().join("plain");
    let chart = r#"
@main @MainActor struct Chart {
  static func main() {
    guard #available(iOS 26, *) else { return }
    let host = SessionView()
    let box = SceneBox()
    host.views[1] = box
    var node = ExactSceneNode()
    node.node = 1
    node.width = 150
    node.height = 40
    host.snapshot!.nodes[1] = node
    var paint = ExactScenePaint()
    paint.top = 2
    host.snapshot!.paints[1] = paint
    applyBoxEdges(box, 8)
    host.style(1)
    precondition(host.layers[1]?.superlayer === boxEdgeFace(box).layer)
  }
}
"#;
    fs::write(&harness, [BOX_HOST, chart].concat()).unwrap();
    let apple = root().join("apple");
    compile_swift(
        &[
            &apple.join("swift/Style.swift"),
            &apple.join("shadow/GroupOpacity.swift"),
            &apple.join("image-pipeline/EdgeBands.swift"),
            &apple.join("image-pipeline/BoxEdges.swift"),
            &harness,
        ],
        &bin,
        true,
    );
    assert!(Command::new(bin).status().unwrap().success());
}

#[test]
fn native_clip_uses_published_size_before_placement() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let style = root().join("apple/swift/Style.swift");
    let bin = temp.path().join("native_clip");
    fs::write(
        &harness,
        [
            BOX_HOST,
            r#"
final class NativeContainer: UIView {}
@MainActor func isNativeViewHook(_ host: SessionView, _ view: UIView) -> Bool {
  view is NativeContainer
}
@main @MainActor struct Probe {
  static func main() {
    let host = SessionView()
    let scene = host.snapshot!
    let view = NativeContainer()
    host.views[1] = view
    host.addSubview(view)
    var node = ExactSceneNode()
    node.node = 1
    var paint = ExactScenePaint()
    paint.top_left_x = 15
    paint.top_left_y = 15
    paint.bottom_right_x = 15
    paint.bottom_right_y = 15
    scene.paints[1] = paint
    var clip = ExactSceneClipRect()
    for width in [200, 90] {
      node.width = Float(width)
      node.height = 80
      scene.nodes[1] = node
      clip.width = node.width
      clip.height = node.height
      scene.clips[1] = clip
      let old = view.bounds
      host.style(1)
      let expected = CGRect(origin: old.origin, size: node.frame.size)
      guard let mask = view.layer.mask as? CAShapeLayer, let path = mask.path,
        mask.frame == expected, view.bounds == old,
        !path.contains(CGPoint(x: 1, y: 1)),
        !path.contains(CGPoint(x: expected.width - 1, y: 79)),
        path.contains(CGPoint(x: 20, y: 20))
      else {
        fputs("native clip missed published bounds", stderr)
        exit(2)
      }
      view.bounds = CGRect(x: 3, y: 4, width: width, height: 80)
    }
    scene.clips[1] = nil
    host.style(1)
    precondition(view.layer.mask == nil)
  }
}
"#,
        ]
        .concat(),
    )
    .unwrap();
    compile_swift(&[&style, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let source = fs::read_to_string(style).unwrap();
    let seeded = source.replacen(" || isNativeViewHook(self, view)", "", 1);
    assert_ne!(source, seeded);
    let path = temp.path().join("Stale.swift");
    fs::write(&path, seeded).unwrap();
    compile_swift(&[&path, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("native clip missed published bounds"));
}

#[test]
fn border_patterns_paint_and_reset_on_a_retained_layer() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let bin = temp.path().join("border_patterns");
    fs::write(
        &harness,
        [BOX_HOST, include_str!("PatternedBorderProbe.swift")].concat(),
    )
    .unwrap();
    compile_swift(
        &[
            &root().join("apple/swift/Style.swift"),
            &root().join("apple/border/BorderPatterns.swift"),
            &harness,
        ],
        &bin,
        true,
    );
    let run = Command::new(bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
#[ignore = "runs the production and seeded styles on the pinned iOS simulator"]
fn solid_direct_borderless_scene_box_preserves_corner_radius_with_w1_seed() {
    let style_src = fs::read_to_string(root().join("apple/swift/Style.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let style_path = tmp.path().join("Style.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("solid_direct_corner_radius");

    fs::write(&style_path, &style_src).unwrap();
    fs::write(&harness_path, [BOX_HOST, SOLID_DIRECT_HARNESS].concat()).unwrap();
    compile_swift(&[&style_path, &harness_path], &bin, false);

    let seeded_style = style_src.replacen(
        "directBackground(fill ?? dynamicColor(p.background_light, p.background_dark), r)",
        "directBackground(fill ?? dynamicColor(p.background_light, p.background_dark))",
        1,
    );
    assert_ne!(
        seeded_style, style_src,
        "W1 solidDirect cornerRadius anchor must exist"
    );
    let seeded_path = tmp.path().join("StyleSeed.swift");
    let seeded_bin = tmp.path().join("solid_direct_corner_radius_seed");
    fs::write(&seeded_path, &seeded_style).unwrap();
    compile_swift(&[&seeded_path, &harness_path], &seeded_bin, false);

    let sim = Simulator::named("solid-direct-radius").expect("pinned simulator");
    let run = |path: &Path| simctl(&["spawn", &sim.id, path.to_str().unwrap()]);
    let stdout = run(&bin).expect("a solid box keeps its rounded corners");
    assert!(
        stdout.contains("SOLID_DIRECT_CORNER_RADIUS_PASSED"),
        "missing pass marker in {stdout}"
    );
    let failure = run(&seeded_bin)
        .expect_err("the previous style must clear the radius")
        .to_string();
    assert!(
        failure.contains("exit status: 2")
            && failure.contains("unclipped solidDirect SceneBox must preserve cornerRadius=16"),
        "unexpected failure in the seeded style: {failure}"
    );
}

const ACCENT_HARNESS: &str = r#"
@main
@MainActor
struct AccentPaintMain {
  static let bright = [0, 136, 255, 255]

  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func bytes(_ color: CGColor?) -> [Int] {
    guard let color else { return [] }
    var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
    guard UIColor(cgColor: color).getRed(&r, green: &g, blue: &b, alpha: &a) else { return [] }
    return [r, g, b, a].map { Int(($0 * 255).rounded()) }
  }

  // UIKit's dimmed tint has lost the hue of the accent.
  static func dimmed(_ colour: CGColor?) -> Bool {
    let c = bytes(colour)
    return c.count == 4 && c != bright && c[..<3].max()! - c[..<3].min()! <= 64
  }

  static func main() {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    let host = SessionView(frame: window.bounds)
    // A presented sheet has its own hierarchy beside the page that presents it.
    let sheet = UIView(frame: window.bounds)
    window.addSubview(host)
    window.addSubview(sheet)
    let s = host.snapshot!

    var fill = ExactScenePaint()
    fill.background_light = 0x0088ffff
    fill.background_dark = 0x0091ffff
    var bordered = fill
    bordered.top = 2; bordered.right = 2; bordered.bottom = 2; bordered.left = 2
    bordered.top_light = 0x0088ffff; bordered.top_dark = 0x0091ffff
    bordered.right_light = 0x0088ffff; bordered.right_dark = 0x0091ffff
    bordered.bottom_light = 0x0088ffff; bordered.bottom_dark = 0x0091ffff
    bordered.left_light = 0x0088ffff; bordered.left_dark = 0x0091ffff

    var boxes: [UInt32: SceneBox] = [:]
    let rows: [(UInt32, ExactScenePaint, UIView)] = [
      (1, fill, host), (2, bordered, host), (3, fill, host), (4, fill, sheet), (5, fill, host),
    ]
    for (id, paint, parent) in rows {
      let box = SceneBox(frame: CGRect(x: 0, y: CGFloat(id) * 50, width: 120, height: 40))
      box.host = host
      box.tag = Int(id)
      boxes[id] = box
      host.views[id] = box
      parent.addSubview(box)
      var node = ExactSceneNode()
      node.node = id
      node.y = Float(id) * 50
      node.width = 120
      node.height = 40
      s.nodes[id] = node
      s.paints[id] = paint
      if id != 3 {
        let mask: UInt32 = id == 2 ? 31 : 1
        s.accents[id] = ExactSceneBorderPattern(node: id, styles: mask << 27)
      }
      host.style(id)
    }
    let direct = { (id: UInt32) in boxes[id]!.layer.backgroundColor }
    check(bytes(direct(1)) == bright, "accent fill must start in its pair; got \(bytes(direct(1)))")
    check(host.layers[2] != nil, "a bordered box paints its sibling layer")
    check(bytes(host.layers[2]?.backgroundColor) == bright, "bordered accent fill must start bright")

    // UIKit sets this mode on the presenting hierarchy and tells each view before the setter
    // returns. The scene and its Paint rows stay as they are, and nothing styles a node again.
    host.tintAdjustmentMode = .dimmed
    check(dimmed(direct(1)), "accent fill kept its bright pair behind a presentation")
    let shown = bytes(direct(1))
    check(dimmed(host.layers[2]?.backgroundColor), "bordered accent fill kept its bright pair")
    check(dimmed(host.layers[2]?.borderColor), "accent border kept its bright pair")
    check(bytes(direct(3)) == bright, "a literal with the accent's pair must stay bright")
    check(bytes(direct(4)) == bright, "an accent fill inside the sheet must stay bright")

    // A scene change behind the sheet keeps the dimmed tint.
    host.style(1)
    check(dimmed(direct(1)), "a restyle behind the presentation restored the bright pair")

    host.tintAdjustmentMode = .automatic
    check(bytes(direct(1)) == bright, "dismissal must restore the accent fill")
    check(bytes(host.layers[2]?.backgroundColor) == bright, "dismissal must restore the layer fill")
    check(bytes(host.layers[2]?.borderColor) == bright, "dismissal must restore the accent border")

    // A node that stops painting the accent leaves no marker and no longer dims.
    s.accents[1] = nil
    host.style(1)
    check(boxes[1]!.subviews.isEmpty, "a literal paint must drop the accent marker")
    host.tintAdjustmentMode = .dimmed
    check(bytes(direct(1)) == bright, "a paint that became literal must stay bright")
    check(dimmed(host.layers[2]?.backgroundColor), "the second presentation must dim again")

    // Glass moves a box's subviews into its effect view, where the marker hears the same tint.
    // Retiring that view takes the marker along, and the next style of the box attaches it again.
    host.tintAdjustmentMode = .automatic
    let glass = UIVisualEffectView()
    if #available(iOS 26, *) { glass.effect = UIGlassEffect() }
    glass.frame = boxes[5]!.bounds
    let marker = boxes[5]!.subviews.first
    boxes[5]!.subviews.forEach { glass.contentView.addSubview($0) }
    boxes[5]!.addSubview(glass)
    host.style(5)
    check(marker?.superview === glass.contentView, "a marker inside the box's effect view must stay there")
    glass.removeFromSuperview()
    host.style(5)
    check(boxes[5]!.subviews.first === marker, "a reused box must attach its accent marker again")
    host.tintAdjustmentMode = .dimmed
    check(dimmed(direct(5)), "a reattached marker missed the presentation")

    // A retained view can lose its paint entirely and later regain it.
    let mark = s.accents.removeValue(forKey: 5)
    s.paints[5] = nil
    host.style(5)
    check(boxes[5]!.subviews.isEmpty, "a view without paint kept its accent marker")
    check(direct(5) == nil, "a view without paint kept its accent fill")
    s.paints[5] = fill
    s.accents[5] = mark
    host.style(5)
    check(boxes[5]!.subviews.count == 1 && dimmed(direct(5)), "restoring paint missed the tint")
    host.tintAdjustmentMode = .automatic
    check(bytes(direct(5)) == bright, "restored paint missed the return to normal tint")

    print("ACCENT_PAINT_PASSED dimmed \(shown)")
    exit(0)
  }
}
"#;

#[test]
#[ignore = "runs the production and seeded styles on the pinned iOS simulator"]
fn accent_paint_follows_the_tint_of_its_view_and_refuses_the_seed() {
    let style_src = fs::read_to_string(root().join("apple/swift/Style.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let style_path = tmp.path().join("Style.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let reader = root().join("apple/accent/AccentPaint.swift");
    let bin = tmp.path().join("accent_paint");
    fs::write(&style_path, &style_src).unwrap();
    fs::write(&harness_path, [BOX_HOST, ACCENT_HARNESS].concat()).unwrap();
    compile_scene(&[&style_path, &reader, &harness_path], &bin, false, true);

    let seeded_style = style_src.replacen("    dimAccent(self, id, &p)\n", "", 1);
    assert_ne!(seeded_style, style_src, "W1 accent anchor must exist");
    let seeded_path = tmp.path().join("StyleSeed.swift");
    let seeded_bin = tmp.path().join("accent_paint_seed");
    fs::write(&seeded_path, &seeded_style).unwrap();
    compile_scene(
        &[&seeded_path, &reader, &harness_path],
        &seeded_bin,
        false,
        true,
    );

    let sim = Simulator::named("accent-paint").expect("pinned simulator");
    let run = |path: &Path| simctl(&["spawn", &sim.id, path.to_str().unwrap()]);
    let stdout = run(&bin).expect("an accent paint follows the tint of its view");
    assert!(
        stdout.contains("ACCENT_PAINT_PASSED"),
        "missing pass marker in {stdout}"
    );
    eprintln!("{}", stdout.trim());
    let failure = run(&seeded_bin)
        .expect_err("a style that skips the reader must keep the bright pair")
        .to_string();
    assert!(
        failure.contains("exit status: 2")
            && failure.contains("accent fill kept its bright pair behind a presentation"),
        "unexpected failure in the seeded style: {failure}"
    );
}

include!("dynamic_colour.rs");

const HALF_OPAQUE_SHEET_HARNESS: &str = r#"
struct InspectorModalProbe {
  var inspectorFills: (owner: ObjectIdentifier?, route: UInt32, scroll: UInt32) = (nil, 0, 0)
}
struct ChromeProbe {
  var implicit_backgrounds: UInt32 = 1
  var scroll: UInt32 = 0
}
extension SessionView {
  var modals: InspectorModalProbe {
    get { (objc_getAssociatedObject(self, Self.modalsKey) as? Box<InspectorModalProbe>)?.value ?? InspectorModalProbe() }
    set { objc_setAssociatedObject(self, Self.modalsKey, Box(newValue), .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
  }
  var entryByNode: [UInt32: ExactSceneEntry] {
    get { (objc_getAssociatedObject(self, Self.entryKey) as? Box<[UInt32: ExactSceneEntry]>)?.value ?? [:] }
    set { objc_setAssociatedObject(self, Self.entryKey, Box(newValue), .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
  }
  var controllers: [UInt64: UIViewController] {
    get { (objc_getAssociatedObject(self, Self.ctrlKey) as? Box<[UInt64: UIViewController]>)?.value ?? [:] }
    set { objc_setAssociatedObject(self, Self.ctrlKey, Box(newValue), .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
  }
  func chrome(_ id: UInt32) -> ChromeProbe? { ChromeProbe() }
  private final class ModalsKey {}
  private final class EntryKey {}
  private final class CtrlKey {}
  private static let modalsKey = unsafeBitCast(ModalsKey.self, to: UnsafeRawPointer.self)
  private static let entryKey = unsafeBitCast(EntryKey.self, to: UnsafeRawPointer.self)
  private static let ctrlKey = unsafeBitCast(CtrlKey.self, to: UnsafeRawPointer.self)
}
final class Box<T> {
  var value: T
  init(_ value: T) { self.value = value }
}

@main
@MainActor
struct HalfOpaqueSheetMain {
  static let lightBytes = [242, 242, 247, 255]

  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func bytes(_ color: UIColor?, in traits: UITraitCollection) -> [Int] {
    guard let color else { return [] }
    var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
    guard color.resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: &a) else {
      return []
    }
    return [r, g, b, a].map { Int(($0 * 255).rounded()) }
  }

  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    host.overrideUserInterfaceStyle = .light
    host.updateTraitsIfNeeded()
    let s = host.snapshot!

    let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
    box.host = host
    box.tag = 1
    host.views[1] = box
    host.addSubview(box)
    var node = ExactSceneNode()
    node.node = 1; node.width = 320; node.height = 240
    s.nodes[1] = node

    var halfOpaque = ExactScenePaint()
    halfOpaque.background_light = 0xf2f2f7ff
    halfOpaque.background_dark = 0x1c1c1e80
    s.paints[1] = halfOpaque
    host.style(1)

    let vc = UIViewController()
    let content = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: 320))
    vc.view = content
    content.overrideUserInterfaceStyle = .light
    content.updateTraitsIfNeeded()
    var entry = ExactSceneEntry()
    entry.node = 1
    entry.visit = 7
    entry.modal_group = 1
    entry.presentation = UInt32(ScenePresentation.sheet.rawValue)
    host.entryByNode[1] = entry
    host.controllers[7] = vc

    let body = CGRect(x: 0, y: 0, width: 320, height: 240)
    let lightTraits = UITraitCollection(userInterfaceStyle: .light)

    // Light baseline: both FitSheet and InspectorPaint apply the opaque light fill.
    applyFitSheetGround(content, body, box.layer, traits: host.traitCollection)
    check(
      bytes(content.backgroundColor, in: lightTraits) == lightBytes,
      "FitSheet light baseline must match opaque light fill"
    )
    content.backgroundColor = .systemBackground
    paintInspectorSheet(host, 1)
    check(
      bytes(content.backgroundColor, in: lightTraits) == lightBytes,
      "InspectorPaint light baseline must match opaque light fill"
    )

    // Session flips dark BEFORE sheet content traits update (still .light).
    host.overrideUserInterfaceStyle = .dark
    host.updateTraitsIfNeeded()
    applyFitSheetGround(content, body, box.layer, traits: host.traitCollection)
    check(
      content.backgroundColor == .systemBackground,
      "FitSheet must use session traits when dark fill is translucent; got \(bytes(content.backgroundColor, in: lightTraits))"
    )
    content.backgroundColor = UIColor(red: 242 / 255, green: 242 / 255, blue: 247 / 255, alpha: 1)
    paintInspectorSheet(host, 1)
    check(
      content.backgroundColor == .systemBackground,
      "InspectorPaint must use session traits when dark fill is translucent; got \(bytes(content.backgroundColor, in: lightTraits))"
    )

    // Sheet catches up to .dark, then session flips back to .light BEFORE sheet updates.
    content.overrideUserInterfaceStyle = .dark
    content.updateTraitsIfNeeded()
    host.overrideUserInterfaceStyle = .light
    host.updateTraitsIfNeeded()
    applyFitSheetGround(content, body, box.layer, traits: host.traitCollection)
    check(
      bytes(content.backgroundColor, in: lightTraits) == lightBytes,
      "FitSheet must restore opaque light fill using session traits while sheet is still dark"
    )
    content.backgroundColor = .systemBackground
    paintInspectorSheet(host, 1)
    check(
      bytes(content.backgroundColor, in: lightTraits) == lightBytes,
      "InspectorPaint must restore opaque light fill using session traits while sheet is still dark"
    )

    // In landscape a page is as wide as its area, between the side safe areas.
    let narrow = CGRect(x: 0, y: 0, width: 200, height: 240)
    applyFitSheetGround(content, narrow, box.layer, traits: lightTraits, width: 200)
    check(
      bytes(content.backgroundColor, in: lightTraits) == lightBytes,
      "a page between side safe areas left the sheet bare")
    applyFitSheetGround(
      content, narrow, box.layer, traits: lightTraits, width: 216, base: .systemGroupedBackground)
    check(
      content.backgroundColor == .systemGroupedBackground,
      "a page short of its area must leave the sheet its own ground")
    check(
      pageGround(narrow, box.layer, lightTraits, in: CGRect(x: 0, y: 0, width: 200, height: 241))
        == nil, "a page short of its screen must leave it its own ground")
    print("HALF_OPAQUE_SHEET_PASSED")
    exit(0)
  }
}
"#;

#[test]
fn half_opaque_sheet_ground_uses_session_traits_without_colour_scopes_and_refuses_seeds() {
    let style = root().join("apple/swift/Style.swift");
    let fit_src = fs::read_to_string(root().join("apple/swift/FitSheet.swift")).unwrap();
    let inspector_src =
        fs::read_to_string(root().join("apple/panes/InspectorPaint.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let fit_path = tmp.path().join("FitSheet.swift");
    let inspector_path = tmp.path().join("InspectorPaint.swift");
    let harness_path = tmp.path().join("Harness.swift");
    fs::write(&fit_path, &fit_src).unwrap();
    fs::write(&inspector_path, &inspector_src).unwrap();
    fs::write(
        &harness_path,
        [BOX_HOST, HALF_OPAQUE_SHEET_HARNESS].concat(),
    )
    .unwrap();

    let bin = tmp.path().join("half_opaque_sheet");
    compile_scene(
        &[&style, &fit_path, &inspector_path, &harness_path],
        &bin,
        true,
        true,
    );
    let run = Command::new(&bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    let fit_seed_path = tmp.path().join("FitSheetSeed.swift");
    for (anchor, seed, failure) in [
        (
            "traits ?? content.traitCollection",
            "content.traitCollection",
            "FitSheet must use session traits when dark fill is translucent",
        ),
        (
            "width ?? content.bounds.width",
            "content.bounds.width",
            "a page between side safe areas left the sheet bare",
        ),
        (
            "var ground = base",
            "var ground = UIColor.systemBackground",
            "a page short of its area must leave the sheet its own ground",
        ),
    ] {
        let fit_seed = fit_src.replacen(anchor, seed, 1);
        assert_ne!(fit_seed, fit_src, "W1 FitSheet anchor must exist: {anchor}");
        fs::write(&fit_seed_path, &fit_seed).unwrap();
        compile_scene(
            &[&style, &fit_seed_path, &inspector_path, &harness_path],
            &bin,
            true,
            true,
        );
        let run = Command::new(&bin).output().unwrap();
        assert_eq!(run.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&run.stderr).contains(failure));
    }

    let inspector_seed = inspector_src.replacen(
        "sheetGroundTraits(host, content)",
        "content.traitCollection",
        1,
    );
    assert_ne!(
        inspector_seed, inspector_src,
        "W1 InspectorPaint traits anchor must exist"
    );
    let inspector_seed_path = tmp.path().join("InspectorPaintSeed.swift");
    fs::write(&inspector_seed_path, &inspector_seed).unwrap();
    compile_scene(
        &[&style, &fit_path, &inspector_seed_path, &harness_path],
        &bin,
        true,
        true,
    );
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr)
        .contains("InspectorPaint must use session traits when dark fill is translucent"));
}
