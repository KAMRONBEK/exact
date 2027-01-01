import Darwin
import Foundation

@main struct KeptServer {
  /// A PNG of 7 by 7 pixels.
  static let picture = Data(
    base64Encoded:
      "iVBORw0KGgoAAAANSUhEUgAAAAcAAAAHCAYAAADEUlfTAAAAEklEQVR4nGP4z8DwHxdmGFKSALcqYZ9ELKfJAAAAAElFTkSuQmCC"
  )!
  static func answer(_ peer: Int32, _ body: Data) {
    let head = Data(
      "HTTP/1.1 200 OK\r\nContent-Length: \(body.count)\r\nConnection: close\r\n\r\n".utf8)
    let bytes = head + body
    bytes.withUnsafeBytes { b in
      precondition(Darwin.write(peer, b.baseAddress, b.count) == b.count)
    }
  }

  static func main() throws {
    if ["inspect", "backup"].contains(CommandLine.arguments[1]) {
      var folder = URL(fileURLWithPath: CommandLine.arguments[2], isDirectory: true)
      if CommandLine.arguments[1] == "backup" {
        var values = URLResourceValues()
        values.isExcludedFromBackup = false
        try folder.setResourceValues(values)
      }
      let excluded = try folder.resourceValues(forKeys: [.isExcludedFromBackupKey])
        .isExcludedFromBackup
      let attrs = try FileManager.default.attributesOfItem(atPath: folder.path)
      let record: [String: Any] = [
        "excluded": excluded ?? false, "mode": attrs[.posixPermissions] ?? 0,
        "protection": attrs[.protectionKey] as? String ?? "",
      ]
      print(String(decoding: try JSONSerialization.data(withJSONObject: record), as: UTF8.self))
      return
    }
    let report = URL(fileURLWithPath: CommandLine.arguments[1])
    let lock = NSLock()
    var ids = [String]()
    var orders = Set<String>()
    let server = LocalServer { peer, request in
      if request.path == "/thumb" {
        answer(peer, picture)
        return false
      }
      let id = request.path.components(separatedBy: "/").last!
      lock.lock()
      ids.append(id)
      let first = orders.insert(id).inserted
      let record: [String: Any] = ["ids": ids, "orders": orders.count]
      try! JSONSerialization.data(withJSONObject: record).write(to: report, options: .atomic)
      lock.unlock()
      precondition(request.method == "POST")
      if first { return false }
      answer(peer, Data(#""order-1""#.utf8))
      return false
    }
    print(server.origin)
    fflush(stdout)
    dispatchMain()
  }
}
