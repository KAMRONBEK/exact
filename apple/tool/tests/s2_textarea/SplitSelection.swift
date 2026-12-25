import UIKit

// The Rust bridge has a separate UTF-16 wire test. This double makes the
// delegate boundary observable without linking an engine into the probe.
func exact_mac_markdown(
  _: UnsafePointer<CChar>, _: Int, _ ranges: UnsafePointer<UInt32>, _ count: Int,
  _ command: String, _: String
) -> UnsafeMutablePointer<CChar>? {
  let offsets = Array(UnsafeBufferPointer(start: ranges, count: 2 * count))
  guard count == 1 else {
    switch (command, offsets) {
    case ("selection", [0, 3, 8, 13]):
      return strdup("{\"formats\":\"\",\"unavailable\":\"code link\"}")
    case ("selection", [2, 5, 14, 19]):
      return strdup("{\"formats\":\"bold\",\"unavailable\":\"code link\"}")
    case ("bold", [0, 3, 8, 13]):
      return strdup(
        "{\"replacements\":[[0,0,\"**\"],[3,3,\"**\"],[8,8,\"**\"],[13,13,\"**\"]],"
          + "\"selections\":[[2,5],[14,19]]}")
    default: return nil
    }
  }
  switch (command, offsets[0], offsets[1]) {
  case ("selection", 2, 5), ("selection", 1, 5):
    return strdup("{\"formats\":\"\",\"unavailable\":\"code\"}")
  case ("selection", 4, 7), ("selection", 3, 7):
    return strdup("{\"formats\":\"bold\",\"unavailable\":\"\"}")
  case ("bold", 2, 5):
    return strdup("{\"replacements\":[[2,2,\"**\"],[5,5,\"**\"]],\"selections\":[[4,7]]}")
  case ("bold", 1, 5):
    return strdup("{\"replacements\":[[1,1,\"**\"],[5,5,\"**\"]],\"selections\":[[3,7]]}")
  case ("newline", 4, 6):
    return strdup("{\"selections\":[[3,3]],\"replacements\":[[2,8,\"\\n\"]]}")
  case ("paragraph", 7, 7):
    return strdup("{\"selections\":[[9,9]],\"replacements\":[[7,7,\"\\n\\n\"]]}")
  default: return nil
  }
}
func exact_mac_markdown_free(_ result: UnsafeMutablePointer<CChar>) { free(result) }

// These take the place of the length check that an app links.
@MainActor func fieldLimit(_ row: ExactSceneFieldHints?) -> Int? {
  row.flatMap { $0.max_length_plus_one > 0 ? Int($0.max_length_plus_one) - 1 : nil }
}

extension SessionView {
  func acceptFieldLength(_: TextInputView, _ edit: (NSRange, String)?) -> Bool {
    edit == nil || !refusesEdits
  }
}

extension TextAreaProbeMain {
  // One drag over text of both directions can select two ranges.
  @available(iOS 26.0, *)
  static func checkSplitFormatting(_ host: SessionView, _ editor: MarkdownTextArea) {
    let source = "one two three"
    let formatted = "**one** two **three**"
    let split = [NSRange(0..<3), NSRange(8..<13)]
    let after = [NSRange(2..<5), NSRange(14..<19)]
    func bold() -> UIAction? {
      let menu = host.textView(
        editor, editMenuForTextInRanges: editor.selectedRanges.map { NSValue(range: $0) },
        suggestedActions: [])
      let formats = (menu?.children.last as? UIMenu)?.children ?? []
      check(!formats.contains { $0.title == "Toggle Link" }, "a split selection offered a link")
      return formats.first { $0.title == "Bold" } as? UIAction
    }
    editor.text = source
    editor.undoManager?.removeAllActions()
    editor.selectedRanges = split
    guard let command = bold() else {
      check(false, "a split selection lost Bold")
      return
    }
    check(command.state == .off, "unformatted ranges marked bold")
    editor.selectedRange = NSRange(0..<13)
    UIControl().sendAction(command)
    check(editor.text == source, "stale split command formatted the enclosing range")

    editor.selectedRanges = split
    host.refusesEdits = true
    UIControl().sendAction(command)
    host.refusesEdits = false
    check(editor.text == source, "a refused edit produced \(editor.text.debugDescription)")
    check(editor.selectedRanges == split, "a refused edit selected \(editor.selectedRanges)")
    check(editor.undoManager?.canUndo == false, "a refused edit left an undo step")

    let posts = host.posts.count
    UIControl().sendAction(command)
    check(editor.text == formatted, "split Bold produced \(editor.text.debugDescription)")
    check(editor.selectedRanges == after, "split Bold selected \(editor.selectedRanges)")
    check(
      host.posts.count == posts + 1 && host.posts.last?.1 == formatted,
      "split Bold must deliver one complete edit")
    check(bold()?.state == .on, "split Bold lost its active state")
    for _ in 0..<2 {
      editor.undoManager?.undo()
      check(editor.text == source, "one Undo left \(editor.text.debugDescription)")
      check(editor.selectedRanges == split, "Undo selected \(editor.selectedRanges)")
      check(editor.undoManager?.canUndo == false, "split Bold took more than one undo step")
      editor.undoManager?.redo()
      check(editor.text == formatted, "Redo produced \(editor.text.debugDescription)")
      check(editor.selectedRanges == after, "Redo selected \(editor.selectedRanges)")
    }
    editor.undoManager?.removeAllActions()
  }
}
