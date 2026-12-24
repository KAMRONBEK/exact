extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(5)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until("editor") { find("edit") != nil }
    let scroll = host.views[find("edit")!] as! SceneTextAreaScroll
    let area = scroll.textArea
    precondition(window.makeFirstResponder(area))
    func route(_ value: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) -> Bool {
      let window = macInputWindow(host)!
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: value, charactersIgnoringModifiers: value, isARepeat: false,
        keyCode: code)!
      let owned = routeAppEditorKey(host, window, event)
      until("delivery") { !host.shortcutInput.hasPendingKey }
      return owned
    }
    func check(_ ok: Bool, _ name: String) {
      if !ok { fatalError("editor key: \(name)") }
    }
    check(!route("\t", 48), "collapsed Tab")
    until("Tab") { text("keys") == "Tab" }
    for flags: NSEvent.ModifierFlags in [.option, .shift, .command, .control] {
      check(!route("\r", 36, flags), "Return with modifier \(flags.rawValue)")
    }
    check(route("\r", 36), "send inserted a newline")
    until("expanded") { text("keys") == "TabEnterEnterEnterEnterEnter" }
    check(route("\t", 48), "suggestion Tab")
    check(route("\u{f701}", 125, [.numericPad, .function]), "suggestion Down")
    check(route("\u{f700}", 126), "suggestion Up")
    check(!route("\u{f700}", 126, .shift), "selection")
    check(route("\u{1b}", 53), "Escape")
    until("dismissed") { text("keys")?.hasSuffix("Escape") == true }
    check(route("\u{3}", 76), "keypad Enter")
    area.setMarkedText(
      "한", selectedRange: NSRange(location: 1, length: 0),
      replacementRange: NSRange(location: 0, length: 0))
    check(!route("\r", 36) && area.hasMarkedText(), "composition")
    area.insertText("ㅎ", replacementRange: area.markedRange())
    // An input method can replace the previous character without moving the caret.
    func compose(_ editor: NSTextView) {
      until("first caret") { text("last") == "1:1:ㅎ" }
      for letter in ["하", "한"] {
        editor.insertText(letter, replacementRange: NSRange(location: 0, length: 1))
        until("caret after \(letter)") { text("last") == "1:1:\(letter)" }
      }
    }
    compose(area)
    let line = host.views[find("line")!] as! SceneTextField
    precondition(window.makeFirstResponder(line))
    line.activeEditor!.insertText("ㅎ", replacementRange: NSRange(location: 0, length: 0))
    compose(line.activeEditor!)

    // Escape closes the suggestions of an editor before the dialog around it.
    precondition(window.makeFirstResponder(area))
    _ = route("o", 31)
    until("dialog") { appOpenDialogsCount(host) == 1 && find("answer") != nil }
    let answer = (host.views[find("answer")!] as! SceneTextAreaScroll).textArea
    precondition(answer.window!.makeFirstResponder(answer))
    check(route("\u{1b}", 53), "Escape in a dialog")
    until("closed") { appOpenDialogsCount(host) == 0 }
    precondition(window.makeFirstResponder(area))
    _ = route("o", 31)
    until("dialog again") { appOpenDialogsCount(host) == 1 && find("answer") != nil }
    let again = (host.views[find("answer")!] as! SceneTextAreaScroll).textArea
    precondition(again.window!.makeFirstResponder(again))
    check(!route("\r", 36), "a plain editor's newline")
    until("dialog suggestions") { text("open") == "true" }
    check(route("\r", 36), "suggestion Return")
    check(route("\u{1b}", 53), "Escape from suggestions")
    until("suggestions closed") { text("open") == "false" }
    check(appOpenDialogsCount(host) == 1, "the dialog closed with its suggestions")
  }
}
