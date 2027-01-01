extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing reorder window") }
    func require(_ check: Bool, _ message: String = "", line: Int = #line) {
      if !check { fatalError("selection check at line \(line) \(message)") }
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else {
          fatalError("\(label), saw \(text("drop")), \(text("order")) \(host.sessionError())")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    func grip(_ row: String) -> NSView { host.views[find("grip-" + row)!]! }
    func center(_ view: NSView) -> NSPoint {
      view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
    }
    func send(_ type: NSEvent.EventType, _ point: NSPoint) {
      window.sendEvent(
        NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: type == .leftMouseUp ? 0 : 0.5)!)
    }
    func key(_ code: UInt16, _ characters: String, move: Bool = false) {
      window.sendEvent(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: move ? [.command, .option] : [],
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, characters: characters,
          charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)!)
    }
    func moved(_ row: String) -> NSView? {
      let handle: ExactSceneReorder = host.snapshot!.row(find("grip-" + row)!, .reorder)!
      return host.views[handle.row_node]
    }
    func effect(_ row: String) -> CABasicAnimation? {
      moved(row)?.layer?.animation(forKey: "exact.reorder") as? CABasicAnimation
    }
    func shift(_ row: String) -> CGFloat? {
      guard let effect = effect(row), effect.keyPath == "position.y" else { return nil }
      return effect.toValue as? CGFloat
    }
    func hidden(_ row: String) -> Bool { effect(row)?.keyPath == "opacity" }
    func lift() -> CALayer? {
      host.layer?.sublayers?.first { $0.contents != nil && $0.zPosition == 10_000 }
    }
    func painted(_ layer: CALayer) -> NSColor? {
      let pixels = NSBitmapImageRep(cgImage: layer.contents as! CGImage)
      return pixels.colorAt(x: pixels.pixelsWide * 3 / 4, y: pixels.pixelsHigh / 2)
    }

    until("the rows") { find("grip-E") != nil }
    if !window.isKeyWindow { window.becomeKey() }
    window.layoutIfNeeded()
    let source = center(grip("B"))
    let destination = center(grip("A"))
    send(.leftMouseDown, source)
    send(.leftMouseDragged, destination)
    // `A` makes room for both rows, and `C` for `D` alone.
    until("one gap of both heights") {
      abs((shift("A") ?? 0) - 108) < 0.5 && abs((shift("C") ?? 0) - 64) < 0.5
    }
    require(hidden("B") && hidden("D") && effect("E") == nil)
    until("rows that move with their views") {
      ["A", "B", "C", "D"].allSatisfy { movesAlone(moved($0)) }
    }
    guard let held = lift(), let other = held.sublayers?.first, held.sublayers?.count == 1,
      let root = host.layer
    else { fatalError("the lift holds no second row") }
    until("the second row under the held one") {
      let top = root.convert(held.bounds, from: held)
      let next = root.convert(other.bounds, from: other)
      return abs(top.midY - host.convert(destination, from: nil).y) < 1
        && abs(next.minY - top.maxY) < 1 && abs(next.height - top.height * 64 / 44) < 1
    }
    let colour = painted(other)
    require(
      colour.map { $0.redComponent > 0.8 && $0.blueComponent < 0.4 } == true,
      "the second row shows \(String(describing: colour))")
    key(53, "\u{1b}")
    send(.leftMouseUp, destination)
    require(lift() == nil && !hidden("B") && !hidden("D") && effect("A") == nil)
    require(text("drop") == "0: Ready", "Escape dropped the rows")

    send(.leftMouseDown, source)
    send(.leftMouseDragged, destination)
    send(.leftMouseUp, destination)
    until("one drop of the three selected rows") {
      text("drop") == "1: B D T to A in rows" && text("order").hasPrefix("B D T A C E F")
    }
    until("the lift lands") { lift() == nil && !hidden("B") && !hidden("D") }

    // Keys and actions step over the rows that move, and one that is not selected moves alone.
    require(window.makeFirstResponder(grip("D")))
    key(125, "\u{f701}", move: true)
    until("Move down with the keyboard") {
      text("drop") == "2: B D T to C in rows" && text("order").hasPrefix("A B D T C E F")
    }
    func act(_ row: String, _ name: String) -> Bool {
      let actions = grip(row).accessibilityCustomActions() ?? []
      return actions.first { $0.name == name }?.handler?() == true
    }
    require(act("T", "Move up"))
    until("the action Move up") { text("drop") == "3: B D T to A in rows" }
    require(!act("B", "Move up"), "the first rows accepted Move up")
    require(act("C", "Move up"))
    until("the action of a row that is not selected") {
      text("drop") == "4: C to A in rows" && text("order").hasPrefix("B D T C A E F")
    }

    // A selected row below the window joins the lift when the list scrolls to it.
    require(host.performAccessiblePress(find("sort")!))
    until("the first order") { text("order").hasPrefix("A B C D E F") && find("grip-D") != nil }
    window.layoutIfNeeded()
    guard let list = host.views[find("rows")!] as? SceneScrollView else { fatalError("no list") }
    let edge = list.contentView.convert(
      NSPoint(x: 24, y: list.contentView.bounds.maxY - 2), to: nil)
    send(.leftMouseDown, center(grip("B")))
    send(.leftMouseDragged, edge)
    require(lift()?.sublayers?.count == 1, "a row out of view is in the lift")
    until("the last selected row joins the lift") { lift()?.sublayers?.count == 2 }
    require(find("grip-A") == nil && list.mainAxis().offset > 300)
    until("three rows below each other") {
      let tops = lift()?.sublayers?.map(\.frame.minY).sorted() ?? []
      return tops.count == 2 && abs(tops[0] - 44) < 0.5 && abs(tops[1] - 108) < 0.5
    }
    send(.leftMouseUp, edge)
    until("the drop after the scroll") {
      text("drop").hasPrefix("5: B D T to ") && text("order").hasPrefix("A C E F G")
        && lift() == nil
    }
    until("the rows at the place of the drop") {
      ["B", "D", "T"].allSatisfy { row in find("grip-" + row).map { host.views[$0] != nil } == true
      }
    }
  }
}
