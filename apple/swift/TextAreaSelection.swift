import UIKit

@inline(__always) private func nextSelectionReport(_: some UIView, _ local: UInt64) -> UInt64 {
  local
}

@MainActor func selectionObserver(_ input: TextInputView) -> TextAreaSelections? {
  objc_getAssociatedObject(input, TextAreaSelections.key) as? TextAreaSelections
}

extension SessionView {
  // A plan with a `TextRange` links the concrete overload.
  @inline(__always) fileprivate func selectionName<T>(_: T) -> String { "" }
}

@MainActor final class TextAreaSelections {
  static let key = unsafeBitCast(TextAreaSelections.self, to: UnsafeRawPointer.self)
  private var revision: UInt64 = 0

  func observe(_ input: TextInputView) {
    let id = UInt32(clamping: input.tag)
    guard let host = input.textInputHost, input.isFirstResponder, input.markedTextRange == nil,
      let scene = host.snapshot, let generation = scene.node(id)?.generation,
      let hints: ExactSceneFieldHints = scene.row(id, .fieldhints), hints.editor_events & 1 != 0,
      let range = input.textInputSelection
    else { return }
    // The search bar checks for commits after the main queue drains. Queue its held write first.
    if let field = input as? UITextField, field.delegate !== host, host.composingFields[id] != nil {
      host.textInputDidChangeSelection(field)
    }
    revision += 1
    // UIKit can report selection before the edit delegate publishes the new value.
    DispatchQueue.main.async { [weak host, weak input, revision] in
      guard let host, let input, host.textAreaSelections.revision == revision,
        host.views[id] === input, input.isFirstResponder, input.markedTextRange == nil,
        input.textInputSelection == range,
        let scene = host.snapshot, let current = scene.node(id), current.generation == generation,
        current.flags & SceneFlag.disabled == 0, !scene.fieldInert(id),
        let hints: ExactSceneFieldHints = scene.row(id, .fieldhints), hints.editor_events & 1 != 0,
        let target = scene.nativeTarget(id)
      else { return }
      let text = input.textInputIsSecure ? "" : input.textInputText
      let name = host.selectionName(input)
      let mode: String
      if range.length == 0, let view = input as? UITextView,
        let affinity = view.textLayoutManager?.textSelections.first?.affinity
      {
        mode = affinity == .upstream ? "upstream" : "downstream"
      } else {
        mode = "none"
      }
      let record = "\(range.location) \(NSMaxRange(range)) \(mode) change\(name)\n\(text)"
      host.nativeInput(
        target, .selectionchange, request: nextSelectionReport(host, revision), value: record)
    }
  }
}
