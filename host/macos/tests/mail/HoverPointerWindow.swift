extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    window.layoutIfNeeded()
    window.displayIfNeeded()
    if !window.isKeyWindow { window.becomeKey() }
    func find(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func expect(_ name: String, _ expected: String) {
      let id = find(name)
      let limit = Date().addingTimeInterval(8)
      while host.snapshot?.text(id) != expected {
        guard Date() < limit else {
          fatalError("expected \(expected), got \(host.snapshot?.text(id) ?? "")")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    // AppKit raises an exception when the subtype or pressure of this event is read.
    func cursorUpdate(_ x: Int, _ y: Int) {
      host.cursorUpdate(
        with: NSEvent.enterExitEvent(
          with: .cursorUpdate, location: host.pointerRoot.convert(NSPoint(x: x, y: y), to: nil),
          modifierFlags: [.shift], timestamp: 1, windowNumber: window.windowNumber, context: nil,
          eventNumber: 0, trackingNumber: 0, userData: nil)!)
    }
    func move(_ x: Int, _ y: Int, kind: NSEvent.EventType = .mouseMoved, pressure: Float = 0) {
      let point = host.pointerRoot.convert(NSPoint(x: x, y: y), to: nil)
      let mouse = NSEvent.mouseEvent(
        with: kind, location: point, modifierFlags: [.shift],
        timestamp: 1, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
        clickCount: 0, pressure: pressure)!
      if kind != .mouseMoved {
        precondition(mouse.belongs(to: window), "wrong window")
        precondition(host.activePointerRoot(in: window) != nil, "inactive root")
        precondition(host.isWindowKey, "window lost the key")
        _ = host.routePointer(mouse, from: window)
        return
      }
      let raw = mouse.cgEvent!
      raw.setIntegerValueField(.mouseEventDeltaX, value: 15)
      raw.setIntegerValueField(.mouseEventDeltaY, value: 3)
      let event = NSEvent(cgEvent: raw)!
      precondition(event.deltaX == 15 && event.deltaY == 3)
      host.mouseMoved(with: event)
    }
    let list = host.views[find("list")] as! NSScrollView
    list.contentView.scroll(to: NSPoint(x: 0, y: 10))
    cursorUpdate(30, 25)
    expect(
      "report",
      "true pad mouse 1 1 true true 26 31 30 25 0 0 -1 0 0 1 false false false false false")
    host.leavePointer()
    expect(
      "report", "false pad mouse 1 1 false true 0 0 0 0 0 0 -1 0 0 1 false false false false false")
    // A cursor update can come while a button is held.
    let held = class_getClassMethod(NSEvent.self, #selector(getter: NSEvent.pressedMouseButtons))!
    let live = method_getImplementation(held)
    let first: @convention(block) (AnyObject) -> Int = { _ in 1 }
    method_setImplementation(held, imp_implementationWithBlock(first))
    cursorUpdate(30, 25)
    expect(
      "report",
      "true pad mouse 1 1 true true 26 31 30 25 0 0 -1 1 0.5 1 false false false false false")
    method_setImplementation(held, live)
    host.leavePointer()
    for (y, enter, leave) in [
      (100, "pointer 1", "pointer 1"), (140, "box 120", "box 0"), (180, "flag", "flag"),
    ] {
      move(30, y)
      expect("mixed", "true " + enter)
      move(180, y)
      expect("mixed", "false " + leave)
    }
    move(5, 214)
    expect("report", "parent -1")
    move(5, 254)
    expect("report", "parent 0")
    for (kind, pressure, buttons) in [
      (NSEvent.EventType.mouseMoved, Float(0), "0 0"),
      (.leftMouseDragged, 0, "1 0.5"),
      (.leftMouseDragged, 0.75, "1 0.75"),
      (.rightMouseDragged, 0, "2 0.5"),
      (.otherMouseDragged, 0, "4 0.5"),
    ] {
      for (x, inside) in [(30, true), (180, false)] {
        move(x, 25, kind: kind, pressure: pressure)
        expect(
          "report",
          "\(inside) pad mouse 1 1 true true \(x - 4) 31 \(x) 25 0 0 -1 \(buttons) 1 false false false false false"
        )
      }
    }
  }
}
