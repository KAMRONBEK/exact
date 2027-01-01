import QuartzCore

// The layers of a background above its bottom one (LLP 1066), and the faces of conic and
// repeating layers.
@MainActor func paintLayers(
  _ bottom: CAGradientLayer, _ row: ExactSceneLinearGradient, dark: Bool
) {
  let room = MemoryLayout.size(ofValue: row.above) / MemoryLayout<ExactSceneGradientLayer>.stride
  let count = min(Int(row.above_count), room)
  let above = layersAbove(bottom)
  for layer in above.dropFirst(count) { layer.removeFromSuperlayer() }
  for _ in above.count..<max(count, above.count) { bottom.addSublayer(CAGradientLayer()) }
  eachLayer(of: bottom, row) { index, layer, source in
    layer.type = row.radial >> index & 1 == 0 ? .axial : .radial
    layer.paint(dark ? source.dark : source.light)
  }
}

/// Every layer fills the box and clips to its corners. A mask on the bottom one clips the rest.
@MainActor func placeLayers(
  _ bottom: CAGradientLayer, _ row: ExactSceneLinearGradient, dark: Bool
) {
  eachLayer(of: bottom, row) { index, layer, source in
    if index > 0 {
      layer.frame = bottom.bounds
      layer.aim(source.start_x, source.start_y, source.end_x, source.end_y)
      layer.contentsScale = bottom.contentsScale
      layer.cornerRadius = bottom.cornerRadius
      layer.maskedCorners = bottom.maskedCorners
      layer.cornerCurve = bottom.cornerCurve
    }
    let conic = row.conic >> index & 1 != 0
    let old = gradientFace(layer) as? GradientFace
    layer.masksToBounds = conic || row.repeating >> index & 1 != 0
    guard layer.masksToBounds else {
      old?.removeFromSuperlayer()
      return
    }
    let face = old ?? GradientFace()
    if old == nil { layer.insertSublayer(face, at: 0) }
    layer.colors = nil
    face.draw(source, dark ? source.dark : source.light, conic: conic)
  }
}

func initialGradientDetail(_: CAGradientLayer.Type) -> GradientDetail { .init() }

struct GradientDetail {
  private var source: UInt32 = 0
  private var locations: [NSNumber] = []
  private var face: CGPoint?

  @MainActor mutating func read(
    _ layer: CAGradientLayer, _ row: ExactSceneLinearGradient, _ index: Int
  ) {
    source = withUnsafeBytes(of: row.stop_source) { $0.bindMemory(to: UInt32.self)[index] }
    face = gradientFace(layer)?.position
    if source != 0 && face == nil { locations = layer.locations ?? [] }
  }

  @MainActor func follow(
    _ layer: CAGradientLayer, _ old: Self, _ resize: GradientResize, _ turns: Bool
  ) {
    let same = turns && source != 0 && source == old.source
    if !locations.isEmpty || !old.locations.isEmpty {
      resize.follow(
        layer, "locations", old.locations, locations, same && locations.count == old.locations.count
      )
    }
    if let drawn = gradientFace(layer) as? GradientFace, let face {
      resize.follow(drawn, "position", old.face ?? face, face, same)
      drawn.cover(resize.clock)
    }
  }
}

@MainActor func stopGradientDetails(_ layer: CALayer) {
  layer.removeAnimation(forKey: "exact.locations")
  gradientFace(layer)?.removeAnimation(forKey: "exact.position")
  gradientFace(layer)?.removeAnimation(forKey: "exact.cover")
}

/// What draws a conic or repeating layer.
@MainActor func gradientFace(_ layer: CALayer) -> CALayer? {
  layer.sublayers?.first as? GradientFace
}

private func layersAbove(_ bottom: CALayer) -> [CAGradientLayer] {
  (bottom.sublayers ?? []).compactMap { $0 as? CAGradientLayer }
}

/// The bottom layer, then those above it.
@MainActor private func eachLayer(
  of bottom: CAGradientLayer, _ row: ExactSceneLinearGradient,
  _ body: (Int, CAGradientLayer, ExactSceneGradientLayer) -> Void
) {
  body(
    0, bottom,
    ExactSceneGradientLayer(
      start_x: row.start_x, start_y: row.start_y, end_x: row.end_x, end_y: row.end_y,
      light: row.light, dark: row.dark))
  withUnsafeBytes(of: row.above) { bytes in
    for (index, layer) in zip(
      bytes.bindMemory(to: ExactSceneGradientLayer.self), layersAbove(bottom)
    ).enumerated() {
      body(index + 1, layer.1, layer.0)
    }
  }
}

/// Draws beyond its box, which clips it. Core Animation measures the angle of a conic gradient in
/// the unit square, so that is a square around the centre. It also samples a ramp of many stops
/// coarsely, so a repeating gradient is an image with one pixel for each step along its line,
/// stretched across the line and turned.
@MainActor private final class GradientFace: CALayer {
  private var cone: CAGradientLayer?
  private var strip: (ramp: ExactSceneGradientRamp, dx: CGFloat, dy: CGFloat, places: [Double])?

  private func corners(_ size: CGSize, _ start: CGPoint) -> [CGPoint] {
    [(0, 0), (size.width, 0), (0, size.height), (size.width, size.height)].map {
      CGPoint(x: $0 - start.x, y: $1 - start.y)
    }
  }

  func draw(_ line: ExactSceneGradientLayer, _ ramp: ExactSceneGradientRamp, conic: Bool) {
    guard let box = superlayer, !box.bounds.isEmpty else { return }
    let size = box.bounds.size
    let start = CGPoint(
      x: CGFloat(line.start_x) * size.width, y: CGFloat(line.start_y) * size.height)
    let dx = CGFloat(line.end_x) * size.width - start.x
    let dy = CGFloat(line.end_y) * size.height - start.y
    let length = hypot(dx, dy)
    guard length > 0 else { return }
    contentsScale = box.contentsScale
    let reach = corners(size, start)
    position = start
    transform = CATransform3DIdentity
    if conic {
      let radius = reach.map { hypot($0.x, $0.y) }.max()!
      bounds = CGRect(x: 0, y: 0, width: radius * 2, height: radius * 2)
      anchorPoint = CGPoint(x: 0.5, y: 0.5)
      let cone = self.cone ?? CAGradientLayer()
      if self.cone == nil { addSublayer(cone) }
      self.cone = cone
      cone.contentsScale = contentsScale
      cone.type = .conic
      cone.frame = bounds
      cone.startPoint = anchorPoint
      cone.endPoint = CGPoint(x: 0.5 + dx / length / 2, y: 0.5 + dy / length / 2)
      cone.paint(ramp)
      contents = nil
      strip = nil
    } else {
      cone?.removeFromSuperlayer()
      cone = nil
      stripe(ramp, dx, dy, reach, nil)
      transform = CATransform3DMakeRotation(atan2(dy, dx), 0, 0, 1)
    }
  }

  // Cover the starting box only for the duration of the resize. Keeping its corners in
  // the model can spread the limited number of samples over a much larger distance.
  func cover(_ clock: CABasicAnimation?) {
    let key = "exact.cover"
    removeAnimation(forKey: key)
    guard let clock, let box = superlayer else { return }
    func from(_ axis: String) -> CGFloat? {
      (box.animation(forKey: "exact.bounds.size." + axis) as? CABasicAnimation)?.fromValue
        as? CGFloat
    }
    let size = box.bounds.size
    let old = CGSize(width: from("width") ?? size.width, height: from("height") ?? size.height)
    let move = animation(forKey: "exact.position") as? CABasicAnimation
    let start = move?.fromValue as? CGPoint ?? position
    let reach = corners(old, start)
    if let strip {
      let area = CGRect(origin: CGPoint(x: -position.x, y: -position.y), size: size)
      if area.contains(CGRect(origin: CGPoint(x: -start.x, y: -start.y), size: old)) { return }
      stripe(strip.ramp, strip.dx, strip.dy, reach + corners(size, position), clock)
    } else if let radius = reach.map({ hypot($0.x, $0.y) }).max(), radius * 2 > bounds.width {
      hold(clock, [("transform.scale", radius * 2 / bounds.width)])
    }
  }

  private func hold(_ clock: CABasicAnimation, _ values: [(String, Any)]) {
    let group = CAAnimationGroup()
    (group.beginTime, group.duration, group.fillMode) = (
      clock.beginTime, clock.duration, clock.fillMode
    )
    group.animations = values.map { key, value in
      let fixed = CABasicAnimation(keyPath: key)
      (fixed.fromValue, fixed.toValue, fixed.duration) = (value, value, clock.duration)
      return fixed
    }
    add(group, forKey: "exact.cover")
  }

  private func stripe(
    _ ramp: ExactSceneGradientRamp, _ dx: CGFloat, _ dy: CGFloat, _ reach: [CGPoint],
    _ clock: CABasicAnimation?
  ) {
    let length = hypot(dx, dy)
    let along = reach.map { ($0.x * dx + $0.y * dy) / length }
    let across = reach.map { ($0.y * dx - $0.x * dy) / length }
    // Pixels of the image fall on those of the screen where the line is level or upright.
    let scale = max(contentsScale, 1)
    let low = (along.min()! * scale).rounded(.down) / scale
    let pixel = max(1 / scale, (along.max()! - low) / 8192)
    let count = Int(((along.max()! - low) / pixel).rounded(.up)) + 1
    let (top, bottom) = (across.min()! - 1, across.max()! + 1)
    let rect = CGRect(x: 0, y: 0, width: CGFloat(count) * pixel, height: bottom - top)
    let anchor = CGPoint(x: -low / rect.width, y: -top / rect.height)
    let places = [Double(low / length), Double(pixel / length), Double(count)]
    if let clock {
      var values: [(String, Any)] = [("bounds", rect), ("anchorPoint", anchor)]
      if strip?.places != places,
        let image = repeated(ramp, from: places[0], step: places[1], count: count)
      {
        values.append(("contents", image))
      }
      hold(clock, values)
      return
    }
    bounds = rect
    anchorPoint = anchor
    let same = strip.map { old in
      old.places == places
        && withUnsafeBytes(of: old.ramp) { bytes in
          withUnsafeBytes(of: ramp) { bytes.elementsEqual($0) }
        }
    }
    strip = (ramp, dx, dy, places)
    if same != true {
      contents = repeated(ramp, from: places[0], step: places[1], count: count)
    }
  }
}

/// A row of pixels along a repeating ramp, each the mean of what it covers, so that a period
/// shorter than a pixel gives the average colour (CSS Images 3 §3.3).
private func repeated(
  _ ramp: ExactSceneGradientRamp, from: Double, step: Double, count: Int
) -> CGImage? {
  // Premultiplied colours, with the area under the ramp up to each stop.
  var stops: [(at: Double, color: SIMD4<Double>, area: SIMD4<Double>)] = []
  withUnsafeBytes(of: ramp.stops) { bytes in
    for stop in bytes.bindMemory(to: ExactSceneGradientStop.self).prefix(Int(ramp.count)) {
      let n = stop.rgba
      let alpha = Double(n & 255)
      var color = SIMD4(Double(n >> 24), Double(n >> 16 & 255), Double(n >> 8 & 255), 255)
      color *= alpha / 255
      let at = Double(stop.at)
      let area = stops.last.map { $0.area + ($0.color + color) / 2 * (at - $0.at) }
      stops.append((at, color, area ?? .zero))
    }
  }
  guard let whole = stops.last?.area else { return nil }
  func area(_ at: Double) -> SIMD4<Double> {
    let (turns, part) = (at.rounded(.down), at - at.rounded(.down))
    // Just below zero, subtracting the floor can round the fraction up to one.
    if part == 1 { return whole * (turns + 1) }
    var sum = whole * turns
    if let next = stops.firstIndex(where: { $0.at > part }), next > 0 {
      let (a, b) = (stops[next - 1], stops[next])
      let end = a.color + (b.color - a.color) * ((part - a.at) / (b.at - a.at))
      sum += a.area + (a.color + end) / 2 * (part - a.at)
    }
    return sum
  }
  var pixels: [UInt8] = []
  pixels.reserveCapacity(count * 4)
  var last = area(from)
  for index in 1...count {
    let next = area(from + Double(index) * step)
    let mean = ((next - last) / step).rounded(.toNearestOrAwayFromZero)
    let alpha = min(max(mean[3], 0), 255)
    for channel in 0..<4 { pixels.append(UInt8(min(max(mean[channel], 0), alpha))) }
    last = next
  }
  guard let space = CGColorSpace(name: CGColorSpace.sRGB),
    let data = CGDataProvider(data: Data(pixels) as CFData)
  else { return nil }
  return CGImage(
    width: count, height: 1, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: count * 4,
    space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
    provider: data, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
}

@MainActor func resolveAbove(
  _ row: inout ExactSceneLinearGradient,
  _ resolve: @MainActor (Int, inout ExactSceneGradientRamp, inout ExactSceneGradientRamp) -> Void
) {
  let count = Int(row.above_count)
  withUnsafeMutableBytes(of: &row.above) { bytes in
    let layers = bytes.bindMemory(to: ExactSceneGradientLayer.self)
    for i in 0..<min(count, layers.count) {
      var layer = layers[i]
      resolve(i + 1, &layer.light, &layer.dark)
      layers[i] = layer
    }
  }
}
