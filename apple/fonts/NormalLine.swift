import UIKit

// UIKit leaves a font's line gap out of its lines. Text in such a font uses this
// height in place of an authored one. Fonts without a gap have no value.
func normalLineHeight(_ font: UIFont) -> CGFloat? {
  guard font.leading > 0 else { return nil }
  return font.ascender.rounded() - font.descender.rounded() + font.leading.rounded()
}

// Runs that agree on a normal line share it. Other paragraphs keep each run's own metrics.
func normalLineHeight(_ text: NSAttributedString) -> CGFloat? {
  var line: CGFloat?
  text.enumerateAttribute(.font, in: NSRange(location: 0, length: text.length)) { font, run, stop in
    let next = (font as? UIFont).flatMap { normalLineHeight($0) }
    if run.location == 0 { line = next }
    if line != next { (line, stop.pointee) = (nil, true) }
  }
  return line
}
