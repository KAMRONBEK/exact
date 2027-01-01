import AppKit
import UserNotifications

enum DoubleLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    let center = UNUserNotificationCenter.self
    func replace(_ name: String, _ method: Selector) {
      let implementation = class_getInstanceMethod(ReminderDouble.self, method)!
      method_setImplementation(
        class_getInstanceMethod(center, Selector((name)))!, method_getImplementation(implementation)
      )
    }
    replace("addNotificationRequest:withCompletionHandler:", #selector(ReminderDouble.add))
    replace("removePendingNotificationRequestsWithIdentifiers:", #selector(ReminderDouble.remove))
    replace("removeDeliveredNotificationsWithIdentifiers:", #selector(ReminderDouble.remove))
    // The headless launch skips the AppKit notification.
    let app = NSApp.delegate as! ExactMacAppDelegate
    app.applicationWillFinishLaunching(
      Notification(name: NSApplication.willFinishLaunchingNotification))
    if FileManager.default.fileExists(atPath: ReminderDouble.file.path) {
      let data = try Data(contentsOf: ReminderDouble.file)
      let request = try NSKeyedUnarchiver.unarchivedObject(
        ofClass: UNNotificationRequest.self, from: data)!
      precondition(app.started && app.sessionView == nil)
      ReminderDouble.deliver(request)
    }
    return {}
  }
}

// The system creates the response and notification. Supply their read-only Objective-C getters.
private final class ReminderDouble: NSObject {
  static var file: URL { URL(fileURLWithPath: ProcessInfo.processInfo.environment["REMINDER"]!) }

  @objc let request: UNNotificationRequest
  @objc var notification: NSObject { self }
  @objc var actionIdentifier: String { UNNotificationDefaultActionIdentifier }

  init(_ request: UNNotificationRequest) { self.request = request }

  static func deliver(_ request: UNNotificationRequest) {
    Task { @MainActor in
      let app = NSApp.delegate as! ExactMacAppDelegate
      let view = app.sessionView!
      view.window!.performClose(nil)
      precondition(app.keptWindow.active && app.sessionView === view)
      precondition(!app.applicationShouldTerminateAfterLastWindowClosed(NSApp))
      let center = UNUserNotificationCenter.current()
      let response = unsafeBitCast(ReminderDouble(request), to: UNNotificationResponse.self)
      center.delegate!.userNotificationCenter!(center, didReceive: response) {
        MainActor.assumeIsolated {
          let opened = view.testIds.values.contains("opened-general")
          precondition(app.keptWindow.active == !opened)
          precondition(app.keptWindow.restores == (opened ? 1 : 0))
        }
      }
    }
  }

  @objc func add(_ request: UNNotificationRequest, completion: (Error?) -> Void) {
    precondition(request.identifier == "exact.app.general")
    precondition(request.content.title == "General")
    precondition(request.trigger is UNCalendarNotificationTrigger)
    let data = try! NSKeyedArchiver.archivedData(
      withRootObject: request, requiringSecureCoding: true)
    try! data.write(to: ReminderDouble.file)
    completion(nil)
    ReminderDouble.deliver(request)
  }

  @objc func remove(_ identifiers: [String]) {}
}
