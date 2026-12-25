#if canImport(UIKit)
  import UIKit

  @MainActor func glyphCharacter(_ view: UIView, _ point: CGPoint) -> NSRange? {
    (view as? GlyphTextView)?.document.character(at: point)
  }
#else
  import AppKit
#endif

extension ExglWire.DecodedDocument {
  /// The character drawn at a point, in the offsets that `selectionchange` gives.
  func character(at point: CGPoint) -> NSRange? {
    let bytes = sourceText.utf8
    for line in lines where point.y >= line.originY && point.y < line.originY + line.height {
      for run in line.runs {
        for (i, advance) in run.advances.enumerated() where advance != 0 {
          // From right to left the advance is negative, so the part counts in reading order.
          let part = (point.x - run.positions[i].x) / advance
          guard part >= 0, part < 1 else { continue }
          let start = bytes.index(bytes.startIndex, offsetBy: run.sourceStarts[i])
          let end = bytes.index(bytes.startIndex, offsetBy: run.sourceEnds[i])
          // One glyph can stand for several characters. Each has an equal share of its advance.
          let characters = sourceText[start..<end].count
          guard characters > 0 else { return nil }
          let at = sourceText.index(start, offsetBy: Int(part * CGFloat(characters)))
          return (sourceText as NSString).rangeOfComposedCharacterSequence(
            at: at.utf16Offset(in: sourceText))
        }
      }
    }
    return nil
  }
}
