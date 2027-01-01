import AppKit

@MainActor func waitsForSpotlight(_ app: ExactMacAppDelegate) -> Bool { true }

extension ExactMacAppDelegate {
  @MainActor func application(
    _ application: NSApplication, continue activity: NSUserActivity,
    restorationHandler: @escaping ([NSUserActivityRestoring]) -> Void
  ) -> Bool {
    guard let route = spotlightLocation(activity) else { return false }
    if !started {
      startIfNeeded(at: route)
    } else {
      openMacProtocol(self, route)
      if !macosUsesOrigin, !macosHasMultiWindow { showPrimaryWindow() }
    }
    return true
  }
}
