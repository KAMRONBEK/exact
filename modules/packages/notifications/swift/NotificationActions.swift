import CryptoKit
import ExactModules
import Foundation
import UserNotifications

/// An action on a local Apple notification. A placeholder selects text input.
public struct NotificationAction: Encodable, Sendable {
  public let action: String
  public let title: String
  public let foreground: Bool
  public let destructive: Bool
  public let authenticationRequired: Bool
  public let placeholder: String?
  public let textInputButtonTitle: String?

  public init(
    action: String, title: String, foreground: Bool = true, destructive: Bool = false,
    authenticationRequired: Bool = false, placeholder: String? = nil,
    textInputButtonTitle: String? = nil
  ) {
    self.action = action
    self.title = title
    self.foreground = foreground
    self.destructive = destructive
    self.authenticationRequired = authenticationRequired
    self.placeholder = placeholder
    self.textInputButtonTitle = textInputButtonTitle
  }

  private func button() throws -> UNNotificationAction {
    guard !action.isEmpty, !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      action != UNNotificationDefaultActionIdentifier,
      action != UNNotificationDismissActionIdentifier
    else {
      throw ModuleCallError.invalidArgument(
        field: "actions", detail: "Give each action a title and an identifier of its own.")
    }
    if let textInputButtonTitle,
      textInputButtonTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    {
      throw ModuleCallError.invalidArgument(
        field: "textInputButtonTitle", detail: "Give the submit button a title or omit it.")
    }
    var options: UNNotificationActionOptions = []
    if foreground { options.insert(.foreground) }
    if destructive { options.insert(.destructive) }
    if authenticationRequired { options.insert(.authenticationRequired) }
    if let placeholder {
      return UNTextInputNotificationAction(
        identifier: action, title: title, options: options,
        textInputButtonTitle: textInputButtonTitle ?? title, textInputPlaceholder: placeholder)
    }
    guard textInputButtonTitle == nil else {
      throw ModuleCallError.invalidArgument(
        field: "textInputButtonTitle", detail: "Add a placeholder to accept a reply.")
    }
    return UNNotificationAction(identifier: action, title: title, options: options)
  }

  fileprivate static func category(_ actions: [Self]) throws -> UNNotificationCategory {
    guard actions.count <= 4, Set(actions.map(\.action)).count == actions.count else {
      throw ModuleCallError.invalidArgument(
        field: "actions", detail: "Use up to four actions with distinct identifiers.")
    }
    let buttons = try actions.map { try $0.button() }
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    let digest = SHA256.hash(data: try encoder.encode(actions))
    let id = "exact.actions." + digest.map { String(format: "%02x", $0) }.joined()
    return UNNotificationCategory(
      identifier: id, actions: buttons, intentIdentifiers: [], options: [])
  }
}

protocol NotificationCategories: Sendable {
  func notificationCategories() async -> Set<UNNotificationCategory>
  func setNotificationCategories(_ categories: Set<UNNotificationCategory>)
}

extension UNUserNotificationCenter: NotificationCategories {}

extension ExactNotificationsSession {
  /// An empty action list posts a plain reminder without registering a category.
  public func scheduleLocal(
    _ reminder: ExactLocalReminder, actions: [NotificationAction], context: CallContext
  ) async throws {
    if actions.isEmpty { return try await scheduleLocal(reminder, context: context) }
    guard !reminder.lasting, hasTapHandler else {
      throw ModuleCallError.invalidArgument(
        field: "actions",
        detail: "Set onTap and omit the time and app path for a reminder with actions.")
    }
    let category = try NotificationAction.category(actions)
    try await post(reminder, context: context, claimed: nil, prepare: register(category, context))
  }

  fileprivate func register(_ category: UNNotificationCategory, _ context: CallContext)
    -> PrepareReminder
  {
    { [self] targetCenter, request, call in
      guard let registry = targetCenter as? any NotificationCategories else {
        throw ModuleCallError.invalidArgument(
          field: "actions", detail: "Use a notification center that supports categories.")
      }
      // The center replaces its entire set. Serialize the read and write across windows.
      try await acquire(categoryLock, request: request, call: call, context: context)
      defer { releaseCategories() }
      var installed = await registry.notificationCategories()
      try Task.checkCancellation()
      try checkPost(request, call: call, context: context)
      if !installed.contains(where: { $0.identifier == category.identifier }) {
        installed.insert(category)
        registry.setNotificationCategories(installed)
      }
      return category.identifier
    }
  }
}

// Contract delivers responses through the app delegate, including on a cold launch.
func prepareActions(
  _ args: ExactNotifications_ScheduleLocalArgs, _ session: ExactNotificationsSession,
  _ context: CallContext
) throws -> PrepareReminder? {
  guard let actions = args.actions, !actions.isEmpty else { return nil }
  let category = try NotificationAction.category(
    actions.map {
      NotificationAction(
        action: $0.action, title: $0.title, placeholder: $0.placeholder,
        textInputButtonTitle: $0.textInputButtonTitle)
    })
  return session.register(category, context)
}
