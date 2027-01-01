import ExactApp

final class PlatformApp {
  func probePlatform() async throws -> String {
    let kindName: String = try await Platform.mainThread { p in
      switch p.kind {
      case .hostless: return "hostless"
      case .ios: return "ios"
      case .macos: return "macos"
      case .android: return "android"
      case .windows: return "windows"
      case .linux: return "linux"
      case .web: return "web"
      case .watchos:
        precondition(p.rawWatchOSApplication != nil && p.rawWatchOSDevice != nil)
        return "watchos"
      }
    }
    return "platform:\(kindName):42"
  }
}

let exactApp = exactExport(PlatformApp.self, "probePlatform")
