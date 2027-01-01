import Foundation
import QuartzCore
import UIKit

enum SceneTier: UInt32 {
  case nothing = 0
  case layer = 1
  case view = 2
}
enum SceneTable: UInt32 {
  case node = 0
  case paint = 4
  case text = 5
  case entry = 6
  case label = 7
  case authored = 8
  case scrollextent = 9
  case scrollposition, scrollplacement
}
enum SceneKind: UInt32 {
  case box = 0
  case text = 1
  case button = 2
  case field = 3
  case image = 4
  case progress = 5
  case `switch` = 6
  case nativeview = 7
  case video = 8
  case canvas = 9
  case file = 10
  case date = 11
  case time = 12
  case select = 13
  case scroll
}
enum SceneRole: UInt32 {
  case none = 0
  case text = 1
  case list = 2
  case listitem = 3
  func traits(for _: UInt32?) -> UIAccessibilityTraits { [] }
}
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let disabled: UInt32 = 1 << 1
  static let editable: UInt32 = 1 << 2
  static let scrollChanges: UInt32 = 1 << 20
  static let scrollCompletion: UInt32 = 1 << 21
  static let scrolls: UInt32 = 1 << 3
  static let fieldMultiline: UInt32 = 1 << 4
  static let authoredInert: UInt32 = 1 << 5
  static let layoutRtl: UInt32 = 1 << 6
  static let stickyTopHeader: UInt32 = 1 << 30
}
struct ExactSceneEntry { var node: UInt32 = 0 }
struct ExactSceneHeader {
  var revision: UInt64 = 1
  var whole: UInt32 = 1
  var roots: UInt32 = 1
  var tables: UInt64 = 0
  var session: UInt64 = 1
  var generation: UInt32 = 1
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
struct ExactSceneRemoval {
  var table: UInt32
  var key: UInt64
}
struct ExactSceneScrollExtent {
  var node: UInt32
  var width: Float
  var height: Float
  var report_axis: UInt32 = 0
  var keyboard_dismissal: UInt32 = 0
}
struct ExactSceneText { var node: UInt32 }
struct ExactScenePaint { var node: UInt32 = 0 }

typealias Revision = SceneRevision
func withTextSizeLimits<T>(_ nodes: T, _: Revision) -> T { nodes }
final class SceneRevision {
  var header = ExactSceneHeader()
  var nodes: [ExactSceneNode] = []
  var children: [UInt32] = []
  var entries: [ExactSceneEntry] = []
  var labels: [UInt32: String] = [:]
  var presented: [UInt32] { Array(labels.keys) + paints.map(\.node) }
  var glyphNodes: [UInt32] = []
  var removals: [ExactSceneRemoval] = []
  var texts: [ExactSceneText] = []
  var scroll_positions: [ExactSceneScrollPosition] = []
  var scroll_extents: [ExactSceneScrollExtent] = []
  var paints: [ExactScenePaint] = []
}

func exact_snapshot_row(
  _ raw: UnsafeMutableRawPointer?, _ table: UInt32, _ key: UInt64
) -> UnsafeRawPointer? { nil }
func exact_snapshot_text(
  _ raw: UnsafeMutableRawPointer?, _ id: UInt32, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  len.pointee = 0
  return nil
}

final class Snapshot {
  var raw: UnsafeMutableRawPointer? { nil }
  var header = ExactSceneHeader()
  var entries: [ExactSceneEntry] = []
  var all: [UInt32] = []
  var order: [UInt32] { all }
  var labels: [UInt32: String] = [:]
  var glyphNodes = Set<UInt32>()
  var nodes: [UInt32: ExactSceneNode] = [:]
  var kids: [UInt32: [UInt32]] = [:]
  var parents: [UInt32: Int64] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func node(_ id: Int64) -> ExactSceneNode? { id >= 0 ? nodes[UInt32(id)] : nil }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  var parentReads = 0
  func parent(_ id: UInt32) -> Int64 {
    parentReads += 1
    return parents[id] ?? -1
  }
  func parent(_ id: Int64) -> Int64 { id >= 0 ? (parents[UInt32(id)] ?? -1) : -1 }
  func text(_ id: UInt32) -> String { role(id) == .text ? "Row \(id)" : "" }
  var nameSource: [UInt32: UInt32] = [:]
  func name(_ id: UInt32) -> String {
    let source = nameSource[id] ?? id
    return labels[source] ?? text(source)
  }
  func scrollExtent(_ id: UInt32, inset: CGFloat) -> CGSize {
    let bottom = children(id).compactMap { nodes[$0]?.frame.maxY }.max() ?? 0
    return CGSize(width: nodes[id]?.frame.width ?? 0, height: bottom - inset)
  }
  func font(_ id: UInt32) -> Float? { nil }
  func role(_ id: UInt32) -> SceneRole {
    nodes[id]?.kind == SceneKind.text.rawValue || nameSource[id] != nil ? .text : .none
  }
  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }
  func pixelRect(_ box: CGRect, in parent: Int64) -> CGRect { box }
  func inert(_ id: UInt32) -> Bool { false }
  var placement: ExactSceneScrollPlacement?
  var position: ExactSceneScrollPosition?
  var extent: ExactSceneScrollExtent?
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .scrollplacement { return placement as? T }
    if table == .scrollposition { return position as? T }
    return table == .scrollextent && extent?.node == id ? extent as? T : nil
  }
  func subtree(_ roots: [UInt32]) -> [UInt32] {
    var out: [UInt32] = []
    var stack = Array(roots.reversed())
    while let id = stack.popLast() {
      out.append(id)
      stack.append(contentsOf: children(id).reversed())
    }
    return out
  }
  func apply(_ rev: SceneRevision) throws {
    position = rev.scroll_positions.first
    header = rev.header
    if rev.header.whole != 0 {
      labels.removeAll()
      glyphNodes.removeAll()
      nodes.removeAll()
      kids.removeAll()
      parents.removeAll()
    }
    labels.merge(rev.labels) { _, next in next }
    for r in rev.removals where r.table == SceneTable.label.rawValue {
      labels.removeValue(forKey: UInt32(r.key))
    }
    glyphNodes.formUnion(rev.glyphNodes)
    for r in rev.removals where r.table == SceneTable.node.rawValue {
      let id = UInt32(truncatingIfNeeded: r.key)
      labels.removeValue(forKey: id)
      nodes.removeValue(forKey: id)
      kids.removeValue(forKey: id)
      parents.removeValue(forKey: id)
    }
    for n in rev.nodes {
      nodes[n.node] = n
      let offset = Int(n.children_offset)
      let ch = Array(rev.children[offset..<(offset + Int(n.children_count))])
      kids[n.node] = ch
      for c in ch { parents[c] = Int64(n.node) }
    }
    for r in rev.children.prefix(Int(rev.header.roots)) { parents[r] = -1 }
    all = subtree(Array(rev.children.prefix(Int(rev.header.roots))))
  }
  func updateGrid(_ rev: SceneRevision, _ scale: CGFloat, _ geometry: inout [UInt32]) {}
}

final class PlatformBox: UIView {}
class PlainTypographyLabel: UILabel {}
final class PlatformLabel: PlainTypographyLabel {}
final class GlyphLabel: PlainTypographyLabel {}
final class PlatformControl: UIButton {
  override init(frame: CGRect) {
    super.init(frame: frame)
    var cfg = UIButton.Configuration.filled()
    cfg.title = "Action"
    cfg.image = UIImage(systemName: "lock.fill")
    cfg.imagePlacement = .top
    configuration = cfg
  }
  @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
}
typealias SceneScroll = PlatformScroll
typealias EndRevealScrollBase = UIScrollView
typealias ReportingScrollBase = EndRevealScroll
// No touch reaches this process. A test runs the action that UIKit sends for a pan.
final class ProbePan: UIPanGestureRecognizer {
  var recognize = {}
  override func addTarget(_ target: Any, action: Selector) {
    super.addTarget(target, action: action)
    recognize = { _ = (target as AnyObject).perform(action) }
  }
}
final class PlatformScroll: CompletionScroll {
  let pan = ProbePan()
  override var panGestureRecognizer: UIPanGestureRecognizer { pan }
  var simulatesTracking = false
  var simulatesCoasting = false
  override var isDecelerating: Bool { simulatesCoasting || super.isDecelerating }
  var simulatesAnimation = false
  @available(iOS 17.4, *)
  override var isScrollAnimating: Bool { simulatesAnimation || super.isScrollAnimating }
  override var isTracking: Bool { simulatesTracking || super.isTracking }
  var portBorder: CGFloat = 0
  var material: UIVisualEffectView?
}
@MainActor func materialMountTargetHook(_ owner: SessionView, _ view: UIView) -> UIView {
  (view as? PlatformScroll)?.material?.contentView ?? owner.rowMaterials[view.tag]?.contentView
    ?? view
}
@MainActor func applyPointer(_: SessionView, _: Snapshot, _: UIView, _: UInt32, _: Bool) {}
final class EdgeRows: UIView {}
@MainActor func boxEdgeContent(_ view: UIView) -> UIView {
  view.subviews.first as? EdgeRows ?? view
}
final class SceneProgressView: UIProgressView {}
final class SceneActivityIndicator: UIActivityIndicatorView {}
typealias RowRecyclePlan = [(old: UInt32, new: UInt32)]
typealias RecycledViews = [(new: UInt32, view: UIView?, layer: CALayer?)]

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
func appliedScrollMarginWidth(_: SessionView, _: UInt32) -> CGFloat { 0 }
func hasRefreshControl(_: SessionView, _: UIScrollView) -> Bool { false }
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
@MainActor func addGlyphTextTouched(_ touched: inout Set<UInt32>, _ rev: Revision) {
  touched.formUnion(rev.glyphNodes)
}
@MainActor func bindSpringLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindDragLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func refreshButtonMenus(_ host: SessionView) {}
@MainActor func syncListSelection(_: SessionView, _: Set<UInt32>, _: Set<UInt32>) {}
@MainActor func detachGestureBridge(_ id: UInt32) {}
@MainActor func holdLeavingField(_: SessionView, _: Bool, _: [UInt32], _: [UInt32]) {}
@MainActor func keepsLeavingField(_: SessionView, _: UIView) -> Bool { false }
@MainActor func openKeyboardMinY(in view: UIView) -> CGFloat? { nil }
struct ViewportScrollInsets {
  let routes: [UInt32: Void] = [:]
  var cover = false
  struct Position {
    init(_ scroll: UIScrollView, sameChildren: Bool = true) {}
    init(horizontal: Position, vertical: Position) {}
  }
}
@MainActor func followVisibleCaret(in owner: SessionView, framing: Set<UInt32>) -> (() -> Void)? {
  guard let target = owner.caretTarget else { return nil }
  return { (owner.views[1] as? UIScrollView)?.contentOffset.y = target }
}
@MainActor func placeFieldAgain(in owner: SessionView, framing: Set<UInt32>) -> (() -> Void)? {
  guard framing.contains(1), let scroll = owner.views[1] as? UIScrollView else { return nil }
  owner.fieldRooms = [scroll.bounds.height]
  return { owner.fieldRooms.append(scroll.bounds.height) }
}

extension FoldHost {
  static func divisions(of view: UIView) -> [(frame: CGRect, active: Bool)]? {
    (view as? SessionView)?.probeDivisions
  }
  static func hingeInteraction(_: @escaping (Bool) -> Void) -> UIInteraction? { nil }
  static func verticalBarEdgeRaw(of _: UIView) -> Int { 0 }
}

final class SessionView: UIView {
  var publishingLayout = false, applyingRevision = false, joinsLayout = false
  var probeArrangement = false, arrangementJoined = false, arrangementKeptJoin = false
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var mountedRoots: [UInt32] = []
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var failure: UIView?
  var orderIndex: [ObjectIdentifier: [ObjectIdentifier: Int]]?
  var orderKeeps: [ObjectIdentifier: Set<ObjectIdentifier>] = [:]
  var accessCustom: Set<UInt32> = []
  var containerAccess: Set<ObjectIdentifier> = []
  var bodyFont: UIFont?
  var probeDivisions: [(frame: CGRect, active: Bool)] = []
  let reports = ScrollReports()
  var rowMaterials: [Int: UIVisualEffectView] = [:]
  var caretTarget: CGFloat?
  var nextInset: CGFloat?
  var viewportCover = false
  var scrollInsets = ViewportScrollInsets()
  func applyScrollInsets(
    cover: Bool, barChanges: [UInt32], positions: [UInt32: ViewportScrollInsets.Position]
  ) {
    if let nextInset { (views[1] as? UIScrollView)?.contentInset.top = nextInset }
  }
  func applyViewportFit(cover: Bool, revision: Revision) {}
  func recordScrollFrame(
    _ id: UInt32, _ port: UIScrollView, _ positions: inout [UInt32: ViewportScrollInsets.Position]
  ) {}
  func retireScrollInset(_ id: UInt32, _ view: UIView?, keepingDisplay: Bool) {}
  func acceptScrollPosition(_ scroll: UIScrollView, id: UInt32, axes: UInt32, destination: CGPoint?)
  {}
  func take() {}
  func sessionError() -> String { "" }
  func refuse(_ message: String) { fatalError(message) }
  var fieldRooms: [CGFloat] = []
  var objectIDs: [UInt32] { Array(views.keys) }

  func scheduleViewportUpdate() {}
  var updates = Set<UInt32>()
  func worked(_ kind: String, _ id: UInt32) {
    if kind == "updated" { updates.insert(id) }
  }
  func prepareRowRecycle(_ scene: Snapshot, _ rev: SceneRevision, _ removed: [UInt32])
    -> RowRecyclePlan
  { recycles }
  var recycles: RowRecyclePlan = []
  func detachRecycledViews(_ plan: RowRecyclePlan) -> RecycledViews {
    plan.map { ($0.new, views.removeValue(forKey: $0.old), nil) }
  }
  func recycledPairedChildren(_ plan: RowRecyclePlan, _ snapshot: Snapshot) -> Set<UInt32> { [] }
  func pointerGates(_: SceneRevision, _: Snapshot, _: inout Set<UInt32>) {}
  func adoptRecycledViews(_ recycled: RecycledViews) {
    for row in recycled { views[row.new] = row.view }
  }
  func poolRemovedView(_ id: UInt32, _ view: UIView) -> Bool { false }
  func takePooledView(_ type: UIView.Type) -> UIView? { nil }
  func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }
  func applyNativeAppearances(_ touched: Set<UInt32>, _ gates: Set<UInt32>) {}
  func updateShortcutMenu(_: Revision, _: Bool, _: [UInt32], _: Bool, _: [UInt32]) {}
  func updateDocumentTitle(contextChanged: Bool, revision: SceneRevision) {}
  func mountOrder(_ ids: [UInt32]) -> [UInt32] { ids }
  func syncReorderScene() {}
  func canvasViewType(_ id: UInt32) -> UIView.Type? { nil }
  func tier2TextViewType(_ id: UInt32) -> UIView.Type? {
    snapshot?.glyphNodes.contains(id) == true ? GlyphLabel.self : nil
  }
  func updateHover(_ view: UIView, _ node: ExactSceneNode) {}
  var border: CGFloat = 0
  func style(_ id: UInt32) {
    (views[id] as? PlatformScroll)?.portBorder = border
    guard id == 10, let node = snapshot?.node(id) else { return }
    let layer =
      layers[10]
      ?? {
        let created = CALayer()
        layers[10] = created
        self.layer.addSublayer(created)
        return created
      }()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    frameLayer(layer, node.frame)
    CATransaction.commit()
  }
  func needsTypographyDraw(_ id: UInt32) -> Bool { id % 4 == 3 }
  func applyLabel(_ label: UILabel, _ id: UInt32) {
    label.text = snapshot?.text(id)
  }
  func viewShapeFlags() -> UInt32 { 0 }
  func controlFace(_ id: UInt32) {}
  func vectorFace(_ id: UInt32) {}
  func hrefFace(_ id: UInt32) {}
  func gestureFace(_ id: UInt32) {}
  func imageFace(_ id: UInt32) {}
  func worldFace(_ id: UInt32) {}
  func glyphTextFace(_ id: UInt32) {}
  func baseAccessibility(_ root: UInt32?, forAutomation: Bool, inside: Bool) -> [Any] { [] }
  func headingFont(_ id: UInt32) -> UIFont? { nil }
  func styledFont(_ id: UInt32, _ font: UIFont) -> UIFont { font }
  func clearDepartingLayers() {}
  func applyViewlessHint(_: ExactSceneNode, _: Snapshot) {}
  func applyControlHint(_ view: UIView, _ node: ExactSceneNode, _ scene: Snapshot) {}
  func retireAccess(_ id: UInt32) {}
  func presentAccess(_ view: UIView, _ id: UInt32, inert: Bool? = nil) {}
  func announceModal() {}
  func frameView(_ view: UIView, _ frame: CGRect) { view.frame = frame }
  func locateScrollInset(_ id: UInt32, under target: UIView) {}
  @objc func press(_ sender: UIControl) {}
}

@MainActor func publishesLayout(_ host: SessionView) -> Bool { host.publishingLayout }
@MainActor func syncArrangements(_ host: SessionView, _ revision: Revision) {
  guard host.probeArrangement else { return }
  host.arrangementJoined = host.joinsLayout
  guard let view = host.views[11], let superview = view.superview else { return }
  let savedFrame = view.frame
  view.removeFromSuperview()
  host.mount(11, ordering: false, framing: true)
  host.arrangementKeptJoin = host.joinsLayout
  if view.superview !== superview { superview.addSubview(view) }
  view.frame = savedFrame
}

@main
@MainActor
struct FoldApplierProbeMain {
  static func main() {
    func fail(_ msg: String) -> Never {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ msg: String) { if !ok { fail(msg) } }

    do {
      let host = SessionView()
      let scene = Snapshot()
      host.snapshot = scene
      scene.nodes[4] = ExactSceneNode(node: 4, width: 80, height: 40)
      scene.parents[4] = 3
      let box = UIView()
      let kept = UIView()
      host.views = [3: kept, 4: box]
      host.addSubview(box)
      box.addSubview(kept)
      host.mount(4)
      check(box.superview === host && box.frame == .zero, "a cyclic mount moved the box")
      host.addSubview(kept)
      host.mount(4)
      check(box.superview === kept && box.frame.width == 80, "a valid remount failed")

      let paint = CALayer()
      let parent = CALayer()
      let upper = CALayer()
      paint.addSublayer(parent)
      parent.addSublayer(upper)
      host.placeLayer(paint, below: upper, in: parent)
      check(paint.superlayer == nil, "a cyclic paint mount moved the layer")
      parent.removeFromSuperlayer()
      host.placeLayer(paint, below: upper, in: parent)
      check(parent.sublayers?.first === paint, "a valid paint mount failed")
    }
    checkReadingPosition(check)
    checkHiddenScroll(check)
    checkWidthChanges(check)
    checkFlatRows(check)
    checkContainerRows(check)
    checkMovedBoxes(check)
    guard #available(iOS 27.1, *) else {
      print("FOLD_APPLIER_SKIPPED_PRE_27_1")
      exit(0)
    }

    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 951, height: 669))
    window.isHidden = false
    let hostView = SessionView(frame: window.bounds)
    window.addSubview(hostView)
    window.layoutIfNeeded()
    let foldHost = FoldHost.ensure(on: hostView)
    let snap = Snapshot()
    hostView.snapshot = snap

    let rawSession = UnsafeMutableRawPointer(bitPattern: 0x1)!
    probe_set_sample_result(1)
    let hingeRect = CGRect(x: 455.5, y: 0, width: 40, height: 669)
    func sendFold(active: Bool) {
      hostView.probeDivisions = [(frame: hingeRect, active: active)]
      _ = foldHost.sendSample(
        session: rawSession, view: hostView, size: CGSize(width: 951, height: 669), font: 17,
        insets: ExactSafeAreaInsets(), changed: true)
    }

    // Frame 1 (flat): root 1 -> containers 2 and 3; button 10 (width 240) and button 12 inside 2.
    sendFold(active: false)
    let r1 = SceneRevision()
    r1.header = ExactSceneHeader(revision: 1, whole: 1, roots: 1)
    r1.children = [1, 2, 3, 10, 12]
    r1.nodes = [
      ExactSceneNode(node: 1, children_offset: 1, children_count: 2, width: 951, height: 669),
      ExactSceneNode(node: 2, children_offset: 3, children_count: 2, width: 450, height: 669),
      ExactSceneNode(node: 3, x: 495, width: 456, height: 669),
      ExactSceneNode(
        node: 10, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 40,
        width: 240, height: 76),
      ExactSceneNode(
        node: 12, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 160,
        width: 140, height: 44),
    ]
    _ = try! hostView.apply(r1)
    window.layoutIfNeeded()
    let clock = FoldClock(hostView.layer)

    guard let btn10 = hostView.views[10] as? UIButton, let btn12 = hostView.views[12] as? UIButton,
      let paint10 = hostView.layers[10]
    else { fail("Frame 1 missing mounted buttons or paint layer") }
    let custom = CABasicAnimation(keyPath: "position")
    custom.duration = 10
    btn12.layer.add(custom, forKey: "position-preview")

    // Frame 2 (book): shrink btn10 to 180, insert fresh btn11, reparent btn12 into container 3.
    sendFold(active: true)
    let r2 = SceneRevision()
    r2.header = ExactSceneHeader(revision: 2, whole: 0, roots: 1)
    r2.children = [1, 10, 11, 12]
    r2.nodes = [
      ExactSceneNode(node: 2, children_offset: 1, children_count: 2, width: 450, height: 669),
      ExactSceneNode(
        node: 3, children_offset: 3, children_count: 1, x: 495, width: 456, height: 669),
      ExactSceneNode(
        node: 10, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 40,
        width: 180, height: 76),
      ExactSceneNode(
        node: 11, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 260,
        width: 140, height: 44),
      ExactSceneNode(
        node: 12, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 20,
        width: 160, height: 44),
    ]
    _ = try! hostView.apply(r2)

    guard let btn11 = hostView.views[11] as? UIButton else { fail("Frame 2 missing fresh btn11") }
    check(
      btn11.superview === hostView.views[2]
        && btn11.frame == CGRect(x: 20, y: 260, width: 140, height: 44),
      "fresh button landed at wrong parent or frame")
    check(btn11.layer.animationKeys() == nil, "fresh button animated from zero frame")
    check(
      btn12.superview === hostView.views[3]
        && btn12.frame == CGRect(x: 20, y: 20, width: 160, height: 44),
      "reparented button landed at wrong parent or frame")
    check(
      btn12.layer.animation(forKey: "position-preview") != nil,
      "reparented button lost custom position-preview animation")
    check(
      (btn12.layer.animationKeys() ?? []).allSatisfy { $0 == "position-preview" },
      "reparented button animated from foreign container coordinates")

    func checkParts(_ button: CALayer) {
      guard let title = btn10.titleLabel?.layer.presentation(),
        let image = btn10.imageView?.layer.presentation()
      else { fail("missing title/image presentation layers") }
      let center = button.bounds.midX
      check(
        abs(title.position.x - center) < 2 && abs(image.position.x - center) < 2,
        "moving button title/image drifted from center")
    }

    guard let button = clock.intermediate(btn10.layer, above: 182, below: 232) else {
      fail("button never displayed intermediate presentation width during fold")
    }
    let turn = button.bounds.width
    checkParts(button)
    guard let movingPaint = paint10.presentation() else { fail("missing mid-fold paint layer") }
    check(abs(movingPaint.bounds.width - turn) < 2, "mid-fold paint drifted from button")

    // Frame 3 (flat reversal mid-flight): expand btn10 back to 240.
    let r3 = SceneRevision()
    r3.header = ExactSceneHeader(revision: 3, whole: 0, roots: 1)
    r3.children = [1]
    r3.nodes = [
      ExactSceneNode(
        node: 10, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 40,
        width: 240, height: 76)
    ]
    sendFold(active: false)
    _ = try! hostView.apply(r3)
    var increased = false
    var aligned = false
    var w: CGFloat = 0
    var pw: CGFloat = 0
    for _ in 0..<90 {
      clock.step()
      guard let button = btn10.layer.presentation() else { continue }
      w = button.bounds.width
      pw = paint10.presentation()?.bounds.width ?? 0
      if w > turn + 1 && w < 239 {
        increased = true
        checkParts(button)
        if pw > turn + 1 && pw < 239 && abs(pw - w) < 18 { aligned = true }
      }
      if aligned && abs(w - 240) < 1 && abs(pw - 240) < 1 { break }
    }
    check(increased, "button never displayed increasing intermediate width during reversal")
    check(aligned, "paint layer never moved in alignment with button on same reversal tick")
    check(
      abs(w - 240) < 1 && abs(pw - 240) < 1,
      "reversed presentation never settled at 240 (btn=\(w), paint=\(pw))"
    )
    check(
      abs(btn10.titleLabel!.center.x - btn10.bounds.midX) < 1
        && abs(btn10.imageView!.center.x - btn10.bounds.midX) < 1,
      "settled reversed button title/image drifted from center")

    clock.resume()
    FoldHost.detach(from: hostView)
    // UIKit animates the frames that its layout retains.
    func place(
      _ width: Float, revision: UInt64, layout: Bool = true, in parent: UInt32 = 2,
      row: UInt32 = 13, generation: UInt32 = 1
    ) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: revision, whole: 0, roots: 1)
      change.children = [1] + (parent == 2 ? [10, row, 12] : [row, 12, 10])
      change.nodes = [
        ExactSceneNode(
          node: 2, children_offset: 1, children_count: parent == 2 ? 2 : 1, width: 450,
          height: 669),
        ExactSceneNode(
          node: 3, children_offset: parent == 2 ? 3 : 2, children_count: parent == 2 ? 1 : 2,
          x: 495, width: 456, height: 669),
        ExactSceneNode(
          node: 10, generation: generation, kind: SceneKind.button.rawValue,
          flags: SceneFlag.pressable, x: 20, y: 40, width: width, height: 76),
      ]
      hostView.recycles = []
      if hostView.views[row] == nil {
        change.removals = [ExactSceneRemoval(table: SceneTable.node.rawValue, key: 11)]
        change.nodes.append(
          ExactSceneNode(
            node: row, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable, x: 20, y: 500,
            width: 140, height: 44))
        hostView.recycles = [(old: 11, new: row)]
      }
      hostView.publishingLayout = layout
      btn10.layer.removeAllAnimations()
      paint10.removeAllAnimations()
      UIView.animate(withDuration: 0.35) {
        _ = try! hostView.apply(change)
        check(UIView.areAnimationsEnabled, "the applier disabled the outer animation")
      }
      check(
        hostView.views[10]!.bounds.width == CGFloat(width)
          && paint10.bounds.width == CGFloat(width),
        "the placement did not reach the button and its paint")
    }
    func assertSnapped(_ layer: CALayer, width: CGFloat, _ message: String) {
      let sampleClock = FoldClock(hostView.layer)
      defer { sampleClock.resume() }
      for _ in 0..<8 {
        sampleClock.step()
        if let presented = layer.presentation() {
          check(abs(presented.bounds.width - width) < 0.5, message)
        }
      }
    }
    func assertSnappedY(_ layer: CALayer, minY: CGFloat, _ message: String) {
      let sampleClock = FoldClock(hostView.layer)
      defer { sampleClock.resume() }
      for _ in 0..<8 {
        sampleClock.step()
        if let presented = layer.presentation() {
          check(abs(presented.frame.minY - minY) < 0.5, message)
        }
      }
    }
    place(260, revision: 4, layout: false, row: 11)
    assertSnapped(btn10.layer, width: 260, "an ordinary placement inherited a rotation")
    assertSnapped(paint10, width: 260, "an ordinary placement inherited a rotation")
    func checkGlide(_ message: String) {
      let glideClock = FoldClock(hostView.layer)
      guard let movingBtn = glideClock.intermediate(btn10.layer, above: 262, below: 318) else {
        fail(message)
      }
      guard let glidePaint = paint10.presentation(),
        glidePaint.bounds.width > 262 && glidePaint.bounds.width < 318,
        abs(glidePaint.bounds.width - movingBtn.bounds.width) < 2
      else { fail("the paint left its button") }
      glideClock.resume()
    }
    hostView.probeArrangement = true
    place(320, revision: 5, row: 11)
    hostView.probeArrangement = false
    checkGlide("rotation snapped to final width")
    check(hostView.arrangementJoined, "arrangement sync missed layout join")
    check(hostView.arrangementKeptJoin, "mount cleared arrangement layout join")
    // A growing editor joins retained frames without an engine layout publication.
    hostView.joining(true) {
      place(260, revision: 6, layout: false, row: 11)
    }
    checkGlide("edit snapped to final width")
    // The new row takes over a view that still stands where the old row was.
    place(320, revision: 7)
    check(hostView.views[13] === btn11 && btn11.frame.minY == 500, "the row lost its view")
    assertSnappedY(btn11.layer, minY: 500, "a recycled row flew in from the old one")
    // A new parent gives the box no frame to start from. Neither does a new view.
    place(280, revision: 8, in: 3)
    check(btn10.superview === hostView.views[3], "the button kept its old parent")
    assertSnapped(btn10.layer, width: 280, "a moved button glided in from its old parent")
    assertSnapped(paint10, width: 280, "a moved button glided in from its old parent")
    place(300, revision: 9, in: 3, generation: 2)
    let renewed = hostView.views[10]!
    check(renewed !== btn10, "a new generation kept its view")
    assertSnapped(renewed.layer, width: 300, "a new button grew in from nothing")

    // A wrapper that gains a view moves its child's view and paint together without gliding.
    let wrapSetup = SceneRevision()
    wrapSetup.header = ExactSceneHeader(revision: 10, whole: 0, roots: 1)
    wrapSetup.children = [1, 4, 13, 12, 5, 10]
    wrapSetup.nodes = [
      ExactSceneNode(node: 2, children_offset: 1, children_count: 2, width: 450, height: 669),
      ExactSceneNode(
        node: 3, children_offset: 3, children_count: 1, x: 495, width: 456, height: 669),
      ExactSceneNode(
        node: 4, tier: .nothing, children_offset: 4, children_count: 1, width: 450, height: 200),
      ExactSceneNode(
        node: 5, tier: .nothing, children_offset: 5, children_count: 1, width: 450, height: 200),
      ExactSceneNode(
        node: 10, generation: 2, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
        x: 20, y: 40, width: 300, height: 76),
    ]
    hostView.recycles = []
    hostView.publishingLayout = false
    _ = try! hostView.apply(wrapSetup)
    renewed.layer.removeAllAnimations()
    paint10.removeAllAnimations()
    let wrapGain = SceneRevision()
    wrapGain.header = ExactSceneHeader(revision: 11, whole: 0, roots: 1)
    wrapGain.children = [1, 5, 10]
    wrapGain.nodes = [
      ExactSceneNode(
        node: 4, tier: .view, children_offset: 1, children_count: 1, width: 450, height: 200),
      ExactSceneNode(
        node: 5, tier: .nothing, children_offset: 2, children_count: 1, width: 450, height: 200),
      ExactSceneNode(
        node: 10, generation: 2, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
        x: 20, y: 40, width: 260, height: 76),
    ]
    hostView.publishingLayout = true
    UIView.animate(withDuration: 0.35) { _ = try! hostView.apply(wrapGain) }
    check(renewed.superview === hostView.views[4], "wrapper did not adopt its descendant")
    assertSnapped(renewed.layer, width: 260, "a wrapper that gained a view let its child glide")
    assertSnapped(paint10, width: 260, "a wrapper that gained a view let its child's paint glide")

    // The column moves with the title. Its child list travels in the frame record.
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    let scene = Snapshot()
    list.snapshot = scene
    let rows = Array(UInt32(100)..<614)
    func moveColumn(_ top: Float, whole: Bool) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: whole ? 1 : 2, whole: whole ? 1 : 0, roots: 1)
      change.children = [2] + rows
      change.nodes = [
        ExactSceneNode(
          node: 1, children_offset: 1, children_count: UInt32(rows.count), y: top,
          width: 390, height: Float(rows.count * 44))
      ]
      if whole {
        change.children.append(1)
        change.nodes.insert(
          ExactSceneNode(
            node: 2, flags: SceneFlag.scrolls,
            children_offset: UInt32(rows.count + 1), children_count: 1, width: 390, height: 669),
          at: 0)
        change.nodes.append(
          ExactSceneNode(
            node: 100, kind: SceneKind.button.rawValue,
            flags: SceneFlag.pressable, width: 390, height: 44))
        for index in 1..<rows.count {
          change.nodes.append(
            ExactSceneNode(node: rows[index], y: Float(index * 44), width: 390, height: 44))
        }
      }
      _ = try! list.apply(change)
    }
    moveColumn(106, whole: true)
    let first = list.views[100]!
    let target = list.views[2]!.convert(CGPoint(x: 20, y: 102), to: list)
    check(list.hitTest(target, with: nil) !== first, "first row started above the column")
    let lastID = rows.last!
    let last = list.views[lastID]!
    let before = last.convert(CGPoint.zero, to: list)
    scene.parentReads = 0
    moveColumn(98, whole: false)
    check(list.hitTest(target, with: nil) === first, "hit target did not follow the column")
    check(scene.parentReads < 10, "moving a column read \(scene.parentReads) parents")
    check(
      list.views[lastID] === last && last.convert(CGPoint.zero, to: list).y == before.y - 8,
      "the column left the last row behind")
    // A paint-only change leaves the scene frames and the viewless wrapper intact.
    let port = SessionView(frame: window.bounds)
    port.snapshot = Snapshot()
    let mount = SceneRevision()
    mount.children = [1, 2, 3]
    mount.nodes = [
      .init(
        node: 1, flags: SceneFlag.scrolls, children_offset: 1, children_count: 1,
        width: 120, height: 80),
      .init(
        node: 2, tier: .nothing, children_offset: 2, children_count: 1, x: 12, y: 10,
        width: 96, height: 320),
      .init(node: 3, y: 20, width: 96, height: 300),
    ]
    _ = try! port.apply(mount)
    let scroll = port.views[1] as! PlatformScroll
    scroll.contentOffset.y = 50
    for b: CGFloat in [6, 2, 0] {
      if b == 2 {
        let effect = UIVisualEffectView(effect: UIBlurEffect(style: .regular))
        scroll.addSubview(effect)
        scroll.material = effect
      }
      let change = SceneRevision()
      change.header.whole = 0
      change.children = [1]
      change.paints = [.init(node: 1)]
      port.border = b
      _ = try! port.apply(change)
      check(scroll.frame == mount.nodes[0].frame.insetBy(dx: b, dy: b), "border missed the port")
      if let effect = scroll.material {
        check(port.views[3]?.superview === effect.contentView, "row missed the material")
      }
      check(port.views[3]?.frame.origin == CGPoint(x: 12 - b, y: 30 - b), "border missed a row")
      check(
        scroll.contentSize.height == 330 - b && scroll.contentOffset.y == 50,
        "border missed the retained document")
    }
    let taller = SceneRevision()
    taller.header.whole = 0
    taller.children = [1, 2]
    taller.nodes = [mount.nodes[0]]
    taller.nodes[0].height = 140
    _ = try! port.apply(taller)
    check(port.fieldRooms == [80, 140], "a taller port did not place its field again")
    print("FOLD_APPLIER_PASSED")
    exit(0)
  }

  private static func checkWidthChanges(_ check: (Bool, String) -> Void) {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    window.isHidden = false
    list.snapshot = Snapshot()
    let rows = Array(UInt32(100)..<400)
    let label = UILabel()
    label.numberOfLines = 0
    label.text = "This reply takes two lines on a narrow screen and one on a wide screen."
    var revision: UInt64 = 0
    func rowHeight(_ width: CGFloat) -> CGFloat {
      ceil(label.sizeThatFits(CGSize(width: width, height: 200)).height)
    }
    var generation: UInt32 = 1
    func render(
      _ width: CGFloat, height: CGFloat = 480, inset: CGFloat = 0, tail: Float = 0,
      omit: UInt32? = nil
    ) {
      revision += 1
      let h = rowHeight(width)
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: revision, whole: revision == 1 ? 1 : 0)
      change.children = [1] + rows
      change.nodes = [
        ExactSceneNode(
          node: 1, flags: SceneFlag.scrolls, children_offset: 1, children_count: UInt32(rows.count),
          width: Float(width), height: Float(height))
      ]
      for (index, id) in rows.enumerated() {
        change.nodes.append(
          ExactSceneNode(
            node: id, generation: generation, kind: SceneKind.text.rawValue,
            y: Float(index) * Float(h), width: Float(width), height: Float(h)))
      }
      change.nodes[rows.count].height += tail
      if let omit {
        change.nodes[0].children_count -= 1
        change.children.removeAll { $0 == omit }
        change.nodes.removeAll { $0.node == omit }
        change.removals = [.init(table: SceneTable.node.rawValue, key: UInt64(omit))]
      }
      change.scroll_extents = [
        .init(node: 1, width: 0, height: Float(rows.count) * Float(h) + tail)
      ]
      list.nextInset = inset
      _ = try! list.apply(change)
    }
    render(382)
    let port = list.views[1] as! PlatformScroll
    var row: UIView { list.views[rows[140]]! }
    render(867)
    check(port.contentOffset.y == 0, "unfold left the start")
    render(382)
    port.contentOffset.y = row.frame.minY + 7
    func verify(_ width: CGFloat) {
      let line = port.contentOffset.y + port.adjustedContentInset.top
      let offset = line - row.frame.minY
      let index = rows.firstIndex { list.views[$0]!.frame.maxY > line } ?? -1
      check(
        index == 140 && offset == 7,
        "width \(width) showed row \(index), offset from row 140 was \(offset)")
    }
    verify(382)
    for width: CGFloat in [867, 382, 466, 382, 867, 382, 820, 1180, 550, 440, 382] {
      render(width)
      verify(width)
    }

    // Another scroll within the second releases the row, also after the list
    // or its content changed height.
    for (height, tail) in [(CGFloat(480), Float(0)), (600, 0), (480, 200)] {
      render(382, height: height, tail: tail)
      port.contentOffset.y = 0
      render(867)
      check(port.contentOffset.y == 0, "a scroll to the top was undone at \(height) + \(tail)")
      render(382)
      port.contentOffset.y = row.frame.minY + 7
      render(867)
      render(382)
      verify(382)
    }
    if #available(iOS 17.4, *) {
      port.simulatesAnimation = true
      port.contentOffset.y = 0
      render(867)
      port.simulatesAnimation = false
      render(382)
      check(port.contentOffset.y == 0, "a width change undid an animated scroll")
      port.contentOffset.y = row.frame.minY + 7
      render(867)
    }
    // New rows can take the place of the saved ones.
    generation += 1
    render(867)
    render(382)
    verify(382)

    // Wrapping can shorten a row past the reading point.
    port.contentOffset.y = row.frame.minY + 25
    render(867)
    check(
      row.frame.height < 25 && abs(row.frame.maxY - port.contentOffset.y) <= 1,
      "a shorter row left the top edge, offset \(port.contentOffset.y) in \(row.frame)")
    render(382)
    check(port.contentOffset.y == row.frame.minY + 25, "the longer row lost its reading point")
    port.contentOffset.y = row.frame.minY + 7
    render(867)
    func saved() -> Bool { SessionView.ReadingPosition.saved(on: port) != nil }
    check(saved(), "a width change kept no reading position")
    port.pan.recognize()
    check(!saved(), "a pan kept the old row")
    render(382)
    let expired = Date().addingTimeInterval(20)
    while saved(), Date() < expired { RunLoop.main.run(mode: .default, before: expired) }
    check(!saved(), "the reading position outlived the fold")
    port.contentOffset.y = row.frame.minY + 7
    render(440)
    verify(440)

    // The safe area changes before the row padding catches up. An interim
    // height can even clamp the offset to zero.
    port.contentInset.top = 58
    render(466, height: 520, inset: 58)
    verify(466)
    render(867, height: 8000)
    check(port.contentOffset.y == 0, "temporary fit left the reader outside the range")
    render(382)
    verify(382)
    let saved = port.contentOffset.y
    port.simulatesTracking = true
    render(867)
    check(port.contentOffset.y == saved, "unfold moved a tracked list")
    port.simulatesTracking = false
    render(382)
    verify(382)
    port.simulatesCoasting = true
    render(867)
    check(port.contentOffset.y == saved, "unfold interrupted deceleration")
    port.simulatesCoasting = false
    render(382)
    verify(382)
    list.session = Unmanaged.passUnretained(list).toOpaque()
    // The engine's window can omit the previous row. Its measurement
    // supplies the displacement even when no visible wrapper survives.
    let delta = Float(140 * (rowHeight(867) - rowHeight(382)))
    let shift = ExactSceneScrollPlacement(
      node: 1, sequence: 1, input_epoch: 0, kind: 1, run: 1, total: delta)
    list.captureListRows(shift)
    render(867, omit: rows[140])
    check(list.views[rows[140]] == nil, "row stayed mounted")
    check(port.contentOffset.y == saved, "a width change overrode list placement")
    list.snapshot?.placement = shift
    list.noteListPlacements([1])
    if #available(iOS 17.4, *) {
      port.simulatesAnimation = true
      list.applyListPlacements()
      check(port.contentOffset.y == saved, "placement interrupted an animated reveal")
      port.simulatesAnimation = false
    }
    list.applyListPlacements()
    render(867)
    verify(867)
    list.snapshot?.placement = .init(
      node: 1, sequence: 2, input_epoch: 0, kind: 0, run: 0, total: 0)
    list.noteListPlacements([1])
    list.applyListPlacements()
    check(port.bounds.maxY == port.contentSize.height, "a following list left its end")
  }

  private static func checkReadingPosition(_ check: (Bool, String) -> Void) {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    window.isHidden = false
    list.snapshot = Snapshot()
    func render(
      _ revision: UInt64, reply: Float, tail: Float = 500, height: Float = 200,
      replace: Bool = false, drop: Bool = false, write: Float? = nil
    ) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: revision, whole: revision == 1 ? 1 : 0)
      change.children = [1, 2, 4, 5, 3]
      change.nodes = [
        ExactSceneNode(
          node: 1, flags: SceneFlag.scrolls | SceneFlag.scrollCompletion, children_offset: 1,
          children_count: 3,
          width: 300, height: height),
        ExactSceneNode(
          node: 2, children_offset: 4, children_count: 1, width: 300, height: reply),
        ExactSceneNode(node: 3, kind: SceneKind.text.rawValue, width: 300, height: reply - 20),
        ExactSceneNode(node: 4, kind: SceneKind.text.rawValue, y: reply, width: 300, height: 60),
        ExactSceneNode(node: 5, y: reply + 60, width: 300, height: tail),
      ]
      if replace {
        change.nodes[3].kind = SceneKind.box.rawValue
        change.nodes[3].height = 260
        change.nodes[4].y += 200
      }
      if drop {
        change.nodes.remove(at: 3)
        change.nodes[0].children_count = 2
        change.nodes[1].children_offset = 3
        change.children.remove(at: 2)
        change.removals = [.init(table: SceneTable.node.rawValue, key: 4)]
      }
      if let write { change.scroll_positions = [.init(node: 1, axes: 2, left: 0, top: write)] }
      let bottom = change.nodes.last!.y + tail
      change.scroll_extents = [.init(node: 1, width: 0, height: bottom <= height ? 0 : bottom)]
      _ = try! list.apply(change)
    }
    render(1, reply: 300)
    let port = list.views[1] as! PlatformScroll
    let row = list.views[4]!
    func top() -> CGFloat { row.convert(CGPoint.zero, to: window).y }
    render(2, reply: 320)
    check(port.contentOffset.y == 0, "growth scrolled away from the start")
    // Only the last ten points of the reply's bottom padding are visible.
    port.contentOffset.y = 310
    list.reports.pending[1] = nil
    let start = top()
    render(3, reply: 340)
    check(top() == start, "reply growth moved the next row from \(start) to \(top())")
    let report = list.reports.pending[1]
    check(
      report?.offset == 330 && report?.interactive == false && report?.completed == false,
      "scrollTop did not follow the row quietly")
    render(4, reply: 360)
    check(top() == start, "a second update moved the reader")
    port.contentOffset.y = 375
    let partial = top()
    render(5, reply: 290)
    check(top() == partial, "reply shrinkage moved a partially visible row")
    render(6, reply: 290, tail: 560)
    check(top() == partial, "growth below the reader moved the row")
    render(7, reply: 310, tail: 560, height: 240)
    check(port.contentOffset.y == 305, "resizing the port applied a row correction")
    port.contentOffset.y = 320
    port.simulatesTracking = true
    render(8, reply: 330)
    check(port.contentOffset.y == 320, "row correction moved a tracked scroll")
    port.simulatesTracking = false
    port.maximumZoomScale = 2
    render(9, reply: 350)
    check(port.contentOffset.y == 320, "row correction moved a zoomable scroll")
    port.maximumZoomScale = 1
    port.contentInset.top = 12
    port.contentOffset.y = 348
    render(10, reply: 370)
    check(port.contentOffset.y == 368, "row correction lost the adjusted inset")
    render(11, reply: 390, tail: 80)
    check(port.contentOffset.y == 330, "row correction passed the new end")
    render(12, reply: 60, tail: 30)
    check(port.contentOffset.y == -12, "a list that fits kept its old offset")
    render(13, reply: 300)
    port.contentOffset.y = 310
    list.nextInset = 20
    render(14, reply: 320)
    check(port.contentOffset.y == 310, "changed insets lost precedence")
    list.nextInset = nil
    port.run()
    render(15, reply: 340)
    check(port.contentOffset.y == 310, "row correction interrupted reveal")
    port.cancelEndReveal()
    list.caretTarget = 355
    render(16, reply: 360)
    check(port.contentOffset.y == 355, "row correction displaced the caret")
    render(17, reply: 380, write: 400)
    check(port.contentOffset.y == 380, "explicit scroll lost precedence")
    list.caretTarget = nil
    render(18, reply: 400, replace: true)
    check(list.views[4] !== row && port.contentOffset.y == 400, "replacement lost the visible row")
    render(19, reply: 420)
    port.contentOffset.y = 390
    let padding = UIVisualEffectView()
    list.views[2]!.addSubview(padding)
    padding.contentView.addSubview(list.views[3]!)
    list.rowMaterials[2] = padding
    let glass = UIVisualEffectView()
    port.addSubview(glass)
    port.material = glass
    for id: UInt32 in [2, 4, 5] { glass.contentView.addSubview(list.views[id]!) }
    render(20, reply: 440)
    check(port.contentOffset.y == 410, "glass hid the reader")
    for id: UInt32 in [2, 4, 5] { port.addSubview(list.views[id]!) }
    port.material = nil
    padding.removeFromSuperview()
    list.rowMaterials[2] = nil
    let edge = EdgeRows()
    list.views[2]!.addSubview(edge)
    edge.addSubview(list.views[3]!)
    port.contentOffset.y = 415
    render(21, reply: 460)
    check(port.contentOffset.y == 435, "an extended row hid the reader")
    port.contentOffset.y = 450
    render(22, reply: 480, drop: true)
    check(port.contentOffset.y == 470, "removal lost the next visible row")
    port.contentOffset.y = 480
    list.session = Unmanaged.passUnretained(list).toOpaque()
    list.captureListRows(.init(node: 1, sequence: 1, input_epoch: 0, kind: 1, run: 1, total: 0))
    list.noteListPlacements([])
    render(23, reply: 500, drop: true)
    check(port.contentOffset.y == 480, "settled windowed list took a plain row correction")
  }

  private static func checkHiddenScroll(_ check: (Bool, String) -> Void) {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    window.isHidden = false
    list.snapshot = Snapshot()
    var revision: UInt64 = 0
    func render(hidden: Bool = false, rows: Float = 1000) {
      revision += 1
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: revision, whole: revision == 1 ? 1 : 0)
      change.children = [1, 2]
      // The layout gives nothing under `display: none` a box.
      let (width, height, content): (Float, Float, Float) = hidden ? (0, 0, 0) : (300, 200, rows)
      change.nodes = [
        ExactSceneNode(
          node: 1, flags: SceneFlag.scrolls, children_offset: 1, children_count: 1,
          width: width, height: height),
        // A row that is new each time leaves no reading position to restore.
        ExactSceneNode(
          node: 2, generation: UInt32(revision), kind: SceneKind.text.rawValue, width: width,
          height: content),
      ]
      change.scroll_extents = [.init(node: 1, width: 0, height: content)]
      _ = try! list.apply(change)
    }
    render()
    let port = list.views[1] as! PlatformScroll
    port.contentOffset.y = 600
    render(hidden: true)
    render()
    check(port.contentOffset.y == 600, "hiding a list lost its place")
    render(hidden: true)
    render(rows: 300)
    check(port.contentOffset.y == 100, "a list that lost rows while hidden is past its end")
  }

  private static func checkContainerRows(_ check: (Bool, String) -> Void) {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 669))
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    window.isHidden = false
    list.snapshot = Snapshot()
    let rows = Array(UInt32(100)..<614)
    func place(_ rev: UInt64, top: Float, left: Float, edit: Bool = false) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: rev, whole: rev == 1 ? 1 : 0, roots: 1)
      change.children = [2] + rows
      if rev == 1 {
        change.nodes.append(
          ExactSceneNode(
            node: 2, flags: SceneFlag.scrolls, children_offset: 1,
            children_count: UInt32(rows.count), width: 390, height: 669))
      }
      for (index, id) in rows.enumerated() {
        let label = id + 1000
        let children = id == 100 ? (edit ? [2000, label] : [label, 2000]) : [label]
        change.nodes.append(
          ExactSceneNode(
            node: id, children_offset: UInt32(change.children.count),
            children_count: UInt32(children.count), x: left, y: top + Float(index * 44),
            width: 306, height: 44))
        change.children += children
        if rev == 1 {
          change.nodes.append(
            ExactSceneNode(node: label, kind: SceneKind.text.rawValue, width: 240, height: 44))
        }
      }
      if rev == 1 {
        change.nodes.append(
          ExactSceneNode(node: 2000, flags: SceneFlag.pressable, width: 44, height: 44))
      }
      if edit {
        change.labels[101] = "Edited row"
        change.labels[1102] = "Edited caption"
      }
      list.updates.removeAll()
      _ = try! list.apply(change)
    }
    place(1, top: 106, left: 0)
    let port = list.views[2] as! UIScrollView
    let button = list.views[2000]!
    let last = list.views[1613]!
    let start = last.convert(CGPoint.zero, to: port)
    let hit = port.convert(CGPoint(x: 104, y: 102), to: list)
    check(list.hitTest(hit, with: nil) !== button, "button started in the top band")
    place(2, top: 98, left: 84)
    check(list.updates.isEmpty, "translation reconfigured \(list.updates.count) container rows")
    check(list.hitTest(hit, with: nil) === button, "nested button missed the translated hit")
    check(
      list.views[1613] === last
        && last.convert(CGPoint.zero, to: port) == CGPoint(x: start.x + 84, y: start.y - 8),
      "last caption lost its translation")
    port.contentOffset.y = 220
    place(3, top: 106, left: 0, edit: true)
    check(port.contentOffset.y == 220, "moving containers changed the reading position")
    check(list.updates == [100, 101, 1102], "child order, row and caption edits need updates")
    check(list.views[1102]?.accessibilityLabel == "Edited caption", "caption edit was lost")
    // A group can take its accessible name from a caption updated in the same move.
    list.snapshot?.nameSource[102] = 1102
    place(1, top: 106, left: 0)
    let group = list.views[102]!
    check(group.accessibilityLabel == "Row 1102", "missing group name")
    place(2, top: 98, left: 84, edit: true)
    check(group.accessibilityLabel == "Edited caption", "translated group kept a stale name")
    print("CONTAINER_ROWS_PASSED")
  }

  private static func checkMovedBoxes(_ check: (Bool, String) -> Void) {
    let field = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 669))
    field.snapshot = Snapshot()
    // Box 2 is not a scroller. Box 10 holds box 20, and the others hold nothing.
    func place(
      _ rev: UInt64, x: Float, width: Float = 10, flags: UInt32 = 0, gone: UInt64? = nil
    ) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: rev, whole: rev == 1 ? 1 : 0, roots: 1)
      change.children = [2, 20, 10, 11, 12, 13]
      if rev == 1 || gone != nil {
        let count: UInt32 = gone == nil ? 4 : 3
        change.nodes = [
          ExactSceneNode(
            node: 2, children_offset: 2, children_count: count, width: 390, height: 669)
        ]
      }
      if rev == 1 {
        change.nodes += [
          ExactSceneNode(node: 20, width: 4, height: 4),
          ExactSceneNode(node: 13, y: 60, width: 10, height: 10),
        ]
      }
      if let gone {
        change.removals = [ExactSceneRemoval(table: SceneTable.node.rawValue, key: gone)]
      }
      change.nodes += [
        ExactSceneNode(
          node: 10, children_offset: 1, children_count: 1, x: x, width: 10, height: 10),
        ExactSceneNode(node: 11, x: x, y: 20, width: 10, height: 10),
        ExactSceneNode(node: 12, flags: flags, x: x, y: 40, width: width, height: 10),
      ]
      field.updates.removeAll()
      _ = try! field.apply(change)
    }
    place(1, x: 0)
    place(2, x: 30)
    check(field.views[11]?.frame.minX == 30, "a moved box stayed behind")
    check(field.updates == [10], "a box that only moved was styled again")
    place(3, x: 45, gone: 13)
    check(field.updates == [2, 10], "a removal styled a box that only moved again")
    place(4, x: 60, width: 14)
    check(field.updates == [10, 12], "a resized box needs its style")
    place(5, x: 90, width: 14, flags: SceneFlag.disabled)
    check(field.updates == [10, 12], "a box with new flags needs an update")
    print("MOVED_BOXES_PASSED")
  }

  private static func checkFlatRows(_ check: (Bool, String) -> Void) {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 669))
    let list = SessionView(frame: window.bounds)
    window.addSubview(list)
    window.isHidden = false
    list.snapshot = Snapshot()
    let rows = Array(UInt32(100)..<614)
    // Insets can translate direct children without changing their content.
    func flatRows(
      _ top: Float, _ rev: UInt64, left: Float = 0, edited: Bool = false, clearLabel: Bool = false,
      narrow: Bool = false
    ) {
      let change = SceneRevision()
      change.header = ExactSceneHeader(revision: rev, whole: rev == 3 ? 1 : 0, roots: 1)
      change.children = [2] + rows
      if rev == 3 {
        change.nodes.append(
          ExactSceneNode(
            node: 2, flags: SceneFlag.scrolls,
            children_offset: 1, children_count: UInt32(rows.count), width: 390, height: 669))
      }
      for (index, id) in rows.enumerated() {
        change.nodes.append(
          ExactSceneNode(
            node: id,
            kind: index.isMultiple(of: 2) ? SceneKind.box.rawValue : SceneKind.text.rawValue,
            x: left, y: top + Float(index * 44), width: narrow && id == 101 ? 222 : 306,
            height: edited && index == 0 ? 48 : 44))
      }
      if edited {
        change.labels[101] = "Selected landmark"
        change.glyphNodes = [103]
      } else if clearLabel {
        change.removals = [ExactSceneRemoval(table: SceneTable.label.rawValue, key: 101)]
      }
      list.updates.removeAll()
      _ = try! list.apply(change)
    }
    flatRows(106, 3)
    let port = list.views[2] as! UIScrollView
    let label = list.views[101] as! UILabel
    check(type(of: label) == PlainTypographyLabel.self, "expected a plain label")
    let styled = list.views[103] as! PlatformLabel
    let original = label.convert(CGPoint.zero, to: list)
    let offset = port.contentOffset
    let hit = port.convert(CGPoint(x: 24, y: 102), to: list)
    check(list.hitTest(hit, with: nil) !== list.views[100], "flat row hit too high")
    flatRows(98, 4)
    check(
      list.views[101] === label && label.convert(CGPoint.zero, to: list).y == original.y - 8,
      "flat label stayed behind")
    check(list.views[103] === styled, "styled label was replaced")
    check(port.contentOffset == offset, "translation changed the native offset")
    check(list.hitTest(hit, with: nil) === list.views[100], "flat row missed moved hit")
    check(port.contentSize.height == 98 + CGFloat(rows.count * 44), "stale document extent")
    check(list.updates.isEmpty, "translation reconfigured \(list.updates.count) direct rows")
    // The side band can switch edges without changing the usable width.
    flatRows(98, 5, left: 84)
    let inside = port.convert(CGPoint(x: 88, y: 102), to: list)
    check(list.hitTest(hit, with: nil) !== list.views[100], "old side still hit the row")
    check(list.hitTest(inside, with: nil) === list.views[100], "shifted row missed the hit")
    check(
      label.convert(CGPoint.zero, to: list).x == original.x + 84,
      "plain label missed the side change")
    check(
      list.views[103] === styled && styled.frame.minX == 84, "styled label missed the side change")
    check(list.updates.isEmpty, "side change reconfigured \(list.updates.count) direct rows")
    port.contentOffset.y = 220
    flatRows(90, 6)
    check(port.contentOffset.y == 220, "diagonal move changed the reading position")
    check(
      list.views[rows.last!]!.frame.origin == CGPoint(x: 0, y: 90 + (rows.count - 1) * 44),
      "last label missed the diagonal move")
    check(list.updates.isEmpty, "diagonal move reconfigured \(list.updates.count) direct rows")
    flatRows(106, 7, left: 84, edited: true)
    check(list.updates == [100, 101, 103], "size, presentation and glyph changes must update")
    check(list.views[100]?.bounds.height == 48, "row resize lost")
    check(list.views[103] is GlyphLabel, "glyph data did not replace the styled label")
    flatRows(98, 8)
    check(list.updates == [100, 103], "resized box and specialized glyph view must update")
    check(label.accessibilityLabel == "Selected landmark", "label override lost while moving")
    flatRows(98, 9, left: 84, clearLabel: true)
    check(
      list.views[101] === label && label.isAccessibilityElement
        && label.text == "Row 101" && label.accessibilityLabel == label.text,
      "clearing a label must restore the same row’s accessible name")
    check(
      list.updates == [101, 103],
      "clearing one label reconfigured \(list.updates.count) direct rows")
    flatRows(98, 10, narrow: true)
    check(label.bounds.width == 222, "the narrower label kept its old width")
    check(list.updates == [101, 103], "the narrower label needs a content update")
    // The strip's height is inferred from its cards. Only the frame is pixel aligned.
    let gallery = SessionView(frame: window.bounds)
    let galleryScene = Snapshot()
    let strip = UIScrollView(frame: CGRect(x: 0, y: 0, width: 669, height: 550.0 / 3))
    gallery.views[7] = strip
    galleryScene.nodes[7] = .init(node: 7, width: 669, height: 183.390625)
    galleryScene.kids[7] = [8]
    for extra: Float in [0, 1] {
      galleryScene.nodes[8] = .init(node: 8, height: 183.390625 + extra)
      galleryScene.extent = .init(node: 7, width: 840, height: 0)
      var ids: Set<UInt32> = [7]
      gallery.syncScrollExtents(&ids, removals: [ExactSceneRemoval](), snapshot: galleryScene) {
        scroll, _, size in scroll.contentSize = size
      }
      let expected = extra == 0 ? strip.bounds.height : 184.390625
      check(strip.contentSize.height == expected, "strip gained travel from pixel alignment")
    }
    print("DIRECT_ROWS_PASSED")
  }
}

func usesScrollPadding(_: SessionView) -> Bool { false }

func exact_session_placed(
  _: UnsafeMutableRawPointer, _: UInt64, _: UInt32, _: UnsafePointer<ExactSceneTarget>,
  _: UInt32, _: UInt32, _: UInt32, _: Double, _: Double, _: Bool
) -> Bool { true }

@MainActor func exact_session_windowed_list(_ session: UnsafeMutableRawPointer, _ id: UInt32)
  -> Bool
{
  id == 1
}
