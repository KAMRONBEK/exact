@MainActor private final class PageTracking {
  var menus: [NSMenu] = []
  /// Runs while AppKit tracks the menu, which closes afterwards.
  var choose: (NSMenu) -> Void = { _ in }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    let window = self.window!
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else { fatalError("waiting for \(label)") }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func find(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func text(_ name: String) -> String? { host.snapshot?.text(find(name)) }
    until("mount") { host.firstFrameTime != nil }
    window.becomeKey()
    let dialogs = host.dialogHostStorage as! MacDialogHost
    let id = find("sort-button")
    let button = host.views[id] as! SceneControlView
    let tracking = PageTracking()
    var menus: [NSMenu] { tracking.menus }
    let token = NotificationCenter.default.addObserver(
      forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil
    ) { note in
      MainActor.assumeIsolated {
        let menu = note.object as! NSMenu
        tracking.menus.append(menu)
        CFRunLoopPerformBlock(CFRunLoopGetMain(), RunLoop.Mode.eventTracking.rawValue as CFString) {
          tracking.choose(menu)
          menu.cancelTracking()
        }
      }
    }
    defer { NotificationCenter.default.removeObserver(token) }
    if ProcessInfo.processInfo.arguments.contains("--exact-background") {
      precondition(host.performAccessiblePress(id) && menus.isEmpty && dialogs.surfaceCount == 1)
      return
    }
    /// Opens the menu of a button and returns it. No release follows the press.
    func click(_ name: String, choose: @escaping (NSMenu) -> Void = { _ in }) -> NSMenu {
      let view = host.views[find(name)]!
      let count = menus.count
      tracking.choose = choose
      defer { tracking.choose = { _ in } }
      window.sendEvent(
        NSEvent.mouseEvent(
          with: .leftMouseDown,
          location: view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil),
          modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil,
          eventNumber: 1, clickCount: 1, pressure: 1)!)
      guard menus.count == count + 1 else {
        fatalError("\(name) opened \(dialogs.nativePopovers.popovers.count) popovers and no menu")
      }
      return menus.last!
    }
    let cards = click("cards")
    precondition(cards.items.first?.state == .on && cards.items.first?.image != nil)
    let archive = cards.items[1]
    let detail = "Excludes this folder from updates."
    precondition(archive.image != nil && archive.accessibilityLabel() == "Archive Folder " + detail)
    if #available(macOS 14.4, *) {
      precondition(archive.title == "Archive Folder" && archive.subtitle == detail)
    } else {
      precondition(archive.title == "Archive Folder " + detail)
    }
    let rename = cards.items[2]
    precondition(rename.title == "Rename Folder" && rename.image != nil)
    precondition(rename.accessibilityLabel() == "Rename")
    let menu = click("sort-button") { $0.performActionForItem(at: 1) }
    precondition(menu.items.map(\.title) == ["Name", "Date", "Size"])
    precondition(menu.items.map(\.state) == [.on, .off, .off])
    until("the choice") { text("sorted") == "Date" }
    until("the toggle events") { text("heard") == "closed>open open>closed " }

    precondition(window.makeFirstResponder(button))
    func key(_ code: UInt16, _ text: String) {
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero,
        modifierFlags: code == 125 ? [.function, .numericPad] : [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
        keyCode: code)!
      window.sendEvent(event)
    }
    key(49, " ")
    precondition(window.firstResponder === button)
    key(125, "\u{F701}")
    precondition(window.firstResponder === button && menus.count == 4)
    for reopened in menus.dropFirst(2) {
      precondition(reopened.items.map(\.state) == [.off, .on, .off])
    }

    let options = click("options") { menu in
      let more = menu.items.last!.submenu!
      more.performActionForItem(at: 0)
    }
    if #available(macOS 14, *) { precondition(options.items.first?.title == "Actions") }
    precondition(options.items.first { $0.title == "Reset" }?.isEnabled == false)
    precondition(options.items.last?.submenu?.items.map(\.title) == ["Size"])
    until("the submenu's choice") { text("sorted") == "Size" }

    let styled = click("styled") { $0.items[0].submenu!.performActionForItem(at: 0) }
    precondition(styled.items.map(\.title) == ["Inside"])
    until("the nested submenu's choice") { text("sorted") == "Date" }
    precondition(click("boxed").items.map(\.title) == ["Name"])

    // A press brings an inactive window to the front.
    let other = NSWindow(
      contentRect: window.frame, styleMask: [.titled], backing: .buffered, defer: false)
    other.isReleasedWhenClosed = false
    other.orderFront(nil)
    window.resignKey()
    func front() -> NSWindow? { NSApp.orderedWindows.first { $0 === window || $0 === other } }
    precondition(front() === other)
    _ = click("boxed")
    precondition(front() === window, "the window stayed behind")
    other.close()
    window.becomeKey()

    // Near the lower edge of the screen the menu stands above its button.
    func place(_ name: String) -> (button: NSRect, menu: NSRect) {
      let view = host.views[find(name)]!
      let rect = window.convertToScreen(view.convert(view.bounds, to: nil))
      var shown = NSRect.zero
      _ = click(name) { _ in
        shown = NSApp.windows.first { $0.level == .popUpMenu && $0.isVisible }?.frame ?? .zero
      }
      return (rect, shown)
    }
    let screen = window.screen!.visibleFrame
    let top = NSPoint(x: screen.minX + 40, y: screen.maxY - window.frame.height)
    window.setFrameOrigin(top)
    var at = place("sort-button")
    precondition(abs(at.menu.maxY - at.button.minY) < 8, "\(at)")
    window.setFrameOrigin(
      NSPoint(x: screen.minX + 40, y: window.frame.minY - at.button.minY + screen.minY + 20))
    at = place("sort-button")
    precondition(at.menu.minY >= at.button.maxY, "\(at)")

    window.setFrameOrigin(top)

    // A submenu that cannot open, content that is no row, and an open popover.
    let count = menus.count
    func press(_ name: String) { precondition(host.performAccessiblePress(find(name))) }
    precondition(window.makeFirstResponder(host.views[find("cards")]!))
    key(125, "\u{F701}")
    precondition(menus.count == count && dialogs.surfaceCount == 0)
    press("cards")
    precondition(menus.count == count && dialogs.nativePopovers.popovers.count == 1)
    dialogs.requestCloseTopmost()
    press("blocked")
    precondition(menus.count == count && dialogs.nativePopovers.popovers.count == 1)
    dialogs.requestCloseTopmost()
    precondition(window.makeFirstResponder(button))
    press("details")
    precondition(menus.count == count && dialogs.nativePopovers.popovers.count == 1)
    key(125, "\u{F701}")
    precondition(menus.count == count, "Down opened a menu behind a popover")
    dialogs.requestCloseTopmost()

    button.isHidden = true
    press("sort-button")
    precondition(menus.count == count, "a hidden button opened a menu")
    dialogs.requestCloseTopmost()
    button.isHidden = false

    // Down moves within a toolbar and reaches a key listener before opening a menu.
    precondition(window.makeFirstResponder(host.views[find("first")]!))
    key(125, "\u{F701}")
    guard window.firstResponder === host.views[find("next")], menus.count == count else {
      fatalError("Down did not move focus to the next button")
    }

    // The button can become disabled while its menu is open.
    _ = click("options") { menu in
      press("lock")
      menu.items.last!.submenu!.performActionForItem(at: 0)
    }
    until("the lock") { (host.views[find("options")] as! SceneControlView).isDisabled }
    press("next")
    until("the listener") { host.testIds.values.contains("listen") }
    precondition(text("sorted") == "Date", "a disabled button's menu changed the page")

    let before = menus.count
    precondition(window.makeFirstResponder(host.views[find("listen")]!))
    key(125, "\u{F701}")
    until("the listener's key") { text("key") == "ArrowDown" }
    precondition(menus.count == before)

    press("manual")
    precondition(menus.count == before + 1 && dialogs.surfaceCount == 0)
    press("sheet")
    until("a separate sheet") { host.views[find("in-sheet")]?.window?.sheetParent === window }
    press("in-sheet")
    precondition(menus.count == before + 1 && dialogs.nativePopovers.popovers.count == 1)
  }
}
