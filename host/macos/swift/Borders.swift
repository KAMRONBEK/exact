import AppKit
import QuartzCore

private let macSRGBSpace = CGColorSpace(name: CGColorSpace.sRGB)!

func packedCGColor(_ rgba: UInt32) -> CGColor {
  CGColor(
    srgbRed: CGFloat((rgba >> 24) & 255) / 255.0, green: CGFloat((rgba >> 16) & 255) / 255.0,
    blue: CGFloat((rgba >> 8) & 255) / 255.0, alpha: CGFloat(rgba & 255) / 255.0)
}

func macCGColorMatchesRGBA(_ existing: CGColor?, _ rgba: UInt32) -> Bool {
  guard rgba & 255 != 0 else { return existing == nil }
  guard let existing, existing.numberOfComponents == 4,
    let space = existing.colorSpace, space === macSRGBSpace || space == macSRGBSpace,
    let c = existing.__unsafeComponents
  else { return false }
  return withExtendedLifetime(existing) {
    c[0] == CGFloat((rgba >> 24) & 255) / 255.0
      && c[1] == CGFloat((rgba >> 16) & 255) / 255.0
      && c[2] == CGFloat((rgba >> 8) & 255) / 255.0 && c[3] == CGFloat(rgba & 255) / 255.0
  }
}

func packedNSColor(_ rgba: UInt32) -> NSColor { NSColor(cgColor: packedCGColor(rgba))! }

func macPaintMatches(_ row: ExactScenePaint?, _ p: ExactScenePaint?) -> Bool {
  guard let row, let p else { return row == nil && p == nil }
  return (row.background_light, row.background_dark, row.top, row.right, row.bottom, row.left)
    == (p.background_light, p.background_dark, p.top, p.right, p.bottom, p.left)
    && (row.top_light, row.right_light, row.bottom_light, row.left_light)
      == (p.top_light, p.right_light, p.bottom_light, p.left_light)
    && (row.top_dark, row.right_dark, row.bottom_dark, row.left_dark)
      == (p.top_dark, p.right_dark, p.bottom_dark, p.left_dark)
    && (row.top_left_x, row.top_left_y, row.top_right_x, row.top_right_y)
      == (p.top_left_x, p.top_left_y, p.top_right_x, p.top_right_y)
    && (row.bottom_left_x, row.bottom_left_y, row.bottom_right_x, row.bottom_right_y)
      == (p.bottom_left_x, p.bottom_left_y, p.bottom_right_x, p.bottom_right_y)
}

typealias BorderStroke = (Int, CAShapeLayer, CAShapeLayer) -> Void
@inline(__always) func macBorderPatterns<T>(_: T) -> UInt32 { 0 }
@inline(__always) private func macStroke<T>(_: UInt32, _: T, _: CGSize) -> BorderStroke? { nil }

@MainActor struct MacBoxBorder: Equatable {
  private(set) var widths: SIMD4<Float>
  let x, y: SIMD4<Float>
  let colors: SIMD4<UInt32>
  init(x: SIMD4<Float>, y: SIMD4<Float>) {
    (self.x, self.y, widths, colors) = (x, y, .zero, .zero)
  }
  init(p: ExactScenePaint, dark: Bool) {
    widths = pointwiseMax(SIMD4(p.top, p.right, p.bottom, p.left), .zero)
    x = pointwiseMax(SIMD4(p.top_left_x, p.top_right_x, p.bottom_right_x, p.bottom_left_x), .zero)
    y = pointwiseMax(SIMD4(p.top_left_y, p.top_right_y, p.bottom_right_y, p.bottom_left_y), .zero)
    colors =
      dark
      ? SIMD4(p.top_dark, p.right_dark, p.bottom_dark, p.left_dark)
      : SIMD4(p.top_light, p.right_light, p.bottom_light, p.left_light)
  }
  var top: CGFloat { CGFloat(widths[0]) }
  private var right: CGFloat { CGFloat(widths[1]) }
  private var bottom: CGFloat { CGFloat(widths[2]) }
  private var left: CGFloat { CGFloat(widths[3]) }
  var sameRadius: Bool { x.min() == x.max() && y == x }
  var maxRadius: CGFloat { CGFloat(max(x.max(), y.max())) }
  var anyRadius: Bool { maxRadius > 0 }
  var uniform: Bool {
    widths.min() == widths.max() && sameRadius && (top == 0 || colors.min() == colors.max())
  }

  private static let suppressedActions: NSDictionary = [
    "position": NSNull(), "bounds": NSNull(), "frame": NSNull(),
    "backgroundColor": NSNull(), "borderColor": NSNull(), "borderWidth": NSNull(),
    "cornerRadius": NSNull(), "path": NSNull(), "fillColor": NSNull(), "strokeColor": NSNull(),
    "mask": NSNull(), "opacity": NSNull(), "zPosition": NSNull(),
  ]

  static func paintUniform(
    _ target: CALayer, bg: CGColor? = nil, radius: CGFloat = 0, width: CGFloat = 0,
    border: CGColor? = nil, curve: CALayerCornerCurve = .continuous
  ) {
    if target.backgroundColor !== bg && target.backgroundColor != bg { target.backgroundColor = bg }
    if target.cornerRadius != radius { target.cornerRadius = radius }
    if target.borderWidth != width { target.borderWidth = width }
    if target.borderColor !== border && target.borderColor != border { target.borderColor = border }
    fitCurve(target, curve)
  }

  // A continuous corner reaches 1.53 radii along each edge. Drawn into an image where two do not
  // fit, its border leaves a straight line outside the curve.
  static func fitCurve(_ target: CALayer, _ curve: CALayerCornerCurve = .continuous) {
    let reach = target.cornerRadius * (target.borderWidth > 0 ? 3.06 : 2)
    let curve = reach < min(target.bounds.width, target.bounds.height) ? curve : .circular
    if reach > 0 && target.cornerCurve != curve { target.cornerCurve = curve }
  }

  @discardableResult
  static func suppress<T: CALayer>(_ layer: T) -> T {
    layer.setValue(suppressedActions, forKey: #keyPath(CALayer.actions))
    return layer
  }

  func path(in rect: CGRect, inner: Bool = false) -> CGPath {
    let (x, y, w, h) = (rect.minX, rect.minY, rect.width, rect.height)
    // Fit the outer corners once. A wide opposite border can cut off the
    // end of an inner arc, but must not move its centre.
    let width = inner ? w + left + right : w
    let height = inner ? h + top + bottom : h
    let f = min(
      1, width / max(0.001, CGFloat(max(self.x[0] + self.x[1], self.x[3] + self.x[2]))),
      height / max(0.001, CGFloat(max(self.y[0] + self.y[3], self.y[1] + self.y[2]))))
    func corner(_ index: Int, _ dx: CGFloat, _ dy: CGFloat) -> (CGFloat, CGFloat) {
      let rx = CGFloat(self.x[index]) * f
      let ry = CGFloat(self.y[index]) * f
      return inner ? (max(0, rx - dx), max(0, ry - dy)) : (rx, ry)
    }
    let (r0x, r0y) = corner(0, left, top)
    let (r1x, r1y) = corner(1, right, top)
    let (r2x, r2y) = corner(2, right, bottom)
    let (r3x, r3y) = corner(3, left, bottom)
    let (m, x1, y1): (CGFloat, CGFloat, CGFloat) = (1.0 - 0.552284749831, x + w, y + h)
    let p = CGMutablePath()
    func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }
    p.move(to: pt(x + r0x, y))
    p.addLine(to: pt(x1 - r1x, y))
    p.addCurve(to: pt(x1, y + r1y), control1: pt(x1 - r1x * m, y), control2: pt(x1, y + r1y * m))
    p.addLine(to: pt(x1, y1 - r2y))
    p.addCurve(
      to: pt(x1 - r2x, y1), control1: pt(x1, y1 - r2y * m), control2: pt(x1 - r2x * m, y1))
    p.addLine(to: pt(x + r3x, y1))
    p.addCurve(to: pt(x, y1 - r3y), control1: pt(x + r3x * m, y1), control2: pt(x, y1 - r3y * m))
    p.addLine(to: pt(x, y + r0y))
    p.addCurve(to: pt(x + r0x, y), control1: pt(x, y + r0y * m), control2: pt(x + r0x * m, y))
    p.closeSubpath()
    if inner, max(r0x + r1x, r3x + r2x) > w || max(r0y + r3y, r1y + r2y) > h {
      return p.intersection(CGPath(rect: rect, transform: nil))
    }
    return p
  }

  static func clear(_ layers: inout [CALayer]) {
    guard !layers.isEmpty else { return }
    for sub in layers { sub.removeFromSuperlayer() }
    layers.removeAll()
  }

  static func rasterWidth(_ width: CGFloat, _ color: UInt32, _ scale: CGFloat, _ extent: CGFloat)
    -> CGFloat
  {
    guard width > 0, color & 255 != 0, scale > 0, width < 1 / scale else { return width }
    return min(1 / scale, extent / 2)
  }

  func rasterWidths(in bounds: CGRect, scale: CGFloat) -> SIMD4<Float> {
    var result = widths
    for side in 0..<4 where widths[side] > 0 {
      let extent = side.isMultiple(of: 2) ? bounds.height : bounds.width
      result[side] = Float(
        Self.rasterWidth(CGFloat(widths[side]), colors[side], scale, extent))
    }
    return result
  }

  func draw(
    on layer: CALayer, bounds: CGRect, scale: CGFloat, layers borderLayers: inout [CALayer],
    patterns: UInt32 = 0
  ) {
    var edges = self
    edges.widths = rasterWidths(in: bounds, scale: scale)
    edges.drawEdges(
      on: layer, bounds: bounds, scale: scale, layers: &borderLayers,
      stroke: macStroke(patterns, edges, bounds.size))
  }

  private func drawEdges(
    on layer: CALayer, bounds: CGRect, scale: CGFloat, layers borderLayers: inout [CALayer],
    stroke: BorderStroke?
  ) {
    let (w, h, t, rt, b, l) = (bounds.width, bounds.height, top, right, bottom, left)
    guard w > 0, h > 0, let first = (0..<4).first(where: { widths[$0] > 0 }) else {
      return Self.clear(&borderLayers)
    }

    // Fast path 2: square per-side borders (e.g. `border-bottom: 1px solid #e5e5ea`, dividers, tabs).
    if !anyRadius && stroke == nil {
      let (topH, botH) = (min(t, max(0, h - b)), min(b, max(0, h - t)))
      let (leftW, rightW, midH) = (
        min(l, max(0, w - rt)), min(rt, max(0, w - l)), max(0, h - topH - botH)
      )
      if borderLayers.first is CAShapeLayer { Self.clear(&borderLayers) }
      var used = 0
      func paintSide(_ side: Int, _ rect: CGRect) {
        let rgba = colors[side]
        guard (rgba & 255) != 0, !rect.isEmpty else { return }
        let edge: CALayer
        if used < borderLayers.count {
          edge = borderLayers[used]
        } else {
          edge = Self.suppress(CALayer())
          layer.addSublayer(edge)
          borderLayers.append(edge)
        }
        if edge.frame != rect { edge.frame = rect }
        if edge.contentsScale != scale { edge.contentsScale = scale }
        if !macCGColorMatchesRGBA(edge.backgroundColor, rgba) {
          edge.backgroundColor = packedCGColor(rgba)
        }
        used += 1
      }
      paintSide(0, CGRect(x: 0, y: 0, width: w, height: topH))
      paintSide(1, CGRect(x: w - rightW, y: topH, width: rightW, height: midH))
      paintSide(2, CGRect(x: 0, y: h - botH, width: w, height: botH))
      paintSide(3, CGRect(x: 0, y: topH, width: leftW, height: midH))
      while borderLayers.count > used { borderLayers.removeLast().removeFromSuperlayer() }
      return
    }

    // Full path: rounded per-corner + per-side mitered border ring (matching `apple/swift/Style.swift`).
    let ring = CGMutablePath()
    ring.addPath(path(in: CGRect(origin: .zero, size: bounds.size)))
    if w > l + rt && h > t + b {
      let inset = CGRect(x: l, y: t, width: w - l - rt, height: h - t - b)
      ring.addPath(path(in: inset, inner: true))
    }
    let rgba = colors[first]
    if stroke == nil, (0..<4).allSatisfy({ widths[$0] == 0 || colors[$0] == rgba }) {
      guard (rgba & 255) != 0 else { return Self.clear(&borderLayers) }
      let edge: CAShapeLayer
      if borderLayers.count == 1, let reused = borderLayers[0] as? CAShapeLayer, reused.mask == nil
      {
        edge = reused
      } else {
        Self.clear(&borderLayers)
        edge = Self.suppress(CAShapeLayer())
        edge.fillRule = .evenOdd
        layer.addSublayer(edge)
        borderLayers.append(edge)
      }
      if edge.frame != bounds { edge.frame = bounds }
      if edge.contentsScale != scale { edge.contentsScale = scale }
      edge.path = ring
      if !macCGColorMatchesRGBA(edge.fillColor, rgba) { edge.fillColor = packedCGColor(rgba) }
      return
    }
    Self.clear(&borderLayers)
    let (across, down) = (max(0.001, l + rt), max(0.001, t + b))
    let (tl, tr, br, bl) = (
      CGPoint.zero, CGPoint(x: w, y: 0), CGPoint(x: w, y: h), CGPoint(x: 0, y: h)
    )
    let own: [CGRect] = [
      CGRect(x: 0, y: 0, width: w, height: max(0, h - b)),
      CGRect(x: min(l, w), y: 0, width: max(0, w - l), height: h),
      CGRect(x: 0, y: min(t, h), width: w, height: max(0, h - t)),
      CGRect(x: 0, y: 0, width: max(0, w - rt), height: h),
    ]
    for side in 0..<4 where widths[side] > 0 {
      let rgba = colors[side]
      guard (rgba & 255) != 0 else { continue }
      let clip = own[side]
      let edge = Self.suppress(CAShapeLayer())
      (edge.frame, edge.bounds, edge.contentsScale) = (clip, clip, scale)
      edge.masksToBounds = true
      (edge.path, edge.fillRule, edge.fillColor) = (ring, .evenOdd, packedCGColor(rgba))
      let g = CGMutablePath()
      if (side & 1 == 0) ? l + rt == 0 : t + b == 0 {
        g.addRect(CGRect(x: 0, y: 0, width: w, height: h))
      } else {
        let (a, c, apex): (CGPoint, CGPoint, CGPoint) =
          switch side {
          case 0: (tl, tr, CGPoint(x: l * w / across, y: t * w / across))
          case 1: (tr, br, CGPoint(x: w - rt * h / down, y: t * h / down))
          case 2: (br, bl, CGPoint(x: l * w / across, y: h - b * w / across))
          default: (bl, tl, CGPoint(x: l * h / down, y: t * h / down))
          }
        g.move(to: a)
        g.addLine(to: c)
        g.addLine(to: apex)
        g.closeSubpath()
      }
      let wedgeMask = Self.suppress(CAShapeLayer())
      (wedgeMask.frame, wedgeMask.bounds, wedgeMask.contentsScale, wedgeMask.path) = (
        clip, clip, scale, g
      )
      edge.mask = wedgeMask
      stroke?(side, edge, wedgeMask)
      layer.addSublayer(edge)
      borderLayers.append(edge)
    }
  }
}

// Keep separate layers only for borders the backing layer cannot draw.
// AppKit can place or resize the view after it receives the paint.
@MainActor protocol MacBorderSurface: NSView {
  var edgeLayers: MacBorderLayers? { get set }
}

@inline(__always) func macShadowBackground<T>(_: T) -> CALayer? { nil }

@MainActor final class MacBorderLayers {
  private var border: MacBoxBorder
  var curve: CALayerCornerCurve = .continuous
  var clampRadius = false
  private weak var owner: CALayer?
  private var bounds = CGRect.null
  private var scale: CGFloat = 0
  private(set) var uniformWidth: CGFloat = 0
  private var layers: [CALayer] = []
  private var mask: CAShapeLayer?

  init(_ border: MacBoxBorder) { self.border = border }

  func clear() {
    MacBoxBorder.clear(&layers)
    if let mask, owner?.mask === mask { owner?.mask = nil }
    (owner, bounds, scale) = (nil, .null, 0)
  }

  func layout(_ view: NSView, applying next: MacBoxBorder? = nil, maskOnly: Bool = false) {
    if let next, border != next {
      border = next
      bounds = .null
    }
    guard let layer = macShadowBackground(view) ?? view.layer else { return }
    let nextScale =
      view.window.map { macRasterScale(view, $0.backingScaleFactor) } ?? layer.contentsScale
    guard owner !== layer || bounds != view.bounds || scale != nextScale else { return }
    if owner !== layer || view.bounds.isEmpty { clear() }
    (owner, bounds, scale) = (layer, view.bounds, nextScale)
    guard !bounds.isEmpty else { return }
    if !border.sameRadius {
      let shape = mask ?? MacBoxBorder.suppress(CAShapeLayer())
      if shape.frame != bounds { shape.frame = bounds }
      if shape.contentsScale != scale { shape.contentsScale = scale }
      shape.path = border.path(in: CGRect(origin: .zero, size: bounds.size))
      if layer.mask !== shape { layer.mask = shape }
      mask = shape
    } else if let mask {
      if layer.mask === mask { layer.mask = nil }
      self.mask = nil
    }
    guard !maskOnly else { return }
    let patterns = macBorderPatterns(view)
    if border.uniform && patterns == 0 {
      MacBoxBorder.clear(&layers)
      uniformWidth = MacBoxBorder.rasterWidth(
        border.top, border.colors[0], scale, min(bounds.width, bounds.height))
      if layer.borderWidth != uniformWidth { layer.borderWidth = uniformWidth }
      if next == nil {
        if clampRadius {
          let radius = min(border.maxRadius, min(bounds.width, bounds.height) * 0.5)
          if layer.cornerRadius != radius { layer.cornerRadius = radius }
        }
        MacBoxBorder.fitCurve(layer, curve)
      }
    } else {
      border.draw(on: layer, bounds: bounds, scale: scale, layers: &layers, patterns: patterns)
    }
  }
}

extension MacBorderSurface {
  func applySurfacePaint(
    _ paint: ExactScenePaint?, dark: Bool, clampRadius: Bool = false,
    curve: CALayerCornerCurve = .continuous
  ) {
    guard let layer = macShadowBackground(self) ?? self.layer else { return }
    #if MAC_SYSTEM_BACKGROUNDS
      watchBackground(self, paint)
    #endif
    let border = paint.map { MacBoxBorder(p: $0, dark: dark) }
    let uniform = (border?.uniform ?? true) && macBorderPatterns(self as NSView) == 0
    var radius = border.map { $0.sameRadius ? $0.maxRadius : 0 } ?? 0
    if clampRadius { radius = min(radius, min(bounds.width, bounds.height) * 0.5) }
    let width = uniform ? (border?.top ?? 0) : 0
    let edge = width > 0 ? (border?.colors[0] ?? 0) : 0
    let tracksWidth = edge & 255 != 0
    if let border, !uniform || tracksWidth {
      if edgeLayers == nil { edgeLayers = MacBorderLayers(border) }
      edgeLayers?.curve = curve
      edgeLayers?.clampRadius = clampRadius
      edgeLayers?.layout(self, applying: border)
    } else if let old = edgeLayers {
      old.clear()
      edgeLayers = nil
    }
    // AppKit can reset the layer's own width between two calls with the same paint.
    let drawn = tracksWidth && !bounds.isEmpty ? edgeLayers?.uniformWidth : nil
    MacBoxBorder.paintUniform(
      layer,
      bg: paint.flatMap { macBackground(self, $0, dark: dark, existing: layer.backgroundColor) },
      radius: radius, width: drawn ?? width,
      border: macCGColorMatchesRGBA(layer.borderColor, edge)
        ? layer.borderColor : (edge & 255 != 0 ? packedCGColor(edge) : nil),
      curve: curve)
  }
}

@MainActor func macBackground(
  _ view: NSView, _ paint: ExactScenePaint, dark: Bool, existing: CGColor? = nil
) -> CGColor? {
  let light = paint.background_light
  let other = paint.background_dark
  #if MAC_SYSTEM_BACKGROUNDS
    if let selection = macSelectionColour(view, light, other) { return selection }
    if other == 0, light != 0, light & 255 == 0, let colour = systemColour(light >> 8) {
      var ink: CGColor?
      macViewAppearance(view).performAsCurrentDrawingAppearance { ink = colour.cgColor }
      return ink
    }
  #endif
  let rgba = dark ? other : light
  guard rgba & 255 != 0 else { return nil }
  return macCGColorMatchesRGBA(existing, rgba) ? existing : packedCGColor(rgba)
}

#if MAC_SYSTEM_BACKGROUNDS
  // AppKit can coalesce a contrast-only change of appearance with the current scheme.
  // Watch explicit changes too. The layer owns the observations only while it paints a role.
  @MainActor func watchBackground(_ view: NSView, _ paint: ExactScenePaint?) {
    let key = "exactBackgroundRole"
    guard let layer = view.layer else { return }
    let previous = layer.value(forKey: key) as? [Any]
    guard let paint, paint.background_dark == 0, paint.background_light != 0,
      paint.background_light & 255 == 0,
      systemColour(paint.background_light >> 8) != nil
    else {
      if previous != nil { layer.setValue(nil, forKey: key) }
      return
    }
    if previous?.first as? UInt32 == paint.background_light { return }
    let refresh: @MainActor (NSView) -> Void = { view in
      if let box = view as? SceneBoxView {
        box.invalidateLayer()
        box.needsDisplay = true
      } else {
        let layer = macShadowBackground(view) ?? view.layer
        layer?.backgroundColor = macBackground(view, paint, dark: macViewIsDark(view))
      }
    }
    let observations: [Any] = [
      paint.background_light,
      view.observe(\.effectiveAppearance) { view, _ in MainActor.assumeIsolated { refresh(view) } },
      view.observe(\.appearance) { view, _ in MainActor.assumeIsolated { refresh(view) } },
    ]
    layer.setValue(observations, forKey: key)
  }
#endif
