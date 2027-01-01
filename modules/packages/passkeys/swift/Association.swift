import Foundation
import Security

extension ExactPasskeysModule {
  /// A Mac app has passkeys only if its signature names a domain, which takes a profile.
  static var associated: Bool {
    #if os(macOS)
      let name = "com.apple.developer.associated-domains" as CFString
      let value = SecTaskCreateFromSelf(nil).flatMap {
        SecTaskCopyValueForEntitlement($0, name, nil)
      }
      return (value as? [String])?.contains { $0.hasPrefix("webcredentials:") } ?? false
    #elseif os(watchOS)
      return false
    #else
      return true
    #endif
  }
}
