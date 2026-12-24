import UIKit

extension SessionView {
  @objc func textFieldShouldReturn(_ field: UITextField) -> Bool {
    settleFieldLength(field)
    if handlePromptReturn(field) { return false }
    fieldCompletion(field, .returnKey)
    return true
  }
}
