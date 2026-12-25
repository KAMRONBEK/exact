extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    // A release build prints no message for a failed precondition.
    func check(_ passed: Bool, _ step: String) { if !passed { fatalError(step) } }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ step: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      // AppKit ends an undo step in the run loop, also if the app is ready at once.
      repeat {
        if Date() > limit {
          fatalError("\(step): \(text("edits") ?? "-") \(text("draft")?.debugDescription ?? "-")")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      } while !ready()
    }
    until("open") { find("draft") != nil && macEditsSettled(host) }
    window.layoutIfNeeded()
    func area(_ name: String) -> MacAreaView {
      (host.views[find(name)!] as! SceneTextAreaScroll).textArea
    }
    let editor = area("draft")
    var taps = 0
    var edits = 0
    /// Presses a button and checks the draft and how many edits reached the app.
    func press(_ name: String, _ step: String, _ expected: String, changes: Bool = true) {
      taps += 1
      if changes { edits += 1 }
      check(host.performAccessiblePress(find(name)!), step)
      until(step) { text("taps") == "\(taps)" && macEditsSettled(host) }
      until(step) { text("draft") == expected && text("edits") == "\(edits)" }
      check(editor.editSource == expected, step)
    }
    func undo(_ expected: String, _ step: String) {
      edits += 1
      editor.undo(nil)
      until(step) { text("draft") == expected && text("edits") == "\(edits)" }
    }
    func range(_ part: String) -> NSRange { (editor.string as NSString).range(of: part) }

    let review = "# Weekly review"
    let runs = "Two runs failed."
    let list = "- Buy milk\n- Call Sam"
    let start = [review, runs, list].joined(separator: "\n\n")
    window.makeFirstResponder(nil)
    editor.setSelectedRange(range("runs"))
    press("down", "a block moved in an editor without focus", start, changes: false)
    press("other", "a plain textarea took a format", start, changes: false)
    check(window.firstResponder !== area("plain"), "a refused format moved the focus")

    press("bold", "bold", start.replacingOccurrences(of: "runs", with: "**runs**"))
    check(window.firstResponder === editor, "format did not focus its editor")
    check(editor.selectedRange() == range("runs"), "bold lost the selection")
    undo(start, "one undo removes the format")
    editor.setSelectedRange(range("runs"))
    press("link", "link", start.replacingOccurrences(of: "runs", with: "[runs](/plan)"))
    undo(start, "one undo removes the link")

    editor.setSelectedRange(range("runs"))
    let swapped = [review, list, runs].joined(separator: "\n\n")
    press("down", "move down", swapped)
    check(editor.selectedRange() == range("runs"), "the selection left its block")
    press("down", "the last block moved down", swapped, changes: false)
    undo(start, "one undo restores the order")
    editor.setSelectedRange(NSRange(location: range("Sam").location, length: 0))
    press("up", "a list moves whole", swapped)
    let top = [list, review, runs].joined(separator: "\n\n")
    press("up", "move to the top", top)
    press(
      "up", "the first block moved up", top,
      changes: false)

    let actions = editor.accessibilityCustomActions() ?? []
    check(actions.map(\.name) == ["Move Block Up", "Move Block Down"], "missing actions")
    check(actions[0].handler?() == false, "a refused action claimed success")
    check(actions[1].handler?() == true, "VoiceOver could not move the block")
    edits += 1
    until("VoiceOver moves the block") { text("draft") == swapped && text("edits") == "\(edits)" }
    func moves(_ field: MacAreaView) -> [NSMenuItem] {
      let menu = field.formatting?.textView?(
        field, menu: NSMenu(), for: NSEvent(), at: 0)
      return menu?.items.first { $0.title == "Move Block" }?.submenu?.items ?? []
    }
    check(moves(editor).map(\.isEnabled) == [true, true], "the context menu lost a move")
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    check(moves(editor).map(\.isEnabled) == [false, true], "a dead move is enabled")
    check(moves(area("plain")).isEmpty, "a plain field offers moves")
    window.makeFirstResponder(nil)
    check(editor.accessibilityCustomActions() ?? [] == [], "an unfocused editor kept them")
    check(area("plain").accessibilityCustomActions() ?? [] == [], "a plain field has moves")

    // Each picture is one character in the editor.
    let bytes =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="
    let pictures = ["One", "Two"].map { "![\($0)](data:image/png;base64,\(bytes))" }
    let album = pictures.joined(separator: "\n\n")
    window.makeFirstResponder(editor)
    let split = { [range("Two"), range("failed")].map { NSValue(range: $0) } }
    editor.setSelectedRanges(split(), affinity: .downstream, stillSelecting: false)
    press("up", "a split selection moves its block", start)
    check(editor.selectedRanges == split(), "the split selection left its block")
    undo(swapped, "one undo moves the split selection back")
    check(editor.selectedRanges == split(), "undo joined the split selection")
    editor.insertText(
      album, replacementRange: NSRange(location: 0, length: editor.textStorage!.length))
    edits += 1
    until("two pictures") { text("draft") == album && text("edits") == "\(edits)" }
    check(editor.textStorage!.length == 4, "a picture stayed text")
    editor.setSelectedRange(NSRange(location: 3, length: 0))
    press("up", "a picture moves with its block", pictures.reversed().joined(separator: "\n\n"))
    check(editor.textStorage!.length == 4, "a moved picture became text")
    undo(album, "one undo returns the pictures")
    undo(swapped, "one undo removes the pictures")
  }
}
