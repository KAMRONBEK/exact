import UIKit

// Keep the same first baseline as the native paragraph. Only the first and last
// lines lose leading, even when the paragraph wraps or ends in an ellipsis.
private struct TextBoxCuts {
  let top, bottom: CGFloat

  init(_ trim: UInt32, _ edge: UInt32, _ font: UIFont, _ height: CGFloat?) {
    let height = height ?? normalLineHeight(font)
    let baseline = typographyBaseline(font, height)
    let over: CGFloat
    switch SceneKernelTextBoxEdge(rawValue: edge) {
    case .cap, .capalphabetic: over = font.capHeight
    case .ex, .exalphabetic: over = font.xHeight
    default: over = font.ascender
    }
    let under: CGFloat
    switch SceneKernelTextBoxEdge(rawValue: edge) {
    case .textalphabetic, .capalphabetic, .exalphabetic: under = 0
    default: under = -font.descender
    }
    let t = SceneKernelTextBoxTrim(rawValue: trim)
    top = t == .trimstart || t == .trimboth ? baseline - over : 0
    bottom = t == .trimend || t == .trimboth ? (height ?? font.lineHeight) - baseline - under : 0
  }
}

func trimMetrics(
  _ p: ExactSceneMeasureParagraph, _ metrics: ExactSceneMetrics, _ font: @autoclosure () -> UIFont
) -> ExactSceneMetrics {
  guard p.trim != 0, metrics.height > 0 else { return metrics }
  let height = p.strut.line_height_set == 0 ? nil : CGFloat(p.strut.line_height)
  let cuts = TextBoxCuts(p.trim, p.edge, font(), height)
  let h = max(0, metrics.height - Float(cuts.top + cuts.bottom))
  return ExactSceneMetrics(
    width: metrics.width, height: h,
    baseline: clampBaseline(CGFloat(metrics.baseline) - cuts.top, height: h))
}

// Leave hit testing, accessibility and backgrounds in the layout box. Only
// the backing store for the glyphs needs room for ink outside that box.
private final class TextBoxLabel: TypographyLabel {
  var layoutBox: CGRect?
  override var accessibilityFrame: CGRect {
    get {
      guard let layoutBox else { return super.accessibilityFrame }
      return UIAccessibility.convertToScreenCoordinates(layoutBox, in: self)
    }
    set { super.accessibilityFrame = newValue }
  }
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    layoutBox?.contains(point) ?? super.point(inside: point, with: event)
  }
}

@MainActor func textBoxType(_ host: SessionView, _ id: UInt32, _ type: UIView.Type) -> UIView.Type {
  guard type == TypographyLabel.self || type == PlainTypographyLabel.self else { return type }
  return (host.textStyle(id)?.trim ?? 0) != 0 || host.views[id] is TextBoxLabel
    ? TextBoxLabel.self : type
}

@MainActor func separateTextPaint(_ host: SessionView, _ view: UIView) -> Bool {
  view is TextBoxLabel
}

// The scene box includes only the requested edges. Give UILabel the complete
// lines to draw so accents and descenders can extend beyond those edges.
@MainActor func labelFrame(_ host: SessionView, _ id: UInt32, _ view: UIView, _ box: CGRect)
  -> CGRect
{
  guard let label = view as? TextBoxLabel else { return box }
  guard let row = host.textStyle(id), row.trim != 0, box.height > 0 else {
    label.layoutBox = nil
    return box
  }
  let height = row.line_height_set == 0 ? nil : CGFloat(row.line_height)
  let cuts = TextBoxCuts(row.trim, row.edge, label.font, height)
  label.layoutBox = CGRect(x: 0, y: cuts.top, width: box.width, height: box.height)
  #if NATIVE_HINTS
    let insets: ExactSceneFieldInsets? = host.snapshot?.row(id, .fieldinsets)
    let padding = insets.map { CGFloat($0.top) + CGFloat($0.bottom) } ?? 0
  #else
    let padding: CGFloat = 0
  #endif
  // The scene rounds heights to 1/64 point. Recover a complete line when
  // that rounding alone would make UILabel drop the last one.
  let restored = max(0, box.height - padding + cuts.top + cuts.bottom)
  let unit =
    height ?? normalLineHeight(label.font) ?? (1 / max(1, label.traitCollection.displayScale))
  let complete = unit > 0 ? (restored / unit).rounded() * unit : restored
  let drawn = abs(complete - restored) <= 1.0 / 64 ? complete : restored
  return CGRect(x: box.minX, y: box.minY - cuts.top, width: box.width, height: drawn + padding)
}

// A style or font can change the ink's origin without moving its layout box.
// Inspect the old style before applying the delta so clearing trim also reframes.
@MainActor func addTextBoxFrames(
  _ host: SessionView, _ revision: SceneRevision, _ ids: inout [UInt32]
) {
  func trimmed(_ id: UInt32) -> Bool { (host.textStyle(id)?.trim ?? 0) != 0 }
  for row in revision.typography where row.trim != 0 || trimmed(row.node) { ids.append(row.node) }
  for font in revision.fonts where trimmed(font.node) { ids.append(font.node) }
  #if NATIVE_HINTS
    for row in revision.field_insets where trimmed(row.node) { ids.append(row.node) }
  #endif
  for r in revision.removals {
    switch r.table {
    case SceneTable.textstyle.rawValue, SceneTable.font.rawValue: break
    #if NATIVE_HINTS
      case SceneTable.fieldinsets.rawValue: break
    #endif
    default: continue
    }
    let id = UInt32(truncatingIfNeeded: r.key)
    if trimmed(id) { ids.append(id) }
  }
}
