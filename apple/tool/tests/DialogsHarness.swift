import Foundation
import UIKit

func argument(_ name: String) -> String? { nil }
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  return String(decoding: UnsafeBufferPointer(start: read(&count), count: count), as: UTF8.self)
}

enum SceneTable: UInt32 {
  case dialog = 1
  case dialogpart = 2
  case invocation = 3
  case paint = 4
}
enum SceneKind: UInt32 {
  case box = 1
  case text = 2
  case button = 3
  case field = 4
}
enum SceneFlag { static let disabled: UInt32 = 1 << 0 }
enum SceneNativeEvent: UInt32 {
  case activate = 1
  case close = 2
  case requestclose = 3
  case toggle = 4
}
struct ExactSceneHeader {
  var session: UInt64 = 1
  var revision: UInt64 = 1
  var generation: UInt32 = 1
}
struct ExactSceneTarget {
  var revision: UInt64
  var node: UInt32
  var generation: UInt32
}
final class Authority {
  func same(as other: Authority) -> Bool { self === other }
}
struct NativeTarget {
  var target: ExactSceneTarget
  let authority: Authority
}
struct ExactScenePaint {
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
}
struct ExactSceneNode {
  var frame: CGRect { CGRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height)) }
  var node: UInt32
  var generation: UInt32
  var kind: UInt32
  var flags: UInt32
  var width: Float
  var height: Float
}
struct ExactSceneDialog {
  var node: UInt32
  var kind: UInt32
  var commanded: UInt32
  var closedby: UInt32
  var has_detents: UInt32 = 0
  var grabber: UInt32 = 0
}
struct ExactSceneDialogPart {
  var node: UInt32
  var owner: UInt32
  var part: UInt32
  var style: UInt32
}
struct ExactSceneInvocation {
  var target: UInt32
  var command: UInt32
}
struct ExactSceneNativeDecision {
  var request: UInt64 = 0
  var node: UInt32 = 0
  var generation: UInt32 = 0
  var allowed: UInt32 = 0
}
func exact_snapshot_side_text(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ id: UInt64, _ count: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>? {
  guard let raw, table == SceneTable.dialog.rawValue else { return nil }
  let text = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue().dialogText
  count?.pointee = text.lengthOfBytes(using: String.Encoding.utf8.rawValue)
  return text.utf8String.map { UnsafeRawPointer($0).assumingMemoryBound(to: UInt8.self) }
}
func exact_session_native_decision(
  _ session: UnsafeMutableRawPointer?, _ out: UnsafeMutablePointer<ExactSceneNativeDecision>?
) -> Bool { false }

final class SceneContent: UIView { weak var host: SessionView? }

final class Snapshot {
  var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }
  var dialogText: NSString = ""
  var header = ExactSceneHeader()
  var authority: Authority? = Authority()
  var all: [UInt32] = [1, 2, 3, 4]
  var dialogs: [UInt32: ExactSceneDialog] = [:]
  var parts: [UInt32: ExactSceneDialogPart] = [:]
  var invocations: [UInt32: ExactSceneInvocation] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  var names: [UInt32: String] = [:]
  var texts: [UInt32: String] = [:]
  var inertNodes: Set<UInt32> = []
  var paint: [UInt32: ExactScenePaint] = [:]
  func displayNone(_: UInt32) -> Bool { false }
  func parent(_: UInt32) -> Int64 { -1 }
  func subtree(_ roots: [UInt32]) -> [UInt32] { all }
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func name(_ id: UInt32) -> String { names[id] ?? "" }
  func text(_ id: UInt32) -> String { texts[id] ?? "" }
  func inert(_ id: UInt32) -> Bool { inertNodes.contains(id) }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    nodes[id].map {
      NativeTarget(
        target: ExactSceneTarget(revision: header.revision, node: id, generation: $0.generation),
        authority: authority!)
    }
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .dialog: return dialogs[id] as? T
    case .dialogpart: return parts[id] as? T
    case .invocation: return invocations[id] as? T
    case .paint: return paint[id] as? T
    }
  }
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer? = UnsafeMutableRawPointer.allocate(
    byteCount: 1, alignment: 1)
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var departingLayers = Set<CALayer>()
  var trace: [[String]] = []
  var acknowledgement: Bool?
  var fill: (() -> Void)?
  func flushReports(finishedOnly: Bool) { fill?() }
  var sample: (CGSize, UIEdgeInsets)?
  var sampleResult: Int32 = 0
  var takes = 0
  var refusals: [String] = []
  var events: [(UInt32, SceneNativeEvent)] = []
  var closes: [ExactSceneTarget] = []
  var applyingRevision = false
  var toggles: [String] = []
  var allowRetired = false
  lazy var dialogues = DialogHost(self)
  func worked(_ kind: String, _ id: UInt32) {}
  func refuse(_ msg: String) { refusals.append(msg) }
  @discardableResult func nativeInput(
    _ input: NativeTarget, _ kind: SceneNativeEvent, request: UInt64 = 0, value: String = "",
    reportError: Bool = true
  ) -> Bool {
    if kind == .toggle {
      toggles.append(value)
      if applyingRevision && reportError { refusals.append("busy") }
    }
    if kind == .close { closes.append(input.target) }
    events.append((input.target.node, kind))
    return true
  }
}

extension DialogHost {
  func installDefault(
    _ part: ExactSceneDialogPart, _ action: UIAlertAction, on alert: UIAlertController
  ) {}
  func allowsRetiredAlertHandler() -> Bool { host?.allowRetired == true }
  func auditDialogDetached(_ host: SessionView) {}
  func auditDialogInnerCover(_ content: SceneContent) {}
  func auditDialogFocus(_ phase: String, _ labels: [String]) {
    host?.trace.append([phase] + labels)
  }
}

final class TransitioningOwner: UIViewController {
  var fakeMoving = false
  override var isBeingPresented: Bool { fakeMoving }
}

struct ExactContentOwnerId {
  let node: UInt32
  let generation: UInt32
}
func exact_session_update_owner(
  _: UnsafeMutableRawPointer, _: ExactContentOwnerId, _: UnsafeRawPointer?
) -> Int32 { 0 }
func usesOwnerKeyboard(_: SessionView) -> Bool { false }
func watchOwnerEdge(_: UIView, changed: @escaping @MainActor () -> Void) {}

extension SessionView {
  func sessionError() -> String { "sample refused" }
  func submitControllerSample(
    _: UIViewController, _ content: UIView, _: UInt32, _: UInt32, _: UnsafeMutableRawPointer,
    safe: UIEdgeInsets, cover: Bool
  ) -> Int32? {
    guard !content.bounds.isEmpty else { return nil }
    sample = (content.bounds.size, safe)
    return sampleResult
  }
  func take(resizingDialog: Bool = false) {
    if !deferForSheetLayout(self) { takes += 1 }
  }
}

@MainActor func closeHeaderSearch(_ host: SessionView, _ id: UInt32) -> Bool { false }
@MainActor func paintFitSheet(_ host: SessionView, _ id: UInt32) {
  guard let content = host.dialogues.sheetContent(id), let root = host.views[id] else { return }
  applyFitSheetGround(content, root.frame, root.layer, traits: root.traitCollection)
}

@main
@MainActor
struct DialogsMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func makeSheet() -> SessionView {
    let host = SessionView(frame: .zero)
    let s = host.snapshot!
    s.all = [1]
    s.nodes[1] = ExactSceneNode(
      node: 1, generation: 1, kind: SceneKind.box.rawValue, flags: 0, width: 300, height: 180)
    s.dialogs[1] = ExactSceneDialog(node: 1, kind: 1, commanded: 1, closedby: 1)
    s.dialogText = "Sheet title"
    host.dialogues.refresh(replaced: [])
    return host
  }

  static func checkSheet() {
    let host = makeSheet()
    let s = host.snapshot!
    guard let sheet = host.dialogues.controllers[1]?.sheetPresentationController else {
      check(false, "expected a sheet controller")
      return
    }
    check(sheet.detents.map(\.identifier) == [.init("exact.dialog")], "default content height")
    check(!sheet.prefersGrabberVisible, "a single height defaults to no grabber")
    s.dialogs[1]!.grabber = 1
    host.dialogues.refresh(replaced: [])
    check(sheet.prefersGrabberVisible, "explicit grabber with the default height")
    s.dialogs[1]!.grabber = 0
    s.dialogs[1]!.has_detents = 1
    s.dialogText = "medium large"
    host.dialogues.refresh(replaced: [])
    check(sheet.detents.map(\.identifier) == [.medium, .large], "named heights in order")
    check(sheet.prefersGrabberVisible, "auto shows a grabber on a resizable sheet")
    s.dialogs[1]!.grabber = 2
    host.dialogues.refresh(replaced: [])
    check(!sheet.prefersGrabberVisible, "explicitly hidden grabber")
    s.dialogs[1]!.grabber = 1
    s.dialogText = "128.5"
    host.dialogues.refresh(replaced: [])
    check(sheet.detents.count == 1 && sheet.prefersGrabberVisible, "visible at one point height")
    for heights in ["45% large", "fit-content large"] {
      s.dialogText = heights as NSString
      host.dialogues.refresh(replaced: [])
      check(sheet.detents.count == 2 && sheet.detents.last?.identifier == .large, heights)
    }
    s.dialogs[1]!.has_detents = 0
    s.dialogs[1]!.grabber = 0
    host.dialogues.refresh(replaced: [])
    check(sheet.detents.count == 1 && !sheet.prefersGrabberVisible, "return to the default height")
    check(host.refusals.isEmpty, "sheet configuration refused")
  }

  static func checkOpeningSheetLayout() {
    final class OpeningSheet: DialogHost.ContentController {
      var opening = true
      var dismissing = false
      weak var presenter: UIViewController?
      override var isBeingPresented: Bool { opening }
      override var isBeingDismissed: Bool { dismissing }
      override var presentingViewController: UIViewController? { presenter }
    }
    final class Presenter: UIViewController {
      var duringPresentation: (() -> Void)?
      var finish: (() -> Void)?
      override func present(
        _ controller: UIViewController, animated: Bool, completion: (() -> Void)? = nil
      ) {
        (controller as! OpeningSheet).presenter = self
        duringPresentation?()
        view.addSubview(controller.view)
        finish = completion
      }
    }
    enum Layout: CaseIterable {
      case unchanged, refused, late, absent, synchronous, dismissed, panel, replaced, detached,
        closed
    }
    for layout in Layout.allCases {
      let host = makeSheet()
      let owner = Presenter()
      let window = UIWindow(frame: UIScreen.main.bounds)
      owner.view = host
      window.rootViewController = owner
      window.isHidden = false
      defer { window.isHidden = true }
      let sheet = OpeningSheet()
      sheet.modalPresentationStyle = .pageSheet
      sheet.view = UIView()
      sheet.additionalSafeAreaInsets.bottom = 17
      host.dialogues.controllers[1] = sheet
      bindDialogOwner(host, sheet, 1)
      if layout == .synchronous {
        owner.duringPresentation = {
          check(deferForSheetLayout(host), "a reply bypassed layout inside present")
        }
      }
      host.dialogues.show(1, animated: false)
      if layout != .synchronous {
        check(deferForSheetLayout(host), "the reply did not wait for a page sheet")
      }
      let size = CGSize(width: 653, height: 284)
      sheet.view.bounds.size = .zero
      sheet.viewDidLayoutSubviews()
      check(host.takes == 0 && sheet.lastLayout == nil, "empty bounds released a reply")
      switch layout {
      case .absent: break
      case .dismissed: sheet.dismissing = true
      case .panel: host.snapshot?.dialogs[1]?.kind = 3
      case .replaced, .detached, .closed:
        sheet.opening = layout != .detached
        sheet.presenter = nil
        if layout == .replaced {
          host.snapshot?.nodes[1]?.generation += 1
          host.dialogues.refresh(replaced: [1])
        } else if layout == .detached {
          host.dialogues.reconcilePresented()
        } else {
          host.dialogues.close(1)
        }
        var drained = false
        DispatchQueue.main.async { drained = true }
        wait { drained }
        check(host.takes == 1, "losing a sheet stranded the reply: \(layout)")
      case .unchanged, .refused, .late, .synchronous:
        host.sampleResult = layout == .refused ? -1 : 0
        sheet.view.bounds.size = size
        if layout == .late {
          sheet.opening = false
          wait { host.sample != nil }
        } else {
          if layout != .synchronous { sheet.viewSafeAreaInsetsDidChange() }
          sheet.viewDidLayoutSubviews()
        }
        check(
          host.sample?.0 == size,
          "the first sheet layout left the window width for the next revision")
        check(host.sample?.1 == sheet.view.safeAreaInsets, "the sheet lost its safe area")
        if layout == .refused {
          check(
            host.refusals == ["sample refused"] && host.takes == 0,
            "a refused sample released a reply")
        } else {
          check(host.takes == 1, "an unchanged sample stranded the reply: \(layout)")
        }
        if layout == .synchronous {
          let before = sheet.view.safeAreaInsets.bottom
          sheet.additionalSafeAreaInsets.bottom += 10
          sheet.viewSafeAreaInsetsDidChange()
          wait { host.sample?.1.bottom != before }
          check(host.sample?.1.bottom == before + 10, "a later inset was lost during presentation")
        }
      }
      sheet.opening = false
      owner.finish?()
      check(
        host.takes == (layout == .refused ? 0 : 1), "wrong reply count at completion: \(layout)")
    }
  }

  /// A sheet can be larger than its dialog. The dialog's surface continues through it.
  static func checkSheetGround() {
    let host = makeSheet()
    let content = host.dialogues.sheetContent(1)!
    let root = UIView(frame: CGRect(x: 0, y: 0, width: 300, height: 180))
    host.views[1] = root
    content.bounds.size = CGSize(width: 300, height: 400)
    func ground(_ style: UIUserInterfaceStyle, _ message: String, is expected: UIColor) {
      host.dialogues.refresh(replaced: [])
      let traits = UITraitCollection(userInterfaceStyle: style)
      check(
        content.backgroundColor?.resolvedColor(with: traits)
          == expected.resolvedColor(with: traits),
        "\(message): \(String(describing: content.backgroundColor))")
    }
    root.backgroundColor = UIColor { $0.userInterfaceStyle == .dark ? .blue : .red }
    ground(.light, "the light surface", is: .red)
    ground(.dark, "the dark surface", is: .blue)
    root.overrideUserInterfaceStyle = .dark
    ground(.light, "the dialog's own color scheme", is: .blue)
    root.overrideUserInterfaceStyle = .unspecified
    root.backgroundColor = .green
    ground(.light, "a changed surface", is: .green)
    let others: [(String, () -> Void, () -> Void)] = [
      ("rounded", { root.layer.cornerRadius = 12 }, { root.layer.cornerRadius = 0 }),
      ("faded", { root.alpha = 0.5 }, { root.alpha = 1 }),
      ("inset", { root.frame.origin.x = 20 }, { root.frame.origin.x = 0 }),
      (
        "translucent", { root.backgroundColor = .red.withAlphaComponent(0.5) },
        { root.backgroundColor = .green }
      ),
    ]
    for (name, change, restore) in others {
      change()
      ground(.light, "a \(name) dialog keeps the system sheet", is: .systemBackground)
      restore()
      ground(.light, "after a \(name) dialog", is: .green)
    }
    content.bounds.size.width = 390
    host.dialogues.controllers[1]!.viewDidLayoutSubviews()
    check(content.backgroundColor == .systemBackground, "a wider sheet than its dialog")
  }

  static func wait(until ready: () -> Bool) {
    let deadline = Date().addingTimeInterval(5)
    while !ready() && Date() < deadline {
      _ = RunLoop.main.run(mode: .default, before: deadline)
    }
  }

  static func addBanner(_ scene: Snapshot) {
    scene.dialogs[2] = ExactSceneDialog(node: 2, kind: 3, commanded: 2, closedby: 0)
    scene.nodes[2] = scene.nodes[1]
    scene.nodes[2]?.node = 2
    scene.paint[2] = ExactScenePaint(background_light: 255)
    scene.all.append(2)
  }

  static func checkBannerFocus() {
    let host = makeSheet()
    let scene = host.snapshot!
    addBanner(scene)
    let window = UIWindow(frame: UIScreen.main.bounds)
    let owner = UIViewController()
    owner.view = host
    window.rootViewController = owner
    window.isHidden = false
    defer { window.isHidden = true }
    host.dialogues.refresh(replaced: [])
    host.dialogues.show(2, animated: false)
    check(host.dialogues.banners(over: nil) == [2], "missing banner")
    check(host.trace.isEmpty, "opening a banner moved VoiceOver")
    check(host.dialogues.exposesLiveText(2), "a visible banner could not announce its text")
    host.dialogues.close(2)
    check(host.trace.isEmpty, "closing a banner moved VoiceOver")
    check(host.toggles == ["closed,open", "open,closed"], "missing banner transitions")
    host.dialogues.show(2, animated: false)
    host.dialogues.close(2, timing: .afterPostedTurn)
    let deferred = host.toggles.count == 3
    host.dialogues.show(2, animated: false)
    var drained = false
    DispatchQueue.main.async { drained = true }
    wait { drained }
    let cycle = ["closed,open", "open,closed"]
    let reopened = host.toggles == cycle + cycle + ["closed,open"]
    scene.inertNodes.insert(2)
    host.dialogues.close(2)
    scene.inertNodes.remove(2)
    let skippedInert = host.toggles.last == "closed,open"
    host.dialogues.show(2, animated: false)
    host.applyingRevision = true
    let panel = scene.dialogs.removeValue(forKey: 2)
    host.dialogues.refresh(replaced: [])
    host.applyingRevision = false
    check(
      deferred && reopened && skippedInert && host.toggles.count == 6 && host.refusals.isEmpty,
      "deferred \(deferred), reopened \(reopened), inert \(skippedInert), events \(host.toggles), refusals \(host.refusals)"
    )
    scene.dialogs[2] = panel
    host.dialogues.refresh(replaced: [])
    host.dialogues.returnFocus(nil)
    check(host.trace == [["close"]], "missed the request to return focus")
    host.dialogues.show(2, animated: false)
    host.dialogues.show(1, animated: false)
    check(host.dialogues.coversAccessibility(of: owner), "the sheet did not cover the page")
    check(!host.dialogues.exposesLiveText(2), "a covered banner could announce its text")
  }

  static func checkModalToPopover(behindBanner: Bool) {
    let host = makeSheet()
    let scene = host.snapshot!
    let window = UIWindow(frame: UIScreen.main.bounds)
    let owner = UIViewController()
    owner.view = host
    window.rootViewController = owner
    window.isHidden = false
    defer { window.isHidden = true }
    let dialogs = host.dialogues
    dialogs.show(1, animated: false)
    check(host.toggles.isEmpty, "ordinary sheet reported a toggle")
    // A fresh presenter can show the popover before the posted close runs.
    let next = UIViewController()
    owner.view = nil
    next.view = host
    window.rootViewController = next
    if behindBanner {
      addBanner(scene)
      dialogs.refresh(replaced: [])
      dialogs.show(2, animated: false)
      check(dialogs.stands(2), "banner did not open")
      dialogs.close(2, timing: .afterPostedTurn)
    }
    // The sheet's row returns to its declared popover kind when the modal ends.
    scene.dialogs[1] = ExactSceneDialog(node: 1, kind: 3, commanded: 2, closedby: 0)
    scene.paint[1] = ExactScenePaint(background_light: 255)
    UIView.performWithoutAnimation {
      dialogs.close(1, timing: behindBanner ? .immediate : .afterPostedTurn)
    }
    dialogs.refresh(replaced: [1], animated: false)
    dialogs.show(1, animated: false)
    var drained = false
    DispatchQueue.main.async { drained = true }
    wait { drained }
    check(dialogs.stands(1), "popover did not reopen")
    check(host.closes.count == 1, "opening a popover lost the modal close")
    let banner = behindBanner ? ["closed,open", "open,closed"] : []
    check(host.toggles == banner + ["open,closed", "closed,open"], "switch order: \(host.toggles)")
  }

  static func checkCloseTargets() {
    enum Change: CaseIterable { case revision, removed, replaced, construction }
    for retire in [false, true] {
      for change in Change.allCases {
        let host = makeSheet()
        let s = host.snapshot!
        let window = UIWindow(frame: UIScreen.main.bounds)
        let owner = UIViewController()
        owner.view = host
        window.rootViewController = owner
        window.isHidden = false
        window.layoutIfNeeded()
        defer { window.isHidden = true }
        host.dialogues.show(1, animated: false)
        check(
          host.dialogues.presentedChain() == [1],
          "sheet did not open for \(change), retirement \(retire)")
        s.header.revision += 1
        switch change {
        case .revision: break
        case .removed: s.nodes[1] = nil
        case .replaced: s.nodes[1]!.generation += 1
        case .construction: s.authority = Authority()
        }
        if retire {
          s.all = []
          host.dialogues.refresh(replaced: [], animated: false)
        } else {
          UIView.performWithoutAnimation { host.dialogues.close(1) }
        }
        if change == .construction || (retire && change != .revision) {
          check(host.closes.isEmpty, "invalid Close after \(change), retirement \(retire)")
        } else {
          let revision: UInt64 = change == .revision ? 2 : 1
          check(
            host.closes.count == 1 && host.closes.first?.generation == 1
              && host.closes.first?.revision == revision,
            "wrong Close target after \(change), retirement \(retire)")
        }
      }
    }
  }

  static func checkAlert(replaceAuthority: Bool) {
    let owner = TransitioningOwner()
    owner.view.backgroundColor = .systemBackground
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    window.rootViewController = owner
    window.isHidden = false
    window.layoutIfNeeded()

    let host = SessionView(frame: owner.view.bounds)
    owner.view.addSubview(host)
    let s = host.snapshot!
    // Alert dialog id=1 with message node=2 and two actions: Cancel (id=3) and Save (id=4, initially disabled).
    s.dialogs[1] = ExactSceneDialog(node: 1, kind: 0, commanded: 1, closedby: 1)
    s.nodes[1] = ExactSceneNode(
      node: 1, generation: 1, kind: SceneKind.box.rawValue, flags: 0, width: 300, height: 180)
    s.nodes[2] = ExactSceneNode(
      node: 2, generation: 1, kind: SceneKind.text.rawValue, flags: 0, width: 280, height: 20)
    s.parts[2] = ExactSceneDialogPart(node: 2, owner: 1, part: 2, style: 0)
    s.texts[2] = "Enter a name"
    s.nodes[3] = ExactSceneNode(
      node: 3, generation: 1, kind: SceneKind.button.rawValue, flags: 0, width: 80, height: 40)
    s.parts[3] = ExactSceneDialogPart(
      node: 3, owner: 1, part: 4, style: UInt32(UIAlertAction.Style.cancel.rawValue))
    s.names[3] = "Cancel"
    s.nodes[4] = ExactSceneNode(
      node: 4, generation: 1, kind: SceneKind.button.rawValue, flags: SceneFlag.disabled, width: 80,
      height: 40)
    s.parts[4] = ExactSceneDialogPart(
      node: 4, owner: 1, part: 4, style: UInt32(UIAlertAction.Style.default.rawValue))
    s.names[4] = "Save"

    host.dialogues.refresh(replaced: [])
    // 1. Mid-transition show() retry: owner reports isBeingPresented == true on first show().
    owner.fakeMoving = true
    host.dialogues.show(1)
    check(
      host.dialogues.controllers[1]?.presentingViewController == nil,
      "should not present while owner is mid-transition")
    // Transition ends -> scheduled retry presents dialog 1 automatically.
    owner.fakeMoving = false
    wait { host.dialogues.controllers[1]?.presentingViewController != nil }
    guard let alert = host.dialogues.controllers[1] as? UIAlertController,
      alert.presentingViewController != nil
    else {
      check(false, "DialogHost.show() retry did not present alert after transition ended")
      return
    }
    check(alert.actions.count == 2, "expected 2 alert actions")
    check(alert.actions[1].isEnabled == false, "Save action must start disabled")

    // 2. Dynamic toggle of disabled bit on open alert MUST update isEnabled in place without refusing!
    s.nodes[4]!.flags = 0
    host.dialogues.refresh(replaced: [])
    check(
      host.refusals.isEmpty, "toggling disabled on open alert MUST NOT refuse: \(host.refusals)")
    check(
      host.dialogues.controllers[1] === alert,
      "open alert controller must stay intact on disabled toggle")
    check(alert.actions[1].isEnabled == true, "Save action.isEnabled must update to true in place")
    check(
      host.dialogues.replacing.isEmpty && host.dialogues.waiting.isEmpty,
      "an enabled action must not show the alert again")

    s.header.revision += 2
    host.dialogues.refresh(replaced: [])
    var tapped: ExactSceneTarget?
    host.dialogues.handlers[4]? { target, _ in
      tapped = target.target
      return true
    }
    check(
      tapped?.node == 4 && tapped?.generation == 1 && tapped?.revision == s.header.revision,
      "a retained alert action must use the current presentation")
    s.nodes[4]!.generation += 1
    host.dialogues.handlers[4]? { _, _ in
      check(false, "a retained alert action reached a replacement button")
      return true
    }
    s.nodes[4]!.generation -= 1

    // Toggle back to disabled -> updates to false in place without refusing.
    s.nodes[4]!.flags = SceneFlag.disabled
    host.dialogues.refresh(replaced: [])
    check(
      host.refusals.isEmpty, "re-disabling action on open alert MUST NOT refuse: \(host.refusals)")
    check(alert.actions[1].isEnabled == false, "Save action.isEnabled must update back to false")

    // 3. UIKit cannot rename an action, so the host shows the alert again. A presentation goes first,
    // and without an app UIKit never ends this one. `alerts.rs` checks the new alert in an app.
    s.names[4] = "Commit"
    host.dialogues.refresh(replaced: [])
    check(
      host.refusals.isEmpty && host.dialogues.waiting == [1]
        && host.dialogues.controllers[1] === alert,
      "a renamed action must wait for the presentation: \(host.refusals)")

    host.dialogues.close(1, timing: .afterPostedTurn)
    s.header.revision += 3
    if replaceAuthority { s.authority = Authority() }
    var drained = false
    DispatchQueue.main.async { drained = true }
    wait { drained }
    check(drained, "the posted turn did not run")
    check(host.toggles.isEmpty, "plain alert posted \(host.toggles)")
    if replaceAuthority {
      check(host.closes.isEmpty, "a Close crossed into another construction")
      let retired = host.dialogues.handlers[4]!
      host.dialogues.dispose()
      host.allowRetired = true
      retired { _, _ in
        check(false, "a retired action crossed into another construction")
        return true
      }
    } else {
      check(
        host.closes.count == 1 && host.closes.first?.node == 1
          && host.closes.first?.generation == 1 && host.closes.first?.revision == s.header.revision,
        "a deferred close must use the presentation at delivery")
    }
    window.isHidden = true
  }

  /// UIKit has dismissed the alert for an update, and the host leaves before it can show it again.
  static func checkAbandonedUpdate() {
    let owner = UIViewController()
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    window.rootViewController = owner
    window.isHidden = false
    let host = SessionView(frame: owner.view.bounds)
    owner.view.addSubview(host)
    let s = host.snapshot!
    s.dialogs[1] = ExactSceneDialog(node: 1, kind: 0, commanded: 1, closedby: 1)
    s.nodes[1] = ExactSceneNode(
      node: 1, generation: 1, kind: SceneKind.box.rawValue, flags: 0, width: 300, height: 180)
    host.dialogues.refresh(replaced: [])
    host.dialogues.show(1)
    check(host.dialogues.presented[1] != nil, "the alert to update is missing")

    host.dialogues.replacing = [1]
    host.dialogues.controllers[1] = UIAlertController()
    host.removeFromSuperview()
    host.dialogues.show(1)
    host.dialogues.reconcilePresented()
    check(host.closes.count == 1, "an update that cannot show its alert again must close it")
    host.dialogues.replacing = [1]
    host.dialogues.dispose()
    check(host.dialogues.replacing.isEmpty, "a disposed host kept an update")
    window.isHidden = true
  }

  static func checkReopenedAlert() {
    let host = makeSheet()
    let scene = host.snapshot!
    let owner = UIViewController()
    owner.view = host
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.rootViewController = owner
    window.isHidden = false
    defer { window.isHidden = true }
    let dialogs = host.dialogues
    scene.dialogs[1] = ExactSceneDialog(node: 1, kind: 0, commanded: 2, closedby: 1)
    dialogs.refresh(replaced: [1], animated: false)
    dialogs.show(1, animated: false)
    // A new presenter can reopen the alert before the posted close runs.
    let next = UIViewController()
    owner.view = nil
    next.view = host
    window.rootViewController = next
    UIView.performWithoutAnimation { dialogs.close(1, timing: .afterPostedTurn) }
    dialogs.refresh(replaced: [1], animated: false)
    dialogs.show(1, animated: false)
    var drained = false
    DispatchQueue.main.async { drained = true }
    wait { drained }
    check(dialogs.stands(1), "alert did not reopen")
    check(
      host.events.map(\.1) == [.toggle, .close, .toggle, .toggle]
        && host.toggles == ["closed,open", "open,closed", "closed,open"],
      "reopened alert: \(host.events), \(host.toggles)")
  }

  static func main() {
    checkReopenedAlert()
    checkMenuReuse()
    checkSheet()
    checkOpeningSheetLayout()
    checkSheetGround()
    checkAlert(replaceAuthority: false)
    checkAlert(replaceAuthority: true)
    checkAbandonedUpdate()
    checkBannerFocus()
    checkModalToPopover(behindBanner: false)
    checkModalToPopover(behindBanner: true)
    checkCloseTargets()
    print("DIALOGS_DYNAMIC_DISABLED_AND_RETRY_PASSED")
    exit(0)
  }
}

final class SceneButton: UIButton { weak var host: SessionView? }
final class ControlMenuButton: UIButton {
  weak var host: SessionView?
  weak var control: UIControl?
}

func menuTarget(_ scene: Snapshot, _ id: UInt32) -> UInt32? {
  scene.invocations[id]?.target
}

extension DialogsMain {
  static func checkMenuReuse() {
    let host = makeSheet()
    let scene = host.snapshot!
    let button = SceneButton()
    button.tag = 7
    button.host = host
    let interaction = UIContextMenuInteraction(delegate: button)
    let first = UIContextMenuConfiguration()
    let second = UIContextMenuConfiguration()
    func open(_ menu: UIContextMenuConfiguration, _ target: UInt32) {
      scene.invocations[7] = ExactSceneInvocation(target: target, command: 6)
      button.contextMenuInteraction(interaction, willDisplayMenuFor: menu, animator: nil)
    }
    func end(_ menu: UIContextMenuConfiguration) {
      button.contextMenuInteraction(interaction, willEndFor: menu, animator: nil)
    }
    addBanner(scene)
    scene.dialogs[1]?.kind = 3
    host.views[7] = button
    open(first, 1)
    end(first)
    check(host.events.isEmpty, "menu without toggle posted \(host.events)")
    host.views[7] = nil
    open(first, 2)
    end(first)
    check(host.events.isEmpty, "detached opener posted \(host.events)")
    host.views[7] = button
    scene.dialogs[1]?.commanded = 2
    open(first, 1)
    // The button serves a new row before UIKit finishes the first dismissal.
    open(second, 2)
    end(first)
    end(second)
    check(
      host.events.map(\.0) == [1, 2, 1, 2]
        && host.toggles == ["closed,open", "closed,open", "open,closed", "open,closed"],
      "recycled menu: \(host.events), \(host.toggles)")
  }
}
