extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView? { find(name).flatMap { host.views[$0] } }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label)") }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String) {
      until(name) { view(name)?.window != nil }
      guard host.performAccessiblePress(find(name)!) else { fatalError("press \(name)") }
    }
    func click(_ target: NSView, _ point: NSPoint) {
      func edge(_ kind: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: kind, location: target.convert(point, to: nil), modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: target.window!.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: kind == .leftMouseDown ? 1 : 0)!
      }
      // AppKit drops a press on most views while their window is not key.
      if !target.window!.isKeyWindow { target.window!.becomeKey() }
      // The root reads the current event, which AppKit takes from the queue. Text reads its own
      // release there. Every other view receives it here.
      NSApp.postEvent(edge(.leftMouseDown), atStart: false)
      NSApp.postEvent(edge(.leftMouseUp), atStart: false)
      guard
        let down = NSApp.nextEvent(
          matching: .leftMouseDown, until: .distantPast, inMode: .eventTracking, dequeue: true)
      else { fatalError("no press in the queue") }
      NSApp.sendEvent(down)
      if let release = NSApp.nextEvent(
        matching: .leftMouseUp, until: .distantPast, inMode: .eventTracking, dequeue: true)
      {
        NSApp.sendEvent(release)
      }
    }
    // Selectable text and a focusable box take focus themselves. Nothing handles the other five.
    let blank = ["blank", "words", "read", "hover", "focus", "within", "edge"]
    let kept = [
      "press", "bar", "held", "gap", "off", "through", "port", "inner", "grip", "listen", "frame",
    ]
    func check(_ place: String, _ extra: [String] = []) {
      until(place) { view("\(place)-typed")?.window?.isVisible == true }
      let owner = view("\(place)-typed")!.window!
      // An unpainted container needs its view only while it keeps the edit.
      guard view("\(place)-gap") == nil else { fatalError("\(place)-gap has a view already") }
      press("\(place)-hold")
      until("a view for \(place)-gap") { view("\(place)-gap") != nil }
      // The first field reports each visit once and each departure once.
      func visits() -> [Int] { text("\(place)-visits").split(separator: " ").map { Int($0)! } }
      owner.makeFirstResponder(nil)
      until("\(place) to settle") { visits()[0] == visits()[1] }
      var expected = visits()
      for name in ["typed", "saved", "note"] {
        let field = view("\(place)-\(name)")!
        let area = (field as? SceneTextAreaScroll)?.textArea
        func editing() -> Bool {
          guard let editor = owner.firstResponder as? NSTextView else { return false }
          return editor === area || editor.delegate === field
        }
        func focus() {
          guard owner.makeFirstResponder(area ?? field), editing()
          else { fatalError("\(place) \(name) did not take focus") }
          if name == "typed" { expected[0] += 1 }
        }
        for spot in (blank + kept).map({ "\(place)-\($0)" }) + extra {
          guard let target = view(spot), target.window === owner
          else { fatalError("\(spot) is not in the window of \(place)") }
          if !editing() { focus() }
          let center = NSPoint(x: target.bounds.midX, y: target.bounds.midY)
          // The container keeps the edit but leaves presses and scrolling to what lies behind it.
          if spot == "\(place)-gap" {
            let root = owner.contentView!.superview!
            let hit = owner.contentView!.hitTest(
              root.convert(target.convert(center, to: nil), from: nil))
            guard hit !== target else { fatalError("\(spot) takes a press") }
          }
          let grips = text("\(place)-grips")
          click(target, center)
          // A glass group hears the press on the retaining row inside it. The host delivers
          // pointer events in the main window and in a route sheet.
          if ["main-grip", "sheet-grip"].contains(spot) {
            until("\(spot)") { text("\(place)-grips") != grips }
          }
          let keeps = kept.contains { spot == "\(place)-\($0)" }
          guard editing() == keeps else {
            fatalError("\(spot) \(keeps ? "ended" : "did not end") the edit of \(name)")
          }
          if spot == "\(place)-read" || spot == "\(place)-focus" {
            guard (owner.firstResponder as? NSView)?.isDescendant(of: target) == true
            else { fatalError("\(spot) did not take focus itself") }
          }
          if name == "typed" {
            if !keeps { expected[1] += 1 }
            until("\(expected) after \(spot)") { visits() == expected }
          }
        }
        if !editing() { focus() }
        // The first line and the padding of the field belong to its editor. AppKit itself starts the
        // edit of a text field again there, which reports one departure and one visit.
        click(field, NSPoint(x: 3, y: 3))
        guard editing() else { fatalError("a press inside \(place) \(name) ended its edit") }
        if name == "typed" { expected = expected.map { $0 + 1 } }
        let away = view("\(place)-blank")!
        click(away, NSPoint(x: away.bounds.midX, y: away.bounds.midY))
        if name == "typed" { expected[1] += 1 }
        until("\(expected) after \(name)") { !editing() && visits() == expected }
      }
      // A blank press commits the draft of a field that only reports changes.
      let saved = view("\(place)-saved")!
      let draft = "draft \(place)"
      guard owner.makeFirstResponder(saved), let editor = owner.firstResponder as? NSTextView
      else { fatalError("no editor in \(place)") }
      editor.insertText(draft, replacementRange: NSRange(location: 0, length: 0))
      let target = view("\(place)-blank")!
      click(target, NSPoint(x: target.bounds.midX, y: target.bounds.midY))
      until("\(place) commit") { text("\(place)-kept") == draft }
      press("\(place)-hold")
      until("\(place)-gap to lose its view") { view("\(place)-gap") == nil }
    }
    check("main", ["list"])
    // A container that hears hover takes the pointer now that it has a view.
    let aimed = view("aimed")!
    let content = window.contentView!
    let spot = aimed.convert(NSPoint(x: 5, y: 5), to: nil)
    guard content.hitTest(content.superview!.convert(spot, from: nil)) === aimed
    else { fatalError("the container with a hover handler is not under the pointer") }
    // The box hands its focus to a field below and disables itself. On the direct engine the scroll
    // area also moves the box away from the pointer before AppKit delivers the press.
    let main = view("main-typed")!
    precondition(window.makeFirstResponder(main))
    click(view("hand")!, NSPoint(x: 10, y: 10))
    until("the field that the box chose") {
      (view("handed") as? NSTextField)?.currentEditor() != nil
    }
    window.makeFirstResponder(nil)
    func checkDialog(_ open: String, _ place: String) {
      let owner = view(open)?.window
      press(open)
      check(place)
      guard view("\(place)-typed")!.window !== owner else { fatalError("\(place) has no window") }
      press("\(place)-close")
      until("\(place) to close") { appOpenDialogsCount(host) == 0 }
    }
    checkDialog("ask", "plain")
    checkDialog("shine", "glass")
    checkDialog("point", "popover")
    press("route")
    // The page is mounted in the main window before it moves to its sheet.
    until("route sheet") {
      host.routeSheets.front.map { view("sheet-typed")?.window === $0 } ?? false
    }
    check("sheet")
    checkDialog("nest", "nested")
  }
}
