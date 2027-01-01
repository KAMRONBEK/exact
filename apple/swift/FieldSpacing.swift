import UIKit

extension SessionView {
  /// UITextField draws its text, and the text that a person types, in its default attributes.
  func applyFieldSpacing(_ field: UITextField, _ id: UInt32) {
    // A write during a composition would end it. The update after the commit writes them.
    guard field.markedTextRange == nil else { return }
    let style: ExactSceneTextStyle? = snapshot?.row(id, .textstyle)
    let spacing = CGFloat(style?.spacing ?? 0)
    // A zero kern disables the font's own kerning.
    let kern = spacing == 0 ? nil : spacing
    // UIKit can replace the placeholder font when the default attributes change.
    let hint = field.attributedPlaceholder
    if field.defaultTextAttributes[.kern] as? CGFloat != kern {
      field.defaultTextAttributes[.kern] = kern
    }
    guard let hint, hint.length > 0 else { return }
    if hint.attribute(.kern, at: 0, effectiveRange: nil) as? CGFloat == kern {
      if field.attributedPlaceholder != hint { field.attributedPlaceholder = hint }
      return
    }
    let spaced = NSMutableAttributedString(attributedString: hint)
    let whole = NSRange(location: 0, length: spaced.length)
    if let kern {
      spaced.addAttribute(.kern, value: kern, range: whole)
    } else {
      spaced.removeAttribute(.kern, range: whole)
    }
    field.attributedPlaceholder = spaced
  }
}
