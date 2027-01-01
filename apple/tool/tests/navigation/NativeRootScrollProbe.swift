import Foundation
import UIKit

struct ExactSceneRemoval { let table: UInt32, key: UInt64 }
struct ExactSceneAuthored {
  static let displayNone: UInt32 = 1
  let node, state: UInt32
}
struct ExactSceneScrollPolicy {
  let node: UInt32
  let content_bottom: Float = 48
  let vertical_bottom: Float = 40
}
struct Revision {
  var scroll_policies: [ExactSceneScrollPolicy] = []
  var header = (whole: 0, revision: 1)
  let roles: [ExactSceneAuthored] = []
  var removals: [ExactSceneRemoval] = []
}
enum SceneTable: UInt32 {
  case node = 0
  case chrome = 1
  case chromeitem = 2
  case covered = 3
  case paint = 4
  case nativeviewdata = 5
  case cliprect = 6
  case authored = 7
  case scrollpolicy = 8
}
enum SceneKind: UInt32 { case button, field, box, image, text, nativeview }
enum SceneRole: UInt32 {
  case none = 0
  case group = 37
}
enum SceneNativeEvent: UInt32 {
  case activate = 1
  case controlchange, hoverenter, hoverleave, focus, blur, key, submit, load, message,
    intrinsicsize
}
struct NativeTarget { var target: ExactSceneNode }
struct ExactSceneEntry {
  var visit: UInt64
  var node: UInt32
  var outlet: UInt32
  var column: UInt32 = 0
}
struct ExactSceneChrome {
  var node: UInt32
  var bar: UInt32 = 1
  var mode: UInt32 = 0
  var title_mode: UInt32 = 0
  var scroll: UInt32 = 0
  var header: UInt32 = 0
  var back: UInt32 = 0
  var title_weight: UInt32 = 0
  var subtitle: UInt32 = 0
}
struct ExactSceneChromeItem {
  var node: UInt32
  var route: UInt32
  var header: UInt32
  var ordinal: UInt32
  var flags: UInt32
}
struct ExactSceneCovered {
  var node: UInt32
  var whole: UInt32
}
struct ExactSceneClipRect { var node: UInt32 }
struct ExactSceneNode {
  var kind = SceneKind.box.rawValue
  var node: UInt32
  var generation: UInt32 = 1
  var frame: CGRect = .zero
}

@MainActor func barMenuFlag(_ host: SessionView, _ id: UInt32) -> UInt32 { 0 }
@MainActor func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? {
  nil
}
@MainActor func refreshChromeBadges(_: SessionView, _: Set<UInt32>?, _: Set<UInt32>?) {}
@MainActor func projectChromeBadge(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) {}
@MainActor func allowZeroScrollSeed() -> Bool { false }
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let bytes = read(&count) else { return "" }
  return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
}
func exact_snapshot_side_text(
  _ raw: UnsafeMutableRawPointer?, _ table: UInt32, _ key: UInt64, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  guard table == SceneTable.nativeviewdata.rawValue else { return nil }
  let sample: StaticString =
    key == 66 ? "unknown.menu\0{}" : key == 62 ? "listtest.plain\0{}" : "listtest.menu\0{}"
  len.pointee = sample.utf8CodeUnitCount
  return sample.utf8Start
}

func exact_session_run(_ session: UnsafeMutableRawPointer) -> Bool { true }

@MainActor func coveredArrangementRoots(_ host: SessionView) -> Set<UInt32>? {
  host.snapshot?.covered
}

final class Snapshot {
  var covered = Set<UInt32>()
  var raw: UnsafeMutableRawPointer? = nil
  let header = (revision: UInt64(1), generation: UInt32(1))
  var entries: [ExactSceneEntry] = []
  var policy: ExactSceneScrollPolicy?
  var chromes: [UInt32: ExactSceneChrome] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  var childrenByNode: [UInt32: [UInt32]] = [:]
  func font(_ id: UInt32) -> Float? { nil }
  func children(_ id: UInt32) -> [UInt32] { childrenByNode[id] ?? [] }
  func subtree(_ roots: [UInt32]) -> [UInt32] { roots }
  var parentOfSketch: Int64 = -1
  func parent(_ id: UInt32) -> Int64 {
    id == 102 ? parentOfSketch : (childrenByNode[60]?.contains(id) == true ? 60 : -1)
  }
  func displayNone(_ id: UInt32) -> Bool { id == 30 }
  func name(_ id: UInt32) -> String { "" }
  func text(_ id: UInt32) -> String { "" }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
  func role(_ id: UInt32) -> SceneRole { .none }
  func nativeTarget(_ id: UInt32) -> NativeTarget? { nil }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .scrollpolicy, policy?.node == id { return policy as? T }
    return table == .chrome ? chromes[id] as? T : nil
  }
}

final class ModalState {
  var navigation: [UInt32: UINavigationController] = [:]
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var navigation: [UInt32: UINavigationController] = [:]
  var modals = ModalState()
  var viewportOutlet: UInt32? = 1
  var modalGroups: [(group: UInt32, entries: [ExactSceneEntry])] = []
  func entryGroups() -> [UInt32: [ExactSceneEntry]] {
    if let entry = entryByNode[60] { return [6: [entry]] }
    return [1: [ExactSceneEntry(visit: 1, node: 10, outlet: 1)]]
  }
  func modalEntryGroups() -> [(group: UInt32, entries: [ExactSceneEntry])] { modalGroups }
  func splitColumnNav(_ outlet: UInt32, _ column: UInt32) -> UINavigationController? { nil }
  func worked(_ kind: String, _ id: UInt32) {}
  func update(_ id: UInt32) {
    if views[id] == nil { views[id] = SceneNativeViewContainer() }
    try! syncNativeViewFace(id)
  }
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {}
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? { nil }
  func projectBackTestIdentifier(_ id: UInt32, native: Bool) {}
  func testIdentifier(_ id: UInt32) -> String? { nil }
  @discardableResult
  func nativeInput(
    _ target: NativeTarget, _ kind: SceneNativeEvent, value: String, reportError: Bool = true
  ) -> Bool { true }
  func postNativeInput(
    _ target: NativeTarget, _ kind: SceneNativeEvent, value: String, reportError: Bool
  ) -> Bool { true }
  func take() {}
  func reportNativeIntrinsicSize(_ id: UInt32, _ size: CGSize) {}
  func scheduleDeferredNativeMount(_ id: UInt32, _ container: SceneNativeViewContainer) {}
  func refuse(_ message: String) {
    fputs("REFUSE: \(message)\n", stderr)
    exit(2)
  }
}

func embedsControllers(_: NativeMount.Type) -> Bool { true }

@MainActor func nativeViewOwner(_ host: SessionView, _ node: UInt32) -> UIViewController? {
  host.controllers[1]
}

private final class PanelInstance: ExactNativeInstance {
  final class Panel: UIViewController {
    override func loadView() { view = UIScrollView() }
  }
  let panel = Panel()
  override var viewController: UIViewController? { panel }
}

private final class ScrollListInstance: ExactNativeInstance {
  let scroll = UIScrollView()
  override var view: ExactNativeView { scroll }
  var released: [CGFloat] = []
  override func destroy() {
    released = [scroll.contentInset.bottom, scroll.verticalScrollIndicatorInsets.bottom]
  }
}

private final class PlainBoxInstance: ExactNativeInstance {
  let box = UIView()
  override var view: ExactNativeView { box }
  override var contentScrollView: UIScrollView? { nominated }
  var nominated: UIScrollView?
}

private final class MenuInstance: ExactNativeInstance, ExactNavigationItemObserver {
  let anchor = UIView()
  let item = UIBarButtonItem(title: "Actions", menu: UIMenu(children: []))
  override var view: ExactNativeView { anchor }
  func updateNavigationItem(for controller: UIViewController) {
    controller.navigationItem.leftBarButtonItem = item
  }
}

private final class PushProbe: UINavigationController {
  var supplementsBack = false
  var leadingAtPush: [UIBarButtonItem] = []
  override func pushViewController(_ controller: UIViewController, animated: Bool) {
    supplementsBack = controller.navigationItem.leftItemsSupplementBackButton
    leadingAtPush = controller.navigationItem.leftBarButtonItems ?? []
    super.pushViewController(controller, animated: animated)
  }
}

private final class ListTestModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      "panel": ExactNativeFactory(for: ListTestModule.self) { _, _, events in
        PanelInstance(events: events)
      },
      "menu": ExactNativeFactory(for: ListTestModule.self, firstFrame: true) { _, _, events in
        MenuInstance(events: events)
      },
      "list": ExactNativeFactory(for: ListTestModule.self) { _, _, events in
        ScrollListInstance(events: events)
      },
      "plain": ExactNativeFactory(for: ListTestModule.self) { _, _, events in
        PlainBoxInstance(events: events)
      },
    ]
  }
}

func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {
  guard let dot = tag.firstIndex(of: "."), String(tag[..<dot]) == "listtest" else { return nil }
  return (ListTestModule.self, String(tag[tag.index(after: dot)...]))
}

// A controller can change the adjusted inset synchronously at nomination.
private final class BarScroll: UIScrollView {
  var band: CGFloat = 13
  var fingerDown = false
  override var isTracking: Bool { fingerDown }
  dynamic override var safeAreaInsets: UIEdgeInsets {
    get { adjustedContentInset }
    set { band = newValue.top }
  }
  override var adjustedContentInset: UIEdgeInsets {
    UIEdgeInsets(top: band, left: 0, bottom: 0, right: 0)
  }
}

private final class SpyScrollVC: UIViewController {
  var onSelection: ((BarScroll) -> Void)?
  var topSetCalls: [UIScrollView?] = []
  override func setContentScrollView(_ scrollView: UIScrollView?, for edge: NSDirectionalRectEdge) {
    if edge.contains(.top) { topSetCalls.append(scrollView) }
    super.setContentScrollView(scrollView, for: edge)
    if let scroll = scrollView as? BarScroll { onSelection?(scroll) }
  }
}

@main
@MainActor
struct NativeRootScrollProbeMain {
  static func checkBarSpace(_ check: (Bool, String) -> Void) {
    let host = SessionView()
    let snapshot = Snapshot()
    let policy = ExactSceneScrollPolicy(node: 1)
    host.snapshot = snapshot
    let box = SceneNativeViewContainer(frame: CGRect(x: 0, y: 0, width: 300, height: 400))
    defer { box.teardown() }
    func mount(_ tag: String, accepted: Bool = true) {
      try! box.configure(
        nodeId: 1, payload: "listtest." + tag, sessionView: host, accepted: accepted)
    }

    mount("list")
    let list = box.instance as! ScrollListInstance
    let scroll = list.scroll
    host.views[1] = box
    func edges() -> [CGFloat] {
      [scroll.contentInset.bottom, scroll.verticalScrollIndicatorInsets.bottom]
    }
    snapshot.policy = policy
    settleBarSpaces(host, Revision(header: (whole: 1, revision: 1)))
    check(edges() == [48, 40], "whole revision missed the bar")
    for _ in 0..<3 {
      scroll.contentInset.top = 10
      scroll.verticalScrollIndicatorInsets.top = 0
    }
    check(edges() == [48, 40], "repeating a top inset added the bar twice")
    let current = scroll.contentInset
    scroll.contentInset = current
    check(edges() == [48, 40], "copying the inset added the bar twice")
    snapshot.policy = nil
    let removal = ExactSceneRemoval(table: SceneTable.scrollpolicy.rawValue, key: 1)
    settleBarSpaces(host, Revision(removals: [removal]))
    check(edges() == [0, 0], "removed policy left the bar in place")
    snapshot.policy = policy
    settleBarSpaces(host, Revision(scroll_policies: [policy]))
    check(edges() == [48, 40], "incremental revision missed the bar")

    scroll.contentInset.bottom = 12
    scroll.verticalScrollIndicatorInsets.bottom = 5
    scroll.contentInset.bottom = 48
    scroll.verticalScrollIndicatorInsets.bottom = 40
    check(edges() == [96, 80], "the bar missed a change to the module's bottom insets")
    scroll.contentInset.left = 10
    check(edges() == [96, 80], "a left inset added the bar twice")
    scroll.scrollIndicatorInsets = UIEdgeInsets(top: 0, left: 0, bottom: 12, right: 0)
    box.setNeedsLayout()
    box.layoutIfNeeded()
    check(scroll.verticalScrollIndicatorInsets.bottom == 52, "layout missed the indicator inset")

    scroll.contentInset.bottom = 7
    mount("list\0{\"@exact:id\":\"other\"}", accepted: false)
    check(list.released == [7, 12], "destroy saw the bar on replacement")
    let replacement = box.instance as! ScrollListInstance
    AppModuleHost.attached(to: host)?.applied(false)
    check(replacement.released == [0, 0], "destroy saw the bar on rejection")

    mount("plain")
    let widget = box.instance as! PlainBoxInstance
    let holder = UIView()
    widget.box.addSubview(holder)
    box.layoutIfNeeded()
    func replace() {
      widget.nominated?.removeFromSuperview()
      let next = UIScrollView()
      widget.nominated = next
      holder.addSubview(next)
    }
    weak var old: UIScrollView?
    autoreleasepool {
      replace()
      box.layoutIfNeeded()
      check(widget.nominated?.contentInset.bottom == 48, "missed late nested scroll view")
      box.setNeedsLayout()
      box.layoutIfNeeded()
      old = widget.nominated
      replace()
    }
    check(old == nil, "the old scroll view survived replacement")
    box.layoutIfNeeded()
    check(widget.nominated?.contentInset.bottom == 48, "a fresh scroll view missed the bar")
    let last = widget.nominated!
    last.removeFromSuperview()
    widget.nominated = nil
    box.layoutIfNeeded()
    check(last.contentInset.bottom == 0, "the removed scroll view kept the bar")
    replace()
    box.layoutIfNeeded()
    check(widget.nominated?.contentInset.bottom == 48, "missed a returning nested scroll view")
  }

  static func main() async {
    func afterLayout() async {
      await withCheckedContinuation { done in
        DispatchQueue.main.async { done.resume() }
      }
    }

    precondition(MemoryLayout<BarBackTitle>.size == 0)
    var failures: [String] = []
    func check(_ ok: Bool, _ msg: String) { if !ok { failures.append(msg) } }

    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let snap = Snapshot()
    snap.nodes[10] = ExactSceneNode(node: 10)
    snap.nodes[20] = ExactSceneNode(node: 20)
    snap.chromes[10] = ExactSceneChrome(node: 10)
    snap.chromes[20] = ExactSceneChrome(node: 20)
    host.snapshot = snap

    let routeVC = SpyScrollVC()
    let routeRoot = UIView(frame: host.bounds)
    routeVC.view = routeRoot
    let nav = UINavigationController(rootViewController: routeVC)
    host.controllers[1] = routeVC
    host.navigation[1] = nav
    // Leave host.views[10] == nil to cover standard viewless route roots (mounted onto c.view).

    let modalVC = SpyScrollVC()
    let modalRoot = UIView(frame: host.bounds)
    modalVC.view = modalRoot
    let modalNav = UINavigationController(rootViewController: modalVC)
    host.controllers[2] = modalVC
    host.modals.navigation[9] = modalNav
    host.modalGroups = [(group: 9, entries: [ExactSceneEntry(visit: 2, node: 20, outlet: 1)])]
    host.views[20] = modalRoot

    // 1. No native scroll container -> nil.
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.contentScrollView(for: .top) == nil, "empty route must not set contentScrollView")

    // 2. Single native scroll container + non-scroll container -> nominates the lone native scroll
    //    for both primary navigation and modal panel chrome.
    let c1 = SceneNativeViewContainer()
    routeRoot.addSubview(c1)
    try! c1.configure(nodeId: 101, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    let cPlain = SceneNativeViewContainer()
    routeRoot.addSubview(cPlain)
    try! cPlain.configure(
      nodeId: 102, payload: "listtest.plain\0{}", sessionView: host, accepted: true)
    // UIKit keeps the same window when a drawing moves between two attached parents.
    let window = UIWindow(frame: host.bounds)
    let folded = UIView()
    window.addSubview(routeRoot)
    window.addSubview(folded)
    window.isHidden = false
    host.views[102] = cPlain
    var strokes = 0
    let ticket = cPlain.instance!.events.frames { _ in strokes += 1 }
    func move(to parent: UIView, _ id: Int64) {
      let changes = nativeDisplayChanges(host, snap, Revision(), [])
      snap.parentOfSketch = id
      parent.addSubview(cPlain)
      refreshNativeFrames(host, false, changes, [102])
      AppModuleHost.attached(to: host)?.forEachModule { $0.context.tick() }
    }
    move(to: routeRoot, 10)
    check(strokes == 1, "the drawing did not start")
    move(to: folded, 30)
    check(strokes == 1, "a widget moved under display none kept drawing")
    move(to: routeRoot, 10)
    check(strokes == 2, "a widget moved out of display none stayed paused")
    func overlay(_ covered: Set<UInt32>) {
      snap.covered = covered
      nativeViewsShown(host)
      AppModuleHost.attached(to: host)?.forEachModule { $0.context.tick() }
    }
    overlay([10])
    check(strokes == 2, "a pane under an opaque overlay kept drawing")
    overlay([])
    check(strokes == 3, "the uncovered pane stayed paused")
    ticket.stop()
    host.views[102] = nil
    window.isHidden = true
    routeRoot.removeFromSuperview()

    let cm = SceneNativeViewContainer()
    modalRoot.addSubview(cm)
    try! cm.configure(nodeId: 103, payload: "listtest.list\0{}", sessionView: host, accepted: true)

    host.applyNavigationChrome(changed: true, coverage: [])
    let s1 = c1.instance?.view as? UIScrollView
    let sm = cm.instance?.view as? UIScrollView
    check(
      s1 != nil && routeVC.contentScrollView(for: .top) === s1,
      "primary chrome missed lone native root scroll")
    check(
      sm != nil && modalVC.contentScrollView(for: .top) === sm,
      "modal chrome missed lone native root scroll")

    // A flattened text field can be a sibling even when authored in a layout slot.
    let editor = UITextView()
    routeRoot.addSubview(editor)
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last ?? nil === s1, "text editing displaced the page scroller")

    // 3. Explicit chrome.scroll wins over nativeRootScrollView.
    let explicit = BarScroll()
    explicit.contentSize = CGSize(width: 800, height: 1200)
    explicit.contentOffset = CGPoint(x: 24, y: -explicit.adjustedContentInset.top)
    routeVC.onSelection = { $0.band = 91 }
    host.views[50] = explicit
    snap.chromes[10]?.scroll = 50
    host.applyNavigationChrome(changed: true, coverage: [])
    check(
      routeVC.contentScrollView(for: .top) === explicit,
      "explicit navigationScroll must override nativeRootScrollView")

    check(
      explicit.contentOffset == CGPoint(x: 24, y: -91),
      "nomination lost the top edge when the adjusted inset grew")
    explicit.contentOffset.y = 76
    routeVC.onSelection = { $0.band = 55 }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == 76, "nomination moved an interior reader")
    explicit.contentOffset.y = -55
    routeVC.onSelection = {
      $0.band = 88
      $0.contentOffset.y = 12
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == 12, "nomination overwrote a controller scroll")
    explicit.contentOffset.y = -88
    explicit.fingerDown = true
    routeVC.onSelection = { $0.band = 42 }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == -88, "nomination interrupted tracking")
    explicit.fingerDown = false
    explicit.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
    explicit.contentSize.height = 776
    explicit.contentOffset = CGPoint(x: 24, y: -42)
    routeVC.onSelection = {
      $0.band = 150
      $0.contentOffset.y = -120
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == -120, "nomination overwrote a controller scroll")
    explicit.band = 42
    explicit.contentOffset.y = -42
    routeVC.onSelection = {
      $0.band = 150
      $0.contentOffset.y = -98
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(
      explicit.contentOffset == CGPoint(x: 24, y: -150),
      "nomination pinned a previously fitting document to its end")
    for shift in [CGFloat(37), 35] {
      explicit.band = 42
      explicit.contentOffset.y = -42
      nav.navigationBar.bounds.size.height = 91
      routeVC.onSelection = {
        $0.band = 150
        nav.navigationBar.bounds.size.height = 54
        $0.contentOffset.y = -98 + shift
      }
      host.applyNavigationChrome(changed: true, coverage: [])
      check(
        explicit.contentOffset == CGPoint(x: 24, y: shift == 37 ? -150 : -98 + shift),
        "nomination lost the top or overwrote a distinct offset during title collapse")
    }
    routeVC.onSelection = nil

    let page = cPlain.instance as! PlainBoxInstance
    let nested = UIScrollView(frame: CGRect(x: 0, y: 0, width: 390, height: 600))
    nested.contentSize = CGSize(width: 390, height: 400)
    page.box.addSubview(nested)
    page.nominated = nested
    c1.removeFromSuperview()
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! === explicit, "page displaced explicit navigationScroll")
    snap.chromes[10]?.scroll = 0
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! == nil, "selected a fitting document")
    nested.contentSize.height = 601
    snap.chromes[10]?.scroll = 50
    await afterLayout()
    check(routeVC.topSetCalls.last! === explicit, "late content missed the new navigationScroll")
    snap.chromes[10]?.scroll = 0
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! === nested, "missed the widget’s nominated scroller")
    nested.contentSize.height = 400
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! == nil, "kept a fitting document")
    nested.bounds.size.height = 390
    await afterLayout()
    check(routeVC.topSetCalls.last! === nested, "missed a shorter viewport")

    // Replace the route's backing view while the same document is loading.
    let backing = UIView(frame: routeRoot.bounds)
    routeRoot.addSubview(backing)
    backing.addSubview(cPlain)
    host.views[10] = backing
    nested.bounds.size.height = 600
    host.applyNavigationChrome(changed: true, coverage: [])
    routeRoot.addSubview(cPlain)
    host.views[10] = nil
    backing.removeFromSuperview()
    host.applyNavigationChrome(changed: true, coverage: [])
    nested.contentSize.height = 601
    await afterLayout()
    check(routeVC.topSetCalls.last! === nested, "missed late content after reparenting")

    nested.contentSize.height = 400
    nested.contentInset.bottom = 600
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! == nil, "selected a page with no visible height")
    nested.contentInset.bottom = 0
    host.applyNavigationChrome(changed: true, coverage: [])
    await afterLayout()
    nested.contentInset.bottom = 201
    await afterLayout()
    check(routeVC.topSetCalls.last! === nested, "missed the content inset change")

    nested.contentInset.bottom = 0
    host.applyNavigationChrome(changed: true, coverage: [])
    let replacement = BarScroll(frame: nested.frame)
    replacement.contentSize = nested.contentSize
    page.box.addSubview(replacement)
    page.nominated = replacement
    host.applyNavigationChrome(changed: true, coverage: [])
    let calls = routeVC.topSetCalls.count
    nested.contentSize.height = 601
    await afterLayout()
    check(routeVC.topSetCalls.count == calls, "replaced scroller refreshed the bar")
    replacement.safeAreaInsets.top = 201
    await afterLayout()
    check(routeVC.topSetCalls.last! === replacement, "missed the safe area change")
    page.nominated = nested
    host.views[10] = cPlain
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! === nested, "direct widget lost its nominated scroller")
    host.views[10] = nil
    routeRoot.addSubview(c1)
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! == nil, "chose between a nomination and another list")
    page.nominated = s1
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last! === s1, "accepted a list outside the widget")
    page.nominated = nil

    // 4. Two native scroll containers -> ambiguous, returns nil.
    let c2 = SceneNativeViewContainer()
    routeRoot.addSubview(c2)
    try! c2.configure(nodeId: 104, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    host.applyNavigationChrome(changed: true, coverage: [])
    check(
      routeVC.contentScrollView(for: .top) == nil,
      "ambiguous native scroll siblings must return nil")

    // 4b. Ordinary UIScrollView sibling delta transitions (nested -> direct -> nested,
    //     direct -> removed) for both primary and modal routes, gated by affectsNativeRootScroll
    //     so omitting ordinary UIScrollView from chrome invalidation fails loudly.
    c2.removeFromSuperview()
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last ?? nil === s1, "removing second native list must restore s1")

    let wrapper = UIView()
    let ordinaryScroll = UIScrollView()
    wrapper.addSubview(ordinaryScroll)
    routeRoot.addSubview(wrapper)
    host.applyNavigationChrome(changed: affectsNativeRootScroll(host, wrapper), coverage: [])
    check(
      routeVC.topSetCalls.last ?? nil === s1,
      "nested ordinary scroll inside wrapper must preserve lone native scroll s1")

    // Move ordinary scroll directly beside native list on primary route.
    let beforePrimary = ordinaryScroll.superview
    routeRoot.addSubview(ordinaryScroll)
    let primaryReparentChanged =
      affectsNativeRootScroll(host, ordinaryScroll) && ordinaryScroll.superview !== beforePrimary
    routeVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: primaryReparentChanged, coverage: [])
    check(
      routeVC.topSetCalls.count == 1 && routeVC.topSetCalls.last! == nil,
      "reparenting ordinary scroll beside native list must explicitly clear primary top scroll")

    // Move ordinary scroll back into wrapper on primary route.
    let beforeNested = ordinaryScroll.superview
    wrapper.addSubview(ordinaryScroll)
    let nestedReparentChanged =
      affectsNativeRootScroll(host, ordinaryScroll) && ordinaryScroll.superview !== beforeNested
    routeVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: nestedReparentChanged, coverage: [])
    check(
      routeVC.topSetCalls.count == 1 && routeVC.topSetCalls.last! === s1,
      "reparenting ordinary scroll back into wrapper must restore primary s1")

    // Direct sibling on modal route, then removal.
    let modalScroll = UIScrollView()
    let beforeModal = modalScroll.superview
    modalRoot.addSubview(modalScroll)
    let modalAddChanged =
      affectsNativeRootScroll(host, modalScroll) && modalScroll.superview !== beforeModal
    modalVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: modalAddChanged, coverage: [])
    check(
      modalVC.topSetCalls.count == 1 && modalVC.topSetCalls.last! == nil,
      "direct ordinary scroll beside modal native list must explicitly clear modal top scroll")
    let modalRemoveChanged = affectsNativeRootScroll(host, modalScroll)
    modalScroll.removeFromSuperview()
    modalVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: modalRemoveChanged, coverage: [])
    check(
      modalVC.topSetCalls.count == 1 && modalVC.topSetCalls.last! === sm,
      "removing direct ordinary scroll sibling must restore modal native scroll sm")
    wrapper.removeFromSuperview()

    // 5. Direct SceneNativeViewContainer route root (views[10] is the container itself).
    let direct = SceneNativeViewContainer()
    try! direct.configure(
      nodeId: 105, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    host.views[10] = direct
    host.applyNavigationChrome(changed: true, coverage: [])
    let sDirect = direct.instance?.view as? UIScrollView
    check(
      sDirect != nil && routeVC.contentScrollView(for: .top) === sDirect,
      "direct native scroll route root must be nominated")

    // The page can request its scroller before the mount knows its controller.
    try! direct.configure(nodeId: 105, payload: "listtest.panel", sessionView: host, accepted: true)
    let panel = (direct.instance as! PanelInstance).panel
    host.applyNavigationChrome(changed: true, coverage: [])
    check(!panel.isViewLoaded, "chrome loaded a child view before containment")
    window.addSubview(routeRoot)
    window.isHidden = false
    direct.frame = routeRoot.bounds
    routeRoot.addSubview(direct)
    direct.layoutIfNeeded()
    await afterLayout()
    check(
      panel.parent === routeVC && panel.isViewLoaded
        && routeVC.contentScrollView(for: .top) === panel.viewIfLoaded,
      "chrome missed the controller's scroll view after containment")

    window.isHidden = true
    host.disposeAllNativeViews()
    // Exercise the real native factory and the destination item at UIKit's capture point.
    do {
      let page = UIViewController()
      let stack = PushProbe(rootViewController: UIViewController())
      let entry = ExactSceneEntry(visit: 6, node: 60, outlet: 6)
      snap.chromes[60] = ExactSceneChrome(node: 60)
      snap.childrenByNode[60] = [61, 62, 63, 64, 66, 30]
      snap.childrenByNode[64] = [65]
      for id: UInt32 in [61, 62, 63, 65, 66, 30] {
        snap.nodes[id] = ExactSceneNode(kind: SceneKind.nativeview.rawValue, node: id)
      }
      snap.nodes[63]?.frame = CGRect(x: 0, y: 0, width: 44, height: 44)
      snap.nodes[64] = ExactSceneNode(node: 64)
      host.entryByNode[60] = entry
      snap.entries = [entry]
      host.controllers[6] = page
      host.navigation[6] = stack
      host.pushWithChrome(page, entry, on: stack)
      let box = host.views[61] as? SceneNativeViewContainer
      let menu = box?.instance as? MenuInstance
      check(menu != nil, "native menu missed the push")
      check(
        stack.supplementsBack && stack.leadingAtPush.first === menu?.item,
        "leading menu displaced system Back on push")
      check(
        box?.superview == nil && host.views[62] == nil && host.views[63] == nil
          && host.views[65] == nil, "unrelated native views mounted during push")
      check(host.views[66] == nil, "unregistered menu mounted before push")
      check(host.views[30] == nil, "hidden menu mounted before push")
      host.update(61)
      let other = UIViewController()
      host.notifyNavigationObservers(other)
      check(other.navigationItem.leftBarButtonItem == nil, "menu crossed into another page")
      page.navigationItem.leftBarButtonItems = nil
      host.notifyNavigationObservers(page)
      check(
        page.navigationItem.leftBarButtonItem === menu?.item && menu != nil,
        "mounted menu missed the next projection")
      page.navigationItem.leftBarButtonItems = nil
      snap.chromes[60]?.header = 64
      host.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [60])
      check(page.navigationItem.leftBarButtonItem === menu?.item, "bar write dropped mounted menu")
      check(menu != nil && box?.instance === menu, "ordinary update replaced the menu")
    }

    checkBarSpace(check)
    if failures.isEmpty {
      print("NATIVE_ROOT_SCROLL_PASSED")
      exit(0)
    }
    for f in failures { fputs("FAIL: \(f)\n", stderr) }
    exit(2)
  }
}
