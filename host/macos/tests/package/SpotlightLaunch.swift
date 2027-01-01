import AppKit
import CoreSpotlight

enum DoubleLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    let app = NSApp.delegate as! ExactMacAppDelegate
    Task { @MainActor in
      let registry = app.windowRegistryStorage as! MacWindowRegistry
      let home = app.sessionView!
      let index = URL(fileURLWithPath: ProcessInfo.processInfo.environment["INDEX"]!)
      @MainActor func press(_ label: String) {
        let id = home.testIds.first { $0.value == label }!.key
        precondition(home.performAccessiblePress(id))
      }
      @MainActor func until(_ label: String, _ condition: () -> Bool) async {
        let deadline = Date().addingTimeInterval(5)
        while !condition() {
          precondition(Date() < deadline, "missing \(label)")
          try! await Task.sleep(for: .milliseconds(50))
        }
      }
      @MainActor func lookup(_ title: String) -> String {
        let results = try! FileManager.default.contentsOfDirectory(atPath: index.path)
        return results.first {
          try! String(contentsOf: index.appendingPathComponent($0), encoding: .utf8) == title
        }!
      }
      @MainActor func select(_ id: String, in session: UInt64) async {
        let activity = NSUserActivity(activityType: CSSearchableItemActionType)
        activity.userInfo = [CSSearchableItemActivityIdentifier: id]
        precondition(app.application(NSApp, continue: activity) { _ in fatalError() })
        await until("opened-\(id)") {
          let view = registry.findWindow(sessionId: session, targetId: nil)?.sessionView
          return view?.testIds.values.contains("opened-\(id)") == true
        }
        let view = registry.findWindow(sessionId: session, targetId: nil)!.sessionView!
        precondition(view.sessionError().isEmpty)
      }
      // A route can arrive between creating the list window and opening its store.
      await select("general", in: 2)
      await until("add") { home.testIds.values.contains("add") }
      press("add")
      for id in ["general", "random"] {
        await until(id) { home.testIds.values.contains("publish-\(id)") }
        press("publish-\(id)")
        await until(id) {
          FileManager.default.fileExists(atPath: index.appendingPathComponent(id).path)
        }
      }
      await select(lookup("General"), in: 2)
      await select(lookup("Random"), in: 3)
      await select(lookup("General"), in: 2)
      precondition(registry.liveCount == 3)
      press("remove-general")
      await until("removal") {
        !home.testIds.values.contains("publish-general")
          && (try? FileManager.default.contentsOfDirectory(atPath: index.path)) == ["random"]
      }
      registry.findWindow(sessionId: 3, targetId: nil)!.close()
      home.window!.close()
      precondition(app.sessionView == nil && registry.liveCount == 1)
      await select(lookup("Random"), in: 4)
      precondition(registry.liveCount == 2)
      print("reused")
      exit(0)
    }
    return {}
  }
}
