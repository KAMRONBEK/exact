import AppKit
import QuartzCore

enum MacVectorInk {
  case pair(UInt32, UInt32)
  #if VECTOR_SYSTEM_COLOURS
    case role(UInt32)
  #endif

  fileprivate enum Visible: Hashable {
    case rgba(UInt32)
    #if VECTOR_SYSTEM_COLOURS
      case role(UInt32)
      case selection(CGColor)
    #endif
  }

  @MainActor fileprivate func visible(_ dark: Bool, in view: NSView) -> Visible {
    switch self {
    case .pair(let day, let night): return .rgba(dark ? night : day)
    #if VECTOR_SYSTEM_COLOURS
      case .role(let role):
        if let ink = macSelectionColour(view, role << 8, 0) { return .selection(ink) }
        return .role(role)
    #endif
    }
  }

  static func read(_ kind: UInt32, _ light: UInt32, _ dark: UInt32) -> Self? {
    #if VECTOR_SYSTEM_COLOURS
      if kind == 2 { return .role(light) }
    #endif
    return kind == 1 ? .pair(light, dark) : nil
  }
}

private struct VectorDrawing: Hashable {
  let site: UInt32
  let size: CGSize
  let scale: CGFloat
  let dark: Bool
  let srgb: Bool
  let tint: MacVectorInk.Visible?
  let system: CGColor?
  let rows: [MacVectorInk.Visible?]
  #if VECTOR_SYSTEM_COLOURS
    var appearance: NSAppearance.Name?
  #endif
}

final class MacVectorStore {
  // Catalogue aliases share geometry and a cache identity, including across different sites.
  fileprivate var records: [UInt32: (site: UInt32, record: VectorRecord)] = [:]
  @MainActor fileprivate private(set) var images: [VectorDrawing: CGImage] = [:]
  @MainActor private var order: [VectorDrawing] = []
  @MainActor private var head = 0

  @MainActor fileprivate func remember(_ image: CGImage, for key: VectorDrawing) {
    guard images.updateValue(image, forKey: key) == nil else { return }
    if order.count < 32 {
      order.append(key)
    } else {
      images.removeValue(forKey: order[head])
      order[head] = key
      head = (head + 1) & 31
    }
  }

  init(data: Data) {
    var at = 0
    func readU32() -> UInt32? {
      guard at + 4 <= data.count else { return nil }
      defer { at += 4 }
      return data.withUnsafeBytes {
        UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: at, as: UInt32.self))
      }
    }
    guard let count = readU32() else { return }
    for _ in 0..<count {
      guard let site = readU32(), let rawLen = readU32() else { break }
      let end = at + Int(rawLen)
      if rawLen == 0 {
        guard let target = readU32(), let shared = records[target] else { break }
        records[site] = shared
        continue
      }
      guard end <= data.count else { break }
      if let (rec, decoded) = try? VectorRecord.decode(data, range: at..<end), decoded == end {
        records[site] = (site, rec)
      }
      at = end
    }
  }
}

final class SceneVectorView: SceneDrawingView, MacAccessibilityLeaf {
  // The view can receive new geometry while its layers are absent.
  private struct BoundShape {
    var wire: String?, radius: CGFloat?, strokeWidth: CGFloat?, strokeOpacity: CGFloat?,
      dashOffset: CGFloat?, dashes: String?, path: CGPath?
  }
  private static let noActions: NSDictionary = [
    "transform": NSNull(), "sublayerTransform": NSNull(),
    "fillColor": NSNull(), "strokeColor": NSNull(), "path": NSNull(), "lineWidth": NSNull(),
    "lineDashPattern": NSNull(), "lineDashPhase": NSNull(), "hidden": NSNull(),
  ]

  private var store: MacVectorStore?
  private var drawing: VectorDrawing?
  private var rootLayer: CALayer?
  private var shapeLayers: [CALayer] = []
  private var rowColors: [MacVectorInk?] = []
  private var bindings: [Int: BoundShape] = [:]
  #if VECTOR_LOOPS
    /// The elements of the drawing in the scene, which the app sets before `configure`.
    var scene: [VectorPart] = []
    private var copies = VectorCopies()
    /// The record with a copy for each element inside a loop.
    private var record: VectorRecord?
  #else
    private var record: VectorRecord? { store?.records[site]?.record }
  #endif
  private var current: MacVectorInk?
  private var site: UInt32 = 0, label = ""
  var axHidden: Bool = false

  override func hitTest(_ point: NSPoint) -> NSView? { padHit(point) }

  private func display(_ image: CGImage?) {
    layer?.contents = image
    rootLayer?.removeFromSuperlayer()
    (rootLayer, shapeLayers) = (nil, [])
  }

  override func clearDisplay() {
    drawing = nil
    display(nil)
  }

  func resetForRecycle() {
    (store, axHidden, label) = (nil, false, "")
    #if VECTOR_LOOPS
      (scene, copies, record) = ([], VectorCopies(), nil)
    #endif
    if !axIdentifier.isEmpty { setAccessibilityIdentifier("") }
    if appearance != nil { appearance = nil }
    rowColors.removeAll(keepingCapacity: true)
    bindings.removeAll()
    clearDisplay()
  }

  func configure(
    site: UInt32, store: MacVectorStore, currentLight: UInt32, currentDark: UInt32,
    hasCurrent: Bool, currentKind: UInt32 = 1, label: String,
    rowProvider: (UInt32, UInt8, Int?) -> MacVectorInk?
  ) {
    guard let (id, rec) = store.records[site] else { return }
    if self.store !== store || self.site != id {
      (self.store, self.site) = (store, id)
      bindings.removeAll()
      clearDisplay()
      #if VECTOR_LOOPS
        (copies, record) = (VectorCopies(), rec)
      #endif
    }
    current = hasCurrent ? .read(currentKind, currentLight, currentDark) : nil
    rowColors.removeAll(keepingCapacity: true)
    #if VECTOR_LOOPS
      followLoops()
      rowColors += Array(repeating: nil, count: record?.rows.count ?? 0)
      for row in record.map({ copies.supplies(scene, $0) }) ?? [] {
        rowColors[row.row] = rowProvider(row.part, row.what, row.shape)
      }
    #else
      rowColors.reserveCapacity(rec.rows.count)
      for (index, row) in rec.rows.enumerated() {
        rowColors.append(rowProvider(row.site, row.what, rec.boundShapes[index]))
      }
    #endif
    self.label = label.isEmpty ? (rec.label ?? "") : label
    if !bounds.isEmpty && (window != nil || isLive(rec)) {
      repaint()
    } else {
      needsDisplay = true
    }
  }

  /// Whether the drawing has layers of its own, instead of a picture that others share.
  private func isLive(_ record: VectorRecord) -> Bool {
    #if VECTOR_LOOPS
      if record.hasLoops { return true }
    #endif
    return !record.boundShapes.isEmpty
  }

  #if VECTOR_LOOPS
    private func followLoops() {
      guard record?.hasLoops == true else { return }
      copies.follow(scene, in: &record!)
      // Another element can take the place of one that left.
      for copy in copies.removed { copy.nodes.forEach { bindings[$0] = nil } }
      if !copies.added.isEmpty || !copies.removed.isEmpty { drawing = nil }
      guard rootLayer != nil else { return }
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      copies.arrange(&shapeLayers, new: copies.added) { makeLayer($0, record!.nodes[$0]) }
      CATransaction.commit()
    }
  #endif

  private func shapeLayer(_ node: Int) -> CAShapeLayer? {
    shapeLayers.isEmpty ? nil : shapeLayers[node] as? CAShapeLayer
  }

  private func setOutline(_ node: Int, _ path: CGPath) {
    bindings[node, default: BoundShape()].path = path
    guard let layer = shapeLayer(node) else { return }
    layer.path = path
    #if VECTOR_DASHES
      if let baked = bakedNode(node) { dash(node, baked, layer) }
    #endif
  }

  #if VECTOR_DASHES
    private func bakedNode(_ node: Int) -> VectorNode? { record?.nodes[node] }

    /// The shape with the values that its bindings have now.
    private func boundShape(_ node: Int, _ baked: VectorShape) -> VectorShape {
      let bound = bindings[node]
      var s = baked
      s.width = bound?.strokeWidth ?? s.width
      s.dashOffset = bound?.dashOffset ?? s.dashOffset
      if let list = bound?.dashes { s.setDashes(list) }
      return s
    }

    /// Cuts the dashes of a shape along the outline that it has now.
    private func dash(_ node: Int, _ baked: VectorNode, _ layer: CAShapeLayer) {
      guard let s = baked.shape, baked.dashed else { return }
      layer.dash(boundShape(node, s), along: bindings[node]?.path ?? s.path)
    }

    func setDashOffset(_ node: Int, _ offset: CGFloat) {
      guard bindings[node]?.dashOffset != offset, let shape = bakedNode(node)?.shape else { return }
      bindings[node, default: BoundShape()].dashOffset = offset
      guard let layer = shapeLayer(node) else { return }
      layer.lineDashPhase = boundShape(node, shape).phase(offset) * layer.dashUnit
    }

    /// Set the dash list after the outline in the text of a scene row.
    func setDashes(_ node: Int, _ text: String) {
      let list = outlineAndDashes(text).1
      guard bindings[node]?.dashes != list, let shape = bakedNode(node)?.shape else { return }
      bindings[node, default: BoundShape()].dashes = list
      shapeLayer(node)?.setDashes(boundShape(node, shape))
    }
  #endif

  func setPath(_ node: Int, _ wire: String) {
    #if VECTOR_DASHES
      let wire = bindings[node]?.dashes == nil ? wire : outlineAndDashes(wire).0
    #endif
    guard bindings[node]?.wire != wire else { return }
    bindings[node, default: BoundShape()].wire = wire
    guard let data = Data(base64Encoded: wire), let decoded = try? VectorRecord.decodeOutline(data),
      decoded.nodes.count == 1, let shape = decoded.nodes[0].shape
    else { return setOutline(node, CGMutablePath()) }
    setOutline(node, shape.path)
  }

  func setRadius(_ node: Int, _ radius: CGFloat) {
    // The baked unit circle retains its centre even when the live path is empty.
    guard bindings[node]?.radius != radius,
      let box = record?.nodes[node].shape?.path.boundingBoxOfPath
    else { return }
    bindings[node, default: BoundShape()].radius = radius
    guard radius > 0, max(abs(box.midX), abs(box.midY)) + radius <= runtimeMaxCoord else {
      return setOutline(node, CGMutablePath())
    }
    let rect = CGRect(
      x: box.midX - radius, y: box.midY - radius, width: 2 * radius, height: 2 * radius)
    setOutline(node, CGPath(ellipseIn: rect, transform: nil))
  }

  func setStrokeWidth(_ node: Int, _ value: CGFloat) {
    let width = value >= 0 && value <= runtimeMaxStrokeWidth ? value : 0
    guard bindings[node]?.strokeWidth != width else { return }
    bindings[node, default: BoundShape()].strokeWidth = width
    #if VECTOR_DASHES
      let scale = bakedNode(node)?.dashed == true ? dashScale : 1
      shapeLayer(node)?.lineWidth = width * scale
    #else
      shapeLayer(node)?.lineWidth = width
    #endif
  }

  func setStrokeOpacity(_ node: Int, _ value: CGFloat) {
    let opacity = value.isFinite ? min(1, max(0, value)) : 0
    guard bindings[node]?.strokeOpacity != opacity else { return }
    bindings[node, default: BoundShape()].strokeOpacity = opacity
    drawing = nil
  }

  private func makeLayers(for rec: VectorRecord) -> CALayer {
    let root = CALayer()
    root.anchorPoint = .zero
    root.setValue(Self.noActions, forKey: #keyPath(CALayer.actions))
    for (index, node) in rec.nodes.enumerated() {
      #if VECTOR_LOOPS
        if rec.isTemplate(index) || copies.has(index) {
          shapeLayers.append(CALayer())
          continue
        }
      #endif
      let l = makeLayer(index, node)
      (node.parent.map { shapeLayers[$0] } ?? root).addSublayer(l)
      shapeLayers.append(l)
    }
    #if VECTOR_LOOPS
      copies.arrange(&shapeLayers, new: copies.all) { makeLayer($0, rec.nodes[$0]) }
    #endif
    return root
  }

  private func makeLayer(_ index: Int, _ node: VectorNode) -> CALayer {
    let l: CALayer =
      node.shape.map { s in
        let bound = bindings[index]
        let shape = CAShapeLayer()
        (shape.path, shape.fillRule) = (bound?.path ?? s.path, s.evenOdd ? .evenOdd : .nonZero)
        shape.lineWidth = bound?.strokeWidth ?? s.width
        shape.lineCap = s.cap == .round ? .round : (s.cap == .square ? .square : .butt)
        shape.lineJoin = s.join == .round ? .round : (s.join == .bevel ? .bevel : .miter)
        shape.miterLimit = s.miter
        #if VECTOR_DASHES
          dash(index, node, shape)
        #endif
        shape.setValue(Self.noActions, forKey: #keyPath(CALayer.actions))
        return shape
      } ?? CALayer()
    (l.anchorPoint, l.opacity) = (.zero, node.opacity)
    #if VECTOR_DASHES
      l.setAffineTransform(node.dashed ? node.reduced : node.transform ?? .identity)
    #else
      if let t = node.transform { l.setAffineTransform(t) }
    #endif
    return l
  }

  private var rasterScale: CGFloat {
    window.map { macRasterScale(self, $0.backingScaleFactor) } ?? layer?.contentsScale ?? 1
  }

  override func updateLayer() { repaint() }

  override func repaint() {
    if macosIsUniform || isHiddenOrHasHiddenAncestor { clearDisplay() } else { drawLayers() }
  }

  /// Draws a hidden view too. A status item takes its picture from one.
  func drawLayers() {
    guard let store, let layer else { return }
    guard !bounds.isEmpty else { return clearDisplay() }
    let appearance = macViewAppearance(self)
    let (dark, scale) = (macAppearanceIsDark(appearance), rasterScale)
    let tint = current?.visible(dark, in: self)
    let rows = rowColors.map { $0?.visible(dark, in: self) }
    let space = macTemplateSpace(self)
    var key = VectorDrawing(
      site: site, size: bounds.size, scale: scale, dark: dark, srgb: space != nil, tint: tint,
      system: tint == nil || rows.contains(nil) ? macLabelInk(appearance) : nil, rows: rows)
    #if VECTOR_SYSTEM_COLOURS
      key.appearance = appearance.name
    #endif
    guard key != drawing else { return }
    drawing = key
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    if layer.contentsScale != scale { layer.contentsScale = scale }
    guard let rec = record else { return }
    if !isLive(rec), let image = store.images[key] { return display(image) }
    layer.contents = nil
    let root = rootLayer ?? makeLayers(for: rec)
    if root.superlayer !== layer {
      rootLayer = root
      layer.addSublayer(root)
      layer.masksToBounds = true
    }
    root.bounds = CGRect(origin: .zero, size: key.size)
    if root.contentsScale != scale { root.contentsScale = scale }
    root.sublayerTransform = CATransform3DMakeAffineTransform(rec.viewBoxTransform(key.size))
    func resolve(_ paint: VectorPaint, opacity: CGFloat) -> CGColor? {
      let rgba: UInt32?
      switch paint {
      #if VECTOR_SYSTEM_COLOURS
        case .system(let colour):
          var ink: CGColor?
          appearance.performAsCurrentDrawingAppearance { ink = colour.cgColor }
          guard let ink else { return nil }
          return opacity < 1 ? ink.copy(alpha: ink.alpha * opacity) : ink
      #endif
      case .none: return nil
      case .color(let l, let d): rgba = dark ? d : l
      case .current, .row:
        let ink: MacVectorInk.Visible?
        if case .row(let index) = paint { ink = key.rows[index] } else { ink = key.tint }
        switch ink {
        case .none: rgba = nil
        case .rgba(let value): rgba = value
        #if VECTOR_SYSTEM_COLOURS
          case .selection(let colour):
            return opacity < 1 ? colour.copy(alpha: colour.alpha * opacity) : colour
          case .role(let id):
            guard let colour = systemColour(id) else { return nil }
            return resolve(.system(colour), opacity: opacity)
        #endif
        }
      }
      guard let base = rgba.map(packedCGColor) ?? key.system else { return nil }
      return opacity < 1 ? base.copy(alpha: base.alpha * opacity) : base
    }
    for (index, layer) in shapeLayers.enumerated() {
      if layer.contentsScale != scale { layer.contentsScale = scale }
      guard let s = rec.nodes[index].shape, let shape = layer as? CAShapeLayer else { continue }
      shape.fillColor = resolve(s.fill, opacity: s.fillOpacity)
      shape.strokeColor = resolve(
        s.stroke, opacity: bindings[index]?.strokeOpacity ?? s.strokeOpacity)
    }
    // Keep bound shapes, system ink and fractional geometry live. At most 32 RGBA icons of 64² pixels.
    guard !isLive(rec), key.system == nil, key.rows.count <= 8,
      let w = Int(exactly: key.size.width * scale), let h = Int(exactly: key.size.height * scale),
      (1...64).contains(w), (1...64).contains(h)
    else { return }
    let image: CGImage? = autoreleasepool {
      guard let ctx = macBitmapContext(w, h, 1, space ?? macDeviceRGB) else { return nil }
      ctx.translateBy(x: 0, y: CGFloat(h))
      ctx.scaleBy(x: scale, y: -scale)
      root.render(in: ctx)
      return ctx.makeImage()
    }
    guard let image else { return }
    store.remember(image, for: key)
    display(image)
  }

  override func layout() {
    super.layout()
    if bounds.isEmpty {
      clearDisplay()
    } else if drawing?.size != bounds.size || drawing?.scale != rasterScale {
      if let record, isLive(record) { repaint() } else { needsDisplay = true }
    }
  }

  override func isAccessibilityElement() -> Bool { !axHidden && !label.isEmpty }
  override func accessibilityLabel() -> String? { label.isEmpty ? nil : label }
  override func accessibilityRole() -> NSAccessibility.Role? { .image }
}
