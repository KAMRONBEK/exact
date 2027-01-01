import Foundation
import ObjectiveC
import QuartzCore

// Keep the layer on the mounted view. UIKit can replace its paint carrier
// between commits and AppKit can defer drawing to updateLayer.
@MainActor final class NativeGradient {
  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  let layer = CAGradientLayer()
  private(set) var source = ExactSceneLinearGradient()
  private var paintedDark: Bool?
  /// The geometry of each layer at the last commit, from which a resize moves it.
  var places: [GradientPlace] = []

  private init() {
    // Paint ranks double signed 32-bit z-indices. A scroller can also subtract its highest rank.
    layer.zPosition = -CGFloat(1 << 34)
  }

  static func current(_ view: AnyObject) -> NativeGradient? {
    objc_getAssociatedObject(view, key) as? NativeGradient
  }

  static func clear(_ view: AnyObject) {
    guard let fill = current(view) else { return }
    fill.layer.removeFromSuperlayer()
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  static func configure(
    _ view: AnyObject, _ snapshot: Snapshot, _ id: UInt32,
    resolve: @MainActor (inout ExactSceneLinearGradient) -> Void = { _ in }
  ) {
    guard var row: ExactSceneLinearGradient = snapshot.row(id, .lineargradient) else {
      return clear(view)
    }
    resolve(&row)
    let previous = current(view)
    let fill = previous ?? NativeGradient()
    if previous == nil {
      objc_setAssociatedObject(view, key, fill, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    let unchanged = withUnsafeBytes(of: fill.source) { old in
      withUnsafeBytes(of: row) { old.elementsEqual($0) }
    }
    if unchanged { return }
    fill.source = row
    fill.paintedDark = nil
  }

  func refresh(dark: Bool) {
    guard let owner = layer.superlayer else { return }
    if paintedDark != dark || layer.frame != owner.bounds || owner.sublayers?.first !== layer {
      paint(owner, dark: dark)
    }
  }

  func paint(_ owner: CALayer, dark: Bool, bounds: CGRect? = nil) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    if paintedDark != dark {
      layer.paint(dark ? source.dark : source.light)
      paintLayers(layer, source, dark: dark)
      paintedDark = dark
    }
    layer.frame = bounds ?? owner.bounds
    layer.aim(source.start_x, source.start_y, source.end_x, source.end_y)
    layer.contentsScale = owner.contentsScale
    layer.cornerRadius = owner.cornerRadius
    layer.maskedCorners = owner.maskedCorners
    layer.cornerCurve = owner.cornerCurve
    if let shape = owner as? CAShapeLayer {
      let mask = (layer.mask as? CAShapeLayer) ?? CAShapeLayer()
      mask.frame = layer.bounds
      mask.path = shape.path
      layer.mask = mask
    } else {
      layer.mask = nil
    }
    placeLayers(layer, source, dark: dark)
    // CALayer.render(in:) snapshots follow array order even when zPosition differs.
    if owner.sublayers?.first !== layer { owner.insertSublayer(layer, at: 0) }
  }
}

/// A plain linear gradient needs only its direction and endpoints during a resize.
struct GradientPlace {
  let type: CAGradientLayerType
  let start, end: CGPoint
  var detail = initialGradientDetail(CAGradientLayer.self)
}

private func initialGradientDetail<T: CALayer>(_: T.Type) -> PlainGradientDetail { .init() }

struct PlainGradientDetail {
  mutating func read(_: CAGradientLayer, _: ExactSceneLinearGradient, _: Int) {}
  func follow(_: CAGradientLayer, _: Self, _: GradientResize, _: Bool) {}
}

struct GradientResize {
  let clock: CABasicAnimation?
  let holds: Bool

  @MainActor func follow<Value: Equatable>(
    _ layer: CALayer, _ key: String, _ from: Value, _ to: Value, _ moves: Bool
  ) {
    let name = "exact." + key
    let running = layer.animation(forKey: name) as? CABasicAnimation
    if let running, moves, running.beginTime == clock?.beginTime,
      holds || running.toValue as? Value == to
    {
      return
    }
    let shown = running == nil ? from : layer.presentation()?.value(forKey: key) as? Value
    layer.removeAnimation(forKey: name)
    guard moves, running?.beginTime != clock?.beginTime, let shown, shown != to,
      let track = clock?.copy() as? CABasicAnimation
    else { return }
    (track.keyPath, track.fromValue, track.toValue) = (key, shown, holds ? shown : to)
    layer.add(track, forKey: name)
  }
}

extension CAGradientLayer {
  /// Sets the ends, given as fractions of the box. Core Animation measures along the line in
  /// the unit square, so turn a diagonal one about its middle until its stops cross the box at
  /// right angles.
  func aim(_ x: Float, _ y: Float, _ u: Float, _ v: Float) {
    var start = CGPoint(x: CGFloat(x), y: CGFloat(y))
    var end = CGPoint(x: CGFloat(u), y: CGFloat(v))
    let size = bounds.size
    if type == .axial, x != u, y != v, size.width > 0, size.height > 0 {
      let (dx, dy) = ((end.x - start.x) * size.width, (end.y - start.y) * size.height)
      let (a, b) = (dx * size.width, dy * size.height)
      let half = (dx * dx + dy * dy) / (a * a + b * b) / 2
      let (midX, midY) = ((start.x + end.x) / 2, (start.y + end.y) / 2)
      start = CGPoint(x: midX - a * half, y: midY - b * half)
      end = CGPoint(x: midX + a * half, y: midY + b * half)
    }
    startPoint = start
    endPoint = end
  }

  @inline(__always) func paint(_ ramp: ExactSceneGradientRamp) {
    withUnsafeBytes(of: ramp.stops) { bytes in
      let buffer = bytes.bindMemory(to: ExactSceneGradientStop.self)
      guard (2...buffer.count).contains(Int(ramp.count)) else {
        colors = nil
        locations = nil
        return
      }
      let stops = buffer.prefix(Int(ramp.count))
      colors = stops.map {
        let n = $0.rgba
        return CGColor(
          srgbRed: CGFloat(n >> 24) / 255, green: CGFloat(n >> 16 & 255) / 255,
          blue: CGFloat(n >> 8 & 255) / 255, alpha: CGFloat(n & 255) / 255)
      }
      locations = stops.map { NSNumber(value: $0.at) }
    }
  }
}

// BackgroundLayers.swift replaces these in an app whose background needs it.
private func paintLayers(_: some CAGradientLayer, _: ExactSceneLinearGradient, dark: Bool) {}
private func placeLayers(_: some CAGradientLayer, _: ExactSceneLinearGradient, dark: Bool) {}
