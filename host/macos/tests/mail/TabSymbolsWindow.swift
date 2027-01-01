extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func strip() -> NSSegmentedControl? {
      window.toolbar?.items.compactMap { $0.view as? NSSegmentedControl }.first
    }
    until("header tabs") { strip()?.segmentCount == 6 }
    let tabs = strip()!
    let star = NSImage(systemSymbolName: "star", accessibilityDescription: nil)!
    let more = NSImage(systemSymbolName: "ellipsis", accessibilityDescription: nil)!
    func size(_ points: CGFloat) -> NSSize {
      star.withSymbolConfiguration(.init(pointSize: points, weight: .regular))!.size
    }
    let small = size(16)
    let large = size(24)
    func check(_ selected: Int, top: NSSize) {
      until("selection \(selected)") {
        guard let panel = host.testIds.first(where: { $0.value == "panel" }) else { return false }
        return tabs.selectedSegment == selected
          && host.snapshot?.text(panel.key) == (selected == 0 ? "saved" : "top")
      }
      let actual = (0..<6).map { tabs.image(forSegment: $0)?.size }
      let expected = [small, top, more.size, large, top, top]
      guard actual == expected else {
        fatalError("segment sizes \(actual), expected \(expected)")
      }
      let labels = (0..<6).map { tabs.label(forSegment: $0) ?? "" }
      guard labels == ["", "Top", "", "Rated", "Chart", ""] else { fatalError("labels \(labels)") }
      let children = tabs.cell?.accessibilityChildren() as? [NSAccessibilityProtocol] ?? []
      for (i, name) in [(0, "Saved"), (2, "More"), (5, "New")] {
        guard children.indices.contains(i), tabs.toolTip(forSegment: i) == name,
          children[i].accessibilityLabel() == name
        else { fatalError("missing name for \(i)") }
      }
    }
    check(0, top: large)
    tabs.selectedSegment = 1
    precondition(tabs.sendAction(tabs.action, to: tabs.target))
    check(1, top: large)
    let resize = host.testIds.first { $0.value == "resize" }!.key
    precondition(host.performAccessiblePress(resize))
    until("smaller star") { tabs.image(forSegment: 1)?.size == small }
    check(1, top: small)
  }
}
