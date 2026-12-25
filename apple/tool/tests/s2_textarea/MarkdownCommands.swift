import UIKit

// The shared engine tests which block moves. This double moves "one\n\ntwo" both ways.
func exact_mac_block_move(
  _: UnsafePointer<CChar>, _: Int, _ start: UInt32, _: UInt32, _ target: UInt32
) -> UnsafeMutablePointer<CChar>? {
  switch (target, start) {
  case (1, 0...3):
    return strdup(
      "{\"announcement\":\"Moved below two\",\"replacements\":[[0,8,\"two\\n\\none\"]],\"selections\":[[6,6]]}"
    )
  default: return strdup("{\"announcement\":\"Block is already first\"}")
  }
}

/// `format` reaches the editor through the drain that also carries setRangeText.
@MainActor func checkMarkdownCommands(
  _ host: SessionView, _ s: Snapshot, _ editor: MarkdownTextArea
) {
  func check(_ condition: Bool, _ message: String) { TextAreaProbeMain.check(condition, message) }
  func send(_ line: String, to id: UInt32 = 4) -> Bool {
    let text = line.unicodeScalars.map { (UInt32(64), $0.value) }
    return host.replaceTextCommand(([(61, id)] + text + [(65, 4)])[...])
  }
  func edit(_ line: String, _ expected: String, _ selection: NSRange) {
    let original = editor.text
    let before = host.posts.count
    check(send(line), "\(line.debugDescription) did not reach the editor")
    check(
      editor.text == expected && editor.selectedRange == selection,
      "\(line.debugDescription) made \(editor.text.debugDescription)")
    check(
      host.posts.count == before + 1 && host.posts.last?.1 == expected,
      "a Markdown command must deliver one complete edit")
    editor.undoManager?.undo()
    check(editor.text == original, "undo must take back the whole command")
    host.settleFields()
  }
  func reset(_ text: String, _ range: Range<Int>) {
    editor.text = text
    editor.selectedRange = NSRange(range)
    editor.undoManager?.removeAllActions()
  }

  reset("chapter", 2..<5)
  check(editor.resignFirstResponder(), "the editor kept the focus")
  let posts = host.posts.count
  check(!send("unknown\n") && !editor.isFirstResponder, "an unknown command moved the focus")
  check(!send("bold\n", to: 1), "a field without Markdown took a command")
  s.nodes[4]!.flags |= SceneFlag.disabled
  check(!send("bold\n") && !editor.isFirstResponder, "a disabled editor took a command")
  s.nodes[4]!.flags &= ~SceneFlag.disabled
  s.hints[4]!.max_length_plus_one = 9
  check(!send("bold\n") && !editor.isFirstResponder, "a command past maxlength moved the focus")
  s.hints[4]!.max_length_plus_one = 0
  check(
    editor.text == "chapter" && host.posts.count == posts, "a refused command changed the editor")
  reset("**abcdef**", 2..<8)
  s.hints[4]!.max_length_plus_one = 6
  check(
    !send("bold\n") && editor.text == "**abcdef**", "a shorter result past maxlength was cut to fit"
  )
  s.hints[4]!.max_length_plus_one = 0
  reset("chapter", 2..<5)
  edit("bold\n", "ch**apt**er", NSRange(4..<7))
  check(editor.isFirstResponder, "format did not focus its editor")

  reset("one\n\ntwo", 1..<1)
  edit("moveBlockDown\n", "two\n\none", NSRange(6..<6))
  // Settling wrote the app's own value.
  reset("one\n\ntwo", 1..<1)
  let settled = host.posts.count
  _ = send("moveBlockUp\n")
  check(
    editor.text == "one\n\ntwo", "the first block moved up: \(editor.text.debugDescription)")
  check(!send("moveBlockDown\nextra"), "a block move took an argument")
  check(editor.resignFirstResponder(), "the editor kept the focus")
  check(
    !send("moveBlockDown\n") && !editor.isFirstResponder, "a block moved in an unfocused editor")
  check(host.posts.count == settled, "a refused move posted an edit")
  check(editor.becomeFirstResponder(), "the editor lost its focus")

  func menu() -> UIMenu? {
    host.textView(editor, editMenuForTextIn: editor.selectedRange, suggestedActions: [])
  }
  reset("one\n\ntwo", 1..<1)
  let kept = UIAccessibilityCustomAction(name: "Row") { _ in true }
  editor.accessibilityCustomActions = [kept]
  check(
    menu() == nil && editor.accessibilityCustomActions == [kept], "a plain editor offered a move")
  s.hints[4]!.markdown = 5
  let titles = ["Move Block Up", "Move Block Down"]
  let actions = editor.accessibilityCustomActions ?? []
  check(actions.map(\.name) == ["Row"] + titles, "VoiceOver lost an action")
  let items = (menu()?.children.first as? UIMenu)?.children.compactMap { $0 as? UIAction } ?? []
  check(items.map(\.title) == titles, "a caret lost the moves in the edit menu")
  check(
    items.map { $0.attributes.contains(.disabled) } == [true, false], "the menu offers a dead move")
  check(actions[1].actionHandler?(actions[1]) == false, "a refused action claimed success")
  check(actions[2].actionHandler?(actions[2]) == true, "VoiceOver could not move the block")
  check(editor.text == "two\n\none", "the action left the block in place")
  UIControl().sendAction(items[1])
  check(editor.text == "two\n\none", "a stale menu moved another block")
  editor.undoManager?.undo()
  editor.selectedRange = NSRange(1..<1)
  UIControl().sendAction(items[1])
  check(editor.text == "two\n\none", "the menu could not move the block")
  host.settleFields()
  s.hints[4]!.markdown = 1
  editor.accessibilityCustomActions = nil
}
