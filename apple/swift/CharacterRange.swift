import UIKit

extension SelectionLayout {
  /// The character drawn at a point of the label, and none in the space around a line's glyphs.
  fileprivate func character(at point: CGPoint) -> NSRange? {
    guard storage.length > 0 else { return nil }
    let at = CGPoint(x: point.x - offset.x, y: point.y - offset.y)
    let glyph = layout.glyphIndex(for: at, in: container)
    var row = NSRange()
    let line = layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &row)
    // The part of a line that an ellipsis replaces is not drawn.
    let hidden = layout.truncatedGlyphRange(inLineFragmentForGlyphAt: glyph)
    guard line.minY <= at.y, at.y < line.maxY, !NSLocationInRange(glyph, hidden) else { return nil }
    let text = storage.string as NSString
    // One glyph can stand for several characters. Insertion points divide it between them.
    let cluster = text.rangeOfComposedCharacterSequence(
      at: layout.characterIndex(
        for: at, in: container, fractionOfDistanceBetweenInsertionPoints: nil))
    let glyphs = layout.glyphRange(forCharacterRange: cluster, actualCharacterRange: nil)
    // The space at which a line wraps hangs past the line's end.
    let last = NSMaxRange(glyphs) == NSMaxRange(row) && NSMaxRange(row) < layout.numberOfGlyphs
    if last, text.character(at: cluster.location) == 32 { return nil }
    let drawn = layout.boundingRect(forGlyphRange: glyphs, in: container)
      .intersection(layout.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil))
    let (start, end) = (source(cluster.location), source(NSMaxRange(cluster)))
    guard drawn.minX <= at.x, at.x < drawn.maxX, start < end else { return nil }
    return NSRange(location: start, length: end - start)
  }
}

/// The end of a `contextmenu` value: the character of a `text` at a point, in the offsets that
/// `selectionchange` gives, or -1 twice where there is none.
@MainActor func characterRange(_ view: UIView, _ point: CGPoint) -> String {
  var found: NSRange?
  if let label = view as? UILabel ?? controlLabel(view) {
    found = shownText(label).flatMap {
      SelectionLayout(label, $0).character(at: view.convert(point, to: label))
    }
  } else {
    found = glyphCharacter(view, point)
  }
  let range = found ?? NSRange(location: -1, length: 0)
  return ",\(range.location),\(NSMaxRange(range))"
}

/// `TextControl` replaces this where a `text` is a control.
@MainActor private func controlLabel(_: some UIView) -> UILabel? { nil }

/// `GlyphCharacter` replaces this where the Exact engine shapes text.
@MainActor private func glyphCharacter(_: some UIView, _: CGPoint) -> NSRange? { nil }
