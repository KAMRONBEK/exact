//! Compilation, admission, and P9 isolation verification for app-owned Apple native views
//! (`apple/native-views/NativeViewHost.swift` + app `modules/apple/*.swift`, `LLP 1024`).
use std::fs;
#[cfg(target_os = "macos")]
use std::{path::Path, process::Command};

#[cfg(target_os = "macos")]
#[path = "native_views/map.rs"]
mod map;

#[cfg(target_os = "macos")]
#[path = "native_views/fields.rs"]
mod fields;

#[cfg(target_os = "macos")]
fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn ios_admission_accepts_native_view_with_swift_module_and_refuses_without() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"MapApp","app":{"id":"dev.exact.map","name":"MapApp"},"modules":["map-view"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"component App
  state last = ""
  action onMsg(msg: string)
    last = msg
  view
    column
      map-view city="sf" message=onMsg width=200 height=120 testId="map"
      text last testId="last"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();

    let missing = exact_apple_tool::admit_ios_plan(&plan, &app, false).unwrap_err();
    let [issue] = missing.as_slice() else {
        panic!("{missing:?}");
    };
    assert_eq!(
        issue.key.as_deref(),
        Some("host.ios.native-views.missing-module")
    );
    assert!(issue.message.contains("modules/apple/*.swift"));
    assert!(issue
        .guidance
        .as_deref()
        .unwrap()
        .contains("modules/apple/"));

    // Adding a Swift module under modules/apple/ admits the plan.
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(
        app.join("modules/apple/MapModule.swift"),
        r#"import UIKit
final class MapModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    ["map-view": ExactNativeFactory(for: MapModule.self) { _, props, events in MapInstance(props, events) }]
  }
}
let exactModule: ExactModule.Type = MapModule.self
final class MapInstance: ExactNativeInstance {
  private let box = UIView()
  init(_ props: [String: String], _ events: ExactNativeEvents) {
    super.init(events: events)
    try? setProps(props)
  }
  override var view: ExactNativeView { box }
  override func setProps(_ props: [String: String]) throws {}
}
"#,
    )
    .unwrap();
    let admitted = exact_apple_tool::admit_ios_plan(&plan, &app, false);
    assert!(admitted.is_ok(), "expected iOS admission: {admitted:?}");
}

#[cfg(target_os = "macos")]
#[test]
fn native_view_host_and_app_swift_module_typecheck_for_ios_simulator() {
    let temp = tempfile::tempdir().unwrap();
    let scene_h = temp.path().join("Scene.h");
    let bridge_h = temp.path().join("Bridge.h");
    let scene_swift = temp.path().join("Scene.swift");
    let stub = temp.path().join("Stubs.swift");
    let links = temp.path().join("Links.swift");
    let callers = temp.path().join("Callers.swift");
    let app_mod = temp.path().join("AppModule.swift");

    // Real generated scene C header and Swift enums/readers (`exact_scene`).
    fs::write(&scene_h, exact_scene::NATIVE_C_HEADER).unwrap();
    fs::write(
        &bridge_h,
        "#pragma once\n#define NATIVE_HINTS 1\n#include \"Session.h\"\n",
    )
    .unwrap();
    fs::write(&scene_swift, exact_scene::NATIVE_SWIFT).unwrap();

    // Minimal `SessionView` host shell paired with real `Snapshot.swift` and `NativeInput.swift`.
    fs::write(
        &stub,
        r#"import UIKit

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  func sessionError() -> String { "" }
  func refuse(_ message: String) {}
  func runPosted(shown: Bool = false, activation: Bool = false) {}
  func take() {}
  func frameView(_ view: UIView, _ frame: CGRect) { view.frame = frame }
}
"#,
    )
    .unwrap();

    // Real generated Links.swift hooks for `native_views == true`.
    fs::write(
        &links,
        format!(
            "import UIKit\n{}{}",
            exact_apple_tool::build::native_views::NAVIGATION_ITEM_HOOK,
            exact_apple_tool::build::native_views::NATIVE_VIEW_HOOKS
        ),
    )
    .unwrap();

    // Unqualified `extension SessionView` call sites matching Applier.swift, ApplierApply.swift,
    // RowRecycle.swift, and Style.swift alongside their private generic fallbacks.
    fs::write(
        &callers,
        r#"import UIKit

extension SessionView {
  func verifyNativeViewHooks(_ id: UInt32, _ view: UIView, _ layer: CALayer?) -> Bool {
    projectNativeNavigationItem(self, UIViewController())
    _ = nativeViewType(self)
    nativeViewFace(self, id)
    nativeViewAnimations(self, true)
    _ = frameNewNativeView(self, view, .zero)
    clipNativeViewCornersHook(self, id, layer)
    let isNative = isNativeViewHook(self, view)
    retireNativeView(self, view, keepingDisplay: false)
    resetRecycledNativeView(self, view)
    disposeNativeViews(self)
    return isNative
  }
}

@inline(__always) private func projectNativeNavigationItem<T: UIView>(_: T, _: UIViewController) {}
@inline(__always) private func nativeViewType<T: UIView>(_: T) -> UIView.Type? { nil }
@inline(__always) private func nativeViewFace<T: UIView>(_: T, _: UInt32) {}
@inline(__always) private func nativeViewAnimations<T: UIView>(_: T, _: Bool) {}
@inline(__always) private func frameNewNativeView<T: UIView>(_: T, _: UIView, _: CGRect) -> Bool { false }
@inline(__always) private func clipNativeViewCornersHook<T: UIView>(_: T, _: UInt32, _: CALayer?) {}
@inline(__always) private func isNativeViewHook<T: UIView>(_: T, _: UIView) -> Bool { false }
@inline(__always) private func retireNativeView<T: UIView>(_: T, _: UIView, keepingDisplay: Bool) {}
@inline(__always) private func resetRecycledNativeView<T: UIView>(_: T, _: UIView) {}
@inline(__always) private func disposeNativeViews<T: UIView>(_: T) {}
"#,
    )
    .unwrap();

    // App-owned Swift module matching `contract/reference/docs/recipes/native-views.md` verbatim style.
    fs::write(
        &app_mod,
        r#"import UIKit

final class DemoMapModule: ExactModule, ExactNavigationItemObserver {
  func updateNavigationItem(for controller: UIViewController) {
    controller.navigationItem.prompt = "Map"
  }
  override class var views: [String: ExactNativeFactory] {
    [
      "map-view": ExactNativeFactory(for: DemoMapModule.self) { mod, props, events in
        DemoMapInstance(mod, props, events)
      }
    ]
  }
  override func call(_ request: [String: Any]) throws -> [String: Any] {
    ["ok": true]
  }
}
let exactModule: ExactModule.Type = DemoMapModule.self
@MainActor func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? { (exactModule, tag) }

final class DemoMapInstance: ExactNativeInstance {
  private let surface = UIView()
  private let owner: DemoMapModule
  private var ticket: ExactTicket?
  init(_ owner: DemoMapModule, _ props: [String: String], _ events: ExactNativeEvents) {
    self.owner = owner
    super.init(events: events)
    try? setProps(props)
    events.intrinsicSize(CGSize(width: 320, height: 180))
    events.load()
    ticket = owner.context.frames { _ in }
  }
  override var view: ExactNativeView { surface }
  override var containerAutoresizingMask: UIView.AutoresizingMask { .flexibleHeight }
  override func setProps(_ props: [String: String]) throws {
    surface.accessibilityValue = props["city"]
  }
  override func destroy() {
    ticket?.stop()
    ticket = nil
  }
}
"#,
    )
    .unwrap();

    let sdk = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun iphonesimulator sdk path");
    assert!(sdk.status.success(), "missing iphonesimulator SDK");
    let sdk_path = String::from_utf8_lossy(&sdk.stdout).trim().to_owned();

    let include_dir = repo_root().join("apple/include");
    let snapshot_swift = repo_root().join("apple/swift/Snapshot.swift");
    let native_input_swift = repo_root().join("apple/swift/NativeInput.swift");
    let host_swift = repo_root().join("apple/native-views/NativeViewHost.swift");
    let out = Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "swiftc",
            "-typecheck",
            "-parse-as-library",
            "-swift-version",
            "5",
            "-sdk",
            &sdk_path,
            "-target",
            "arm64-apple-ios16.0-simulator",
            "-I",
        ])
        .arg(&include_dir)
        .arg("-I")
        .arg(temp.path())
        .arg("-import-objc-header")
        .arg(&bridge_h)
        .arg(&scene_swift)
        .arg(&snapshot_swift)
        .arg(repo_root().join("apple/scene/SceneReads.swift"))
        .arg(&native_input_swift)
        .arg(&stub)
        .arg(&links)
        .arg(&callers)
        .arg(repo_root().join("modules/apple-runtime/ExactAppModules.swift"))
        .arg(repo_root().join("apple/native-views/NativeProviders.swift"))
        .arg(repo_root().join("apple/native-views/NativeMount.swift"))
        .arg(&host_swift)
        .arg(&app_mod)
        .output()
        .expect("run swiftc typecheck");
    assert!(
        out.status.success(),
        "NativeViewHost.swift + Links.swift + app module failed to typecheck:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires macOS Xcode + iOS Simulator runtime"]
fn native_mount_applies_changed_props_and_restores_masks() -> exact_apple_tool::Result<()> {
    let sdk_out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun iphonesimulator sdk path");
    assert!(sdk_out.status.success(), "missing iphonesimulator SDK");
    let sdk = String::from_utf8_lossy(&sdk_out.stdout).trim().to_owned();
    let target = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios17.0-simulator"
    } else {
        "x86_64-apple-ios17.0-simulator"
    };

    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("ContainerMaskHarness.swift");
    let runtime = temp.path().join("ExactAppModules.swift");
    fs::write(
        &runtime,
        concat!(
            include_str!("../../../modules/apple-runtime/ExactAppModules.swift"),
            include_str!("native_views/frames/Clock.swift")
        ),
    )?;
    fs::write(
        &harness,
        r#"
import Foundation
import UIKit

enum SceneNativeEvent: UInt32 {
  case activate = 1, controlchange, hoverenter, hoverleave, focus, blur, key, submit, load, message
}

struct TestError: Error {}

final class MaskModule: ExactModule {
  var refused = 0
  override class var views: [String: ExactNativeFactory] {
    [
      "masked": ExactNativeFactory(for: MaskModule.self) { _, props, events in
        if props["fail"] == "1" { throw TestError() }
        return MaskedInstance(props, events)
      },
      "empty": ExactNativeFactory(for: MaskModule.self) { module, _, events in
        let instance = EmptyInstance(events: events)
        instance.onDestroy = { module.refused += 1 }
        return instance
      },
      "panel": ExactNativeFactory(for: MaskModule.self) { _, _, events in
        PanelInstance(events: events)
      },
      "plain": ExactNativeFactory(for: MaskModule.self) { _, _, events in
        PlainInstance(events: events)
      },
    ]
  }
}

final class EmptyInstance: ExactNativeInstance {
  var onDestroy: (() -> Void)?
  override var viewController: UIViewController? { nil }
  override func destroy() { onDestroy?() }
}

final class MaskedInstance: ExactNativeInstance, ExactTouchOwner {
  func claims(_ touch: UITouch) -> Bool { touch.type == .pencil }
  // This probe runs without a window, so UIKit has no presented frame to snapshot.
  private final class Surface: UIView {
    override func snapshotView(afterScreenUpdates update: Bool) -> UIView? {
      precondition(!update && superview != nil)
      return UIView(frame: bounds)
    }
  }
  private let surface = Surface()
  private var mask: UIView.AutoresizingMask = .flexibleHeight
  private(set) var titleLengths: [Int] = []
  init(_ props: [String: String], _ events: ExactNativeEvents) {
    super.init(events: events)
    try? setProps(props)
  }
  override var view: ExactNativeView { surface }
  override var containerAutoresizingMask: UIView.AutoresizingMask { mask }
  override func setProps(_ props: [String: String]) throws {
    if let title = props["title"] { titleLengths.append(title.utf16.count) }
    if props["mode"] == "both" {
      mask = [.flexibleWidth, .flexibleHeight]
    } else if props["mode"] == "none" {
      mask = []
    } else {
      mask = .flexibleHeight
    }
  }
}

func embedsControllers(_: NativeMount.Type) -> Bool { true }

final class PanelInstance: ExactNativeInstance {
  final class Panel: UIViewController {
    var moves: [String] = []
    override func didMove(toParent parent: UIViewController?) {
      super.didMove(toParent: parent)
      moves.append(parent == nil ? "removed" : "added")
    }
  }
  let panel = Panel()
  override var viewController: UIViewController? { panel }
  override func destroy() { panel.moves.append("destroyed") }
}

final class PlainInstance: ExactNativeInstance {
  private let surface = UIView()
  override init(events: ExactNativeEvents) { super.init(events: events) }
  override var view: ExactNativeView { surface }
}

@MainActor func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {
  if tag == "lookup.empty" { return (MaskModule.self, "empty") }
  return ["masked", "plain", "panel"].contains(tag) ? (MaskModule.self, tag) : nil
}

@main
@MainActor
struct ContainerMaskMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() async {
    let owner = NSObject()
    let host = AppModuleHost.owned(by: owner)
    let superview = UIView(frame: CGRect(x: 0, y: 0, width: 200, height: 100))
    let container = UIView(frame: CGRect(x: 0, y: 0, width: 200, height: 100))
    superview.addSubview(container)

    let mount = NativeMount()
    // 1. Mount applies containerAutoresizingMask and resizes container + child with superview.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 1, payload: "masked\0{}", accepted: true) { _, _ in }
    check(mount.instance is ExactTouchOwner, "mounted policy missing")
    check(container.autoresizingMask == .flexibleHeight, "mount must apply containerAutoresizingMask")
    superview.bounds = CGRect(x: 0, y: 0, width: 200, height: 180)
    superview.layoutIfNeeded()
    check(abs(container.frame.height - 180) < 0.5, "superview resize must resize container via mask")
    check(abs((mount.instance?.view.frame.height ?? 0) - 180) < 0.5, "child must follow container resize")

    // 2. In-place setProps updates and clears containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 1, payload: "masked\0{\"mode\":\"both\"}", accepted: true) { _, _ in }
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "in-place setProps must update mask")
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 1, payload: "masked\0{\"mode\":\"none\"}", accepted: true) { _, _ in }
    check(container.autoresizingMask == [], "in-place setProps must clear mask when empty")

    // 3. Unacknowledged revision rollback resets containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 2, payload: "masked\0{}", accepted: false) { _, _ in }
    check(container.autoresizingMask == .flexibleHeight, "staged mount must apply mask")
    host.applied(false)
    check(container.autoresizingMask == [], "refusal rollback must reset containerAutoresizingMask")

    // 4. Empty tag name resets containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 3, payload: "masked\0{}", accepted: true) { _, _ in }
    check(container.autoresizingMask == .flexibleHeight, "remount must apply mask")
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 4, payload: "", accepted: true) { _, _ in }
    check(container.autoresizingMask == [], "empty tag teardown must reset containerAutoresizingMask")

    // 5. Creation failure resets containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 5, payload: "masked\0{}", accepted: true) { _, _ in }
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 6, payload: "masked\0{\"fail\":\"1\"}", accepted: true) { _, _ in }
    check(container.autoresizingMask == [], "creation failure must reset containerAutoresizingMask")

    // 6. Unregistered tag error after teardown resets containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 7, payload: "masked\0{}", accepted: true) { _, _ in }
    do {
      try mount.configure(owner: owner, parent: container, node: 1, generation: 8, payload: "unknown\0{}", accepted: true) { _, _ in }
      check(false, "unknown tag must throw")
    } catch {}
    check(container.autoresizingMask == [], "reconfigure error must reset containerAutoresizingMask")

    // 7. Explicit teardown resets containerAutoresizingMask.
    try! mount.configure(owner: owner, parent: container, node: 1, generation: 9, payload: "masked\0{}", accepted: true) { _, _ in }
    mount.teardown()
    check(mount.instance == nil, "teardown must drop the touch owner")
    check(container.autoresizingMask == [], "teardown must reset containerAutoresizingMask")

    // 8. Default empty mask preserves an externally installed autoresizingMask (e.g. tab accessory).
    container.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    try! mount.configure(owner: owner, parent: container, node: 2, generation: 1, payload: "plain\0{}", accepted: true) { _, _ in }
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "default empty mask must not clobber external mask")
    mount.teardown()
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "teardown of default mask must preserve external mask")

    // 9. Tab accessory adoption and release compose cleanly with module mask updates (B2).
    container.autoresizingMask = []
    try! mount.configure(owner: owner, parent: container, node: 3, generation: 1, payload: "masked\0{}", accepted: true) { _, _ in }
    check(container.autoresizingMask == .flexibleHeight, "initial module mask must be flexibleHeight")
    mount.setAccessoryAdopted(true, on: container)
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "accessory adoption must set both flexible dimensions")
    // Empty props update while adopted must NOT clear accessory mask.
    try! mount.configure(owner: owner, parent: container, node: 3, generation: 1, payload: "masked\0{\"mode\":\"none\"}", accepted: true) { _, _ in }
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "empty props update while adopted must keep accessory mask")
    superview.bounds = CGRect(x: 0, y: 0, width: 260, height: 220)
    superview.layoutIfNeeded()
    check(abs(container.frame.width - 260) < 0.5 && abs(container.frame.height - 220) < 0.5, "adopted container must track wrapper width and height")
    // Request flexibleHeight again while adopted, then release without props change.
    try! mount.configure(owner: owner, parent: container, node: 3, generation: 1, payload: "masked\0{}", accepted: true) { _, _ in }
    mount.setAccessoryAdopted(false, on: container)
    check(container.autoresizingMask == .flexibleHeight, "accessory release must restore active module mask")
    // Identical masks from both owners then release must retain module's both-dimensions mask.
    try! mount.configure(owner: owner, parent: container, node: 3, generation: 1, payload: "masked\0{\"mode\":\"both\"}", accepted: true) { _, _ in }
    mount.setAccessoryAdopted(true, on: container)
    mount.setAccessoryAdopted(false, on: container)
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "accessory release must preserve identical module mask")
    // Rejected update while adopted must keep accessory mask until release, then restore empty.
    mount.setAccessoryAdopted(true, on: container)
    try! mount.configure(owner: owner, parent: container, node: 3, generation: 2, payload: "masked\0{}", accepted: false) { _, _ in }
    host.applied(false)
    check(container.autoresizingMask == [.flexibleWidth, .flexibleHeight], "rejected update while adopted must keep accessory mask")
    mount.setAccessoryAdopted(false, on: container)
    check(container.autoresizingMask == [], "release after rejected update must restore external empty mask")

    // 10. Both spellings of が look the same but occupy different UTF-16 ranges.
    func setTitle(_ title: String) {
      try! mount.configure(
        owner: owner, parent: container, node: 4, generation: 1,
        payload: "masked\0{\"title\":\"\(title)\"}", accepted: true
      ) { _, _ in }
    }
    setTitle("\u{304C}")
    let instance = mount.instance as! MaskedInstance
    let decomposed = "\u{304B}\u{3099}"
    setTitle(decomposed)
    check(instance.titleLengths == [1, 2], "expected UTF-16 lengths [1, 2], got \(instance.titleLengths)")
    setTitle(decomposed)
    check(mount.instance === instance && instance.titleLengths == [1, 2], "identical props must skip setProps")
    let overlay = UIView(frame: container.bounds)
    container.addSubview(overlay)
    overlay.layer.zPosition = 2
    instance.view.layer.zPosition = 2
    mount.teardown(keepingDisplay: true)
    check(mount.instance == nil && instance.view.superview == nil, "departure kept the native instance")
    check(container.subviews.count == 2 && container.subviews.last === overlay,
          "departure moved the native picture above the overlay")
    let picture = container.subviews[0]
    check(picture.layer.zPosition == 2 && picture.frame == instance.view.frame,
          "departure changed the native picture's geometry")
    check(!picture.isUserInteractionEnabled && picture.accessibilityElementsHidden,
          "departure left the native picture interactive")
    picture.removeFromSuperview()
    setTitle(decomposed)
    mount.instance!.view.isHidden = true
    mount.teardown(keepingDisplay: true)
    check(container.subviews == [overlay], "departure revealed a hidden native view")

    func finishPlacement() async {
      await withCheckedContinuation { done in
        DispatchQueue.main.async { done.resume() }
      }
    }
    let first = UIViewController()
    let next = UIViewController()
    let box = UIView(frame: container.bounds)
    first.view.addSubview(box)
    try! mount.configure(owner: owner, parent: box, node: 4, generation: 1, payload: "panel") { _, _ in }
    let panel = (mount.instance as! PanelInstance).panel
    mount.contain(in: nil)
    check(box.subviews.isEmpty, "installed a view without a parent controller")
    mount.contain(in: first)
    await finishPlacement()
    check(panel.moves == ["added"], "missing didMove after installing the child")
    box.removeFromSuperview()
    mount.contain(in: nil)
    check(panel.parent === first && panel.view.superview === box, "a temporary detachment retired the child")
    first.view.addSubview(box)
    mount.contain(in: first)
    await finishPlacement()
    check(panel.moves == ["added"], "reattaching to the same page repeated containment")
    next.view.addSubview(box)
    mount.contain(in: next)
    await finishPlacement()
    check(first.children.isEmpty && panel.parent === next && panel.view.frame == box.bounds,
          "the controller did not follow its container")
    host.applied(false)
    check(panel.moves == ["added", "removed", "added", "removed", "destroyed"]
          && next.children.isEmpty && box.subviews.isEmpty, "rollback left a child mounted")

    try! mount.configure(owner: owner, parent: box, node: 4, generation: 2, payload: "panel", accepted: true) { _, _ in }
    mount.contain(in: next)
    await finishPlacement()
    let parked = (mount.instance as! PanelInstance).panel
    let parking = UIView()
    parking.addSubview(parked.view)
    mount.teardown()
    check(parked.parent == nil && parked.view.superview === parking,
          "teardown must release the controller and leave a parked view in place")

    try! mount.configure(owner: owner, parent: box, node: 4, generation: 3, payload: "panel", accepted: true) { _, _ in }
    let retired = (mount.instance as! PanelInstance).panel
    mount.contain(in: next)
    mount.teardown()
    await finishPlacement()
    check(retired.moves == ["removed", "destroyed"], "a late didMove reached a retired child")

    do {
      try mount.configure(owner: owner, parent: box, node: 5, generation: 1, payload: "lookup.empty") { _, _ in }
      check(false, "accepted a widget without a view or controller")
    } catch let error as NativeViewRefusal {
      check(error.description.contains("lookup.empty") && error.description.contains("viewController or view"),
            "missing widget refusal must name the module and remedy")
    } catch {
      check(false, "wrong refusal for missing view")
    }
    host.applied(false)
    check((host.module(MaskModule.self) as! MaskModule).refused == 1 && mount.events == nil,
          "the refused instance must be destroyed once")
    let clock = host.module(MaskModule.self)!.context
    await clock.checkFrames(owner)
    print("NATIVE_CONTAINER_MASK_PASSED")
    exit(0)
  }
}
"#,
    )
    .unwrap();

    let mount_src =
        fs::read_to_string(repo_root().join("apple/native-views/NativeMount.swift")).unwrap();
    let compile = |src: &str, name: &str| -> std::path::PathBuf {
        let mount_path = temp.path().join(format!("{name}-NativeMount.swift"));
        let bin = temp.path().join(name);
        fs::write(&mount_path, src).unwrap();
        let build = Command::new("xcrun")
            .args([
                "--sdk",
                "iphonesimulator",
                "swiftc",
                "-parse-as-library",
                "-swift-version",
                "5",
                "-sdk",
                &sdk,
                "-target",
                target,
            ])
            .arg(&runtime)
            .arg(repo_root().join("apple/native-views/NativeProviders.swift"))
            .arg(&mount_path)
            .arg(&harness)
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("compile container mask probe");
        assert!(
            build.status.success(),
            "swiftc failed for {name}:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        bin
    };

    let control_bin = compile(&mount_src, "control");

    // W1 negative control 1: disabling applyEffectiveMask write MUST fail mount check.
    let sync_anchor = "        parent.autoresizingMask = effective\n";
    assert_eq!(mount_src.matches(sync_anchor).count(), 1);
    let seeded_sync = mount_src.replacen(sync_anchor, "", 1);
    let w1_sync_bin = compile(&seeded_sync, "w1-sync-seed");

    // W1 negative control 2: omitting teardown mask reset MUST fail rollback check.
    let teardown_anchor = "      requestedMask = []\n      if let parent = container { applyEffectiveMask(parent) }\n";
    assert_eq!(mount_src.matches(teardown_anchor).count(), 1);
    let seeded_teardown = mount_src.replacen(teardown_anchor, "", 1);
    let w1_teardown_bin = compile(&seeded_teardown, "w1-teardown-seed");

    let did_move = "controller.didMove(toParent: owner)";
    assert_eq!(mount_src.matches(did_move).count(), 1);
    let incomplete = compile(&mount_src.replace(did_move, ""), "incomplete-child");

    let mut device = exact_apple_tool::simulator::Simulator::named("native-container-mask")?;
    let outcome = (|| -> exact_apple_tool::Result<()> {
        let run = |bin: &Path| {
            Command::new("xcrun")
                .args(["simctl", "spawn", &device.id, bin.to_str().unwrap()])
                .output()
                .map_err(|e| exact_apple_tool::Failure::from(format!("simctl spawn failed: {e}")))
        };

        let control = run(&control_bin)?;
        assert!(
            control.status.success()
                && String::from_utf8_lossy(&control.stdout)
                    .contains("NATIVE_CONTAINER_MASK_PASSED"),
            "control container mask probe failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&control.stdout),
            String::from_utf8_lossy(&control.stderr)
        );

        let child = run(&incomplete)?;
        let error = String::from_utf8_lossy(&child.stderr);
        assert!(
            !child.status.success()
                && error.contains("FAIL: missing didMove after installing the child"),
            "missing didMove escaped containment check: {error}"
        );

        let w1_sync = run(&w1_sync_bin)?;
        let w1_sync_err = String::from_utf8_lossy(&w1_sync.stderr);
        assert!(
            !w1_sync.status.success()
                && w1_sync_err.contains("FAIL: mount must apply containerAutoresizingMask"),
            "W1 syncContainerMask seed must fail mount check, stderr:\n{w1_sync_err}"
        );

        let w1_teardown = run(&w1_teardown_bin)?;
        let w1_teardown_err = String::from_utf8_lossy(&w1_teardown.stderr);
        assert!(
            !w1_teardown.status.success()
                && w1_teardown_err
                    .contains("FAIL: refusal rollback must reset containerAutoresizingMask"),
            "W1 teardown seed must fail rollback check, stderr:\n{w1_teardown_err}"
        );
        Ok(())
    })();
    let deleted = device.delete();
    outcome?;
    deleted
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a Core app and opens it on an owned iOS simulator"]
fn standalone_native_view_reaches_contract_and_preserves_its_accessibility_subtree(
) -> exact_apple_tool::Result<()> {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Panel","app":{"id":"dev.exact.panel","name":"Panel"},"modules":["city-panel"]}"#,
    ).unwrap();
    // No links, fields, test identifiers or accessibility roles to select extra input paths.
    let source = app.join("app.contract");
    fs::write(
        &source,
        r#"component App:
  state city = "sf"
  action receive(value: string):
    city = value
  view:
    main:
      city-panel city=city message=receive width=200 height=120
"#,
    )
    .unwrap();
    fs::write(app.join("modules/apple/Panel.swift"), r#"import UIKit
let exactModule: ExactModule.Type = PanelModule.self
final class PanelModule: ExactModule {
  var rejected = false
  var destroyed = false
  override class var views: [String: ExactNativeFactory] {
    ["city-panel": ExactNativeFactory(for: PanelModule.self) { module, props, events in
      Panel(module, props["city"]!, events)
    }]
  }
}
final class Panel: ExactNativeInstance {
  let control = UIButton()
  let module: PanelModule
  override var view: UIView { control }
  init(_ module: PanelModule, _ city: String, _ events: ExactNativeEvents) {
    self.module = module
    super.init(events: events)
    if city == "oslo" {
      precondition(module.rejected && module.destroyed)
    }
    DispatchQueue.main.async { [weak self] in self?.events.message(city == "sf" ? "oslo" : "tokyo") }
  }
  override func destroy() { module.destroyed = true }
  override func setProps(_ props: [String: String]) throws {
    if props["city"] == "oslo" {
      module.rejected = true
      throw CocoaError(.userCancelled)
    }
    guard props["city"] == "tokyo" else { return }
    precondition(module.rejected && module.destroyed)
    DispatchQueue.main.async { [weak self] in
      guard let box = self?.control.superview else { return }
      var ancestor = box.superview
      while let parent = ancestor {
        if let session = parent as? SessionView {
          let visible = session.accessibleContent(nil).contains { ($0 as? UIView) === box }
          let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
          let result = visible ? "visible" : "missing"
          try? result.write(to: dir.appendingPathComponent("result"), atomically: true, encoding: .utf8)
          return
        }
        ancestor = parent.superview
      }
    }
  }
}
"#).unwrap();
    run_native_panel(&source, "panel")
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "drives native view clipping on an owned iOS simulator"]
fn native_view_clips_follow_the_scene_and_clear_on_reuse() -> exact_apple_tool::Result<()> {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Clip","app":{"id":"dev.exact.clip","name":"Clip"},"modules":["clip-panel"]}"#,
    )
    .unwrap();
    let source = app.join("app.contract");
    fs::write(
        &source,
        r#"component App:
  view:
    main:
      column:
        clip-panel width=200 height=56
        clip-panel width=200 height=56 border-radius=12
        clip-panel width=200 height=56 overflow="hidden"
        clip-panel width=200 height=56 overflow="hidden" border-radius=15
"#,
    )
    .unwrap();
    fs::write(
        app.join("modules/apple/Clip.swift"),
        include_str!("appearance/NativeViewClip.swift"),
    )
    .unwrap();
    run_native_panel(&source, "clip")
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "drives intrinsic measurements on an owned iOS simulator"]
fn native_view_measures_during_creation_and_after_mount() -> exact_apple_tool::Result<()> {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(app.join("app.json"), r#"{"name":"Size","app":{"id":"dev.exact.size","name":"Size"},"modules":["measured-panel","split-word","busy-panel"]}"#).unwrap();
    let source = app.join("app.contract");
    fs::write(&source, include_str!("appearance/NativeViewSize.contract")).unwrap();
    fs::write(
        app.join("modules/apple/Size.swift"),
        include_str!("appearance/NativeViewSize.swift"),
    )
    .unwrap();
    run_native_panel(&source, "size")
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "fits a wrapping field before placement on the iOS simulator"]
fn native_view_measures_proposed_widths() -> exact_apple_tool::Result<()> {
    let temp = tempfile::tempdir()?;
    let app = temp.path();
    fs::create_dir_all(app.join("modules/apple"))?;
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.fit","name":"Fit"},"modules":["wrapping-field"]}"#,
    )?;
    let source = app.join("app.contract");
    fs::write(&source, include_str!("appearance/ProposedSize.contract"))?;
    fs::write(
        app.join("modules/apple/Fit.swift"),
        include_str!("appearance/ProposedSize.swift"),
    )?;
    run_native_panel(&source, "fit")
}

#[cfg(target_os = "macos")]
fn run_native_panel(source: &Path, fixture: &str) -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build, simulator::Simulator};
    use std::time::{Duration, Instant};
    let name = format!("native-{fixture}-{}", std::process::id());
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        &name,
        source,
    )?;
    assert_eq!(
        product.bundle.join("ExactModules.json").is_file(),
        matches!(fixture, "local-modules" | "document" | "protocol")
    );
    if fixture == "document" {
        local_fixture::verify_document(&product.bundle);
    }
    let mut device = Simulator::fresh_named(&name)?;
    let result = (|| -> exact_apple_tool::Result<_> {
        device.install(&product)?;
        let report = device.documents(&product)?.join("result");
        let args: &[&str] = if fixture == "protocol" {
            &["--url", "sample://p/abc"]
        } else {
            &[]
        };
        device.start(&product, args)?;
        let deadline = Instant::now() + Duration::from_secs(12);
        while !report.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(fs::read_to_string(report).ok())
    })();
    device.delete()?;
    assert_eq!(result?.as_deref(), Some("visible"));
    Ok(())
}

#[cfg(target_os = "macos")]
#[path = "native_views/browser.rs"]
mod browser;
#[cfg(target_os = "macos")]
#[path = "native_views/context.rs"]
mod context;
#[cfg(target_os = "macos")]
#[path = "native_views/fixture.rs"]
mod local_fixture;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links a local Swift module with the iOS Simulator SDK"]
fn local_module_can_use_system_apis_without_linking_optional_hosts() -> exact_apple_tool::Result<()>
{
    use exact_apple_tool::{build::build_simulator_app, selection::SymbolIndex};
    let dir = tempfile::tempdir()?;
    let app = dir.path();
    let module = app.join("modules/probe");
    fs::create_dir_all(module.join("ios"))?;
    fs::write(
        app.join("app.json"),
        r#"{"app":{"name":"Probe","id":"dev.exact.probe"},"packages":["local/probe"]}"#,
    )?;
    let source = app.join("app.contract");
    fs::write(
        &source,
        r#"use probe-view from "local/probe"
component App:
  view:
    probe-view label="Probe" width=100 height=100
"#,
    )?;
    fs::write(
        module.join("module.contract"),
        "module:\n  view probe-view:\n    prop label: string\n",
    )?;
    let provider = module.join("ios/Probe.swift");
    let swift = r#"import AVFoundation
import CoreText
import ExactAppModules
import UIKit

final class ProbeModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Panel.tag: Panel.factory { _, events in Panel(events: events) }]
  }
}

final class Panel: LocalProbe_ProbeView {
  // This widget has no override var viewController.
  let control = FilePreview()
  override var view: UIView { control }
  override func update(_ props: Props) throws { control.accessibilityLabel = props.label }
}

final class FrameHealthTap {}
final class ImageLoader {}
final class SceneAudioView {}
@objc(InlineSearch) final class InlineSearch: NSObject {}

final class FilePreview: UIView, UISceneDelegate {
  func sceneDidBecomeActive(_ scene: UIScene) {
    guard #available(iOS 26, *), let windowScene = scene as? UIWindowScene else { return }
    let link = UIUpdateLink(windowScene: windowScene)
    link.isEnabled = true
    let classes: [AnyClass] = [
      FrameHealthTap.self, ImageLoader.self, SceneAudioView.self, InlineSearch.self,
      UIColorPickerViewController.self, AVQueuePlayer.self, AVPlayerLooper.self,
      UIGlassEffect.self, UIGlassContainerEffect.self, UIRefreshControl.self, UITabAccessory.self,
    ]
    print(classes)
    if let url = Bundle.main.url(forResource: "App", withExtension: "ttf") {
      CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
    }
  }
}
"#;
    fs::write(provider, swift)?;
    let product = build_simulator_app("module-system-apis", &source)?;
    let symbols = fs::read_to_string(product.bundle.with_file_name("symbols.txt"))?;
    let index = SymbolIndex::parse(&symbols)?;
    for selector in [
        "addChildViewController:",
        "didMoveToParentViewController:",
        "willMoveToParentViewController:",
        "removeFromParentViewController",
    ] {
        assert!(!symbols.contains(selector), "plain view linked {selector}");
    }
    for name in [
        "FilePreview",
        "FrameHealthTap",
        "ImageLoader",
        "SceneAudioView",
        "InlineSearch",
        "UIUpdateLink",
        "UIColorPickerViewController",
        "AVQueuePlayer",
        "AVPlayerLooper",
        "UIGlassEffect",
        "UIGlassContainerEffect",
        "UIRefreshControl",
        "UITabAccessory",
        "CTFontManagerRegisterFontsForURL",
        "sceneDidBecomeActive",
    ] {
        assert!(index.has_root(name), "fixture did not link {name}");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds two providers and opens the app on an owned iOS simulator"]
fn local_packages_deliver_a_typed_event_and_answer_a_call() -> exact_apple_tool::Result<()> {
    let app = tempfile::tempdir().unwrap();
    local_fixture::create(app.path(), "ios");
    use exact_js_ts_build::{build_with_default_tools, compile_to_ibc, BuildMode, BuildRequest};
    let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
    let built = build_with_default_tools(&BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: &contract::typescript(&plan).unwrap(),
        expected_sources: &["lookup".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    })
    .unwrap();
    fs::write(app.path().join("app.ibc"), compile_to_ibc(&built).unwrap()).unwrap();
    run_native_panel(&app.path().join("app.contract"), "local-modules")
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds Shop and opens its search route on an owned iOS simulator"]
fn shop_loads_local_modules_in_the_search_tab() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build, simulator::Simulator};
    let name = format!("native-shop-{}", std::process::id());
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        &name,
        &repo_root().join("apps/shop/app.contract"),
    )?;
    let receipt = fs::read_to_string(product.bundle.join("ExactModules.json")).unwrap();
    assert!(receipt.contains("local/item-entry"));
    assert!(
        !receipt.contains("local/item-code"),
        "the item code library must not also open as a native adapter"
    );
    let mut device = Simulator::fresh_named(&name)?;
    let result = (|| -> exact_apple_tool::Result<_> {
        device.install(&product)?;
        let (tree, pid) = device.launch(&product, "shop-search.json", &["--url", "/search"])?;
        device.stop(pid)?;
        Ok(tree)
    })();
    device.delete()?;
    let tree = result?;
    let session = &tree["sessions"][0];
    assert_eq!(session["refusal"], "");
    let entry = session["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["class"] == "SceneNativeViewContainer")
        .expect("Shop item-entry mounted");
    assert_eq!(entry["frame"][3], 44);
    assert!(entry["frame"][2].as_f64().unwrap() > 0.0);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a signed PDFKit framework and opens it on an owned iOS simulator"]
fn embedded_framework_drives_and_retires_a_pdf_view() -> exact_apple_tool::Result<()> {
    let app = tempfile::tempdir().unwrap();
    local_fixture::document(app.path(), "ios");
    run_native_panel(&app.path().join("app.contract"), "document")
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "launches a routed URL on an owned simulator and checks its first typed request"]
fn cold_protocol_link_reaches_the_routed_provider() -> exact_apple_tool::Result<()> {
    let app = tempfile::tempdir().unwrap();
    local_fixture::cold_route(app.path(), "ios");
    run_native_panel(&app.path().join("app.contract"), "protocol")
}

#[cfg(target_os = "macos")]
#[path = "support/ui.rs"]
mod xctest;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "draws through guide changes and rotation on an owned iOS simulator"]
fn transparent_ink_keeps_strokes_and_receives_touches_above_a_button(
) -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "ink",
        "appearance/ink/app.contract",
        "testInk",
        include_str!("appearance/ink/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "taps native settings cells on an owned iOS simulator"]
fn settings_rows_route_each_selection_once() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "settings-rows",
        "settings_rows/app.contract",
        "testSelectRows",
        include_str!("settings_rows/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "reads selected App Entities after their rows recycle on an owned simulator"]
fn selected_entities_outlive_their_rows() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "library-entities",
        "list/entities/app.contract",
        "testSelectedEntities",
        include_str!("list/entities/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "counts the observations of a Swift provider on an owned simulator"]
fn readers_of_one_stream_share_an_observation() -> exact_apple_tool::Result<()> {
    let steps = include_str!("native_views/streams/steps.swift");
    check_native_fixture(
        "streams",
        "native_views/streams/app.contract",
        "testTwoReadersShareAnObservation",
        &include_str!("native_views/streams/Observe.swift").replace("STEPS", steps),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens registered URLs in an installed iOS app and reopens its preferences"]
fn preference_links_survive_a_process_restart() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "diary-preferences",
        "diary_preferences/app.contract",
        "testLinksCommitPreferencesAcrossLaunch",
        include_str!("diary_preferences/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[path = "native_views/simulator.rs"]
mod simulator;
#[cfg(target_os = "macos")]
use simulator::{check_fixture_on, check_native_fixture};

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the native view fixture for Simulator"]
fn manifest_id_reaches_the_bundle_and_both_keychain_sections() -> exact_apple_tool::Result<()> {
    let source = repo_root().join("apple/tool/tests/diary_preferences/app.contract");
    let name = format!("diary-identity-{}", std::process::id());
    let product = exact_apple_tool::build::build_simulator_app(&name, &source)?;
    let id = "dev.exact.diary.preferences";
    assert_eq!(product.identifier, id);
    let plist = fs::read_to_string(product.bundle.join("Info.plist")).unwrap();
    assert!(plist.contains(&format!(
        "<key>CFBundleIdentifier</key><string>{id}</string>"
    )));
    simulator::check_keychain_sections(&product.executable, &[(id, 2)])
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links the Supabase example for both Apple hosts and runs its Swift calls on macOS"]
fn supabase_through_generated_calls() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, run_swift_in, strings};
    let app = repo_root().join("android/hybrid/tests/fixtures/supabase");
    for (host, sdk_name, triple) in [
        ("ios", "iphonesimulator", "arm64-apple-ios17.0-simulator"),
        ("macos", "macosx", "arm64-apple-macos14"),
    ] {
        let dir = tempfile::tempdir()?;
        let out = dir.path();
        let source = app.join("app.contract");
        let built =
            contract::compile_path_for_build(&source, Default::default(), Some(host)).unwrap();
        let plan = built.compiled.0.unwrap().0;
        let packages = if host == "ios" {
            local::ios(&plan, &app)?
        } else {
            local::macos(&plan, &app)?
        };
        assert!(packages.calls);
        let sdk = run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"]))?;
        packages.attach(
            &local::Build {
                out,
                cache: out,
                resources: out,
                sdk: &sdk,
                sdk_name,
                triple,
                has_exact_modules: false,
            },
            &mut vec![],
        )?;
        if host == "macos" {
            let path = out.to_str().unwrap();
            let mut args = strings(&[
                "--sdk",
                sdk_name,
                "swiftc",
                "-swift-version",
                "6",
                "-target",
                triple,
                "-I",
                path,
                "-L",
                path,
                "-lExactModules",
                "-lExactAppModules",
                "-o",
                "probe",
            ]);
            args.push(
                out.join("LocalSupabaseBindings.swift")
                    .display()
                    .to_string(),
            );
            for folder in ["apple", "macos"] {
                for file in fs::read_dir(app.join("modules/supabase").join(folder))? {
                    args.push(file?.path().display().to_string());
                }
            }
            args.push(
                repo_root()
                    .join("apple/tool/tests/native_views/Supabase.swift")
                    .display()
                    .to_string(),
            );
            run_swift_in(out, &args, out)?;
            run(out.join("probe").to_str().unwrap(), &[])?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "taps and holds Undo on an owned iOS simulator"]
fn repeat_button() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "f-modules-undo",
        local_fixture::UNDO,
        "testUndo",
        include_str!("native_views/undo/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "covers drawing views with a page and with search results on an owned iOS simulator"]
fn a_covered_view_takes_no_frames() -> exact_apple_tool::Result<()> {
    for (contract, test) in [("app", "testFrames"), ("search", "testSearch")] {
        check_native_fixture(
            &format!("frames-{contract}"),
            &format!("native_views/frames/{contract}.contract"),
            test,
            include_str!("native_views/frames/Observe.swift"),
        )?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requests a grade reversal on an owned simulator"]
fn review_undo() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "k-apple-module-examples-review",
        "native_views/review/app.contract",
        "testReview",
        include_str!("native_views/review/Observe.swift"),
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens and closes a TipKit lesson with fresh simulator history"]
fn inline_tip() -> exact_apple_tool::Result<()> {
    for test in ["testBrowse", "testClose", "testAdd"] {
        check_fixture_on(
            exact_apple_tool::simulator::Simulator::fresh_named,
            "k-apple-module-examples-tip",
            "../../../apps/apple-alerts/inline-tip/app.contract",
            test,
            include_str!("native_views/InlineTip.swift"),
        )?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "registers scene accessories on an iPadOS 27 simulator"]
fn projector() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::simulator::{simctl, Simulator};
    use std::time::{Duration, Instant};

    let app = tempfile::tempdir()?;
    local_fixture::projector(app.path());
    let name = format!("projector-{}", std::process::id());
    let product =
        exact_apple_tool::build::build_simulator_app(&name, &app.path().join("app.contract"))?;
    let mut device = Simulator::accessory_pad(&name)?;
    device.install(&product)?;
    let documents = device.documents(&product)?;
    device.start(&product, &[])?;
    for (signal, power) in [
        ("connect", "on"),
        ("disconnect", "off"),
        ("reconnect", "on"),
        ("result", ""),
    ] {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !documents.join(signal).exists() {
            assert!(Instant::now() < deadline, "waiting for {signal}");
            std::thread::sleep(Duration::from_millis(100));
        }
        if !power.is_empty() {
            simctl(&[
                "io",
                &device.id,
                "screenConfig",
                "--display=external",
                "power",
                power,
            ])?;
        }
    }
    device.delete()
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "switches Swift stores in a simulator window"]
fn restart_words() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "w2-restart-apple",
        "native_views/restart/app.contract",
        "testRestartWords",
        &include_str!("native_views/streams/Observe.swift")
            .replace("testTwoReadersShareAnObservation", "testRestartWords")
            .replace("STEPS", include_str!("native_views/restart/steps.swift")),
    )
}
