extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView, let window else { fatalError("no window") }
    func find(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func text(_ name: String) -> String? { host.snapshot?.text(find(name)) }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until("mount") { host.firstFrameTime != nil }
    window.becomeKey()
    var loaded: MenuModule?
    AppModuleHost.attached(to: host)?.forEachModule { loaded = $0 as? MenuModule }
    guard let presenter = loaded, let menus = host.menuHostStorage as? MacMenuHost,
      let select = host.views[find("select")] as? SceneSelectView
    else { fatalError("missing module or controls") }
    // The offsets count the visible text, whatever VoiceOver says for it.
    let headline = host.views[find("headline")]!
    guard let label = headline as? any ExactTextMark,
      let words = headline.accessibilityValue() as? String
    else { fatalError("the shaped label takes no mark") }
    func drawn() -> Data {
      let bitmap = headline.bitmapImageRepForCachingDisplay(in: headline.bounds)!
      headline.cacheDisplay(in: headline.bounds, to: bitmap)
      return bitmap.tiffRepresentation!
    }
    let plain = drawn()
    label.markText((words as NSString).range(of: "headline"))
    precondition(drawn() != plain, "the mark is missing")
    label.markText((words as NSString).range(of: "missing"))
    precondition(drawn() == plain, "the mark stayed")
    let button = select.popup
    let items = button.itemArray
    button.performClick(nil)
    let stale = presenter.finish!
    precondition(button.accessibilityPerformPress())
    stale(items[1])
    presenter.finish!(items[2])
    precondition(button.indexOfSelectedItem == 0)
    let space = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: [],
      timestamp: ProcessInfo.processInfo.systemUptime,
      windowNumber: window.windowNumber, context: nil, characters: " ",
      charactersIgnoringModifiers: " ",
      isARepeat: false, keyCode: 49)!
    button.keyDown(with: space)
    presenter.finish!(NSMenuItem(title: "Folder", action: nil, keyEquivalent: ""))
    precondition(button.indexOfSelectedItem == 0)
    button.performClick(nil)
    let choose = presenter.finish!
    choose(items[1])
    choose(items[0])
    until("distinct value") { text("choice") == "second" && text("count") == "1" }
    precondition(button.indexOfSelectedItem == 1 && presenter.presentations == 4)
    func offer() -> Bool {
      precondition(host.triggerContextMenu(for: find("message"), at: .zero))
      until("context menu") { menus.activeContextMenu != nil }
      return menus.offerContextMenu(menus.activeContextMenu!, in: host, at: .zero)
    }
    presenter.accept = false
    precondition(!offer())
    precondition(menus.activeContextMenu != nil && text("count") == "1")
    presenter.accept = true
    precondition(offer())
    until("single context action") { text("count") == "2" }
    precondition(presenter.presentations == 6 && menus.activeContextMenu == nil)
  }
}
