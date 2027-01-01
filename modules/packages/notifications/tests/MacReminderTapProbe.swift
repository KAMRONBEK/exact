// Runs the tap routing of a Mac app against stand-ins for the host and the notification types that a
// test process cannot create. The declarations of this module hide the imported ones.
import AppKit
import ExactModules
import UserNotifications

let macosHasMultiWindow = false
let macosUsesOrigin = true
@MainActor struct KeptWindow { var window: NSWindow? }
@MainActor final class ExactMacAppDelegate: NSObject, NSApplicationDelegate {
  var keptWindow = KeptWindow()
  var started = true
  var opened: [String] = []
  func startIfNeeded(at route: String) {
    started = true
    opened.append(route)
  }
}
@MainActor func openMacProtocol(_ app: ExactMacAppDelegate, _ route: String) {
  app.opened.append(route)
}
@MainActor func showMacWindow(_ window: NSWindow) { window.title = "shown" }

@main @MainActor struct Probe {
  static func deliver(_ path: String, action: String, to center: UNUserNotificationCenter) async {
    let content = UNMutableNotificationContent()
    content.title = "Visitor"
    content.body = "At the gate"
    content.userInfo["exact.tapUrl"] = path
    let request = UNNotificationRequest(
      identifier: exactAppReminder("tea"), content: content, trigger: nil)
    let response = UNNotificationResponse(UNNotification(request, Date()), action, nil)
    await withCheckedContinuation { done in
      center.delegate?.userNotificationCenter?(center, didReceive: response) { done.resume() }
    }
  }

  static func main() async {
    let app = ExactMacAppDelegate()
    NSApplication.shared.delegate = app
    let center = UNUserNotificationCenter.current()
    let session = ExactNotificationsSession(
      sessionId: 7, generation: 1, allowedSchemes: ["https"], allowedHosts: [], onTap: { _ in })
    await deliver("/timers/1", action: UNNotificationDismissActionIdentifier, to: center)
    precondition(app.opened.isEmpty, "a dismissal opened a page")
    app.started = false
    await deliver("/timers/1", action: UNNotificationDefaultActionIdentifier, to: center)
    precondition(app.started && app.opened == ["/timers/1"], "the tap opened no page")

    let hidden = NSWindow()
    app.keptWindow.window = hidden
    await deliver("/timers/2", action: UNNotificationDefaultActionIdentifier, to: center)
    precondition(
      app.opened.last == "/timers/2" && hidden.title != "shown",
      "the delegate showed the hidden window before the collection opened the route")

    // The test starts this program with `--exact-background`.
    let call = CallContext(
      sessionId: 7, generation: 1, owner: 0, requestId: 1, origin: .userGesture,
      userActivation: true, foreground: true)
    let note = ExactNotifications_ScheduleLocalArgs(
      id: "tea", title: "Tea", requestPermission: true)
    do {
      try await session.scheduleLocal(context: call, args: note)
      fatalError("a hidden run asked for the permission")
    } catch ModuleCallError.permissionDenied {
      precondition(center.prompts == 0)
    } catch { fatalError("unexpected refusal") }
    center.status = .authorized
    try! await session.scheduleLocal(context: call, args: note)
    await session.destroy().value
    print("ok")
  }
}
