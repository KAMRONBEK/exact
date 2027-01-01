import AppKit

enum CheckLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    let home = URL(fileURLWithPath: NSHomeDirectory())
    let first = home.appendingPathComponent("first")
    let second = FileManager.default.fileExists(atPath: first.path)
    guard second == macRestoringUpdate else { exit(1) }
    func write(_ name: String, _ text: String) {
      try! text.write(to: home.appendingPathComponent(name), atomically: true, encoding: .utf8)
    }
    if !second { write("first", "") }
    let deadline = Date(timeIntervalSinceNow: 60)
    let a = NSRect(x: 47, y: 60, width: 510, height: 400)
    let b = NSRect(x: 85, y: 70, width: 455, height: 370)
    var step = 0
    let timer = Timer(timeInterval: 0.05, repeats: true) { timer in
      MainActor.assumeIsolated {
        // The parent test removes its scratch directory on failure.
        if second && !FileManager.default.fileExists(atPath: first.path) { exit(1) }
        func id(_ key: String, in host: SessionView) -> UInt32? {
          host.testIds.first { $0.value == key }?.key
        }
        func text(_ key: String, in host: SessionView) -> String? {
          id(key, in: host).flatMap { host.snapshot?.text($0) }
        }
        func press(_ key: String, in host: SessionView) {
          precondition(host.performAccessiblePress(id(key, in: host)!))
        }
        let live = NSApp.windows.compactMap { ($0 as? ExactWindow)?.sessionView }
          .filter { !$0.retired }
        let other = live.first { !$0.isPrimaryWindow }
        guard Date() < deadline else {
          NSLog(
            "Timed out in step %d: %@", step,
            live.map { "\(text("value", in: $0) ?? "-") \(text("status", in: $0) ?? "-")" })
          exit(2)
        }
        guard let app = NSApp.delegate as? ExactMacAppDelegate, let main = app.sessionView,
          let value = text("value", in: main)
        else { return }
        if second {
          guard live.count == 2, let other, value == "After 2 0", main.window?.frame == a,
            text("value", in: other) == "After 2 1", other.window?.frame == b,
            [main, other].allSatisfy({ text("room", in: $0) == "General" })
          else { return }
          if step == 0 {
            step = 1
            press("check", in: other)
          }
          guard [main, other].allSatisfy({ text("status", in: $0) == "current" }) else { return }
          write("done", "two rooms")
          exit(0)
        }
        switch step {
        case 0:
          press("check", in: main)
          write("unstaged", "")
        case 1:
          guard id("restart", in: main) != nil else { return }
          press("another", in: main)
        case 2:
          guard let other, text("value", in: other) == "Before 0 0" else { return }
          main.window!.setFrame(a, display: false)
          other.window!.setFrame(b, display: false)
          press("change", in: other)
          press("add", in: main)
        default:
          guard let other, text("value", in: other) == "Before 0 1",
            [main, other].allSatisfy({ text("room", in: $0) == "General" })
          else { return }
          timer.invalidate()
          press("restart", in: other)
        }
        step += 1
      }
    }
    RunLoop.main.add(timer, forMode: .default)
    return { timer.invalidate() }
  }
}
