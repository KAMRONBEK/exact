#if TEST_WORKER_ENGINE
  func exportForTest(
    _ raw: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer,
    _ receive: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void
  ) {
    if CommandLine.arguments.contains("--empty") {
      MainActor.assumeIsolated {
        let app = NSApp as! ReviewApplication
        precondition(app.replies.isEmpty, "second export after quit reply")
      }
      receive(context, nil, 0)
    } else {
      exact_worker_export_window(raw, context, receive)
    }
  }
#endif

final class ReviewApplication: NSApplication {
  var pendingFile = false
  var deferReview = false
  var review: ((Bool) -> Void)?
  var services: NSApplication.TerminateReply = .terminateNow
  var replies: [Bool] = []
  var observe: () -> Void = {}
  override func reply(toApplicationShouldTerminate approved: Bool) {
    observe()
    replies.append(approved)
  }
}

@MainActor func waitsForFinder(_ app: ExactMacAppDelegate) -> Bool {
  app.reviewApp.pendingFile
}

extension ExactMacAppDelegate {
  @MainActor var reviewApp: ReviewApplication { NSApp as! ReviewApplication }

  @MainActor func reviewForTest(_ completion: @escaping @MainActor (Bool) -> Void)
    -> NSApplication.TerminateReply
  {
    guard reviewApp.deferReview else { return .terminateNow }
    reviewApp.review = completion
    return .terminateLater
  }
  @MainActor func exerciseWindow() {
    precondition(macCoreOffMain == expectsWorker)
    var registry: MacWindowRegistry { windowRegistryStorage as! MacWindowRegistry }
    func wait<T>(_ read: () -> T?) -> T {
      let deadline = Date().addingTimeInterval(10)
      while Date() < deadline {
        if let value = read() { return value }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
      fatalError("Window did not settle")
    }
    func press(_ view: SessionView, _ name: String) {
      let id = wait { view.testIds.first { $0.value == name }?.key }
      precondition(view.performAccessiblePress(id))
    }
    func check(_ win: ExactWindow, _ expected: String) {
      let view = win.sessionView!
      let _: Bool = wait {
        win.layoutIfNeeded()
        guard let id = view.testIds.first(where: { $0.value == "value" })?.key else { return nil }
        return view.snapshot?.text(id) == expected ? true : nil
      }
    }
    func fresh(_ id: UInt64) -> ExactWindow {
      press(sessionView!, "new")
      let win = wait { registry.findWindow(sessionId: id, targetId: nil) }
      check(win, "Selected  open")
      return win
    }
    func file(_ id: Int) -> URL { URL(fileURLWithPath: "window-\(id)") }
    if CommandLine.arguments.contains("--cancel") {
      startIfNeeded()
      press(sessionView!, "second")
      check(window!, "Selected B open")
      let record = MacWindowRecord.state(window!)
      reviewApp.services = .terminateCancel
      precondition(applicationShouldTerminate(reviewApp) == .terminateLater)
      let approved: Bool = wait { reviewApp.replies.first }
      precondition(!approved && record.saved == nil, "cancelled quit kept a record")
      return
    }
    if CommandLine.arguments.contains("--decode") {
      applicationWillFinishLaunching(
        Notification(name: NSApplication.willFinishLaunchingNotification))
      precondition(!started)
      let bad = CommandLine.arguments.contains("--bad")
      var opened: [Int: ExactWindow] = [:]
      let link = CommandLine.arguments.contains("--link")
      let refused = CommandLine.arguments.contains("--refused")
      let full = CommandLine.arguments.contains("--full")
      let missing = CommandLine.arguments.contains("--missing")
      let secondaryOnly = CommandLine.arguments.contains("--secondaries")
      let late = CommandLine.arguments.contains("--late")
      let finder = CommandLine.arguments.contains("--finder")
      let earlyLink = CommandLine.arguments.contains("--early-link")
      func openBook() { application(NSApp, open: [URL(string: "books-demo://one")!]) }
      if earlyLink { openBook() }
      let launch = Notification(name: NSApplication.didFinishLaunchingNotification)
      let ids = late ? [2, 1] : missing ? [2] : secondaryOnly ? [3, 2] : [3, 2, 1]
      for id in ids {
        if late && id == 1 {
          applicationDidFinishLaunching(launch)
          precondition(sessionView == nil && registry.liveCount == 1)
        }
        var coder = try! NSKeyedUnarchiver(forReadingFrom: Data(contentsOf: file(id)))
        let name = coder.decodeObject(of: NSString.self, forKey: "id")! as String
        let type = coder.decodeObject(of: NSString.self, forKey: "class")! as String
        let restore = NSClassFromString(type) as! NSWindowRestoration.Type
        if (bad || refused) && id == 2 {
          let truncated = NSKeyedArchiver(requiringSecureCoding: true)
          var invalid = Data("EXWS1 0 ".utf8)
          if refused {
            invalid = coder.decodeObject(of: NSData.self, forKey: "exact.window")! as Data
            invalid[invalid.range(of: Data("selection=".utf8))!.lowerBound] = 0x58
          }
          truncated.encode(invalid, forKey: "exact.window")
          coder = try! NSKeyedUnarchiver(forReadingFrom: truncated.encodedData)
        }
        var completed = false
        restore.restoreWindow(withIdentifier: .init(name), state: coder) { win, error in
          completed = true
          precondition(error == nil)
          opened[id] = win as? ExactWindow
        }
        precondition(completed, "AppKit is still waiting for a window")
      }
      if earlyLink {
        precondition(opened[1] == nil, "AppKit would apply the saved frame to the link")
      }
      if link {
        let saved = NSSize(width: 493, height: 387)
        opened[1]!.setContentSize(saved)
        let oldFrame = opened[1]!.frame
        startIfNeeded(at: "/library")
        precondition(window!.frame != oldFrame, "link kept the restored frame")
      }
      reviewApp.pendingFile = finder
      if !late { applicationDidFinishLaunching(launch) }
      if finder {
        precondition(!started, "restoration overtook Finder")
        startIfNeeded(at: "/library") { win, _ in precondition(win === opened[1]) }
        reviewApp.pendingFile = false
        finishWindowLaunch()
      }
      if late {
        precondition(
          sessionView != nil && sessionView === opened[1]?.sessionView, "blank main window")
        precondition(registry.liveCount == 2, "late main displaced a secondary")
        precondition(registry.findWindow(sessionId: 1, targetId: nil) === opened[1])
      }
      if earlyLink { opened[1] = window }
      #if TEST_WORKER_ENGINE
        if CommandLine.arguments.contains("--null") {
          precondition(!exact_worker_restore_window(sessionView!.session!, nil, 0), "accepted null")
          return
        }
      #endif
      if missing {
        precondition(!macosHasMultiWindow)
        precondition(opened.isEmpty && sessionView != nil, "missing first window")
        check(window!, "Selected  open")
        return
      }
      for id in ids {
        let win = wait { opened[id] }
        if id != 1 {
          precondition(win.sessionView?.startURL == "/library", "wrong auxiliary start URL")
        }
        let defaults =
          ((link || finder || earlyLink) && id == 1) || ((bad || refused) && id == 2) || full
        check(win, defaults ? "Selected  open" : id == 3 ? "Selected B open" : "Selected A closed")
      }
      if late {
        for scheme: UInt8 in [1, 2] {
          registry.applyAppSchemeToAllWindows(scheme)
          for win in opened.values {
            precondition(win.appearance?.name == macSchemeAppearance(UInt32(scheme))?.name)
          }
        }
        opened[2]!.close()
        precondition(registry.liveCount == 1)
        precondition(registry.findWindow(sessionId: 1, targetId: nil) === opened[1])
        return
      }
      if secondaryOnly {
        precondition(sessionView == nil && registry.liveCount == 2)
        return
      }
      if full || refused || bad || link || earlyLink || finder { return }
      let large = CommandLine.arguments.contains("--large")
      if large || CommandLine.arguments.contains("--empty") {
        let win = opened[2]!
        if large {
          press(win.sessionView!, "large")
        } else {
          precondition(applicationShouldTerminate(reviewApp) == .terminateLater)
          let _: Bool = wait { reviewApp.replies.first }
        }
        let coder = NSKeyedArchiver(requiringSecureCoding: true)
        let queue = OperationQueue()
        win.encodeRestorableState(with: coder, backgroundQueue: queue)
        queue.waitUntilAllOperationsAreFinished()
        let decoded = try! NSKeyedUnarchiver(forReadingFrom: coder.encodedData)
        let record = decoded.decodeObject(of: NSData.self, forKey: "exact.window") as Data?
        // A state over the limit is left out, and the page is still saved.
        precondition(
          large ? record!.range(of: Data("selection=".utf8)) == nil : record == nil)
        return
      }
      let last = fresh(4)
      precondition(registry.liveCount == 4)
      press(sessionView!, "another")
      let action = wait { registry.findWindow(sessionId: 5, targetId: nil) }
      check(action, "Selected  open")
      precondition(action.isRestorable)
      openBook()
      let book = wait { registry.findWindow(sessionId: 6, targetId: nil) }
      check(book, "Selected  open")
      precondition(book.isRestorable && book.sessionView!.startURL.hasPrefix("/book?"))
      let record = MacWindowRecord.state(last)
      let app = reviewApp
      app.deferReview = true
      precondition(applicationShouldTerminate(app) == .terminateLater)
      app.review!(false)
      precondition(app.replies == [false] && record.saved == nil)
      app.replies.removeAll()
      app.deferReview = false
      if expectsWorker {
        func captured(_ choice: String) -> Bool {
          record.saved?.range(of: Data("selection=\"\(choice)\"".utf8)) != nil
        }
        press(last.sessionView!, "first")
        check(last, "Selected A closed")
        app.deferReview = true
        app.observe = {
          precondition(captured("B") && record.saved!.range(of: Data("collapsed=true".utf8)) != nil)
        }
        precondition(applicationShouldTerminate(app) == .terminateLater)
        precondition(record.saved == nil && app.replies.isEmpty)
        press(last.sessionView!, "second")
        app.review!(true)
        let _: Bool = wait { app.replies.first }
        precondition(app.replies == [true])
        app.observe = {}
      } else {
        precondition(applicationShouldTerminate(app) == .terminateNow)
        app.deferReview = true
        precondition(applicationShouldTerminate(app) == .terminateLater)
        app.review!(true)
        precondition(app.replies == [true])
      }
    } else {
      startIfNeeded()
      for (id, win) in [(1, window!), (2, fresh(2)), (3, fresh(3))] {
        press(win.sessionView!, id == 3 ? "second" : "first")
        check(win, id == 3 ? "Selected B open" : "Selected A closed")
        precondition(win.isRestorable && win.restorationClass != nil, "window cannot return")
        let coder = NSKeyedArchiver(requiringSecureCoding: true)
        coder.encode(NSStringFromClass(win.restorationClass!), forKey: "class")
        coder.encode(win.identifier!.rawValue, forKey: "id")
        let queue = OperationQueue()
        win.encodeRestorableState(with: coder, backgroundQueue: queue)
        queue.waitUntilAllOperationsAreFinished()
        try! coder.encodedData.write(to: file(id))
      }
    }
  }
}
