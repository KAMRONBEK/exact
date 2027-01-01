import Android
import AndroidPhoneKit
import ExactApp
import ExactPackages
import ExactTypes
import Foundation

@_silgen_name("__android_log_write")
private func androidLogWrite(
  _ prio: Int32, _ tag: UnsafePointer<CChar>, _ text: UnsafePointer<CChar>
) -> Int32

func summarizeDirect(_ orders: Rows<Order>, _ least: Double) -> DirectSummary {
  var amount = 0.0
  var count = 0.0
  for row in orders {
    if row.active && row.price >= least {
      amount += row.price * row.quantity
      count += 1.0
    }
  }
  return DirectSummary(amount: amount, count: count)
}

func pingDirect(_ n: Double) {}

func greetDirect(_ name: String) -> String {
  name.isEmpty ? "" : "hi:\(name)"
}

func checkDirectErr(_ x: Double) throws {
  if x < 0.0 { throw DirectError(7) }
}

private func emit(_ line: String) {
  line.withCString { msg in
    "EXACT_PHONE".withCString { tag in
      _ = androidLogWrite(4, tag, msg)
    }
  }
}

private func record(_ name: String, _ detail: String, ok: Bool) -> ProbeLine {
  let line = ok ? "PHONE \(name) OK: \(detail)" : "PHONE \(name) WRONG: \(detail)"
  emit(line)
  return ProbeLine(id: name, line: line)
}

private func sha1(_ input: [UInt8]) -> [UInt8] {
  func rotl(_ x: UInt32, _ n: UInt32) -> UInt32 { (x << n) | (x >> (32 - n)) }
  var msg = input
  let bitLen = UInt64(msg.count) * 8
  msg.append(0x80)
  while msg.count % 64 != 56 { msg.append(0) }
  for shift in stride(from: 56, through: 0, by: -8) {
    msg.append(UInt8((bitLen >> shift) & 0xff))
  }
  var h0: UInt32 = 0x6745_2301
  var h1: UInt32 = 0xEFCD_AB89
  var h2: UInt32 = 0x98BA_DCFE
  var h3: UInt32 = 0x1032_5476
  var h4: UInt32 = 0xC3D2_E1F0
  var w = [UInt32](repeating: 0, count: 80)
  for chunkStart in stride(from: 0, to: msg.count, by: 64) {
    for i in 0..<16 {
      let o = chunkStart + i * 4
      w[i] =
        (UInt32(msg[o]) << 24) | (UInt32(msg[o + 1]) << 16)
        | (UInt32(msg[o + 2]) << 8) | UInt32(msg[o + 3])
    }
    for i in 16..<80 {
      w[i] = rotl(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1)
    }
    var a = h0
    var b = h1
    var c = h2
    var d = h3
    var e = h4
    for i in 0..<80 {
      let f: UInt32
      let k: UInt32
      if i < 20 {
        f = (b & c) | ((~b) & d)
        k = 0x5A82_7999
      } else if i < 40 {
        f = b ^ c ^ d
        k = 0x6ED9_EBA1
      } else if i < 60 {
        f = (b & c) | (b & d) | (c & d)
        k = 0x8F1B_BCDC
      } else {
        f = b ^ c ^ d
        k = 0xCA62_C1D6
      }
      let temp = rotl(a, 5) &+ f &+ e &+ k &+ w[i]
      e = d
      d = c
      c = rotl(b, 30)
      b = a
      a = temp
    }
    h0 = h0 &+ a
    h1 = h1 &+ b
    h2 = h2 &+ c
    h3 = h3 &+ d
    h4 = h4 &+ e
  }
  var digest: [UInt8] = []
  for h in [h0, h1, h2, h3, h4] {
    digest.append(UInt8((h >> 24) & 0xff))
    digest.append(UInt8((h >> 16) & 0xff))
    digest.append(UInt8((h >> 8) & 0xff))
    digest.append(UInt8(h & 0xff))
  }
  return digest
}

private final class DetachedClosure: @unchecked Sendable {
  let body: @Sendable () -> Void
  init(_ body: @escaping @Sendable () -> Void) { self.body = body }
}

private let detachedEntry: @convention(c) (UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? = {
  raw in
  guard let raw else { return nil }
  let box = Unmanaged<DetachedClosure>.fromOpaque(raw).takeRetainedValue()
  box.body()
  return nil
}

private func spawnDetached(_ body: @escaping @Sendable () -> Void) {
  var tid = pthread_t()
  let raw = Unmanaged.passRetained(DetachedClosure(body)).toOpaque()
  if pthread_create(&tid, nil, detachedEntry, raw) == 0 {
    pthread_detach(tid)
  } else {
    Unmanaged<DetachedClosure>.fromOpaque(raw).release()
  }
}

private func writeAll(_ fd: Int32, _ bytes: [UInt8]) {
  var off = 0
  while off < bytes.count {
    let n = bytes.withUnsafeBytes { raw -> Int in
      Android.write(fd, raw.baseAddress!.advanced(by: off), bytes.count - off)
    }
    if n <= 0 { break }
    off += n
  }
}

private func readExact(_ fd: Int32, _ count: Int) -> [UInt8]? {
  var out = [UInt8](repeating: 0, count: count)
  var off = 0
  while off < count {
    let n = out.withUnsafeMutableBytes { raw -> Int in
      Android.read(fd, raw.baseAddress!.advanced(by: off), count - off)
    }
    if n <= 0 { return nil }
    off += n
  }
  return out
}

private func readHttpRequest(_ fd: Int32) -> (
  path: String, headers: [String: String], body: [UInt8]
)? {
  var buf: [UInt8] = []
  var tmp = [UInt8](repeating: 0, count: 4096)
  var headerEnd: Int? = nil
  while headerEnd == nil {
    let n = Android.read(fd, &tmp, tmp.count)
    if n <= 0 { return nil }
    buf.append(contentsOf: tmp[0..<n])
    if buf.count >= 4 {
      for i in 0...(buf.count - 4) {
        if buf[i] == 13 && buf[i + 1] == 10 && buf[i + 2] == 13 && buf[i + 3] == 10 {
          headerEnd = i + 4
          break
        }
      }
    }
  }
  guard let hEnd = headerEnd else { return nil }
  let headStr = String(decoding: buf[0..<(hEnd - 4)], as: UTF8.self)
  let headLines = headStr.components(separatedBy: "\r\n")
  guard let firstLine = headLines.first else { return nil }
  let parts = firstLine.split(separator: " ")
  let path = parts.count >= 2 ? String(parts[1]) : "/"
  var headers: [String: String] = [:]
  for line in headLines.dropFirst() {
    if let colon = line.firstIndex(of: ":") {
      let k = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
      let v = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
      headers[k] = v
    }
  }
  var body = Array(buf[hEnd...])
  if let te = headers["transfer-encoding"], te.lowercased().contains("chunked") {
    var decoded: [UInt8] = []
    var pos = 0
    func ensure(_ need: Int) -> Bool {
      while body.count < need {
        let n = Android.read(fd, &tmp, tmp.count)
        if n <= 0 { return false }
        body.append(contentsOf: tmp[0..<n])
      }
      return true
    }
    while true {
      var lineEnd: Int? = nil
      while lineEnd == nil {
        if body.count >= pos + 2 {
          for i in pos...(body.count - 2) {
            if body[i] == 13 && body[i + 1] == 10 {
              lineEnd = i
              break
            }
          }
        }
        if lineEnd == nil {
          let n = Android.read(fd, &tmp, tmp.count)
          if n <= 0 { break }
          body.append(contentsOf: tmp[0..<n])
        }
      }
      guard let le = lineEnd else { break }
      let hexStr =
        String(decoding: body[pos..<le], as: UTF8.self)
        .split(separator: ";").first.map(String.init)?
        .trimmingCharacters(in: .whitespaces) ?? "0"
      pos = le + 2
      let sz = Int(hexStr, radix: 16) ?? 0
      if sz == 0 { break }
      guard ensure(pos + sz + 2) else { break }
      decoded.append(contentsOf: body[pos..<(pos + sz)])
      pos += sz + 2
    }
    body = decoded
  } else if let clStr = headers["content-length"], let cl = Int(clStr), cl > 0 {
    while body.count < cl {
      let n = Android.read(fd, &tmp, tmp.count)
      if n <= 0 { break }
      body.append(contentsOf: tmp[0..<n])
    }
    if body.count > cl { body = Array(body[0..<cl]) }
  }
  return (path, headers, body)
}

private func loopbackSockAddr(_ port: UInt16) -> sockaddr_in {
  var addr = sockaddr_in()
  addr.sin_family = sa_family_t(AF_INET)
  addr.sin_port = port.bigEndian
  addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
  return addr
}

private func startLoopbackHttpServer(port: UInt16) -> Int32 {
  let fd = Android.socket(AF_INET, Int32(SOCK_STREAM), 0)
  guard fd >= 0 else { return -1 }
  var yes: Int32 = 1
  setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
  var addr = loopbackSockAddr(port)
  let bound = withUnsafePointer(to: &addr) {
    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
      Android.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
    }
  }
  guard bound == 0, Android.listen(fd, 64) == 0 else {
    _ = Android.close(fd)
    return -1
  }
  spawnDetached {
    while true {
      var clientAddr = sockaddr()
      var clientLen = socklen_t(MemoryLayout<sockaddr>.size)
      let cfd = Android.accept(fd, &clientAddr, &clientLen)
      if cfd < 0 { break }
      spawnDetached {
        defer { _ = Android.close(cfd) }
        guard let req = readHttpRequest(cfd) else { return }
        if req.path.hasPrefix("/s/") {
          usleep(10_000)
          writeAll(
            cfd, Array("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".utf8))
        } else if req.path == "/stream" {
          let head =
            "HTTP/1.1 200 OK\r\nX-Mode: chunked\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
          writeAll(cfd, Array(head.utf8))
          for part in ["alpha-", "beta-", "gamma"] {
            let chunk = "\(String(part.utf8.count, radix: 16))\r\n\(part)\r\n"
            writeAll(cfd, Array(chunk.utf8))
            usleep(5_000)
          }
          writeAll(cfd, Array("0\r\n\r\n".utf8))
        } else if req.path == "/stream-up" {
          let text = "stream-ok:" + String(decoding: req.body, as: UTF8.self)
          let reply =
            "HTTP/1.1 201 Created\r\nContent-Length: \(text.utf8.count)\r\nConnection: close\r\n\r\n\(text)"
          writeAll(cfd, Array(reply.utf8))
        } else if req.path == "/file-up" {
          let text = "file-ok:" + String(decoding: req.body, as: UTF8.self)
          let reply =
            "HTTP/1.1 200 OK\r\nContent-Length: \(text.utf8.count)\r\nConnection: close\r\n\r\n\(text)"
          writeAll(cfd, Array(reply.utf8))
        } else if req.path == "/range-up" {
          let text = "range-ok:" + String(decoding: req.body, as: UTF8.self)
          let reply =
            "HTTP/1.1 200 OK\r\nContent-Length: \(text.utf8.count)\r\nConnection: close\r\n\r\n\(text)"
          writeAll(cfd, Array(reply.utf8))
        } else if req.path == "/download" {
          let text = "saved-payload"
          let reply =
            "HTTP/1.1 200 OK\r\nContent-Length: \(text.utf8.count)\r\nConnection: close\r\n\r\n\(text)"
          writeAll(cfd, Array(reply.utf8))
        } else if req.path == "/archive.bin" {
          let text = "archive-bytes-phone"
          let reply =
            "HTTP/1.1 200 OK\r\nContent-Length: \(text.utf8.count)\r\nConnection: close\r\n\r\n\(text)"
          writeAll(cfd, Array(reply.utf8))
        } else {
          writeAll(
            cfd,
            Array("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".utf8))
        }
      }
    }
  }
  return fd
}

private func sendWsFrame(_ fd: Int32, opcode: UInt8, payload: [UInt8]) {
  var frame: [UInt8] = [0x80 | opcode]
  if payload.count < 126 {
    frame.append(UInt8(payload.count))
  } else {
    frame.append(126)
    frame.append(UInt8((payload.count >> 8) & 0xff))
    frame.append(UInt8(payload.count & 0xff))
  }
  frame.append(contentsOf: payload)
  writeAll(fd, frame)
}

private func readWsClientFrame(_ fd: Int32) -> (opcode: UInt8, payload: [UInt8])? {
  guard let hdr = readExact(fd, 2) else { return nil }
  let opcode = hdr[0] & 0x0f
  let masked = (hdr[1] & 0x80) != 0
  var len = Int(hdr[1] & 0x7f)
  if len == 126 {
    guard let ext = readExact(fd, 2) else { return nil }
    len = (Int(ext[0]) << 8) | Int(ext[1])
  }
  var mask = [UInt8](repeating: 0, count: 4)
  if masked {
    guard let m = readExact(fd, 4) else { return nil }
    mask = m
  }
  var payload = len == 0 ? [] : (readExact(fd, len) ?? [])
  if masked {
    for i in 0..<payload.count {
      payload[i] ^= mask[i & 3]
    }
  }
  return (opcode, payload)
}

private func startLoopbackWsServer(port: UInt16) -> Int32 {
  let fd = Android.socket(AF_INET, Int32(SOCK_STREAM), 0)
  guard fd >= 0 else { return -1 }
  var yes: Int32 = 1
  setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
  var addr = loopbackSockAddr(port)
  let bound = withUnsafePointer(to: &addr) {
    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
      Android.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
    }
  }
  guard bound == 0, Android.listen(fd, 4) == 0 else {
    _ = Android.close(fd)
    return -1
  }
  spawnDetached {
    defer { _ = Android.close(fd) }
    var peer = sockaddr()
    var peerLen = socklen_t(MemoryLayout<sockaddr>.size)
    let cfd = Android.accept(fd, &peer, &peerLen)
    guard cfd >= 0 else { return }
    defer { _ = Android.close(cfd) }
    guard let req = readHttpRequest(cfd), let key = req.headers["sec-websocket-key"] else { return }
    let digest = sha1(Array((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").utf8))
    let accept = Data(digest).base64EncodedString()
    let resp =
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: \(accept)\r\nSec-WebSocket-Protocol: chat.v1\r\n\r\n"
    writeAll(cfd, Array(resp.utf8))
    sendWsFrame(cfd, opcode: 0x1, payload: Array("hi-1".utf8))
    if let msg = readWsClientFrame(cfd), msg.opcode == 0x1 {
      let echo = Array("echo:".utf8) + msg.payload
      sendWsFrame(cfd, opcode: 0x1, payload: echo)
    }
    if let closeFrame = readWsClientFrame(cfd), closeFrame.opcode == 0x8 {
      sendWsFrame(cfd, opcode: 0x8, payload: closeFrame.payload)
    }
  }
  return fd
}

final class App {
  private var cached: Table<ProbeLine>?
  private var keptOrders: Table<Order>?
  private var priceFeed: ExactApp.Stream<Price>?
  private var httpServerFd: Int32 = -1
  private var refreshCount: Int = 1
  private var autoPassedCount: Int = 0
  private var reportedStreams = false
  private var reportedRefresh = false
  private var reportedAllDone = false

  func bgRefresh() async throws -> String {
    try await Files.Private.write("bg-log.txt", string: "refresh@\(nowMs())")
    return "bg-refresh-ok"
  }

  func bgProcess() async throws -> String {
    try await Files.Private.write("bg-log.txt", string: "process@\(nowMs())")
    return "bg-process-ok"
  }

  func streamPrice(_ out: ExactApp.Stream<Price>) async throws {
    try await out.send(Price(amount: 10.0, currency: "USD"))
    try await sleep(milliseconds: 5)
    try await out.send(Price(amount: 30.0, currency: "USD"))
    priceFeed = out
  }

  func streamTicks(_ out: EveryStream<Double>) async throws {
    for n in 1...5 {
      try await out.send(Double(n))
    }
    out.close()
  }

  func streamRows(_ out: ExactApp.Stream<Table<Order>>) async throws {
    var b = TableBuilder<Order>(capacity: 2)
    try b.push(Order(price: 10.0, quantity: 1.0, active: true, name: "alpha"))
    try b.push(Order(price: 20.0, quantity: 2.0, active: true, name: "beta"))
    try await out.send(b.finish())
    out.close()
  }

  func streamBytes(_ out: ExactApp.Stream<Bytes>) async throws {
    try await out.send(Bytes("stream-bytes-ok"))
    out.close()
  }

  func streamCount(_ id: String, _ out: EveryStream<Double>) async throws {
    for n in 1...(id.count + 2) {
      try await out.send(Double(n))
    }
  }

  func streamSilent(_ out: ExactApp.Stream<Double>) async throws {}

  func checkStreams(_ summary: String) -> String {
    if summary == "30:USD|5|2|c3RyZWFtLWJ5dGVzLW9r|3,4|true" {
      if !reportedStreams {
        reportedStreams = true
        _ = record("streams", summary, ok: true)
      }
      return "ok"
    }
    return ""
  }

  func readRefresh() -> String {
    if refreshCount >= 2 && !reportedRefresh {
      reportedRefresh = true
      _ = record("refresh", "count=\(refreshCount)", ok: true)
    }
    return "count:\(refreshCount)"
  }

  func reportAllDone(_ autoLen: Double, _ streamsStatus: String, _ refreshStatus: String) -> String
  {
    if Int(autoLen) == 18 && streamsStatus == "ok" && refreshStatus == "count:2" {
      if !reportedAllDone {
        reportedAllDone = true
        let totalPassed = autoPassedCount + 2
        emit("PHONE ALL_DONE OK: \(totalPassed)/20")
      }
      return "done"
    }
    return "running"
  }

  func runAuto(_ directCheck: String) async throws -> Table<ProbeLine> {
    if directCheck.isEmpty {
      return Table<ProbeLine>()
    }
    if let existing = cached {
      return existing
    }
    if httpServerFd < 0 {
      httpServerFd = startLoopbackHttpServer(port: 18423)
    }
    var lines: [ProbeLine] = []
    lines.append(probeTables())
    lines.append(await probeConcurrent())
    lines.append(record("direct", directCheck, ok: !directCheck.hasPrefix("WRONG:")))
    lines.append(probePackage())
    lines.append(probeFramework())
    lines.append(await probeTimers())
    lines.append(await probeLife())
    lines.append(await probeSecret())
    lines.append(await probeEnclave())
    lines.append(await probeFiles())
    lines.append(await probeBackground())
    lines.append(await probeHttpStream())
    lines.append(await probeHttpUpload())
    lines.append(await probeHttpTransfer())
    lines.append(await probeWebSocket())
    lines.append(await probeTcpUdp())
    lines.append(await probePackages())
    lines.append(await probePlatform())

    autoPassedCount = lines.filter { $0.line.contains(" OK: ") }.count

    refreshCount = 2
    if let handle = try? refresher() {
      spawnDetached {
        usleep(10_000)
        handle.refresh("readRefresh")
      }
    }

    let out = try Table(lines)
    cached = out
    return out
  }

  private func probeTables() -> ProbeLine {
    do {
      var b = TableBuilder<Order>(capacity: 4096)
      for i in 0..<4096 {
        try b.push(
          Order(
            price: Double(i % 97),
            quantity: Double(1 + (i % 13)),
            active: i % 3 != 0,
            name: "order-\(i)"
          ))
      }
      let tbl = b.finish()
      var sum = 0.0
      for row in tbl {
        if row.active { sum += row.price * row.quantity }
      }
      let kept = tbl.filter { $0.active && $0.price > 50.0 }.sorted { $0.name < $1.name }
      keptOrders = tbl
      let row0 = keptOrders![0]
      var ed = tbl.edit()
      try ed.set(0, Order(price: 100.0, quantity: 2.0, active: true, name: "edited"))
      let updated = ed.finish()
      let detachedRows: Rows<Order> = try {
        var tmp = TableBuilder<Order>(capacity: 1)
        try tmp.push(Order(price: 7.0, quantity: 3.0, active: true, name: "kept-row"))
        return tmp.finish().rows
      }()
      let ok =
        Int(sum) == 913039 && kept.count == 1288 && row0.name == "order-0"
        && updated[0].name == "edited" && detachedRows[0].name == "kept-row"
      return record(
        "tables",
        "rows=\(tbl.count) sum=\(Int(sum)) kept=\(kept.count) edited=\(updated[0].name) detached=\(detachedRows[0].name)",
        ok: ok
      )
    } catch {
      return record("tables", "\(error)", ok: false)
    }
  }

  private func probeConcurrent() async -> ProbeLine {
    let n = 12
    guard httpServerFd >= 0 else {
      return record("concurrent", "failed to bind 127.0.0.1:18423", ok: false)
    }
    let t0 = ExactInstant.now()
    do {
      let okCount: Int = try await withThrowingTaskGroup(of: Bool.self) { group in
        for i in 0..<n {
          group.addTask {
            let reply = try await HTTP.get("http://127.0.0.1:18423/s/\(i)").send()
            let text = try reply.text()
            return reply.status == 200 && text == "ok"
          }
        }
        var c = 0
        for try await ok in group where ok { c += 1 }
        return c
      }
      let elapsedMs = t0.elapsedMilliseconds
      return record(
        "concurrent",
        "in_flight=\(n) ok=\(okCount)/\(n) elapsed=\(elapsedMs)ms",
        ok: okCount == n
      )
    } catch {
      return record("concurrent", "\(error)", ok: false)
    }
  }

  private func probePackage() -> ProbeLine {
    let text = androidPhoneKitSummary()
    return record("package", text, ok: text == "swift+cxx=611")
  }

  private func probeFramework() -> ProbeLine {
    let pid = Android.getpid()
    let encoded = Data("exact-swift-android".utf8).base64EncodedString()
    let decoded = Data(base64Encoded: encoded).map { String(decoding: $0, as: UTF8.self) } ?? ""
    let locale = Locale(identifier: "de")
    let jaName = locale.localizedString(forLanguageCode: "ja") ?? ""
    let ok = pid > 0 && decoded == "exact-swift-android" && !jaName.isEmpty
    return record("framework", "pid=\(pid) b64=\(decoded) locale_ja=\(jaName)", ok: ok)
  }

  private func probeTimers() async -> ProbeLine {
    do {
      let t0 = ExactInstant.now()
      try await sleep(milliseconds: 10)
      let sleptMs = t0.elapsedMilliseconds
      let iv = interval(milliseconds: 4)
      var ticks = 0
      for try await _ in iv {
        ticks += 1
        if ticks == 2 { break }
      }
      var timedOut = false
      do {
        _ = try await withTimeout(milliseconds: 5) {
          try await sleep(milliseconds: 5000)
          return true
        }
      } catch is ExactTimeoutError {
        timedOut = true
      }
      let r1 = randomBytes(32)
      let r2 = randomBytes(32)
      let now = nowMs()
      let ok = ticks == 2 && timedOut && r1.count == 32 && r1 != r2 && now > 1_600_000_000_000
      return record(
        "timers",
        "sleep=\(sleptMs)ms ticks=\(ticks) timeout=\(timedOut) rand=\(r1 != r2) now=\(now)",
        ok: ok
      )
    } catch {
      return record("timers", "\(error)", ok: false)
    }
  }

  private func probeLife() async -> ProbeLine {
    do {
      let st = Life.state()
      let stream = try Life.events()
      stream.stop()
      let bgNote: String
      do {
        let task = try await Life.beginBackgroundTask(name: "phone-check-flush")
        task.end()
        bgNote = "ok"
      } catch let err as ExactError {
        if err.code == "E_UNSUPPORTED" {
          bgNote = "refused_E_UNSUPPORTED"
        } else {
          throw err
        }
      }
      return record("life", "state=\(st) bgTask=\(bgNote)", ok: true)
    } catch {
      return record("life", "\(error)", ok: false)
    }
  }

  private func probeSecret() async -> ProbeLine {
    do {
      let payload = [UInt8](repeating: 0xA5, count: 80 * 1024)
      let opts = Secrets.Options(accessible: .whenUnlockedThisDeviceOnly)
      try await Secrets.write("phone_secret", bytes: payload, options: opts)
      let got = try await Secrets.read("phone_secret", options: opts)
      try await Secrets.delete("phone_secret", options: opts)
      let gone = try await Secrets.read("phone_secret", options: opts) == nil
      let ok = got == payload && gone
      return record(
        "secret", "bytes=\(got?.count ?? 0) match=\(got == payload) deleted=\(gone)", ok: ok)
    } catch {
      return record("secret", "\(error)", ok: false)
    }
  }

  private func probeEnclave() async -> ProbeLine {
    do {
      let opts = Secrets.Keys.KeyOptions(accessible: .whenUnlockedThisDeviceOnly)
      let k1 = try await Secrets.Keys.make("enclave_key", options: opts)
      let k2 = try await Secrets.Keys.make("peer_key", options: opts)
      let sig = try await Secrets.Keys.sign(
        "enclave_key", data: Array("exact-swift".utf8), options: opts)
      // The system keystore agrees on keys from Android 12 on.
      let agreed: String
      do {
        let s1 = try await Secrets.Keys.agree(
          "enclave_key", peerPublicKey: k2.publicKey, options: opts)
        let s2 = try await Secrets.Keys.agree(
          "peer_key", peerPublicKey: k1.publicKey, options: opts)
        agreed = "\(s1 == s2 && s1.count == 32)"
      } catch let error as ExactError where error.message.contains("API 31") {
        agreed = "needs_android_12"
      }
      try await Secrets.Keys.delete("enclave_key", options: opts)
      try await Secrets.Keys.delete("peer_key", options: opts)
      return record(
        "enclave",
        "hw=\(k1.hardwareBacked) pub=\(k1.publicKey.count)B sig=\(sig.count)B ecdh=\(agreed)",
        ok: k1.publicKey.count == 65 && !sig.isEmpty && agreed != "false"
      )
    } catch {
      return record("enclave", "\(error)", ok: false)
    }
  }

  private func probeFiles() async -> ProbeLine {
    do {
      let dirs = try await Files.dirs()
      let asset = try await Files.assetString("probe.txt").trimmingCharacters(
        in: .whitespacesAndNewlines)
      let path = dirs.data + "/blocking-probe.txt"
      let written: String = try await ExactApp.blocking {
        try "blocking-ok".write(toFile: path, atomically: true, encoding: .utf8)
        return try String(contentsOfFile: path, encoding: .utf8)
      }
      try await Files.Private.write("auto-private.txt", string: "private-ok")
      let priv = try await Files.Private.readString("auto-private.txt") ?? ""
      try await Files.Private.remove("auto-private.txt")

      let watchDir = dirs.temp + "/watch-probe"
      try FileManager.default.createDirectory(atPath: watchDir, withIntermediateDirectories: true)
      let watcher = try await Files.watch(watchDir, recursive: false)
      let touch = watchDir + "/ping-\(nowMs()).txt"
      try await ExactApp.blocking {
        try "ping".write(toFile: touch, atomically: true, encoding: .utf8)
      }
      let sawEvent: Bool =
        (try? await withTimeout(milliseconds: 2000) {
          await watcher.next() != nil
        }) ?? false
      watcher.stop()
      let ok =
        asset == "exact-phone-check-asset-v1" && written == "blocking-ok"
        && priv == "private-ok" && sawEvent
      return record(
        "files",
        "asset=\(asset) blocking=\(written) private=\(priv) watch=\(sawEvent)",
        ok: ok
      )
    } catch {
      return record("files", "\(error)", ok: false)
    }
  }

  private func probeBackground() async -> ProbeLine {
    do {
      let avail = try await Background.availability()
      try await Background.register(
        "refresh",
        spec: Background.TaskSpec.refresh(
          "bgRefresh", earliestMs: 15 * 60 * 1000, requiresNetwork: true)
      )
      try await Background.register(
        "process",
        spec: Background.TaskSpec.processing(
          "bgProcess", earliestMs: 15 * 60 * 1000, requiresPower: true)
      )
      try await Background.request("refresh", spec: Background.RequestSpec(earliestMs: 1))
      return record(
        "background", "lifetime=\(avail.lifetime) reason=\(avail.reason) registered=true", ok: true)
    } catch {
      return record("background", "\(error)", ok: false)
    }
  }

  private func probeHttpStream() async -> ProbeLine {
    do {
      let reply = try await HTTP.get("http://127.0.0.1:18423/stream").open()
      let mode = reply.header("x-mode") ?? ""
      var body = ""
      var chunks = 0
      for try await part in reply {
        chunks += 1
        body += String(decoding: part, as: UTF8.self)
      }
      let ok = reply.status == 200 && mode == "chunked" && body == "alpha-beta-gamma" && chunks >= 1
      return record(
        "http_stream", "status=\(reply.status) mode=\(mode) chunks=\(chunks) body=\(body)", ok: ok)
    } catch {
      return record("http_stream", "\(error)", ok: false)
    }
  }

  private func probeHttpUpload() async -> ProbeLine {
    do {
      let dirs = try await Files.dirs()
      let (tx, body) = HTTP.bodyChannel()
      try spawn {
        try? await tx.send("{\"part\":\"A-")
        try? await tx.send("B\"}")
        tx.close()
      }
      var progressEvents = 0
      let r1 = try await HTTP.post("http://127.0.0.1:18423/stream-up")
        .bodyStream(body)
        .onProgress { _ in progressEvents += 1 }
        .send()
      let t1 = try r1.text()

      let upPath = dirs.data + "/phone-up.txt"
      try await ExactApp.blocking {
        try "{\"v\":123456}".write(toFile: upPath, atomically: true, encoding: .utf8)
      }
      let r2 = try await HTTP.put("http://127.0.0.1:18423/file-up").bodyFile(upPath).send()
      let t2 = try r2.text()

      let r3 = try await HTTP.put("http://127.0.0.1:18423/range-up")
        .bodyFileRange(upPath, start: 5, length: 6)
        .send()
      let t3 = try r3.text()

      let dlPath = dirs.data + "/phone-saved.txt"
      let saved = try await HTTP.get("http://127.0.0.1:18423/download").saveToFile(dlPath)
      let dlText: String = try await ExactApp.blocking {
        try String(contentsOfFile: dlPath, encoding: .utf8)
      }
      let ok =
        r1.status == 201 && t1 == "stream-ok:{\"part\":\"A-B\"}"
        && r2.status == 200 && t2 == "file-ok:{\"v\":123456}"
        && r3.status == 200 && t3 == "range-ok:123456"
        && saved.status == 200 && saved.bytesWritten == 13 && dlText == "saved-payload"
      return record(
        "http_upload",
        "stream=\(r1.status) file=\(t2) range=\(t3) saved=\(saved.bytesWritten)B progress=\(progressEvents)",
        ok: ok
      )
    } catch {
      return record("http_upload", "\(error)", ok: false)
    }
  }

  private func probeHttpTransfer() async -> ProbeLine {
    do {
      let dirs = try await Files.dirs()
      let dest = dirs.data + "/bg-archive.bin"
      let events = try HTTP.transferEvents()
      let info = try await HTTP.backgroundDownload("http://127.0.0.1:18423/archive.bin", to: dest)
        .id("bg-phone-1")
        .start()
      var finalStatus: UInt16 = info.status ?? 0
      var finalBytes: UInt64 = info.bytesDone
      if info.state != .completed {
        let done: (UInt16, UInt64) = try await withTimeout(milliseconds: 20_000) {
          for await ev in events {
            switch ev {
            case .completed(let id, let status, let bytesDone, _, _) where id == "bg-phone-1":
              return (status, bytesDone)
            case .failed(let id, let err) where id == "bg-phone-1":
              throw ExactError.code("E_TRANSFER", err)
            default:
              break
            }
          }
          throw ExactError.code("E_TRANSFER", "transfer stream closed")
        }
        finalStatus = done.0
        finalBytes = done.1
      }
      events.cancel()
      let listed = try await HTTP.backgroundTransfers()
      let hasBg = listed.contains { $0.id == "bg-phone-1" }
      let content: String = try await ExactApp.blocking {
        try String(contentsOfFile: dest, encoding: .utf8)
      }
      let forgot = try await HTTP.forgetBackgroundTransfer("bg-phone-1")
      let ok =
        finalStatus == 200 && finalBytes == 19 && hasBg && content == "archive-bytes-phone"
        && forgot
      return record(
        "http_transfer",
        "id=bg-phone-1 status=\(finalStatus) bytes=\(finalBytes) body=\(content) forgot=\(forgot)",
        ok: ok
      )
    } catch {
      return record("http_transfer", "\(error)", ok: false)
    }
  }

  private func probeWebSocket() async -> ProbeLine {
    do {
      let srv = startLoopbackWsServer(port: 18425)
      guard srv >= 0 else { return record("websocket", "bind failed", ok: false) }
      let sock = try await Socket.connect("ws://127.0.0.1:18425/live")
        .protocol("chat.v1")
        .open()
      let proto = sock.protocol
      let (tx, rx) = sock.split()
      let first: String
      if case .text(let t)? = try await rx.recv() { first = t } else { first = "" }
      try await tx.sendText("ping-from-app")
      let second: String
      if case .text(let t)? = try await rx.recv() { second = t } else { second = "" }
      let closed = try await tx.close(code: 4001, reason: "done")
      let ok =
        proto == "chat.v1" && first == "hi-1" && second == "echo:ping-from-app"
        && closed.code == 4001 && closed.reason == "done" && closed.clean
      return record(
        "websocket",
        "proto=\(proto) first=\(first) second=\(second) close=\(closed.code):\(closed.reason):clean=\(closed.clean)",
        ok: ok
      )
    } catch {
      return record("websocket", "\(error)", ok: false)
    }
  }

  private func probeTcpUdp() async -> ProbeLine {
    do {
      let tcp: String = try await ExactApp.blocking {
        let lfd = Android.socket(AF_INET, Int32(SOCK_STREAM), 0)
        guard lfd >= 0 else { return "socket-fail" }
        var yes: Int32 = 1
        setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        var addr = loopbackSockAddr(0)
        let bound = withUnsafePointer(to: &addr) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.bind(lfd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
          }
        }
        guard bound == 0, Android.listen(lfd, 4) == 0 else {
          _ = Android.close(lfd)
          return "listen-fail"
        }
        var boundAddr = sockaddr_in()
        var boundLen = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &boundAddr) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.getsockname(lfd, $0, &boundLen)
          }
        }
        spawnDetached {
          defer { _ = Android.close(lfd) }
          var peer = sockaddr()
          var peerLen = socklen_t(MemoryLayout<sockaddr>.size)
          let cfd = Android.accept(lfd, &peer, &peerLen)
          guard cfd >= 0 else { return }
          defer { _ = Android.close(cfd) }
          var buf = [UInt8](repeating: 0, count: 64)
          let n = Android.read(cfd, &buf, buf.count)
          if n > 0 {
            let reply = Array("echo:".utf8) + buf[0..<n]
            writeAll(cfd, reply)
          }
        }
        let cfd = Android.socket(AF_INET, Int32(SOCK_STREAM), 0)
        guard cfd >= 0 else { return "cli-fail" }
        defer { _ = Android.close(cfd) }
        let ok = withUnsafePointer(to: &boundAddr) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.connect(cfd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
          }
        }
        guard ok == 0 else { return "connect-fail" }
        writeAll(cfd, Array("hello-tcp".utf8))
        var buf = [UInt8](repeating: 0, count: 64)
        let rn = Android.read(cfd, &buf, buf.count)
        return rn > 0 ? String(decoding: buf[0..<rn], as: UTF8.self) : ""
      }
      let udp: String = try await ExactApp.blocking {
        let srv = Android.socket(AF_INET, Int32(SOCK_DGRAM), 0)
        let cli = Android.socket(AF_INET, Int32(SOCK_DGRAM), 0)
        guard srv >= 0, cli >= 0 else { return "udp-sock-fail" }
        defer {
          _ = Android.close(srv)
          _ = Android.close(cli)
        }
        var sa = loopbackSockAddr(0)
        _ = withUnsafePointer(to: &sa) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.bind(srv, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
          }
        }
        var sl = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &sa) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.getsockname(srv, $0, &sl)
          }
        }
        var ca = loopbackSockAddr(0)
        _ = withUnsafePointer(to: &ca) {
          $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            Android.bind(cli, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
          }
        }
        let msg = Array("hello-udp".utf8)
        _ = msg.withUnsafeBytes { raw in
          withUnsafePointer(to: &sa) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
              Android.sendto(
                cli, raw.baseAddress!, raw.count, 0, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
          }
        }
        var buf = [UInt8](repeating: 0, count: 64)
        var peer = sockaddr()
        var peerLen = socklen_t(MemoryLayout<sockaddr>.size)
        let n = Android.recvfrom(srv, &buf, buf.count, 0, &peer, &peerLen)
        let out = Array("udp:".utf8) + buf[0..<max(0, n)]
        _ = out.withUnsafeBytes { raw in
          Android.sendto(srv, raw.baseAddress!, raw.count, 0, &peer, peerLen)
        }
        let rn = Android.recvfrom(cli, &buf, buf.count, 0, nil, nil)
        return rn > 0 ? String(decoding: buf[0..<rn], as: UTF8.self) : ""
      }
      let ok = tcp == "echo:hello-tcp" && udp == "udp:hello-udp"
      return record("tcp_udp", "tcp=\(tcp) udp=\(udp)", ok: ok)
    } catch {
      return record("tcp_udp", "\(error)", ok: false)
    }
  }

  private func probePackages() async -> ProbeLine {
    do {
      async let infoTask = ExactPackages.Device.getInfo()
      async let netTask = ExactPackages.Device.getNetwork()
      let (info, net) = try await (infoTask, netTask)
      let ok =
        !info.os.isEmpty && !info.arch.isEmpty && info.logicalCpus >= 1.0
        && !net.connection.rawValue.isEmpty
      return record(
        "packages",
        "os=\(info.os) arch=\(info.arch) cpus=\(Int(info.logicalCpus)) net=\(net.connection.rawValue)",
        ok: ok
      )
    } catch {
      return record("packages", "\(error)", ok: false)
    }
  }

  private func probePlatform() async -> ProbeLine {
    do {
      let summary: (Bool, String) = try await Platform.mainThread { handles in
        let isAndroid = handles.kind == .android
        let hasApp = handles.rawAndroidApplication != nil
        let hasAct = handles.rawAndroidActivity != nil
        let hasVm = handles.rawJavaVM != nil
        let ok = isAndroid && hasApp && hasAct && hasVm
        return (ok, "kind=\(handles.kind) app=\(hasApp) act=\(hasAct) vm=\(hasVm)")
      }
      return record("platform", summary.1, ok: summary.0)
    } catch {
      return record("platform", "\(error)", ok: false)
    }
  }
}

let exactApp = exactExport(
  App.self,
  "runAuto",
  "bgRefresh",
  "bgProcess",
  "streamPrice",
  "streamTicks",
  "streamRows",
  "streamBytes",
  "streamCount",
  "streamSilent",
  "checkStreams",
  "readRefresh",
  "reportAllDone",
  direct: "summarizeDirect",
  "pingDirect",
  "greetDirect",
  "checkDirectErr"
)
