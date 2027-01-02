import AppKit

func sampleMacScrollTimeline(_: NSView?) {}
func macTimelineCreditChange(_: NSView, _: NSEdgeInsets) -> (() -> Void)? { nil }
let macosHasListStrip = true
let macosHasSnap = true

let macosHasVisualEffects = false
final class MacRowImages { var active = false }
final class SceneTextView: NSView {}
struct MacPointerTarget {
  let takesDrag = false
}
func macClippedRowImage(_ view: NSView) -> Bool { false }
final class SceneBoxView: NSView {
  var visits = 0
  override func hitTest(_ point: NSPoint) -> NSView? {
    visits += 1
    return super.hitTest(point)
  }
  var headerFace = MacHeaderFace()
  var childContainer: NSView?
  var isPressable = false, isFocusableNode = false, listensKey = false
  let pointerTarget = MacPointerTarget()
  let hitSlop = NSEdgeInsets()
}
let macCoreOffMain = true
typealias ExactSceneNode = (
  flags: UInt32, generation: UInt32, frame: CGRect, x: Float, y: Float, width: Float, height: Float
)
struct ExactScenePaint { var background_light: UInt32 = 0, background_dark: UInt32 = 0 }
struct ExactSceneScrollPlacement {
  var node, sequence, input_epoch, kind, run: UInt32
  var total: Float
}
enum MacBoxBorder {
  static func suppress<T: CALayer>(_ layer: T) -> T { layer }
}
func macViewIsDark(_ view: NSView) -> Bool { false }
struct PixelGrid {
  func snap(_ v: CGFloat) -> CGFloat { v.rounded() }
}
func appOuterShadowCarriers(_ host: SessionView, _ id: UInt32) -> [NSView] {
  host.shadows[id] ?? []
}
enum SceneFlag {
  static let stickyTopHeader: UInt32 = 1 << 30
  static let nativeHover: UInt32 = 1, disabled: UInt32 = 2, scrollCompletion: UInt32 = 4
  static let scrolls: UInt32 = 8
  static let layoutRtl: UInt32 = 1 << 18
}
final class Snapshot {
  var zoom: Float = 4
  var entries: [InspectorEntry] = []
  var header = (revision: UInt64(1), session: UInt64(1), generation: UInt32(1))
  var generation: UInt32 = 1
  /// Rows of a replayed scene have generations of their own.
  var generations: [UInt32: UInt32] = [:]
  var frames: [UInt32: CGRect] = [:]
  var parents: [UInt32: Int] = [:]
  var childIds: [UInt32: [UInt32]] = [:]
  func children(_ id: UInt32) -> [UInt32] { childIds[id] ?? [] }
  func firstChild(_ id: UInt32) -> UInt32? { children(id).first }
  func parent(_ id: UInt32) -> Int { parents[id] ?? -1 }
  /// Each row belongs to the node generation that published it: a new mount has its own planner.
  var placements: [UInt32: (generation: UInt32, row: ExactSceneScrollPlacement)] = [:]
  var refresh: ExactSceneRefresh?
  var groupInert = false
  var hidden: UInt32?
  var leftward: UInt32?
  var pin = (enabled: true, name: "Pin")
  func node(_ id: UInt32) -> ExactSceneNode? {
    let rect = frames[id] ?? .zero
    let (x, y) = (Float(rect.minX), Float(rect.minY))
    let (width, height) = (Float(rect.width), Float(rect.height))
    if id == 34 { return (SceneFlag.nativeHover, generation, rect, x, y, width, height) }
    if id == leftward { return (SceneFlag.layoutRtl, generation, rect, x, y, width, height) }
    if id == 24 { return (SceneFlag.scrolls, generation, rect, x, y, width, height) }
    return (
      id == 23 ? SceneFlag.stickyTopHeader : (id == 5 || id == 8 ? 0 : SceneFlag.scrollCompletion),
      generations[id] ?? generation, rect, x, y, width, height
    )
  }
  func place(_ id: UInt32) -> Int? { Int(id) }
}
func appListPlacementRow(_ snapshot: Snapshot?, _ id: UInt32) -> ExactSceneScrollPlacement? {
  snapshot?.row(id, .scrollplacement)
}
func appListRows(
  _ raw: UnsafeMutableRawPointer, _ id: UInt32, _ endSlack: UnsafeMutablePointer<Double>?
) -> Int {
  let host = Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue()
  endSlack?.pointee = host.endSlack
  return host.rowCount
}
struct AppEditorIdle {
  var inputs = 0
  mutating func activity() { inputs += 1 }
}
final class MacRestingCursor { func wake() {} }
final class SessionView: NSView {
  let restingCursor = MacRestingCursor()
  var pageZoom = MacPageZoom()
  override var isFlipped: Bool { true }
  var scrollActivity: [Bool] = []
  var reportInteractive = false
  var reportModes: [Bool] = []
  let routeOwners = TestRouteOwners()
  var full = false
  var rowCount = 0
  var endSlack = 0.0
  /// Core's keyed displacement of list 8, published as its placement request. Each node
  /// generation starts a run from the shift at its first edit.
  var anchorShift = 0.0 {
    didSet {
      if shiftGeneration != snapshot?.generation {
        (shiftGeneration, shiftBase, run) = (snapshot?.generation, oldValue, run + 1)
      }
      publish(8, kind: 1, total: anchorShift - shiftBase)
    }
  }
  var shiftGeneration: UInt32?
  var shiftBase = 0.0
  var run: UInt32 = 0
  var sequence: UInt32 = 0
  var placed: [MacPlaced] = []
  /// The worker queue has no slot for a placement answer or notice.
  var placedFull = false
  /// Answers and reports in the order the session received them.
  var wire: [String] = []
  /// A replay prints them as they are sent.
  var replaying = false
  var editorIdle = AppEditorIdle()
  var rowRecycleAllowed = false
  var scrollReportsStorage: AnyObject?
  var deferredWrites = MacDeferredWrites()
  let restingCursor = (wake: {}, rests: false)
  var swipePresentation = MacSwipe.Presentation()
  let scrollGeometry = RecordingScrollGeometry()
  var hoverPath: [ExactSceneTarget] = []
  var snapshot: Snapshot? = Snapshot()
  var testWindow: NSWindow?
  override var window: NSWindow? { super.window ?? testWindow }
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  var views: [UInt32: NSView] = [:]
  var shadows: [UInt32: [NSView]] = [:]
  func placement(_ id: UInt32, in snapshot: Snapshot) -> (NSView, CGRect, CGPoint, PixelGrid) {
    (views[id]!, snapshot.frames[id] ?? .zero, .zero, PixelGrid())
  }
  var ends: [Double] = []
  var changes: [Double] = []
  var lastStrip: (Double, Double)?
  static func sortMacSubviews(_ parent: NSView, _ desired: [NSView]) {}
  var onTake: (() -> Void)?
  func take() { onTake?() }
  func refreshPointerTarget() {}
}

func macInputWindow(_ host: SessionView) -> NSWindow? { host.window }

func snapMacScrollTarget(_ host: SessionView, _ id: UInt32, _ view: NSView, _ point: CGPoint)
  -> CGPoint
{
  CGPoint(x: 0, y: 100)
}
struct MacSnapSwipe {
  init() {}
  init(_ scroll: NSView) {}
  mutating func move(to offset: CGPoint) {}
}
func glideToStop(_ scroll: NSView) -> Double? { nil }

// These scroll views have no mounted route changing its safe area.
struct TestRouteOwners {
  func topInsetChanged(_ id: UInt32) -> Bool { false }
}

extension SessionView {
  var geometryObservers: SessionView { self }
  func moved(_ host: SessionView, _ root: UInt32) {}
}

extension Snapshot {
  func childCount(_ id: UInt32) -> Int { children(id).count }
}

func queryAppScrollQuiet(
  _ raw: UnsafeMutableRawPointer, _ id: UInt32, _ lo: inout Double, _ hi: inout Double
) -> Bool {
  if id == 5 { return false }
  lo = -.infinity
  hi = .infinity
  return true
}
func postAppScrolled(
  _ raw: UnsafeMutableRawPointer, _ identity: UInt64, _ generation: UInt32,
  _ target: inout ExactSceneTarget, _ offset: Double, _ maximum: Double, _ completed: Bool
) -> Bool {
  let host = Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue()
  if host.full { return false }
  if host.replaying {
    print("scroll", offset, maximum, host.reportInteractive ? 1 : 0, completed ? 1 : 0)
    return true
  }
  host.reportModes.append(host.reportInteractive)
  host.wire.append("report \(target.node)")
  if target.node == 33 { host.lastStrip = (offset, maximum) }
  if target.node == 5 || target.node == 8 { host.changes.append(offset) }
  if completed { host.ends.append(offset) }
  return true
}
func setAppScrollInteractive(_ raw: UnsafeMutableRawPointer, _ active: Bool) {
  Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue().reportInteractive = active
}
func setAppScrollActive(_ raw: UnsafeMutableRawPointer, _ active: Bool) {
  Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue().scrollActivity.append(active)
}

protocol MacAccessibilityLeaf: AnyObject { var axHidden: Bool { get set } }

extension MacWheelState {
  var pendingBeganDecision: Bool { unsentBegan != nil }
  var momentumChained: Bool { parentIncarnation != nil }
  fileprivate var latchedToSelf: Bool { dragging && !momentumChained }
}

@MainActor final class RecordingScrollGeometry {
  var pending: Set<UInt32> = []
  var fields: UInt8 = 1
  func schedule(_ host: SessionView, node: UInt32, fields: UInt8 = .max) {
    if self.fields & fields != 0 { pending.insert(node) }
  }
}

enum ScrollPositionWrites {
  @MainActor static func move(_ scroll: SceneScrollView, _ axes: UInt32, smooth: Bool) {
    scroll.host?.changes.append(Double(axes))
    scroll.moveClip(to: CGPoint(x: 0, y: 500))
  }
}

extension SessionView {
  /// Publish a placement request for `node`, as core's scene table carries it. Without an
  /// epoch it follows every gesture the host began.
  func publish(_ node: UInt32, kind: UInt32, total: Double = 0, epoch: UInt32 = .max) {
    guard let snapshot else { return }
    sequence += 1
    let row = ExactSceneScrollPlacement(
      node: node, sequence: sequence, input_epoch: epoch, kind: kind, run: kind == 1 ? run : 0,
      total: Float(total))
    snapshot.placements[node] = (snapshot.generation, row)
  }
}

// The session records each answer and gesture notice as the host sends it.
func appListPlaced(
  _ raw: UnsafeMutableRawPointer, _ identity: UInt64, _ generation: UInt32,
  _ target: UnsafePointer<ExactSceneTarget>, _ sequence: UInt32, _ epoch: UInt32, _ run: UInt32,
  _ applied: Double, _ offset: Double, _ cancelled: Bool
) -> Bool {
  let host = Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue()
  if host.placedFull { return false }
  if host.replaying {
    print("ack", sequence, epoch, run, applied, offset, cancelled ? 1 : 0)
    return true
  }
  host.wire.append("placed \(sequence)")
  host.placed.append(
    MacPlaced(
      node: target.pointee.node, sequence: sequence, epoch: epoch, run: run, applied: applied,
      offset: offset, cancelled: cancelled))
  return true
}
struct MacPlaced: Equatable {
  let node, sequence, epoch, run: UInt32
  let applied, offset: Double
  let cancelled: Bool
}

enum ScenePresentation: UInt32 { case inspector = 1 }
struct ExactSceneChrome { let scroll: UInt32 }
struct ExactContentOwnerId { let node, generation: UInt32 }
struct InspectorEntry {
  var node: UInt32 = 1, presentation = ScenePresentation.inspector.rawValue, modal_group: UInt32 = 0
  var visit: UInt64 = 1
}

struct ExactSceneTarget {
  let revision: UInt64, node: UInt32, generation: UInt32
}
enum SceneNativeEvent: UInt32 {
  case toggle
  case hoverenter = 7
  case hoverleave = 8
  case refresh = 28
  case revealend = 61
}
struct HoverEffect { var interactive: UInt32 = 1 }
func snapshotEffectRow(_ s: Snapshot, _ id: UInt32) -> HoverEffect? { nil }
@MainActor func hearMacReader(_ host: SessionView?) {}
@MainActor func macScrollDocumentNode(_ v: NSView) -> UInt32? {
  (v as? FlippedDocumentView)?.scrollOwner?.nodeId
}
@MainActor func macScrollDocumentContainer(_ view: NSView) -> NSView? {
  (view as? SceneScrollView)?.flippedDoc
}
struct MacHoverRun { let element: UInt32 }
func macHoverRun(_: NSView, _: NSPoint) -> MacHoverRun? { nil }
func macHoverControlNode(_ view: NSView) -> UInt32? { nil }
func macReadingOrder(_: SessionView?, _ sorted: [NSAccessibilityElementProtocol]?)
  -> [NSAccessibilityElementProtocol]?
{ sorted }
@MainActor func macScrollIsLive(_ v: NSView) -> Bool {
  (v as? SceneScrollView)?.isLiveScrolling == true
}
enum SceneTable { case paint, scrollplacement, chrome, refresh, site }
struct ExactSceneRefresh { let flags: UInt32 }

extension SessionView {
  var retired: Bool { false }
}

struct ExactSceneSite {
  let grouped_edges: UInt32 = 256 | 512 | (1 << 11)
}
extension Snapshot {
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .site && (id == 56 || id == 61) { return ExactSceneSite() as? T }
    if table == .refresh { return refresh as? T }
    if table == .chrome { return ExactSceneChrome(scroll: 8) as? T }
    guard table == .scrollplacement, let held = placements[id], held.generation == generation
    else { return nil }
    return held.row as? T
  }
  func name(_ id: UInt32) -> String { [57: pin.name, 59: "Delete", 60: "Reset"][id] ?? "" }
  func inert(_ id: UInt32) -> Bool { groupInert }
  func displayNone(_ id: UInt32) -> Bool { id == hidden }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    !groupInert && generation == self.generation && (id != 57 || pin.enabled)
  }
}
extension SessionView {
  var pointerRoot: NSView { testWindow?.contentView ?? self }
  func performAccessiblePress(_ id: UInt32) -> Bool {
    changes.append(Double(id))
    return true
  }
}

final class SceneLinkTextView: NSView { let textView = NSView() }
func zoomMacPresentations(_ host: SessionView) {}
extension SessionView {
  func presentRefusal(_ reason: String) { preconditionFailure(reason) }
}

@MainActor func postAppNativeEvent(
  _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ kind: UInt32, _ value: String,
  _ scene: Snapshot
) -> Bool {
  guard kind == SceneNativeEvent.refresh.rawValue else { return false }
  let host = Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue()
  precondition(scene === host.snapshot && target.revision == scene.header.revision)
  precondition(target.node == 55 && target.generation == scene.generation)
  precondition(kind == SceneNativeEvent.refresh.rawValue && value.isEmpty)
  host.changes.append(1)
  return true
}
