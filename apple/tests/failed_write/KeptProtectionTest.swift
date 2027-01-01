import Darwin
import Foundation

@main struct KeptProtectionTest {
  static func main() throws {
    let folder = CommandLine.arguments[1]
    try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
    precondition(exactKeptProtect(folder as CFString))
    let record = folder + "/record"
    try Data("record".utf8).write(to: URL(fileURLWithPath: record))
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
