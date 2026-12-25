extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView? { id(name).flatMap { host.views[$0] } }
    func shows(_ name: String) -> Bool { view(name)?.isHiddenOrHasHiddenAncestor == false }
    func frame(_ name: String) -> NSRect {
      let view = view(name)!
      return host.convert(view.bounds, from: view)
    }
    func until(_ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        precondition(Date() < deadline)
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func picture(_ name: String) {
      _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: name + ".png"))
    }
    func check(_ actual: NSRect, _ expected: NSRect, _ what: String) {
      if actual != expected { fatalError("\(what) is at \(actual), expected \(expected)") }
    }

    until { host.firstFrameTime != nil && shows("home") }
    let home = frame("home")
    let below = frame("below")
    let rows = view("rows") as! NSScrollView
    rows.contentView.scroll(to: CGPoint(x: 0, y: 340))
    rows.reflectScrolledClipView(rows.contentView)
    picture("home")

    for (open, page, close) in [("go", "far", "leave"), ("open", "cover", "close")] {
      precondition(host.performAccessiblePress(id(open)!))
      until { shows(page) }
      picture(page)
      precondition(!shows("home"))
      let top = frame(page)
      check(top, NSRect(x: home.minX, y: home.minY, width: home.width, height: top.height), page)
      check(frame("below"), below.offsetBy(dx: 0, dy: top.height - home.height), "below \(page)")
      check(frame("home"), home, "home under \(page)")

      precondition(host.performAccessiblePress(id(close)!))
      until { shows("home") }
      check(frame("home"), home, "home after \(page)")
      check(frame("below"), below, "below after \(page)")
      precondition(rows === view("rows") && rows.contentView.bounds.minY == 340)
    }
  }
}
