extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > limit {
          fatalError(
            "input \(text("log") ?? "nil"), order \(text("order") ?? "nil"), count \(text("count") ?? "nil")"
          )
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until { find("editor") != nil }
    let rich = (host.views[find("rich")!] as! SceneTextAreaScroll).textArea
    precondition(window.makeFirstResponder(rich))
    rich.selectAll(nil)
    let bold = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: .command,
      timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
      context: nil, characters: "b", charactersIgnoringModifiers: "b", isARepeat: false, keyCode: 11
    )!
    precondition(rich.performKeyEquivalent(with: bold))
    until { text("rich") == "**hello**" && macEditsSettled(host) }
    guard text("moves") == "insertReplacementText[**hello**]2:7;2:7;" else {
      fatalError("bold moves \(text("moves") ?? "nil")")
    }

    let area = (host.views[find("editor")!] as! SceneTextAreaScroll).textArea
    precondition(window.makeFirstResponder(area))
    let typing = NSRange(location: NSNotFound, length: 0)
    var expected = ""
    func check(_ value: String, _ events: String) {
      expected += events
      until { text("editor") == value && macEditsSettled(host) }
      guard text("log") == expected else { fatalError("input received \(text("log") ?? "nil")") }
    }
    area.insertText("🌊", replacementRange: typing)
    check("🌊", "insertText[🌊]2-2;")
    area.insertText("a", replacementRange: typing)
    area.insertText("b", replacementRange: typing)
    area.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
    area.doCommand(by: #selector(NSResponder.insertNewline(_:)))
    check(
      "🌊a\n",
      "insertText[a]3-3;insertText[b]4-4;deleteContentBackward[-]3-3;insertLineBreak[\n]4-4;")
    area.setSelectedRange(NSRange(location: 2, length: 0))
    area.doCommand(by: #selector(NSResponder.deleteForward(_:)))
    check("🌊\n", "deleteContentForward[-]2-2;")
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    until { area.editorUndo.groupingLevel == 0 }
    area.breakUndoCoalescing()
    precondition(board.setString("xy", forType: .string) && area.readSelection(from: board))
    check("🌊xy\n", "insertFromPaste[xy]4-4;")
    until { area.editorUndo.groupingLevel == 0 }
    area.undo(nil)
    check("🌊\n", "historyUndo[-]2-2;")
    area.redo(nil)
    check("🌊xy\n", "historyRedo[-]4-4;")

    let both = (host.views[find("both")!] as! SceneTextAreaScroll).textArea
    area.setMarkedText(
      "한", selectedRange: NSRange(location: 1, length: 0), replacementRange: typing)
    precondition(window.makeFirstResponder(both))
    check("🌊xy한\n", "insertText[한]5-5;")
    precondition(window.makeFirstResponder(area))
    area.writingValue = true
    _ = area.shouldChangeText(
      inRanges: [NSValue(range: area.selectedRange())], replacementStrings: ["stale"])
    area.writingValue = false
    area.textStorage!.deleteCharacters(in: NSRange(location: 4, length: 1))
    area.didChangeText()
    check("🌊xy\n", "deleteContentBackward[-]4-4;")
    precondition(window.makeFirstResponder(both))
    for part in ["ㅎ", "하"] {
      both.setMarkedText(
        part, selectedRange: NSRange(location: 1, length: 0), replacementRange: typing)
    }
    both.insertText("한", replacementRange: typing)
    until { text("both") == "한" && macEditsSettled(host) }
    both.insertText("x", replacementRange: typing)
    until { text("both") == "한x" && macEditsSettled(host) }
    both.setSelectedRange(NSRange(location: 0, length: 0))
    until { text("order")?.hasSuffix("move[한x]0;") == true }
    guard text("count") == "2",
      text("order") == "insertText[한]1;move[한]1;insertText[한x]2;move[한x]2;move[한x]0;"
    else { fatalError("event order \(text("order") ?? "nil")") }

    let preview = (host.views[find("selection")!] as! SceneTextAreaScroll).textArea
    precondition(window.makeFirstResponder(preview))
    preview.setSelectedRange(NSRange(location: 1, length: 0))
    until { text("order")?.hasSuffix("move[abc]1;") == true }
    preview.insertText("z", replacementRange: typing)
    until { text("order")?.hasSuffix("move[azbc]2;") == true }
    precondition(window.makeFirstResponder(both))
    both.setSelectedRange(NSRange(location: 2, length: 0))
    for _ in 0..<1000 { both.insertText("s", replacementRange: typing) }
    until { text("count") == "1002" && macEditsSettled(host) }
    precondition(text("both") == "한x" + String(repeating: "s", count: 1000))

    // A handler that rewrites the text gets one report of the caret, with the text that is shown.
    let loud = (host.views[find("loud")!] as! SceneTextAreaScroll).textArea
    precondition(window.makeFirstResponder(loud))
    var caps = ""
    func shouted(_ value: String, _ events: String) {
      caps += events
      until { text("loud") == value && loud.string == value && macEditsSettled(host) }
      // The selection watch reports in the next turn. A second report would come then.
      var turned = false
      DispatchQueue.main.async { turned = true }
      until { turned && macEditsSettled(host) && text("caps")?.count ?? 0 >= caps.count }
      guard text("caps") == caps else { fatalError("rewritten \(text("caps") ?? "nil")") }
    }
    loud.insertText("ab", replacementRange: typing)
    shouted("AB", "insertText[ab]2;move[AB]2;")
    loud.insertText("Z", replacementRange: typing)
    shouted("ABZ", "insertText[Z]3;move[ABZ]3;")
    // A blur confirms a composition. The page gets its text once, then.
    loud.setMarkedText(
      "か", selectedRange: NSRange(location: 1, length: 0), replacementRange: typing)
    precondition(text("caps") == caps)
    precondition(window.makeFirstResponder(both))
    until { text("caps")?.hasPrefix(caps + "insertText[か]4;") == true }
    precondition(window.makeFirstResponder(loud))
    loud.setSelectedRange(NSRange(location: 4, length: 0))
    until { macEditsSettled(host) }
    let long = String(repeating: "wide 🌊 ", count: 12_500)
    precondition(board.clearContents() != 0 && board.setString(long, forType: .string))
    let start = Date()
    precondition(loud.readSelection(from: board))
    until { text("loud") == "ABZか" + long.uppercased() && macEditsSettled(host) }
    NSLog(
      "pasted %d characters in %.0f ms", long.utf16.count, Date().timeIntervalSince(start) * 1000)
    precondition(text("size") == "\(long.utf16.count)")
  }
}
