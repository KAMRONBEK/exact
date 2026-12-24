import AppKit

extension MacAlertPresentation {
  func installKeys(on alert: NSAlert) {
    guard let index = actions.firstIndex(where: \.preferred) else { return }
    // NSAlert assigns equivalents during presentation, including by localized title.
    for (button, action) in zip(alert.buttons, actions) {
      button.keyEquivalent = action.style == 1 ? "\u{1b}" : ""
    }
    let button = alert.buttons[index]
    button.keyEquivalent = "\r"
    alert.window.defaultButtonCell = button.cell as? NSButtonCell
    if actions[index].style == 1 {
      let escape = AlertEscape()
      escape.button = button
      alert.window.contentView?.addSubview(escape)
    }
  }

  func syncButtons(in snapshot: Snapshot) {
    guard let alert, actions.contains(where: \.preferred) else { return }
    for (index, button) in zip(actions.indices, alert.buttons) {
      let action = actions[index]
      let enabled =
        snapshot.node(action.node).map {
          $0.generation == action.generation && $0.flags & SceneFlag.disabled == 0
            && !snapshot.inert(action.node)
        } == true
      if action.enabled != enabled {
        actions[index].enabled = enabled
        button.isEnabled = enabled
      }
    }
  }
}

// A button has one key equivalent. Keep Escape local to the sheet when Return
// already belongs to its cancel button.
private final class AlertEscape: NSView {
  weak var button: NSButton?

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    guard event.keyCode == 53,
      event.modifierFlags.intersection([.command, .shift, .option, .control]).isEmpty,
      (window?.firstResponder as? NSTextView)?.hasMarkedText() != true,
      let button, button.isEnabled
    else { return false }
    button.performClick(nil)
    return true
  }
}
