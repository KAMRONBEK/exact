import UIKit

// Keep the alternatives with their styling. Replacing the placeholder on a reused
// field drops them together, even when the new hint has the same first word.
private let choicesKey = NSAttributedString.Key("ExactPlaceholderChoices")

@MainActor func installHintChoices(_ field: UITextField, _ id: UInt32, _ scene: Snapshot) {
  guard let row: ExactSceneFieldHints = scene.row(id, .fieldhints),
    row.editor_events & (1 << 17) != 0, let hint = field.attributedPlaceholder, hint.length > 0
  else { return }
  let choices = hint.string.components(separatedBy: "\n").filter { !$0.isEmpty }
  guard let first = choices.first else {
    field.placeholder = nil
    return
  }
  var attributes = hint.attributes(at: 0, effectiveRange: nil)
  attributes[choicesKey] = choices
  field.attributedPlaceholder = NSAttributedString(string: first, attributes: attributes)
  field.setNeedsLayout()
}

@MainActor func fitHintChoices(_ field: UITextField) {
  guard let hint = field.attributedPlaceholder, hint.length > 0,
    let choices = hint.attribute(choicesKey, at: 0, effectiveRange: nil) as? [String],
    let fallback = choices.last
  else { return }
  var attributes = hint.attributes(at: 0, effectiveRange: nil)
  if attributes[.font] == nil { attributes[.font] = field.font }
  // UISearchTextField shrinks the placeholder rectangle to the current hint.
  // Its text rectangle keeps all the space between the accessories.
  let width =
    field is UISearchTextField
    ? field.textRect(forBounds: field.bounds).width
    : field.placeholderRect(forBounds: field.bounds).width
  let value =
    choices.dropLast().first {
      ($0 as NSString).size(withAttributes: attributes).width <= width
    } ?? fallback
  if value != hint.string {
    field.attributedPlaceholder = NSAttributedString(string: value, attributes: attributes)
  }
}
