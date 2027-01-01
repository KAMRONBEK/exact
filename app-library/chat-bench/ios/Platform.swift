import Foundation
import Security
import UIKit

private func emit(_ line: String) {
  FileHandle.standardError.write(Data((line + "\n").utf8))
}

private enum Check: Error {
  case shortFile, search, frame, transfer
  case keychain(OSStatus)
}

private func record(_ label: String, _ start: TimeInterval, _ count: Int) -> String {
  let elapsed = (ProcessInfo.processInfo.systemUptime - start) * 1000
  emit("PHONE platform \(label) ms=\(elapsed) count=\(count)")
  return String(format: "%@ %.2f ms", label, elapsed)
}

private func openTable(_ folder: String) throws -> String {
  let stamp = Date().timeIntervalSince1970 * 1000
  let start = ProcessInfo.processInfo.systemUptime
  let table = try Data(contentsOf: URL(fileURLWithPath: folder).appendingPathComponent("table"))
  guard table.count == 100_000 * 64 else { throw Check.shortFile }
  _ = record("open", start, 100_000)
  var rows = "platform \(stamp)"
  for i in (99950..<100000).reversed() {
    let line = String(decoding: table[(i * 64)..<(i * 64 + 64)], as: UTF8.self)
    rows += "|" + line.trimmingCharacters(in: .whitespacesAndNewlines)
  }
  let needle = Array("cobalt-harbor".utf8)
  let begin = ProcessInfo.processInfo.systemUptime
  let hits = table.withUnsafeBytes { bytes in
    let data = bytes.bindMemory(to: UInt8.self)
    var found = 0
    for i in stride(from: 7, to: data.count, by: 64) {
      if data[i..<(i + needle.count)].elementsEqual(needle) { found += 1 }
    }
    return found
  }
  guard hits == 1 else { throw Check.search }
  _ = record("search", begin, hits)
  return rows
}

private func keychain() throws -> String {
  let item: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: "dev.exact.appcode.timing", kSecAttrAccount as String: "temporary",
  ]
  SecItemDelete(item as CFDictionary)
  let start = ProcessInfo.processInfo.systemUptime
  let payload = Data("sample".utf8)
  var write = item
  write[kSecValueData as String] = payload
  let status = SecItemAdd(write as CFDictionary, nil)
  guard status == errSecSuccess else { throw Check.keychain(status) }
  defer { SecItemDelete(item as CFDictionary) }
  var read = item
  read[kSecReturnData as String] = true
  var data: CFTypeRef?
  let got = SecItemCopyMatching(read as CFDictionary, &data)
  guard got == errSecSuccess, data as? Data == payload else { throw Check.keychain(got) }
  return record("secret", start, 1)
}

private func transfers(_ folder: String) async throws -> String {
  var results: [String] = []
  do { results.append(try keychain()) } catch { emit("PHONE platform secret ERROR \(error)") }
  let session = URLSession(configuration: .ephemeral)
  defer { session.invalidateAndCancel() }
  let start = ProcessInfo.processInfo.systemUptime
  let socket = session.webSocketTask(with: URL(string: "ws://127.0.0.1:18443/live")!)
  socket.resume()
  for i in 0..<10000 {
    guard case .string(let text) = try await socket.receive(), Int(text) == i else {
      throw Check.frame
    }
  }
  results.append(record("socket", start, 10000))
  socket.cancel(with: .normalClosure, reason: nil)
  var request = URLRequest(url: URL(string: "http://127.0.0.1:18443/picture")!)
  request.httpMethod = "PUT"
  let file = URL(fileURLWithPath: folder).appendingPathComponent("picture.rgba")
  let begin = ProcessInfo.processInfo.systemUptime
  let (body, res) = try await session.upload(for: request, fromFile: file)
  guard (res as? HTTPURLResponse)?.statusCode == 200, body == Data("20000000".utf8) else {
    throw Check.transfer
  }
  results.append(record("picture", begin, 20_000_000))
  return results.joined(separator: " · ")
}

@MainActor private final class Frame: NSObject {
  private var remaining = 2
  private let done: CheckedContinuation<Void, Never>

  init(_ done: CheckedContinuation<Void, Never>) { self.done = done }

  static func wait() async {
    await withCheckedContinuation { done in
      let link = CADisplayLink(target: Frame(done), selector: #selector(tick(_:)))
      link.add(to: .main, forMode: .common)
    }
  }

  @objc func tick(_ link: CADisplayLink) {
    remaining -= 1
    if remaining == 0 {
      link.invalidate()
      done.resume()
    }
  }
}

final class App {
  func platformOpen(_ folder: String) async throws -> String { try openTable(folder) }

  func frameTime(_ rows: String) async throws -> String {
    let header = rows.prefix { $0 != "|" }.split(separator: " ")
    guard header.count == 2, let stamp = Double(header[1]) else { throw Check.frame }
    await Frame.wait()
    let elapsed = Date().timeIntervalSince1970 * 1000 - stamp
    emit("PHONE \(header[0]) frame ms=\(elapsed) count=50")
    return String(format: "Frame %.2f ms", elapsed)
  }

  func platformWork(_ folder: String) async throws -> String {
    do { return try await transfers(folder) } catch {
      emit("PHONE platform ERROR \(error)")
      return "Error \(error)"
    }
  }
}
