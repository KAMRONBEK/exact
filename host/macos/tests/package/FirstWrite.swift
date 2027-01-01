// Hold delivery of the writer's answers until the window has tried to show its controls.
@MainActor private final class HeldStore: MacOriginStartup {
  private var held = true

  override func resume() {
    if !held { super.resume() }
  }

  func releaseRead() {
    held = false
    resume()
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    let mode = CommandLine.arguments.last!
    let store = HeldStore()
    startIfNeeded(at: mode == "link" ? "/add" : "/", presentation: .restore) { _, view in
      view.originStartupStorage = store
    }
    let view = sessionView!
    func check(_ ok: Bool, _ reason: String) {
      if !ok {
        fputs("\(mode): \(reason), found \(view.testIds)\n", stderr)
        exit(1)
      }
    }
    func wait(_ reason: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !ready() {
        check(Date() < limit, "Waiting for \(reason)")
        _ = RunLoop.main.run(mode: .default, before: limit)
      }
    }
    func node(_ name: String) -> UInt32? { view.testIds.first { $0.value == name }?.key }

    if mode == "key" || mode == "press" {
      let win = view.window!
      view.isWindowKey = true
      let key = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0,
        windowNumber: win.windowNumber, context: nil, characters: "s",
        charactersIgnoringModifiers: "s", isARepeat: false, keyCode: 1)!
      win.sendEvent(key)
      if mode == "press" {
        view.isWindowKey = false
        view.isWindowKey = true
      }
    }
    store.begin(in: view)
    if mode == "busy" {
      wait("busy message") {
        view.subviews.compactMap { $0 as? NSTextField }.contains {
          $0.stringValue.contains("store is busy") && !$0.isHidden && !$0.frame.isEmpty
        }
      }
      check(view.snapshot == nil && view.session == nil, "Mounted a busy store")
      return
    }
    wait("store open") { view.session != nil }
    view.layoutSubtreeIfNeeded()
    check(view.snapshot == nil, "A button was shown before its write could be accepted")
    store.releaseRead()
    wait("first frame") { view.snapshot != nil }
    check(node("ready") != nil, "The first frame has no rows yet")
    if mode == "press" {
      wait("opening shortcuts") { !view.openingKeys.isOpening }
      check(node("pressed") == nil, "Replayed a shortcut after losing focus")
      check(view.performAccessiblePress(node("save")!), "Press refused")
    }
    if mode != "restart" {
      wait("write outcome") { node("saved") != nil || node("failed") != nil }
      check(node("failed") == nil, "Write refused")
    }
    let rows = view.testIds.filter { $0.value.hasPrefix("row-") }
    check(
      rows.count == 1 && view.snapshot!.text(rows.first!.key) == "First note", "Expected one note")
    view.teardownForTermination()
  }
}
