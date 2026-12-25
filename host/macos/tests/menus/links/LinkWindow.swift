private final class MiddleClick: NSEvent {
  weak var receiver: NSWindow?
  var point = NSPoint.zero
  var down = true
  override var buttonNumber: Int { 2 }
  override var clickCount: Int { 1 }
  override var window: NSWindow? { receiver }
  override var windowNumber: Int { receiver?.windowNumber ?? 0 }
  override var locationInWindow: NSPoint { point }
  override var type: NSEvent.EventType { down ? .otherMouseDown : .otherMouseUp }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView,
      let registry = windowRegistryStorage as? MacWindowRegistry
    else { fatalError("missing link window") }
    host.externalLinks.open = { _ in fatalError("internal route reached the system opener") }
    func click(_ name: String) {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        let view = host.views[id]
      else { fatalError("missing link \(name)") }
      precondition(view.accessibilityURL() == nil)
      let center = view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
      func mouse(_ type: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: type, location: center, modifierFlags: [], timestamp: 0,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 1)!
      }
      let location = host.superview?.convert(center, from: nil) ?? center
      guard let hit = host.hitTest(location), hit === view else {
        fatalError("link was not the hit target at its center")
      }
      hit.mouseDown(with: mouse(.leftMouseDown))
      hit.mouseUp(with: mouse(.leftMouseUp))
    }
    window.becomeKey()
    func checkExternalLink() {
      window.layoutIfNeeded()
      let guide = host.views[host.testIds.first { $0.value == "guide" }!.key] as! MacLinkControl
      let center = guide.convert(NSPoint(x: guide.bounds.midX, y: guide.bounds.midY), to: nil)
      precondition(guide.acceptsPointerPress(at: center))
      var opened: [String] = []
      host.externalLinks.open = {
        opened.append($0.absoluteString)
        return true
      }
      let middle = MiddleClick()
      middle.receiver = window
      middle.point = center
      let press = guide.onPress
      guide.onPress = { _ in fatalError("an auxiliary click triggered a primary press") }
      window.sendEvent(middle)
      precondition(opened.isEmpty)
      middle.down = false
      window.sendEvent(middle)
      precondition(opened == ["https://example.org/guide"], "middle click did not open the guide")
      middle.down = true
      guide.otherMouseDown(with: middle)
      middle.point = NSPoint(x: -100, y: -100)
      middle.down = false
      guide.otherMouseUp(with: middle)
      precondition(opened.count == 1)

      let menu = guide.linkMenu()!
      precondition(menu.items.map(\.title) == ["Copy Link"])
      let board = NSPasteboard.withUniqueName()
      defer { board.releaseGlobally() }
      guide.copyLink(menu.items[0], to: board)
      precondition(board.string(forType: .string) == opened[0])
      let email = URL(string: "mailto:hello%2Bnotes@example.org?subject=Hello")!
      let address = MacLinkControl.copyAction(email)
      precondition(MacLinkControl.copyAction(URL(string: "https:missing-host")!) == nil)
      precondition(address?.title == "Copy Email Address")
      precondition(address?.text == "hello+notes@example.org")
      precondition(MacLinkControl.copyAction(URL(string: "mailto:?subject=Hello")!) == nil)

      func left(_ type: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: type, location: center, modifierFlags: [], timestamp: 0,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 1)!
      }
      guide.mouseDown(with: left(.leftMouseDown))
      precondition(guide.takeLinkDrag(at: NSPoint(x: center.x + 2, y: center.y)) == nil)
      let drag = guide.takeLinkDrag(at: NSPoint(x: center.x + 3, y: center.y))!
      let item = drag.item as! NSPasteboardItem
      precondition(
        item.string(forType: .URL) == opened[0] && item.string(forType: .string) == opened[0])
      guide.mouseUp(with: left(.leftMouseUp))
      precondition(opened.count == 1)
      precondition(guide.takeLinkDrag(at: NSPoint(x: center.x + 6, y: center.y)) == nil)
      let pan = NSPanGestureRecognizer()
      guide.addGestureRecognizer(pan)
      guide.mouseDown(with: left(.leftMouseDown))
      precondition(guide.takeLinkDrag(at: NSPoint(x: center.x + 6, y: center.y)) == nil)
      guide.removeGestureRecognizer(pan)
      var clicks = 0
      guide.onPress = { _ in clicks += 1 }
      guide.mouseUp(with: left(.leftMouseUp))
      guide.mouseDown(with: left(.leftMouseDown))
      precondition(guide.takeLinkDrag(at: NSPoint(x: center.x + 2, y: center.y)) == nil)
      guide.mouseUp(with: left(.leftMouseUp))
      precondition(clicks == 2)
      middle.point = center
      middle.down = true
      guide.otherMouseDown(with: middle)
      guide.isDisabled = true
      middle.down = false
      guide.otherMouseUp(with: middle)
      precondition(opened.count == 1 && guide.linkMenu() == nil)
      board.clearContents()
      guide.copyLink(menu.items[0], to: board)
      precondition(board.string(forType: .string) == nil)
      guide.isDisabled = false
      guide.onPress = press
      host.externalLinks.open = { _ in fatalError("unexpected external destination") }
    }
    // AppKit sends mouse events only to a window that is on the screen list.
    window.orderFrontRegardless()
    checkExternalLink()
    func checkLinkMenus() {
      func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
      func until(_ step: String, _ done: () -> Bool) {
        let end = Date().addingTimeInterval(20)
        while !done() {
          guard Date() < end else { fatalError("no \(step)") }
          RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        }
      }
      var menus: [[String]] = []
      let token = NotificationCenter.default.addObserver(
        forName: NSMenu.didBeginTrackingNotification, object: nil, queue: nil
      ) { note in
        MainActor.assumeIsolated {
          let menu = note.object as! NSMenu
          menus.append(menu.items.map(\.title))
          CFRunLoopPerformBlock(CFRunLoopGetMain(), RunLoop.Mode.eventTracking.rawValue as CFString)
          {
            menu.cancelTracking()
          }
        }
      }
      defer { NotificationCenter.default.removeObserver(token) }
      func click(_ name: String) {
        let link = host.views[id(name)!]!
        let input = link.window!
        for (type, flags) in [
          (NSEvent.EventType.rightMouseDown, NSEvent.ModifierFlags()), (.leftMouseDown, .control),
        ] {
          menus.removeAll()
          input.sendEvent(
            NSEvent.mouseEvent(
              with: type, location: link.convert(NSPoint(x: 10, y: 10), to: nil),
              modifierFlags: flags, timestamp: 0, windowNumber: input.windowNumber, context: nil,
              eventNumber: 1, clickCount: 1, pressure: 1)!)
          guard menus == [["Copy Link"]] else {
            fatalError("\(name) \(type == .leftMouseDown ? "Control" : "right") click: \(menus)")
          }
        }
      }
      click("guide")
      // A background run draws a dialog inside the page. Use a real sheet.
      let dialogs = MacDialogHost(background: false)
      dialogs.host = host
      host.dialogHostStorage = dialogs
      precondition(host.performAccessiblePress(id("about")!))
      until("sheet") {
        guard let link = id("website"), let input = host.views[link]?.window else { return false }
        return input.sheetParent === window && macInputWindow(host) === input
      }
      click("website")
      precondition(host.performAccessiblePress(id("close")!))
      until("end of the sheet") { macInputWindow(host) === window && window.attachedSheet == nil }
    }
    checkLinkMenus()
    window.orderOut(nil)
    let windows = NSApp.windowsMenu!
    let close = windows.items.first { $0.action == #selector(NSWindow.performClose(_:)) }!
    func checkStandardItems() {
      guard close.keyEquivalent.isEmpty,
        !windows.items.contains(where: { $0.action == #selector(NSWindow.performMiniaturize(_:)) })
      else { fatalError("window retained the disabled system shortcuts") }
    }
    checkStandardItems()
    let app = NSApp.mainMenu!.items.first!.submenu!
    let back = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0,
      windowNumber: window.windowNumber, context: nil, characters: "[",
      charactersIgnoringModifiers: "[", isARepeat: false, keyCode: 33)!
    guard !host.performKeyEquivalent(with: back) else {
      fatalError("removed Back took its shortcut")
    }
    func preferences(_ id: UInt64) -> ExactWindow {
      guard registry.liveCount == 2,
        let win = registry.findWindow(sessionId: id, targetId: nil),
        let panel = win.sessionView?.snapshot,
        panel.order.contains(where: { panel.text($0) == "Preferences panel" })
      else { fatalError("expected one preferences window for session \(id)") }
      return win
    }
    func dockPin() -> NSMenuItem {
      guard let dock = NSApp.delegate?.applicationDockMenu?(NSApp),
        dock.items.count == 1, dock.items[0].title == "Pin"
      else { fatalError("missing the main window's Dock command") }
      return dock.items[0]
    }
    func choose(_ item: NSMenuItem, pinned: Bool) {
      guard let target = item.target, let action = item.action else {
        fatalError("missing Dock target")
      }
      precondition(NSApp.sendAction(action, to: target, from: item))
      let expected = pinned ? "Pinned" : "Unpinned"
      precondition(host.snapshot!.order.contains { host.snapshot!.text($0) == expected })
    }
    func checkName(_ win: ExactWindow, _ name: String) {
      guard let panel = win.sessionView?.snapshot,
        panel.order.contains(where: { panel.text($0) == "Name \(name)." })
      else { fatalError("wrong window identity for \(name)") }
    }
    let minimum = NSSize(width: 820, height: 400)
    func checkMinimum(_ win: ExactWindow) {
      win.setFrame(NSRect(origin: win.frame.origin, size: win.minSize), display: false)
      let content = win.contentView!.bounds.size
      guard content == minimum else {
        fatalError("\(win.title) has \(content) at its minimum, expected \(minimum)")
      }
    }
    checkName(window, "main")
    precondition(host.bounds.size == NSSize(width: 900, height: 640))
    checkMinimum(window)
    let initialPin = dockPin()
    click("preferences")
    let second = preferences(2)
    checkName(second, "settings")
    checkMinimum(second)
    guard second.title == "General" else { fatalError("Settings title is \(second.title)") }
    click("privacy")
    guard preferences(2) === second, second.title == "Privacy"
    else { fatalError("Expected Privacy in Settings, saw \(second.title)") }
    second.setFrameOrigin(NSPoint(x: 80, y: 90))
    let savedFrame = second.frame
    precondition(!second.styleMask.contains(.miniaturizable))
    precondition(second.standardWindowButton(.zoomButton)?.isEnabled != true)
    precondition(second.tabbingMode == .disallowed)
    window.resignKey()
    precondition(close.keyEquivalent == "w")
    second.becomeKey()
    checkStandardItems()
    precondition(NSApp.delegate?.applicationDockMenu?(NSApp) == nil)
    choose(initialPin, pinned: false)
    second.resignKey()
    precondition(close.keyEquivalent == "w" && close.keyEquivalentModifierMask == .command)
    window.becomeKey()
    checkStandardItems()
    choose(initialPin, pinned: false)
    choose(dockPin(), pinned: true)
    let key = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0,
      windowNumber: window.windowNumber, context: nil, characters: ",",
      charactersIgnoringModifiers: ",", isARepeat: false, keyCode: 43)!
    precondition(host.performKeyEquivalent(with: key))
    precondition(preferences(2) === second && second.title == "Privacy")
    window.resignKey()
    second.becomeKey()
    precondition(!app.items.contains { $0.keyEquivalent == "," })
    precondition(!host.performKeyEquivalent(with: key))
    second.resignKey()
    window.becomeKey()
    second.close()
    precondition(registry.liveCount == 1)
    precondition(host.performKeyEquivalent(with: key))
    let fromKey = preferences(3)
    precondition(fromKey.title == "Privacy" && fromKey.frame == savedFrame)
    checkMinimum(fromKey)
    // A programmatic frame change can leave a saved window shorter than its minimum.
    fromKey.setFrame(NSRect(x: 80, y: 90, width: 860, height: 300), display: false)
    fromKey.close()
    guard let item = app.items.first(where: { $0.keyEquivalent == "," }) else {
      fatalError("no Settings command on the main window")
    }
    precondition(NSApp.sendAction(item.action!, to: item.target, from: item))
    let fromMenu = preferences(4)
    precondition(fromMenu.contentView?.bounds.size == NSSize(width: 860, height: minimum.height))
    click("preferences")
    precondition(preferences(4) === fromMenu)
    click("fresh")
    precondition(registry.liveCount == 3)
    checkName(registry.findWindow(sessionId: 5, targetId: nil)!, "")
    window.setFrame(NSRect(x: 80, y: 90, width: 600, height: 300), display: false)
    // No display shows this frame.
    UserDefaults.standard.set("{{90000, 90000}, {900, 640}}", forKey: "exact:window:compose")
    click("compose")
    guard registry.liveCount == 4, var compose = registry.findWindow(sessionId: 6, targetId: nil)
    else { fatalError("expected a distinct named window at the same URL") }
    checkName(compose, "compose")
    precondition(compose.contentView?.bounds.size == minimum)
    guard NSScreen.main!.visibleFrame.intersects(compose.frame)
    else { fatalError("Compose opened at \(compose.frame)") }
    precondition(compose.styleMask.contains(.miniaturizable))
    click("compose")
    precondition(registry.liveCount == 4)
    precondition(registry.findWindow(sessionId: 6, targetId: nil) === compose)
    checkMinimum(compose)
    // Each page changes its title bar after the window opens. The frames leave room for that on
    // the display.
    var id: UInt64 = 6
    let visible = NSScreen.main!.visibleFrame
    let size = NSSize(
      width: max(minimum.width, min(900, visible.width - 40)),
      height: min(640, visible.height - 100))
    let free = NSPoint(x: visible.minX + 20, y: visible.minY + 60)
    func reopen(_ name: String, _ first: ExactWindow) -> ExactWindow {
      var current = first
      let count = registry.liveCount
      for left in [
        NSRect(origin: free, size: first.minSize),
        NSRect(origin: free, size: size),
        NSRect(origin: NSPoint(x: free.x, y: visible.minY), size: size),
      ] {
        current.setFrame(left, display: false)
        for _ in 0..<2 {
          id += 1
          current.close()
          click(name)
          let next = registry.findWindow(sessionId: id, targetId: nil)
          guard registry.liveCount == count, let next, next.frame == left else {
            fatalError("\(name) left at \(left) reopened at \(next?.frame ?? .zero)")
          }
          current = next
        }
      }
      return current
    }
    compose = reopen("compose", compose)
    precondition(compose.toolbar != nil)
    // A window that hangs over the side of the screen comes back there.
    let low = NSRect(origin: NSPoint(x: visible.maxX - 600, y: visible.minY), size: size)
    compose.close()
    UserDefaults.standard.set(NSStringFromRect(low), forKey: "exact:window:compose")
    click("compose")
    id += 1
    compose = registry.findWindow(sessionId: id, targetId: nil)!
    guard compose.frame == low else { fatalError("Compose reopened at \(compose.frame)") }
    checkMinimum(compose)
    click("cover")
    id += 1
    let cover = reopen("cover", registry.findWindow(sessionId: id, targetId: nil)!)
    guard cover.styleMask.contains(.fullSizeContentView), cover.toolbar != nil
    else { fatalError("the page did not cover its toolbar") }
    // An open window keeps its frame while its page changes the title bar and the toolbar.
    let page = cover.sessionView!
    func next(toolbar: Bool) {
      let before = cover.frame
      guard page.performAccessiblePress(page.testIds.first { $0.value == "next" }!.key),
        !cover.styleMask.contains(.fullSizeContentView), (cover.toolbar != nil) == toolbar,
        cover.frame == before
      else { fatalError("toolbar \(toolbar) moved the window from \(before) to \(cover.frame)") }
    }
    next(toolbar: false)
    next(toolbar: true)
    cover.close()
    click("fresh")
    let unnamed = registry.findWindow(sessionId: id + 1, targetId: nil)!
    let placed = unnamed.frame
    unnamed.setFrameOrigin(NSPoint(x: 40, y: 50))
    unnamed.close()
    click("fresh")
    let another = registry.findWindow(sessionId: id + 2, targetId: nil)!
    precondition(another.frame == placed)
    another.close()
    func stored(_ name: String) -> NSRect? {
      UserDefaults.standard.string(forKey: "exact:window:\(name)").map(NSRectFromString)
    }
    // A changed login closes the window before its first page.
    let late = registry.openAuxiliaryWindow(
      planData: planData, url: "/preferences", title: "", size: minimum,
      targetId: "exact:window:late",
      reuse: false, epoch: exact_app_auth_epoch(appHandle) + 1)
    guard registry.liveCount == 4, late.sessionView?.snapshot == nil, stored("late") == nil
    else { fatalError("a window without a page stored \(stored("late") ?? .zero)") }
    window.resignKey()
    compose.becomeKey()
    let share = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [.command, .shift], timestamp: 0,
      windowNumber: compose.windowNumber, context: nil, characters: "S",
      charactersIgnoringModifiers: "S", isARepeat: false, keyCode: 1)!
    let bar = NSApp.mainMenu!
    guard let archive = bar.items.compactMap({ $0.submenu?.item(withTitle: "Archive") }).first,
      let target = archive.target as? MacMenuHost, let action = archive.action
    else { fatalError("missing Archive command") }
    archive.menu?.update()
    precondition(!archive.isEnabled && !target.validateMenuItem(archive))
    _ = target.perform(action, with: archive)
    guard bar.performKeyEquivalent(with: share), let panel = compose.sessionView?.snapshot,
      panel.order.contains(where: { panel.text($0) == "Shared 1" })
    else { fatalError("the menu bar missed the toolbar shortcut") }
    _ = bar.performKeyEquivalent(with: share)
    guard !compose.performKeyEquivalent(with: share),
      panel.order.contains(where: { panel.text($0) == "Shared 1" })
    else { fatalError("disabled toolbar shortcut fired") }
    guard let root = compose.sessionView else { fatalError("missing command host") }
    let editor = NSTextView(frame: NSRect(x: 0, y: 0, width: 200, height: 60))
    root.addSubview(editor)
    editor.string = "abcd"
    precondition(compose.makeFirstResponder(editor))
    func moved(_ count: Int) -> Bool {
      guard let scene = root.snapshot else { return false }
      return scene.order.contains { scene.text($0) == "Moved \(count)" }
    }
    precondition(moved(0), "covered item without a shortcut fired")
    func arrow(_ value: Int, _ code: UInt16, _ shift: Bool) -> NSEvent {
      let key = String(UnicodeScalar(value)!)
      var flags: NSEvent.ModifierFlags = [.command, .numericPad, .function]
      if shift { flags.insert(.shift) }
      return NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
        windowNumber: compose.windowNumber, context: nil, characters: key,
        charactersIgnoringModifiers: key, isARepeat: false, keyCode: code)!
    }
    let arrows = [
      (NSLeftArrowFunctionKey, UInt16(123)), (NSRightArrowFunctionKey, 124),
      (NSUpArrowFunctionKey, 126), (NSDownArrowFunctionKey, 125),
    ]
    for (value, code) in arrows {
      for shift in [false, true] {
        let event = arrow(value, code, shift)
        editor.setSelectedRange(NSRange(location: 2, length: 0))
        precondition(!bar.performKeyEquivalent(with: event), "menu took the editor's arrow")
        compose.sendEvent(event)
        precondition(moved(0), "window took the editor's arrow")
        let start = code == 123 || code == 126
        let range = NSRange(location: start ? 0 : (shift ? 2 : 4), length: shift ? 2 : 0)
        precondition(editor.selectedRange() == range, "wrong selection for \(event)")
      }
    }
    precondition(compose.makeFirstResponder(root))
    editor.removeFromSuperview()
    precondition(bar.performKeyEquivalent(with: arrow(NSLeftArrowFunctionKey, 123, false)))
    precondition(moved(1))
    compose.sendEvent(arrow(NSRightArrowFunctionKey, 124, true))
    precondition(moved(2))
    compose.resignKey()
    window.becomeKey()
    compose.styleMask = [.borderless, .resizable]
    checkMinimum(compose)
    let settingsBefore = app.items.first { $0.keyEquivalent == "," }!
    let center = NotificationCenter.default
    center.post(name: NSApplication.willResignActiveNotification, object: NSApp)
    window.resignKey()
    window.becomeKey()
    center.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
    guard app.items.first(where: { $0.keyEquivalent == "," }) === settingsBefore
    else { fatalError("single-window reactivation rebuilt link window menus") }

    // Offscreen orderOut has no key callback. Supply it after the actual close request.
    window.performClose(nil)
    precondition(keptWindow.active && !host.retired)
    window.resignKey()
    precondition(applicationShouldHandleReopen(NSApp, hasVisibleWindows: false) == false)
    window.becomeKey()
    precondition(app.items.first(where: { $0.keyEquivalent == "," }) === settingsBefore)

    // A different window can take over a retained menu bar.
    center.post(name: NSApplication.willResignActiveNotification, object: NSApp)
    window.resignKey()
    compose.becomeKey()
    center.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
    precondition(!app.items.contains { $0.keyEquivalent == "," })
    checkStandardItems()
    compose.resignKey()
    window.becomeKey()
    guard app.items.contains(where: { $0.keyEquivalent == "," }) else {
      fatalError("returning from second window did not reinstall Settings")
    }
    let beforeClose = dockPin()
    center.post(name: NSApplication.willResignActiveNotification, object: NSApp)
    window.resignKey()
    checkStandardItems()
    precondition(app.items.contains { $0.keyEquivalent == "," })
    window.close()
    precondition(close.keyEquivalent == "w" && close.keyEquivalentModifierMask == .command)
    precondition(
      windows.items.contains(where: { $0.action == #selector(NSWindow.performMiniaturize(_:)) }))
    precondition(!app.items.contains { $0.keyEquivalent == "," })
    precondition(host.retired)
    precondition(NSApp.delegate?.applicationDockMenu?(NSApp) == nil)
    choose(beforeClose, pinned: true)
    // Quitting closes no window, so it records the frames itself.
    let quit = NSRect(x: 160, y: 180, width: 920, height: 660)
    let settings = quit.offsetBy(dx: 40, dy: 30)
    compose.setFrame(quit, display: false)
    fromMenu.setFrame(settings, display: false)
    closeAuxiliarySessions(self)
    guard compose.frame == quit, stored("compose") == quit, stored("settings") == settings
    else {
      fatalError("quit stored \(stored("compose") ?? .zero), \(stored("settings") ?? .zero)")
    }
  }
}
