import Darwin
import Foundation

struct Received {
  let method: String
  let path: String
  let headers: [String: String]
  let body: Data
  let connection: Int
}
final class LocalServer: @unchecked Sendable {
  let socket: Int32
  let port: UInt16
  private let lock = NSLock()
  private let ended = DispatchSemaphore(value: 0)
  private var stopped = false
  private var listening = true
  private var active: Int32 = -1
  private var received: [Received] = []
  var requests: [Received] { lock.withLock { received } }

  init(onAccept: ((Int32) -> Bool)? = nil, _ answer: @escaping (Int32, Received) -> Bool) {
    let descriptor = Darwin.socket(AF_INET, SOCK_STREAM, 0)
    socket = descriptor
    precondition(socket >= 0)
    var address = sockaddr_in()
    address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    address.sin_family = sa_family_t(AF_INET)
    address.sin_addr.s_addr = inet_addr("127.0.0.1")
    let bound = withUnsafePointer(to: &address) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        bind(descriptor, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
      }
    }
    precondition(bound == 0 && listen(socket, 16) == 0)
    var length = socklen_t(MemoryLayout<sockaddr_in>.size)
    withUnsafeMutablePointer(to: &address) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        _ = getsockname(descriptor, $0, &length)
      }
    }
    port = UInt16(bigEndian: address.sin_port)
    DispatchQueue.global().async { [self] in
      var connection = 0
      while lock.withLock({ !stopped && listening }) {
        var poller = pollfd(fd: socket, events: Int16(POLLIN), revents: 0)
        guard poll(&poller, 1, 50) > 0 else { continue }
        let peer = accept(socket, nil, nil)
        guard peer >= 0 else { break }
        if let onAccept, !onAccept(peer) {
          Darwin.close(peer)
          continue
        }
        connection += 1
        var timeout = timeval(tv_sec: 10, tv_usec: 0)
        setsockopt(peer, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
        var one: Int32 = 1
        setsockopt(peer, SOL_SOCKET, SO_NOSIGPIPE, &one, socklen_t(MemoryLayout<Int32>.size))
        lock.withLock { active = peer }
        while let request = Self.read(peer, connection) {
          lock.withLock { received.append(request) }
          if !answer(peer, request) { break }
        }
        lock.withLock { active = -1 }
        Darwin.close(peer)
      }
      stopListening()
      ended.signal()
    }
  }
  var origin: String { "http://127.0.0.1:\(port)" }
  func stopListening() {
    lock.withLock {
      guard listening else { return }
      listening = false
      shutdown(socket, SHUT_RDWR)
      Darwin.close(socket)
    }
  }
  func close() {
    lock.withLock {
      stopped = true
      if active >= 0 { shutdown(active, SHUT_RDWR) }
    }
    stopListening()
    precondition(ended.wait(timeout: .now() + 15) == .success, "server did not stop")
  }
  static func reply(_ peer: Int32, status: Int = 200, headers: String = "", body: String = "") {
    let bytes = Array(
      "HTTP/1.1 \(status) Reply\r\nContent-Length: \(body.utf8.count)\r\n\(headers)\r\n\(body)".utf8
    )
    precondition(write(peer, bytes, bytes.count) == bytes.count)
  }
  static func reset(_ peer: Int32) {
    var value = linger(l_onoff: 1, l_linger: 0)
    precondition(
      setsockopt(peer, SOL_SOCKET, SO_LINGER, &value, socklen_t(MemoryLayout<linger>.size)) == 0)
  }
  private static func read(_ peer: Int32, _ connection: Int) -> Received? {
    var head = [UInt8]()
    var byte: UInt8 = 0
    while !head.suffix(4).elementsEqual([13, 10, 13, 10]) {
      guard Darwin.read(peer, &byte, 1) == 1 else { return nil }
      head.append(byte)
      guard head.count < 32_768 else { return nil }
    }
    let lines = String(decoding: head, as: UTF8.self).components(separatedBy: "\r\n")
    let first = lines[0].split(separator: " ")
    guard first.count == 3 else { return nil }
    var headers: [String: String] = [:]
    for line in lines.dropFirst() {
      if let colon = line.firstIndex(of: ":") {
        headers[String(line[..<colon]).lowercased()] = line[line.index(after: colon)...]
          .trimmingCharacters(in: .whitespaces)
      }
    }
    var body = Data()
    if headers["transfer-encoding"]?.lowercased() == "chunked" {
      while let line = line(peer), let size = Int(line.split(separator: ";")[0], radix: 16) {
        if size == 0 {
          while let trailer = Self.line(peer), !trailer.isEmpty {}
          return Received(
            method: String(first[0]), path: String(first[1]), headers: headers, body: body,
            connection: connection)
        }
        guard let chunk = bytes(peer, size), bytes(peer, 2) == Data([13, 10]) else { return nil }
        body.append(chunk)
      }
      return nil
    }
    guard let body = bytes(peer, Int(headers["content-length"] ?? "0") ?? 0) else { return nil }
    return Received(
      method: String(first[0]), path: String(first[1]), headers: headers, body: body,
      connection: connection)
  }
  private static func line(_ peer: Int32) -> String? {
    var data = Data()
    while data.count < 8192 {
      guard let byte = bytes(peer, 1) else { return nil }
      data.append(byte)
      if data.suffix(2) == Data([13, 10]) {
        return String(decoding: data.dropLast(2), as: UTF8.self)
      }
    }
    return nil
  }
  private static func bytes(_ peer: Int32, _ count: Int) -> Data? {
    var data = Data(count: count)
    let complete = data.withUnsafeMutableBytes { raw -> Bool in
      var at = 0
      while at < raw.count {
        let n = Darwin.read(peer, raw.baseAddress!.advanced(by: at), raw.count - at)
        if n <= 0 { return false }
        at += n
      }
      return true
    }
    return complete ? data : nil
  }
}
