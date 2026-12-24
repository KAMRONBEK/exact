extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let first = window, let host = sessionView,
      let windows = windowRegistryStorage as? MacWindowRegistry, macCoreOffMain == expectsWorker
    else { fatalError("missing window") }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label)") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    func find(_ name: String, in host: SessionView) -> UInt32? {
      host.testIds.first { $0.value == name }?.key
    }
    func item(_ name: String, in window: NSWindow, of host: SessionView) -> NSToolbarItem? {
      window.layoutIfNeeded()
      guard let node = find(name, in: host) else { return nil }
      return window.toolbar?.items.first { $0.tag == Int(node) }
    }
    func picked(_ host: SessionView, _ label: String) -> NSSharingServicePicker {
      until("picker \(label)") { host.sharing.picker != nil }
      let picker = host.sharing.picker!
      host.sharing.sharingServicePicker(picker, didChoose: nil)
      return picker
    }
    func check(_ name: String, in window: NSWindow, of host: SessionView) {
      until("\(name) in the toolbar") { item(name, in: window, of: host)?.isVisible == true }
      let button = item(name, in: window, of: host)!.view as! NSButton
      precondition(button.window === window && button.toolTip == button.accessibilityLabel())
      button.performClick(nil)
      let picker = picked(host, name)
      guard picker.source === button, picker.rect == button.bounds, !picker.rect.isEmpty else {
        fatalError("\(name) opened at \(picker.rect) of \(String(describing: picker.source))")
      }
    }
    func offered(_ entry: NSMenuItem) -> Bool {
      let menu = NSMenu()
      menu.addItem(entry.copy() as! NSMenuItem)
      menu.update()
      return menu.items[0].isEnabled
    }
    until("reader") { find("icon-reader", in: host) != nil }
    check("words-reader", in: first, of: host)
    check("icon-reader", in: first, of: host)

    precondition(host.performAccessiblePress(find("again-reader", in: host)!))
    until("second window") {
      windows.findWindow(sessionId: 2, targetId: nil)?.sessionView.map {
        find("icon-reader", in: $0) != nil
      } == true
    }
    let second = windows.findWindow(sessionId: 2, targetId: nil)!
    check("icon-reader", in: second, of: second.sessionView!)
    check("words-reader", in: first, of: host)

    precondition(host.performAccessiblePress(find("open-reader", in: host)!))
    until("sheet") { macInputWindow(host) !== first && find("icon-notes", in: host) != nil }
    check("icon-notes", in: macInputWindow(host)!, of: host)

    let other = second.sessionView!
    second.contentMinSize = NSSize(width: 10, height: 10)
    second.setContentSize(NSSize(width: 150, height: 300))
    until("overflow") { item("icon-reader", in: second, of: other)?.isVisible == false }
    let entry = item("icon-reader", in: second, of: other)!.menuFormRepresentation!
    precondition(entry.title == "Send" && entry.isEnabled)
    precondition(NSApp.sendAction(entry.action!, to: entry.target, from: entry))
    let picker = picked(other, "overflow")
    let content = second.contentView!
    let edge = content.convert(picker.rect, to: nil)
    let page = second.contentLayoutRect
    guard picker.source === content,
      edge == NSRect(x: page.maxX - 1, y: page.maxY - 1, width: 1, height: 1)
    else { fatalError("overflow opened at \(edge) of \(page)") }
    precondition(offered(entry))
    precondition(other.performAccessiblePress(find("stop-reader", in: other)!))
    until("disabled entry") {
      item("icon-reader", in: second, of: other)
        .map { !offered($0.menuFormRepresentation!) } == true
    }
  }
}
