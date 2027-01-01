extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    // A release build drops the message of a failed precondition.
    var failures: [String] = []
    func check(_ holds: Bool, _ claim: @autoclosure () -> String, line: UInt = #line) {
      if !holds { failures.append("line \(line): \(claim())") }
    }
    window.appearance = NSAppearance(named: .aqua)
    func until(_ label: @autoclosure () -> String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label()) after \(failures)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    until("mount") { find("area") != nil && find("line") != nil }
    let line = host.views[find("line")!] as! SceneTextField
    let area = (host.views[find("area")!] as! SceneTextAreaScroll).textArea
    let ink = packedNSColor(0xd520_52ff)
    func painted(_ editor: NSTextView, _ at: Int) -> Bool {
      if let layout = editor.textLayoutManager, let content = layout.textContentManager,
        let start = content.location(content.documentRange.location, offsetBy: at)
      {
        var found = false
        layout.enumerateRenderingAttributes(from: start, reverse: false) { _, attributes, range in
          found =
            (attributes[.foregroundColor] as? NSColor) == ink
            && content.offset(from: range.location, to: start) >= 0
          return false
        }
        return found
      }
      return editor.layoutManager?.temporaryAttribute(
        .foregroundColor, atCharacterIndex: at, effectiveRange: nil) as? NSColor == ink
    }
    check(window.makeFirstResponder(area), "area focus")
    check(painted(area, 3) && !painted(area, 2), "area range")
    check(
      line.attributedStringValue.attribute(.foregroundColor, at: 3, effectiveRange: nil) as? NSColor
        == ink, "inactive line")
    area.string = "hi @lee"
    paintMacField(area, area)
    check(!painted(area, 3), "stale @sam paint on @lee")
    area.string = "hi @sam"
    paintMacField(area, area)
    for (id, field) in [(area.nodeId, area as NSView), (line.nodeId, line as NSView)] {
      check(window.makeFirstResponder(field), "focus")
      let editor = field as? NSTextView ?? line.activeEditor!
      check(painted(editor, 3) && !painted(editor, 2), "focused range")
      let original = editor.string
      // New ranges arrive during composition, with no old paint to mask a missed update.
      if editor === area {
        paintMacField(area, area, clear: true)
      } else {
        paintMacLine(line, clear: true)
      }
      check(!painted(editor, 4), "removed range")
      editor.setMarkedText(
        "s", selectedRange: NSRange(location: 1, length: 0),
        replacementRange: NSRange(location: 4, length: 1))
      check(editor.hasMarkedText(), "same candidate")
      if editor === area { paintMacField(area, area) } else { paintMacLine(line) }
      editor.unmarkText()
      until("same candidate") {
        !editor.hasMarkedText() && editor.string == original
          && FieldPaintCompletion.observer(editor) == nil
      }
      check(painted(editor, 4), "same candidate paint \(id)")
      let end = original.utf16.count
      editor.setSelectedRange(NSRange(location: end, length: 0))
      editor.insertText("7", replacementRange: editor.selectedRange())
      until("edit") { host.snapshot?.text(id) == original + "7" }
      check(painted(editor, end) && editor.selectedRange().location == end + 1, "edit and caret")
      if editor === area { area.undo(nil) } else { editor.undoManager?.undo() }
      until("undo") { host.snapshot?.text(id) == original }
      editor.setMarkedText(
        "あ", selectedRange: NSRange(location: 1, length: 0),
        replacementRange: NSRange(location: 4, length: 1))
      check(editor.hasMarkedText(), "lost composition")
      editor.unmarkText()
      until("commit") { host.snapshot?.text(id) == editor.string && !editor.hasMarkedText() }
      check(painted(editor, 4), "commit paint")
    }
    let plain = host.views[find("plainLine")!] as! SceneTextField
    for reason in ["blur", "cover", "disable"] {
      check(window.makeFirstResponder(line), "decorated focus")
      let shared = line.activeEditor!
      check(painted(shared, 3), "missing paint before \(reason)")
      if reason == "cover" { line.saveInterruptedEdit() }
      if reason == "disable" { line.isEnabled = false }
      if reason != "blur" { check(!painted(shared, 3), "paint after \(reason)") }
      check(window.makeFirstResponder(plain), "plain focus")
      check(plain.activeEditor === shared && !painted(shared, 3), "shared paint after \(reason)")
      until("cell after \(reason)") {
        line.attributedStringValue.attribute(.foregroundColor, at: 3, effectiveRange: nil)
          as? NSColor == ink
      }
      line.isEnabled = true
    }
    if !failures.isEmpty { fatalError(failures.joined(separator: "\n")) }
  }
}
