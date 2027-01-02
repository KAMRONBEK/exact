// Draws a vector record into its bounds with Core Animation shape layers.
//
// One layer per record node: a group is a CALayer (its opacity composites
// the group as one, SVG 2 §13.6), a shape a CAShapeLayer with its path in
// user units. The viewBox transform sits on one root layer, so a stroke
// width in user units is scaled once, by the same transform as the path
// (non-uniform scales included). A colour change, from light to dark, the
// inherited text colour or a row, sets layer colours and redraws nothing.
import UIKit

#if canImport(Accessibility)
  import Accessibility
#endif

public struct ChartScrubTarget: Equatable {
  public let x: CGFloat
  public let y: CGFloat
  public let seriesIdx: UInt32
  public let pointIdx: UInt32
  public let label: String
  /// Original axis values. A drawing-only target cannot describe a data point.
  public let dataPoint: CGPoint?

  public init(
    x: CGFloat, y: CGFloat, seriesIdx: UInt32, pointIdx: UInt32, label: String,
    dataPoint: CGPoint? = nil
  ) {
    self.x = x
    self.y = y
    self.seriesIdx = seriesIdx
    self.pointIdx = pointIdx
    self.label = label
    self.dataPoint = dataPoint
  }

  public static func nearest(_ targets: [ChartScrubTarget], atX x: CGFloat) -> ChartScrubTarget? {
    guard !targets.isEmpty, x.isFinite else { return nil }
    var lo = 0
    var hi = targets.count
    while lo < hi {
      let mid = (lo + hi) >> 1
      if targets[mid].x < x { lo = mid + 1 } else { hi = mid }
    }
    if lo == 0 { return targets[0] }
    if lo >= targets.count { return targets[targets.count - 1] }
    let l = targets[lo - 1]
    let r = targets[lo]
    return abs(x - l.x) <= abs(r.x - x) ? l : r
  }
}

public final class VectorView: UIView {
  private var record: VectorRecord
  private let root = CALayer()
  private var layers: [CALayer] = []
  private var metricValues: [Int: CGFloat] = [:]
  private var pathWires: [Int: String] = [:]
  private var rowColors: [UIColor?]
  private var laidOutSize: CGSize?
  #if VECTOR_LOOPS
    private var copies = VectorCopies()
    /// While set, a change of colour waits, so that many rows need one pass over the layers.
    private var gathers = false
    private var repaints = false
  #endif
  private var gradientLayer: CAGradientLayer?
  private var scrubReticle: CAShapeLayer?
  private var scrubRecognizer: UIPanGestureRecognizer?
  private var chartSeries: [ChartScrubTarget] = []
  private var scrubTargets: [ChartScrubTarget] = []
  private var chartTitle: String?
  public var onScrub: ((ChartScrubTarget?) -> Void)?
  #if VECTOR_MOTION
    /// Set by the app. A change without it shows at once.
    public var animation: VectorAnimation?
    /// The last valid outline of each shape that moves. A flat one is not in the model.
    private var outlines: [Int: CGPath] = [:]
    private var dashLists: [Int: String] = [:]
  #endif
  #if VECTOR_SEEDS
    public private(set) var geometryWrites = 0
    public private(set) var paintPasses = 0
    public private(set) var layerWrites = 0
    public var layerCount: Int { layers.count }
  #endif

  /// The inherited text colour, which `currentColor` reads.
  public var textColor: UIColor = .label {
    didSet { if !oldValue.isEqual(textColor) { repaint() } }
  }

  #if VECTOR_SEEDS
    /// A seeded mutation, set only by the trial's checks.
    static let seed: String = {
      if let value = ProcessInfo.processInfo.environment["VECTOR_SEED"] { return value }
      let args = CommandLine.arguments
      return args.firstIndex(of: "--vector-seed").flatMap {
        $0 + 1 < args.count ? args[$0 + 1] : nil
      } ?? ""
    }()
  #endif

  public init(record: VectorRecord) {
    self.record = record
    rowColors = Array(repeating: nil, count: record.rows.count)
    super.init(frame: .zero)
    clipsToBounds = true
    isOpaque = false
    root.anchorPoint = .zero
    layer.addSublayer(root)
    buildSublayers(for: record)
    updateAccessibility(for: record)
    repaint()
  }

  /// Update the displayed `VectorRecord` in place, reusing existing `CAShapeLayer`s inside
  /// `CATransaction.setDisableActions(true)` when the node structure matches (`LLP 1219.002` D2).
  public func update(record newRecord: VectorRecord) {
    let canReuse =
      newRecord.nodes.count == record.nodes.count
      && layers.count == newRecord.nodes.count
      && zip(record.nodes, newRecord.nodes).allSatisfy { oldNode, newNode in
        (oldNode.shape != nil) == (newNode.shape != nil) && oldNode.parent == newNode.parent
      }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    if newRecord.rows.count != rowColors.count {
      rowColors = Array(repeating: nil, count: newRecord.rows.count)
    }
    pathWires.removeAll()
    metricValues.removeAll()
    #if VECTOR_MOTION
      outlines.removeAll()
      dashLists.removeAll()
    #endif
    self.record = newRecord
    if canReuse {
      for (node, layer) in zip(newRecord.nodes, layers) {
        #if VECTOR_MOTION
          layer.removeAllAnimations()
        #endif
        applyGeometry(node, to: layer)
      }
    } else {
      for sub in root.sublayers ?? [] { sub.removeFromSuperlayer() }
      layers.removeAll(keepingCapacity: true)
      buildSublayers(for: newRecord)
    }
    if bounds.size != .zero {
      let t = newRecord.viewBoxTransform(bounds.size)
      root.setAffineTransform(t)
      if let grad = gradientLayer,
        let firstShape = layers.first(where: { $0 is CAShapeLayer }) as? CAShapeLayer
      {
        grad.frame = bounds
        if let mask = grad.mask as? CAShapeLayer {
          mask.path = firstShape.path
          mask.setAffineTransform(t)
        }
      }
    }
    updateAccessibility(for: newRecord)
    CATransaction.commit()
    repaint()
  }

  private func buildSublayers(for rec: VectorRecord) {
    layers.reserveCapacity(rec.nodes.count)
    for node in rec.nodes {
      #if VECTOR_LOOPS
        if rec.isTemplate(layers.count) {
          layers.append(CALayer())
          continue
        }
      #endif
      let l = makeLayer(node)
      (node.parent.map { layers[$0] } ?? root).addSublayer(l)
      layers.append(l)
    }
  }

  private func makeLayer(_ node: VectorNode) -> CALayer {
    #if VECTOR_GRADIENTS
      let l =
        node.gradient != nil
        ? VectorGradientLayer() : node.shape != nil ? CAShapeLayer() : CALayer()
    #else
      let l: CALayer = node.shape != nil ? CAShapeLayer() : CALayer()
    #endif
    l.anchorPoint = .zero
    applyGeometry(node, to: l)
    return l
  }

  #if VECTOR_LOOPS
    /// Gives each element that the scene has in a loop its own layers, in the order of the scene.
    /// `set` then supplies each row.
    public func follow(_ scene: [VectorPart], set: (VectorSupply) -> Void) {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      copies.follow(scene, in: &record)
      rowColors += Array(repeating: nil, count: record.rows.count - rowColors.count)
      for copy in copies.added {
        for row in copy.rows { (rowColors[row], metricValues[row]) = (nil, nil) }
        for node in copy.nodes {
          pathWires[node] = nil
          #if VECTOR_MOTION
            (outlines[node], dashLists[node]) = (nil, nil)
          #endif
        }
      }
      copies.arrange(&layers, new: copies.added) { node in
        let layer = makeLayer(record.nodes[node])
        // A transition of the colour has nothing to start from.
        (layer as? CAShapeLayer)?.fillColor = nil
        return layer
      }
      (gathers, repaints) = (true, !copies.added.isEmpty)
      copies.supplies(scene, record).forEach(set)
      gathers = false
      if repaints { repaint(moves: true) }
      CATransaction.commit()
    }
  #endif

  private func applyGeometry(_ node: VectorNode, to l: CALayer) {
    #if VECTOR_GRADIENTS
      let gradient = l as? VectorGradientLayer
      let outline = gradient == nil ? l as? CAShapeLayer : CAShapeLayer()
    #else
      let outline = l as? CAShapeLayer
    #endif
    if let s = node.shape, let shape = outline {
      shape.path = s.path
      shape.fillRule = s.evenOdd ? .evenOdd : .nonZero
      shape.lineWidth = s.width
      shape.lineCap = s.cap == .round ? .round : (s.cap == .square ? .square : .butt)
      shape.lineJoin = s.join == .round ? .round : (s.join == .bevel ? .bevel : .miter)
      shape.miterLimit = s.miter
      #if VECTOR_MOTION
        shape.dash(s, along: s.path)
      #endif
      #if VECTOR_SEEDS
        if Self.seed == "butt" { shape.lineCap = .butt }
        if Self.seed == "nonzero" { shape.fillRule = .nonZero }
      #endif
    }
    #if VECTOR_CLIPS
      l.mask = node.clip.map { path in
        let mask = CAShapeLayer()
        mask.path = path
        mask.anchorPoint = .zero
        let box = path.boundingBoxOfPath
        if !box.isNull {
          mask.bounds = box
          mask.position = box.origin
        }
        #if VECTOR_MOTION
          if node.dashed { mask.enlarge() }
        #endif
        return mask
      }
    #endif
    #if VECTOR_GRADIENTS
      // The record moves a clip to an enclosing group, so the mask is free.
      if let s = node.shape, let outline { gradient?.setOutline(s, outline) }
    #endif
    #if VECTOR_MOTION
      l.setAffineTransform(node.dashed ? node.reduced : node.transform ?? .identity)
    #else
      l.setAffineTransform(node.transform ?? .identity)
    #endif
    l.opacity = node.opacity
  }

  private func updateAccessibility(for rec: VectorRecord) {
    if let label = rec.label {
      isAccessibilityElement = true
      accessibilityLabel = label
      accessibilityTraits = .image
    } else {
      isAccessibilityElement = false
      accessibilityElementsHidden = true
    }
  }

  @available(*, unavailable)
  public required init?(coder: NSCoder) { fatalError("VectorView is built from a record") }

  /// Update only the owning shape. The catalogue keeps a unit circle so
  /// its centre survives a transition through a zero radius.
  public func setMetric(_ index: Int, value: CGFloat) {
    guard let node = record.boundShapes[index], let layer = layers[node] as? CAShapeLayer,
      let shape = record.nodes[node].shape, metricValues[index] != value
    else { return }
    #if VECTOR_MOTION
      let old = metricValues[index]
    #endif
    metricValues[index] = value
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    switch record.rows[index].what {
    case 4:
      let box = shape.path.boundingBoxOfPath
      let drawn = value > 0 && max(abs(box.midX), abs(box.midY)) + value <= runtimeMaxCoord
      let rect = CGRect(
        x: box.midX - value, y: box.midY - value, width: 2 * value, height: 2 * value)
      if drawn {
        layer.path = CGPath(ellipseIn: rect, transform: nil)
      } else {
        layer.path = CGMutablePath()
      }
      #if VECTOR_MOTION
        let point = value == 0 ? CGPath(ellipseIn: rect, transform: nil) : nil
        reshape(node, layer, drawn ? layer.path : point, closed: true)
      #endif
    case 5:
      let width = value >= 0 && value <= runtimeMaxStrokeWidth ? value : 0
      record.nodes[node].shape?.width = width
      #if VECTOR_MOTION
        layer.lineWidth = record.nodes[node].dashed ? width * dashScale : width
      #else
        layer.lineWidth = width
      #endif
    case 6:
      let opacity = value.isFinite ? min(1, max(0, value)) : 0
      record.nodes[node].shape?.strokeOpacity = opacity
      let trait = traitCollection
      layer.strokeColor = color(
        shape.stroke, opacity, trait: trait, dark: trait.userInterfaceStyle == .dark)
      #if VECTOR_MOTION
        layer.fade(from: shape.strokeOpacity, to: opacity)
      #endif
    #if VECTOR_MOTION
      case 7:
        // An offset without its whole periods has lost the way it came.
        let moves = [old, value].allSatisfy { $0.map { abs($0) <= runtimeMaxCoord } ?? false }
        let timing = moves ? record.nodes[node].motion[.dashOffset] : nil
        record.nodes[node].shape?.dashOffset = value
        layer.shift(to: shape.phase(value) * layer.dashUnit, timing, by: animation)
    #endif
    default: break
    }
  }

  #if VECTOR_MOTION
    /// Set the dash list after the outline in the text of a scene row.
    public func setDashes(_ node: Int, _ text: String) {
      let list = outlineAndDashes(text).1
      guard dashLists[node] != list, let layer = layers[node] as? CAShapeLayer,
        var shape = record.nodes[node].shape
      else { return }
      dashLists[node] = list
      shape.setDashes(list)
      record.nodes[node].shape = shape
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      layer.setDashes(shape)
      CATransaction.commit()
    }
  #endif

  /// A missing or invalid outline must not leave the previous chart visible.
  public func setPath(_ node: Int, wire: String) {
    #if VECTOR_MOTION
      let wire = dashLists[node] == nil ? wire : outlineAndDashes(wire).0
    #endif
    guard layers.indices.contains(node), let layer = layers[node] as? CAShapeLayer,
      pathWires[node] != wire
    else { return }
    pathWires[node] = wire
    let path: CGPath
    #if VECTOR_MOTION
      var (outline, closed): (CGPath?, Bool) = (nil, false)
    #endif
    if let data = Data(base64Encoded: wire), let decoded = try? VectorRecord.decodeOutline(data),
      decoded.nodes.count == 1, let shape = decoded.nodes[0].shape
    {
      #if VECTOR_MOTION
        (outline, closed) = (shape.path, shape.closed)
        path = shape.closed && shape.path.isFlat ? CGMutablePath() : shape.path
      #else
        path = shape.path
      #endif
    } else {
      path = CGMutablePath()
    }
    record.nodes[node].shape?.path = path
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    layer.path = path
    #if VECTOR_MOTION
      reshape(node, layer, outline, closed: closed)
    #endif
    CATransaction.commit()
  }

  #if VECTOR_MOTION
    /// Follow the outline that the layer of a shape now has.
    private func reshape(_ node: Int, _ layer: CAShapeLayer, _ outline: CGPath?, closed: Bool) {
      var outline = outline
      if let shape = record.nodes[node].shape, record.nodes[node].dashed, let path = layer.path {
        layer.redash(shape, along: path)
        outline = outline?.enlarged
      }
      guard let timing = record.nodes[node].motion[.outline] else { return }
      layer.reshape(from: outlines[node], to: outline, closed: closed, timing, by: animation)
      outlines[node] = outline
    }
  #endif

  public static func paintColour(_ tag: UInt32, _ light: UInt32, _ dark: UInt32) -> UIColor {
    if tag == 0 { return .label }
    #if VECTOR_SYSTEM_COLOURS
      if tag == 2, let colour = systemColour(light) {
        return UIColor { traits in
          let base = UITraitCollection(userInterfaceLevel: .base)
          return colour.resolvedColor(with: UITraitCollection(traitsFrom: [traits, base]))
        }
      }
    #endif
    return UIColor { traits in
      let value = traits.userInterfaceStyle == .dark ? dark : light
      return UIColor(
        red: CGFloat(value >> 24 & 255) / 255, green: CGFloat(value >> 16 & 255) / 255,
        blue: CGFloat(value >> 8 & 255) / 255, alpha: CGFloat(value & 255) / 255)
    }
  }

  /// Set a row's colour (a fill, stroke or `color` bound to state).
  public func setRow(_ index: Int, color: UIColor?) {
    guard rowColors[index] != color else { return }
    rowColors[index] = color
    #if VECTOR_LOOPS
      guard !gathers else {
        repaints = true
        return
      }
    #endif
    #if VECTOR_MOTION
      repaint(moves: true)
    #else
      repaint()
    #endif
  }

  public override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    #if VECTOR_SEEDS
      if Self.seed == "stale-theme" { return }
    #endif
    #if VECTOR_SYSTEM_COLOURS
      if traitCollection.hasDifferentColorAppearance(comparedTo: previous) { repaint() }
    #else
      if previous?.userInterfaceStyle != traitCollection.userInterfaceStyle { repaint() }
    #endif
    #if VECTOR_GRADIENTS
      if previous?.displayScale != traitCollection.displayScale { paintGradients() }
    #endif
  }

  public override func layoutSubviews() {
    super.layoutSubviews()
    guard laidOutSize != bounds.size else { return }
    laidOutSize = bounds.size
    #if VECTOR_SEEDS
      geometryWrites += 1
    #endif
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    var t = record.viewBoxTransform(bounds.size)
    #if VECTOR_SEEDS
      if Self.seed == "alignment" { t.tx += 3 }
    #endif
    root.setAffineTransform(t)
    #if VECTOR_SEEDS
      if Self.seed == "stroke-twice" {
        for (node, l) in zip(record.nodes, layers) {
          (l as? CAShapeLayer)?.lineWidth = (node.shape?.width ?? 0) * t.a
        }
      }
    #endif
    #if VECTOR_GRADIENTS
      paintGradients()
    #endif
    CATransaction.commit()
  }

  private func color(
    _ p: VectorPaint, _ alpha: CGFloat, trait: UITraitCollection, dark: Bool
  ) -> CGColor? {
    var c: UIColor?
    switch p {
    case .none: return nil
    case .current:
      c = textColor
      #if VECTOR_SEEDS
        if Self.seed == "current-light" {
          c = textColor.resolvedColor(with: UITraitCollection(userInterfaceStyle: .light))
        }
      #endif
    case .color(let light, let darkValue):
      let v = dark ? darkValue : light
      return CGColor(
        srgbRed: CGFloat(v >> 24) / 255, green: CGFloat((v >> 16) & 0xff) / 255,
        blue: CGFloat((v >> 8) & 0xff) / 255, alpha: CGFloat(v & 0xff) / 255 * alpha)
    case .row(let i): c = rowColors[i]
    #if VECTOR_SYSTEM_COLOURS
      // A box paints the pair of the base level in a sheet too, and so does the web.
      case .system(let colour):
        let base = UITraitCollection(userInterfaceLevel: .base)
        c = colour.resolvedColor(with: UITraitCollection(traitsFrom: [trait, base]))
    #endif
    }
    guard let resolved = c?.resolvedColor(with: trait).cgColor else { return nil }
    return alpha == 1 ? resolved : resolved.copy(alpha: resolved.alpha * alpha)
  }

  /// Only a row moves a colour. A theme or an inherited colour changes at once.
  private func repaint(moves: Bool = false) {
    #if VECTOR_SEEDS
      paintPasses += 1
    #endif
    let trait = traitCollection
    let dark = trait.userInterfaceStyle == .dark
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    for (node, l) in zip(record.nodes, layers) {
      guard let s = node.shape, let shape = l as? CAShapeLayer else { continue }
      #if VECTOR_SEEDS
        layerWrites += 1
      #endif
      #if VECTOR_MOTION
        let motion = moves ? node.motion : [:]
        let fill = color(s.fill, s.fillOpacity, trait: trait, dark: dark)
        shape.paint(.fill, fill, motion[.fill], by: animation)
        let stroke = color(s.stroke, s.strokeOpacity, trait: trait, dark: dark)
        shape.paint(.stroke, stroke, motion[.stroke], by: animation)
      #else
        shape.fillColor = color(s.fill, s.fillOpacity, trait: trait, dark: dark)
        shape.strokeColor = color(s.stroke, s.strokeOpacity, trait: trait, dark: dark)
      #endif
      #if VECTOR_SEEDS
        if Self.seed == "fill" && s.fill == .none { shape.fillColor = textColor.cgColor }
      #endif
    }
    #if VECTOR_GRADIENTS
      paintGradients()
    #endif
    CATransaction.commit()
  }

  #if VECTOR_GRADIENTS
    /// Redraw the gradients whose colours or size on screen changed.
    private func paintGradients() {
      let trait = traitCollection
      let dark = trait.userInterfaceStyle == .dark
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      for (node, l) in zip(record.nodes, layers) {
        (l as? VectorGradientLayer)?.paint(node, in: layer, scale: max(1, trait.displayScale)) {
          color($0, $1, trait: trait, dark: dark)
        }
      }
      CATransaction.commit()
    }
  #endif

  /// Supply points in series order. Only pointer lookup uses the projected x order.
  /// Scrubbing reads `targets` in O(log P) on the UI thread with zero engine wakes (LLP 1172.012 E5).
  public func configureChartOverlay(
    gradientTop: UIColor?,
    gradientBottom: UIColor?,
    targets: [ChartScrubTarget],
    title: String?
  ) {
    chartTitle = title
    chartSeries = targets
    scrubTargets = targets.sorted { $0.x < $1.x || ($0.x == $1.x && $0.pointIdx < $1.pointIdx) }
    gradientLayer?.removeFromSuperlayer()
    gradientLayer = nil
    if let top = gradientTop, let bottom = gradientBottom,
      let firstShape = layers.first(where: { $0 is CAShapeLayer }) as? CAShapeLayer
    {
      let grad = CAGradientLayer()
      grad.frame = bounds
      grad.colors = [top.cgColor, bottom.cgColor]
      grad.startPoint = CGPoint(x: 0.5, y: 0)
      grad.endPoint = CGPoint(x: 0.5, y: 1)
      let mask = CAShapeLayer()
      mask.path = firstShape.path
      mask.setAffineTransform(record.viewBoxTransform(bounds.size))
      grad.mask = mask
      layer.insertSublayer(grad, below: root)
      gradientLayer = grad
    }
    if scrubTargets.isEmpty {
      if let pan = scrubRecognizer {
        removeGestureRecognizer(pan)
        scrubRecognizer = nil
        isUserInteractionEnabled = false
        scrubReticle?.removeFromSuperlayer()
        scrubReticle = nil
      }
      return
    }
    if scrubRecognizer == nil {
      isUserInteractionEnabled = true
      let pan = UIPanGestureRecognizer(target: self, action: #selector(handleScrub(_:)))
      addGestureRecognizer(pan)
      scrubRecognizer = pan
      let reticle = CAShapeLayer()
      layer.addSublayer(reticle)
      scrubReticle = reticle
    }
    scrubReticle?.strokeColor = tintColor.cgColor
    scrubReticle?.isHidden = true
  }

  public override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
    guard let pan = scrubRecognizer, gesture === pan else {
      return super.gestureRecognizerShouldBegin(gesture)
    }
    let drag = pan.translation(in: self)
    return abs(drag.x) >= abs(drag.y)
  }

  @objc private func handleScrub(_ gesture: UIPanGestureRecognizer) {
    guard let reticle = scrubReticle else { return }
    if gesture.state == .ended || gesture.state == .cancelled {
      reticle.isHidden = true
      onScrub?(nil)
      return
    }
    let loc = gesture.location(in: self)
    let transform = record.viewBoxTransform(bounds.size)
    let userX = loc.applying(transform.inverted()).x
    guard let target = ChartScrubTarget.nearest(scrubTargets, atX: userX) else { return }
    let vx = CGPoint(x: target.x, y: target.y).applying(transform).x
    let p = CGMutablePath()
    p.move(to: CGPoint(x: vx, y: 0))
    p.addLine(to: CGPoint(x: vx, y: bounds.height))
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    reticle.path = p
    reticle.isHidden = false
    CATransaction.commit()
    onScrub?(target)
  }
}

#if canImport(Accessibility)
  @available(iOS 15.0, *)
  extension VectorView: AXChart {
    public var accessibilityChartDescriptor: AXChartDescriptor? {
      get {
        guard let first = chartSeries.first?.dataPoint else { return nil }
        var minX = first.x
        var maxX = first.x
        var minY = first.y
        var maxY = first.y
        var points: [AXDataPoint] = []
        for target in chartSeries {
          guard let p = target.dataPoint, p.x.isFinite, p.y.isFinite else { return nil }
          minX = min(minX, p.x)
          maxX = max(maxX, p.x)
          minY = min(minY, p.y)
          maxY = max(maxY, p.y)
          points.append(AXDataPoint(x: p.x, y: p.y, label: target.label))
        }
        let xAxis = AXNumericDataAxisDescriptor(
          title: "X", range: minX...maxX, gridlinePositions: []
        ) { $0.formatted() }
        let yAxis = AXNumericDataAxisDescriptor(
          title: "Y", range: minY...maxY, gridlinePositions: []
        ) { $0.formatted() }
        let series = AXDataSeriesDescriptor(
          name: chartTitle ?? "Series", isContinuous: true, dataPoints: points)
        return AXChartDescriptor(
          title: chartTitle ?? record.label, summary: nil, xAxis: xAxis, yAxis: yAxis,
          series: [series])
      }
      set {}
    }
  }
#endif
