import AppKit

// Layer updates also run during an appearance change, outside a scene transaction.
private class MacInkLayer: CALayer {
  override func action(forKey event: String) -> CAAction? { nil }
}

private final class MacShadowInk: MacInkLayer {
  let caster = MacInkLayer()
  let face = MacInkLayer()
  let background = MacInkLayer()
  var offset = CGPoint.zero

  func install(on layer: CALayer) {
    background.frame = layer.bounds
    background.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
    background.isGeometryFlipped = true
    layer.insertSublayer(background, at: 0)
    layer.insertSublayer(self, above: background)
    layer.insertSublayer(face, above: self)
    masksToBounds = true
    addSublayer(caster)
    caster.shadowOpacity = 1
  }

  func remove() {
    background.removeFromSuperlayer()
    face.removeFromSuperlayer()
    removeFromSuperlayer()
  }

  func place() {
    // The two draws share the glyph bitmap. Cast from beside the clip so only
    // the shadow shows. Core Animation and cacheDisplay disagree on the sign
    // of shadowOffset.height, so move the clip in the flipped label instead.
    let pad = ceil(caster.shadowRadius * 4) + 1
    let bounds = face.bounds
    frame = face.frame.insetBy(dx: -pad, dy: -pad).offsetBy(dx: offset.x, dy: offset.y)
    caster.frame = bounds.offsetBy(dx: -bounds.width, dy: pad)
    caster.shadowOffset = CGSize(width: bounds.width + pad, height: 0)
  }
}

@MainActor private func shadowInk(_ view: NSView) -> MacShadowInk? {
  view.layer?.sublayers?.first { $0 is MacShadowInk } as? MacShadowInk
}

@MainActor func macShadowBackground(_ view: NSView) -> CALayer? {
  shadowInk(view)?.background
}

@MainActor func removeMacTextShadow(_ view: SceneBitmapView) {
  guard let ink = shadowInk(view) else { return }
  ink.remove()
  view.invalidateDisplay()
}

@MainActor func macShadowInk(_ text: SceneBitmapView) -> CALayer? {
  shadowInk(text)?.face
}

@MainActor func drawMacTextShadow(_ text: SceneBitmapView, _ image: CGImage?, _ scale: CGFloat) {
  guard let ink = shadowInk(text) else { return }
  ink.caster.contents = image
  guard image != nil else { return }
  ink.caster.contentsScale = scale
  ink.place()
}

@MainActor func drawMacReaderShadow(
  _ view: SceneTextView, _ reader: NSTextView, _ appearance: NSAppearance
) -> Bool {
  guard shadowInk(view) != nil, let layout = reader.textLayoutManager else { return false }
  view.paintBitmap(appearance) { scale, space in
    layout.ensureLayout(for: layout.documentRange)
    return macDrawBitmap(view.bounds.size, scale, space) { context in
      context.translateBy(x: 0, y: CGFloat(context.height) / scale)
      context.scaleBy(x: 1, y: -1)
      let origin = reader.convert(reader.textContainerOrigin, to: view)
      context.translateBy(x: origin.x, y: origin.y)
      layout.enumerateTextLayoutFragments(from: nil, options: [.ensuresLayout]) { fragment in
        fragment.draw(at: fragment.layoutFragmentFrame.origin, in: context)
        return true
      }
    }
  }
  return true
}

@MainActor func applyMacTextShadow(_ view: NSView, _ node: ExactSceneNode, _ snapshot: Snapshot) {
  guard node.kind == SceneKind.text.rawValue,
    let text = (view as? SceneLinkTextView)?.textView ?? (view as? SceneBitmapView),
    let layer = text.layer
  else { return }
  let id = node.node
  guard snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil,
    let spec = ShadowWire.decode(snapshot.sideText(id, .boxshadow))?.first(where: \.glyph)
  else { return removeMacTextShadow(text) }
  let old = shadowInk(text)
  let ink = old ?? MacShadowInk()
  let reader = (text as? SceneTextView).flatMap { MacParagraph.reader($0) }
  if old == nil {
    (text as? MacBorderSurface)?.applySurfacePaint(nil, dark: false)
    text.clearDisplay()
    ink.install(on: layer)
    text.invalidateDisplay()
  }
  if ink.face.isHidden != (reader != nil) {
    ink.face.isHidden = reader != nil
    text.invalidateDisplay()
  }
  ink.offset = CGPoint(x: CGFloat(spec.offsetX), y: CGFloat(spec.offsetY))
  ink.caster.shadowColor = packedCGColor(macViewIsDark(text) ? spec.darkRgba : spec.lightRgba)
  ink.caster.shadowRadius = CGFloat(spec.blur)
  ink.place()
}
