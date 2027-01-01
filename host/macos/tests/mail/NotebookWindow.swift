extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    var registry: MacWindowRegistry { windowRegistryStorage as! MacWindowRegistry }
    func wait<T>(_ name: String, _ read: () -> T?) -> T {
      let deadline = Date().addingTimeInterval(12)
      while Date() < deadline {
        if let value = read() { return value }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
      fatalError("Waiting for \(name)")
    }
    func node(_ win: ExactWindow, _ name: String) -> UInt32 {
      wait(name) {
        win.layoutIfNeeded()
        return win.sessionView?.testIds.first { $0.value == name }?.key
      }
    }
    func press(_ win: ExactWindow, _ name: String) {
      let id = node(win, name)
      precondition(win.sessionView!.performAccessiblePress(id), name)
    }
    func value(_ win: ExactWindow) -> String {
      let id = node(win, "value")
      return win.sessionView!.snapshot!.text(id)
    }
    func checkName(_ win: ExactWindow, _ expected: String) {
      let id = node(win, "page-name")
      let name = win.sessionView!.snapshot!.text(id)
      precondition(name == "Page=" + expected, name)
    }
    func checkRows(_ win: ExactWindow) {
      checkName(win, "")
      _ = node(win, "library-Books")
      for title in ["AA", "BB"] { _ = node(win, "open-" + title) }
    }
    func file(_ id: Int) -> URL { URL(fileURLWithPath: "notes-\(id)") }
    if CommandLine.arguments.contains("--decode") {
      applicationWillFinishLaunching(
        Notification(name: NSApplication.willFinishLaunchingNotification))
      var windows: [Int: ExactWindow] = [:]
      func restore(_ id: Int) {
        let coder = try! NSKeyedUnarchiver(forReadingFrom: Data(contentsOf: file(id)))
        let name = coder.decodeObject(of: NSString.self, forKey: "id")! as String
        MacWindowRecord.restoreWindow(withIdentifier: .init(name), state: coder) { win, error in
          precondition(error == nil)
          windows[id] = win as? ExactWindow
        }
      }
      func launch() {
        applicationDidFinishLaunching(
          Notification(name: NSApplication.didFinishLaunchingNotification))
      }
      if CommandLine.arguments.contains("--retry") {
        // The second record arrives after the missing plan is available again.
        let plan = Bundle.main.url(forResource: "origin", withExtension: "plan")!
        let held = plan.appendingPathExtension("held")
        try! FileManager.default.moveItem(at: plan, to: held)
        restore(3)
        windows[3]!.setContentSize(NSSize(width: 900, height: 32))
        launch()
        try! FileManager.default.moveItem(at: held, to: plan)
        let refused = windows[3]!.sessionView!
        precondition(refused.session == nil)
        let reason = refused.subviews.compactMap { $0 as? NSTextField }.first {
          $0.stringValue.contains("origin.plan")
        }
        guard let reason else { fatalError("Missing plan refusal has no label") }
        guard !reason.isHidden, reason.frame.intersects(refused.bounds) else {
          fatalError("Refusal at \(reason.frame) is outside \(refused.bounds)")
        }
        restore(2)
        checkRows(windows[2]!)
        return
      }
      restore(3)
      if CommandLine.arguments.contains("--early") {
        launch()
        windows[3]!.close()
        // Drain the close before delivering the writer's queued wake.
        while let (_, view) = retiringSessions.popFirst() { view.teardownForTermination() }
        restore(2)
        checkRows(windows[2]!)
        return
      }
      restore(2)
      launch()
      precondition(registry.liveCount == 2 && sessionView == nil)
      for id in [2, 3] {
        let win = windows[id]!
        checkRows(win)
        _ = node(win, "open-A")
        _ = node(win, "open-B")
        let expected = try! String(contentsOf: file(id + 10), encoding: .utf8)
        precondition(value(win) == expected, "selection or sidebar changed")
        let url = stringBytes { exact_session_url(win.sessionView!.session!, $0) }
        precondition(url == (id == 2 ? "/" : "/note"), url)
      }
      press(windows[2]!, "new")
      let fresh = wait("fresh window") { registry.findWindow(sessionId: 4, targetId: nil) }
      checkRows(fresh)
      precondition(value(fresh) == "Selected  open")
      press(fresh, "show")
      precondition(registry.liveCount == 3, "duplicated the restored note")
      // A late restoration callback can precede the last window's queued teardown.
      fresh.close()
      windows[2]!.close()
      windows[3]!.close()
      precondition(registry.liveCount == 0)
      precondition(!retiringSessions.isEmpty)
      restore(2)
      checkRows(windows[2]!)
      let library = windows[2]!
      let expected = try! String(contentsOf: file(12), encoding: .utf8)
      precondition(value(library) == expected)
      press(library, "show")
      precondition(registry.liveCount == 2, "reused a closed note")
      return
    }
    startIfNeeded()
    let main = window!
    checkName(main, "main")
    press(main, "new")
    // The view joins synchronously. The writer's answer still needs the main queue.
    let first = registry.findWindow(sessionId: 2, targetId: nil)!
    let joined = first.sessionView!
    precondition(joined.session != nil)
    guard joined.snapshot == nil else { fatalError("Presented before the first read") }
    press(first, "another")
    let second = wait("action") { registry.findWindow(sessionId: 3, targetId: nil) }
    main.close()
    let _: Bool = wait("primary teardown") { self.retiringSessions.isEmpty ? true : nil }
    precondition(registry.liveCount == 2)
    for (writer, reader, title) in [(first, second, "A"), (second, first, "B")] {
      press(writer, title.lowercased())
      press(writer, "add")
      _ = node(reader, "open-" + title)
    }
    press(first, "open-A")
    _ = node(second, "library-Notes")
    press(first, "collapse")
    _ = node(second, "library-Books")
    press(second, "open-B")
    press(first, "edit-a")
    press(second, "edit-b")
    press(first, "save")
    press(second, "save")
    var keys = Set<Substring>()
    for (id, win) in [(2, first), (3, second)] {
      checkRows(win)
      let selection = value(win)
      precondition(selection.hasSuffix(id == 2 ? " closed" : " open"))
      let parts = selection.split(separator: " ")
      precondition(parts.count == 3 && keys.insert(parts[1]).inserted)
      try! selection.write(to: file(id + 10), atomically: true, encoding: .utf8)
      let coder = NSKeyedArchiver(requiringSecureCoding: true)
      coder.encode(win.identifier!.rawValue, forKey: "id")
      let queue = OperationQueue()
      win.encodeRestorableState(with: coder, backgroundQueue: queue)
      queue.waitUntilAllOperationsAreFinished()
      try! coder.encodedData.write(to: file(id))
    }
    // Close each writer before the main queue can deliver its receipt.
    for (win, title) in [(first, "a"), (second, "b")] {
      press(win, "done")
      press(win, title)
      press(win, "add")
      win.close()
    }
    let _: Bool = wait("last teardown") { self.retiringSessions.isEmpty ? true : nil }
  }
}
