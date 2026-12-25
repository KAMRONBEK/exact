// Return may enable a disabled action by committing an edit. Once enabled, a
// subsequent disable cancels that key even if another turn re-enables the action.
@MainActor struct MacFieldReturn {
  final class Press {
    let window: NSWindow
    var enabled = false
    init(_ window: NSWindow) { self.window = window }
  }

  weak var pending: Press?

  mutating func applied() {
    guard let pending else { return }
    if pending.window.defaultButtonCell?.isEnabled == true {
      pending.enabled = true
    } else if pending.enabled {
      self.pending = nil
    }
  }
}

@MainActor func pressFieldDefault(
  _ host: SessionView, _ id: UInt32, _ editor: NSTextView, _ window: NSWindow,
  owns: @escaping (NSButton) -> Bool
) -> Bool {
  guard let field = host.snapshot?.node(id), field.flags & SceneFlag.fieldSubmit == 0 else {
    return false
  }
  let press = MacFieldReturn.Press(window)
  host.fieldReturn.pending = press
  host.fieldReturn.applied()
  guard host.commitActiveFieldDraft(for: id) else { return true }
  let draft = editor.string
  func pressWhenReady() {
    guard host.fieldReturn.pending === press, !host.retired, window.firstResponder === editor,
      host.snapshot?.node(id)?.generation == field.generation,
      !editor.hasMarkedText(), macSameUTF8(editor.string, draft)
    else { return }
    if !macEditsSettled(host, includingModules: false) {
      guard host.sessionError().isEmpty else { return }
      DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(2)) { pressWhenReady() }
    } else if let button = window.defaultButtonCell?.controlView as? NSButton,
      button.isEnabled, owns(button)
    {
      host.fieldReturn.pending = nil
      button.performClick(nil)
    }
  }
  pressWhenReady()
  return true
}
