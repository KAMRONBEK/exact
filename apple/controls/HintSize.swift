import UIKit

@MainActor func sizedHint(_ field: UITextField) -> UIFont? {
  guard let text = field.attributedPlaceholder, text.length > 0,
    let hint = text.attribute(.font, at: 0, effectiveRange: nil) as? UIFont, hint != field.font
  else { return nil }
  return hint
}

@inline(__always) private func areaHint<T>(_ input: T) -> (UILabel, UIFont)? { nil }

@MainActor private func setHintFont(_ label: some UILabel, _ font: UIFont) {
  label.font = font
}

@MainActor func applyHintSize(_ input: TextInputView, _ id: UInt32, _ scene: Snapshot) {
  guard let row: ExactSceneFieldHints = scene.row(id, .fieldhints) else { return }
  let size = CGFloat((row.editor_events >> 9) & 127)
  guard size > 0 else { return }
  guard let field = input as? UITextField, let font = field.font else {
    if let (label, face) = areaHint(input) {
      setHintFont(label, face.withSize(size))
    }
    return
  }
  guard let value = field.placeholder, !value.isEmpty else { return }
  let colour =
    row.coloured == 0
    ? nil
    : field.attributedPlaceholder?.attribute(
      .foregroundColor, at: 0, effectiveRange: nil) as? UIColor
  let hint = font.withSize(size)
  // UIKit centers the placeholder independently. Give the line room for either font
  // and lift its baseline by the difference between the two descents.
  let height = max(hint.lineHeight, font.lineHeight)
  let line = NSMutableParagraphStyle()
  line.minimumLineHeight = height
  line.maximumLineHeight = height
  line.alignment = field.textAlignment
  line.lineBreakMode = .byTruncatingTail
  let offset = (height - font.lineHeight) / 2 + hint.descender - font.descender
  field.attributedPlaceholder = NSAttributedString(
    string: value,
    attributes: [
      .foregroundColor: colour ?? UIColor.placeholderText, .font: hint, .paragraphStyle: line,
      .baselineOffset: offset,
    ])
}
