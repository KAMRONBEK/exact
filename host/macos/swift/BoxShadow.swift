import AppKit

// An outer shadow is a noninteractive sibling so the target's clip cannot cut it off.
private final class MacOuterShadowView: SceneIdentifiedView {
  struct Raster: Hashable {
    let color: UInt32
    let offset: CGSize
    let blur, corner, inset, spread: CGFloat
    var size: CGSize
    var scale: CGFloat = 1
    var space: CGColorSpace = macDeviceRGB

    func draw() -> CGImage? {
      let bounds = CGRect(origin: .zero, size: size)
      let box = bounds.insetBy(dx: inset, dy: inset)
      let rect = box.insetBy(dx: -spread, dy: -spread)
      guard color & 255 != 0, !rect.isEmpty else { return nil }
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
        // Spread changes the caster. The original border box still clips its shadow.
        func path(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
          let r = max(0, min(radius, min(rect.width, rect.height) / 2))
          return CGPath(roundedRect: rect, cornerWidth: r, cornerHeight: r, transform: nil)
        }
        ctx.addRect(bounds)
        ctx.addPath(path(box, corner))
        ctx.clip(using: .evenOdd)
        // Move the opaque fill off the bitmap so it cannot leak through the antialiased clip.
        ctx.translateBy(x: -width / scale, y: 0)
        ctx.addPath(path(rect, corner > 0 ? corner + spread : 0))
        ctx.fillPath()
      }
    }
  }

  weak var images: MacImageClockCache<Raster>?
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
    layer.contentsScale = key.scale
    layer.contentsGravity = w < 1 || h < 1 ? .resize : .bottomLeft
    layer.contentsCenter = CGRect(x: x, y: y, width: w, height: h)
    layer.contents = images?.image(for: key, key.draw)
  }
}

@MainActor final class MacBoxShadowHost {
  private struct Paint: Equatable {
    let wire: String
    let dark, hidden: Bool
    let size, bounds: CGSize
    let corner: CGFloat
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
    guard snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil,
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
    let base = row.map { MacBoxBorder(p: $0, dark: false).maxXRadius } ?? 0
    let paint = Paint(
      wire: wire, dark: host.isDarkAppearance, hidden: view.isHidden,
      size: frame.size, bounds: view.bounds.size, corner: base)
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
        let bounds = CGRect(origin: .zero, size: paint.bounds)
        let radius = min(base, min(bounds.width, bounds.height) / 2)
        shape.frame = bounds
        shape.cornerRadius = radius
        let offset = CGSize(width: dx, height: view.isFlipped ? dy : -dy)
        let sharp = blur == 0
        shape.fillColor = packedCGColor(sharp ? rgba : rgba | 255)
        shape.shadowColor = sharp ? nil : shape.fillColor
        shape.shadowOpacity = sharp ? 0 : Float(rgba & 255) / 255
        shape.shadowOffset = sharp ? .zero : offset
        shape.shadowRadius = blur / 2
        // The inverse path casts into the rounded cutout.
        let pad = max(blur * 2 + abs(spread) + max(abs(dx), abs(dy)) + 16, 32)
        let path = CGMutablePath()
        path.addRect(bounds.insetBy(dx: -pad, dy: -pad))
        var hole = bounds.insetBy(dx: spread, dy: spread)
        // A hard edge needs only the translated cutout and the authored fill alpha.
        if sharp { hole = hole.offsetBy(dx: offset.width, dy: offset.height) }
        if !hole.isEmpty {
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
          carrier.raster = .init(
            color: rgba, offset: CGSize(width: dx, height: dy),
            blur: blur, corner: min(base, min(frame.width, frame.height) / 2), inset: pad,
            spread: spread, size: target.size)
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
