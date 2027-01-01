// Keep the alternatives with the attributed hint so a reused field drops both together.
private let macChoicesKey = NSAttributedString.Key("ExactPlaceholderChoices")

private struct MacHintChoices {
  let style: MacPlaceholderCache
  let editorFont: NSFont?
  let spacing: CGFloat
  let values: [String]
}

@MainActor func installMacHints(
  _ field: NSTextField, _ text: String, colour: NSColor?, dark: Bool = false,
  size: CGFloat = 0, spacing: CGFloat = 0
) {
  let font =
    size > 0 ? field.font.flatMap { NSFont(descriptor: $0.fontDescriptor, size: size) } : nil
  let ink = field.placeholderColour(colour, dark: dark) ?? .placeholderTextColor
  let key = field.placeholderStyle(text, ink, font)
  if let hint = field.placeholderAttributedString, hint.length > 0,
    let cached = hint.attribute(macChoicesKey, at: 0, effectiveRange: nil) as? MacHintChoices,
    cached.style == key, cached.editorFont == field.font, cached.spacing == spacing
  {
    fitMacHints(field, cached.values, hint.attributes(at: 0, effectiveRange: nil), hint.string)
    return
  }
  let choices = text.components(separatedBy: "\n").filter { !$0.isEmpty }
  guard !choices.isEmpty else {
    field.applyPlaceholder("", colour: nil)
    return
  }
  var attributes = field.placeholderAttributes(key, font)
  if spacing != 0 { attributes[.kern] = spacing }
  attributes[macChoicesKey] = MacHintChoices(
    style: key, editorFont: field.font, spacing: spacing, values: choices)
  (field.cell as? MacInsetCell)?.placeholderCache = key
  fitMacHints(field, choices, attributes, nil)
}

@MainActor func fitMacHints(_ field: NSTextField) {
  guard let hint = field.placeholderAttributedString, hint.length > 0,
    let choices = hint.attribute(macChoicesKey, at: 0, effectiveRange: nil) as? MacHintChoices
  else { return }
  fitMacHints(field, choices.values, hint.attributes(at: 0, effectiveRange: nil), hint.string)
}

@MainActor private func fitMacHints(
  _ field: NSTextField, _ choices: [String], _ attributes: [NSAttributedString.Key: Any],
  _ previous: String?
) {
  guard let cell = field.cell, let fallback = choices.last else { return }
  let room =
    (cell as? NSSearchFieldCell)?.searchTextRect(forBounds: field.bounds)
    ?? cell.drawingRect(forBounds: field.bounds)
  let width = room.width - (field.isBezeled || field.isBordered ? 4 : 0)
  let value =
    choices.dropLast().first {
      ($0 as NSString).size(withAttributes: attributes).width <= width
    } ?? fallback
  if previous == value { return }
  field.placeholderAttributedString = NSAttributedString(string: value, attributes: attributes)
  field.alignMacEditor()
}
