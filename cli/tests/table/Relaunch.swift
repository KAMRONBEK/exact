import AppKit

enum CheckLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    let home = URL(fileURLWithPath: NSHomeDirectory())
    let first = home.appendingPathComponent("first")
    let second = FileManager.default.fileExists(atPath: first.path)
    guard second == macRestoringUpdate else { exit(1) }
    let pid = String(getpid())
    if !second { try pid.write(to: first, atomically: true, encoding: .utf8) }
    let approved = home.appendingPathComponent("approved")
    let deadline = Date(timeIntervalSinceNow: 60)
    var tried = false
    var change = false
    var restart = false
    var reused = false
    let timer = Timer(timeInterval: 0.05, repeats: true) { timer in
      MainActor.assumeIsolated {
        // The parent test removes its scratch directory on failure.
        if second && !FileManager.default.fileExists(atPath: first.path) { exit(1) }
        guard Date() < deadline else {
          NSLog("Timed out waiting for release or windows in process %@", pid)
          exit(2)
        }
        guard let app = NSApp.delegate as? ExactMacAppDelegate else { return }
        let live = NSApp.windows.compactMap { ($0 as? ExactWindow)?.sessionView }
          .filter { !$0.retired }
        let settings = live.first { macSidebarWindowName($0) == "settings" }
        guard let view = app.sessionView ?? live.first(where: { $0 !== settings }) else { return }
        func id(_ key: String, in host: SessionView) -> UInt32? {
          host.testIds.first { $0.value == key }?.key
        }
        func press(_ key: String, in host: SessionView) {
          precondition(host.performAccessiblePress(id(key, in: host)!))
        }
        func text(_ key: String, in host: SessionView) -> String? {
          guard let id = id(key, in: host) else { return nil }
          return host.snapshot?.text(id)
        }
        guard let current = text("value", in: view) else { return }
        let multiple = id("another", in: view) != nil
        let a = NSRect(x: 47, y: 60, width: 510, height: 400)
        let b = NSRect(x: 85, y: 70, width: 455, height: 370)
        if second {
          // A successor can only report. It must never request another launch.
          guard current == "After 2 1", view.window?.frame == a else { return }
          if multiple {
            guard app.sessionView == nil, live.count == 2, let settings,
              settings.window?.frame == b, text("value", in: settings) == "After 2 0"
            else { return }
            if !reused {
              precondition(text("url", in: settings) == "/settings/account")
              reused = true
              press("settings", in: view)
              return
            }
            precondition(text("url", in: settings) == "/settings/account")
            guard text("status", in: view) == "current" else { return }
            let store = home.appendingPathComponent("Library/Application Support")
              .appendingPathComponent(Bundle.main.bundleIdentifier!)
              .appendingPathComponent("ExactDelivery/record.json")
            let record =
              try! JSONSerialization.jsonObject(with: Data(contentsOf: store)) as! [String: Any]
            guard record["s"] as? Bool == true else { return }
            let attempt = record["p"] as! [String: Any]
            precondition(attempt["stage"] as? String == "Closed")
            NSLog(
              "Healthy after two auxiliary windows, check current, Settings at /settings/account")
          }
          let parent = try! String(contentsOf: first, encoding: .utf8)
          precondition(parent != pid)
          let result = multiple ? "two windows" : "stayed"
          precondition((try? String(contentsOf: approved, encoding: .utf8)) == result)
          NSLog("Processes %@ and %@, %@, %@", parent, pid, result, current)
          try! result.write(
            to: home.appendingPathComponent("done"), atomically: true, encoding: .utf8)
          exit(0)
        }
        if !tried {
          tried = true
          press("try", in: view)
          DeliveryHost.attached(to: app)!.readStaged { staged in
            precondition(!staged)
            try! pid.write(
              to: home.appendingPathComponent("unstaged"), atomically: true, encoding: .utf8)
          }
          return
        }
        guard id("restart", in: view) != nil else { return }
        if !change {
          change = true
          if multiple {
            press("another", in: view)
            press("settings", in: view)
          } else {
            view.window!.setFrame(a, display: false)
            press("change", in: view)
          }
          return
        }
        if multiple, let primary = app.sessionView {
          guard live.count == 3, let settings,
            let other = live.first(where: { !$0.isPrimaryWindow && $0 !== settings }),
            text("url", in: settings) == "/settings", text("value", in: other) == "Before 0 0"
          else { return }
          settings.window!.setFrame(b, display: false)
          other.window!.setFrame(a, display: false)
          press("account", in: settings)
          press("change", in: other)
          primary.window!.close()
          return
        }
        guard current == "Before 0 1" else { return }
        if !multiple && !restart {
          restart = true
          precondition(id("stayed", in: view) == nil)
          press("restart", in: view)
          return
        }
        if multiple {
          guard let settings, text("url", in: settings) == "/settings/account" else { return }
        } else if id("stayed", in: view) == nil {
          return
        }
        timer.invalidate()
        try! (multiple ? "two windows" : "stayed").write(
          to: approved, atomically: true, encoding: .utf8)
        press("restart", in: view)
      }
    }
    RunLoop.main.add(timer, forMode: .default)
    return { timer.invalidate() }
  }
}
