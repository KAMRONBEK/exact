extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func reader(_ name: String) -> MacParagraph {
      MacParagraph.reader(host.views[find(name)!] as! SceneTextView)!
    }
    func click(_ paragraph: MacParagraph, _ offset: Int, control: Bool = false) -> NSEvent {
      let rect = paragraph.firstRect(
        forCharacterRange: NSRange(location: offset, length: 1), actualRange: nil)
      precondition(rect.height > 0)
      return NSEvent.mouseEvent(
        with: control ? .leftMouseDown : .rightMouseDown,
        location: window.convertPoint(fromScreen: NSPoint(x: rect.midX, y: rect.midY)),
        modifierFlags: control ? .control : [], timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
        pressure: 1)!
    }
    until("mount") { find("sentence") != nil }
    window.alphaValue = 0
    window.makeKeyAndOrderFront(nil)
    window.becomeKey()
    window.layoutIfNeeded()
    let menus = host.menuHostStorage as! MacMenuHost
    let sentence = reader("sentence")
    precondition(window.makeFirstResponder(sentence))
    let book = NSRange(location: 3, length: 1)
    sentence.setSelectedRange(book)
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    for (index, offset) in [3, 0, 0].enumerated() {
      precondition(sentence.selectedRange() == book)
      window.sendEvent(click(sentence, offset, control: index == 2))
      until("sentence menu") { menus.activeContextMenu != nil }
      let menu = menus.activeContextMenu!
      precondition(menu.items.map(\.title) == ["Save sentence"])
      precondition(text("target") == "first" && text("clicks") == String(index + 1))
      precondition(sentence.selectedRange() == book)
      if index == 0 {
        menu.performActionForItem(at: 0)
        until("saved sentence") { text("saved") == "first" }
      }
      menus.menuDidClose(menu)
      precondition(window.firstResponder === sentence && sentence.selectedRange() == book)
      board.declareTypes(sentence.writablePasteboardTypes, owner: nil)
      precondition(sentence.writeSelection(to: board, types: sentence.writablePasteboardTypes))
      precondition(board.string(forType: .string) == "本")
    }
    var lookups: [Bool] = []
    let center = NotificationCenter.default
    let token = center.addObserver(
      forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil
    ) { note in
      MainActor.assumeIsolated {
        let menu = note.object as! NSMenu
        lookups.append(menu.items.contains { $0.title.hasPrefix("Look Up") })
        CFRunLoopPerformBlock(CFRunLoopGetMain(), RunLoop.Mode.eventTracking.rawValue as CFString) {
          menu.cancelTracking()
        }
      }
    }
    defer { center.removeObserver(token) }
    var clicks = 3
    for control in [false, true] {
      for name in ["plain", "system", "blocked", "missing", "nested", "local"] {
        let view = reader(name)
        let selected = NSRange(location: 0, length: 4)
        view.setSelectedRange(selected)
        lookups.removeAll()
        window.sendEvent(click(view, 6, control: control))
        if name != "plain" {
          clicks += 1
          until(name) { text("target") == (name == "nested" ? "ancestor" : name) }
        }
        if name == "nested" || name == "local" {
          until("ancestor menu") { menus.activeContextMenu != nil }
          let menu = menus.activeContextMenu!
          precondition(menu.items.map(\.title) == ["Save sentence"])
          menus.menuDidClose(menu)
        }
        if name == "plain" || name == "system" {
          precondition(lookups == [true], name)
          precondition((view.selectedRange() == selected) == (name == "system"), name)
        } else {
          precondition(lookups.isEmpty && view.selectedRange() == selected, name)
        }
        precondition(menus.activeContextMenu == nil && text("clicks") == String(clicks), name)
      }
    }
    // The action gets the clicked character, the app's menu opens, and the selection stays.
    let characters = reader("characters")
    for (offset, character) in [(2, "生"), (4, "声")] {
      let selected = NSRange(location: offset, length: 1)
      characters.setSelectedRange(selected)
      for control in [true, false] {
        window.sendEvent(click(characters, 6, control: control))
        clicks += 1
        until("character menu") {
          text("clicks") == String(clicks) && menus.activeContextMenu != nil
        }
        let menu = menus.activeContextMenu!
        precondition(text("record") == "6 7" && menu.items.map(\.title) == ["Save sentence"])
        menus.menuDidClose(menu)
        precondition(characters.selectedRange() == selected, "kept \(character)")
        board.declareTypes(characters.writablePasteboardTypes, owner: nil)
        precondition(
          characters.writeSelection(to: board, types: characters.writablePasteboardTypes))
        precondition(board.string(forType: .string) == character)
      }
    }
    let area = host.views[find("area")!]!
    let inner = reader("inner")
    let corner = area.convert(NSPoint(x: 70, y: 20), to: nil)
    let word = click(inner, 6).locationInWindow
    func middle(_ view: NSView) -> NSPoint {
      view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
    }
    let label = host.views[find("label")!]!
    let button = host.views[find("button")!]!
    func shown(_ n: CGFloat) -> String { n == n.rounded() ? "\(Int(n))" : "\(n)" }
    for (view, place, control, state) in [
      (inner.superview!, word, false, "2 2 true"), (inner.superview!, word, true, "0 1 false"),
      (label, middle(label), false, "2 2 true"), (label, middle(label), true, "0 1 false"),
      (button, middle(button), true, "0 1 false"), (area, corner, true, "0 1 false"),
      (area, corner, false, "2 2 true"),
    ] {
      let points = [view.convert(place, from: nil), host.pointerRoot.convert(place, from: nil)]
      for type in control ? [NSEvent.EventType.leftMouseDown, .leftMouseUp] : [.rightMouseDown] {
        let event = NSEvent.mouseEvent(
          with: type, location: place, modifierFlags: control ? .control : .shift,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
        window.sendEvent(event)
      }
      let expected = (points.flatMap { [shown($0.x), shown($0.y)] } + [state])
        .joined(separator: " ")
      until(expected) { text("record") == expected }
    }
    precondition(text("record")!.hasPrefix("70 20 ") && text("target") != "pressed")
    // AppKit lays out a window through its constraint engine once any view in it has a constraint.
    let pin = NSView()
    pin.translatesAutoresizingMaskIntoConstraints = false
    let content = window.contentView!
    content.addSubview(pin)
    NSLayoutConstraint.activate([
      pin.leadingAnchor.constraint(equalTo: content.leadingAnchor),
      pin.topAnchor.constraint(equalTo: content.topAnchor),
      pin.widthAnchor.constraint(equalToConstant: 1),
      pin.heightAnchor.constraint(equalToConstant: 1),
    ])
    func checkSizes(_ stage: String) {
      window.layoutIfNeeded()
      for name in ["sentence", "plain", "system", "blocked", "missing", "nested", "local", "inner"]
      {
        let paragraph = reader(name)
        let laidOut = host.snapshot!.node(find(name)!)!
        let shown = paragraph.superview!.frame.size
        guard shown.width > 0, abs(shown.width - CGFloat(laidOut.width)) <= 1,
          abs(shown.height - CGFloat(laidOut.height)) <= 1, paragraph.frame.size == shown
        else { fatalError("\(stage): \(name) is \(shown), its reader \(paragraph.frame.size)") }
      }
    }
    checkSizes("with a constraint")
    let wide = host.snapshot!.node(find("plain")!)!.width
    let size = content.frame.size
    window.setContentSize(NSSize(width: size.width + 40, height: size.height))
    until("wider text") { host.snapshot!.node(find("plain")!)!.width > wide }
    checkSizes("after a resize")
    let plain = reader("plain")
    precondition(window.makeFirstResponder(nil) && window.firstResponder !== plain)
    let spot = click(plain, 2).locationInWindow
    func press(_ kind: NSEvent.EventType) -> NSEvent {
      NSEvent.mouseEvent(
        with: kind, location: spot, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: kind == .leftMouseDown ? 1 : 0)!
    }
    // The text view reads the release from the queue.
    NSApp.postEvent(press(.leftMouseUp), atStart: false)
    window.sendEvent(press(.leftMouseDown))
    precondition(window.firstResponder === plain, "the press missed the text")
    print("Kept 本 through Save, dismissal and Copy. Checked native, cancelled and enclosing menus.")
  }
}
