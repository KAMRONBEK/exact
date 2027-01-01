import UIKit

/// Request zero supplies only offsets for the next edit, including marked input.
@MainActor func postEditSelection(_ input: TextInputView) {
  let node = UInt32(clamping: input.tag)
  guard let host = input.textInputHost, let scene = host.snapshot,
    let hints: ExactSceneFieldHints = scene.row(node, .fieldhints),
    hints.editor_events & (1 << 16) != 0,
    let range = input.textInputSelection, let target = scene.nativeTarget(node)
  else { return }
  let value = "\(range.location) \(NSMaxRange(range))"
  host.nativeInput(target, .selectionchange, value: value, reportError: false)
}

extension SessionView {
  func sendMarkedInput(_ id: UInt32, _ text: String, _ capture: FieldCapture) -> Bool {
    guard let target = snapshot?.nativeTarget(id) else { return false }
    if nativeInput(target, .markedinput, request: capture.isSecure ? 1 : 0, value: text) {
      consumeQueuedFieldCapture(id, capture)
      rememberFieldDelivery(id, text)
    } else {
      settleFields()
    }
    return true
  }
}
