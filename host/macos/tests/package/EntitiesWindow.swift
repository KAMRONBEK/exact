extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("Missing library window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func waitUntil(_ what: String, _ done: () -> Bool) {
      let deadline = Date().addingTimeInterval(15)
      while !done() {
        if Date() > deadline {
          fatalError("Expected \(what), got \(text("selected")) and \(text("answer"))")
        }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
      window.layoutIfNeeded()
    }
    waitUntil("a mounted row") { find("A") != nil }
    window.becomeKey()
    func click(_ name: String, _ flags: NSEvent.ModifierFlags = []) {
      let target = host.views[find(name)!]!
      let point = target.convert(NSPoint(x: target.bounds.midX, y: target.bounds.midY), to: nil)
      let content = window.contentView!
      let hit = content.hitTest(content.superview!.convert(point, from: nil))
      guard let hit, hit.isDescendant(of: target) else {
        fatalError("\(name) is covered by \(String(describing: hit))")
      }
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 0)!
        if type == .leftMouseDown { hit.mouseDown(with: event) } else { hit.mouseUp(with: event) }
      }
    }
    func expect(_ keys: String, at offset: Int) {
      waitUntil(keys) { text("selected") == "Selected [\(keys)]" }
      click("request")
      waitUntil("an answer") { text("answer") == "Answer \(offset) [\(keys)]" }
    }
    expect("", at: 0)
    click("A")
    click("B", .command)
    expect("A,B", at: 0)
    click("away")
    waitUntil("A to unmount") { find("A") == nil }
    expect("A,B", at: 3200)
    click("top")
    waitUntil("A to mount") { find("A") != nil }
    click("A", .command)
    expect("B", at: 0)
  }
}
