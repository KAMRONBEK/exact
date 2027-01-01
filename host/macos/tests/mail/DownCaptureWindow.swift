extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing pointer window")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func log() -> String { find("log").flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ expected: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(15)
      while !ready() {
        if Date() > limit { fatalError("expected \(expected), heard \(log())") }
        RunLoop.main.run(mode: .default, before: limit)
      }
    }
    until("card") { find("card") != nil }
    guard let id = find("card"), let card = host.views[id] else { fatalError("missing card") }
    // The empty box has no native view of its own. Hit each row in window coordinates.
    let first = card.convert(card.bounds, to: nil)
    for (index, expected) in [
      "card M I D P", "stop M P", "prevent M I D P", "off M I D", "plain M I",
      "scroll", "pass P", "blocked", "group", "move D", "inside D",
    ].enumerated() {
      let point = NSPoint(x: first.midX, y: first.midY - CGFloat(index) * first.height)
      func mouse(_ type: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseDown ? 0.5 : 0)!
      }
      let down = mouse(.leftMouseDown)
      let up = mouse(.leftMouseUp)
      // The window can be inactive. Deliver an unclaimed click to its native responder.
      if !window.isKeyWindow, let hit = host.contentHit(at: point) as? SceneControlView {
        if !host.routePointer(down, from: window) { hit.mouseDown(with: down) }
        if !host.routePointer(up, from: window) { hit.mouseUp(with: up) }
      } else {
        window.sendEvent(down)
        window.sendEvent(up)
      }
      until(expected) { log() == expected }
    }
  }
}
