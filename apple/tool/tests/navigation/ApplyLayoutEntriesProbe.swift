import Foundation
import UIKit

enum SceneTier: UInt32 {
  case nothing = 0
  case layer = 1
  case view = 2
}
enum SceneTable: UInt32 {
  case node = 0
  case chrome = 1
  case chromeitem = 2
  case covered = 3
  case paint = 4
  case text = 5
  case entry = 6
  case label = 7
  case
    authored = 8
}
enum SceneKind: UInt32 {
  case box = 0
  case text = 1
  case button = 2
  case field = 3
  case image = 4
  case progress = 5
  case `switch` = 6
  case
    nativeview = 7
  case video = 8
  case canvas = 9
  case file = 10
  case date = 11
  case time = 12
  case select = 13
}
enum SceneRole: UInt32 {
  case none = 0
  case text = 1
  case list = 3
  case listitem = 4
  case group = 8
  func traits(for _: UInt32?) -> UIAccessibilityTraits { [] }
}
enum ScenePresentation: UInt32 { case push = 0 }
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let disabled: UInt32 = 1 << 1
  static let editable: UInt32 = 1 << 2
  static let scrolls: UInt32 = 1 << 3
  static let fieldMultiline: UInt32 = 1 << 4
  static let authoredInert: UInt32 = 1 << 5
  static let stickyTopHeader: UInt32 = 1 << 30
}

struct ExactSceneHeader {
  var revision: UInt64 = 1
  var whole: UInt32 = 1
  var roots: UInt32 = 1
  var tables: UInt64 = 0
}
struct ExactSceneNode {
  var node: UInt32
  var generation: UInt32 = 1
  var tier: SceneTier = .view
  var kind: UInt32 = SceneKind.box.rawValue
  var flags: UInt32 = 0
  var children_offset: UInt32 = 0
  var children_count: UInt32 = 0
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
  var frame: CGRect {
    CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
  }
}
struct ExactSceneEntry {
  var visit: UInt64
  var node: UInt32
  var outlet: UInt32
  var route: UInt32 = 0
  var presentation: UInt32 = 0
  var column: UInt32 = 0
  var modal_group: UInt32 = 0
}
struct ExactSceneRemoval {
  var table: UInt32
  var key: UInt64
}
struct ExactScenePaint {
  var node: UInt32 = 0
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
}
struct ExactSceneText { var node: UInt32 }
struct ExactSceneChrome { var node: UInt32 }
struct ExactSceneChromeItem { var node: UInt32 }
struct ExactSceneAuthored { var node: UInt32 }
struct ExactSceneCovered { var node: UInt32 }

typealias Revision = SceneRevision
final class SceneRevision {
  var header = ExactSceneHeader()
  var nodes: [ExactSceneNode] = []
  var children: [UInt32] = []
  var entries: [ExactSceneEntry] = []
  var roles: [ExactSceneAuthored] = []
  var presented: [UInt32] = []
  var removals: [ExactSceneRemoval] = []
  var chrome: [ExactSceneChrome] = []
  var chrome_items: [ExactSceneChromeItem] = []
  var covered: [ExactSceneCovered] = []
  var texts: [ExactSceneText] = []
  var paints: [ExactScenePaint] = []
  var nodeChildren: [UInt32: [UInt32]] = [:]
  func children(of n: ExactSceneNode) -> [UInt32] { nodeChildren[n.node] ?? [] }
}

func exact_snapshot_text(
  _: UnsafeMutableRawPointer?, _: UInt32, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  len.pointee = 0
  return nil
}
func exact_snapshot_row(
  _: UnsafeMutableRawPointer?, _: UInt32, _: UInt64
) -> UnsafeRawPointer? { nil }

final class Snapshot {
  var raw: UnsafeMutableRawPointer? { nil }
  var header = ExactSceneHeader()
  var all: [UInt32] = []
  var order: [UInt32] { all }
  var nodes: [UInt32: ExactSceneNode] = [:]
  var kids: [UInt32: [UInt32]] = [:]
  var parents: [UInt32: Int64] = [:]
  var entries: [ExactSceneEntry] = []
  var hasModal = false
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func node(_ id: Int64) -> ExactSceneNode? { id >= 0 ? nodes[UInt32(id)] : nil }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  func parent(_ id: UInt32) -> Int64 { parents[id] ?? -1 }
  func parent(_ id: Int64) -> Int64 { id >= 0 ? (parents[UInt32(id)] ?? -1) : -1 }
  func text(_ id: UInt32) -> String { "" }
  func name(_ id: UInt32) -> String { "" }
  func role(_ id: UInt32) -> SceneRole { .none }
  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
  func pixelRect(_ box: CGRect, in parent: Int64) -> CGRect { box }
  func subtree(_ roots: [UInt32]) -> [UInt32] {
    var out: [UInt32] = []
    var stack = Array(roots.reversed())
    while let id = stack.popLast() {
      out.append(id)
      stack.append(contentsOf: children(id).reversed())
    }
    return out
  }
  func inert(_ id: UInt32) -> Bool { false }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? { nil }
  func apply(_ rev: SceneRevision) throws {
    header = rev.header
    if rev.header.whole != 0 {
      entries.removeAll()
      nodes.removeAll()
      kids.removeAll()
      parents.removeAll()
    }
    for e in rev.entries {
      entries.removeAll { $0.visit == e.visit }
      entries.append(e)
    }
    for n in rev.nodes {
      nodes[n.node] = n
      let ch = rev.children(of: n)
      kids[n.node] = ch
      for c in ch { parents[c] = Int64(n.node) }
    }
    for r in rev.children.prefix(Int(rev.header.roots)) { parents[r] = -1 }
    all = Array(nodes.keys).sorted()
  }
  func updateGrid(_ rev: SceneRevision, _ scale: CGFloat, _ geometry: inout [UInt32]) {}
}

final class ModalState {
  func holdsEditor(_ body: UIView, under root: UIView) -> Bool { false }
  var navigation: [UInt32: UINavigationController] = [:]
}
final class PlatformBox: UIView {}
final class PlatformLabel: UILabel {}
final class PlatformControl: UIControl {}
final class PlatformScroll: UIScrollView {}
final class SceneProgressView: UIProgressView {}
final class SceneActivityIndicator: UIActivityIndicatorView {}
typealias RowRecyclePlan = [(old: UInt32, new: UInt32)]
typealias RecycledViews = [(new: UInt32, view: UIView?, layer: CALayer?)]

@MainActor func publishesLayout(_ host: SessionView) -> Bool { host.publishingLayout }
@MainActor func resultParent(_ host: SessionView, _ id: UInt32) -> UIView? { nil }
@MainActor func allowZeroScrollSeed() -> Bool { false }
@MainActor func nativeSearchField(_ view: UIView?) -> Bool { false }
@MainActor func applySearchGate(_ view: UIView, _ scene: Snapshot, _ node: ExactSceneNode) {}
@MainActor func prepareHeaderSearch(
  _ host: SessionView, _ scene: Snapshot, _ revision: SceneRevision, _ changed: Bool,
  _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32]
) {}
@MainActor func prepareRowRasterApply(
  _ host: SessionView, _ scene: Snapshot, _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>,
  _ geometry: inout [UInt32], _ replaced: inout [UInt32], _ reordered: inout [UInt32],
  _ movedChildren: inout [UInt32], _ removed: [UInt32]
) {}
@MainActor func vectorAccessibilitySeed(_ view: UIView) {}
@MainActor func applyScrollIndicators(_ view: UIView, _ node: ExactSceneNode) {}
@MainActor func applyTextAreaGate(
  _ host: SessionView, _ view: UIView, enabled: Bool, node: ExactSceneNode
) {}
@MainActor func applyTextSelection(
  _ host: SessionView, _ id: UInt32, _ view: UIView, _ enabled: Bool
) {}
@MainActor func refreshFitDetents(
  _ host: SessionView, _ frames: Set<UInt32>, _ touched: Set<UInt32>
) {}
@MainActor func addVectorTouched(_ touched: inout Set<UInt32>, _ rev: Revision, _ snap: Snapshot) {}
@MainActor func addGlyphTextTouched(_ touched: inout Set<UInt32>, _ rev: Revision) {}
@MainActor func bindSpringLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindDragLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func refreshButtonMenus(_ host: SessionView) {}
@MainActor func detachGestureBridge(_ id: UInt32) {}
@MainActor func settleFoldDisplay(_: SessionView) {}

struct ScrollPositionWrites {
  init(_ revision: Revision, _ snapshot: Snapshot, replacing ids: [UInt32]) {}
  func apply(to host: SessionView) {}
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var navigation: [UInt32: UINavigationController] = [:]
  var modals = ModalState()
  var mountedRoots: [UInt32] = []
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var navigationAncestors: [UInt32: Set<UInt32>] = [:]
  var accessCustom: Set<UInt32> = []
  var accessObjects: [UInt32: (UInt32, UIAccessibilityElement)] = [:]
  var containerAccess: Set<ObjectIdentifier> = []
  var openModal: UInt32?
  var failure: UIView?
  var bodyFont: UIFont?
  var orderIndex: [ObjectIdentifier: [ObjectIdentifier: Int]]?
  var orderKeeps: [ObjectIdentifier: Set<ObjectIdentifier>] = [:]
  var applyingRevision = false, joinsLayout = false, publishingLayout = false
  var layoutEntriesJoins: [Bool] = []
  var contentRect = CGRect(x: 0, y: 0, width: 390, height: 844)
  var objectIDs: [UInt32] { Array(views.keys) }
  func viewShapeFlags() -> UInt32 {
    SceneFlag.pressable | SceneFlag.scrolls | SceneFlag.fieldMultiline
  }
  func entryGroups() -> [UInt32: [ExactSceneEntry]] { [:] }
  func modalEntryGroups() -> [(group: UInt32, entries: [ExactSceneEntry])] { [] }
  func splitColumnNav(_ outlet: UInt32, _ column: UInt32) -> UINavigationController? { nil }
  func entryContent(_ entry: ExactSceneEntry) -> CGRect { contentRect }
  func finishPendingPops() {}
  func retireNavigationView(_ view: UIView) -> Bool { false }
  func presentedEntries(_ entries: [ExactSceneEntry]) -> [ExactSceneEntry] { entries }
  func presentEntries(animatePush: Bool) throws {}
  func layoutEntries() { layoutEntriesJoins.append(joinsLayout) }
  func retainDepartingLayers(
    _ removed: Set<UInt64>, replacing: [ExactSceneEntry], with: Snapshot, animated: Bool
  ) {}
  func worked(_ kind: String, _ id: UInt32) {}
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {}
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? { nil }
  func packedColour(_ light: UInt32, _ dark: UInt32) -> UIColor { .clear }
  func clearDepartingLayers() {}
  func prepareRowRecycle(_ scene: Snapshot, _ rev: SceneRevision, _ removed: [UInt32])
    -> RowRecyclePlan
  { [] }
  func detachRecycledViews(_ plan: RowRecyclePlan) -> RecycledViews { [] }
  func recycledPairedChildren(_ plan: RowRecyclePlan, _ snapshot: Snapshot) -> Set<UInt32> { [] }
  func adoptRecycledViews(_ recycled: RecycledViews) {}
  func poolRemovedView(_ id: UInt32, _ view: UIView) -> Bool {
    view.removeFromSuperview()
    return true
  }
  func takePooledView(_ type: UIView.Type) -> UIView? { nil }
  func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }
  func applyNativeAppearances(_ touched: Set<UInt32>, _ gates: Set<UInt32>) {}
  func updateShortcutMenu(_: Revision, _: Bool, _: [UInt32], _: Bool, _: [UInt32]) {}
  func applyViewlessHint(_: ExactSceneNode, _: Snapshot) {}
  func applyControlHint(_: UIView, _: ExactSceneNode, _: Snapshot) {}
  func updateDocumentTitle(contextChanged: Bool, revision: SceneRevision) {}
  func headingFont(_ id: UInt32) -> UIFont? { nil }
  func styledFont(_ id: UInt32, _ font: UIFont) -> UIFont { font }
  func mountOrder(_ ids: [UInt32]) -> [UInt32] { ids }
  func syncReorderScene() {}
  func baseAccessibility(_ root: UInt32?, forAutomation: Bool) -> [Any] { [] }
  func canvasViewType() -> UIView.Type? { nil }
  func tier2TextViewType(_ id: UInt32) -> UIView.Type? { nil }
  func updateHover(_ view: UIView, _ node: ExactSceneNode) {}
  func style(_ id: UInt32) {}
  func applyLabel(_ label: UILabel, _ id: UInt32) {}
  func controlFace(_ id: UInt32) {}
  func vectorFace(_ id: UInt32) {}
  func hrefFace(_ id: UInt32) {}
  func gestureFace(_ id: UInt32) {}
  func imageFace(_ id: UInt32) {}
  func worldFace(_ id: UInt32) {}
  func glyphTextFace(_ id: UInt32) {}
  func behind(
    _: AnyObject, _: AnyObject?, in _: AnyObject, _: @autoclosure () -> [AnyObject]
  ) -> Bool { false }
  func reordered(_: UIView) {}
  func keeping(_: UIView) -> Set<ObjectIdentifier> { [] }
  func frameView(_ view: UIView, _ frame: CGRect) { view.frame = frame }
  func locateScrollInset(_ id: UInt32, under target: UIView) {}
  func announceModal() {}
  func retireAccess(_ id: UInt32) {}
  func presentAccess(_ view: UIView, _ id: UInt32, inert: Bool?) {}
  @objc func press(_ sender: UIControl) {}
}

@main
@MainActor
struct ApplyLayoutEntriesProbeMain {
  static func main() {
    func fail(_ msg: String) -> Never {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ msg: String) { if !ok { fail(msg) } }

    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let window = UIWindow(frame: host.frame)
    window.addSubview(host)
    let nav = UINavigationController(rootViewController: UIViewController())
    host.navigation[1] = nav
    host.addSubview(nav.view)

    func makeRev(_ rev: UInt64, whole: UInt32, width: Float, navEntry: ExactSceneEntry? = nil)
      -> SceneRevision
    {
      let r = SceneRevision()
      r.header = ExactSceneHeader(revision: rev, whole: whole, roots: 1)
      r.children = [1]
      r.nodes = [ExactSceneNode(node: 1, x: 0, y: 0, width: width, height: 844)]
      if let navEntry { r.entries = [navEntry] }
      return r
    }

    // Whole initial mount does not join animation.
    host.publishingLayout = true
    UIView.animate(withDuration: 0.3) {
      _ = try! host.apply(makeRev(1, whole: 1, width: 390))
    }
    check(
      host.layoutEntriesJoins == [false],
      "whole revision joined layoutEntries: \(host.layoutEntriesJoins)")
    check(!host.joinsLayout, "apply left joinsLayout enabled")

    // Incremental outlet resize during publishLayout() joins animation.
    host.layoutEntriesJoins.removeAll()
    UIView.animate(withDuration: 0.3) {
      _ = try! host.apply(makeRev(2, whole: 0, width: 844))
    }
    check(host.layoutEntriesJoins == [true], "apply layoutEntries missed layout join")
    check(!host.joinsLayout, "apply left joinsLayout enabled after incremental resize")

    // Ordinary animation outside publishLayout() does not join.
    host.publishingLayout = false
    host.layoutEntriesJoins.removeAll()
    UIView.animate(withDuration: 0.3) {
      _ = try! host.apply(makeRev(3, whole: 0, width: 600))
    }
    check(host.layoutEntriesJoins == [false], "ordinary animation joined layoutEntries")

    // Navigation change during publishLayout() does not join.
    host.publishingLayout = true
    host.layoutEntriesJoins.removeAll()
    UIView.animate(withDuration: 0.3) {
      _ = try! host.apply(
        makeRev(4, whole: 0, width: 669, navEntry: ExactSceneEntry(visit: 1, node: 2, outlet: 1)))
    }
    check(host.layoutEntriesJoins == [false], "navigation change joined layoutEntries")

    print("APPLY_LAYOUT_ENTRIES_PASSED")
    exit(0)
  }
}
