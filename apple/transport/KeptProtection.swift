import Foundation

@_cdecl("exact_kept_protect")
public func exactKeptProtect(_ path: CFString) -> Bool {
  do {
    try FileManager.default.setAttributes(
      [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
      ofItemAtPath: path as String)
    return true
  } catch {
    return false
  }
}
