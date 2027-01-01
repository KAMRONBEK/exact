import ExactNotifications
import Foundation
import UserNotifications

#if os(iOS)
  import UIKit
  private typealias ClickDelegate = AppDelegate
#else
  import AppKit
  private typealias ClickDelegate = ExactMacAppDelegate
#endif

/// A scene connection and the center can report the same delivery, in either order.
private struct Click: Sendable {
  let delivery: String
  let owner: UInt64?
  let body: Data

  init?(_ response: UNNotificationResponse) {
    let notification = response.notification
    let request = notification.request
    let parts = request.identifier.split(
      separator: ".", maxSplits: 3, omittingEmptySubsequences: false)
    let action = response.actionIdentifier
    guard response.exactReminderPath == nil, !(request.trigger is UNPushNotificationTrigger),
      parts.count >= 3,
      parts[0] == "exact", action != UNNotificationDismissActionIdentifier
    else { return nil }
    let id: String
    if parts[1] == "app" {
      owner = request.content.userInfo["exact.actionOwner"] as? UInt64
      id = String(request.identifier.dropFirst("exact.app.".count))
    } else {
      guard parts.count == 4, let session = UInt64(parts[1]), UInt64(parts[2]) != nil else {
        return nil
      }
      owner = session
      id = String(parts[3])
    }
    delivery = "\(notification.date.timeIntervalSinceReferenceDate):\(request.identifier)"
    let fields = [
      "id": id, "title": request.content.title, "body": request.content.body,
      "action": action == UNNotificationDefaultActionIdentifier ? "" : action,
      "reply": (response as? UNTextInputNotificationResponse)?.userText ?? "", "data": "{}",
    ]
    guard let bytes = try? JSONEncoder().encode(fields) else { return nil }
    body = bytes
  }
}

@MainActor private final class ClickInbox {
  private let views = NSHashTable<SessionView>.weakObjects()
  private var pending: [Click] = []
  #if os(iOS)
    private var reports: [(delivery: String, connection: Bool)] = []
  #endif

  static func of(_ delegate: ClickDelegate) -> ClickInbox {
    let key = unsafeBitCast(ClickInbox.self, to: UnsafeRawPointer.self)
    if let inbox = objc_getAssociatedObject(delegate, key) as? ClickInbox { return inbox }
    let inbox = ClickInbox()
    objc_setAssociatedObject(delegate, key, inbox, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return inbox
  }

  func receive(_ click: Click, connection: Bool) {
    #if os(iOS)
      if let index = reports.firstIndex(where: { $0.delivery == click.delivery }) {
        if reports.remove(at: index).connection != connection { return }
      }
      if reports.count == 128 { reports.removeFirst() }
      reports.append((click.delivery, connection))
    #endif
    guard pending.count < 128 else {
      NSLog("Exact refused notificationclick because the launch queue is full")
      return
    }
    pending.append(click)
    drain()
  }

  func ready(_ view: SessionView) {
    views.add(view)
    drain()
  }

  private func drain() {
    let live = views.allObjects.filter { $0.session != nil }.sorted {
      $0.clickOwner < $1.clickOwner
    }
    let waiting = pending
    pending.removeAll(keepingCapacity: true)
    for click in waiting {
      let view = live.first { $0.clickOwner == click.owner } ?? live.first
      guard let view, let raw = view.session else {
        pending.append(click)
        continue
      }
      let accepted = click.body.withUnsafeBytes {
        exact_app_module_activation(
          raw, "@exact/notifications", "notificationclick",
          $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
      }
      if !accepted { NSLog("Exact refused notificationclick") }
      view.take()
    }
  }
}

extension SessionView {
  fileprivate var clickOwner: UInt64 {
    #if os(iOS)
      identity
    #else
      sessionId
    #endif
  }
}

@MainActor func readyForClicks(_ view: SessionView) {
  #if os(iOS)
    let delegate = UIApplication.shared.delegate as? AppDelegate
  #else
    let delegate = NSApp.delegate as? ExactMacAppDelegate
  #endif
  if let delegate { ClickInbox.of(delegate).ready(view) }
}

func reminderClick(_ response: UNNotificationResponse) -> (
  @MainActor @Sendable (NSObject, Bool) -> Void
)? {
  guard let click = Click(response) else { return nil }
  return { delegate, connection in
    if let app = delegate as? ClickDelegate {
      ClickInbox.of(app).receive(click, connection: connection)
    }
  }
}
