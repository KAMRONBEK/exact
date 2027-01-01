import UIKit

/// Inspect the field at the point the host hands the option to UIKit.
@MainActor func observeCombo(_ field: UITextField, _ option: String?) -> String? {
  guard let index = CommandLine.arguments.firstIndex(of: "--observe-status") else { return option }
  let token = CommandLine.arguments[index + 1]
  if field.accessibilityTraits.contains(.button) {
    NSLog("Exact status %@ post button trait", token)
  }
  if #available(iOS 18, *) {
    let expanded = field.accessibilityLabel?.contains("result") == true
    if field.accessibilityExpandedStatus != (expanded ? .expanded : .collapsed) {
      NSLog("Exact status %@ post wrong expansion", token)
    }
  }
  if let option {
    NSLog("Exact status %@ post %@", token, field.isFirstResponder ? option : "lost focus")
    if option == "Pear", let host = field.textInputHost, let scene = host.snapshot,
      let id = UInt32(exactly: field.tag), let node = scene.node(id)
    {
      let label = field.accessibilityLabel
      func language() -> String? {
        field.accessibilityAttributedLabel?.attribute(
          .accessibilitySpeechLanguage, at: 0, effectiveRange: nil) as? String
      }
      if language() != "fr" { NSLog("Exact status %@ post lost language", token) }
      host.syncAccess(field, id, node, scene)
      if language() != "fr" { NSLog("Exact status %@ post lost language after sync", token) }
      if field.accessibilityLabel != label || field.accessibilityTraits.contains(.button) {
        NSLog("Exact status %@ post lost field presentation", token)
      }
    }
  }
  return option
}
