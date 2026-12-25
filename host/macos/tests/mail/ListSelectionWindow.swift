extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("Missing mail window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func waitFor(_ name: String, _ value: String) {
      let deadline = Date().addingTimeInterval(15)
      while text(name) != value {
        if Date() > deadline { fatalError("Expected \(value), got \(text(name))") }
        RunLoop.main.run(mode: .default, before: deadline)
      }
      window.layoutIfNeeded()
    }
    waitFor("count", "200 loaded")
    window.becomeKey()
    func click(_ id: Int, _ flags: NSEvent.ModifierFlags, _ count: Int) {
      let row = host.views[find("thread-\(id)")!] as! SceneControlView
      let point = row.convert(NSPoint(x: row.bounds.midX, y: row.bounds.midY), to: nil)
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 0)!
        if type == .leftMouseDown { row.mouseDown(with: event) } else { row.mouseUp(with: event) }
      }
      waitFor("checked", "\(count) selected")
    }
    click(4, [], 1)
    click(1, .shift, 4)
    click(2, .command, 3)
    for i in 0...5 {
      let row = host.views[find("thread-\(i)")!] as! SceneControlView
      precondition(row.isAccessibilitySelected() == [1, 3, 4].contains(i))
    }
    host.keyDown(
      with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: "e",
        charactersIgnoringModifiers: "e",
        isARepeat: false, keyCode: 14)!)
    waitFor("count", "197 loaded")
    for i in 0...5 {
      precondition((find("thread-\(i)") == nil) == [1, 3, 4].contains(i))
    }
  }
}
