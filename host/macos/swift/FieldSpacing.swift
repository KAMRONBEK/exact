/// Fields share the window's editor, so each one writes its own spacing there, or takes away the
/// spacing of the field before it.
@MainActor func spaceMacEditor(_ view: NSView) {
  guard let field = view as? NSTextField, let editor = field.currentEditor() as? NSTextView,
    !editor.hasMarkedText(), let text = editor.textStorage
  else { return }
  let spacing = (field.cell as? SceneTextFieldCell)?.spacing ?? 0
  text.setSpacing(spacing)
  let kern: CGFloat? = spacing == 0 ? nil : spacing
  if editor.typingAttributes[.kern] as? CGFloat != kern { editor.typingAttributes[.kern] = kern }
}

extension NSMutableAttributedString {
  // A zero kern disables the font's own kerning.
  fileprivate func setSpacing(_ spacing: CGFloat) {
    let whole = NSRange(location: 0, length: length)
    var same = NSRange()
    let first = length == 0 ? nil : attribute(.kern, at: 0, longestEffectiveRange: &same, in: whole)
    // Typed text has the attributes of the editor already.
    if first as? CGFloat == (spacing == 0 ? nil : spacing), same.length == length { return }
    if spacing == 0 {
      removeAttribute(.kern, range: whole)
    } else {
      addAttribute(.kern, value: spacing, range: whole)
    }
  }
}

extension NSTextField {
  // Call after the font, colour, alignment, value and placeholder: spaced text keeps copies.
  func applyMacSpacing(_ spacing: CGFloat) {
    guard let cell = cell as? SceneTextFieldCell, spacing != 0 || cell.spacing != 0 else { return }
    cell.spacing = spacing
    let line = NSMutableParagraphStyle()
    line.alignment = currentEditor()?.alignment ?? alignment
    line.lineBreakMode = lineBreakMode
    let hint = NSMutableAttributedString(
      attributedString: placeholderAttributedString
        ?? NSAttributedString(
          string: placeholderString ?? "",
          attributes: [
            .foregroundColor: NSColor.placeholderTextColor,
            .font: font ?? .systemFont(ofSize: NSFont.systemFontSize), .paragraphStyle: line,
          ]))
    hint.setSpacing(spacing)
    if hint.length > 0, placeholderAttributedString != hint { placeholderAttributedString = hint }
    if currentEditor() == nil {
      cell.objectValue = stringValue
    } else {
      spaceMacEditor(self)
    }
  }
}
