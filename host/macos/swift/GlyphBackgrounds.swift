// Only a paragraph with a painted word keeps its resolved ranges. A name can
// change without changing the glyphs or their fallback colours.
@MainActor private final class GlyphBackgrounds {
  static let key = Unmanaged.passUnretained(GlyphBackgrounds.self as AnyObject).toOpaque()
  let ranges: [ExglWire.Ink]

  init(_ ranges: [ExglWire.Ink]) { self.ranges = ranges }

  static func of(_ view: MacGlyphTextView) -> GlyphBackgrounds? {
    objc_getAssociatedObject(view, key) as? GlyphBackgrounds
  }
}

@MainActor func syncGlyphBackgrounds(
  _ view: MacGlyphTextView, _ host: SessionView, _ scene: Snapshot, _ id: UInt32
) {
  var ranges: [ExglWire.Ink] = []
  scene.visitGlyphTexts(id) { child, bytes in
    guard let (light, dark) = platformWordBackground(host, scene, child, in: id),
      (light | dark) & 255 != 0
    else { return }
    ranges.add(bytes, light, dark)
  }
  setGlyphBackgrounds(view, ranges)
}

@MainActor func hasGlyphBackgrounds(_ view: MacGlyphTextView) -> Bool {
  GlyphBackgrounds.of(view) != nil
}

@MainActor func setGlyphBackgrounds(_ view: MacGlyphTextView, _ ranges: [ExglWire.Ink]) {
  guard ranges != (GlyphBackgrounds.of(view)?.ranges ?? []) else { return }
  objc_setAssociatedObject(
    view, GlyphBackgrounds.key, ranges.isEmpty ? nil : GlyphBackgrounds(ranges),
    .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  view.invalidateDisplay()
}

@MainActor func drawGlyphBackgrounds(_ view: MacGlyphTextView, _ ctx: CGContext, _ dark: Bool) {
  guard let fills = GlyphBackgrounds.of(view) else { return }
  for fill in fills.ranges {
    ctx.setFillColor(packedCGColor(dark ? fill.dark : fill.light))
    ctx.fill(view.document.selectionRects(for: fill.bytes))
  }
}
