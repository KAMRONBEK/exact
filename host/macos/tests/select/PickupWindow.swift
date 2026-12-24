extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing Pickup window") }
    func until(_ ready: () -> Bool) {
      let limit = Date(timeIntervalSinceNow: 10)
      while !ready() {
        if Date() > limit { fatalError("Pickup did not settle") }
        _ = RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.05))
      }
    }
    until { host.snapshot != nil && macEditsSettled(host) }
    guard let scene = host.snapshot, let session = host.session,
      let hours = scene.order.first(where: { scene.name($0) == "Hours" }),
      let fruit = scene.order.first(where: { scene.name($0) == "Fruit" }),
      let select = host.views[fruit] as? SceneSelectView
    else { fatalError("missing fruit control") }
    precondition(macCoreOffMain == scene.order.contains { scene.text($0) == "Row 0" })
    window.layoutIfNeeded()
    let fruitButton = select.popup
    let menu = fruitButton.menu!
    func pick(_ key: String, _ code: UInt16) {
      let center = NotificationCenter.default
      let token = center.addObserver(
        forName: NSMenu.didBeginTrackingNotification, object: menu,
        queue: nil
      ) { _ in
        for (text, code) in [(key, code), ("\r", 36)] {
          let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: text, charactersIgnoringModifiers: text,
            isARepeat: false, keyCode: code)!
          NSApp.postEvent(event, atStart: false)
        }
      }
      let timeout = Timer(timeInterval: 10, repeats: false) { _ in
        fatalError("Fruit menu stayed open")
      }
      RunLoop.main.add(timeout, forMode: .eventTracking)
      fruitButton.performClick(nil)
      center.removeObserver(token)
      timeout.invalidate()
    }
    func checkFruit(_ title: String, _ picks: Int) {
      let expected = "value: \(title.lowercased()), picks: \(picks)"
      until { macEditsSettled(host) && host.selectPicks.isEmpty }
      precondition(scene.order.contains { scene.text($0) == expected }, expected)
      precondition(fruitButton.title == title)
      precondition(menu.items.filter { $0.state == .on }.map(\.title) == [title])
    }
    pick("o", 31)
    checkFruit("Apple", 1)
    host.routeSheets.applying = true
    // Keep the worker's label change in flight until after the native pick.
    var earlier: Revision?
    if macCoreOffMain {
      precondition(host.performAccessiblePress(hours))
      until {
        earlier = host.protocolOpens.take(session).map(Revision.init)
        return earlier != nil
      }
    }
    pick("p", 35)
    var history = [fruitButton.title]
    if let earlier {
      try! host.apply(earlier)
      precondition(
        fruitButton.accessibilityLabel() == "Fresh fruit" && scene.text(fruit) == "apple")
      history.append(fruitButton.title)
      let h = earlier.header
      var ack = ExactSceneAcknowledgement(
        session: h.session, revision: h.revision, generation: h.generation)
      precondition(acknowledgeAppRevision(host, session, &ack))
    }
    host.routeSheets.applying = false
    host.take()
    until {
      history.append(fruitButton.title)
      return macEditsSettled(host)
    }
    guard history.allSatisfy({ $0 == "Pear" }) else {
      fatalError("accepted title history: \(history)")
    }
    checkFruit("Pear", 2)
    precondition(fruitButton.itemTitles == ["Granny Smith", "Pear", "Other"])
    let revision = scene.header.revision
    precondition(select.selectValueFromScript("other"))
    checkFruit("Pear", 2)
    precondition(scene.header.revision == revision)

    if macCoreOffMain {
      host.routeSheets.applying = true
      precondition(select.selectValueFromScript("other") && host.selectPicks.contains(fruit))
      host.presentRefusal("failed selection")
      guard host.selectPicks.isEmpty else { fatalError("session error left a pending pick") }
      return
    }
    guard let pickup = scene.order.first(where: { scene.name($0) == "Pickup" }),
      let control = host.views[pickup] as? SceneSelectView,
      let lock = scene.order.first(where: { scene.name($0) == "Lock" }),
      let swap = scene.order.first(where: { scene.name($0) == "Swap keys" })
    else { fatalError("missing pickup controls") }
    let popup = control.popup
    func check(_ row: Int, _ value: String) {
      let expected = "Destination " + value
      guard popup.indexOfSelectedItem == row,
        scene.order.contains(where: { scene.text($0).utf8.elementsEqual(expected.utf8) })
      else {
        fatalError(
          "expected row \(row) with key \(Array(value.utf8)), got row \(popup.indexOfSelectedItem)")
      }
    }
    func choose(_ row: Int) {
      popup.selectItem(at: row)
      precondition(popup.sendAction(popup.action, to: popup.target))
    }
    let titles = ["Library", "Library", "Park closed", "No pickup", "Museum", "A", "B"]
    guard popup.itemTitles == titles else {
      fatalError("expected all pickup locations, got \(popup.itemTitles)")
    }
    check(1, "east")
    guard popup.accessibilityLabel() == "Pickup" else { fatalError("missing pickup label") }
    host.rebuildKeyViewLoopIfNeeded()
    if popup.acceptsFirstResponder && host.nextKeyView !== popup {
      fatalError("the pop-up must be in the key loop")
    }
    var enabledWrites = 0
    let observation = popup.observe(\.isEnabled) { _, _ in enabledWrites += 1 }
    control.configure(host, control.nodeId, scene, false, "Pickup", "pickup")
    guard enabledWrites == 0 else { fatalError("unchanged selection rewrote the enabled state") }
    precondition(host.performAccessiblePress(lock))
    observation.invalidate()
    guard enabledWrites == 1 && !popup.isEnabled else {
      fatalError("locking the pop-up produced \(enabledWrites) enabled state changes")
    }
    host.rebuildKeyViewLoopIfNeeded()
    guard host.nextKeyView !== popup, !control.selectValueFromScript("west") else {
      fatalError("disabled pop-up still accepts keyboard navigation or selection")
    }
    precondition(host.performAccessiblePress(lock))
    host.rebuildKeyViewLoopIfNeeded()
    if popup.acceptsFirstResponder && host.nextKeyView !== popup {
      fatalError("missing pop-up after unlocking")
    }
    popup.menu?.update()
    precondition(popup.item(at: 2)?.isEnabled == false)
    precondition(!control.selectValueFromScript("park"))
    precondition(!control.selectValueFromScript("Museum"))
    check(1, "east")
    let decomposed = "\u{304b}\u{3099}"
    precondition(control.selectValueFromScript(decomposed))
    check(6, decomposed)
    precondition(host.performAccessiblePress(swap))
    check(5, decomposed)
    choose(6)
    check(6, "\u{304c}")
    choose(3)
    check(3, "")
    choose(0)
    check(0, "west")
    choose(1)
    check(1, "east")
    precondition(host.performAccessiblePress(hours))
    guard popup.item(at: 2)?.title == "Park open", popup.item(at: 2)?.isEnabled == true else {
      fatalError("the menu did not follow the new hours")
    }
    guard control.selectValueFromScript("Museum") else { fatalError("museum still disabled") }
    check(4, "Museum")
    choose(2)
    check(2, "park")
    precondition(host.performAccessiblePress(hours))
    precondition(popup.item(at: 2)?.isEnabled == false)
    check(2, "park")
    let original = host.session
    for _ in 0..<2 {
      window.performClose(nil)
      guard !applicationShouldTerminateAfterLastWindowClosed(NSApp),
        NSApp.delegate?.applicationShouldHandleReopen?(NSApp, hasVisibleWindows: false) == false,
        NSApp.delegate?.applicationShouldHandleReopen?(NSApp, hasVisibleWindows: false) == true,
        sessionView === host, !host.retired, original != nil, host.session == original
      else { fatalError("close and Dock reopen lost the pickup session") }
      check(2, "park")
    }
    guard applicationShouldTerminate(NSApp) == .terminateNow else { fatalError("Quit refused") }
    print("Checked two close and reopen cycles with the selected pickup and Quit")
  }
}
