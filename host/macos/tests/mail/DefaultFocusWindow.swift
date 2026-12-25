@MainActor private var suggestions: [(window: NSWindow, elements: [Any])] = []

extension NSAccessibility {
  // Swift prefers this overload to AppKit's in the host's own call.
  @MainActor static func post(
    element: NSWindow, notification: NSAccessibility.Notification,
    userInfo: [NSAccessibility.NotificationUserInfoKey: Any]
  ) {
    guard notification == .layoutChanged else { return }
    suggestions.append((element, userInfo[.uiElements] as? [Any] ?? []))
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView,
      let windows = windowRegistryStorage as? MacWindowRegistry, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label): \(suggestions)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func find(_ name: String, in view: SessionView) -> UInt32? {
      view.testIds.first { $0.value == name }?.key
    }
    func question(in view: SessionView) -> String? {
      find("question", in: view).flatMap { view.snapshot?.text($0) }
    }
    func press(_ name: String) {
      precondition(host.performAccessiblePress(find(name, in: host)!), "press \(name)")
    }
    // A suggestion waits one turn of the main queue.
    func settle() {
      var passed = false
      DispatchQueue.main.async { passed = true }
      until("the main queue") { passed }
    }
    func expect(_ count: Int) {
      settle()
      guard suggestions.count == count else {
        fatalError("expected \(count) suggestions: \(suggestions)")
      }
    }
    func expectQuestion(_ view: SessionView, _ window: NSWindow) {
      guard let made = suggestions.last, made.window === window, made.elements.count == 1,
        let element = made.elements.first as? NSView,
        element === view.views[find("question", in: view)!]
      else { fatalError("the question was not suggested: \(suggestions)") }
    }

    until("the question") { question(in: host) == "Question 0" }
    if !window.isKeyWindow { window.becomeKey() }
    until("the first suggestion") { !suggestions.isEmpty }
    expect(1)
    expectQuestion(host, window)
    guard let field = host.views[find("answer", in: host)!] as? NSTextField,
      field.currentEditor() != nil
    else { fatalError("the suggestion took keyboard focus from the answer") }

    press("next")
    until("the next card") { question(in: host) == "Question 1" }
    expect(1)

    press("review")
    until("the second window") {
      windows.findWindow(sessionId: 2, targetId: nil)?.sessionView
        .flatMap { question(in: $0) } == "Question 0"
    }
    let second = windows.findWindow(sessionId: 2, targetId: nil)!
    window.resignKey()
    if second.sessionView?.isWindowKey != true { second.becomeKey() }
    until("the second suggestion") { suggestions.count > 1 }
    expect(2)
    expectQuestion(second.sessionView!, second)

    second.resignKey()
    window.becomeKey()
    window.resignKey()
    second.becomeKey()
    expect(2)
    second.orderOut(nil)
    window.orderOut(nil)
  }
}
