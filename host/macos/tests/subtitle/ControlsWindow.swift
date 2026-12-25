extension ExactMacAppDelegate {
  /// The page at the root of the app leaves its header out, and nothing but the header's buttons
  /// asks for a toolbar.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing app") }
    func until(_ label: String, _ met: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      while !met() {
        if Date() > limit { fatalError(label) }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
      }
    }
    func shown(_ text: String) -> Bool {
      guard let scene = host.snapshot else { return false }
      return scene.order.contains { scene.text($0) == text }
    }
    func item(_ name: String, in window: NSWindow?) -> NSToolbarItem? {
      window?.toolbar?.items.first { $0.label == name && $0.isEnabled }
    }
    func press(_ name: String, in window: NSWindow?) {
      until("no \(name) in the toolbar") { item(name, in: window) != nil }
      let button = item(name, in: window)!
      guard let action = button.action, NSApp.sendAction(action, to: button.target, from: button)
      else { fatalError("cannot press \(name)") }
    }
    press("Review", in: window)
    guard let skip = window.toolbar?.items.first(where: { $0.label == "Skip" }), !skip.isEnabled
    else { fatalError("no dimmed Skip in the toolbar") }
    until("the count stays") { shown("11 due") }
    guard window.toolbar?.items.contains(where: { $0.label == "Send" }) == false
    else { fatalError("the toolbar shows a button of the hidden page") }
    guard let note = host.testIds.first(where: { $0.value == "note" })?.key,
      host.performAccessiblePress(note)
    else { fatalError("cannot open the note") }
    until("no sheet") { host.routeSheets.front != nil }
    let sheet = host.routeSheets.front
    until("the sheet is called \(sheet?.title ?? "nothing")") { sheet?.title == "Note" }
    press("Done", in: sheet)
    until("the sheet stays") { host.routeSheets.front == nil }
  }
}
