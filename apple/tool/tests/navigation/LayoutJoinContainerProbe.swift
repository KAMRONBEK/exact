import Foundation
import QuartzCore
import UIKit

enum SceneTable: UInt32 {
  case node, chrome, chromeitem, covered, paint, label, controllermargins
}
enum SceneKind: UInt32 { case button, field, box, image, text }
enum SceneFlag {
  static let disabled: UInt32 = 1 << 1
  static let editable: UInt32 = 1 << 2
}
enum SceneRole: UInt32 { case none, group }
enum ScenePresentation: UInt32 { case stack, sheet, fullscreen, form, popover, inspector }

struct ExactSceneHeader {
  var revision: UInt64 = 1
  var whole: UInt32 = 0
}
struct ExactSceneEntry {
  var visit: UInt64
  var node: UInt32
  var outlet: UInt32
  var presentation: UInt32 = 0
  var route: UInt32 = 0
  var modal_group: UInt32 = 0
  var presented_stack: UInt32 = 0
  var back_guarded: UInt32 = 0
  var column: UInt32 = 0
  var order: UInt32 = 0
  var stackOrder: UInt32 { order }
  var backGuarded: Bool { back_guarded != 0 }
}
struct ExactSceneNode {
  var kind: UInt32 = SceneKind.box.rawValue
  var node: UInt32
  var generation: UInt32 = 1
  var flags: UInt32 = 0
}
struct ExactContentOwnerId {
  var node: UInt32
  var generation: UInt32
}
struct ExactSceneChrome {
  var node: UInt32 = 0
  var bar: UInt32 = 1
  var mode: UInt32 = 0
  var large: UInt32 = 0
  var scroll: UInt32 = 0
  var header: UInt32 = 11
  var back: UInt32 = 0
  var title_weight: UInt32 = 0
  var subtitle: UInt32 = 0
}
struct ExactSceneChromeItem {
  var node: UInt32 = 12
  var route: UInt32 = 10
  var header: UInt32 = 11
  var ordinal: UInt32 = 0
  var flags: UInt32 = 4
  var results: UInt32 = 20
}
struct ExactSceneRemoval {
  var table: UInt32
  var key: UInt64
}

func exact_session_set_modal_bounds(
  _: UnsafeMutableRawPointer?, _: UInt32, _: Float, _: Float
) -> Int32 { 0 }
func exact_session_dismiss_modal(_: UnsafeMutableRawPointer?, _: UInt64, _: UInt32) -> Bool { true }
func exact_session_back(_: UnsafeMutableRawPointer?) -> Bool { true }
func exact_session_set_search_selection(
  _: UnsafeMutableRawPointer, _: UInt64, _: ExactContentOwnerId, _: Bool
) -> Int32 { 0 }
func exact_session_update_owner(
  _: UnsafeMutableRawPointer, _: ExactContentOwnerId, _: UnsafeRawPointer?
) -> Int32 { 0 }
func exact_session_attach_inspector(
  _: UnsafeMutableRawPointer, _: UInt64, _: ExactContentOwnerId, _: Bool
) -> Int32 { 0 }
func exact_snapshot_entries(
  _: UnsafeMutableRawPointer?, _ count: UnsafeMutablePointer<Int>
) -> UnsafePointer<ExactSceneEntry>? {
  count.pointee = 0
  return nil
}
func stringBytes(_: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String { "" }
func exact_snapshot_side_text(
  _: UnsafeMutableRawPointer?, _: UInt32, _: UInt64, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  len.pointee = 0
  return nil
}
@MainActor func watchOwnerEdge(_: UIView, changed: @escaping @MainActor () -> Void) {}
@MainActor func sceneContentDidLayoutHook(_: SessionView, _: UIView) {}
@MainActor func scheduleModalBoundsSyncHook(_: SessionView) {}
@MainActor func barMenu(_: SessionView, _: UInt32, _: UIBarButtonItem) -> UIMenu? { nil }
@MainActor func refreshChromeBadges(_: SessionView, _: Set<UInt32>?, _: Set<UInt32>?) {}
@MainActor func projectChromeBadge(_: SessionView, _: UInt32, _: UIBarButtonItem) {}
@MainActor func allowZeroScrollSeed() -> Bool { false }
@MainActor func gestureScrollAxes(_: UIScrollView) -> UInt32 { 0 }
@MainActor func usesOwnerViewport(_ host: SessionView) -> Bool { host.ownerViewport }
@MainActor func engineSplitColumnFrames(
  _ host: SessionView, activeCols: [UInt32], height: CGFloat
) -> [CGRect] { host.splitFrames }

enum FoldHost {
  @MainActor static func columnFrames(
    session: UnsafeMutableRawPointer?, activeCols _: [UInt32], height _: CGFloat
  ) -> [CGRect] {
    guard let session else { return [] }
    return Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue().searchFrames
  }
}

struct HistoryPops {
  subscript(_: ObjectIdentifier) -> HistoryPop? {
    get { nil }
    set {}
  }
  func removeAll() {}
  func removeValue(forKey _: ObjectIdentifier) -> HistoryPop? { nil }
}
struct HistoryPop {
  init?(
    _: SessionView, _: (UInt32, [ExactSceneEntry]), _: UIViewController,
    _: UIViewControllerTransitionCoordinator?, _: Bool
  ) { return nil }
  func finish(_: SessionView, _: UInt32, _: [ExactSceneEntry], _: UIViewController) {}
  static func isAncestor(_: SessionView, _: [ExactSceneEntry], _: UIViewController) -> Bool {
    false
  }
}

final class SceneContent: UIView { weak var host: SessionView? }

final class Snapshot {
  var raw: UnsafeMutableRawPointer? { nil }
  var header = ExactSceneHeader()
  var all: [UInt32] = []
  var entries: [ExactSceneEntry] = []
  var nodes: [UInt32: ExactSceneNode] = [:]
  var kids: [UInt32: [UInt32]] = [:]
  var chrome: [UInt32: ExactSceneChrome] = [:]
  var chromeItem: [UInt32: ExactSceneChromeItem] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  func subtree(_ roots: [UInt32]) -> [UInt32] { roots.flatMap { [$0] + children($0) } }
  func name(_ id: UInt32) -> String { "" }
  func text(_ id: UInt32) -> String { "" }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
  func role(_ id: UInt32) -> SceneRole { .none }
  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .chrome: return chrome[id] as? T
    case .chromeitem: return chromeItem[id] as? T
    default: return nil
    }
  }
}

final class SessionView: UIView {
  var owner = UIViewController()
  var ownerViewport = false
  var viewport = CGSize.zero
  var placedViewport = CGSize.zero
  var viewportCover = true
  var publishingLayout = false
  var joinsLayout = false
  var installing = false
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  var searchFrames: [CGRect] = []
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var navigation: [UInt32: UINavigationController] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  let modals = ModalChain()
  let splits = SplitHost()
  var splitFrames: [CGRect] = []
  var placed: [UInt32: (UIView, CGRect)] = [:]
  var routeDetents: [UInt32: [UISheetPresentationController.Detent]] = [:]
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var departingLayers: Set<CALayer> = []
  var pendingPops: [UInt32: UIViewController] = [:]
  var pendingModalPops: Set<UInt32> = []
  var pendingBarHidden: [UInt32: Bool] = [:]
  var pendingModalBarHidden: [UInt32: Bool] = [:]
  var interactiveReconcileOutlets: [UInt32: ObjectIdentifier] = [:]
  var interactiveReconcileModals: [UInt32: ObjectIdentifier] = [:]
  var postedPops: [ObjectIdentifier: ObjectIdentifier] = [:]
  var historyPops = HistoryPops()
  var interactiveDivergedNavs: [ObjectIdentifier: ObjectIdentifier] = [:]
  var interactiveChromeCoords: [ObjectIdentifier: ObjectIdentifier] = [:]
  var splitWidthMap: [UInt32: (width: CGFloat, min: CGFloat, max: CGFloat)] = [:]

  func hostViewController() -> UIViewController? { owner }
  func routeSplitWidths() -> [UInt32: (width: CGFloat, min: CGFloat, max: CGFloat)] {
    splitWidthMap
  }
  func take() {}
  func runPosted() {}
  func publishLayout() {}
  func publishPendingViewport() {}
  func ownerKeyboardDepth(_: UIView) -> CGFloat { 0 }
  func reportContentOwner(
    _: UIView, rect _: CGRect, insets _: UIEdgeInsets? = nil, node _: UInt32, generation _: UInt32,
    session _: UnsafeMutableRawPointer, withParent _: Bool = false,
    publish _: @MainActor (SessionView) -> Void = { $0.take() }
  ) {}
  func sessionError() -> String { "err" }
  func refuse(_ msg: String) {}
  func worked(_ name: String, _ id: UInt32) {}
  func placement(_ id: UInt32) -> (UIView, CGRect)? { placed[id] }
  func mountOrder(_ ids: [UInt32]) -> [UInt32] { ids }
  func accessibleContent(_ root: UInt32?) -> [Any] { [] }
  func declaredRouteDetents(_ route: UInt32, visit: UInt64) -> [UISheetPresentationController
    .Detent]?
  { nil }
  func publishWindowActivity() {}
  func drainWindowIntents() {}
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {}
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? { nil }
  func testIdentifier(_ id: UInt32) -> String? { nil }
  func projectBackTestIdentifier(_ id: UInt32, native: Bool) {}
  func refreshChromeTitles(_: Set<UInt32>?, restored _: UINavigationController?) {}
  func syncSplitColumns(
    _ outlet: UInt32, _ entries: [ExactSceneEntry], animatePush: Bool,
    _ build: (ExactSceneEntry) -> UIViewController,
    _ makeNav: (UInt32) -> UINavigationController
  ) -> Bool {
    splits.syncColumns(
      self, outlet: outlet, entries: entries, animatePush: animatePush,
      buildController: build, makeNavController: makeNav)
  }
  func splitColumnCount(_ outlet: UInt32) -> Int { splits.columnCount(outlet: outlet) }
  func layoutSplitColumns(_ outlet: UInt32) { splits.layoutColumns(self, outlet: outlet) }
  func splitColumnNavs() -> [UINavigationController] { splits.allSecondaryNavs() }
  func splitColumnOwner(_ nav: UINavigationController) -> (outlet: UInt32, column: UInt32)? {
    splits.owner(of: nav)
  }
  func splitColumnNav(_ outlet: UInt32, _ column: UInt32) -> UINavigationController? {
    splits.nav(outlet: outlet, column: column)
  }
  func teardownSplitColumns(_ outlet: UInt32) { splits.teardownSecondaryColumns(outlet: outlet) }
  func mount(_ id: UInt32, ordering: Bool = true) {}
}

@main
@MainActor
struct LayoutJoinContainerProbeMain {
  static func main() {
    func fail(_ msg: String) -> Never {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ msg: String) { if !ok { fail(msg) } }

    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 951, height: 669))
    let host = SessionView(frame: window.bounds)
    host.owner.view = UIView(frame: window.bounds)
    host.owner.view.addSubview(host)
    window.rootViewController = host.owner
    window.makeKeyAndVisible()

    func inAppliedAnimation(_ body: () -> Void) {
      withoutActuallyEscaping(body) { work in
        UIView.animate(withDuration: 0.35) {
          let prev = UIView.areAnimationsEnabled
          UIView.setAnimationsEnabled(false)
          defer { UIView.setAnimationsEnabled(prev) }
          host.joinsLayout = true
          defer { host.joinsLayout = false }
          work()
        }
      }
    }
    func assertSnapped(_ layer: CALayer, width: CGFloat, _ msg: String) {
      let clock = FoldClock(window.layer)
      defer {
        clock.resume()
        layer.removeAllAnimations()
      }
      for _ in 0..<8 {
        clock.step()
        if let p = layer.presentation() {
          check(abs(p.bounds.width - width) < 0.5, msg)
        }
      }
    }
    func assertGlides(_ layer: CALayer, above low: CGFloat, below high: CGFloat, _ msg: String) {
      let clock = FoldClock(window.layer)
      defer {
        clock.resume()
        layer.removeAllAnimations()
      }
      check(clock.intermediate(layer, above: low, below: high) != nil, msg)
    }

    // 1. Navigation outlet join and held-revision placedViewport in Navigation.layoutEntries().
    let nav = UINavigationController(rootViewController: UIViewController())
    host.navigation[100] = nav
    host.placed[100] = (host, CGRect(x: 0, y: 0, width: 320, height: 600))
    inAppliedAnimation { host.layoutEntries() }
    assertSnapped(nav.view.layer, width: 320, "newly inserted outlet animated")
    host.placed[100] = (host, CGRect(x: 0, y: 0, width: 480, height: 600))
    inAppliedAnimation { host.layoutEntries() }
    assertGlides(nav.view.layer, above: 322, below: 478, "retained outlet snapped to final width")

    // A held revision keeps the mounted full-window outlet unclipped until take() advances placedViewport.
    let portrait = CGRect(x: 0, y: 0, width: 390, height: 844)
    let landscape = CGRect(x: 0, y: 0, width: 844, height: 390)
    host.frame = landscape
    host.viewport = landscape.size
    host.placedViewport = portrait.size
    host.placed[100] = (host, portrait)
    host.ownerViewport = true
    host.layoutEntries()
    host.layoutEntries()
    check(nav.view.frame == landscape, "a held revision combined two window sizes")
    host.placedViewport = landscape.size
    settleWindowPlacement(host, from: portrait.size)
    check(
      nav.view.frame == portrait.intersection(landscape),
      "fixed outlet kept the new window size")
    host.ownerViewport = false
    host.frame = window.bounds
    host.navigation.removeAll()
    nav.view.removeFromSuperview()

    // 2. Non-adjacent split columns join in SplitHost.place().
    let primary = UINavigationController(rootViewController: UIViewController())
    host.owner.addChild(primary)
    host.addSubview(primary.view)
    primary.didMove(toParent: host.owner)
    host.navigation[200] = primary
    let col0 = ExactSceneEntry(visit: 1, node: 201, outlet: 200, column: 0)
    let col1 = ExactSceneEntry(visit: 2, node: 202, outlet: 200, column: 1)
    host.splitFrames = [
      CGRect(x: 0, y: 0, width: 280, height: 669),
      CGRect(x: 320, y: 0, width: 300, height: 669),
    ]
    _ = host.syncSplitColumns(
      200, [col0, col1], animatePush: false, { _ in UIViewController() },
      { _ in UINavigationController() })
    guard let secondary = host.splitColumnNav(200, 1) else { fail("missing secondary column") }
    let secContainer = columnContainer(secondary).view!
    check(secContainer.frame.width == 300, "initial split column width")
    host.splitFrames = [
      CGRect(x: 0, y: 0, width: 280, height: 669),
      CGRect(x: 320, y: 0, width: 420, height: 669),
    ]
    inAppliedAnimation { host.layoutSplitColumns(200) }
    assertGlides(
      secContainer.layer, above: 302, below: 418, "retained split column snapped to final width")
    host.teardownSplitColumns(200)

    // 3. Adjacent DetailSplit inspector container join in Inspector DetailSplit.place() (iOS 26.0+).
    if #available(iOS 26.0, *) {
      host.owner.traitOverrides.horizontalSizeClass = .regular
      window.layoutIfNeeded()
      host.splitFrames = [
        CGRect(x: 0, y: 0, width: 280, height: 669),
        CGRect(x: 280, y: 0, width: 480, height: 669),
      ]
      _ = host.syncSplitColumns(
        200, [col0, col1], animatePush: false, { _ in UIViewController() },
        { _ in UINavigationController() })
      guard let sec = host.splitColumnNav(200, 1),
        let splitView = sec.splitViewController?.view
      else { fail("missing shared DetailSplit") }
      check(splitView.frame.width == 760, "initial DetailSplit width \(splitView.frame.width)")
      host.splitFrames = [
        CGRect(x: 0, y: 0, width: 320, height: 669),
        CGRect(x: 320, y: 0, width: 580, height: 669),
      ]
      inAppliedAnimation { host.layoutSplitColumns(200) }
      assertGlides(
        splitView.layer, above: 762, below: 898, "retained inspector split snapped to final width")
      host.teardownSplitColumns(200)
    }

    // 4. Search result pane join in SearchResults ResultPane.layout().
    final class ActiveSearch: UISearchController {
      override var isActive: Bool {
        get { true }
        set {}
      }
    }
    let snap = host.snapshot!
    let searchSource = UIViewController()
    let searchController = ActiveSearch(searchResultsController: nil)
    searchSource.navigationItem.searchController = searchController
    let searchNav = UINavigationController(rootViewController: searchSource)
    host.owner.addChild(searchNav)
    host.addSubview(searchNav.view)
    searchNav.didMove(toParent: host.owner)
    host.navigation[300] = searchNav
    let sourceEntry = ExactSceneEntry(visit: 10, node: 10, outlet: 300, column: 0)
    host.controllers[10] = searchSource
    snap.entries = [sourceEntry]
    snap.nodes[12] = ExactSceneNode(node: 12, generation: 1)
    snap.nodes[20] = ExactSceneNode(node: 20, generation: 1)
    snap.kids[11] = [12]
    snap.chrome[10] = ExactSceneChrome(node: 10, header: 11)
    snap.chromeItem[12] = ExactSceneChromeItem(
      node: 12, route: 10, header: 11, flags: 4, results: 20)
    host.searchFrames = [
      CGRect(x: 0, y: 0, width: 320, height: 669),
      CGRect(x: 320, y: 0, width: 480, height: 669),
    ]
    var geometry = [UInt32]()
    inAppliedAnimation { bindSearchPanes(host, snap, &geometry) }
    guard let paneView = resultParent(host, 20), paneView.superview === host else {
      fail("missing mounted search result pane")
    }
    check(paneView.frame.width == 480, "initial search result pane width \(paneView.frame.width)")
    assertSnapped(paneView.layer, width: 480, "initial search result pane animated")
    host.searchFrames = [
      CGRect(x: 0, y: 0, width: 320, height: 669),
      CGRect(x: 320, y: 0, width: 360, height: 669),
    ]
    inAppliedAnimation { layoutSearchPanes(host) }
    assertGlides(
      paneView.layer, above: 362, below: 478, "retained search result pane snapped to final width")

    print("LAYOUT_JOIN_CONTAINER_PASSED")
    exit(0)
  }
}
