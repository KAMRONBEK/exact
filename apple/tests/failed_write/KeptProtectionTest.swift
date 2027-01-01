import Darwin
import Foundation

@main struct KeptProtectionTest {
  static func main() throws {
    let folder = CommandLine.arguments[1]
    try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
    precondition(exactKeptProtect(folder as CFString))
    let record = folder + "/record"
    do {
      try Data("record".utf8).write(to: URL(fileURLWithPath: record))
    } catch {
      // A folder with complete protection takes no new file while the Mac is locked.
      print("FAIL protection \(error)")
      exit(1)
    }
    for path in [folder, record] {
      let attributes = try FileManager.default.attributesOfItem(atPath: path)
      guard
        attributes[.protectionKey] as? FileProtectionType == .completeUntilFirstUserAuthentication
      else {
        print("FAIL protection \(attributes[.protectionKey] ?? "absent")")
        exit(1)
      }
    }
    precondition(!exactKeptProtect((folder + "/absent") as CFString))
    print("folder and record are readable after first unlock")
  }
}
