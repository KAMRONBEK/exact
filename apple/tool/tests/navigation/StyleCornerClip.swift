import Foundation
import UIKit

typealias SnapScrollBase = UIScrollView
typealias SceneScrollBase = SnapScroll
func gestureScrollAxes(_: UIScrollView) -> Int { 1 }
func reorderCredit(_: SessionView, _: UInt32) -> UIEdgeInsets { .zero }
struct ExactSceneScrollExtent {
  var report_axis: UInt32 = 0
  var height: Float = 0
  var scroll_events: UInt32 = 0
}
struct ExactSceneScrollPlacement {
  var node: UInt32 = 1, sequence: UInt32 = 1, kind: UInt32 = 1, input_epoch: UInt32 = 1,
    run: UInt32 = 1
  var total: Float
}
struct ExactSceneTarget {
  var revision: UInt64
  var node, generation: UInt32
}
func exact_session_placed(
  _: UnsafeMutableRawPointer, _: UInt64, _: UInt32, _: UnsafePointer<ExactSceneTarget>, _: UInt32,
  _: UInt32, _: UInt32, _: Double, _: Double, _: Bool
) -> Bool { true }
@MainActor func mainAxis(_ scroll: UIScrollView) -> (offset: Double, maximum: Double) {
  if listAcross(scroll) {
    return (scroll.contentOffset.x, scroll.contentSize.width - scroll.bounds.width)
  }
  return (scroll.contentOffset.y, scroll.contentSize.height - scroll.bounds.height)
}
@MainActor func listAcross(_ scroll: UIScrollView) -> Bool {
  (scroll as? CoastingList)?.across == true
}
final class CoastingList: SnapScroll {
  var across = false
  var touching = false
  override var isTracking: Bool { touching }
  var coasting = false
  override var isDecelerating: Bool { coasting }
}
func sceneString(_ text: String, _: UInt32, _: UInt32) -> String { text }
struct ExactSceneSnapPort {
  var node: UInt32 = 1, row_runs_offset: UInt32 = 0, row_runs_count: UInt32 = 0
  var axes: UInt32 = 1, mandatory: UInt32 = 1
  var padding_left: Float = 0, padding_top: Float = 0, padding_bottom: Float = 0,
    padding_right: Float = 0
}
struct ExactSceneSnapArea {
  var node: UInt32 = 0, owner: UInt32 = 1
  var stop_always: UInt32 = 1, x_align: UInt32 = 1, y_align: UInt32 = 0
  var x: Float = 0, y: Float = 1, width: Float = 118, height: Float = 78
}
typealias SceneControlBase = UIControl
typealias PlatformControl = SceneControl
enum SceneKind: UInt32 { case box, pressable }
func selectedViewType(_: SessionView, _: ExactSceneNode) -> UIView.Type? { SceneControlLabel.self }
extension SceneBox { func refreshScopedPaint(after _: UITraitCollection?) {} }
func isSceneScrollSurface(_ view: UIView) -> Bool { view is SceneScroll }
@MainActor func hasGlassRoom(_ scroll: SceneScroll?) -> Bool { scroll?.host?.glass == true }
func hasGestureBridge(_ view: UIView) -> Bool { false }
func argument(_: String) -> String? { nil }

struct ExactSceneEffect {
  var opacity: Float = 1
  var interactive: UInt32 = 1
  var disabled_styled: UInt32 = 0
}
struct ExactScenePaintOrder {
  var node: UInt32 = 0
  var rank: Int32 = 0
}
struct ExactSceneClipRect {
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
}
struct ExactSceneSlop {
  var top: Float = 0
  var left: Float = 0
  var bottom: Float = 0
  var right: Float = 0
}
struct ExactSceneTextColour {
  var node: UInt32 = 0
  var light: UInt32 = 0
  var dark: UInt32 = 0
}
struct ExactScenePaint {
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
  var top: Float = 0
  var right: Float = 0
  var bottom: Float = 0
  var left: Float = 0
  var top_light: UInt32 = 0
  var top_dark: UInt32 = 0
  var right_light: UInt32 = 0
  var right_dark: UInt32 = 0
  var bottom_light: UInt32 = 0
  var bottom_dark: UInt32 = 0
  var left_light: UInt32 = 0
  var left_dark: UInt32 = 0
  var top_left_x: Float = 0
  var top_left_y: Float = 0
  var top_right_x: Float = 0
  var top_right_y: Float = 0
  var bottom_right_x: Float = 0
  var bottom_right_y: Float = 0
  var bottom_left_x: Float = 0
  var bottom_left_y: Float = 0
}
enum SceneTable: UInt32 {
  case scrollpolicy, chrome, authored, snaparea, snapport, scrollextent, node
  case effect, paintorder, cliprect, slop, textcolour, paint, scrollplacement
}
enum SceneFlag {
  static let disabled: UInt32 = 1 << 2
  static let layoutRtl: UInt32 = 1 << 18
  static let scrollCompletion: UInt32 = 1 << 26
  static let fieldReadonly: UInt32 = 1 << 9
  static let pressable: UInt32 = 1 << 0
  static let scrolls: UInt32 = 1 << 3
  static let editable: UInt32 = 1 << 1
  static let stickyTopHeader: UInt32 = 1 << 30
}
struct ExactSceneNode {
  var kind = SceneKind.box.rawValue
  var generation: UInt32 = 1
  var node: UInt32
  var flags: UInt32
  var frame: CGRect
  var x: Float { Float(frame.minX) }
  var y: Float { Float(frame.minY) }
  var width: Float { Float(frame.width) }
  var height: Float { Float(frame.height) }
}
enum SceneRole { case none, list }
struct ExactInsetClip {
  var top, right, bottom, left: Float
  var percent: UInt32
}
func exact_snapshot_inset_clip(_ raw: Snapshot, _ id: UInt32) -> UnsafePointer<ExactInsetClip>? {
  id == 2 ? raw.inset : nil
}
final class Snapshot {
  var raw: Snapshot { self }
  var inset: UnsafePointer<ExactInsetClip>?
  var snapAreas = SnapAreas()
  var header = (session: UInt64(1), generation: UInt32(1), revision: UInt64(1))
  var port = ExactSceneSnapPort()
  var placement: ExactSceneScrollPlacement?
  func inert(_ id: UInt32) -> Bool { false }
  var routeChildren: [UInt32] = []
  var list: UInt32?
  func role(_ id: UInt32) -> SceneRole { id == list ? .list : .none }
  var policy: ExactSceneScrollPolicy?
  var nodes: [UInt32: ExactSceneNode] = [:]
  var clips: [UInt32: ExactSceneClipRect] = [:]
  var effects: [UInt32: ExactSceneEffect] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .effect: return effects[id] as? T
    case .paintorder: return id == 12 ? ExactScenePaintOrder(node: 12, rank: 1) as? T : nil
    case .snapport: return port as? T
    case .scrollextent:
      return ExactSceneScrollExtent(report_axis: port.axes, scroll_events: id == 1 ? 2 : 0) as? T
    case .scrollplacement: return placement as? T
    case .scrollpolicy: return policy as? T
    case .cliprect: return clips[id] as? T
    case .paint: return paints[id] as? T
    default: return nil
    }
  }
  func parent(_ id: UInt32) -> Int64 { id == 13 ? 12 : id == 2 ? 1 : -1 }
  var listChildren: [UInt32: [UInt32]] = [:]
  func children(_ id: UInt32) -> [UInt32] { id == 7 ? routeChildren : listChildren[id] ?? [] }
}
@MainActor func cornerCurveHook(_ host: SessionView, _ id: UInt32) -> CALayerCornerCurve {
  host.curve
}
final class SessionView: UIView {
  let session = UnsafeMutableRawPointer(bitPattern: 1)
  struct Report { var interactive = false }
  struct Reports {
    var pending = [UInt32: Report]()
    var skipped = Set<UInt32>()
    var applying = false
  }
  var reports = Reports()
  func take() { applyListPlacements(afterEmptyTake: true) }
  func sessionError() -> String { "unexpected refusal" }
  func refuse(_ message: String) { fatalError(message) }
  var reported: Double?
  func enqueueScroll(_ scroll: UIScrollView, allowQuiet: Bool, interactive: Bool) {
    reported = mainAxis(scroll).offset
  }
  func flushReports(finishedOnly: Bool = false) {}
  func readerScrolled(_ scroll: UIScrollView, from old: CGPoint, to current: CGPoint) {}
  func scrollViewDidEndDecelerating(_ scroll: UIScrollView) {}
  var entryByNode: [UInt32: UInt32] = [:]
  var viewport = CGSize.zero
  var viewportCover = false
  // Window fit
  func titleFrames(_ revision: Revision, whole: Bool = false) -> [UInt32] {
    var geometry: [UInt32] = []
    // Apply title frames
    return geometry
  }
  func mountTitle(_ object: UIView, _ target: UIView, _ rect: CGRect) -> CGRect {
    let id = UInt32(object.tag)
    var resolved = rect
    // Mount title frame
    return resolved
  }
  var snapEvents: [String] = []
  var glass = false
  var bar = ExactSceneChrome()
  func chrome(_ route: UInt32) -> ExactSceneChrome? { route == 7 ? bar : nil }
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: LayerPaint] = [:]
  var inkCache: [UInt64: UIColor] = [:]
  var curve = CALayerCornerCurve.circular
  var paintOrderNodes = Set<UInt32>()
  var snappedRoute: CGRect?
  var snappedPort: CGRect?
  weak var boxParent: UIView?
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    if id == 7, let snappedRoute { return (self, snappedRoute) }
    if id == 1, let snappedPort { return (self, snappedPort) }
    return snapshot?.node(id).map { (boxParent ?? self, $0.frame) }
  }
  func takePooledLayer() -> CALayer? { nil }
  func poolRemovedLayer(_ layer: CALayer) { layer.removeFromSuperlayer() }
  func frameLayer(_ layer: CALayer, _ rect: CGRect) { layer.frame = rect }
  func placeLayer(_ layer: CALayer, below: CALayer, in parent: CALayer) {
    parent.insertSublayer(layer, below: below)
  }
}

@MainActor func postSnapChange(
  _ host: SessionView, _: Snapshot, _: ExactSceneTarget, _ value: String
) -> Bool {
  host.snapEvents.append(value)
  return true
}

@main
@MainActor
struct StyleCornerClipMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func completedSnap() {
    let host = SessionView()
    let scene = host.snapshot!
    let scroll = CoastingList(frame: CGRect(x: 0, y: 0, width: 240, height: 90))
    scroll.contentSize = CGSize(width: 480, height: 90)
    host.views[1] = scroll
    let endOnly = SnapScroll(frame: scroll.frame)
    endOnly.contentSize = scroll.contentSize
    host.views[5] = endOnly
    for id: UInt32 in 1...7 {
      scene.nodes[id] = .init(
        node: id, flags: SceneFlag.scrollCompletion | SceneFlag.layoutRtl, frame: scroll.frame)
    }
    // The middle card's left margin extends past the last card at the clamped stop.
    let layout = Revision(
      snapports: [scene.port, .init(node: 5)],
      snapareas: [
        .init(node: 6, owner: 5, x: 0, width: 240),
        .init(node: 7, owner: 5, x: 240, width: 240),
        .init(node: 2, x_align: 3, x: 336, width: 144),
        .init(node: 3, x_align: 3, x: -12, width: 132),
        .init(node: 4, x_align: 3, x: 0, width: 60),
      ])
    noteSnapStarts(host, scene, Revision(snapports: [scene.port]))
    scroll.touching = true
    scene.snapAreas.apply(layout)
    scroll.contentOffset.x = 240
    noteSnapStarts(host, scene, Revision(snapareas: layout.snapareas))
    scroll.touching = false
    reportSnapChange(host, .init(revision: 1, node: 1, generation: 1))
    check(host.snapEvents.isEmpty, "first targets during tracking posted \(host.snapEvents)")
    scroll.contentOffset.x = 0
    endOnly.contentOffset.x = 240
    reportSnapChange(host, .init(revision: 1, node: 5, generation: 1))
    check(host.snapEvents.isEmpty, "scrollend alone posted \(host.snapEvents)")
    scroll.touching = true
    reportSnapChange(host, .init(revision: 1, node: 1, generation: 1))
    check(host.snapEvents == ["0,0,3,1"], "completed RTL snap reported \(host.snapEvents)")
    scroll.touching = false
    scroll.coasting = true
    scroll.snapSettle = (.zero, .zero)
    scroll.contentOffset.x = 240
    reportSnapChange(host, .init(revision: 1, node: 1, generation: 1))
    check(host.snapEvents.last == "0,0,2,1", "reported a projected stop at completion")
  }

  static func virtualSnap() {
    for (width, gap, prepended) in [(146, 8, 0), (96, 8, 3), (96, 16, 0)] {
      let host = SessionView()
      let scene = host.snapshot!
      let scroll = CoastingList(frame: CGRect(x: 0, y: 0, width: 390, height: 96))
      scroll.tag = 1
      scroll.contentSize = CGSize(width: 208000, height: 96)
      host.views[1] = scroll
      scene.nodes[1] = .init(node: 1, flags: SceneFlag.scrolls, frame: scroll.frame)
      if prepended == 0 { scene.placement = .init(total: 0) }
      let start = CGFloat(31 * 104)
      scroll.contentOffset.x = start
      scene.snapAreas.apply(
        Revision(
          snapports: [scene.port], utf8: prepended == 0 ? "1 0 0 -8 2000 104" : "",
          snapareas: [.init(node: 2, x: Float(start), width: 96)]))
      let stride = width + gap
      let position = CGFloat((31 + prepended) * stride)
      let delta = Revision(
        header: .init(whole: 0), snapports: [scene.port],
        utf8: prepended == 0 ? "1 0 0 -\(gap) 2000 \(stride)" : "",
        snapareas: [.init(node: 2, x: Float(position), width: Float(width))])
      let rests = SnapRests(host, scene, delta)
      scene.snapAreas.apply(delta)
      scene.placement = .init(total: Float(position - start))
      rests.restore(host, scene)
      check(scroll.contentOffset.x == start, "snap moved card 31 before list placement")
    }
    var strip = SnapAreas()
    let horizontal = ExactSceneSnapPort(axes: 1)
    strip.apply(Revision(snapports: [horizontal], utf8: "1 1 0 -8 2000 104"))
    let stop = strip.target(
      1, horizontal, CGPoint(x: 180000, y: 0),
      range: CGRect(x: 0, y: 0, width: 207602, height: 0),
      visible: CGRect(x: 0, y: 0, width: 390, height: 96),
      dragOrigin: CGPoint(x: 156000, y: 0), flick: CGPoint(x: 1, y: 0))
    check(stop.x == 156104, "a fling skipped the next unmounted card")
    let port = ExactSceneSnapPort(axes: 2)
    let visible = CGRect(x: 0, y: 0, width: 320, height: 200)
    let range = CGRect(x: 0, y: 0, width: 0, height: 19800)
    var list = SnapAreas()
    for mixed in [false, true] {
      for stop: UInt32 in [0, 1] {
        var eager = SnapAreas()
        var top: Float = 0
        var rows: [ExactSceneSnapArea] = []
        for i in 0..<200 {
          let height: Float = mixed && i == 100 ? 120 : mixed && i == 101 ? 80 : 100
          rows.append(
            .init(
              node: UInt32(i + 2), stop_always: stop, x_align: 0, y_align: 1, x: 0, y: top,
              height: height))
          top += height
        }
        eager.apply(Revision(snapareas: rows))
        let runs = mixed ? "100 100 1 120 1 80 98 100" : "200 100"
        list.apply(
          Revision(
            snapports: [port], utf8: "1 \(stop) 0 0 \(runs)", snapareas: Array(rows.prefix(6))))
        for (from, to) in [(0, 17240), (19800, 2010), (0, 20000), (0, 10110), (17200, 10110)] {
          func fling(_ areas: SnapAreas) -> CGFloat {
            areas.target(
              1, port, CGPoint(x: 0, y: to), range: range, visible: visible,
              dragOrigin: CGPoint(x: 0, y: from), flick: CGPoint(x: 0, y: to > from ? 1 : -1)
            ).y
          }
          check(fling(list) == fling(eager), "virtual list changed the stop")
        }
      }
    }
    list.list(1, "1 0 10 0 200 100")
    let bordered = list.target(
      1, port, CGPoint(x: 0, y: 17240), range: range, visible: visible.offsetBy(dx: 0, dy: 10))
    check(bordered.y == 17200, "border shifted the virtual row")
    list.list(1, "1 1 0 600 200 100")
    let oversized = list.target(
      1, port, CGPoint(x: 0, y: 17240), range: range, visible: visible,
      dragOrigin: CGPoint(x: 0, y: 2000))
    check(oversized.y == 2100, "oversized area skipped the first stop")
    for shift: Float? in [nil, 0, 20] {
      placedSnap(shift, landing: 17200)
      placedSnap(shift, landing: 19800)
    }
  }

  static func stripGesture() -> (SessionView, Snapshot, CoastingList) {
    let host = SessionView()
    let scene = host.snapshot!
    let scroll = CoastingList(frame: CGRect(x: 0, y: 0, width: 390, height: 96))
    scroll.across = true
    scroll.tag = 1
    scroll.contentSize = CGSize(width: 20000, height: 96)
    host.views[1] = scroll
    scene.nodes[1] = .init(node: 1, flags: SceneFlag.scrolls, frame: scroll.frame)
    host.beginListGesture(scroll)
    return (host, scene, scroll)
  }

  static func dragEditedStrip() {
    let (host, scene, scroll) = stripGesture()
    scroll.touching = true
    scroll.contentOffset.x = 210
    check(host.listMovement(scroll, true, false), "missed horizontal drag")
    let card = UIView(frame: CGRect(x: 200, y: 0, width: 100, height: 96))
    card.tag = 4
    host.views[4] = card
    scroll.addSubview(card)
    scene.listChildren = [1: [3, 2, 4], 4: [5]]
    scene.nodes[3] = .init(node: 3, flags: 0, frame: card.frame.offsetBy(dx: -200, dy: 0))
    scene.nodes[2] = .init(node: 2, flags: 0, frame: card.frame.offsetBy(dx: -100, dy: 0))
    scene.nodes[4] = .init(node: 4, flags: 0, frame: card.frame)
    host.reports.skipped = [1]
    host.reportLists(above: [2])
    check(host.reported == 210, "missed the image before the visible card")

    // Remove the first card as the image before the reader grows by 20 points.
    let request = ExactSceneScrollPlacement(total: -80)
    host.captureListRows(request)
    scene.placement = request
    scene.nodes[3] = nil
    scene.listChildren[1] = [2, 4]
    scene.nodes[2]?.frame = CGRect(x: 0, y: 0, width: 120, height: 96)
    scene.nodes[4]?.frame.origin.x = 120
    host.noteListPlacements([1])
    card.frame = scene.nodes[4]!.frame
    scroll.contentSize = host.listSize(scroll, 1, CGSize(width: 19920, height: 96))
    check(scroll.contentSize.width == 20000, "shrink clamped the drag")
    host.applyListPlacements(staging: true)
    check(
      card.frame.minX - scroll.contentOffset.x == -10 && card.frame.minY == 0,
      "edit moved the card under the finger")
    scroll.contentOffset.x = 50
    host.boundListDrag(scroll)
    check(scroll.contentOffset.x == 80, "drag exposed space before the first card")
    scroll.touching = false
    settleList(host, scroll)
    check(
      scroll.contentOffset == .zero && scroll.contentSize.width == 19920 && card.frame.minX == 120,
      "strip did not restore its range and rows")
  }

  static func snapEditedStrip() {
    let (host, scene, scroll) = stripGesture()
    scene.snapAreas.apply(
      Revision(
        snapports: [scene.port], utf8: "1 0 0 0 200 100", snapareas: [.init(node: 2, width: 100)]))
    beginSnapDrag(host, scroll)
    scroll.contentOffset.x = 120
    var target = CGPoint(x: 17240, y: 0)
    host.scrollViewWillEndDragging(
      scroll, withVelocity: CGPoint(x: 3, y: 0), targetContentOffset: &target)
    check(target.x == 17200, "wrong strip release stop")
    scroll.coasting = true
    scroll.contentOffset.x = 9900
    // A card behind the reader and one ahead each grow by ten points.
    let delta = Revision(
      header: .init(whole: 0), snapports: [scene.port],
      utf8: "1 0 0 0 1 110 99 100 1 110 99 100")
    let rests = SnapRests(host, scene, delta)
    scene.placement = .init(total: 10)
    scene.snapAreas.apply(delta)
    host.noteListPlacements([1])
    scroll.contentSize.width += 20
    host.applyListPlacements(staging: true)
    rests.restore(host, scene)
    check(scroll.contentOffset.x == 9900, "measurement interrupted the fling")
    check(snapRest(host, scene, 1)?.range.maxX == 19630, "snap range lost the translated end")
    scroll.contentOffset = target
    scroll.coasting = false
    settleList(host, scroll)
    check(scroll.contentOffset == CGPoint(x: 17220, y: 0), "strip missed the resized snap stop")
  }

  static func placedSnap(_ shift: Float?, landing: CGFloat) {
    let host = SessionView()
    let scene = host.snapshot!
    let scroll = CoastingList(frame: CGRect(x: 0, y: 0, width: 320, height: 200))
    scroll.tag = 1
    scroll.contentSize = CGSize(width: 320, height: 20000)
    host.views[1] = scroll
    scene.nodes[1] = .init(node: 1, flags: SceneFlag.scrolls, frame: scroll.frame)
    scene.port.axes = 2
    scene.snapAreas.apply(
      Revision(
        snapports: [scene.port], utf8: "1 0 0 0 200 100",
        snapareas: [.init(node: 2, x_align: 0, y_align: 1, y: 0, height: 100)]))
    host.beginListGesture(scroll)
    beginSnapDrag(host, scroll)
    var target = CGPoint(x: 0, y: landing + 40)
    host.scrollViewWillEndDragging(
      scroll, withVelocity: CGPoint(x: 0, y: 3), targetContentOffset: &target)
    check(target.y == landing, "wrong release stop")
    scroll.coasting = true
    scroll.contentOffset.y = shift == 20 ? 10200 : 9900
    scene.placement = shift.map { .init(total: $0) }
    let delta = Revision(
      header: .init(whole: 0), snapports: [scene.port], utf8: "1 0 0 0 100 100 1 120 99 100")
    let rests = SnapRests(host, scene, delta)
    scene.snapAreas.apply(delta)
    host.noteListPlacements([1])
    scroll.contentSize.height += 20
    host.applyListPlacements(staging: true)
    let before = scroll.contentOffset
    rests.restore(host, scene)
    check(scroll.contentOffset == before, "measurement interrupted deceleration")
    scroll.contentOffset = target
    scroll.coasting = false
    settleList(host, scroll)
    check(
      scroll.contentOffset.y == landing + 20,
      "placed list with shift \(String(describing: shift)) stopped at \(scroll.contentOffset.y) instead of \(landing + 20)"
    )
  }

  static func settleList(_ host: SessionView, _ scroll: UIScrollView) {
    host.resumeListPlacements(scroll)
    var finished = false
    DispatchQueue.main.async { finished = true }
    let deadline = Date(timeIntervalSinceNow: 5)
    while !finished && Date() < deadline { _ = RunLoop.main.run(mode: .default, before: deadline) }
    check(finished, "list rest did not run")
  }

  static func borderedScroll() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 150, height: 120))
    let scene = host.snapshot!
    let box = CGRect(x: 10, y: 10, width: 120, height: 80)
    let scroll = SceneScroll(frame: box)
    scroll.host = host
    scroll.tag = 1
    host.views[1] = scroll
    host.addSubview(scroll)
    scene.nodes[1] = ExactSceneNode(node: 1, flags: SceneFlag.scrolls, frame: box)
    scene.clips[1] = ExactSceneClipRect(x: 1, y: 1, width: 118, height: 78)
    let row = SceneControl(frame: CGRect(x: -1, y: 40, width: 120, height: 50))
    scroll.addSubview(row)
    for radius: Float in [16, 0] {
      scene.paints[1] = ExactScenePaint(
        top: 1, right: 1, bottom: 1, left: 1, top_left_x: radius, top_left_y: radius,
        top_right_x: radius, top_right_y: radius, bottom_right_x: radius, bottom_right_y: radius,
        bottom_left_x: radius, bottom_left_y: radius)
      host.style(1)
      scroll.frame = scrollBacking(scroll, box)
      check(scroll.frame == box.insetBy(dx: 1, dy: 1), "port missed its padding edge")
      for y: CGFloat in [40, 43, -42, 0] {
        scroll.contentOffset.y = y
        scroll.layoutIfNeeded()
        check(scroll.layer.mask == nil && !scroll.hasClipMask, "bordered scroll still moves a mask")
        check(
          scroll.clipsToBounds && scroll.layer.cornerRadius == max(0, CGFloat(radius) - 1),
          "scroll lost the inner radius")
        check(host.layers[1]?.frame == box, "border moved with the content")
        check(host.hitTest(CGPoint(x: 10.5, y: 40), with: nil) === scroll, "border lost its pan")
        if y >= 40 {
          check(host.hitTest(CGPoint(x: 40, y: 13), with: nil) === row, "visible row missed")
          check(
            (host.hitTest(CGPoint(x: 12, y: 12), with: nil) === row) == (radius == 0),
            "corner exposed the wrong hit target")
        }
      }
    }
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    window.isHidden = false
    defer { window.isHidden = true }
    scene.nodes[2] = .init(node: 2, flags: 0, frame: CGRect(x: 119, y: 1, width: 118, height: 78))
    scene.snapAreas.apply(
      Revision(snapareas: [
        .init(node: 3, x: 1), .init(node: 2, x: 119), .init(node: 4, x: 237),
      ]))
    scroll.contentSize = CGSize(width: 354, height: 78)
    host.revealElement([(0, 2)])
    check(scroll.contentOffset.x == 118, "border shifted reveal")
    var target = CGPoint(x: 130, y: 0)
    host.scrollViewWillEndDragging(scroll, withVelocity: .zero, targetContentOffset: &target)
    check(target.x == 118, "border shifted snap")
    for (origin, end) in [(-10, 236), (246, 0)] {
      scroll.snapDragOrigin = CGPoint(x: origin, y: 0)
      target = CGPoint(x: end, y: 0)
      host.scrollViewWillEndDragging(scroll, withVelocity: .zero, targetContentOffset: &target)
      check(target.x == 118, "elastic drag counted the starting edge as a stop")
    }
    beginSnapDrag(host, scroll)
    check(scroll.isPagingEnabled, "border disabled paging")
    scroll.bounds.size.width += 0.5
    check(scroll.layer.mask is CAShapeLayer, "resized border used the wrong bounds")
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil, "border kept the resize mask")
    // During a glass press, style can precede placement of the new size.
    host.glass = true
    scroll.bounds.size.height = 40
    scene.paints[1] = .init(
      top: 1, right: 1, bottom: 1, left: 1, top_left_x: 60, top_left_y: 60,
      top_right_x: 60, top_right_y: 60, bottom_right_x: 60, bottom_right_y: 60,
      bottom_left_x: 60, bottom_left_y: 60)
    host.style(1)
    let path = (scroll.layer.mask as? CAShapeLayer)?.path
    check(path?.contains(CGPoint(x: 8, y: 8)) == false, "glass clip used stale height")
    host.glass = false
    scene.clips[1]?.width = 117.75
    host.style(1)
    check(scrollBacking(scroll, box) == box && scroll.layer.mask != nil, "partial border expanded")
    scene.paints[1] = ExactScenePaint(top: 1.3333, right: 1.3333, bottom: 1.3333, left: 1.3333)
    scene.clips[1] = .init(x: 1.328125, y: 1.328125, width: 117.34375, height: 77.34375)
    host.style(1)
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil && scroll.bounds.width == 117.34375, "fractional border masked")
    scene.paints[1] = .init(top: 1, right: 1, bottom: 1, left: 1)
    scene.clips[1] = .init(x: 1, y: 1, width: 118, height: 78)
    scene.list = 1
    host.style(1)
    check(
      scrollBacking(scroll, box) == box && scroll.layer.mask is CAShapeLayer,
      "list lost the outer box")
    scene.list = nil
    scene.paints[1]?.top_left_x = 24
    scene.paints[1]?.top_left_y = 16
    host.style(1)
    check(
      scrollBacking(scroll, box) == box && scroll.layer.mask is CAShapeLayer,
      "elliptical corner lost its shape mask")
    scene.paints[1] = nil
    scene.nodes[1]?.frame.size.width = 120.25
    host.snappedPort = box
    scene.clips[1] = ExactSceneClipRect(width: 120.25, height: 80)
    host.style(1)
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil && scroll.layer.cornerRadius == 0, "snapped width added a mask")
    scene.paints[1] = ExactScenePaint(top_left_x: 16, top_left_y: 16)
    host.style(1)
    check(
      scroll.layer.mask == nil && scroll.layer.cornerRadius == 16, "snapped radius added a mask")
    scroll.bounds.size.height += 0.5
    check(scroll.layer.mask is CAShapeLayer, "stale height expanded the clip")
    scroll.frame = box
    scene.clips[1]?.width = 120
    host.style(1)
    check(scroll.layer.mask is CAShapeLayer, "partial clip expanded to the full width")
  }

  static func main() {
    completedSnap()
    for mounted in [false, true] {
      let frame = CGRect(x: 0, y: 0, width: 100, height: 100)
      let root = SceneBox(frame: frame)
      let host = SessionView(frame: frame)
      let wrapper = SceneBox(frame: frame)
      let front = SceneControl(frame: frame)
      let back = SceneControl(frame: frame)
      if mounted {
        host.views[12] = wrapper
        root.addSubview(wrapper)
      }
      (mounted ? wrapper : root).addSubview(front)
      root.addSubview(back)
      host.views[13] = front
      host.paintOrderNodes.insert(12)
      if mounted { host.applyPaintOrder(12, host.snapshot!) }
      host.applyPaintOrder(13, host.snapshot!)
      check((mounted ? wrapper : front).layer.zPosition == 1, "positioned wrapper")
      check(front.layer.zPosition == (mounted ? 0 : 1), "rank crossed a mounted parent")
      check(root.hitTest(CGPoint(x: 50, y: 50), with: nil) === front, "positioned hit")
    }
    virtualSnap()
    dragEditedStrip()
    snapEditedStrip()
    navigationList()
    borderedScroll()
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let s = host.snapshot!

    // 1. SceneScroll with uniform border-radius=20 and full-bounds ClipRect (no border):
    //    uses native cornerRadius=20 + clipsToBounds=true (zero CAShapeLayer mask overhead).
    let scroll = SceneScroll(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    scroll.host = host
    scroll.tag = 1
    host.views[1] = scroll
    host.addSubview(scroll)
    s.nodes[1] = ExactSceneNode(node: 1, flags: 0, frame: scroll.frame)
    s.clips[1] = ExactSceneClipRect(x: 0, y: 0, width: 120, height: 80)
    var uniformPaint = ExactScenePaint()
    uniformPaint.background_light = 0x153f_6aff
    uniformPaint.background_dark = 0x153f_6aff
    uniformPaint.top_left_x = 20
    uniformPaint.top_left_y = 20
    uniformPaint.top_right_x = 20
    uniformPaint.top_right_y = 20
    uniformPaint.bottom_right_x = 20
    uniformPaint.bottom_right_y = 20
    uniformPaint.bottom_left_x = 20
    uniformPaint.bottom_left_y = 20
    s.paints[1] = uniformPaint
    host.style(1)

    check(scroll.clipsToBounds == true, "rounded SceneScroll must have clipsToBounds=true")
    check(
      scroll.layer.cornerRadius == 20,
      "uniform rounded SceneScroll must apply cornerRadius=20; got \(scroll.layer.cornerRadius)"
    )
    check(
      scroll.layer.mask == nil,
      "uniform rounded SceneScroll should use native cornerRadius without CAShapeLayer mask")

    let label = SceneControlLabel(frame: .zero)
    host.clip(1, label)
    check(label.layer.mask?.frame == scroll.bounds, "label clip used its unplaced bounds")
    check(
      (label.layer.mask as? CAShapeLayer)?.path?.contains(CGPoint(x: 1, y: 1)) == false,
      "label lost its rounded corners before placement")

    // Removing paint clears cornerRadius back to 0 cleanly!
    s.paints[1] = nil
    host.style(1)
    check(
      scroll.layer.cornerRadius == 0,
      "removing paint must clear SceneScroll cornerRadius; got \(scroll.layer.cornerRadius)")

    // 2. SceneScroll with unequal per-corner radii (elliptical 24x12 + 0 on other corners):
    //    applies rounded CAShapeLayer mask whose path excludes the clipped outer corner (1, 1)!
    var elliptical = ExactScenePaint()
    elliptical.background_light = 0x153f_6aff
    elliptical.background_dark = 0x153f_6aff
    elliptical.top_left_x = 24
    elliptical.top_left_y = 16
    s.paints[1] = elliptical
    host.style(1)
    guard let scrollMask = scroll.layer.mask as? CAShapeLayer, let scrollPath = scrollMask.path
    else {
      check(false, "elliptical rounded SceneScroll must install a CAShapeLayer clip mask")
      return
    }
    check(
      !scrollPath.contains(CGPoint(x: 1, y: 1)),
      "elliptical rounded SceneScroll mask must exclude top-left outer corner (1,1)"
    )
    check(
      scrollPath.contains(CGPoint(x: 60, y: 40)),
      "elliptical rounded SceneScroll mask must include interior center (60,40)"
    )
    check(
      scrollPath.boundingBoxOfPath == CGRect(x: 0, y: 0, width: 120, height: 80),
      "rounded mask boundingBoxOfPath must still match ClipRect for SceneChecks; got \(scrollPath.boundingBoxOfPath)"
    )

    // The clip must agree with hit testing and development visibility before and after reuse.
    let box = SceneBox(frame: CGRect(x: 0, y: 100, width: 120, height: 80))
    box.host = host
    box.tag = 2
    host.views[2] = box
    host.addSubview(box)
    let childBtn = SceneControl(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    childBtn.tag = 3
    box.addSubview(childBtn)
    s.nodes[2] = ExactSceneNode(node: 2, flags: 0, frame: box.frame)
    s.clips[2] = ExactSceneClipRect(x: 0, y: 0, width: 120, height: 80)
    s.paints[2] = uniformPaint
    // The applier styles a box before assigning its first frame.
    let frame = box.frame
    box.frame = .zero
    host.style(2)
    box.frame = frame

    check(
      box.layer.mask == nil && box.layer.masksToBounds && box.layer.cornerRadius == 20,
      "rounded SceneBox kept a shape mask or lost its bounds clip"
    )
    check(
      box.hitTest(CGPoint(x: 1, y: 1), with: nil) == nil,
      "hitTest inside clipped rounded corner of SceneBox must return nil"
    )
    check(
      box.hitTest(CGPoint(x: 60, y: 40), with: nil) === childBtn,
      "hitTest inside rounded SceneBox interior must hit child control"
    )
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    window.isHidden = false
    defer { window.isHidden = true }
    let sample = UIView(frame: CGRect(x: 0, y: 0, width: 2, height: 2))
    box.addSubview(sample)
    check(visibleCentre(sample) == nil, "visible centre escaped the rounded corner")
    sample.center = CGPoint(x: 60, y: 40)
    check(visibleCentre(sample) != nil, "interior centre lost")
    let cover = CALayer()
    cover.frame = sample.frame
    cover.backgroundColor = UIColor.black.cgColor
    box.layer.addSublayer(cover)
    check(visibleCentre(sample) == nil, "later sibling left the centre visible")
    cover.zPosition = -1
    check(visibleCentre(sample) != nil, "lower sibling hid the centre")
    box.layer.insertSublayer(cover, below: sample.layer)
    cover.zPosition = 1
    check(visibleCentre(sample) == nil, "higher sibling left the centre visible")
    cover.removeFromSuperlayer()
    s.clips[2]?.width = 84
    host.style(2)
    sample.center = CGPoint(x: 100, y: 40)
    check(visibleCentre(sample) == nil, "shape mask let the centre through")
    s.clips[2] = nil
    host.style(2)
    sample.center = CGPoint(x: 1, y: 1)
    check(visibleCentre(sample) != nil, "removed clip still hides the corner")
    sample.removeFromSuperview()

    for vertical in [false, true] {
      var radii: Radii = [(90, 40), (0, 0), (0, 0), (0, 0)]
      if vertical { radii[0] = (40, 90) }
      let width: CGFloat = vertical ? 80 : 0
      let height: CGFloat = vertical ? 0 : 80
      let empty = roundedBoxPath(5, 7, width, height, radii, inset: true)
      check(
        empty.boundingBoxOfPath == CGRect(x: 5, y: 7, width: width, height: height),
        "empty inset lost its clip rectangle")
      let path = roundedBoxPath(10, 10, 80, 80, radii, inset: true)
      func filled(_ x: CGFloat, _ y: CGFloat) -> Bool {
        path.contains(vertical ? CGPoint(x: y, y: x) : CGPoint(x: x, y: y))
      }
      check(!filled(40, 18) && filled(40, 21), "inset corner changed centre")
      check(filled(89, 50) && !filled(91, 50), "inset crossed straight edge")
    }
    func pixels(_ layer: CALayer) -> [UInt8] {
      var data = [UInt8](repeating: 0, count: 80 * 80)
      data.withUnsafeMutableBytes { bytes in
        let ctx = CGContext(
          data: bytes.baseAddress, width: 80, height: 80, bitsPerComponent: 8, bytesPerRow: 80,
          space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)!
        ctx.scaleBy(x: 4, y: 4)
        ctx.translateBy(x: -4, y: -4)
        layer.render(in: ctx)
      }
      return data
    }
    let reference = CALayer()
    reference.frame = box.bounds
    let face = CALayer()
    face.backgroundColor = UIColor.white.cgColor
    face.frame = box.bounds.insetBy(dx: 4, dy: 4)
    face.cornerRadius = 16
    reference.addSublayer(face)
    face.cornerCurve = .circular
    let circle = pixels(reference)
    face.cornerCurve = .continuous
    let smooth = pixels(reference)
    let shoulder = circle.indices.filter { abs(Int(circle[$0]) - Int(smooth[$0])) > 200 }
    check(!shoulder.isEmpty, "native shoulder samples")
    childBtn.backgroundColor = .white
    var bordered = uniformPaint
    bordered.left = 4
    bordered.right = 4
    bordered.top = 4
    bordered.bottom = 4
    s.paints[2] = bordered
    for width: CGFloat in [120, 160] {
      box.frame.size.width = width
      s.nodes[2]?.frame = box.frame
      s.clips[2] = ExactSceneClipRect(x: 4, y: 4, width: Float(width - 8), height: 72)
      for curve in [CALayerCornerCurve.continuous, .circular] {
        host.curve = curve
        host.style(2)
        let actual = pixels(box.layer)
        let expected = curve == .continuous ? smooth : circle
        check(shoulder.allSatisfy { abs(Int(actual[$0]) - Int(expected[$0])) < 100 }, "shoulder")
        let inset = box.bounds.insetBy(dx: 4, dy: 4)
        let mask = box.layer.mask as? CAShapeLayer
        check(mask?.path?.boundingBoxOfPath == inset, "scene clip rectangle")
        if curve == .continuous {
          let face = mask?.sublayers?.first
          check(face?.cornerCurve == curve && face?.cornerRadius == 16, "inset curve")
          check(face?.frame == inset, "resized inset")
        }
        let leaf = ExactInsetClip(top: 0, right: 0, bottom: 0, left: 12, percent: 0)
        withUnsafePointer(to: leaf) {
          s.inset = $0
          host.style(2)
          check(
            !leafClipContains(box, CGPoint(x: 10, y: 40))
              && leafClipContains(box, CGPoint(x: width - 5, y: 40))
              && !leafClipContains(box, CGPoint(x: width - 3, y: 40)),
            "border and inset intersection")
          s.inset = nil
        }
        host.style(2)
        host.curve = curve == .continuous ? .circular : .continuous
        host.shapeCorners(2)
        let changed = pixels(box.layer)
        let target = curve == .continuous ? circle : smooth
        check(
          shoulder.allSatisfy { abs(Int(changed[$0]) - Int(target[$0])) < 100 },
          "shape-only update to \(host.curve)")
      }
    }
    s.paints[2] = ExactScenePaint(
      top: 4, right: 4, bottom: 4, left: 4, top_left_x: 4, top_left_y: 4)
    host.style(2)
    let square = box.layer.mask as? CAShapeLayer
    check(square?.fillColor != nil && square?.sublayers?.first == nil, "square inner corner")

    // A link around an image also receives its clip before its frame.
    host.views[3] = childBtn
    for width: CGFloat in [120, 196] {
      let size = CGSize(width: width, height: 80)
      let rect = CGRect(origin: .zero, size: size)
      s.nodes[3] = ExactSceneNode(node: 3, flags: SceneFlag.pressable, frame: rect)
      s.clips[3] = ExactSceneClipRect(width: Float(width), height: 80)
      s.paints[3] = uniformPaint
      if width == 120 { childBtn.frame = .zero }
      host.style(3)
      childBtn.frame = rect
      let mask = childBtn.layer.mask as? CAShapeLayer
      check(mask?.frame == rect, "control clip retained its previous bounds")
      check(mask?.path?.contains(CGPoint(x: 1, y: 1)) == false, "control lost its corner")
      check(mask?.path?.contains(CGPoint(x: width - 1, y: 40)) == true, "control lost its edge")
    }

    // 4. Plain SceneScroll with ClipRect and NO border-radius keeps zero masks & zero cornerRadius!
    let plainScroll = SceneScroll(frame: CGRect(x: 150, y: 0, width: 100, height: 48))
    plainScroll.host = host
    plainScroll.tag = 4
    host.views[4] = plainScroll
    host.addSubview(plainScroll)
    s.nodes[4] = ExactSceneNode(node: 4, flags: 0, frame: plainScroll.frame)
    s.clips[4] = ExactSceneClipRect(x: 0, y: 0, width: 100, height: 48)
    host.style(4)
    check(
      plainScroll.clipsToBounds && plainScroll.layer.mask == nil
        && plainScroll.layer.cornerRadius == 0,
      "unrounded SceneScroll must pay zero masks and zero cornerRadius"
    )

    print("STYLE_ROUNDED_CORNER_CLIP_PASSED")
    exit(0)
  }
}

extension UIViewController {
  var inPresentedSheet: Bool { modalPresentationStyle == .pageSheet }
}

private final class TitleLayoutBar: UINavigationBar {
  var requests = 0
  override func setNeedsLayout() {
    requests += 1
    super.setNeedsLayout()
  }
}

final class SceneContent: UIView {
  var top: CGFloat = 153
  var bottom: CGFloat = 34
  override var safeAreaInsets: UIEdgeInsets { .init(top: top, left: 0, bottom: bottom, right: 0) }
}

struct ExactSceneChrome {
  var node: UInt32 = 7
  var scroll: UInt32 = 11
  var header: UInt32 = 8
  var bar: UInt32 = 1
  var mode: UInt32 = 0
  var title_mode: UInt32 = 1
}
struct ExactSceneScrollPolicy {}
struct Revision {
  struct Header { var whole = 1 }
  var header = Header()
  var scroll_extents: [Change] = []
  var snapports: [ExactSceneSnapPort] = []
  var utf8 = ""
  var snapareas: [ExactSceneSnapArea] = []
  var nodes: [Change] = []
  var roles: [Change] = []
  var chrome: [ExactSceneChrome] = []
  var clips: [Change] = []
  var paints: [Change] = []
  var scroll_policies: [Change] = []
  var removals: [Removal] = []
  struct Change {
    var node: UInt32
    var flags: UInt32 = 0
  }
  struct Removal {
    var table: UInt32
    var key: UInt64
  }
}
extension StyleCornerClipMain {
  static func navigationList() {
    let parent = SceneContent(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    parent.tag = 7
    let host = SessionView(frame: parent.bounds)
    let scroll = SceneScroll()
    scroll.tag = 11
    host.views[11] = scroll
    parent.addSubview(scroll)
    func frames(_ revision: Revision) -> [UInt32] {
      host.titleFrames(revision)
    }
    check(frames(Revision(chrome: [host.bar])).isEmpty, "unchanged title moved the list")
    check(
      frames(Revision(chrome: [ExactSceneChrome(scroll: 12)])) == [11, 12],
      "changing the selected list missed a frame")
    check(
      frames(Revision(scroll_policies: [.init(node: 11)])) == [11],
      "policy edit missed the selected list")
    check(frames(Revision(clips: [.init(node: 11)])) == [11], "clip edit missed the selected list")
    check(frames(Revision(paints: [.init(node: 12)])).isEmpty, "unrelated paint moved the list")
    check(
      frames(Revision(removals: [.init(table: SceneTable.chrome.rawValue, key: 7)])) == [11],
      "removing navigation left the native list under the bar")
    let snapshot = host.snapshot!
    let frame = CGRect(x: 0, y: 153, width: 390, height: 657)
    snapshot.nodes[11] = ExactSceneNode(node: 11, flags: 0, frame: frame)
    snapshot.clips[11] = ExactSceneClipRect(width: 390, height: 657)
    func place(_ rect: CGRect) -> CGRect {
      scroll.frame = host.mountTitle(scroll, parent, rect)
      host.clip(11, scroll)
      return scroll.frame
    }
    let full = parent.bounds
    check(place(frame).minY == 0, "selected list stopped below the large title")
    check(scroll.frame == full, "list stopped above the home indicator")
    check(scroll.clipsToBounds && scroll.layer.mask == nil, "logical clip cut off the last rows")
    // UIKit expands the title before the scene with the shorter viewport arrives.
    snapshot.nodes[7] = ExactSceneNode(node: 7, flags: 0, frame: frame)
    host.viewport = frame.size
    parent.top = 172
    let expanding = frame.offsetBy(dx: 0, dy: 19)
    check(place(expanding) == full, "title expansion resized the scroll during a bounce")
    // A second resize can precede acknowledgement of the first scene.
    host.viewport.height -= 19
    parent.top += 12
    let pending = expanding.offsetBy(dx: 0, dy: 12)
    check(place(pending) == full, "pending resize interrupted the bounce")
    host.frame.size.height += 60
    check(place(pending) == full, "short outlet interrupted the bounce")
    host.frame = full
    snapshot.nodes[7] = nil
    host.viewport = .zero
    // Style can apply the new clip before the frame pass, which skips unchanged bounds.
    parent.top = 358.0 / 3
    snapshot.nodes[11]?.frame.size.height = 690.671875
    snapshot.clips[11]?.height = 690.671875
    host.clip(11, scroll)
    let between = CGRect(x: 0, y: parent.top, width: 390, height: 810 - parent.top)
    let moving = host.titleBacking(11, parent, between)
    check(moving == full, "pixel rounding interrupted the title transition")
    if moving != scroll.frame { scroll.frame = moving }
    check(scroll.layer.mask == nil && !scroll.hasClipMask, "retained bounds kept a short mask")
    // At 3x the origin and height arrive as separate pixel counts.
    parent.top = 460.0 / 3
    parent.bottom = 103.0 / 3
    let fractional = CGRect(x: 0, y: parent.top, width: 390, height: 1969.0 / 3)
    snapshot.nodes[11]?.frame.size.height = 656.328125
    snapshot.clips[11]?.height = 656.328125
    check(
      host.titleBacking(11, parent, fractional) == full,
      "fractional safe bottom interrupted the title transition")
    let gap = CGRect(x: 0, y: parent.top, width: 390, height: 656)
    snapshot.nodes[11]?.frame.size.height = 656
    snapshot.clips[11]?.height = 656
    check(
      host.titleBacking(11, parent, gap).maxY == gap.maxY,
      "authored bottom gap was removed")
    parent.bottom = 34
    parent.top = 101
    snapshot.nodes[11]?.frame.size.height = 709
    snapshot.clips[11]?.height = 709
    let small = CGRect(x: 0, y: 101, width: 390, height: 709)
    check(place(small) == full && scroll.layer.mask == nil, "collapse resized the native list")
    let short = CGRect(x: 0, y: 101, width: 390, height: 650)
    snapshot.nodes[11]?.frame.size.height = 650
    snapshot.clips[11]?.height = 650
    snapshot.nodes[7] = ExactSceneNode(node: 7, flags: 0, frame: short)
    check(place(short).maxY == short.maxY, "authored bottom gap was removed")
    snapshot.nodes[11]?.frame.size.height = 709
    snapshot.clips[11]?.height = 709
    snapshot.nodes[7]?.frame = small
    host.bar.scroll = 12
    check(place(small) == small, "unselected list moved under the bar")
    host.bar.scroll = 11
    host.bar.title_mode = 0
    check(place(small) == small, "inline list moved under the bar")
    host.bar.title_mode = 1
    host.bar.bar = 2
    check(place(small) == small, "hidden bar changed the list frame")
    host.bar.bar = 1
    host.bar.mode = 2
    check(place(small) == small, "transparent bar changed the list frame")
    host.bar.mode = 0
    host.viewportCover = true
    #if VIEWPORT
      check(place(small) == small, "covered list moved under the bar")
    #endif
    host.viewportCover = false
    snapshot.policy = ExactSceneScrollPolicy()
    check(place(small) == small, "authored scroll policy lost its frame")
    snapshot.policy = nil
    snapshot.clips[11]?.height = 300
    check(place(small) == small && scroll.layer.mask != nil, "partial clip was expanded")
    snapshot.clips[11]?.height = 709
    snapshot.paints[11] = ExactScenePaint(top_left_x: 12)
    check(place(small) == small, "rounded list lost its boundary")
    snapshot.paints[11] = nil
    let page = UIViewController()
    page.view = parent
    let nav = UINavigationController(navigationBarClass: TitleLayoutBar.self, toolbarClass: nil)
    nav.viewControllers = [page]
    let bar = nav.navigationBar as! TitleLayoutBar
    bar.prefersLargeTitles = true
    page.setContentScrollView(scroll, for: .top)
    _ = place(small)
    bar.requests = 0
    snapshot.policy = ExactSceneScrollPolicy()
    _ = place(small)
    check(bar.requests > 0, "moving below the title missed bar layout")
    snapshot.policy = nil
    page.modalPresentationStyle = .pageSheet
    check(place(small) == small, "sheet list moved outside the controller safe area")
    snapshot.list = 11
    for cover in [false, true] {
      host.viewportCover = cover
      check(place(small) == full, "sheet list tracked the collapsed safe top")
      parent.top = 153
      check(place(small.offsetBy(dx: 0, dy: 52)) == full, "sheet expansion resized the list")
      snapshot.nodes[11]?.frame = frame
      snapshot.clips[11]?.height = 657
      check(place(frame) == full, "sheet list tracked the expanded safe top")
      snapshot.nodes[11]?.frame = small
      snapshot.clips[11]?.height = 709
      parent.top = 101
      snapshot.policy = ExactSceneScrollPolicy()
      check(place(small) == small, "sheet ignored the authored scroll policy")
      snapshot.policy = nil
    }
    let box = SceneBox(frame: small)
    box.tag = 7
    host.views[7] = box
    parent.addSubview(box)
    box.addSubview(scroll)
    host.entryByNode[7] = 7
    snapshot.routeChildren = [8, 11]
    snapshot.nodes[7] = ExactSceneNode(node: 7, flags: 0, frame: small)
    snapshot.nodes[11]?.frame = box.bounds
    func mounted(_ extends: Bool, _ reason: String) {
      let list = CGRect(origin: .zero, size: small.size)
      box.frame = host.mountTitle(box, parent, host.snappedRoute ?? small)
      scroll.frame = host.mountTitle(scroll, box, list)
      host.clip(11, scroll)
      check(box.frame == (extends ? full : small) && scroll.frame == box.bounds, reason)
      check(!extends || scroll.layer.mask == nil, "sheet retained its short list mask")
    }
    mounted(true, "sheet route and its list moved with the title")
    parent.top = 153
    host.snappedRoute = small.offsetBy(dx: 0, dy: 52)
    mounted(true, "sheet expansion resized the painted route")
    parent.top = 101
    host.snappedRoute = small
    snapshot.nodes[7]?.frame.origin.y += 0.01
    mounted(true, "route and list used different pixel rounding")
    snapshot.nodes[7]?.frame = small
    host.snappedRoute = nil
    snapshot.routeChildren.append(12)
    mounted(false, "sheet moved a sibling under the bar")
    snapshot.routeChildren.removeLast()
    snapshot.policy = ExactSceneScrollPolicy()
    mounted(false, "sheet extended a list with authored insets")
    snapshot.policy = nil
    snapshot.clips[11]?.height = 300
    mounted(false, "sheet lost a partial list clip")
    snapshot.clips[11]?.height = 709
    check(
      Set(frames(Revision(scroll_policies: [.init(node: 11)]))) == [7, 11],
      "sheet policy did not move both views")
    check(
      Set(frames(Revision(nodes: [.init(node: 7)]))) == [7, 11],
      "sheet children did not update both views")
    snapshot.paints[7] = ExactScenePaint(top_left_x: 16)
    mounted(false, "sheet lost its rounded container")
    snapshot.paints[7] = nil
    snapshot.clips[7] = ExactSceneClipRect(width: 390, height: 300)
    mounted(false, "sheet lost its route clip")
    snapshot.clips[7] = nil
    mounted(true, "sheet did not return to native adjustment")
    check(frames(Revision()).isEmpty, "an idle sheet moved its list")
    check(
      Set(frames(Revision(chrome: [ExactSceneChrome(title_mode: 0)]))) == [7, 11],
      "hiding the large title left an extended route")
    check(
      Set(frames(Revision(roles: [.init(node: 11)]))) == [7, 11],
      "sheet list role missed its route")
    check(
      Set(frames(Revision(paints: [.init(node: 7)]))) == [7, 11],
      "changing route corners missed the list")
    page.modalPresentationStyle = .fullScreen
    #if VIEWPORT
      mounted(false, "covered page extended its route twice")
    #else
      mounted(true, "default window fit stopped extending the route")
    #endif
    host.viewportCover = false
    mounted(true, "pushed list moved with the title")
    check(
      Set(frames(Revision(nodes: [.init(node: 7)]))) == [7, 11],
      "pushed route did not update the list")
    check(
      Set(frames(Revision(nodes: [.init(node: 11, flags: SceneFlag.scrolls)]))) == [7, 11],
      "resized list did not update the pushed route")
    check(
      Set(frames(Revision(scroll_policies: [.init(node: 11)]))) == [7, 11],
      "pushed policy left the route behind")
    check(frames(Revision(nodes: [.init(node: 12)])).isEmpty, "unrelated row moved the route")
    snapshot.routeChildren.append(12)
    mounted(false, "pushed list moved a sibling under the bar")
    snapshot.routeChildren.removeLast()
    snapshot.list = nil
    scroll.refreshControl = UIRefreshControl()
    mounted(true, "painted page clipped the refresh control and stopped above the tab bar")
    snapshot.routeChildren.append(12)
    mounted(false, "refresh control moved a sibling under the bar")
    snapshot.routeChildren.removeLast()
    host.viewportCover = true
    parent.addSubview(scroll)
    snapshot.nodes[11]?.frame = small
    #if VIEWPORT
      check(place(small) == small, "covered full screen list extended twice")
    #endif
    host.viewportCover = false
    check(place(small) == full, "full screen list stopped below the large title")
    parent.top = 60
    check(place(small) == small, "authored gap was removed")
  }
}
