import ExactAppModules
import ExactModules
import UserNotifications

extension ExactNotificationsModule {
  func notificationSettings(
    context call: CallContext, args: ExactNotifications_NotificationSettingsArgs
  ) async throws -> NotificationSettings {
    let settings = await UNUserNotificationCenter.current().notificationSettings()
    let status: String =
      switch settings.authorizationStatus {
      case .notDetermined: "undetermined"
      case .denied: "denied"
      case .authorized: "authorized"
      case .provisional: "provisional"
      #if os(iOS)
        case .ephemeral: "ephemeral"
      #endif
      @unknown default: "unknown"
      }
    #if os(watchOS)
      let badge = "notSupported"
    #else
      let badge = setting(settings.badgeSetting)
    #endif
    return NotificationSettings(
      authorizationStatus: status, alertSetting: setting(settings.alertSetting),
      badgeSetting: badge)
  }
}

private func setting(_ value: UNNotificationSetting) -> String {
  switch value {
  case .notSupported: "notSupported"
  case .disabled: "disabled"
  case .enabled: "enabled"
  @unknown default: "unknown"
  }
}
