import UIKit

extension UIAlertController {
  func setDefault(_ action: UIAlertAction) {
    preferredAction = action
    // The prompt field's delegate must receive Return even when the action is disabled.
    guard textFields?.first == nil else { return }
    // UIKit can dismiss an alert on Return even when its preferred action is disabled.
    let swallow = #selector(exactDisabledReturn)
    if action.isEnabled {
      if let command = keyCommands?.first(where: { $0.action == swallow }) {
        removeKeyCommand(command)
      }
    } else {
      let command = UIKeyCommand(input: "\r", modifierFlags: [], action: swallow)
      command.wantsPriorityOverSystemBehavior = true
      addKeyCommand(command)
    }
  }

  @objc private func exactDisabledReturn(_ command: UIKeyCommand) {}
}
