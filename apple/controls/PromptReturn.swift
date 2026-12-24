import UIKit

extension SessionView {
  @inline(__always) func pendingFieldCompletion<T>(_ id: T) -> Bool { false }

  // UIKit can dismiss a prompt on Return even when its preferred action is disabled.
  func handlePromptReturn(_ field: UITextField) -> Bool {
    let id = UInt32(clamping: field.tag)
    guard adoptedPromptFields.contains(id), views[id] === field,
      let node = snapshot?.node(id), node.flags & SceneFlag.fieldSubmit == 0,
      let alert = dialogues.owner() as? UIAlertController,
      alert.textFields?.first === field, let action = alert.preferredAction
    else { return false }
    guard field.markedTextRange == nil else { return true }
    let draft = field.text
    if !fieldCompletion(field, .returnKey) {
      finishTextInputChange(id, field)
      beginTextInputChange(id, field)
    }

    func pressWhenReady() {
      guard failure == nil, session != nil, dialogues.owner() === alert,
        !alert.isBeingDismissed, field.isFirstResponder, views[id] === field,
        snapshot?.node(id)?.generation == node.generation,
        field.markedTextRange == nil, field.text == draft
      else { return }
      if postedRuns != 0 || acknowledgement != nil || pendingFieldCompletion(id) {
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(2)) { pressWhenReady() }
        return
      }
      let owner = UInt32(clamping: alert.view.tag)
      guard action.isEnabled, alert.preferredAction === action,
        let part = dialogues.parts(owner).first(where: { $0.preferred != 0 }),
        let handler = dialogues.handlers[part.node]
      else { return }
      alert.dismiss(animated: true) {
        handler { target, close in self.dialogues.deliverAlert(target, then: close) }
      }
    }
    pressWhenReady()
    return true
  }
}
