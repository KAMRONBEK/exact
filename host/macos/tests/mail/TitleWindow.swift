extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline {
          fatalError(
            "waiting for \(label), title \(window.title), items \(window.toolbar?.items.map(\.label) ?? [])"
          )
        }
        window.layoutIfNeeded()
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String) { precondition(host.performAccessiblePress(find(name)!), name) }
    until("Library") { find("open") != nil }
    press("open")
    until("Book") { find("mode") != nil }
    func checkSheet(_ title: String) {
      func checkTitle() {
        guard window.title == title, window.accessibilityTitle() == title,
          window.titleVisibility == .visible
        else { fatalError("Expected visible \(title), got \(window.title)") }
      }
      checkTitle()
      press("notes")
      until("Notes") {
        host.routeSheets.front?.sheetParent === window && !host.routeSheets.transitioning
          && host.routeSheets.front?.title == "Notes"
      }
      checkTitle()
      press("close")
      until("dismiss") { host.routeSheets.front == nil && !host.routeSheets.transitioning }
      checkTitle()
    }
    checkSheet("App")
    press("local")
    until("local title") { window.title == "First edition" }
    checkSheet("First edition")
    if !macosHasHiddenTitle { return }

    func mark() -> Bool { window.toolbar?.items.contains { $0.view is NSImageView } == true }
    var visible: [String] = []
    for mode in ["mark", "broken", "tabs", "empty"] {
      press(mode)
      until(mode) { find("mode").flatMap { host.snapshot?.text($0) } == mode }
      if mode == "mark" { until("wordmark") { mark() } }
      if mode == "broken" {
        until("invalid image") { !mark() && !macWindowImages(host).loader.hasPendingLoads }
      }
      let tabs = window.toolbar?.items.contains { $0.view is NSSegmentedControl } == true
      precondition(tabs == (mode == "tabs") && mark() == (mode == "mark"))
      precondition(window.title == "App" && window.accessibilityTitle() == "App")
      if window.titleVisibility == .visible { visible.append(mode) }
    }
    if !visible.isEmpty { fatalError("Unexpected visible title for \(visible)") }
  }
}
