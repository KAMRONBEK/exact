import AppKit

// The corner radii of a shadow, clockwise from the top left.
private struct MacShadowCorners: Hashable {
  var x, y: SIMD4<Float>
  var even: Bool { x.min() == x.max() && x == y }
  var largest: CGFloat { CGFloat(max(x.max(), y.max())) }

  func fitted(to size: CGSize) -> Self {
    let across = max(x[0] + x[1], x[3] + x[2], 0.001)
    let down = max(y[0] + y[3], y[1] + y[2], 0.001)
    let fit = min(1, Float(size.width) / across, Float(size.height) / down)
    return Self(x: x * fit, y: y * fit)
  }

  // The corners of the padding box, inside the top, right, bottom and left edges.
  func inside(_ edges: SIMD4<Float>) -> Self {
    let e = edges
    return Self(
      x: pointwiseMax(x - SIMD4(e[3], e[1], e[1], e[3]), .zero),
      y: pointwiseMax(y - SIMD4(e[0], e[0], e[2], e[2]), .zero))
  }

  // Fitted corners around `box` grown by `spread` (CSS Backgrounds 3 §7.1.1).
  @MainActor func path(in box: CGRect, spread: CGFloat = 0) -> CGPath {
    let rect = box.insetBy(dx: -spread, dy: -spread)
    guard !rect.isEmpty else { return CGMutablePath() }
    let s = Float(spread)
    func grow(_ r: Float) -> Float {
      s <= 0 || r >= s ? max(0, r + s) : r + s * (1 + pow(r / s - 1, 3))
    }
    var grown = self
    for i in 0..<4 { (grown.x[i], grown.y[i]) = (grow(x[i]), grow(y[i])) }
    return MacBoxBorder(x: grown.x, y: grown.y).path(in: rect)
  }
}

// An outer shadow is a noninteractive sibling so the target's clip cannot cut it off.
private final class MacOuterShadowView: SceneIdentifiedView {
  struct Raster: Hashable {
    let color: UInt32
    let offset: CGSize
    let blur, corner, inset, spread: CGFloat
    var uneven: MacShadowCorners?
    var size: CGSize
    var scale: CGFloat = 1
    var space: CGColorSpace = macDeviceRGB

    @MainActor func draw() -> CGImage? {
      let bounds = CGRect(origin: .zero, size: size)
      guard color & 255 != 0, !box.insetBy(dx: -spread, dy: -spread).isEmpty else { return nil }
      return macDrawBitmap(size, scale, space) { ctx in
        ctx.translateBy(x: 0, y: CGFloat(ctx.height) / scale)
        ctx.scaleBy(x: 1, y: -1)
        let width = CGFloat(ctx.width)
        // Adding the bitmap width first can round a negative half pixel toward zero.
        let dx = (offset.width * scale).rounded()
        let dy = (offset.height * scale).rounded()
        // Core Graphics measures the offset in bitmap coordinates, where up is positive.
        ctx.setShadow(
          offset: CGSize(width: dx + width, height: -dy),
          blur: blur * scale, color: packedCGColor(color))
        ctx.addRect(bounds)
        ctx.addPath(boxPath)
        ctx.clip(using: .evenOdd)
        // Move the opaque fill off the bitmap so it cannot leak through the antialiased clip.
        ctx.translateBy(x: -width / scale, y: 0)
        ctx.addPath(caster)
        ctx.fillPath()
      }
    }

    private var box: CGRect { CGRect(origin: .zero, size: size).insetBy(dx: inset, dy: inset) }
    private func rounded(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
      let r = max(0, min(radius, min(rect.width, rect.height) / 2))
      return CGPath(roundedRect: rect, cornerWidth: r, cornerHeight: r, transform: nil)
    }
    @MainActor private var boxPath: CGPath { uneven?.path(in: box) ?? rounded(box, corner) }
    // Spread changes the caster. The original border box still clips its shadow.
    @MainActor private var caster: CGPath {
      uneven?.path(in: box, spread: spread)
        ?? rounded(box.insetBy(dx: -spread, dy: -spread), corner > 0 ? corner + spread : 0)
    }

    static let maxPixels: CGFloat = 16_777_216, maxSide: CGFloat = 16384
    var isLarge: Bool {
      let (w, h) = (size.width * scale, size.height * scale)
      return w * h > Self.maxPixels || max(w, h) > Self.maxSide
    }

    /// Paint a shadow too large for one full-resolution bitmap. A hard shadow is a path. A soft
    /// one is a bitmap of reduced scale, and a mask keeps its edge at the box sharp.
    @MainActor func paint(_ layer: CAShapeLayer) {
      let rect = box.insetBy(dx: -spread, dy: -spread)
      (layer.path, layer.contents, layer.mask) = (nil, nil, nil)
      layer.contentsScale = scale
      guard color & 255 != 0, !rect.isEmpty else { return }
      let dx = (offset.width * scale).rounded() / scale
      let dy = (offset.height * scale).rounded() / scale
      var shift = CGAffineTransform(translationX: dx, y: dy)
      let caster = caster.copy(using: &shift)!
      guard blur > 0 else {
        layer.frame = CGRect(origin: .zero, size: size)
        layer.path = caster.subtracting(boxPath)
        layer.fillColor = packedCGColor(color)
        return
      }
      let extent = rect.offsetBy(dx: dx, dy: dy).insetBy(dx: -2 * blur - 4, dy: -2 * blur - 4)
      // A blur of 32 pixels is smooth when it is stretched, so a wider one needs no more.
      let fit = min(
        scale, 32 / blur, (Self.maxPixels / 4 / (extent.width * extent.height)).squareRoot(),
        (Self.maxSide - 1) / max(extent.width, extent.height))
      layer.frame = extent
      layer.contents = macDrawBitmap(extent.size, fit, space) { ctx in
        let width = CGFloat(ctx.width)
        ctx.translateBy(x: 0, y: CGFloat(ctx.height) / fit)
        ctx.scaleBy(x: 1, y: -1)
        ctx.setShadow(
          offset: CGSize(width: width, height: 0), blur: blur * fit, color: packedCGColor(color))
        ctx.translateBy(x: -width / fit - extent.minX, y: -extent.minY)
        ctx.addPath(caster)
        ctx.fillPath()
      }
      let mask = MacBoxBorder.suppress(CAShapeLayer())
      mask.contentsScale = scale
      mask.frame = CGRect(origin: .zero, size: extent.size)
      mask.bounds = extent
      mask.path = CGPath(rect: extent, transform: nil).subtracting(boxPath)
      layer.mask = mask
    }
  }

  weak var images: MacImageClockCache<Raster>?
  private var large: CAShapeLayer?
  private var painted: Raster?
  var raster: Raster? {
    didSet { if raster != oldValue { needsDisplay = true } }
  }

  override var wantsUpdateLayer: Bool { true }
  override func hitTest(_ point: NSPoint) -> NSView? { nil }
  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    needsDisplay = true
  }

  override func updateLayer() {
    guard let layer, var key = raster else { return }
    key.scale = macRasterScale(self, window?.backingScaleFactor ?? 2)
    key.space = macWindowRGBSpace(window)

    // Stretch only a uniform strip beyond both blurred corners.
    func slice(_ length: inout CGFloat, _ offset: CGFloat) -> (CGFloat, CGFloat) {
      let bend = max(key.corner, -key.spread)
      let cap = ceil(key.inset + bend + key.blur * 2 + 4 + abs(offset))
      guard length > 2 * cap + 2, key.scale.rounded() == key.scale,
        (length * key.scale).rounded() == length * key.scale
      else { return (0, 1) }
      length = 2 * cap + 2
      return (cap / length, 2 / length)
    }
    var size = key.size
    let (x, w) = slice(&size.width, key.offset.width)
    let (y, h) = slice(&size.height, key.offset.height)
    key.size = size
    guard !key.isLarge else {
      key.size = bounds.size
      let shape = large ?? MacBoxBorder.suppress(CAShapeLayer())
      if large == nil { layer.addSublayer(shape) }
      if painted != key { key.paint(shape) }
      (large, painted, layer.contents) = (shape, key, nil)
      return
    }
    large?.removeFromSuperlayer()
    (large, painted) = (nil, nil)
    layer.contentsScale = key.scale
    layer.contentsGravity = w < 1 || h < 1 ? .resize : .bottomLeft
    layer.contentsCenter = CGRect(x: x, y: y, width: w, height: h)
    layer.contents = images?.image(for: key) { key.draw() }
  }
}

@MainActor final class MacBoxShadowHost {
  private struct Paint: Equatable {
    let wire: String
    let dark, hidden: Bool
    let size, bounds: CGSize
    let corners: MacShadowCorners
    let edges: SIMD4<Float>
  }

  private final class Carriers {
    var paint: Paint?
    var position: (CGPoint, CGFloat, CGFloat)?
    var specs: [ShadowLayer] = []
    var outer: [MacOuterShadowView] = []
    var inset: [CAShapeLayer] = []
  }

  private let images = MacImageClockCache<MacOuterShadowView.Raster>(
    entries: 32, bytes: 4 << 20, small: 1 << 20, budget: 4 << 20, maxCost: 1 << 20)
  private var entries: [UInt32: Carriers] = [:]

  func outerCarriers(for id: UInt32) -> [NSView] { entries[id]?.outer ?? [] }

  func sync(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView) {
    // The uniform renderer draws every shadow itself.
    guard !macosIsUniform, snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil,
      let layer = view.layer, let parent = view.superview
    else { return retire(id) }
    let wire = snapshot.sideText(id, .boxshadow)
    let entry = entries[id] ?? Carriers()
    if entry.paint?.wire != wire {
      guard let decoded = ShadowWire.decode(wire) else { return retire(id) }
      entry.specs = decoded.reversed().filter { !$0.drop }
      entries[id] = entry
    }
    let frame = view.frame
    let row: ExactScenePaint? = snapshot.row(id, .paint)
    let border = row.map { MacBoxBorder(p: $0, dark: false) }
    let corners = MacShadowCorners(x: border?.x ?? .zero, y: border?.y ?? .zero)
    let paint = Paint(
      wire: wire, dark: host.isDarkAppearance, hidden: view.isHidden,
      size: frame.size, bounds: view.bounds.size, corners: corners,
      edges: border?.widths ?? .zero)
    let changed = paint != entry.paint
    let position = (frame.origin, view.alphaValue, layer.zPosition)
    if !changed, let previous = entry.position, previous == position,
      entry.outer.allSatisfy({ $0.superview === parent }),
      entry.inset.allSatisfy({ $0.superlayer === layer })
    {
      return
    }
    entry.position = position
    var outer = 0
    var inset = 0
    for spec in entry.specs {
      let rgba = paint.dark ? spec.darkRgba : spec.lightRgba
      let (dx, dy) = (CGFloat(spec.offsetX), CGFloat(spec.offsetY))
      let (blur, spread) = (CGFloat(spec.blur), CGFloat(spec.spread))
      if spec.inset {
        if inset == entry.inset.count {
          let shape = MacBoxBorder.suppress(CAShapeLayer())
          shape.masksToBounds = true
          shape.cornerCurve = .continuous
          shape.fillRule = .evenOdd
          entry.inset.append(shape)
        }
        let shape = entry.inset[inset]
        inset += 1
        if shape.superlayer !== layer {
          let index = (view as? SceneBoxView)?.fillLayer == nil ? inset - 1 : inset
          layer.insertSublayer(shape, at: UInt32(index))
        }
        guard changed else { continue }
        // The shadow falls inside the border, on the padding box.
        let (size, edges) = (paint.bounds, paint.edges)
        let (top, left) = (CGFloat(edges[0]), CGFloat(edges[3]))
        let padding = CGRect(
          x: left, y: top, width: max(0, size.width - left - CGFloat(edges[1])),
          height: max(0, size.height - top - CGFloat(edges[2])))
        let bounds = CGRect(origin: .zero, size: padding.size)
        let inner = corners.fitted(to: size).inside(edges)
        let uneven = inner.even ? nil : inner
        let radius = min(inner.largest, min(bounds.width, bounds.height) / 2)
        shape.frame = padding
        shape.cornerRadius = uneven == nil ? radius : 0
        // A box paints its own corners and has no mask for its shadows.
        if let uneven {
          let mask = shape.mask as? CAShapeLayer ?? MacBoxBorder.suppress(CAShapeLayer())
          mask.path = uneven.path(in: bounds)
          shape.mask = mask
        } else if shape.mask != nil {
          shape.mask = nil
        }
        let offset = CGSize(width: dx, height: view.isFlipped ? dy : -dy)
        let sharp = blur == 0
        shape.fillColor = packedCGColor(sharp ? rgba : rgba | 255)
        shape.shadowColor = sharp ? nil : shape.fillColor
        shape.shadowOpacity = sharp ? 0 : Float(rgba & 255) / 255
        shape.shadowRadius = blur / 2
        // The inverse path casts into the translated, rounded cutout. A hard edge is its own fill.
        let pad = max(blur * 2 + abs(spread) + max(abs(dx), abs(dy)) + 16, 32)
        // Cast from beside the box, so the opaque caster stays outside. Core Animation and
        // cacheDisplay disagree on the sign of a shadow's height, so only the width is used.
        let away = sharp ? 0 : ceil(bounds.width + 2 * pad)
        shape.shadowOffset = CGSize(width: away, height: 0)
        let path = CGMutablePath()
        path.addRect(bounds.insetBy(dx: -pad, dy: -pad).offsetBy(dx: -away, dy: 0))
        let box = bounds.offsetBy(dx: offset.width - away, dy: offset.height)
        let hole = box.insetBy(dx: spread, dy: spread)
        if let uneven {
          path.addPath(uneven.path(in: box, spread: -spread))
        } else if !hole.isEmpty {
          let r = max(0, min(radius - spread, min(hole.width, hole.height) / 2))
          path.addRoundedRect(in: hole, cornerWidth: r, cornerHeight: r)
        }
        shape.path = path
      } else if !paint.hidden {
        if outer == entry.outer.count {
          let carrier = MacOuterShadowView(frame: .zero)
          carrier.images = images
          entry.outer.append(carrier)
        }
        let carrier = entry.outer[outer]
        outer += 1
        let pad = ceil(blur * 2 + max(0, spread) + max(abs(dx), abs(dy)) + 4)
        let target = frame.insetBy(dx: -pad, dy: -pad)
        if carrier.frame.size != target.size {
          carrier.frame = target
        } else if carrier.frame.origin != target.origin {
          carrier.setFrameOrigin(target.origin)
        }
        if carrier.alphaValue != view.alphaValue { carrier.alphaValue = view.alphaValue }
        if carrier.layer?.zPosition != layer.zPosition {
          carrier.layer?.zPosition = layer.zPosition
        }
        if carrier.superview !== parent {
          parent.addSubview(carrier, positioned: .below, relativeTo: view)
          carrier.needsDisplay = true
          if let fade = layer.animation(forKey: "exact.opacity") {
            carrier.layer?.add(fade, forKey: "exact.opacity")
          }
        }
        if changed {
          let uneven = corners.even ? nil : corners.fitted(to: frame.size)
          carrier.raster = .init(
            color: rgba, offset: CGSize(width: dx, height: dy), blur: blur,
            corner: uneven?.largest ?? min(corners.largest, min(frame.width, frame.height) / 2),
            inset: pad, spread: spread, uneven: uneven, size: target.size)
        }
      }
    }
    while entry.outer.count > outer { entry.outer.removeLast().removeFromSuperview() }
    while entry.inset.count > inset { entry.inset.removeLast().removeFromSuperlayer() }
    entry.paint = paint
  }

  func retire(_ id: UInt32) {
    guard let entry = entries.removeValue(forKey: id) else { return }
    for v in entry.outer { v.removeFromSuperview() }
    for l in entry.inset { l.removeFromSuperlayer() }
  }
}
