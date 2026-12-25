extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func keys() -> String { find("keys").flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline {
          fatalError(
            "waiting for \(label), \(keys()), \(String(describing: window.firstResponder))")
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    func tab(back: Bool = false, in sheet: NSWindow? = nil) {
      let key = back ? "\u{19}" : "\t"
      let window = sheet ?? window
      window.sendEvent(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: back ? .shift : [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false,
          keyCode: 48)!)
    }
    // A background run draws a dialog inside the page. Use a real sheet.
    let dialogs = MacDialogHost(background: false)
    dialogs.host = host
    host.dialogHostStorage = dialogs
    if !window.isKeyWindow { window.becomeKey() }
    until("mount") { find("last") != nil }
    let first = host.views[find("first")!]!
    let last = host.views[find("last")!]!
    let area = (host.views[find("draft")!] as! SceneTextAreaScroll).textArea
    let reader = MacParagraph.reader(host.views[find("reader")!] as! SceneTextView)!
    precondition(window.makeFirstResponder(host))
    tab()
    until("veto at root") { keys() == "T" && !host.shortcutInput.hasPendingKey }
    precondition(window.firstResponder === host)
    tab()
    until("first button") {
      keys() == "TT" && window.firstResponder === first
        && host.snapshot?.text(find("active")!) == "Focus on first"
    }
    precondition(window.makeFirstResponder(reader))
    reader.selectAll(nil)
    tab()
    until("veto at selection") { keys() == "TTT" && !host.shortcutInput.hasPendingKey }
    precondition(window.firstResponder === reader && reader.selectedRange().length == 9)
    tab()
    until("next after selection") { keys() == "TTTT" && window.firstResponder === area }
    for name in ["read", "flag", "size", "folder"] {
      tab()
      until("control " + name) {
        (window.firstResponder as? NSControl)?.superview === host.views[find(name)!]
          && (name != "read" || host.snapshot?.text(find("next")!) == "draft>read")
      }
    }
    precondition(area.string == "Draft")
    tab()
    // The page hears the key of each control before the focus moves.
    until("last button") { window.firstResponder === last && keys() == "TTTTTTTT" }
    for name in ["folder", "size", "flag", "read"] {
      tab(back: true)
      until("back to " + name) {
        (window.firstResponder as? NSControl)?.superview === host.views[find(name)!]
      }
    }
    tab(back: true)
    until("return to text area") {
      window.firstResponder === area && host.snapshot?.text(find("next")!) == "read>draft"
    }
    tab(back: true)
    until("skip negative rank") { window.firstResponder === first }
    tab()
    until("text area after a button") {
      window.firstResponder === area && host.snapshot?.text(find("next")!) == "first>draft"
    }
    precondition(area.string == "Draft")
    guard host.performAccessiblePress(find("options")!) else { fatalError("options refused") }
    until("sheet") { find("done").flatMap { host.views[$0]?.window?.sheetParent } === window }
    let done = host.views[find("done")!]!
    let sheet = done.window!
    let note = (host.views[find("note")!] as! SceneTextAreaScroll).textArea
    // The sheet shows its controls from the bottom up. Tab follows the page's order.
    precondition(sheet.makeFirstResponder(note))
    tab(in: sheet)
    until("check box in the sheet") {
      (sheet.firstResponder as? NSControl)?.superview === host.views[find("always")!]
    }
    tab(in: sheet)
    until("button in the sheet") { sheet.firstResponder === done }
    tab(in: sheet)
    until("text area in the sheet") { sheet.firstResponder === note }
    tab(back: true, in: sheet)
    until("back to the button in the sheet") { sheet.firstResponder === done }
    precondition(note.string == "Note")
  }
}
