extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first(where: { $0.value == name })?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until("mount") { find("message") != nil }
    window.becomeKey()
    let menus = host.menuHostStorage as! MacMenuHost
    func request() { precondition(host.triggerContextMenu(for: find("message")!, at: .zero)) }
    func press(_ name: String) { precondition(host.performAccessiblePress(find(name)!)) }
    func submenu() -> NSMenu {
      until("menu rows") { menus.activeContextMenu != nil }
      let menu = menus.activeContextMenu!
      guard menu.items.map(\.title) == ["Move", "Flag"], let folders = menu.items[0].submenu,
        folders.items.map(\.title) == ["Archive"]
      else {
        fatalError("missing folder submenu")
      }
      return folders
    }
    request()
    // Resign before the worker can acknowledge the context action.
    window.resignKey()
    until("context action") { text("target") == "Message" }
    precondition(menus.activeContextMenu == nil)
    press("load")
    until("late rows") { find("move") != nil }
    precondition(menus.activeContextMenu == nil)
    window.becomeKey()
    press("clear")
    until("empty again") { find("move") == nil }
    request()
    until("pending request") { host.pendingContextMenu?.retry != nil }
    press("load")
    submenu().performActionForItem(at: 0)
    until("submenu action") { text("saved") == "1" }
    // A row that toggles the menu it is in has no submenu.
    request()
    _ = submenu()
    menus.activeContextMenu!.performActionForItem(at: 1)
    until("toggling row") { text("saved") == "2" }
    press("clear")
    until("reset menu") { find("move") == nil && text("saved") == "2" }
    request()
    press("load")
    let original = submenu()
    request()
    let replacement = submenu()
    original.performActionForItem(at: 0)
    press("lock")
    until("disabled invoker") {
      guard let id = find("move"), let row = host.snapshot?.node(id) else { return false }
      return row.flags & SceneFlag.disabled != 0
    }
    precondition(text("saved") == "2")
    replacement.performActionForItem(at: 0)
    press("clear")
    until("items removed") { find("move") == nil }
    precondition(text("saved") == "2")
  }
}
