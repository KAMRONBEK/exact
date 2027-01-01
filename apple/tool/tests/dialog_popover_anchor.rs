#![cfg(target_os = "macos")]

//! Automated iOS Simulator regression tests for Apple DialogHost popover anchoring (`Dialogs.swift`).
//! Compiles production `apple/swift/Dialogs.swift` for `iphonesimulator` and verifies on a real
//! simulator that:
//! 1. `.alert` (`kind == 0`) does NOT attach `popoverPresentationController.sourceItem`/`sourceView`/`sourceRect`
//!    (preventing iOS 27 regular-width / iPad / Duo collapse into a 13pt off-screen popover strip).
//! 2. `.actionSheet` (`kind == 2`) and `.popover` (`kind == 3`) bind unclipped visible invokers
//!    through `sourceItem` (tracking frame movement), anchor partially clipped invokers
//!    to their visible intersection, and use a centered `1x1` arrowless rect when off-screen or absent.
//! 3. `.popover` (`kind == 3`) leaves its container `backgroundColor` unset so UIKit paints its
//!    default surface, and updates `preferredContentSize` on `refresh(reframed:)` and `show`.
//! 4. Paired W1 negative controls for fallback rect, scroll-clip guard, popover surface,
//!    `preferredContentSize` sync (`refresh` and `show`), and `sourceItem` binding must fail.

#[path = "navigation/applier_helpers.rs"]
mod applier_helpers;
#[path = "dialog_popover_anchor/apps.rs"]
mod apps;
#[path = "navigation_forms/observer.rs"]
mod observer;
#[path = "dialog_popover_anchor/share_fullscreen.rs"]
mod share_fullscreen;
#[path = "dialog_popover_anchor/simulator.rs"]
mod simulator;
#[path = "support/ui.rs"]
mod ui;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use simulator::create_ephemeral_simulator;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn compile_swift(files: &[&Path], out_bin: &Path) {
    let sdk = String::from_utf8(
        Command::new("xcrun")
            .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
            .output()
            .expect("xcrun sdk")
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned();
    let triple = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios16.0-simulator"
    } else {
        "x86_64-apple-ios16.0-simulator"
    };
    let mut args = vec![
        "swiftc".to_owned(),
        "-parse-as-library".to_owned(),
        "-enable-actor-data-race-checks".to_owned(),
        "-sdk".to_owned(),
        sdk,
        "-target".to_owned(),
        triple.to_owned(),
        "-swift-version".to_owned(),
        "5".to_owned(),
    ];
    for file in [
        "swift/FieldCommands.swift",
        "swift/ShareRequest.swift",
        "image-pipeline/ExactAppFiles.swift",
        "share-files/ShareFiles.swift",
        "share-files/ShareCopies.swift",
        "share-files/ActivityFile.swift",
        "clipboard/MountedPicture.swift",
        "share-outcome/ShareAnswer.swift",
        "share-outcome/ActivityResult.swift",
        "excerpt/Excerpt.swift",
        "excerpt/Sheet.swift",
        "share-preview/Preview.swift",
    ] {
        args.push(repo_root().join("apple").join(file).display().to_string());
    }
    for f in files {
        args.push(f.to_str().unwrap().to_owned());
    }
    args.push("-o".to_owned());
    args.push(out_bin.to_str().unwrap().to_owned());
    let out = Command::new("xcrun")
        .args(&args)
        .output()
        .expect("run swiftc");
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

const DIALOG_TYPES: &str = r##"
import Foundation
import UIKit

@MainActor func closeHeaderSearch(_ host: SessionView, _ id: UInt32) -> Bool { false }
enum SceneTable: UInt32 { case dialog = 1, dialogpart = 2, invocation = 3, paint = 4, site = 5 }
struct ExactSceneSite { var grouped_edges: UInt32 }
struct ExactScenePaint {
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
}
enum SceneKind: UInt32 { case box = 1, text = 2, button = 3, field = 4 }
enum SceneFlag { static let disabled: UInt32 = 1 << 0 }
enum SceneNativeEvent: UInt32 { case activate = 1, close = 2, requestclose = 3, shareend }
struct ExactSceneHeader { var session: UInt64 = 1; var revision: UInt64 = 1; var generation: UInt64 = 1 }
struct ExactSceneTarget { var revision: UInt64 = 1; var node: UInt32 = 1; var generation: UInt32 = 1 }
struct NativeTarget { var target: ExactSceneTarget }
struct ExactSceneNode {
  var frame: CGRect { CGRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height)) }
  var node: UInt32 = 0; var generation: UInt32 = 1; var kind: UInt32 = 1; var flags: UInt32 = 0
  var width: Float
  var height: Float
}
struct ExactSceneDialog { var node: UInt32 = 0; var kind: UInt32 = 0; var commanded: UInt32 = 1; var closedby: UInt32 = 1; var has_detents: UInt32 = 0; var grabber: UInt32 = 0; var side: UInt32 = 0 }
struct ExactSceneDialogPart { var node: UInt32 = 0; var owner: UInt32 = 0; var part: UInt32 = 0; var style: UInt32 = 0 }
struct ExactSceneInvocation { var target: UInt32 = 0; var command: UInt32 = 0 }
struct ExactSceneNativeDecision { var request: UInt64 = 0; var node: UInt32 = 0; var generation: UInt32 = 0; var allowed: UInt32 = 0 }
final class SceneContent: UIView { weak var host: SessionView? }

func exact_snapshot_side_text(_ r: UnsafeRawPointer?, _ t: UInt32, _ k: UInt64, _ n: UnsafeMutablePointer<Int>?) -> UnsafePointer<UInt8>? {
  n?.pointee = 0
  return nil
}
func exact_session_native_decision(_ s: UnsafeMutableRawPointer?, _ o: UnsafeMutablePointer<ExactSceneNativeDecision>?) -> Bool { false }
"##;

const ALERT_ANCHOR_HARNESS: &str = r##"
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String { "medium large" }

final class Snapshot {
  let raw = UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 1)
  deinit { raw.deallocate() }
  var header = ExactSceneHeader()
  var all: [UInt32] = []
  var order: [UInt32] { all }
  var dialogs: [UInt32: ExactSceneDialog] = [:]
  var parts: [UInt32: ExactSceneDialogPart] = [:]
  var reportScale: UInt32 = 2
  var sizes: [UInt32: (Float, Float)] = [:]
  var childIDs: [UInt32: [UInt32]] = [:]
  func children(_ id: UInt32) -> [UInt32] { childIDs[id] ?? [] }
  func subtree(_ roots: [UInt32]) -> [UInt32] { all }
  func displayNone(_: UInt32) -> Bool { false }
  func parent(_ id: UInt32) -> Int64 { -1 }
  func node(_ id: UInt32) -> ExactSceneNode? {
    let size = sizes[id] ?? (200, 160)
    return ExactSceneNode(node: id, generation: 1, width: size.0, height: size.1)
  }
  func name(_ id: UInt32) -> String { "Action" }
  func text(_ id: UInt32) -> String { "Body" }
  func inert(_ id: UInt32) -> Bool { false }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    NativeTarget(target: ExactSceneTarget(revision: 1, node: id, generation: 1))
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .site: return id == 81 ? ExactSceneSite(grouped_edges: reportScale << 14) as? T : nil
    case .dialog: return dialogs[id] as? T
    case .dialogpart: return parts[id] as? T
    case .invocation, .paint: return nil
    }
  }
}

struct ExactSceneAcknowledgement { var revision: UInt64 }
typealias Receive = @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void
func takeFieldCommands(_ owner: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer, _ send: Receive) -> UInt32 {
  send(context, 10, 77)
  send(context, 12, 0x5c71)
  send(context, 14, 78)
  send(context, 15, 1)
  return 1
}
func acknowledgeFieldCommands(_ owner: UnsafeMutableRawPointer, _ ack: inout ExactSceneAcknowledgement,
    _ context: UnsafeMutableRawPointer, _ send: Receive) -> UInt32 {
  guard ack.revision == 2 else {return 0}
  return takeFieldCommands(owner, context, send)
}

final class SharePicture: UIView {
  var captures = 0
  override func drawHierarchy(in rect: CGRect, afterScreenUpdates: Bool) -> Bool {
    captures += 1
    return super.drawHierarchy(in: rect, afterScreenUpdates: afterScreenUpdates)
  }
}

final class ShareOwner: UIViewController {
  var shares = [UIActivityViewController]()
  override func present(_ vc: UIViewController, animated: Bool, completion: (() -> Void)? = nil) {
    guard let sheet = vc as? UIActivityViewController else {fatalError("unexpected presentation")}
    shares.append(sheet)
  }
}

@MainActor func presentedRouteView(_ host: SessionView) -> UIView? { host.route }

final class SessionView: UIView {
  var route: UIView?
  var button: (UIViewController, UIBarButtonItem)?
  func sharingBarItem(_ id: UInt32, in window: UIWindow) -> (UIViewController, UIBarButtonItem)? { id == 77 ? button : nil }
  var session: UnsafeMutableRawPointer? = nil
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var shadows: [UInt32: [CALayer]] = [:]
  var boxParent: UIView?
  var departingLayers = Set<CALayer>()
  lazy var dialogues = DialogHost(self)
  func worked(_ name: String, _ id: UInt32) {}
  func refuse(_ msg: String) {}
  var answers: [String] = []
  var refusedPosts = 0
  @discardableResult func nativeInput(
    _ t: NativeTarget, _ k: SceneNativeEvent, request: UInt64 = 0, value: String = "",
    reportError: Bool = true
  ) -> Bool {
    if k == .shareend && request == 6 {
      refusedPosts += 1
      return false
    }
    if k == .shareend { answers.append("\(request) \(value)") }
    return true
  }
}

extension DialogHost {
  func installDefault(_ part: ExactSceneDialogPart, _ action: UIAlertAction, on alert: UIAlertController) {}
  func allowsRetiredAlertHandler() -> Bool { false }
  func auditDialogDetached(_ host: SessionView) {}
  func auditDialogInnerCover(_ content: SceneContent) {}
  func auditDialogFocus(_ phase: String, _ labels: [String]) {}
}

@main
@MainActor
struct DialogPopoverAnchorMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 951, height: 669))
    let rootVC = UIViewController()
    let host = SessionView(frame: window.bounds)
    rootVC.view = host
    window.rootViewController = rootVC
    window.isHidden = false

    let invokerBtn = UIButton(frame: CGRect(x: 800, y: 60, width: 44, height: 44))
    host.addSubview(invokerBtn)
    host.views[99] = invokerBtn

    let scroller = UIScrollView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
    scroller.clipsToBounds = true
    let offscreenBtn = UIButton(frame: CGRect(x: 0, y: 500, width: 44, height: 44))
    scroller.addSubview(offscreenBtn)
    host.addSubview(scroller)
    host.views[98] = offscreenBtn

    let snap = Snapshot()
    snap.all = [1, 2, 3, 4, 5]
    snap.dialogs[1] = ExactSceneDialog(node: 1, kind: 0, commanded: 1, closedby: 1) // .alert
    snap.dialogs[2] = ExactSceneDialog(node: 2, kind: 2, commanded: 1, closedby: 1) // .actionSheet
    snap.dialogs[3] = ExactSceneDialog(node: 3, kind: 3, commanded: 1, closedby: 1) // .popover (visible invoker)
    snap.dialogs[4] = ExactSceneDialog(node: 4, kind: 1, commanded: 1, closedby: 1) // .pageSheet
    snap.dialogs[5] = ExactSceneDialog(node: 5, kind: 3, commanded: 1, closedby: 1) // .popover (off-screen invoker)
    host.snapshot = snap
    do {
      let child = ShareOwner()
      rootVC.addChild(child)
      child.view.frame = CGRect(x: 120, y: 36, width: 410, height: 320)
      host.addSubview(child.view)
      child.didMove(toParent: rootVC)
      let control = UIButton(frame: CGRect(x: 48, y: 32, width: 44, height: 44))
      let hero = SharePicture(frame: CGRect(x: 10, y: 96, width: 150, height: 64))
      hero.backgroundColor = .red
      child.view.addSubview(control)
      child.view.addSubview(hero)
      host.views[77] = control
      host.views[78] = hero
      let owner = UnsafeMutableRawPointer(bitPattern: 1)!
      host.session = owner
      check(!host.applyFieldCommands(owner, nil), "sharing cannot replace explicit focus")
      check(child.shares.count == 1, "present from the invoking child")
      let request = AppleShareDecoder.Request(origin: 77)
      let presentation = UIViewController()
      presentation.modalPresentationStyle = .popover
      let anchor = presentation.popoverPresentationController!
      request.anchor(anchor, in: child.view, source: control, button: nil)
      check(anchor.sourceItem === control, "track the child control as its safe area moves")
      let clipped = UIView(frame: CGRect(x: 0, y: 0, width: 80, height: 30))
      clipped.clipsToBounds = true
      child.view.addSubview(clipped)
      clipped.addSubview(control)
      let fallback = UIViewController()
      fallback.modalPresentationStyle = .popover
      let centered = fallback.popoverPresentationController!
      let withoutPicture = AppleShareDecoder.Request(origin: 77, text: "Text")
      check(withoutPicture.activity(in: host)?.0 === child, "center in the invoking controller")
      request.anchor(centered, in: child.view, source: nil, button: nil)
      check(centered.sourceView === child.view && centered.sourceRect.size == CGSize(width:1,height:1)
        && centered.permittedArrowDirections.isEmpty, "offscreen control cannot anchor a share")
      let visible = UIView(frame: CGRect(x: 620, y: 220, width: 84, height: 60))
      host.addSubview(visible)
      host.views[79] = visible
      let choice = AppleShareDecoder.Request(origin: 77, pictures: [79])
      check(choice.activity(in: host)?.0 === rootVC, "clipped control yields to the visible picture")
      let old = child.view.frame
      child.view.frame.origin.y = window.bounds.maxY + 40
      let pair = AppleShareDecoder.Request(pictures: [78, 79])
      visible.isHidden = true
      let before = hero.captures
      check(pair.activity(in: host) == nil && before > 0 && hero.captures == before,
        "validate the whole request before capturing any picture")
      visible.isHidden = false
      check(pair.activity(in: host)?.0 === rootVC, "clipped child yields to a later visible picture")
      child.view.frame = old
      host.views[79] = nil
      visible.removeFromSuperview()
      let button = UIBarButtonItem()
      host.button = (child, button)
      host.views[77] = nil
      host.applyFieldCommands(owner, ExactSceneAcknowledgement(revision: 2))
      check(child.shares.count == 2, "accepted revision presents once")
      request.anchor(anchor, in: child.view, source: nil, button: button)
      check(anchor.sourceItem === button, "use projected bar button")
      hero.isHidden = true
      host.applyFieldCommands(owner, nil)
      check(child.shares.count == 2, "hidden picture refuses the entire request")
      hero.isHidden = false
      host.applyFieldCommands(owner, ExactSceneAcknowledgement(revision: 3))
      check(child.shares.count == 2, "no partial request or stale delivery")
      check(child.shares[0].completionWithItemsHandler == nil, "plain shares need no reply")
      func attempt(_ id: UInt32, _ words: [(UInt32, UInt32)]) {
        let commands: [(UInt32, UInt32)] = [(110, id), (111, 1)] + words
        host.applyFieldCommands(owner, commands[...])
      }
      for id: UInt32 in 1...3 {
        attempt(id, [(10, 77), (12, 65), (15, 1)])
        let done = child.shares.last!.completionWithItemsHandler!
        done(id == 1 ? .copyToPasteboard : nil, id != 2, nil,
          id == 3 ? CocoaError(.fileWriteUnknown) : nil)
        done(nil, false, nil, nil)
      }
      attempt(4, [(10, 77), (13, 65), (15, 1)])
      attempt(5, [(15, 0)])
      check(child.shares.count == 5, "refused shares present nothing")
      let deadline = Date().addingTimeInterval(5)
      while host.answers.count < 5 && Date() < deadline {
        RunLoop.main.run(mode: .default, before: deadline)
      }
      check(host.answers == ["4294967297 completed", "4294967298 cancelled", "4294967299 failed",
        "4294967300 failed", "4294967301 failed"], "one reply per ticket: \(host.answers)")
      attempt(6, [(10, 77), (12, 65), (15, 1)])
      let extensionReply = child.shares.last!.completionWithItemsHandler!
      DispatchQueue.global().async {
        extensionReply(nil, true, nil, CocoaError(.fileWriteUnknown))
        extensionReply(nil, true, nil, nil)
      }
      while host.answers.count < 6 && Date() < deadline {
        RunLoop.main.run(mode: .default, before: deadline)
      }
      check(host.answers.last == "4294967302 failed", "extension error wins")
      weak var pending: ShareAnswer?
      do {
        let rejected = ShareAnswer(host, 6)
        pending = rejected
        rejected.finish("cancelled")
      }
      while pending != nil && host.refusedPosts < 16 && Date() < deadline {
        RunLoop.main.run(mode: .default, before: deadline)
      }
      check(pending == nil && host.refusedPosts > 0, "stop posting a refused answer")
      check(host.answers.count == 6, "duplicate extension reply")
      checkClipboardPicture(in: host, chart: hero, parent: child.view)
      check(child.shares.count == 6, "copy without presenting a share sheet")
      try! checkFiles(in: host)
      checkExcerpt(in: host)
      checkPreview(in: host, report: hero)
      checkTemplate(in: host)
      checkBox(in: host, on: host)
      let detached = SessionView()
      detached.snapshot = snap
      detached.route = host
      checkBox(in: detached, on: host)
      let message = AppleShareDecoder.Request(text: "Text")
      let link = AppleShareDecoder.Request(origin: 77, url: "https://example.org/")
      detached.route = child.view
      check(message.activity(in: detached)?.0 === child, "share from the route without an invoker")
      check(link.activity(in: detached)?.0 === child, "share after the button leaves")
      detached.views[81] = UIView(frame: CGRect(x: 0, y: 0, width: 60, height: 20))
      let report = AppleShareDecoder.Request(pictures: [81])
      check(report.activity(in: detached)?.0 === child, "share an offscreen report from the route")
      detached.route = nil
      check(message.activity(in: detached) == nil, "a retired route cannot present a share")
      host.views[77] = nil
      host.views[78] = nil
      host.session = nil
      host.button = nil
      child.willMove(toParent: nil)
      child.view.removeFromSuperview()
      child.removeFromParent()
    }

    let dialogs = DialogHost(host)
    let centerFallback = CGRect(x: host.bounds.midX, y: host.bounds.midY, width: 1, height: 1)
    func dismissAll() {
      rootVC.dismiss(animated: false)
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
    }

    // 1. Alert (kind == 0): must NEVER set popoverPresentationController.sourceView or sourceRect,
    //    either in make(1) or in show(1, invoker: 99). Also explicitly verify regular-width
    //    (popoverPresentationStyle) behavior where UIKit instantiates a popoverPresentationController.
    guard let alertVC = dialogs.make(1) as? UIAlertController else {
      check(false, "expected UIAlertController for kind 0")
      return
    }
    check(alertVC.preferredStyle == UIAlertController.Style.alert, "kind 0 must create .alert")
    check(
      alertVC.popoverPresentationController?.sourceItem == nil
        && alertVC.popoverPresentationController?.sourceView == nil,
      "kind 0 (.alert) must not set popoverPresentationController.sourceItem or sourceView"
    )
    check(
      alertVC.popoverPresentationController?.sourceRect ?? .zero == .zero,
      "kind 0 (.alert) must not set popoverPresentationController.sourceRect"
    )

    // 2. ActionSheet (kind == 2) without invoker: centered 1x1 rect + permittedArrowDirections = [].
    guard let sheetVC = dialogs.make(2) as? UIAlertController else {
      check(false, "expected UIAlertController for kind 2")
      return
    }
    check(sheetVC.preferredStyle == UIAlertController.Style.actionSheet, "kind 2 must create .actionSheet")
    guard let sheetPop = sheetVC.popoverPresentationController else {
      check(false, "actionSheet must have popoverPresentationController")
      return
    }
    check(sheetPop.sourceView === host, "actionSheet fallback must anchor to host")
    check(
      sheetPop.sourceRect == centerFallback,
      "actionSheet fallback must use centered 1x1 rect, got \(sheetPop.sourceRect)"
    )
    check(
      sheetPop.permittedArrowDirections.isEmpty,
      "actionSheet centered fallback must clear permittedArrowDirections"
    )

    // 3. Popover (kind == 3) without invoker: unset backgroundColor + centered 1x1 fallback.
    guard let popVC = dialogs.make(3), let pop = popVC.popoverPresentationController else {
      check(false, "kind 3 must have popoverPresentationController")
      return
    }
    check(
      popVC.view.backgroundColor == nil,
      "popover must leave container backgroundColor nil so UIKit paints its native surface"
    )
    check(pop.sourceItem == nil && pop.sourceView === host, "popover fallback must anchor to host")
    check(
      pop.sourceRect == centerFallback,
      "popover fallback must use centered 1x1 rect, got \(pop.sourceRect)"
    )
    check(
      pop.permittedArrowDirections.isEmpty,
      "popover centered fallback must clear permittedArrowDirections"
    )

    check(popVC.preferredContentSize == CGSize(width: 200, height: 160), "initial fixed size")
    snap.dialogs[6] = ExactSceneDialog(node: 6, kind: 3, has_detents: 1, grabber: 1)
    guard let adaptive = dialogs.make(6),
      let sheet = adaptive.popoverPresentationController?.adaptiveSheetPresentationController
    else {
      check(false, "missing adaptive sheet")
      return
    }
    check(
      sheet.detents.map(\.identifier) == [.medium, .large] && sheet.prefersGrabberVisible,
      "adaptive popover must install the requested sheet heights and grabber"
    )
    check(
      adaptive.preferredContentSize != CGSize(width: 200, height: 160),
      "adaptive popover must leave sizing to UIKit"
    )

    // 4. PageSheet (kind == 1) keeps systemBackground and must not configure popover sourceView.
    guard let pageVC = dialogs.make(4) else {
      check(false, "expected UIViewController for kind 1")
      return
    }
    check(
      pageVC.view.backgroundColor == .systemBackground,
      "kind 1 (.pageSheet) must keep systemBackground"
    )
    check(
      pageVC.popoverPresentationController?.sourceView == nil,
      "kind 1 (.pageSheet) must not set popoverPresentationController.sourceView"
    )

    check(pageVC.preferredContentSize == CGSize(width: 200, height: 160), "initial page size")

    // 5. Showing popover (kind == 3) with visible invoker 99 binds sourceItem and syncs preferredContentSize.
    dialogs.refresh(replaced: [])
    snap.sizes[3] = (280, 140)
    dialogs.refresh(replaced: [], reframed: [3])
    check(
      dialogs.controllers[3]?.preferredContentSize == CGSize(width: 280, height: 140),
      "refresh(reframed:) must update popover preferredContentSize; got \(String(describing: dialogs.controllers[3]?.preferredContentSize))"
    )
    snap.sizes[3] = (300, 175)
    dialogs.show(3, invoker: 99, animated: false)
    guard let shownPop = dialogs.controllers[3]?.popoverPresentationController else {
      check(false, "presented popover must have popoverPresentationController")
      return
    }
    check(
      dialogs.controllers[3]?.preferredContentSize == CGSize(width: 300, height: 175),
      "show() must sync popover preferredContentSize; got \(String(describing: dialogs.controllers[3]?.preferredContentSize))"
    )
    check(
      shownPop.sourceItem === invokerBtn && shownPop.sourceView == nil,
      "invoker-triggered popover must bind sourceItem to invoker button"
    )
    check(
      shownPop.sourceRect.isNull,
      "sourceItem popover must clear sourceRect to .null; got \(shownPop.sourceRect)"
    )
    check(
      shownPop.permittedArrowDirections == UIPopoverArrowDirection.any,
      "invoker-anchored popover must allow standard arrow directions"
    )
    dismissAll()

    // 6. Scrolled-off-screen invoker 98 falls back to centered 1x1 rect even with clipsToBounds = false.
    let offHost = SessionView(frame: window.bounds)
    let offRoot = UIViewController()
    offRoot.view = offHost
    window.rootViewController = offRoot
    let offScroller = UIScrollView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
    offScroller.clipsToBounds = false
    let offChild = UIButton(frame: CGRect(x: 0, y: 500, width: 44, height: 44))
    offScroller.addSubview(offChild)
    offHost.addSubview(offScroller)
    offHost.views[98] = offChild
    offHost.snapshot = snap
    let offDialogs = DialogHost(offHost)
    offDialogs.refresh(replaced: [])
    offDialogs.show(5, invoker: 98)
    guard let offPop = offDialogs.controllers[5]?.popoverPresentationController else {
      check(false, "off-screen popover must have popoverPresentationController")
      return
    }
    check(
      offPop.sourceRect == centerFallback && offPop.permittedArrowDirections.isEmpty,
      "off-screen scrolled invoker must fall back to centered 1x1; got \(offPop.sourceRect)"
    )

    // 6b. Partially clipped invoker 97 anchors to its visible intersection instead of unclipped bounds.
    let partialHost = SessionView(frame: window.bounds)
    let partialRoot = UIViewController()
    partialRoot.view = partialHost
    window.rootViewController = partialRoot
    let partialClip = UIView(frame: CGRect(x: 120, y: 80, width: 120, height: 40))
    partialClip.clipsToBounds = true
    let partialBtn = UIButton(frame: CGRect(x: 10, y: 36, width: 80, height: 44))
    partialClip.addSubview(partialBtn)
    partialHost.addSubview(partialClip)
    partialHost.views[97] = partialBtn
    partialHost.snapshot = snap
    let partialDialogs = DialogHost(partialHost)
    partialDialogs.refresh(replaced: [])
    partialDialogs.show(3, invoker: 97)
    guard let partialPop = partialDialogs.controllers[3]?.popoverPresentationController else {
      check(false, "partially clipped popover must have popoverPresentationController")
      return
    }
    let expectedVisible = CGRect(x: 130, y: 116, width: 80, height: 4)
    check(
      partialPop.sourceItem == nil && partialPop.sourceView === partialHost
        && partialPop.sourceRect == expectedVisible
        && partialPop.permittedArrowDirections == .any,
      "partially clipped invoker must anchor to its visible rect \(expectedVisible); got item=\(String(describing: partialPop.sourceItem)) rect=\(partialPop.sourceRect)"
    )

    // 6c. Fractional sub-point clipping (1 physical pixel at 3x) still selects the clipped rect.
    let fracHost = SessionView(frame: window.bounds)
    let fracRoot = UIViewController()
    fracRoot.view = fracHost
    window.rootViewController = fracRoot
    let fracClip = UIView(frame: CGRect(x: 120, y: 80, width: 120, height: 44))
    fracClip.clipsToBounds = true
    let pixel = 1.0 / max(window.screen.scale, 3.0)
    let fracBtn = UIButton(frame: CGRect(x: 10, y: pixel, width: 80, height: 44))
    fracClip.addSubview(fracBtn)
    fracHost.addSubview(fracClip)
    fracHost.views[96] = fracBtn
    fracHost.snapshot = snap
    let fracDialogs = DialogHost(fracHost)
    fracDialogs.refresh(replaced: [])
    fracDialogs.show(3, invoker: 96)
    guard let fracPop = fracDialogs.controllers[3]?.popoverPresentationController else {
      check(false, "fractionally clipped popover must have popoverPresentationController")
      return
    }
    check(
      fracPop.sourceItem == nil && fracPop.sourceView === fracHost
        && abs(fracPop.sourceRect.height - (44 - pixel)) < 0.01
        && fracPop.permittedArrowDirections == .any,
      "fractionally clipped invoker must use clipped rect; got item=\(String(describing: fracPop.sourceItem)) rect=\(fracPop.sourceRect)"
    )

    // 7. Showing actionSheet (kind == 2) with invoker 99 anchors recreated UIAlertController to invoker.
    let sheetHost = SessionView(frame: window.bounds)
    let sheetRoot = UIViewController()
    sheetRoot.view = sheetHost
    window.rootViewController = sheetRoot
    let sheetInvoker = UIButton(frame: CGRect(x: 800, y: 60, width: 44, height: 44))
    sheetHost.addSubview(sheetInvoker)
    sheetHost.views[99] = sheetInvoker
    sheetHost.snapshot = snap
    let sheetDialogs = DialogHost(sheetHost)
    sheetDialogs.refresh(replaced: [])
    sheetDialogs.show(2, invoker: 99)
    guard let shownSheetPop = sheetDialogs.controllers[2]?.popoverPresentationController else {
      check(false, "presented actionSheet must have popoverPresentationController")
      return
    }
    check(
      shownSheetPop.sourceItem === sheetInvoker && shownSheetPop.sourceView == nil,
      "invoker-triggered actionSheet must bind sourceItem to invoker button"
    )

    let barHost = SessionView(frame: window.bounds)
    let barRoot = UIViewController()
    barRoot.view = barHost
    window.rootViewController = barRoot
    barHost.snapshot = snap
    let item = UIBarButtonItem()
    item.accessibilityLabel = "Options"
    barHost.button = (barRoot, item)
    let barDialogs = DialogHost(barHost)
    barDialogs.refresh(replaced: [])
    barDialogs.show(2, invoker: 77, animated: false)
    guard let barPopover = barDialogs.controllers[2]?.popoverPresentationController else {
      check(false, "a bar menu action sheet needs a popover")
      return
    }
    check(barPopover.sourceItem === item, "a menu choice must open its action sheet from the bar item")
    // 8. Showing alert (kind == 0) with invoker 99 still leaves popover sourceView nil.
    let alertHost = SessionView(frame: window.bounds)
    let alertRoot = UIViewController()
    alertRoot.view = alertHost
    window.rootViewController = alertRoot
    let alertInvoker = UIButton(frame: CGRect(x: 800, y: 60, width: 44, height: 44))
    alertHost.addSubview(alertInvoker)
    alertHost.views[99] = alertInvoker
    alertHost.snapshot = snap
    let alertDialogs = DialogHost(alertHost)
    alertDialogs.refresh(replaced: [])
    alertDialogs.show(1, invoker: 99)
    check(
      alertDialogs.controllers[1]?.popoverPresentationController?.sourceItem == nil
        && alertDialogs.controllers[1]?.popoverPresentationController?.sourceView == nil,
      "show(.alert, invoker:) must never set popoverPresentationController.sourceItem or sourceView"
    )

    _ = window
    print("DIALOG_POPOVER_ANCHOR_PASSED")
    exit(0)
  }
}
"##;

#[path = "dialog_popover_anchor/alert_anchor.rs"]
mod alert_anchor;

const ALERT_POPOVER_LIFECYCLE_HARNESS: &str = r##"
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String { "auto" }

final class Snapshot {
  let raw = UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 1)
  deinit { raw.deallocate() }
  var header = ExactSceneHeader()
  var all: [UInt32] = [1, 2, 3]
  var dialogs: [UInt32: ExactSceneDialog] = [
    1: ExactSceneDialog(node: 1, kind: 0, commanded: 1, closedby: 1),
    2: ExactSceneDialog(node: 2, kind: 3, commanded: 1, closedby: 1),
    3: ExactSceneDialog(node: 3, kind: 1, commanded: 1, closedby: 1),
  ]
  var parts: [UInt32: ExactSceneDialogPart] = [:]
  var sizes: [UInt32: (Float, Float)] = [2: (260, 140)]
  func displayNone(_: UInt32) -> Bool { false }
  func parent(_: UInt32) -> Int64 { -1 }
  func children(_ id: UInt32) -> [UInt32] { [] }
  func subtree(_ roots: [UInt32]) -> [UInt32] { all }
  func node(_ id: UInt32) -> ExactSceneNode? {
    let size = sizes[id] ?? (260, 140)
    return ExactSceneNode(node: id, generation: 1, width: size.0, height: size.1)
  }
  func name(_ id: UInt32) -> String { "Action" }
  func text(_ id: UInt32) -> String { "Body" }
  var painted: UInt32?
  var inertSource: UInt32?
  func inert(_ id: UInt32) -> Bool { id == inertSource }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    NativeTarget(target: ExactSceneTarget(revision: 1, node: id, generation: 1))
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .paint, id == painted { return ExactScenePaint(background_light: 255) as? T }
    if table == .invocation, id == 50 { return ExactSceneInvocation(target: 2, command: 4) as? T }
    return table == .dialog ? (dialogs[id] as? T) : parts[id] as? T
  }
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer? = nil
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  // The boxes that only lay out their children.
  var boxes: [UInt32: CGRect] = [:]
  enum Tier { case view, nothing }
  func presentationTier(_ n: ExactSceneNode, _ snapshot: Snapshot) -> Tier {
    boxes[n.node] == nil ? .view : .nothing
  }
  var returned: [String]?
  var closes = 0
  let item = UIBarButtonItem()
  func sharingBarItem(_ id: UInt32, in window: UIWindow) -> (UIViewController, UIBarButtonItem)? {
    guard id == 77, let root = window.rootViewController else { return nil }
    return (root, item)
  }
  func placement(_ id: UInt32) -> (UIView, CGRect)? { boxes[id].map { (self, $0) } }
  var departingLayers = Set<CALayer>()
  lazy var dialogues = DialogHost(self)
  func worked(_ name: String, _ id: UInt32) {}
  func refuse(_ msg: String) {}
  @discardableResult func nativeInput(
    _ t: NativeTarget, _ k: SceneNativeEvent, request: UInt64 = 0, value: String = "",
    reportError: Bool = true
  ) -> Bool {
    if k == .close { closes += 1 }
    if k == .activate && t.target.node == 50 {
      DispatchQueue.main.async {
        self.snapshot?.dialogs[2]?.side = 3
        self.dialogues.refresh(replaced: [])
      }
    }
    return true
  }
}

extension DialogHost {
  func installDefault(_ part: ExactSceneDialogPart, _ action: UIAlertAction, on alert: UIAlertController) {}
  func allowsRetiredAlertHandler() -> Bool { false }
  func auditDialogDetached(_ host: SessionView) {}
  func auditDialogInnerCover(_ content: SceneContent) {}
  func auditDialogFocus(_ phase: String, _ labels: [String]) {
    if phase == "close" { host?.returned = labels }
  }
}

@main final class LifecycleAppDelegate: UIResponder, UIApplicationDelegate {
  func application(
    _ app: UIApplication, configurationForConnecting s: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let cfg = UISceneConfiguration(name: "Lifecycle", sessionRole: s.role)
    cfg.delegateClass = LifecycleSceneDelegate.self
    return cfg
  }
}

@MainActor final class LifecycleRootController: UIViewController {
  var skipOnce = false
  override func present(_ vc: UIViewController, animated: Bool, completion: (() -> Void)? = nil) {
    if skipOnce {
      skipOnce = false
      return
    }
    super.present(vc, animated: animated, completion: completion)
  }
  var onAppear: (() -> Void)?
  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard let run = onAppear else { return }
    onAppear = nil
    run()
  }
}

@MainActor final class LifecycleSceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    guard let ws = scene as? UIWindowScene else { return }
    let w = UIWindow(windowScene: ws)
    let root = LifecycleRootController()
    let host = SessionView(frame: w.bounds)
    root.view = host
    self.window = w
    let anchor = UIButton(frame: CGRect(x: 120, y: 140, width: 120, height: 32))
    host.addSubview(anchor)
    host.views[50] = anchor
    let clipBox = UIView(frame: CGRect(x: 120, y: 80, width: 120, height: 40))
    clipBox.clipsToBounds = true
    let clippedBtn = UIButton(frame: CGRect(x: 10, y: 36, width: 80, height: 44))
    clipBox.addSubview(clippedBtn)
    host.addSubview(clipBox)
    host.views[51] = clippedBtn
    let d = host.dialogues
    d.refresh(replaced: [], animated: false)

    root.onAppear = {
      Task { @MainActor in
        var failures: [String] = []
        var frames: [String] = []
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        func writeState(_ phase: String) {
          let data = try! JSONSerialization.data(withJSONObject: ["phase": phase, "failures": failures, "frames": frames])
          try! data.write(to: docs.appendingPathComponent("lifecycle.json"), options: .atomic)
        }
        writeState("start")
        func check(_ ok: Bool, _ msg: String) { if !ok { failures.append(msg) } }
        @MainActor func waitUntil(_ pred: @MainActor () -> Bool) async -> Bool {
          let limit = Date(timeIntervalSinceNow: 2.5)
          while !pred() && Date() < limit { try? await Task.sleep(nanoseconds: 10_000_000) }
          return pred()
        }
        @MainActor func require(_ phase: String, _ pred: @MainActor () -> Bool) async -> Bool {
          if await waitUntil(pred) { return true }
          failures.append("timeout waiting for \(phase)")
          writeState("done")
          return false
        }

        if UIDevice.current.userInterfaceIdiom == .pad {
          var samples: [String] = []
          await checkSides(w, host, anchor, d, &samples, check, require)
          await checkNamedBox(w, host, anchor, d, &samples, check, require)
          frames = samples
          writeState("done")
          return
        }
        check(
          w.traitCollection.horizontalSizeClass == .compact,
          "expected compact horizontal size class for popover adaptation check"
        )
        check(!UIAccessibility.isReduceMotionEnabled, "reduce motion must be off for animation check")

        host.item.accessibilityLabel = "Options"
        host.snapshot?.all.append(4)
        host.snapshot?.dialogs[4] = ExactSceneDialog(node: 4, kind: 2)
        d.refresh(replaced: [], animated: false)
        for replace in [false, true] {
          host.returned = nil
          d.show(4, invoker: 77, animated: false)
          guard await require("action sheet", { root.presentedViewController != nil && !d.moving }),
            let popover = d.controllers[4]?.popoverPresentationController else { return }
          if replace {
            d.close(4)
            d.show(1, animated: false)
            guard await require("replacement", { root.presentedViewController === d.controllers[1] && !d.moving })
            else { return }
            check(host.returned == nil, "the sheet took focus from the next dialog")
            d.close(1)
            guard await require("replacement dismissal", { root.presentedViewController == nil && !d.moving })
            else { return }
          } else {
            d.presentationControllerWillDismiss(popover)
            check(host.returned == nil && d.presented[4] != nil, "the sheet released focus before dismissal")
            root.dismiss(animated: false) { d.presentationControllerDidDismiss(popover) }
            guard await require("bar focus", { host.returned == ["Options"] }) else { return }
          }
        }

        // 1. Alert animates when requested and respects performWithoutAnimation suppression.
        UIView.performWithoutAnimation { d.show(1, animated: true) }
        guard let a1 = d.controllers[1], root.presentedViewController === a1 else {
          check(false, "alert show(animated: true) did not present")
          writeState("done")
          return
        }
        check(
          a1.transitionCoordinator?.isAnimated == true,
          "alert show(animated: true) did not animate"
        )
        guard await require("alert1 present", {
          a1.viewIfLoaded?.window === w && a1.transitionCoordinator == nil && !d.moving
        }) else { return }
        d.close(1)
        guard await require("alert1 dismiss", { root.presentedViewController == nil && !d.moving })
        else { return }

        UIView.performWithoutAnimation { d.show(1) }
        guard let a2 = d.controllers[1], root.presentedViewController === a2 else {
          check(false, "alert show() inside performWithoutAnimation did not present")
          writeState("done")
          return
        }
        check(
          a2.transitionCoordinator?.isAnimated != true,
          "alert show() inside performWithoutAnimation animated unexpectedly"
        )
        guard await require("alert2 present", { a2.viewIfLoaded?.window === w && !d.moving })
        else { return }
        d.close(1)
        guard await require("alert2 dismiss", { root.presentedViewController == nil && !d.moving })
        else { return }

        // UIKit can correct the first frame during presentation. Check flexibility before it does.
        let mask = d.controllers[2]?.viewIfLoaded?.autoresizingMask
        d.show(2, invoker: 50, animated: false)
        guard await require("popover1 present", {
          guard let vc = d.controllers[2] else { return false }
          return root.presentedViewController === vc && vc.viewIfLoaded?.window === w && !d.moving
        }), let vc = d.controllers[2] else { return }
        check(vc.view.backgroundColor == nil, "popover must leave backgroundColor nil")
        let bounds1 = vc.view.bounds
        check(
          mask?.contains([.flexibleWidth, .flexibleHeight]) == true && abs(bounds1.width - 260) < 1 && abs(bounds1.height - 140) < 1,
          "first popover bounds mismatch: mask=\(String(describing: mask)) bounds=\(bounds1) super=\(String(describing: vc.view.superview?.bounds))"
        )
        func adjacent(_ p: CGRect, _ a: CGRect, _ d: UIPopoverArrowDirection) -> Bool {
          let hitX = p.minX < a.maxX && p.maxX > a.minX
          let hitY = p.minY < a.maxY && p.maxY > a.minY
          return d == .up ? abs(p.minY - a.maxY) < 25 && hitX
            : d == .down ? abs(a.minY - p.maxY) < 25 && hitX
            : d == .left ? abs(p.minX - a.maxX) < 25 && hitY
            : d == .right ? abs(a.minX - p.maxX) < 25 && hitY : false
        }
        let vcWin = vc.view.convert(vc.view.bounds, to: w)
        let beforeY = vcWin.minY
        let anchorWin = anchor.convert(anchor.bounds, to: w)
        let vcPop = vc.popoverPresentationController
        check(
          vcPop?.sourceRect.isNull == true,
          "first popover retained stale sourceRect: rect=\(String(describing: vcPop?.sourceRect))"
        )
        check(
          vcPop.map({ adjacent(vcWin, anchorWin, $0.arrowDirection) }) == true && w.bounds.contains(vcWin),
          "first popover drifted from sourceItem: win=\(vcWin) anchor=\(anchorWin) dir=\(vcPop?.arrowDirection.rawValue ?? 99)"
        )
        anchor.frame.origin.y += 40
        host.layoutIfNeeded()
        check(
          await waitUntil { abs(vc.view.convert(vc.view.bounds, to: w).minY - beforeY - 40) < 1 },
          "popover sourceItem did not track moved anchor"
        )

        host.snapshot?.sizes[2] = (290, 190)
        d.refresh(replaced: [], reframed: [2], animated: false)
        check(
          await waitUntil {
            abs(vc.view.bounds.width - 290) < 1 && abs(vc.view.bounds.height - 190) < 1
          },
          "open popover did not follow reframed size: bounds=\(vc.view.bounds)"
        )
        d.close(2)
        guard await require("popover1 dismiss", { root.presentedViewController == nil && !d.moving })
        else { return }

        // 3. Compact reopen without invoker keeps popover bounds and centered fallback;
        //    re-anchoring with invoker restores sourceItem and arrows.
        d.show(2, invoker: nil, animated: false)
        guard await require("popover fallback present", {
          guard let p = d.controllers[2] else { return false }
          return root.presentedViewController === p && p.viewIfLoaded?.window === w && !d.moving
        }), let fb = d.controllers[2], let fbPop = fb.popoverPresentationController else {
          check(false, "missing fallback popover controller")
          writeState("done")
          return
        }
        let centerFallback = CGRect(x: host.bounds.midX, y: host.bounds.midY, width: 1, height: 1)
        check(
          fbPop.sourceItem == nil && fbPop.sourceView === host
            && fbPop.sourceRect == centerFallback && fbPop.permittedArrowDirections.isEmpty,
          "fallback popover lost centered arrowless anchor"
        )
        check(
          abs(fb.view.bounds.width - 290) < 1 && abs(fb.view.bounds.height - 190) < 1,
          "reopened popover adapted to sheet instead of keeping popover bounds: bounds=\(fb.view.bounds)"
        )
        d.close(2)
        guard await require("popover fallback dismiss", {
          root.presentedViewController == nil && !d.moving
        }) else { return }

        d.show(2, invoker: 50, animated: false)
        guard await require("popover reanchor present", {
          guard let p = d.controllers[2] else { return false }
          return root.presentedViewController === p && p.viewIfLoaded?.window === w && !d.moving
        }), let re = d.controllers[2], let rePop = re.popoverPresentationController else {
          check(false, "missing re-anchored popover controller")
          writeState("done")
          return
        }
        let reWin = re.view.convert(re.view.bounds, to: w)
        let reAnchorWin = anchor.convert(anchor.bounds, to: w)
        check(
          rePop.sourceItem === anchor && rePop.sourceView == nil && rePop.sourceRect.isNull && rePop.permittedArrowDirections == .any,
          "re-anchored popover after fallback lost sourceItem or kept sourceRect: rect=\(rePop.sourceRect)"
        )
        check(
          adjacent(reWin, reAnchorWin, rePop.arrowDirection) && w.bounds.contains(reWin),
          "re-anchored popover after fallback drifted from sourceItem: dir=\(rePop.arrowDirection.rawValue) win=\(reWin) anchor=\(reAnchorWin)"
        )
        d.close(2)
        guard await require("popover reanchor dismiss", {
          root.presentedViewController == nil && !d.moving
        }) else { return }

        // 4. Partially clipped invoker anchors to its visible 4 pt band (y=120), not hidden tail (y=160).
        host.snapshot?.sizes[2] = (200, 140)
        d.show(2, invoker: 51, animated: false)
        guard await require("popover clipped present", {
          guard let p = d.controllers[2] else { return false }
          return root.presentedViewController === p && p.viewIfLoaded?.window === w && !d.moving
        }), let cl = d.controllers[2] else { return }
        let clippedTop = cl.view.convert(cl.view.bounds, to: w).minY
        check(
          clippedTop < 150,
          "partially clipped popover pointed past visible edge: winMinY=\(clippedTop)"
        )
        d.close(2)
        guard await require("popover clipped dismiss", {
          root.presentedViewController == nil && !d.moving
        }) else { return }

        let opener = RectOpener(
          host.snapshot!.nativeTarget(50)!.target, CGRect(x: 8, y: 2, width: 64, height: 18))
        host.snapshot?.inertSource = 50
        d.show(2, animated: false, fromRect: opener)
        check(!d.stands(2), "opened from an inert source")
        host.snapshot?.inertSource = nil
        root.skipOnce = true
        d.show(2, animated: false, fromRect: opener)
        check(!d.stands(2) && !root.skipOnce, "presentation was not declined")
        d.show(2, invoker: 50, animated: false)
        guard await require("plain retry", { root.presentedViewController != nil && !d.moving })
        else { return }
        check(d.controllers[2]?.popoverPresentationController?.sourceItem === anchor,
              "plain retry inherited sourceRect")
        d.close(2)
        guard await require("plain dismissal", { root.presentedViewController == nil && !d.moving })
        else { return }
        d.show(2, animated: false, fromRect: opener)
        guard await require("compact rectangle", { root.presentedViewController != nil && !d.moving }),
              let compact = d.controllers[2] else { return }
        let adapted = compact.view.convert(compact.view.bounds, to: w)
        check(adapted.height > w.bounds.height / 2 && adapted.maxY >= w.safeAreaLayoutGuide.layoutFrame.maxY,
              "compact rectangle did not adapt to a sheet: \(adapted)")
        d.close(2)
        guard await require("compact dismissal", { root.presentedViewController == nil && !d.moving })
        else { return }

        // 5. Sheet presentation with delegate attached before present must not recurse in UIKit.
        d.show(3, animated: false)
        guard await require("sheet present", {
          guard let s = d.controllers[3] else { return false }
          return root.presentedViewController === s && s.viewIfLoaded?.window === w && !d.moving
        }) else { return }
        d.close(3)
        guard await require("sheet dismiss", { root.presentedViewController == nil && !d.moving })
        else { return }

        // Two panels share a page. The first presents the second, but its bounds do not clip the page.
        let second = UIButton(frame: CGRect(x: 120, y: host.bounds.height - 180, width: 120, height: 32))
        host.addSubview(second)
        host.views[52] = second
        host.snapshot?.all.append(5)
        host.snapshot?.dialogs[5] = ExactSceneDialog(node: 5, kind: 3, commanded: 1, closedby: 1)
        d.refresh(replaced: [], animated: false)
        d.show(2, invoker: 50, animated: false)
        guard await require("first panel", { d.stands(2) && !d.moving }) else { return }
        d.show(5, invoker: 52, animated: false)
        guard await require("second panel", { d.stands(5) && !d.moving }),
              let upper = d.controllers[5] else { return }
        let frame = upper.view.convert(upper.view.bounds, to: host)
        let gap = second.frame.minY - frame.maxY
        check(d.stands(2) && upper.popoverPresentationController?.sourceItem === second
              && (0...30).contains(gap), "stacked panel left its page button: \(frame) vs \(second.frame)")
        writeState("done")
      }
    }
    w.rootViewController = root
    w.makeKeyAndVisible()
  }
}
"##;

#[test]
#[ignore = "runs a UIWindowScene probe on an owned ephemeral simulator to verify alert animation, popover reopen, live resize, sourceItem tracking, and partial clipping with W1 seeds"]
fn alert_animation_and_popover_lifecycle_with_w1_seeds() -> exact_apple_tool::Result<()> {
    lifecycle(false)
}

#[test]
#[ignore = "measures native popover frames in a regular-width iPad window"]
fn popover_position_area() -> exact_apple_tool::Result<()> {
    lifecycle(true)
}

fn lifecycle(pad: bool) -> exact_apple_tool::Result<()> {
    let applier_src = fs::read_to_string(repo_root().join("apple/swift/Applier.swift")).unwrap();
    let dialogs_path = repo_root().join("apple/swift/Dialogs.swift");
    let dialogs_src = fs::read_to_string(&dialogs_path).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let anim_path = tmp.path().join("AnimHelpers.swift");
    let harness_path = tmp.path().join("LifecycleHarness.swift");
    fs::write(
        &anim_path,
        applier_helpers::extract_applier_animation_helpers(&applier_src),
    )
    .unwrap();
    fs::write(
        &harness_path,
        [
            DIALOG_TYPES,
            ALERT_POPOVER_LIFECYCLE_HARNESS,
            include_str!("PopoverSides.swift"),
            include_str!("PopoverNamedBox.swift"),
        ]
        .concat(),
    )
    .unwrap();

    let anim_off_seed = dialogs_src.replacen(
        "        owner.present(alert, animated: animate) { [weak alert] in\n",
        "        owner.present(alert, animated: false) { [weak alert] in\n",
        1,
    );
    let anim_suppress_seed = dialogs_src.replacen(
        "      withAnimationsEnabled(animate) {\n        owner.present(alert, animated: animate) { [weak alert] in\n",
        "      withAnimationsEnabled(true) {\n        owner.present(alert, animated: true) { [weak alert] in\n",
        1,
    );
    // Move the same delegate installation past UIKit's adaptation decision.
    let delegate = "panel.presentationController?.delegate = self";
    let after_present = "      nextSeq += 1\n";
    let without_delegate = dialogs_src.replacen(delegate, "", 1);
    assert_ne!(
        without_delegate, dialogs_src,
        "W1 pre-present delegate seed missed"
    );
    let delegate_seed = without_delegate.replacen(
        after_present,
        &format!("{after_present}      if let panel = controller as? ContentController {{ {delegate} }}\n"),
        1,
    );
    assert_ne!(
        delegate_seed, without_delegate,
        "W1 post-present delegate seed missed"
    );
    let mask_seed = dialogs_src.replacen(
        "    content.autoresizingMask = [.flexibleWidth, .flexibleHeight]\n",
        "",
        1,
    );
    // Freeze the initial rectangle by removing both UIKit tracking and the layout observer.
    let frozen_rect_seed = dialogs_src
        .replacen("    if whole {", "    if false {", 1)
        .replace("      placePopover(popover, anchor, container)", "");
    let stale_rect_seed = dialogs_src.replacen("      popover.sourceRect = .null\n", "", 1);
    let seeds = vec![
        (
            "stacked-anchor",
            dialogs_src.replace("container: onPage ?", "container: false && onPage ?"),
            "stacked panel left its page button",
        ),
        (
            "compact-rect",
            dialogs_src.replace(" && !hasSourceRect(controller.presentedViewController)", ""),
            "compact rectangle did not adapt to a sheet",
        ),
        (
            "early-focus",
            dialogs_src.replace("actionSheetOpeners[id] == nil,", "true,"),
            "the sheet released focus before dismissal",
        ),
        (
            "anim-off",
            anim_off_seed,
            "alert show(animated: true) did not animate",
        ),
        (
            "anim-suppress",
            anim_suppress_seed,
            "alert show() inside performWithoutAnimation animated unexpectedly",
        ),
        (
            "delegate",
            delegate_seed,
            "reopened popover adapted to sheet",
        ),
        ("mask", mask_seed, "first popover bounds mismatch"),
        (
            "frozen-rect",
            frozen_rect_seed,
            "popover sourceItem did not track moved anchor",
        ),
        (
            "stale-rect",
            stale_rect_seed,
            "first popover drifted from sourceItem",
        ),
    ];
    // The iPad mutations change only the placement files.
    let folder = |file: &str| match file {
        "PopoverAnchor.swift" | "PopoverRect.swift" | "PopoverRange.swift" => {
            repo_root().join("apple/controls")
        }
        _ => repo_root().join("apple/swift"),
    };
    let read = |file: &str| fs::read_to_string(folder(file).join(file)).unwrap();
    let files = [
        "Dialogs.swift",
        "DialogPresentation.swift",
        "PopoverSide.swift",
        "PopoverAnchor.swift",
        "PopoverRect.swift",
        "PopoverRange.swift",
    ];
    let seeds: Vec<_> = if pad {
        apps::placement_seeds(read)
    } else {
        let seeds = seeds.into_iter();
        seeds.map(|seed| ("Dialogs.swift", seed)).collect()
    };
    for (file, (tag, src, _)) in &seeds {
        assert_ne!(src, &read(file), "W1 {tag} seed anchor missed");
    }

    let pid = std::process::id();
    let sdk = exact_apple_tool::sdk_tool(
        "xcrun",
        &exact_apple_tool::strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios16.0-simulator"
    } else {
        "x86_64-apple-ios16.0-simulator"
    };
    let build_app = |tag: &str,
                     changed: &str,
                     src: &str|
     -> exact_apple_tool::Result<exact_apple_tool::build::Product> {
        let changed_path = tmp.path().join(format!("{tag}-{changed}"));
        fs::write(&changed_path, src).map_err(|e| e.to_string())?;
        let bundle = tmp.path().join(format!("Lifecycle-{tag}.app"));
        fs::create_dir_all(&bundle).map_err(|e| e.to_string())?;
        let id = format!("org.exact.dialog-lifecycle.{pid}.{tag}");
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Lifecycle</string>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleName</key><string>Lifecycle</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>MinimumOSVersion</key><string>16.0</string><key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict>
  <key>UIApplicationSupportsMultipleScenes</key><false/>
  <key>UISceneConfigurations</key><dict>
    <key>UIWindowSceneSessionRoleApplication</key><array><dict>
      <key>UISceneConfigurationName</key><string>Lifecycle</string>
      <key>UISceneClassName</key><string>UIWindowScene</string>
      <key>UISceneDelegateClassName</key><string>Lifecycle.LifecycleSceneDelegate</string>
    </dict></array>
  </dict>
</dict>
</dict></plist>"#
        );
        fs::write(bundle.join("Info.plist"), plist).map_err(|e| e.to_string())?;
        let exec = bundle.join("Lifecycle");
        let mut args = exact_apple_tool::strings(&[
            "swiftc",
            "-parse-as-library",
            "-sdk",
            &sdk,
            "-target",
            triple,
            "-swift-version",
            "5",
            "-module-name",
            "Lifecycle",
            &anim_path.display().to_string(),
            &changed_path.display().to_string(),
            &repo_root()
                .join("apple/swift/AlertUpdate.swift")
                .display()
                .to_string(),
            &harness_path.display().to_string(),
            "-o",
            &exec.display().to_string(),
        ]);
        for file in files.iter().filter(|file| **file != changed) {
            args.push(folder(file).join(file).display().to_string());
        }
        exact_apple_tool::run_swift(&args, tmp.path())?;
        exact_apple_tool::run(
            "/usr/bin/codesign",
            &exact_apple_tool::strings(&["--force", "--sign", "-", &bundle.display().to_string()]),
        )?;
        Ok(exact_apple_tool::build::Product {
            bundle,
            executable: exec,
            identifier: id,
            executable_bytes: 0,
            bundle_bytes: 0,
            ledger: Default::default(),
        })
    };

    let (control, built_seeds) = std::thread::scope(|scope| {
        let ctrl = scope.spawn(|| build_app("control", "Dialogs.swift", &dialogs_src));
        let handles: Vec<_> = seeds
            .iter()
            .map(|(file, (tag, src, expected))| {
                let app = scope.spawn(move || build_app(tag, file, src));
                (*tag, *expected, app)
            })
            .collect();
        let control = ctrl.join().unwrap();
        let mut built = Vec::with_capacity(handles.len());
        for (tag, expected, handle) in handles {
            built.push((tag, expected, handle.join().unwrap()));
        }
        (control, built)
    });
    let control = control?;
    let mut seed_apps = Vec::with_capacity(built_seeds.len());
    for (tag, expected, prod) in built_seeds {
        seed_apps.push((tag, expected, prod?));
    }

    let sim = create_ephemeral_simulator(&format!("dialog-lifecycle-{pid}"), pad)?
        .ok_or("no available iOS simulator runtime")?;
    let run_one =
        |prod: &exact_apple_tool::build::Product| -> exact_apple_tool::Result<Vec<String>> {
            exact_apple_tool::run(
                "xcrun",
                &exact_apple_tool::strings(&[
                    "simctl",
                    "install",
                    &sim.udid,
                    &prod.bundle.display().to_string(),
                ]),
            )?;
            let data = exact_apple_tool::run(
                "xcrun",
                &exact_apple_tool::strings(&[
                    "simctl",
                    "get_app_container",
                    &sim.udid,
                    &prod.identifier,
                    "data",
                ]),
            )?;
            let report = PathBuf::from(data.trim()).join("Documents/lifecycle.json");
            let _ = fs::remove_file(&report);
            let stderr_log = tmp.path().join(format!("{}.stderr", prod.identifier));
            let _ = fs::remove_file(&stderr_log);
            let launched = exact_apple_tool::run(
                "xcrun",
                &exact_apple_tool::strings(&[
                    "simctl",
                    "launch",
                    &format!("--stderr={}", stderr_log.display()),
                    &sim.udid,
                    &prod.identifier,
                ]),
            )?;
            let child_pid = launched
                .split_whitespace()
                .last()
                .and_then(|s| s.parse::<u32>().ok());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let mut last_phase = String::from("none");
            let parsed: exact_apple_tool::Result<serde_json::Value> = loop {
                if let Ok(bytes) = fs::read(&report) {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                        if let Some(p) = v["phase"].as_str() {
                            last_phase = p.to_owned();
                            if p == "done" {
                                break Ok(v);
                            }
                        }
                    }
                }
                if std::time::Instant::now() >= deadline {
                    let err_txt = fs::read_to_string(&stderr_log).unwrap_or_default();
                    break Err(format!(
                        "timed out waiting for {} (last_phase={last_phase}) stderr={err_txt}",
                        prod.identifier
                    )
                    .into());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            };
            if let Some(child_pid) = child_pid {
                let _ = Command::new("kill")
                    .args(["-TERM", &child_pid.to_string()])
                    .output();
            }
            let row: serde_json::Value = parsed?;
            if pad {
                eprintln!("{} {}", prod.identifier, row["frames"]);
            }
            Ok(row["failures"]
                .as_array()
                .ok_or("missing failures")?
                .iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect())
        };
    let f_ctrl = run_one(&control)?;
    assert!(f_ctrl.is_empty(), "control lifecycle failed: {f_ctrl:?}");
    for (tag, expected, app) in &seed_apps {
        let failures = run_one(app)?;
        assert!(
            failures.iter().any(|f| f.contains(expected)),
            "W1 {tag} seed must fail with `{expected}`, got: {failures:?}"
        );
    }
    Ok(())
}
