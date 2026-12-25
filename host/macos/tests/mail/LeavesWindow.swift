private final class WheelAt: NSEvent {
  var (place, number) = (NSPoint.zero, 0)
  override var type: NSEvent.EventType { .scrollWheel }
  override var locationInWindow: NSPoint { place }
  override var windowNumber: Int { number }
  override var window: NSWindow? { nil }
  override var modifierFlags: NSEvent.ModifierFlags { [] }
  override var phase: NSEvent.Phase { [] }
  override var momentumPhase: NSEvent.Phase { [] }
  override var hasPreciseScrollingDeltas: Bool { true }
  override var scrollingDeltaX: CGFloat { 0 }
  override var scrollingDeltaY: CGFloat { 4 }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func seen() -> String { find("seen").flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(5)
      while !ready() {
        guard Date() < deadline else { fatalError("waiting for \(label), saw \(seen())") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    until("first frame") { host.firstFrameTime != nil && find("drawing") != nil }
    if !window.isKeyWindow { window.becomeKey() }
    func point(_ name: String) -> NSPoint {
      guard let view = find(name).flatMap({ host.views[$0] }) else {
        fatalError("\(name) has no view")
      }
      return view.convert(NSPoint(x: 20, y: view.bounds.midY), to: nil)
    }
    func event(_ type: NSEvent.EventType, _ name: String) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: point(name), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseDown ? 0.5 : 0)!
    }
    var expected = ""
    for (name, mark) in [
      ("drawing", "d"), ("picture", "i"), ("word", "t"), ("plain", "v"), ("holder", "h"),
      ("inside", "b"),
    ] {
      host.mouseMoved(with: event(.mouseMoved, name))
      expected += mark + "+"
      until("enter " + name) { seen() == expected }
      let cursor: NSCursor = name == "inside" ? .pointingHand : .arrow
      guard host.currentCursor == cursor else { fatalError("wrong cursor over \(name)") }
      host.leavePointer()
      expected += mark + "-"
      until("leave " + name) { seen() == expected }
    }
    // Shared ancestors stay hovered. The outer box enters first and leaves last.
    for (name, change) in [
      ("deep-drawing", "o+g+1+"), ("deep-picture", "1-2+"), ("deep-word", "2-3+"),
      ("deep-box", "3-4+"), ("deep-paragraph", "4-"), ("deepest", "6+7+"),
    ] {
      host.mouseMoved(with: event(.mouseMoved, name))
      expected += change
      until("nested " + name) { seen().count >= expected.count }
      guard seen() == expected else { fatalError("\(name) out of order: \(seen())") }
    }
    host.leavePointer()
    expected += "7-6-g-o-"
    until("leave nested") { seen().count >= expected.count }
    guard seen() == expected else { fatalError("left out of order: \(seen())") }

    host.mouseMoved(with: event(.mouseMoved, "chart"))
    expected += "m20"
    until("move over a drawing") { seen() == expected }
    window.sendEvent(event(.leftMouseDown, "chart"))
    window.sendEvent(event(.leftMouseUp, "chart"))
    expected += "d20"
    until("press on a drawing") { seen() == expected }

    // A text reads the application's current event to know that the wheel is turning.
    let turn = CGEvent(
      scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: 4, wheel2: 0, wheel3: 0)!
    NSApp.postEvent(NSEvent(cgEvent: turn)!, atStart: true)
    _ = NSApp.nextEvent(matching: .scrollWheel, until: nil, inMode: .default, dequeue: true)
    guard NSApp.currentEvent?.type == .scrollWheel else { fatalError("no current wheel event") }
    for name in ["chart", "turned"] {
      let wheel = WheelAt()
      (wheel.place, wheel.number) = (point(name), window.windowNumber)
      _ = MacWheelInput().route(host, wheel, window)
    }
    expected += "w20w20"
    until("one wheel event each") { seen().count >= expected.count }
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
    guard seen() == expected else { fatalError("wheel events repeated: \(seen())") }

    // A drawing that listens for hover still lets its button take the click.
    guard let button = host.views[find("button")!] as? SceneBoxView,
      button.acceptsPointerPress(at: point("inside")),
      host.contentHit(at: point("inside"))?.isDescendant(of: button) == true
    else { fatalError("the drawing took the button's click") }
    guard !(host.contentHit(at: point("scaled")) is SceneBoxView) else {
      fatalError("a drawing without handlers took the pointer")
    }
  }
}
