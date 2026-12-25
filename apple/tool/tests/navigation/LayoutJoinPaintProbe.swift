import Foundation
import QuartzCore
import UIKit

typealias SceneScrollBase = UIScrollView
typealias SceneControlBase = UIControl
extension SceneBox { func refreshScopedPaint(after _: UITraitCollection?) {} }
func isSceneScrollSurface(_ view: UIView) -> Bool { view is SceneScroll }
func hasGestureBridge(_ view: UIView) -> Bool { false }
func argument(_: String) -> String? { nil }

enum SceneTable: UInt32 {
  case scrollpolicy, chrome, authored
  case paintorder, cliprect, slop, textcolour, paint, boxshadow, lineargradient
}
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let editable: UInt32 = 1 << 1
  static let scrolls: UInt32 = 1 << 3
  static let stickyTopHeader: UInt32 = 1 << 30
}
struct ExactSceneNode {
  var node: UInt32
  var flags: UInt32 = 0
  var frame: CGRect
}
struct ExactScenePaintOrder {
  var node: UInt32 = 0
  var rank: Int32 = 0
}
struct ExactSceneClipRect {
  var x: Float = 0, y: Float = 0, width: Float = 0, height: Float = 0
}
struct ExactSceneSlop {
  var top: Float = 0, left: Float = 0, bottom: Float = 0, right: Float = 0
}
struct ExactSceneTextColour {
  var light: UInt32 = 0, dark: UInt32 = 0
}
struct ExactScenePaint {
  var background_light: UInt32 = 0, background_dark: UInt32 = 0
  var top: Float = 0, right: Float = 0, bottom: Float = 0, left: Float = 0
  var top_light: UInt32 = 0, top_dark: UInt32 = 0
  var right_light: UInt32 = 0, right_dark: UInt32 = 0
  var bottom_light: UInt32 = 0, bottom_dark: UInt32 = 0
  var left_light: UInt32 = 0, left_dark: UInt32 = 0
  var top_left_x: Float = 0, top_left_y: Float = 0
  var top_right_x: Float = 0, top_right_y: Float = 0
  var bottom_right_x: Float = 0, bottom_right_y: Float = 0
  var bottom_left_x: Float = 0, bottom_left_y: Float = 0
}
struct ExactSceneBoxShadow { var node: UInt32 = 0 }
struct ExactSceneGradientStop {
  var at: Float = 0
  var rgba: UInt32 = 0
}
struct ExactSceneGradientRamp {
  var count: UInt32 = 0
  var stops: (ExactSceneGradientStop, ExactSceneGradientStop, ExactSceneGradientStop) = (
    .init(), .init(), .init()
  )
}
struct ExactSceneLinearGradient {
  var node: UInt32 = 0
  var start_x: Float = 0, start_y: Float = 0, end_x: Float = 1, end_y: Float = 0
  var light = ExactSceneGradientRamp()
  var dark = ExactSceneGradientRamp()
}

final class Snapshot {
  var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }
  var nodes: [UInt32: ExactSceneNode] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  var shadows: [UInt32: ExactSceneBoxShadow] = [:]
  var shadowWires: [UInt64: Data] = [:]
  var gradients: [UInt32: ExactSceneLinearGradient] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func parent(_ id: UInt32) -> Int64 { -1 }
  func children(_ id: UInt32) -> [UInt32] { [] }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .paint: return paints[id] as? T
    case .boxshadow: return shadows[id] as? T
    case .lineargradient: return gradients[id] as? T
    default: return nil
    }
  }
}

func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = read(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

func exact_snapshot_side_text(
  _ raw: UnsafeMutableRawPointer, _ table: UInt32, _ key: UInt64,
  _ count: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  let snapshot = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  guard table == SceneTable.boxshadow.rawValue, let data = snapshot.shadowWires[key] else {
    count.pointee = 0
    return nil
  }
  count.pointee = data.count
  return (data as NSData).bytes.assumingMemoryBound(to: UInt8.self)
}

@MainActor func boxShadowFaceHook(_ host: SessionView, _ id: UInt32) { host.syncBoxShadow(id) }

final class SessionView: UIView {
  var joinsLayout = false
  var actionQueries = 0
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: LayerPaint] = [:]
  var inkCache: [UInt64: UIColor] = [:]
  var paintOrderNodes = Set<UInt32>()

  override func action(for layer: CALayer, forKey event: String) -> (any CAAction)? {
    if joinsLayout { actionQueries += 1 }
    return super.action(for: layer, forKey: event)
  }

  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    snapshot?.node(id).map { (self, $0.frame) }
  }
  func takePooledLayer() -> CALayer? { nil }
  func poolRemovedLayer(_ layer: CALayer) { layer.removeFromSuperlayer() }
  func placeLayer(_ layer: CALayer, below upper: CALayer, in parent: CALayer) {
    if layer.superlayer !== parent { parent.insertSublayer(layer, below: upper) }
  }
}

private func makeShadowWire(_ specs: [(inset: Bool, blur: Float, spread: Float)]) -> Data {
  var bytes = [UInt8](ShadowWire.magic)
  bytes.append(ShadowWire.version)
  bytes.append(UInt8(specs.count))
  func appendF(_ v: Float) {
    var bits = v.bitPattern.littleEndian
    withUnsafeBytes(of: &bits) { bytes.append(contentsOf: $0) }
  }
  func appendU32(_ v: UInt32) {
    var le = v.littleEndian
    withUnsafeBytes(of: &le) { bytes.append(contentsOf: $0) }
  }
  for spec in specs {
    bytes.append(spec.inset ? ShadowWire.flagInset : 0)
    appendF(0)
    appendF(2)
    appendF(spec.blur)
    appendF(spec.spread)
    appendU32(0x0000_0066)
    appendU32(0x0000_0088)
  }
  return Data(bytes).base64EncodedData()
}

@main
@MainActor
struct LayoutJoinPaintProbeMain {
  static func main() {
    func fail(_ message: String) -> Never {
      fputs("FAIL: \(message)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ message: String) { if !ok { fail(message) } }

    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 420, height: 600))
    window.isHidden = false
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    let snap = host.snapshot!

    // Node 1: box with separate paint layer (plain background + straight bottom border) + outer shadow.
    let box = SceneBox(frame: CGRect(x: 20, y: 20, width: 260, height: 60))
    box.host = host
    host.addSubview(box)
    host.views[1] = box
    snap.nodes[1] = ExactSceneNode(node: 1, frame: box.frame)
    var borderPaint = ExactScenePaint()
    borderPaint.background_light = 0x3366_99ff
    borderPaint.background_dark = 0x3366_99ff
    borderPaint.bottom = 2
    borderPaint.bottom_light = 0x1122_33ff
    borderPaint.bottom_dark = 0x1122_33ff
    snap.paints[1] = borderPaint
    snap.shadows[1] = ExactSceneBoxShadow(node: 1)
    snap.shadowWires[1] = makeShadowWire([(inset: false, blur: 8, spread: 0)])

    // Node 4: box with uniform background + inset shadow.
    let insetBox = SceneBox(frame: CGRect(x: 20, y: 300, width: 260, height: 60))
    insetBox.host = host
    host.addSubview(insetBox)
    host.views[4] = insetBox
    snap.nodes[4] = ExactSceneNode(node: 4, frame: insetBox.frame)
    var solidPaint = ExactScenePaint()
    solidPaint.background_light = 0x2244_66ff
    solidPaint.background_dark = 0x2244_66ff
    snap.paints[4] = solidPaint
    snap.shadows[4] = ExactSceneBoxShadow(node: 4)
    snap.shadowWires[4] = makeShadowWire([(inset: true, blur: 6, spread: 0)])

    // Node 2: box with a linear gradient directly on its view layer.
    let gradBox = SceneBox(frame: CGRect(x: 20, y: 120, width: 260, height: 60))
    gradBox.host = host
    host.addSubview(gradBox)
    host.views[2] = gradBox
    snap.nodes[2] = ExactSceneNode(node: 2, frame: gradBox.frame)
    var grad = ExactSceneLinearGradient(node: 2)
    grad.light.count = 2
    grad.light.stops.0 = ExactSceneGradientStop(at: 0, rgba: 0xff00_00ff)
    grad.light.stops.1 = ExactSceneGradientStop(at: 1, rgba: 0x0000_ffff)
    grad.dark = grad.light
    snap.gradients[2] = grad

    // Node 3: transformed layer checked for both animation on resize and no-op when unchanged.
    let transformed = CALayer()
    transformed.transform = CATransform3DMakeScale(1.1, 1.1, 1)
    transformed.bounds = CGRect(x: 0, y: 0, width: 260, height: 40)
    transformed.position = CGPoint(x: 150, y: 240)
    host.layer.addSublayer(transformed)

    // Initial mount outside a published layout (no animation).
    host.style(1)
    host.style(2)
    host.style(4)
    guard let bgLayer = host.layers[1],
      let borderStrip = bgLayer.sublayers?.first,
      let outerShadow = BoxShadowHost.attached(to: host)?.outerLayers(for: 1).first,
      let insetShadow = insetBox.layer.sublayers?.first(where: {
        $0.mask is CAShapeLayer && $0.shadowOpacity > 0
      }),
      let gradLayer = NativeGradient.current(gradBox)?.layer
    else { fail("missing initial paint carriers") }
    check(bgLayer.bounds.width == 260 && borderStrip.bounds.width == 260, "initial paint width")
    check(
      outerShadow.bounds.width == 260 && insetShadow.bounds.width == 260, "initial shadow width")
    check(gradLayer.bounds.width == 260, "initial gradient width")
    let initialInsetPathWidth = insetShadow.shadowPath?.boundingBox.width ?? 0

    // Resize 260 -> 320 inside UIKit's layout animation with animations disabled as in apply().
    let wide1 = CGRect(x: 20, y: 20, width: 320, height: 60)
    let wide2 = CGRect(x: 20, y: 120, width: 320, height: 60)
    let wide3 = CGRect(x: 20, y: 220, width: 320, height: 40)
    let wide4 = CGRect(x: 20, y: 300, width: 320, height: 60)
    snap.nodes[1] = ExactSceneNode(node: 1, frame: wide1)
    snap.nodes[2] = ExactSceneNode(node: 2, frame: wide2)
    snap.nodes[4] = ExactSceneNode(node: 4, frame: wide4)

    UIView.animate(withDuration: 0.35) {
      let prev = UIView.areAnimationsEnabled
      UIView.setAnimationsEnabled(false)
      defer { UIView.setAnimationsEnabled(prev) }
      host.joinsLayout = true
      defer { host.joinsLayout = false }
      host.style(1)
      host.style(2)
      host.style(4)
      host.frameLayer(transformed, wide3)
    }

    let clock = FoldClock(window.layer)
    guard let midBg = clock.intermediate(bgLayer, above: 262, below: 318) else {
      fail("background paint layer snapped to final width")
    }
    let targetW = midBg.bounds.width
    guard let midStrip = borderStrip.presentation(),
      midStrip.bounds.width > 262 && midStrip.bounds.width < 318
    else { fail("straight border strip snapped to final width") }
    guard let midOuter = outerShadow.presentation(),
      midOuter.bounds.width > 262 && midOuter.bounds.width < 318
    else { fail("outer shadow layer snapped to final width") }
    guard let midOuterPath = midOuter.shadowPath?.boundingBox.width,
      midOuterPath > 262 && midOuterPath < 318
    else { fail("outer shadow path snapped to final width") }
    guard let midInset = insetShadow.presentation(),
      midInset.bounds.width > 262 && midInset.bounds.width < 318
    else { fail("inset shadow layer snapped to final width") }
    let finalInsetPathWidth = insetShadow.shadowPath?.boundingBox.width ?? 0
    guard let midInsetPath = midInset.shadowPath?.boundingBox.width,
      midInsetPath > initialInsetPathWidth + 2 && midInsetPath < finalInsetPathWidth - 2
    else { fail("inset shadow path snapped to final width") }
    guard let midGrad = gradLayer.presentation(),
      midGrad.bounds.width > 262 && midGrad.bounds.width < 318,
      abs(midGrad.bounds.width - targetW) < 4
    else { fail("gradient layer snapped to final width") }
    guard let midTransform = transformed.presentation(),
      midTransform.bounds.width > 262 && midTransform.bounds.width < 318
    else { fail("transformed layer snapped to final width") }
    clock.resume()

    // Unchanged gradient and unchanged transformed layer must not attach spurious animations.
    gradLayer.removeAllAnimations()
    transformed.removeAllAnimations()
    host.actionQueries = 0
    UIView.animate(withDuration: 0.35) {
      let prev = UIView.areAnimationsEnabled
      UIView.setAnimationsEnabled(false)
      defer { UIView.setAnimationsEnabled(prev) }
      host.joinsLayout = true
      defer { host.joinsLayout = false }
      syncGradient(host, 2, snap)
    }
    check(
      host.actionQueries == 0 && (gradLayer.animationKeys() ?? []).isEmpty,
      "unchanged gradient attached spurious animation")
    host.actionQueries = 0
    UIView.animate(withDuration: 0.35) {
      let prev = UIView.areAnimationsEnabled
      UIView.setAnimationsEnabled(false)
      defer { UIView.setAnimationsEnabled(prev) }
      host.joinsLayout = true
      defer { host.joinsLayout = false }
      host.frameLayer(transformed, wide3)
    }
    check(
      host.actionQueries == 0 && (transformed.animationKeys() ?? []).isEmpty,
      "unchanged transformed layer attached spurious animation")

    print("LAYOUT_JOIN_PAINT_PASSED")
    exit(0)
  }
}
