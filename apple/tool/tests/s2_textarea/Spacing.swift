import UIKit

extension TextAreaProbeMain {
  static func checkSpacing(
    _ host: SessionView, _ s: Snapshot, _ single: UITextField, _ area: GrowingTextArea
  ) {
    let kept = (s.texts, s.styles, s.placeholders, s.hints)
    func kern(_ text: NSAttributedString?) -> CGFloat? {
      guard let text, text.length > 0 else { return nil }
      return text.attribute(.kern, at: 0, effectiveRange: nil) as? CGFloat
    }
    // UITextField leaves the spacing out of `attributedText`, so the caret tells where the text ends.
    func spaced(_ gaps: CGFloat) -> Bool {
      let ends = [single.beginningOfDocument, single.endOfDocument].map {
        single.caretRect(for: $0).minX
      }
      let plain = (single.text! as NSString).size(withAttributes: [.font: single.font!]).width
      let added = abs(ends[1] - ends[0]) - plain
      // The last character may carry its spacing too.
      return gaps == 0 ? abs(added) < 2 : (gaps * 8 - 2...gaps * 8 + 10).contains(added)
    }
    func apply(_ spacing: Float) {
      s.header.revision += 1
      for id: UInt32 in [1, 2] {
        var row = ExactSceneTextStyle()
        (row.node, row.spacing, row.line_height_set, row.line_height) = (id, spacing, 1, 36)
        s.styles[id] = row
        s.hints[id]!.content_sizing = 0
        host.fieldFace(id)
      }
    }
    (s.texts[1], s.texts[2], s.placeholders[1]) = ("123456", "Note", "Code")
    apply(8)
    check(
      spaced(5) && kern(single.attributedPlaceholder) == 8,
      "the field missed its letter-spacing")
    single.selectedTextRange = single.textRange(
      from: single.endOfDocument, to: single.endOfDocument)
    single.insertText("7")
    check(single.text == "1234567" && spaced(6), "typed text missed the letter-spacing")
    single.text = ""
    single.insertText("56")
    check(spaced(1), "a cleared field lost its letter-spacing")
    // The layout decides whether the textarea scrolls.
    area.setNeedsLayout()
    area.layoutIfNeeded()
    let paragraph = area.textStorage.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
    check(
      kern(area.textStorage) == 8 && area.isScrollEnabled
        && (paragraph as? NSParagraphStyle)?.minimumLineHeight != 36,
      "a fixed textarea takes its letter-spacing and keeps its own lines")
    apply(0)
    check(
      spaced(0) && kern(single.attributedPlaceholder) == nil
        && kern(area.textStorage) == nil,
      "an editor kept its old letter-spacing")
    (s.texts, s.styles, s.placeholders, s.hints) = kept
    s.header.revision += 1
    for id: UInt32 in [1, 2] { host.fieldFace(id) }
  }
}
