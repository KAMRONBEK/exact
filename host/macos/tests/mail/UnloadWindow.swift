extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing primary window") }
    func check(_ passed: Bool, _ message: String = "", line: Int = #line) {
      if !passed { fatalError("window review at line \(line) \(message)") }
    }
    var mode = RunLoop.Mode.default
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(20)
      while !ready() {
        check(Date() < deadline, label)
        window.layoutIfNeeded()
        _ = RunLoop.main.run(mode: mode, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String, in target: SessionView? = nil) {
      let host = target ?? host
      until(name) {
        guard let id = host.testIds.first(where: { $0.value == name })?.key else { return false }
        return host.performAccessiblePress(id)
      }
    }
    until("first frame") { host.firstFrameTime != nil }
    let snapshot = host.snapshot
    host.snapshot = nil
    check(allowsMacClose(window), "no mounted scene to review")
    host.snapshot = snapshot
    let id = host.testIds.first { $0.value == "draft" }!.key
    let field = host.views[id] as! NSTextField
    check(window.makeFirstResponder(field))
    let editor = field.currentEditor() as! NSTextView
    let options = Bundle.main.object(forInfoDictionaryKey: "ExactWindow") as? [String: Any]
    let kept = options?["keepRunning"] as? Bool == true
    if kept {
      editor.insertText("edited", replacementRange: editor.selectedRange())
    } else {
      editor.setMarkedText(
        "edited", selectedRange: NSRange(location: 6, length: 0),
        replacementRange: editor.selectedRange())
      check(editor.hasMarkedText())
    }
    window.performClose(nil)
    check(!editor.hasMarkedText(), "unfinished composition")
    check(window.isVisible && !host.retired, "close missed the draft")
    press("stay")
    var replies: [Bool] = []
    if kept && !macDefersQuit {
      window.orderOut(nil)
      check(reviewMacQuit { replies.append($0) } == .terminateCancel)
      check(window.isVisible && replies.isEmpty)
      press("stay")
      press("save")
      check(applicationShouldTerminate(NSApp) == .terminateNow)
      window.performClose(nil)
      until("clean close hides") { !window.isVisible }
      showMacWindow(window)
      let sheet = NSWindow()
      window.beginSheet(sheet)
      check(window.attachedSheet === sheet)
      MacUnloadReview.answer(host, true)
      until("dismiss sheet and hide") { window.sheets.isEmpty && !window.isVisible }
      check(!host.retired)
      return
    }
    check(macDefersQuit)
    if kept {
      var returned = false
      DispatchQueue.main.async {
        let deadline = Date().addingTimeInterval(10)
        var sent = false
        let timer = Timer(timeInterval: 0.05, repeats: true) { _ in
          MainActor.assumeIsolated {
            check(Date() < deadline, "missing HTTP quit reply")
            if !sent, let id = host.testIds.first(where: { $0.value == "upload" })?.key {
              sent = host.performAccessiblePress(id)
            }
          }
        }
        RunLoop.main.add(timer, forMode: .modalPanel)
        NSApp.terminate(nil)
        timer.invalidate()
        check(sent && window.isVisible && !host.retired)
        returned = true
      }
      until("cancel quit after upload") { returned }
    }
    for approve in [false, true] {
      let count = replies.count
      check(reviewMacQuit { replies.append($0) } == .terminateLater)
      press(approve ? "finish" : "stay")
      let deadline = Date().addingTimeInterval(10)
      while replies.count == count {
        check(Date() < deadline, "missing quit reply")
        _ = RunLoop.main.run(mode: .modalPanel, before: deadline)
      }
      check(replies.count == count + 1 && replies.last == approve && !host.retired)
    }
    if kept {
      check(window.isVisible, "quit approval hid the window")
      window.performClose(nil)
      press("finish")
      until("approved close hides") { !window.isVisible }
      showMacWindow(window)
    }
    if !kept {
      press("new")
      func auxiliary() -> ExactWindow? {
        NSApp.windows.compactMap { $0 as? ExactWindow }.first {
          $0 !== window && $0.sessionView?.firstFrameTime != nil
        }
      }
      until("second window") { auxiliary() != nil }
      let second = auxiliary()!
      let other = second.sessionView!
      check(allowsMacClose(second), "a clean window saw the first draft")
      press("save")
      let sheet = NSWindow()
      second.beginSheet(sheet)
      check(second.attachedSheet === sheet)
      check(applicationShouldTerminate(NSApp) == .terminateNow)
      until("auxiliary sheet still attached") { second.sheets.isEmpty }
      press("edit")
      press("edit", in: other)
      second.performClose(nil)
      press("stay", in: other)
      let deferredSheet = NSWindow()
      second.beginSheet(deferredSheet)
      for approve in [false, true] {
        second.orderOut(nil)
        check(!second.isVisible)
        let count = replies.count
        check(reviewMacQuit { replies.append($0) } == .terminateLater)
        mode = .modalPanel
        check(!second.isVisible, "reviewed the hidden window first")
        press("finish")
        until("second prompt") { other.testIds.values.contains("stay") }
        check(second.isVisible && second.attachedSheet === deferredSheet)
        press("save")
        let allowed = allowsMacClose(window)
        MacUnloadReview.answer(host, true)
        check(!allowed && !host.retired && window.isVisible, "closed an earlier window")
        press("edit")
        let repeated = reviewMacQuit { _ in fatalError("second quit received a reply") }
        press(approve ? "finish" : "stay", in: other)
        until("both reviews") { replies.count > count }
        mode = .default
        check(repeated == .terminateCancel, "restarted quit")
        check(replies.count == count + 1 && replies.last == approve)
        check(!host.retired && !other.retired)
        if approve {
          until("deferred sheet dismissal") { second.sheets.isEmpty }
        } else {
          check(second.attachedSheet === deferredSheet)
        }
      }
      replies.removeLast(2)
      press("save", in: other)
      second.performClose(nil)
      until("clean auxiliary close") { other.retired }
    }
    check(reviewMacQuit { replies.append($0) } == .terminateLater)
    check(!allowsMacClose(window))
    window.close()
    check(host.retired && host.workspaceStorage == nil)
    check(replies == [false, true, false], "retirement left quit pending")
    host.teardownForTermination()
    check(replies.count == 3)
  }
}
