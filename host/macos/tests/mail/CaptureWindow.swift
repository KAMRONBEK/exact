extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func log() -> String { find("log").flatMap { host.snapshot?.text($0) } ?? "" }
    let limit = Date().addingTimeInterval(15)
    while find("leaf") == nil && Date() < limit { RunLoop.main.run(mode: .default, before: limit) }
    for (name, expected) in [
      ("leaf", "L"), ("border", " 80,25 "), ("move", "CD"), ("off", "CLD"),
      ("child", "CD"), ("none", "CD"), ("control", "D"), ("inert", ""), ("on", "BCD"),
      ("range", "CD"), ("gain", "L"),
    ] {
      let before = log()
      guard let id = find(name), let view = host.views[id] else { fatalError("missing \(name)") }
      if name == "on", let field = find("filter") {
        host.deliverMacNodeFocus(field, focused: true)
        host.noteFieldBlur(field)
      }
      let rect = view.convert(view.bounds, to: nil)
      let point = NSPoint(x: rect.midX, y: rect.midY)
      func mouse(_ type: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseDown ? 0.5 : 0)!
      }
      // NSSlider reads the release inside mouseDown.
      if view is SceneRangeView {
        NSApp.postEvent(mouse(.leftMouseUp), atStart: true)
        window.sendEvent(mouse(.leftMouseDown))
      } else {
        window.sendEvent(mouse(.leftMouseDown))
        window.sendEvent(mouse(.leftMouseUp))
      }
      guard log() == before + expected else {
        fatalError("\(name) expected \(before + expected), heard \(log())")
      }
    }
  }
}
