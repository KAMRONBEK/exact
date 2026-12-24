extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let window = window!
    let host = sessionView!
    defer { window.orderOut(nil) }
    let background = ProcessInfo.processInfo.arguments.contains("--exact-background")
    func until(_ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        precondition(Date() < deadline)
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    until { host.firstFrameTime != nil && (background || window.isVisible) }
    let dialogs = host.dialogHostStorage as! MacDialogHost
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    let word = id("word")
    let button = host.views[word]!
    let screen = window.screen!.visibleFrame
    window.center()
    var frames = ""
    func frame(_ view: NSView) -> NSRect {
      view.window!.convertToScreen(view.convert(view.bounds, to: nil))
    }
    func open(_ side: String, _ name: String = "panel", from button: String = "word") {
      let panel = id(name)
      let anchor = host.views[id(button)]!
      let content = host.views[panel]!
      if name == "panel" || name == "pressed" {
        precondition(host.performAccessiblePress(id(button)))
      } else {
        dialogs.showDialog(panel, invoker: word, explicit: true)
      }
      if !background { until { content.window !== window && content.window?.isVisible == true } }
      let p = frame(content)
      let a = frame(anchor)
      let actual =
        p.minX >= a.maxX
        ? "right"
        : p.maxX <= a.minX
          ? "left"
          : p.minY >= a.maxY ? "top" : p.maxY <= a.minY ? "bottom" : "overlap"
      frames += "\(side) -> \(actual) panel \(p) anchor \(a)\n"
      guard actual == side, p.width == 220 else { fatalError(frames) }
      dialogs.dismissDialog(panel, notifyClose: true)
    }
    func vertical(_ side: String) {
      open(side, "vertical")
      let plain = NSView(frame: button.frame)
      button.superview!.addSubview(plain)
      host.views[word] = plain
      open(side, "vertical")
      host.views[word] = button
      plain.removeFromSuperview()
    }
    func flip(_ next: String) {
      precondition(host.performAccessiblePress(id("flip")))
      until { host.snapshot?.text(id("side")) == next }
    }
    func unanchored(_ name: String) -> NSRect {
      let content = host.views[id(name)]!
      dialogs.showDialog(id(name), invoker: nil)
      if !background { until { content.window !== window && content.window?.isVisible == true } }
      defer { dialogs.dismissDialog(id(name), notifyClose: true) }
      return frame(content)
    }
    let plain = unanchored("default")
    let sided = unanchored("panel")
    frames += "unanchored \(plain) and \(sided)\n"
    open("bottom", "default")
    open("right", "pressed", from: "turn")
    open("right")
    vertical("top")
    flip("left")
    open("left")
    vertical("bottom")
    flip("right")
    if background {
      button.frame.origin.x += frame(host).maxX - 20 - frame(button).maxX
    } else {
      window.setFrameOrigin(
        NSPoint(x: window.frame.minX + screen.maxX - 20 - frame(button).maxX, y: window.frame.minY))
    }
    open("left")
    guard plain == sided else { fatalError(frames) }
    try! frames.write(toFile: "frames.txt", atomically: true, encoding: .utf8)
  }
}
