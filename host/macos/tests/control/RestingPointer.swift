extension ExactMacAppDelegate {
  /// What passes under a pointer that rests gets no view, and AppKit looks for no cursor meanwhile.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    func check(_ ok: Bool, _ what: String) { if !ok { fatalError(what) } }
    func pump(_ seconds: Double = 8, until done: () -> Bool) {
      let deadline = Date().addingTimeInterval(seconds)
      while !done(), Date() < deadline {
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
      }
      check(done(), "nothing came")
    }
    window.layoutIfNeeded()
    window.displayIfNeeded()
    if !window.isKeyWindow { window.becomeKey() }
    pump { host.testIds.count > 12 }
    func node(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    let pane = host.views[node("pane")] as! SceneScrollView
    let at = host.convert(NSPoint(x: 50, y: 50), to: nil)
    func line() -> String {
      let under = host.testIds.filter { id, name in
        guard name.hasPrefix("line-") else { return false }
        let place = host.placement(id, in: host.snapshot!)
        return place.frame.contains(place.parent.convert(at, from: nil))
      }
      check(under.count == 1, "\(under) under the pointer")
      return under.first!.value
    }
    func wheel() {
      let event = CGEvent(
        scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -40, wheel2: 0,
        wheel3: 0)!
      event.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
      let from = pane.contentView.bounds.minY
      pane.scrollWheel(with: NSEvent(cgEvent: event)!)
      check(pane.isLiveScrolling, "the scroll is not live")
      pump { pane.contentView.bounds.minY >= from + 40 }
    }
    // As AppKit asks at each step of a scroll.
    func cursor() {
      host.cursorUpdate(
        with: NSEvent.enterExitEvent(
          with: .cursorUpdate, location: at, modifierFlags: [], timestamp: 1,
          windowNumber: window.windowNumber, context: nil, eventNumber: 0, trackingNumber: 0,
          userData: nil)!)
    }
    func move() {
      host.mouseMoved(
        with: NSEvent.mouseEvent(
          with: .mouseMoved, location: at, modifierFlags: [], timestamp: 1,
          windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 0,
          pressure: 0)!)
    }

    let first = line()
    let marks = host.testIds.filter { $0.value.hasPrefix("mark-") }.keys
    check(!marks.isEmpty && marks.allSatisfy { host.views[$0] == nil }, "a mark with a view")
    cursor()
    check(host.views[node(first)] != nil, "no view under a pointer over a page at rest")
    check(host.hoveredNode == node("row" + first.dropFirst(4)), "no hover")
    check(window.areCursorRectsEnabled, "the cursor rests with the page")
    wheel()
    cursor()
    let passing = line()
    check(passing != first, "nothing moved")
    check(host.views[node(passing)] == nil, "a view for what passes under the pointer")
    check(host.hoveredNode == nil, "what has moved away is hovered")
    check(!window.areCursorRectsEnabled, "AppKit goes on looking for the cursor")
    move()
    check(window.areCursorRectsEnabled, "a moved pointer keeps its cursor")
    check(host.views[node(line())] != nil, "no view under a pointer that moved")
    wheel()
    cursor()
    check(!window.areCursorRectsEnabled, "the next step finds the cursor at rest")
    pump { !pane.isLiveScrolling }
    check(window.areCursorRectsEnabled, "the cursor rests after the scroll")
    window.orderOut(nil)
  }
}
