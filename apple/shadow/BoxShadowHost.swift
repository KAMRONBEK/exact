import ObjectiveC
import UIKit

private func inheritShadowKeyframes(_: some CALayer, _: CALayer) {}
private func joinLayout(_: some UIView, _: CALayer, _: [String], _ change: () -> Void) { change() }

/// Session-owned outer and inset shadows (LLP 1258.003 D2).
@MainActor final class BoxShadowHost {
  // The border painter reuses plain CALayers for square border strips.
  private final class InsetShadowLayer: CALayer {}

  private struct Carriers {
    var outer = [CALayer](), inset = [CALayer]()
    weak var owner: UIView?
    var alpha = AlphaShadow()
    var unregister: (() -> Void)?
    var dynamic = false, dark = false
    var wire: String?
    var outerSpecs = [ShadowLayer](), insetSpecs = [ShadowLayer]()
    var box = (CGSize.zero, SIMD4<Float>.zero, SIMD8<Float>.zero)

    @MainActor mutating func paint(for view: UIView, wireChanged: Bool = false) {
      let isDark = view.traitCollection.userInterfaceStyle == .dark
      guard wireChanged || dark != isDark else { return }
      dark = isDark
      func apply(_ layer: CALayer, _ spec: ShadowLayer) {
        let rgba = isDark ? spec.darkRgba : spec.lightRgba
        layer.shadowColor = CGColor(
          srgbRed: CGFloat((rgba >> 24) & 255) / 255, green: CGFloat((rgba >> 16) & 255) / 255,
          blue: CGFloat((rgba >> 8) & 255) / 255, alpha: 1)
        layer.shadowOpacity = Float(rgba & 255) / 255
        if wireChanged {
          layer.shadowOffset = CGSize(width: CGFloat(spec.offsetX), height: CGFloat(spec.offsetY))
          layer.shadowRadius = CGFloat(spec.blur) * (spec.drop ? 1 : 0.5)
        }
      }
      for (layer, spec) in zip(outer, outerSpecs.reversed()) { apply(layer, spec) }
      for (layer, spec) in zip(inset, insetSpecs) { apply(layer, spec) }
      alpha.paint(apply)
    }

    @MainActor mutating func shape(
      _ session: SessionView, _ size: CGSize, _ p: ExactScenePaint, _ wireChanged: Bool
    ) {
      let edges = SIMD4(p.top, p.right, p.bottom, p.left)
      let corners = SIMD8(
        p.top_left_x, p.top_left_y, p.top_right_x, p.top_right_y,
        p.bottom_right_x, p.bottom_right_y, p.bottom_left_x, p.bottom_left_y)
      guard wireChanged || box != (size, edges, corners) else { return }
      box = (size, edges, corners)

      let (w, h) = (size.width, size.height)
      let radii = paintRadii(p)
      for (layer, spec) in zip(outer, outerSpecs.reversed()) {
        let path = BoxShadowHost.path(size, radii, CGFloat(spec.spread))
        if layer.shadowPath != path {
          joinLayout(session, layer, ["shadowPath"]) { layer.shadowPath = path }
        }
      }

      guard !inset.isEmpty else { return }
      func width(_ value: Float) -> CGFloat { CGFloat(max(0, value)) }
      let (t, r, b, l) = (width(p.top), width(p.right), width(p.bottom), width(p.left))
      let padding = CGRect(x: l, y: t, width: max(0, w - l - r), height: max(0, h - t - b))
      let local = CGRect(origin: .zero, size: padding.size)
      let inner = insetRadii(radii, p, radiusScale(radii, w, h))
      let clip = roundedBoxPath(0, 0, local.width, local.height, inner)
      for (layer, spec) in zip(inset, insetSpecs) {
        session.frameLayer(layer, padding)
        guard !padding.isEmpty else { continue }
        layer.mask?.frame = local
        (layer.mask as? CAShapeLayer)?.path = clip
        let s = CGFloat(spec.spread)
        let pad = max(CGFloat(spec.blur) * 2 + abs(s) + 16, 32)
        let outerRect = local.insetBy(
          dx: -pad - abs(CGFloat(spec.offsetX)), dy: -pad - abs(CGFloat(spec.offsetY)))
        // Core Animation uses nonzero winding for shadowPath.
        let path = UIBezierPath(rect: outerRect)
        let hole = BoxShadowHost.path(local.size, inner, s, inset: true)
        if !hole.isEmpty { path.append(UIBezierPath(cgPath: hole).reversing()) }
        let cgPath = path.cgPath
        if layer.shadowPath != cgPath {
          joinLayout(session, layer, ["shadowPath"]) { layer.shadowPath = cgPath }
        }
      }
    }
  }

  private var entries: [UInt32: Carriers] = [:]
  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  static func attached(to view: SessionView) -> BoxShadowHost? {
    objc_getAssociatedObject(view, key) as? BoxShadowHost
  }
  static func ensure(on view: SessionView) -> BoxShadowHost {
    if let existing = attached(to: view) { return existing }
    let host = BoxShadowHost()
    objc_setAssociatedObject(view, key, host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return host
  }
  static func detach(from view: SessionView) {
    guard let host = attached(to: view) else { return }
    for id in Array(host.entries.keys) { host.retire(id) }
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  fileprivate func sync(_ id: UInt32, on session: SessionView, snapshot: Snapshot) {
    guard let node = snapshot.node(id) else { return retire(id) }
    let wire = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.boxshadow.rawValue, UInt64(id), $0)
    }
    var entry = entries[id] ?? Carriers()
    let (targetView, paintLayer) = (session.views[id], session.independentPaint(id))
    let targetHostLayer = paintLayer ?? targetView?.layer
    let wireChanged = entry.wire != wire
    if wireChanged {
      guard let parsed = ShadowWire.decode(wire), !parsed.isEmpty else { return retire(id) }
      entry.wire = wire
      entry.dynamic = parsed.contains { $0.lightRgba != $0.darkRgba }
      entry.alpha.update(parsed)
      entry.outerSpecs = parsed.filter { !$0.inset && !$0.drop }
      entry.insetSpecs = parsed.filter(\.inset)
      func resize(_ layers: inout [CALayer], count: Int, inset: Bool) {
        while layers.count > count { layers.removeLast().removeFromSuperlayer() }
        while layers.count < count {
          let layer = inset ? InsetShadowLayer() : CALayer()
          suppressLayerActions(layer)
          if inset {
            layer.mask = CAShapeLayer()
            suppressLayerActions(layer.mask!)
          } else if let owner = targetHostLayer {
            layer.opacity = owner.opacity
            inheritShadowKeyframes(owner, layer)
            if let fade = owner.animation(forKey: "exact.opacity") {
              layer.add(fade, forKey: "exact.opacity")
            }
          }
          layers.append(layer)
        }
      }
      resize(&entry.outer, count: entry.outerSpecs.count, inset: false)
      resize(&entry.inset, count: entry.insetSpecs.count, inset: true)
    }

    let placement = session.placement(id)
    let frame = placement?.1 ?? node.frame
    let owner = targetView ?? placement?.0 ?? session
    let mounted = entry.alpha.mount(targetView)
    entry.paint(for: owner, wireChanged: wireChanged || mounted)
    // UIKit can deliver an inherited scheme after the scene and scope walks have finished.
    let observed = entry.dynamic ? owner : nil
    if entry.owner !== observed {
      entry.unregister?()
      entry.owner = observed
      entry.unregister = observed.map { observeAppearance(of: $0, id: id) }
    }
    entry.shape(session, frame.size, snapshot.row(id, .paint) ?? ExactScenePaint(), wireChanged)
    let (z, transform) = (targetHostLayer?.zPosition ?? 0, targetHostLayer?.transform)
    let anchor = paintLayer?.superlayer == nil ? targetView?.layer : paintLayer

    // Render outer layers in reverse authored order so layer 0 paints topmost behind the box.
    for layer in entry.outer {
      session.frameLayer(layer, frame)
      if let transform, !CATransform3DEqualToTransform(layer.transform, transform) {
        layer.transform = transform
      }
      if layer.zPosition != z { layer.zPosition = z }
      if let anchor, let parent = anchor.superlayer {
        session.placeLayer(layer, below: anchor, in: parent)
      } else if let target = placement?.0, layer.superlayer !== target.layer {
        target.layer.insertSublayer(layer, at: 0)
      }
    }

    // Keep inset carriers in authored order so the first inset paints on top, even after reuse.
    if let first = entry.inset.first, !first.bounds.isEmpty,
      let hostLayer = groupedPaint(session, id) ? session.layers[id] : targetHostLayer
    {
      let displayScale = session.traitCollection.displayScale
      for layer in entry.inset {
        if layer.mask?.contentsScale != displayScale { layer.mask?.contentsScale = displayScale }
        if layer.superlayer !== hostLayer { hostLayer.insertSublayer(layer, at: 0) }
      }
    } else {
      for layer in entry.inset { layer.removeFromSuperlayer() }
    }
    entries[id] = entry
  }

  func outerLayers(for id: UInt32) -> [CALayer] { entries[id]?.outer ?? [] }
  func retire(_ id: UInt32) {
    guard !entries.isEmpty, var entry = entries.removeValue(forKey: id) else { return }
    entry.unregister?()
    _ = entry.alpha.mount(nil)
    for l in entry.outer { l.removeFromSuperlayer() }
    for l in entry.inset { l.removeFromSuperlayer() }
  }

  func refreshAppearance(on session: SessionView) {
    for id in Array(entries.keys) {
      if session.snapshot?.row(id, .boxshadow) as ExactSceneBoxShadow? == nil {
        retire(id)
      } else if let owner = entries[id]?.owner {
        entries[id]?.paint(for: owner)
      }
    }
  }

  fileprivate func refreshAppearance(_ id: UInt32) {
    if #available(iOS 17, *) { entries[id]?.owner?.updateTraitsIfNeeded() }
  }

  // Before iOS 17 the observer inherits its owner's scheme. Only repaint the
  // shadows sharing this owner when UIKit delivers the new traits.
  private final class AppearanceObserver: UIView {
    weak var host: BoxShadowHost?
    var ids = Set<UInt32>()

    override func traitCollectionDidChange(_ previous: UITraitCollection?) {
      super.traitCollectionDidChange(previous)
      guard previous?.userInterfaceStyle != traitCollection.userInterfaceStyle else { return }
      for id in ids { host?.entries[id]?.paint(for: self) }
    }
  }

  private func observeAppearance(of owner: UIView, id: UInt32) -> () -> Void {
    if #available(iOS 17, *) {
      let token = owner.registerForTraitChanges([UITraitUserInterfaceStyle.self]) {
        [weak self] (view: UIView, _) in
        guard self?.entries[id]?.owner === view else { return }
        self?.entries[id]?.paint(for: view)
      }
      return { [weak owner] in owner?.unregisterForTraitChanges(token) }
    }
    let observer =
      owner.subviews.lazy.compactMap { $0 as? AppearanceObserver }.first { $0.host === self }
      ?? AppearanceObserver()
    if observer.ids.isEmpty {
      observer.host = self
      observer.isHidden = true
      observer.isUserInteractionEnabled = false
      owner.addSubview(observer)
    }
    observer.ids.insert(id)
    return { [weak observer] in
      guard let observer else { return }
      observer.ids.remove(id)
      if observer.ids.isEmpty { observer.removeFromSuperview() }
    }
  }

  // Fit the corners to their box before applying spread (CSS Backgrounds 3 §§5.5 and 7.1.1).
  static func path(_ size: CGSize, _ r: Radii, _ amount: CGFloat, inset: Bool = false) -> CGPath {
    let s = inset ? -amount : amount
    let b = CGRect(origin: .zero, size: size).insetBy(dx: -s, dy: -s)
    guard !b.isEmpty else { return CGMutablePath() }
    let fit = radiusScale(r, size.width, size.height)
    let radii = r.map { (spread($0.0 * fit, s), spread($0.1 * fit, s)) }
    return roundedBoxPath(b.minX, b.minY, b.width, b.height, radii)
  }

  static func spread(_ r: CGFloat, _ s: CGFloat) -> CGFloat {
    s <= 0 || r >= s ? max(0, r + s) : r + s * (1 + pow(r / s - 1, 3))
  }
}

// The scope walk reaches shadow owners without a scoped paint layer.
@MainActor func refreshScopedShadow(_ session: SessionView, _ id: UInt32) {
  BoxShadowHost.attached(to: session)?.refreshAppearance(id)
}

extension SessionView {
  func syncBoxShadow(_ id: UInt32) {
    guard let snapshot, snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil else {
      return retireBoxShadow(id)
    }
    BoxShadowHost.ensure(on: self).sync(id, on: self, snapshot: snapshot)
  }
  func retireBoxShadow(_ id: UInt32) { BoxShadowHost.attached(to: self)?.retire(id) }
  func refreshBoxShadowAppearance() {
    BoxShadowHost.attached(to: self)?.refreshAppearance(on: self)
  }
  func syncBoxShadowTransform(_ id: UInt32, _ transform: CATransform3D) {
    guard let host = BoxShadowHost.attached(to: self) else { return }
    for layer in host.outerLayers(for: id) { layer.transform = transform }
  }
  func detachBoxShadowHost() { BoxShadowHost.detach(from: self) }
}
