typealias PlatformBox = UIView

enum SceneTable: UInt32 {
  case paint = 1
  case effect = 2
  case transform = 3
  case pressfeedback = 4
  case keyframeanim = 5
  case gesture = 6
  case scrolledge = 7
}

enum SceneFlag { static let pressable: UInt32 = 1 }

struct ExactSceneNode {
  var flags: UInt32 = 0
  var node: UInt32
  var generation: UInt32
  var x: Float = 0
  var y: Float = 0
  var width: Float
  var height: Float
}

// The probe supplies resolved colors, as in a host without platform fills.
func applyPlatformFill(_: SessionView, _: Snapshot?, _: UInt32, _: inout ExactScenePaint) {}

struct ExactScenePaint {
  var node: UInt32 = 0
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
  var top: Float = 0
  var top_light: UInt32 = 0
  var top_dark: UInt32 = 0
  var right: Float = 0
  var right_light: UInt32 = 0
  var right_dark: UInt32 = 0
  var bottom: Float = 0
  var bottom_light: UInt32 = 0
  var bottom_dark: UInt32 = 0
  var left: Float = 0
  var left_light: UInt32 = 0
  var left_dark: UInt32 = 0
}

struct ExactSceneScrollEdge {
  var effect: UInt32 = 0
  var soft: UInt32 = 0
  var hard: UInt32 = 0
  var hidden: UInt32 = 0
}

struct ExactSceneEffect {
  var node: UInt32
  var opacity: Float
}

struct ExactSceneTransform {
  var node: UInt32
  var tx: Float
  var ty: Float
  var tx_pct: Float
  var ty_pct: Float
  var tz: Float
  var scale: Float = 1
  var scale_y: Float = 1
  var angle: Float = 0
  var axis_x: Float = 0
  var axis_y: Float = 0
  var axis_z: Float = 1
  var transitions: UInt32 = 0
  var touch_action: UInt32 = 0
  var continuous: UInt32 = 0
  var rotate_timing = ExactSceneTransitionTiming()
  var scale_timing = ExactSceneTransitionTiming()
  var translate_timing = ExactSceneTransitionTiming()
  var opacity_timing = ExactSceneTransitionTiming()
  var height_timing = ExactSceneTransitionTiming()
  var layout_timing = ExactSceneTransitionTiming()
  var background_timing = ExactSceneTransitionTiming()
  var has_list: UInt32 = 0
  var matrix: (Float, Float, Float, Float, Float, Float) = (1, 0, 0, 1, 0, 0)
  var pivot_x: Float = 0
  var pivot_y: Float = 0
}
extension ExactSceneTransform {
  init() { self.init(node: 0, tx: 0, ty: 0, tx_pct: 0, ty_pct: 0, tz: 0) }
}

struct ExactSceneGesture {
  var target_depth: UInt32 = 0
  var tx: Float = 0
  var ty: Float = 0
  var scale: Float = 1
  var rotate: Float = 0
}

struct ExactScenePressFeedback {
  var node: UInt32
  var opacity: Float
  var scale: Float
  var bg_light: UInt32
  var bg_dark: UInt32
  var flags: UInt32
}

struct ExactSceneKeyframeAnim {
  var node: UInt32
  var flags: UInt32
  var start: UInt32 = 0
}

func hostNow() -> Double { Double(clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)) / 1_000_000 }

@MainActor func animationClockOrigin(_ view: SessionView) -> Double { view.clockOrigin }

struct ExactSceneRemoval {
  var key: UInt64
  var table: UInt32
}

protocol SceneRevision {
  var transforms: [ExactSceneTransform] { get }
  var removals: [ExactSceneRemoval] { get }
}

struct MockRevision: SceneRevision {
  var transforms: [ExactSceneTransform] = []
  var removals: [ExactSceneRemoval] = []
}

func suppressLayerActions(_ layer: CALayer) {
  layer.actions = [
    "position": NSNull(),
    "bounds": NSNull(),
    "transform": NSNull(),
    "backgroundColor": NSNull(),
    "opacity": NSNull(),
  ]
}

func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = read(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

@MainActor
struct ExactSceneEntry {
  var node, visit, modal_group, presentation: UInt32
}

enum ScenePresentation: UInt32 { case sheet, fullscreen, push }
typealias Revision = MockRevision
func routeMotionChanged(_: Revision) -> Bool { true }
func routeMotionWire(_ scene: Snapshot, _ node: UInt32) -> String { scene.routes[node] ?? "" }

extension UINavigationItem {
  var allowsPopGesture: Bool { !hidesBackButton }
}

final class Snapshot {
  var entries: [ExactSceneEntry] = []
  var routes: [UInt32: String] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  var parents: [UInt32: Int64] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  var effects: [UInt32: ExactSceneEffect] = [:]
  var transforms: [UInt32: ExactSceneTransform] = [:]
  var edges: [UInt32: ExactSceneScrollEdge] = [:]
  var gestures: [UInt32: ExactSceneGesture] = [:]
  var pressFeedback: [UInt32: ExactScenePressFeedback] = [:]
  var keyframeAnims: [UInt32: ExactSceneKeyframeAnim] = [:]
  var listWires: [UInt32: [UInt8]] = [:]
  var keyframeWires: [UInt32: [UInt8]] = [:]

  var raw: UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(self).toOpaque())
  }

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func parent(_ id: UInt32) -> Int64 { parents[id] ?? -1 }

  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .paint: return paints[id] as? T
    case .effect: return effects[id] as? T
    case .transform: return transforms[id] as? T
    case .scrolledge: return edges[id] as? T
    case .gesture: return gestures[id] as? T
    case .pressfeedback: return pressFeedback[id] as? T
    case .keyframeanim: return keyframeAnims[id] as? T
    }
  }
}

@MainActor
func exact_snapshot_side_text(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ node: UInt64, _ count: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>? {
  guard let raw else {
    count?.pointee = 0
    return nil
  }
  let snap = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  let wires = table == SceneTable.transform.rawValue ? snap.listWires : snap.keyframeWires
  guard let bytes = wires[UInt32(node)], !bytes.isEmpty else {
    count?.pointee = 0
    return nil
  }
  count?.pointee = bytes.count
  return bytes.withUnsafeBufferPointer { $0.baseAddress }
}

// A detached page can queue property animations outside the layer's live
// animation dictionary. Only the last submission for each key will replay.
final class DeferredLayer: CALayer {
  var queued: [String: CAPropertyAnimation] = [:]
  override func add(_ animation: CAAnimation, forKey key: String?) {
    if let key, key.hasPrefix("exact.keyframe."), let track = animation as? CAPropertyAnimation {
      queued[key] = track
      if track is CABasicAnimation { super.add(animation, forKey: key) }
    } else {
      super.add(animation, forKey: key)
    }
  }
}

final class DeferredView: UIView {
  override class var layerClass: AnyClass { DeferredLayer.self }
}

@MainActor func reorderCredit(_ host: SessionView, _: UInt32) -> UIEdgeInsets { host.credit }

@MainActor func scrollsLeft(_ host: SessionView, _ id: UInt32) -> Bool { host.leftward == id }
@MainActor func skipsTransitions(_ host: SessionView) -> Bool { host.still }

@MainActor
final class SessionView: UIView, UIScrollViewDelegate {
  func scrollViewDidScroll(_ scroll: UIScrollView) {
    scrollTimelineMotionHook(self, UInt32(clamping: scroll.tag), scroll)
  }
  var session: SessionView? { self }
  var exitTime = 0.0
  var exitPresentation: (CALayer) -> CALayer? = { $0.presentation() }
  var clockOrigin = hostNow() - 4_294_967_296
  var snapshot: Snapshot?
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var controllers: [UInt32: UIViewController] = [:]
  var leftward: UInt32?
  var still = false
  var credit = UIEdgeInsets.zero
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: (ExactScenePaint, CGSize, Int)] = [:]
  var departingLayers: Set<CALayer> = []
  var shadowTransforms: [UInt32: CATransform3D] = [:]
  var outerShadows: [UInt32: [CALayer]] = [:]
  fileprivate var gesture: GestureProbe?
  var activateCount = 0

  @objc func onActivate(_ sender: UIControl) {
    activateCount += 1
  }
}

struct ExactSceneTransitionTiming {
  var curve: UInt32 = 0
  var duration: Float = 0
  var delay: Float = 0
  var mass: Float = 1
  var stiffness: Float = 100
  var damping: Float = 10
  var x1: Float = 0
  var y1: Float = 0
  var x2: Float = 1
  var y2: Float = 1
}

extension SceneRevision {
  var nodes: [ExactSceneNode] { [] }
  var positions: [ExactSceneTransform] { [] }
  var children: [UInt32] { [] }
}
extension ExactSceneNode {
  var children_offset: UInt32 { 0 }
  var children_count: UInt32 { 0 }
}
extension SceneFlag { static let scrolls: UInt32 = 2 }
extension Snapshot {
  enum Role { case listitem }
  enum Tier { case view }
  func role(_ id: UInt32) -> Role? { nil }
  func children(_ id: UInt32) -> [UInt32] { [] }
  func tier(_ node: ExactSceneNode) -> Tier { .view }
}
extension SessionView {
  func shapeCorners(_ id: UInt32) {}
  func independentPaint(_ id: UInt32) -> CALayer? { layers[id] }
}
func reapplyMotionTransformsHook(_: SessionView, _: SceneRevision) {}
func hasInnerScroll(_: UIView?, _: UIView?, _: UInt32) -> Bool { false }
@MainActor func makePolicyPan(_: UInt32, in: SessionView, node: UInt32) -> ScrollPolicyPan {
  ScrollPolicyPan(target: nil, action: nil)
}
extension CALayer { func followSize(of layer: CALayer) {} }
