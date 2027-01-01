extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView else { fatalError("missing session") }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else { fatalError(label) }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    until("mount") { host.firstFrameTime != nil }
    var dialogs = host.dialogHostStorage as! MacDialogHost
    let said = host.testIds.first { $0.value == "said" }!.key
    var expected = "Said"
    func expect(_ name: String, _ event: String) {
      if event != "-" { expected += " " + event }
      until("\(name) expected \(expected)") { host.snapshot?.text(said) == expected }
      guard dialogs.openDialogIds.count == (expected.hasSuffix(" open") ? 1 : 0) else {
        fatalError("\(name) left \(dialogs.openDialogIds.count) open after \(event)")
      }
    }
    func check(_ name: String, _ event: String, mouse: NSEvent? = nil, nativeButton: Bool = false) {
      let id = host.testIds.first { $0.value == name }!.key
      precondition(host.performAccessiblePress(id, mouse: mouse, nativeButton: nativeButton), name)
      expect(name, event)
    }
    let cases = CASES
    for line in cases.split(separator: "\n") where !line.hasPrefix("#") {
      let fields = line.split(separator: "\t")
      for (button, event) in zip(fields[1].split(separator: " "), fields[2].split(separator: " ")) {
        check(String(button), String(event))
      }
      if !dialogs.openDialogIds.isEmpty { check("Hide", "closed") }
    }
    if IS_AUTO {
      check("First", "open")
      func mouse(_ type: NSEvent.EventType, _ number: Int) -> NSEvent {
        let event = NSEvent.mouseEvent(
          with: type, location: NSPoint(x: 90, y: 20), modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: host.window!.windowNumber,
          context: nil, eventNumber: number, clickCount: 1, pressure: 0)!
        NSApp.postEvent(event, atStart: true)
        return NSApp.nextEvent(
          matching: [.leftMouseDown, .leftMouseUp], until: .distantPast, inMode: .default,
          dequeue: true)!
      }
      func dismiss(_ number: Int) {
        let down = mouse(.leftMouseDown, number)
        dialogs.popoverClosedByPlatform(dialogs.openDialogIds.first!, mouseDown: down.eventNumber)
      }
      dismiss(1)
      check("Second", "closed", mouse: mouse(.leftMouseUp, 1))
      check("First", "open")
      let target = dialogs.openDialogIds.first!
      dismiss(2)
      // The status item allows a new opening before sending the native button action.
      dialogs.allowStatusReopen(target)
      _ = mouse(.leftMouseUp, 2)
      check("Second", "closed", nativeButton: true)
      check("First", "open")
      dismiss(3)
      _ = mouse(.leftMouseUp, 3)
      expect("outside dismissal", "closed")
      _ = mouse(.leftMouseDown, 4)
      check("First", "open", mouse: mouse(.leftMouseUp, 4))
      dismiss(5)
      _ = mouse(.leftMouseUp, 5)
      expect("independent dismissal", "closed")
      check("Second", "open")
      check("Hide", "closed")

      // Finish the native close after AppKit has advanced to mouse-up.
      let window = host.window!
      window.orderFront(nil)
      defer { window.orderOut(nil) }
      dialogs = MacDialogHost(background: false)
      dialogs.host = host
      host.dialogHostStorage = dialogs
      check("First", "open")
      let panel = dialogs.nativePopovers.popovers.first!
      precondition(panel.behavior == .transient)
      _ = mouse(.leftMouseDown, 6)
      let up = mouse(.leftMouseUp, 6)
      panel.delegate?.popoverDidClose?(
        Notification(name: NSPopover.didCloseNotification, object: panel))
      check("Second", "closed", mouse: up)
    }
  }
}
