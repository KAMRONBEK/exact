import ExactAppModules
import ExactModules
import Foundation
import Security

final class SessionModule: ExactModule {
  func keep(context: CallContext, args: LocalSession_KeepArgs) async throws -> String {
    let item: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword, kSecAttrAccount: "session",
      kSecAttrService: "com.example.ranking/exact.secrets", kSecUseDataProtectionKeychain: true,
    ]
    SecItemDelete(item as CFDictionary)
    let value: [CFString: Any] = [
      kSecValueData: Data(args.token.utf8),
      kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    ]
    let status = SecItemAdd(item.merging(value) { $1 } as CFDictionary, nil)
    return status == errSecSuccess ? "Signed in" : "Keychain error \(status)"
  }
}
