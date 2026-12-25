import UIKit

@inline(__always) private func needsDismissalPan(_: some UITextView) -> Bool { false }

class GrowingTextArea: SceneTextArea {
  #if TYPOGRAPHY
    private struct Line: Equatable {
      let font: UIFont
      let height: CGFloat?
      let spacing: CGFloat
      let alignment: NSTextAlignment
    }
    private var line: Line?

    override func textInputApplyStyle(
      font: UIFont, adjustsFont: Bool, color: UIColor, alignment: NSTextAlignment?
    ) {
      super.textInputApplyStyle(
        font: font, adjustsFont: adjustsFont, color: color, alignment: alignment)
      guard markedTextRange == nil else { return }
      let id = UInt32(clamping: tag)
      let scene = textInputHost?.snapshot
      let hints: ExactSceneFieldHints? = scene?.row(id, .fieldhints)
      let row: ExactSceneTextStyle? = scene?.row(id, .textstyle)
      let next = row.flatMap { r -> Line? in
        let authored = hints?.content_sizing == 1 && r.line_height_set != 0
        let height = authored ? CGFloat(r.line_height) : nil
        guard height != nil || r.spacing != 0 else { return nil }
        return Line(
          font: font, height: height, spacing: CGFloat(r.spacing), alignment: textAlignment)
      }
      if line != next {
        line = next
        applyEditorLineMetrics(self, font, next?.height, next?.spacing ?? 0)
        let value = placeholderLabel.text ?? ""
        if next == nil { placeholderLabel.attributedText = nil }
        textInputSetPlaceholder(value, colour: placeholderLabel.textColor)
      }
    }

    override var text: String! {
      didSet {
        if let line, let font, markedTextRange == nil {
          applyEditorLineMetrics(self, font, line.height, line.spacing)
        }
      }
    }

    override func textInputSetPlaceholder(_ value: String, colour: UIColor?) {
      super.textInputSetPlaceholder(value, colour: colour)
      guard let line else { return }
      placeholderLabel.attributedText = NSAttributedString(
        string: value,
        attributes: lineAttributes(
          line.font, line.height, line.alignment, .byWordWrapping, line.spacing))
    }
  #endif

  override func layoutSubviews() {
    super.layoutSubviews()
    let hints: ExactSceneFieldHints? = textInputHost?.snapshot?.row(
      UInt32(clamping: tag), .fieldhints)
    // A non-scrolling UITextView can retain its old contentSize after an assignment.
    let limit = CGSize(width: bounds.width, height: .greatestFiniteMagnitude)
    let pixel = 1 / max(1, traitCollection.displayScale)
    let scroll =
      hints?.content_sizing != 1 || needsDismissalPan(self)
      || sizeThatFits(limit).height - bounds.height > pixel
    if isScrollEnabled != scroll { isScrollEnabled = scroll }
    if !scroll && contentOffset != .zero { contentOffset = .zero }
  }
}
