extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    NSApp.finishLaunching()
    startIfNeeded()
    guard let window, let windows = windowRegistryStorage as? MacWindowRegistry,
      macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func registered(_ id: UInt64) -> ExactWindow? {
      windows.findWindow(sessionId: id, targetId: nil)
    }
    func text(_ id: UInt64, _ name: String) -> String? {
      guard let view = registered(id)?.sessionView,
        let node = view.testIds.first(where: { $0.value == name })
      else { return nil }
      return view.snapshot?.text(node.key)
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline {
          let states = NSApp.windows.compactMap { ($0 as? ExactWindow)?.sessionView?.sessionId }.map
          { id in
            "\(id) \(text(id, "source") ?? "-") \(text(id, "deliveries") ?? "-")"
          }
          fatalError("waiting for \(label), windows \(states)")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String) {
      until(name) { sessionView?.testIds.values.contains(name) == true }
      let view = sessionView!
      precondition(view.performAccessiblePress(view.testIds.first { $0.value == name }!.key))
    }
    func send(_ url: String) {
      application(NSApp, open: [URL(string: url)!])
    }

    func front(_ id: UInt64) -> Bool {
      NSApp.orderedWindows.first(where: { $0 is ExactWindow && !$0.isMiniaturized })
        === registered(id)
    }
    let link = "orders-demo://orders/42"
    press("orders")
    until("two orders") {
      text(1, "source") == "orders-demo://orders/17" && text(2, "source") == link
    }
    press("edit")
    until("draft") { text(1, "deliveries") == "0 opens unsent" }
    let match = registered(2)!
    window.makeKeyAndOrderFront(nil)
    match.miniaturize(nil)
    until("minimized order") { match.isMiniaturized }
    send(link)
    until("one open in order 42") {
      front(2) && !match.isMiniaturized && text(2, "deliveries") == "1 opens empty"
    }
    precondition(windows.liveCount == 2 && text(1, "deliveries") == "0 opens unsent")

    press("duplicate")
    until("frontmost duplicate") { text(3, "source") == link && front(3) }
    send(link)
    until("open in front duplicate") { text(3, "deliveries") == "1 opens empty" }
    send("unhandled://ok")
    send("/missing/invalid%3A%2F%2Fbad")
    precondition(windows.liveCount == 3 && front(3))
    precondition(text(2, "deliveries") == "1 opens empty")
    precondition(
      text(1, "source") == "orders-demo://orders/17" && text(1, "deliveries") == "0 opens unsent")

    registered(3)!.close()
    send(link)
    until("retired duplicate excluded") { front(2) && text(2, "deliveries") == "2 opens empty" }
    send("current://away")
    until("current window") {
      text(2, "other") == "Other" && text(2, "deliveries") == "3 opens empty"
    }
    let miss = "orders-demo://orders/88"
    send(miss)
    send(miss)
    send(miss)
    until("one rooted window and two more deliveries") {
      windows.liveCount == 3 && front(4) && text(4, "source") == miss
        && text(4, "deliveries") == "2 opens empty"
    }
    send("utility://first")
    send("utility://second")
    until("single route with changed query") {
      windows.liveCount == 4 && front(5) && text(5, "source") == "utility://second"
    }
    send("fresh://one")
    send("fresh://one")
    until("two fresh windows") {
      windows.liveCount == 6 && text(6, "source") == "fresh://one"
        && text(7, "source") == "fresh://one"
    }
    precondition(text(1, "deliveries") == "0 opens unsent")

    let utility = registered(5)!
    let host = utility.sessionView!
    #if TEST_WORKER_ENGINE
      host.protocolOpens.full = true
    #endif
    send("utility://quiet")
    #if TEST_WORKER_ENGINE
      precondition(host.protocolOpens.pending.count == 1)
      host.protocolOpens.full = false
      host.take()
    #endif
    until("command without a new scene") { front(5) && utility.alphaValue == 0.75 }
    utility.miniaturize(nil)
    until("minimized utility") { utility.isMiniaturized }
    send("utility://refused")
    until("engine refusal") { host.protocolOpens.waiting == 0 }
    precondition(
      utility.isMiniaturized && text(5, "deliveries") == "1 opens empty",
      "refused open brought the utility forward or changed its draft")

    // Hold a delivery across sign-out in the primary window, which stays alive.
    let opens = sessionView!.protocolOpens
    opens.waiting = .max
    send("orders-demo://orders/17")
    precondition(opens.pending.count == 1)
    press("reset")
    until("sign-out") { text(1, "login") == "Signed out" }
    precondition(
      opens.waiting == 0 && opens.pending.isEmpty && !opens.accepted,
      "sign-out retained a protocol open")
  }
}
