import AppKit

// AppKit can defer updateLayer or move the paint to a different layer.
@MainActor private enum PatternKey {
  static let token = NSObject()
  static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
}

@MainActor func macBorderPatterns(_ view: NSView) -> UInt32 {
  objc_getAssociatedObject(view, PatternKey.key) as? UInt32 ?? 0
}

@MainActor func configureBorderPattern(_ node: NSView, _ snapshot: Snapshot, _ id: UInt32) {
  let view = (node as? SceneLinkTextView)?.textView ?? node
  let row: ExactSceneBorderPattern? = snapshot.row(id, .borderpattern)
  let patterns = row?.patterns ?? 0
  guard patterns != macBorderPatterns(view) else { return }
  objc_setAssociatedObject(
    view, PatternKey.key, patterns == 0 ? nil : NSNumber(value: patterns),
    .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  // A pattern-only edit leaves the paint row unchanged.
  if let box = view as? SceneBoxView {
    box.invalidateLayer()
    box.needsDisplay = true
  } else if let surface = view as? MacBorderSurface {
    // Labels resolve platform and sidebar colours before updateLayer paints them.
    if view is SceneBitmapView {
      surface.edgeLayers?.clear()
      view.needsDisplay = true
      return
    }
    guard let edges = surface.edgeLayers else { return }
    edges.clear()
    surface.applySurfacePaint(
      snapshot.row(id, .paint), dark: macViewIsDark(view),
      clampRadius: edges.clampRadius, curve: edges.curve)
  }
}

typealias Radii = [(CGFloat, CGFloat)]

private func radiusScale(_ r: Radii, _ w: CGFloat, _ h: CGFloat) -> CGFloat {
  let x = max(r[0].0 + r[1].0, r[3].0 + r[2].0)
  let y = max(r[0].1 + r[3].1, r[1].1 + r[2].1)
  return min(1, x > 0 ? w / x : 1, y > 0 ? h / y : 1)
}

@MainActor private func roundedBoxPath(
  _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: Radii
) -> CGPath {
  MacBoxBorder(x: SIMD4(r.map { Float($0.0) }), y: SIMD4(r.map { Float($0.1) }))
    .path(in: CGRect(x: x, y: y, width: w, height: h))
}

@MainActor private func suppressLayerActions(_ layer: CALayer) {
  MacBoxBorder.suppress(layer)
}

@MainActor func macStroke(_ patterns: UInt32, _ border: MacBoxBorder, _ size: CGSize)
  -> BorderStroke?
{
  guard patterns != 0 else { return nil }
  let radii = (0..<4).map { (CGFloat(border.x[$0]), CGFloat(border.y[$0])) }
  return patternStroke(patterns, size, (0..<4).map { CGFloat(border.widths[$0]) }, radii)
}
