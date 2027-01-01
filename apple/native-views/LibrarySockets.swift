import CommonCrypto
import Foundation
import Network
import Security

// Native Network.framework (NWConnection + NWProtocolTLS) RFC 6455 WebSocket pool for compiled
// app code on Apple hosts (LLP 1279 step 5b, P9, P12).
//
// One LibrarySocketsPool belongs to each opened library and closes when that opening closes (P12).
// Using NWConnection directly over TCP/TLS instead of URLSessionWebSocketTask gives:
// - True RFC 6455 close handshakes: flushes queued sends, sends Close, waits for peer Close (with
//   5 s timeout), and returns the peer's code/reason with clean=true only when received.
// - Complete ordered delivery under slow readers: queued messages drain strictly before Close,
//   while pausing NWConnection.receive when credits == 0 applies real TCP flow-control backpressure.
// - Full refused handshake status & headers (401 vs 503) plus classified NWError kinds.
// - No per-host connection cap (hundreds or thousands of simultaneous sockets) and coalesced
//   pipelined writes for high message throughput.

final class LibrarySocketsPool: @unchecked Sendable {
  typealias OnEvent =
    @convention(c) (
      UnsafeMutableRawPointer?, UInt64, UInt8, UInt64, UInt16,
      UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int
    ) -> Void
  typealias Release = @convention(c) (UnsafeMutableRawPointer?) -> Void

  private static let evOpened: UInt8 = 1
  private static let evMessage: UInt8 = 2
  private static let evMessages: UInt8 = 6
  private static let evSent: UInt8 = 3
  private static let evClosed: UInt8 = 4
  private static let evFailed: UInt8 = 5

  private static let wsText: UInt8 = 1
  private static let wsBinary: UInt8 = 2
  private static let wsPing: UInt8 = 3
  private static let wsPong: UInt8 = 4

  private static let errOther: UInt64 = 0
  private static let errTimeout: UInt64 = 1
  private static let errNoConnection: UInt64 = 2
  private static let errNameNotFound: UInt64 = 3
  private static let errTls: UInt64 = 4
  private static let errCancelled: UInt64 = 6
  private static let errHttpStatus: UInt64 = 7
  private static let errInvalidInput: UInt64 = 8
  private static let errProtocol: UInt64 = 9

  private static let wsGuid = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
  private static let maxHandshakeBytes = 64 * 1024
  private static let closeTimeoutSeconds: TimeInterval = 5.0
  private static let connectTimeoutSeconds: TimeInterval = 30.0

  private struct OutItem {
    let seq: UInt64?
    let isClose: Bool
    let data: Data
  }

  private final class Entry {
    let id: UInt64
    let expectedAccept: String
    let requestedProtocols: [String]
    let handshakeBytes: Data
    let connection: NWConnection

    var opened = false
    var terminated = false
    var receiving = false

    // Incoming handshake / frame parse buffer with O(1) cursor.
    var rxBuf = Data()
    var rxOffset = 0

    // Fragment reassembly state.
    var fragKind: UInt8 = 0
    var fragBuf = Data()

    // Decoded messages waiting for reader credits (ring head index).
    var pendingMessages: [(UInt8, Data)] = []
    var pendingHead = 0
    var credits: UInt32 = 0
    var readPending = false

    // Queued outgoing frames flushed in FIFO order (coalesced when pipelined).
    var writeQueue: [OutItem] = []
    var writeHead = 0
    var writing = false

    // RFC 6455 close state.
    var closeQueued = false
    var closeInitiatedByClient = false
    var closeFrameSent = false
    var pendingClose: (code: UInt16, reason: String, clean: Bool)?
    var connectTimer: DispatchWorkItem?
    var closeTimer: DispatchWorkItem?

    init(
      id: UInt64,
      expectedAccept: String,
      requestedProtocols: [String],
      handshakeBytes: Data,
      connection: NWConnection
    ) {
      self.id = id
      self.expectedAccept = expectedAccept
      self.requestedProtocols = requestedProtocols
      self.handshakeBytes = handshakeBytes
      self.connection = connection
    }

    var unreadPendingCount: Int { pendingMessages.count - pendingHead }
  }

  private let queue = DispatchQueue(
    label: "exact.library.sockets", qos: .userInitiated, autoreleaseFrequency: .workItem)
  private let context: UnsafeMutableRawPointer?
  private let onEvent: OnEvent
  private let releaseContext: Release
  private var entries: [UInt64: Entry] = [:]
  private var closed = false
  private var released = false

  init(
    context: UnsafeMutableRawPointer?,
    onEvent: @escaping OnEvent,
    release: @escaping Release
  ) {
    self.context = context
    self.onEvent = onEvent
    self.releaseContext = release
  }

  func connect(id: UInt64, spec: UnsafeBufferPointer<UInt8>) {
    guard let parsed = decodeConnectSpec(spec) else {
      emitFailed(
        id: id, kind: Self.errInvalidInput, status: 0, message: "malformed WebSocket connect spec",
        headers: [])
      return
    }
    queue.async { [weak self] in
      self?.startConnect(id: id, parsed: parsed)
    }
  }

  private func startConnect(
    id: UInt64,
    parsed: (url: String, headers: [(String, String)], protocols: [String])
  ) {
    guard !closed else { return }
    guard let target = parseWsURL(parsed.url) else {
      emitFailed(
        id: id, kind: Self.errInvalidInput, status: 0,
        message: "invalid WebSocket URL: \(parsed.url)", headers: [])
      return
    }

    let keyBytes = randomBytes(16)
    let wsKey = keyBytes.base64EncodedString()
    let expectedAccept = computeAcceptKey(wsKey)

    let hostHeader: String
    if (target.isTLS && target.port == 443) || (!target.isTLS && target.port == 80) {
      hostHeader = target.hostForHeader
    } else {
      hostHeader = "\(target.hostForHeader):\(target.port)"
    }
    var reqText =
      "GET \(target.pathAndQuery) HTTP/1.1\r\n"
      + "Host: \(hostHeader)\r\n"
      + "Upgrade: websocket\r\n"
      + "Connection: Upgrade\r\n"
      + "Sec-WebSocket-Key: \(wsKey)\r\n"
      + "Sec-WebSocket-Version: 13\r\n"
    if !parsed.protocols.isEmpty {
      reqText += "Sec-WebSocket-Protocol: \(parsed.protocols.joined(separator: ", "))\r\n"
    }
    for (k, v) in parsed.headers {
      let lower = k.lowercased()
      if lower == "host" || lower == "upgrade" || lower == "connection"
        || lower == "sec-websocket-key" || lower == "sec-websocket-version"
        || lower == "sec-websocket-protocol"
      {
        continue
      }
      reqText += "\(k): \(v)\r\n"
    }
    reqText += "\r\n"

    let tcpOptions = NWProtocolTCP.Options()
    tcpOptions.noDelay = true
    tcpOptions.connectionTimeout = Int(Self.connectTimeoutSeconds)

    let params: NWParameters
    if target.isTLS {
      let tlsOptions = NWProtocolTLS.Options()
      target.host.withCString { cHost in
        sec_protocol_options_set_tls_server_name(tlsOptions.securityProtocolOptions, cHost)
      }
      #if EXACT_BENCH_CA
        if let caPath = ProcessInfo.processInfo.environment["EXACT_BENCH_CA_DER"],
          let caData = try? Data(contentsOf: URL(fileURLWithPath: caPath)),
          let cert = SecCertificateCreateWithData(nil, caData as CFData)
        {
          sec_protocol_options_set_verify_block(
            tlsOptions.securityProtocolOptions,
            { _, secTrust, complete in
              let trust = sec_trust_copy_ref(secTrust).takeRetainedValue()
              SecTrustSetAnchorCertificates(trust, [cert] as CFArray)
              SecTrustSetAnchorCertificatesOnly(trust, true)
              complete(SecTrustEvaluateWithError(trust, nil))
            }, queue)
        }
      #endif
      params = NWParameters(tls: tlsOptions, tcp: tcpOptions)
    } else {
      params = NWParameters(tls: nil, tcp: tcpOptions)
    }

    if #available(macOS 14.0, iOS 17.0, watchOS 10.0, *) {
      if let proxy = systemConnectProxy(forHost: target.host, isTLS: target.isTLS) {
        let privacy = NWParameters.PrivacyContext(description: "exact-ws-proxy")
        privacy.proxyConfigurations = [proxy]
        params.setPrivacyContext(privacy)
      }
    }

    guard let nwPort = NWEndpoint.Port(rawValue: target.port) else {
      emitFailed(
        id: id, kind: Self.errInvalidInput, status: 0, message: "invalid WebSocket port",
        headers: [])
      return
    }
    let conn = NWConnection(host: NWEndpoint.Host(target.host), port: nwPort, using: params)
    let entry = Entry(
      id: id,
      expectedAccept: expectedAccept,
      requestedProtocols: parsed.protocols,
      handshakeBytes: Data(reqText.utf8),
      connection: conn)
    entries[id] = entry

    let timer = DispatchWorkItem { [weak self, weak entry] in
      guard let self, let entry, !entry.terminated, !entry.opened else { return }
      self.failEntry(
        entry, kind: Self.errTimeout, status: 0, message: "WebSocket connect timed out", headers: []
      )
    }
    entry.connectTimer = timer
    queue.asyncAfter(deadline: .now() + Self.connectTimeoutSeconds, execute: timer)

    conn.stateUpdateHandler = { [weak self, weak entry] state in
      guard let self, let entry, !entry.terminated, !self.closed else { return }
      switch state {
      case .ready:
        self.sendHandshake(entry)
      case .waiting(let err):
        if !entry.opened && Self.isImmediateConnectFailure(err) {
          self.failEntry(
            entry, kind: Self.classifyNWError(err), status: 0,
            message: err.localizedDescription, headers: [])
        }
      case .failed(let err):
        self.handleTransportError(entry, err)
      default:
        break
      }
    }
    conn.start(queue: queue)
  }

  private func sendHandshake(_ entry: Entry) {
    entry.connection.send(
      content: entry.handshakeBytes,
      completion: .contentProcessed { [weak self, weak entry] err in
        guard let self, let entry, !entry.terminated, !self.closed else { return }
        if let err {
          self.handleTransportError(entry, err)
        }
      })
    maybeReceive(entry)
  }

  func send(id: UInt64, seq: UInt64, kind: UInt8, payload: UnsafeBufferPointer<UInt8>) {
    let data =
      payload.count > 0 && payload.baseAddress != nil
      ? Data(bytes: payload.baseAddress!, count: payload.count)
      : Data()
    queue.async { [weak self] in
      guard let self else { return }
      guard let entry = self.entries[id], !entry.terminated, !self.closed, !entry.closeQueued else {
        self.emitSent(id: id, seq: seq, ok: false, reason: "WebSocket is closed")
        return
      }
      let opcode: UInt8
      switch kind {
      case Self.wsText: opcode = 0x1
      case Self.wsBinary: opcode = 0x2
      case Self.wsPing: opcode = 0x9
      case Self.wsPong: opcode = 0xA
      default:
        self.emitSent(
          id: id, seq: seq, ok: false, reason: "unsupported WebSocket send kind \(kind)")
        return
      }
      if (opcode == 0x9 || opcode == 0xA) && data.count > 125 {
        self.emitSent(
          id: id, seq: seq, ok: false, reason: "control frame payload exceeds 125 bytes")
        return
      }
      let frame = encodeClientFrame(opcode: opcode, payload: data)
      entry.writeQueue.append(OutItem(seq: seq, isClose: false, data: frame))
      self.flushWrites(entry)
    }
  }

  func read(id: UInt64, credits: UInt32) {
    queue.async { [weak self] in
      guard let self, let entry = self.entries[id], !entry.terminated, !self.closed else { return }
      if credits == 0 {
        entry.readPending = true
      } else {
        entry.credits = UInt32(clamping: UInt64(entry.credits) + UInt64(credits))
      }
      self.deliverMessages(entry)
      self.maybeReceive(entry)
    }
  }

  func closeSocket(id: UInt64, code: UInt16, reasonBuf: UnsafeBufferPointer<UInt8>) {
    let reason =
      reasonBuf.count > 0 && reasonBuf.baseAddress != nil
      ? String(decoding: reasonBuf, as: UTF8.self)
      : ""
    queue.async { [weak self] in
      guard let self, let entry = self.entries[id], !entry.terminated, !self.closed else { return }
      if !entry.opened {
        self.closeEntry(entry, code: 1006, reason: "closed before handshake finished", clean: false)
        return
      }
      // The app reads no more, so what it has not read does not hold back the close.
      entry.pendingMessages.removeAll()
      entry.pendingHead = 0
      if entry.pendingClose != nil {
        self.deliverMessages(entry)
        return
      }
      if entry.closeQueued {
        return
      }
      entry.closeQueued = true
      entry.closeInitiatedByClient = true
      let payload = encodeClosePayload(code: code, reason: reason)
      let frame = encodeClientFrame(opcode: 0x8, payload: payload)
      entry.writeQueue.append(OutItem(seq: nil, isClose: true, data: frame))
      self.flushWrites(entry)
      self.maybeReceive(entry)
    }
  }

  func dropSocket(id: UInt64) {
    queue.async { [weak self] in
      guard let self, let entry = self.entries.removeValue(forKey: id) else { return }
      self.terminateSilently(entry)
    }
  }

  func closePool() {
    queue.async { [weak self] in
      guard let self, !self.closed else { return }
      self.closed = true
      let all = Array(self.entries.values)
      self.entries.removeAll()
      for entry in all {
        self.terminateSilently(entry)
      }
      if !self.released {
        self.released = true
        self.releaseContext(self.context)
      }
    }
  }

  private func terminateSilently(_ entry: Entry) {
    entry.terminated = true
    entry.connectTimer?.cancel()
    entry.connectTimer = nil
    entry.closeTimer?.cancel()
    entry.closeTimer = nil
    entry.connection.stateUpdateHandler = nil
    entry.connection.cancel()
  }

  private func flushWrites(_ entry: Entry) {
    guard !entry.terminated, !closed, entry.opened, !entry.writing else { return }
    guard entry.writeHead < entry.writeQueue.count else {
      if !entry.writeQueue.isEmpty {
        entry.writeQueue.removeAll(keepingCapacity: true)
        entry.writeHead = 0
      }
      return
    }

    let start = entry.writeHead
    let end = entry.writeQueue.count
    entry.writeHead = end
    var batchSeqs: [UInt64] = []
    var containsClose = false
    let wireData: Data
    if end - start == 1 {
      let item = entry.writeQueue[start]
      if let seq = item.seq { batchSeqs.append(seq) }
      containsClose = item.isClose
      wireData = item.data
    } else {
      var total = 0
      for i in start..<end {
        total += entry.writeQueue[i].data.count
        if let seq = entry.writeQueue[i].seq { batchSeqs.append(seq) }
        if entry.writeQueue[i].isClose { containsClose = true }
      }
      var merged = Data(capacity: total)
      for i in start..<end {
        merged.append(entry.writeQueue[i].data)
      }
      wireData = merged
    }
    entry.writeQueue.removeAll(keepingCapacity: true)
    entry.writeHead = 0
    entry.writing = true

    entry.connection.send(
      content: wireData,
      completion: .contentProcessed { [weak self, weak entry] err in
        guard let self, let entry, !entry.terminated, !self.closed else { return }
        entry.writing = false
        if let err {
          let msg = err.localizedDescription
          for seq in batchSeqs {
            self.emitSent(id: entry.id, seq: seq, ok: false, reason: msg)
          }
          self.handleTransportError(entry, err)
          return
        }
        for seq in batchSeqs {
          self.emitSent(id: entry.id, seq: seq, ok: true, reason: "")
        }
        if containsClose {
          entry.closeFrameSent = true
          if let pc = entry.pendingClose {
            // Peer already sent Close and we just finished echoing our Close frame.
            if entry.unreadPendingCount == 0 {
              self.closeEntry(entry, code: pc.code, reason: pc.reason, clean: pc.clean)
              return
            }
          } else if entry.closeInitiatedByClient && entry.closeTimer == nil {
            let timer = DispatchWorkItem { [weak self, weak entry] in
              guard let self, let entry, !entry.terminated else { return }
              self.closeEntry(
                entry, code: 1006, reason: "close handshake timed out", clean: false)
            }
            entry.closeTimer = timer
            self.queue.asyncAfter(deadline: .now() + Self.closeTimeoutSeconds, execute: timer)
            self.maybeReceive(entry)
          }
        }
        self.flushWrites(entry)
      })
  }

  private func maybeReceive(_ entry: Entry) {
    guard !entry.terminated, !closed, !entry.receiving, entry.pendingClose == nil else { return }
    if entry.opened && !entry.closeInitiatedByClient && entry.credits == 0 && !entry.readPending {
      return
    }
    entry.receiving = true
    entry.connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) {
      [weak self, weak entry] content, _, isComplete, err in
      guard let self, let entry, !entry.terminated, !self.closed else { return }
      entry.receiving = false
      if let content, !content.isEmpty {
        entry.rxBuf.append(content)
        if !entry.opened {
          self.parseHandshake(entry)
        }
        if entry.opened && !entry.terminated && entry.pendingClose == nil {
          self.parseFrames(entry)
        }
      }
      if entry.terminated {
        return
      }
      if let err {
        self.handleTransportError(entry, err)
        return
      }
      if isComplete {
        if !entry.opened {
          self.failEntry(
            entry, kind: Self.errNoConnection, status: 0,
            message: "peer closed connection during WebSocket handshake", headers: [])
        } else if entry.pendingClose == nil {
          entry.pendingClose = (1006, "connection closed without close frame", false)
          self.deliverMessages(entry)
        }
        return
      }
      self.maybeReceive(entry)
    }
  }

  private func parseHandshake(_ entry: Entry) {
    let slice = entry.rxBuf[entry.rxOffset...]
    let end = slice.range(of: Data([0x0D, 0x0A, 0x0D, 0x0A]))
    if (end?.upperBound ?? slice.endIndex) - slice.startIndex > Self.maxHandshakeBytes {
      failEntry(
        entry, kind: Self.errProtocol, status: 0, message: "WebSocket handshake header too large",
        headers: [])
      return
    }
    guard let range = end else { return }
    let headData = entry.rxBuf[entry.rxOffset..<range.lowerBound]
    entry.rxOffset = range.upperBound
    compactRx(entry)

    guard let headStr = String(data: headData, encoding: .utf8) else {
      failEntry(
        entry, kind: Self.errProtocol, status: 0, message: "invalid UTF-8 in handshake response",
        headers: [])
      return
    }
    let lines = headStr.components(separatedBy: "\r\n")
    guard let statusLine = lines.first else {
      failEntry(
        entry, kind: Self.errProtocol, status: 0, message: "empty handshake response", headers: [])
      return
    }
    let parts = statusLine.split(separator: " ", maxSplits: 2, omittingEmptySubsequences: true)
    guard parts.count >= 2, parts[0].hasPrefix("HTTP/"), let status = UInt16(parts[1]) else {
      failEntry(
        entry, kind: Self.errProtocol, status: 0,
        message: "malformed HTTP status line: \(statusLine)", headers: [])
      return
    }
    var headers: [(String, String)] = []
    for line in lines.dropFirst() {
      guard let colon = line.firstIndex(of: ":") else { continue }
      let name = String(line[..<colon]).trimmingCharacters(in: .whitespaces)
      let value = String(line[line.index(after: colon)...]).trimmingCharacters(in: .whitespaces)
      headers.append((name, value))
    }

    if status != 101 {
      failEntry(
        entry, kind: Self.errHttpStatus, status: status,
        message: "WebSocket handshake rejected with HTTP \(status)", headers: headers)
      return
    }

    let headerVal: (String) -> String? = { target in
      headers.first { $0.0.caseInsensitiveCompare(target) == .orderedSame }?.1
    }
    let upgradeOk = headerVal("Upgrade")?.lowercased() == "websocket"
    let connOk =
      headerVal("Connection")?.lowercased().split(separator: ",").contains {
        $0.trimmingCharacters(in: .whitespaces) == "upgrade"
      } ?? false
    let acceptOk = headerVal("Sec-WebSocket-Accept") == entry.expectedAccept
    guard upgradeOk && connOk && acceptOk else {
      failEntry(
        entry, kind: Self.errProtocol, status: 0,
        message: "invalid WebSocket upgrade response headers", headers: [])
      return
    }

    let negotiatedProto = headerVal("Sec-WebSocket-Protocol") ?? ""
    if !negotiatedProto.isEmpty && !entry.requestedProtocols.isEmpty
      && !entry.requestedProtocols.contains(negotiatedProto)
    {
      failEntry(
        entry, kind: Self.errProtocol, status: 0,
        message: "server selected unrequested subprotocol '\(negotiatedProto)'", headers: [])
      return
    }

    entry.opened = true
    entry.connectTimer?.cancel()
    entry.connectTimer = nil
    emitOpened(id: entry.id, protocolName: negotiatedProto, headers: headers)
    flushWrites(entry)
  }

  private func parseFrames(_ entry: Entry) {
    while !entry.terminated && entry.pendingClose == nil {
      let avail = entry.rxBuf.count - entry.rxOffset
      guard avail >= 2 else { break }

      let b0 = entry.rxBuf[entry.rxOffset]
      let b1 = entry.rxBuf[entry.rxOffset + 1]
      let fin = (b0 & 0x80) != 0
      let rsv = b0 & 0x70
      let opcode = b0 & 0x0F
      let masked = (b1 & 0x80) != 0
      let len7 = UInt64(b1 & 0x7F)

      if rsv != 0 || masked {
        protocolClose(entry, code: 1002, reason: "invalid WebSocket frame header")
        return
      }
      var pos = entry.rxOffset + 2
      let payloadLen: Int
      if len7 <= 125 {
        payloadLen = Int(len7)
      } else if len7 == 126 {
        guard entry.rxBuf.count - pos >= 2 else { break }
        let v = (UInt16(entry.rxBuf[pos]) << 8) | UInt16(entry.rxBuf[pos + 1])
        pos += 2
        payloadLen = Int(v)
      } else {
        guard entry.rxBuf.count - pos >= 8 else { break }
        var v: UInt64 = 0
        for i in 0..<8 {
          v = (v << 8) | UInt64(entry.rxBuf[pos + i])
        }
        if (v & (1 << 63)) != 0 || v > UInt64(Int.max) {
          protocolClose(entry, code: 1002, reason: "invalid 64-bit WebSocket frame length")
          return
        }
        pos += 8
        payloadLen = Int(v)
      }
      guard entry.rxBuf.count - pos >= payloadLen else { break }
      let payload =
        payloadLen == 0 ? Data() : Data(entry.rxBuf[pos..<(pos + payloadLen)])
      entry.rxOffset = pos + payloadLen

      let isControl = (opcode & 0x08) != 0
      if isControl {
        if !fin || payloadLen > 125 {
          protocolClose(entry, code: 1002, reason: "invalid WebSocket control frame")
          return
        }
        switch opcode {
        case 0x8:  // Close
          let decoded = decodeClosePayload(payload)
          guard let (code, reason) = decoded else {
            protocolClose(entry, code: 1002, reason: "invalid close payload")
            return
          }
          entry.pendingClose = (code, reason, true)
          if !entry.closeQueued {
            entry.closeQueued = true
            let replyCode: UInt16 = code == 1005 ? 1000 : code
            let echoFrame = encodeClientFrame(
              opcode: 0x8, payload: encodeClosePayload(code: replyCode, reason: ""))
            entry.writeQueue.append(OutItem(seq: nil, isClose: true, data: echoFrame))
            flushWrites(entry)
          }
          compactRx(entry)
          deliverMessages(entry)
          return
        case 0x9:  // Ping -> auto Pong
          if !entry.closeQueued {
            let pong = encodeClientFrame(opcode: 0xA, payload: payload)
            entry.writeQueue.append(OutItem(seq: nil, isClose: false, data: pong))
            flushWrites(entry)
          }
        case 0xA:  // Pong
          break
        default:
          protocolClose(entry, code: 1002, reason: "unknown WebSocket control opcode \(opcode)")
          return
        }
        continue
      }

      switch opcode {
      case 0x1, 0x2:
        if entry.fragKind != 0 {
          protocolClose(entry, code: 1002, reason: "unexpected new data frame inside fragment")
          return
        }
        let kind: UInt8 = opcode == 0x1 ? Self.wsText : Self.wsBinary
        if fin {
          if kind == Self.wsText && !isValidUTF8(payload) {
            protocolClose(entry, code: 1007, reason: "invalid UTF-8 in text frame")
            return
          }
          if !entry.closeInitiatedByClient { entry.pendingMessages.append((kind, payload)) }
        } else {
          entry.fragKind = kind
          entry.fragBuf = payload
        }
      case 0x0:
        if entry.fragKind == 0 {
          protocolClose(entry, code: 1002, reason: "unexpected continuation frame")
          return
        }
        entry.fragBuf.append(payload)
        if fin {
          let kind = entry.fragKind
          let full = entry.fragBuf
          entry.fragKind = 0
          entry.fragBuf = Data()
          if kind == Self.wsText && !isValidUTF8(full) {
            protocolClose(entry, code: 1007, reason: "invalid UTF-8 in text message")
            return
          }
          if !entry.closeInitiatedByClient { entry.pendingMessages.append((kind, full)) }
        }
      default:
        protocolClose(entry, code: 1002, reason: "unknown WebSocket data opcode \(opcode)")
        return
      }
    }
    compactRx(entry)
    deliverMessages(entry)
  }

  private func compactRx(_ entry: Entry) {
    if entry.rxOffset == 0 { return }
    if entry.rxOffset >= entry.rxBuf.count {
      entry.rxBuf.removeAll(keepingCapacity: entry.rxBuf.count <= 128 * 1024)
      entry.rxOffset = 0
    } else if entry.rxOffset >= 64 * 1024 {
      entry.rxBuf = Data(entry.rxBuf[entry.rxOffset...])
      entry.rxOffset = 0
    }
  }

  private func deliverMessages(_ entry: Entry) {
    if !entry.terminated && entry.readPending && entry.unreadPendingCount > 0 {
      entry.readPending = false
      let pending = entry.pendingMessages[entry.pendingHead...]
      let (kind, first) = pending[pending.startIndex]
      // Only the first message can span earlier reads and exceed a packed length.
      if pending.count == 1 || first.count > UInt32.max {
        entry.pendingHead += 1
        emitMessage(id: entry.id, kind: kind, data: first)
      } else {
        var bytes = Data()
        for (kind, data) in pending {
          bytes.append(kind)
          var length = UInt32(data.count).littleEndian
          withUnsafeBytes(of: &length) { bytes.append(contentsOf: $0) }
          bytes.append(data)
        }
        entry.pendingHead = entry.pendingMessages.count
        emitMessage(id: entry.id, kind: 0, data: bytes, event: Self.evMessages)
      }
    }
    while !entry.terminated && entry.credits > 0 && entry.pendingHead < entry.pendingMessages.count
    {
      let (kind, data) = entry.pendingMessages[entry.pendingHead]
      entry.pendingHead += 1
      entry.credits -= 1
      emitMessage(id: entry.id, kind: kind, data: data)
    }
    if entry.pendingHead >= entry.pendingMessages.count {
      entry.pendingMessages.removeAll(keepingCapacity: true)
      entry.pendingHead = 0
    } else if entry.pendingHead >= 64 {
      entry.pendingMessages.removeFirst(entry.pendingHead)
      entry.pendingHead = 0
    }
    if !entry.terminated && entry.unreadPendingCount == 0, let pc = entry.pendingClose {
      // Wait for echoed Close to flush if we just sent it, otherwise close right away.
      if !pc.clean || entry.closeFrameSent || !entry.writing {
        closeEntry(entry, code: pc.code, reason: pc.reason, clean: pc.clean)
      }
    }
  }

  private func protocolClose(_ entry: Entry, code: UInt16, reason: String) {
    deliverMessages(entry)
    if !entry.closeQueued {
      entry.closeQueued = true
      let frame = encodeClientFrame(
        opcode: 0x8, payload: encodeClosePayload(code: code, reason: reason))
      entry.connection.send(content: frame, completion: .idempotent)
    }
    // The messages before the faulty frame are still to be read.
    if entry.unreadPendingCount > 0 {
      entry.pendingClose = (code, reason, false)
    } else {
      closeEntry(entry, code: code, reason: reason, clean: false)
    }
  }

  private func handleTransportError(_ entry: Entry, _ err: NWError) {
    if !entry.opened {
      failEntry(
        entry, kind: Self.classifyNWError(err), status: 0, message: err.localizedDescription,
        headers: [])
    } else if entry.pendingClose == nil {
      entry.pendingClose = (1006, err.localizedDescription, false)
      deliverMessages(entry)
    } else if entry.unreadPendingCount == 0 {
      let pc = entry.pendingClose!
      closeEntry(entry, code: pc.code, reason: pc.reason, clean: pc.clean)
    }
  }

  private func closeEntry(_ entry: Entry, code: UInt16, reason: String, clean: Bool) {
    guard !entry.terminated else { return }
    entries.removeValue(forKey: entry.id)
    terminateSilently(entry)
    emitClosed(id: entry.id, code: code, reason: reason, clean: clean)
  }

  private func failEntry(
    _ entry: Entry, kind: UInt64, status: UInt16, message: String, headers: [(String, String)]
  ) {
    guard !entry.terminated else { return }
    entries.removeValue(forKey: entry.id)
    terminateSilently(entry)
    emitFailed(id: entry.id, kind: kind, status: status, message: message, headers: headers)
  }

  private static func isImmediateConnectFailure(_ err: NWError) -> Bool {
    switch err {
    case .dns, .tls:
      return true
    case .posix(let code):
      switch code {
      case .ECONNREFUSED, .ENETUNREACH, .EHOSTUNREACH, .ENETDOWN, .ECONNRESET, .ECONNABORTED,
        .ETIMEDOUT:
        return true
      default:
        return false
      }
    default:
      return false
    }
  }

  private static func classifyNWError(_ err: NWError) -> UInt64 {
    switch err {
    case .dns:
      return errNameNotFound
    case .tls:
      return errTls
    case .posix(let code):
      switch code {
      case .ETIMEDOUT:
        return errTimeout
      case .ECONNREFUSED, .ENETUNREACH, .EHOSTUNREACH, .ENETDOWN, .ECONNRESET, .ECONNABORTED,
        .EPIPE, .ENOTCONN:
        return errNoConnection
      case .ECANCELED:
        return errCancelled
      default:
        return errOther
      }
    default:
      return errOther
    }
  }

  // MARK: - Event helpers

  private func emitOpened(id: UInt64, protocolName: String, headers: [(String, String)]) {
    let protoBytes = Array(protocolName.utf8)
    let encodedHeaders = encodeWsHeaderList(headers)
    protoBytes.withUnsafeBufferPointer { pBuf in
      encodedHeaders.withUnsafeBufferPointer { hBuf in
        onEvent(
          context, id, Self.evOpened, 0, 0,
          pBuf.baseAddress, pBuf.count,
          hBuf.baseAddress, hBuf.count)
      }
    }
  }

  private func emitMessage(id: UInt64, kind: UInt8, data: Data, event: UInt8 = evMessage) {
    data.withUnsafeBytes { raw in
      onEvent(
        context, id, event, UInt64(kind), 0,
        raw.bindMemory(to: UInt8.self).baseAddress, raw.count, nil, 0)
    }
  }

  private func emitSent(id: UInt64, seq: UInt64, ok: Bool, reason: String) {
    let bytes = Array(reason.utf8)
    bytes.withUnsafeBufferPointer { buf in
      onEvent(context, id, Self.evSent, seq, ok ? 1 : 0, buf.baseAddress, buf.count, nil, 0)
    }
  }

  private func emitClosed(id: UInt64, code: UInt16, reason: String, clean: Bool) {
    let bytes = Array(reason.utf8)
    bytes.withUnsafeBufferPointer { buf in
      onEvent(
        context, id, Self.evClosed, clean ? 1 : 0, code, buf.baseAddress, buf.count, nil, 0)
    }
  }

  private func emitFailed(
    id: UInt64, kind: UInt64, status: UInt16, message: String, headers: [(String, String)]
  ) {
    let msgBytes = Array(message.utf8)
    let hdrBytes = headers.isEmpty ? [UInt8]() : encodeWsHeaderList(headers)
    msgBytes.withUnsafeBufferPointer { mBuf in
      hdrBytes.withUnsafeBufferPointer { hBuf in
        onEvent(
          context, id, Self.evFailed, kind, status,
          mBuf.baseAddress, mBuf.count,
          hBuf.baseAddress, hBuf.count)
      }
    }
  }
}

// MARK: - RFC 6455 & URL helpers

private struct ParsedWsURL {
  let isTLS: Bool
  let host: String
  let hostForHeader: String
  let port: UInt16
  let pathAndQuery: String
}

private func parseWsURL(_ raw: String) -> ParsedWsURL? {
  guard let schemeRange = raw.range(of: "://") else { return nil }
  let scheme = raw[..<schemeRange.lowerBound].lowercased()
  let isTLS: Bool
  if scheme == "wss" {
    isTLS = true
  } else if scheme == "ws" {
    isTLS = false
  } else {
    return nil
  }
  let rest = raw[schemeRange.upperBound...]
  let pathStart = rest.firstIndex { $0 == "/" || $0 == "?" } ?? rest.endIndex
  let authority = String(rest[..<pathStart])
  guard !authority.isEmpty else { return nil }
  var pathAndQuery = pathStart < rest.endIndex ? String(rest[pathStart...]) : "/"
  if pathAndQuery.hasPrefix("?") {
    pathAndQuery = "/" + pathAndQuery
  }
  if let hash = pathAndQuery.firstIndex(of: "#") {
    pathAndQuery = String(pathAndQuery[..<hash])
  }

  let host: String
  let hostForHeader: String
  let port: UInt16
  let defaultPort: UInt16 = isTLS ? 443 : 80
  if authority.hasPrefix("[") {
    guard let closeBracket = authority.firstIndex(of: "]") else { return nil }
    host = String(authority[authority.index(after: authority.startIndex)..<closeBracket])
    hostForHeader = "[\(host)]"
    let after = authority[authority.index(after: closeBracket)...]
    if after.isEmpty {
      port = defaultPort
    } else if after.hasPrefix(":"), let p = UInt16(after.dropFirst()), p > 0 {
      port = p
    } else {
      return nil
    }
  } else if let colon = authority.lastIndex(of: ":") {
    host = String(authority[..<colon])
    hostForHeader = host
    guard let p = UInt16(authority[authority.index(after: colon)...]), p > 0 else { return nil }
    port = p
  } else {
    host = authority
    hostForHeader = host
    port = defaultPort
  }
  guard !host.isEmpty else { return nil }
  return ParsedWsURL(
    isTLS: isTLS, host: host, hostForHeader: hostForHeader, port: port, pathAndQuery: pathAndQuery)
}

@available(macOS 14.0, iOS 17.0, watchOS 10.0, *)
private func systemConnectProxy(forHost host: String, isTLS: Bool) -> ProxyConfiguration? {
  let lowerHost = host.lowercased()
  if lowerHost == "localhost" || lowerHost == "127.0.0.1" || lowerHost == "::1" {
    return nil
  }
  #if os(watchOS)
    // watchOS does not expose CFNetwork's system proxy dictionary.
    return nil
  #else
    guard let dict = CFNetworkCopySystemProxySettings()?.takeRetainedValue() as? [String: Any]
    else {
      return nil
    }
    if let exceptions = dict["ExceptionsList"] as? [String] {
      for pat in exceptions {
        let p = pat.lowercased()
        if p == lowerHost || (p.hasPrefix("*.") && lowerHost.hasSuffix(String(p.dropFirst()))) {
          return nil
        }
      }
    }
    let enabledKey = isTLS ? "HTTPSEnable" : "HTTPEnable"
    let hostKey = isTLS ? "HTTPSProxy" : "HTTPProxy"
    let portKey = isTLS ? "HTTPSPort" : "HTTPPort"
    guard (dict[enabledKey] as? NSNumber)?.intValue == 1,
      let pHost = dict[hostKey] as? String, !pHost.isEmpty,
      let pPortNum = (dict[portKey] as? NSNumber)?.uint16Value,
      let pPort = NWEndpoint.Port(rawValue: pPortNum)
    else {
      return nil
    }
    return ProxyConfiguration(
      httpCONNECTProxy: .hostPort(host: NWEndpoint.Host(pHost), port: pPort))
  #endif
}

private func randomBytes(_ count: Int) -> Data {
  var buf = [UInt8](repeating: 0, count: count)
  _ = SecRandomCopyBytes(kSecRandomDefault, count, &buf)
  return Data(buf)
}

private func computeAcceptKey(_ key: String) -> String {
  let combined = Array((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").utf8)
  var digest = [UInt8](repeating: 0, count: Int(CC_SHA1_DIGEST_LENGTH))
  combined.withUnsafeBytes { raw in
    _ = CC_SHA1(raw.baseAddress, CC_LONG(combined.count), &digest)
  }
  return Data(digest).base64EncodedString()
}

private func isValidUTF8(_ data: Data) -> Bool {
  data.isEmpty || String(data: data, encoding: .utf8) != nil
}

private func isValidCloseCode(_ code: UInt16) -> Bool {
  switch code {
  case 1000...1003, 1007...1011, 3000...4999:
    return true
  default:
    return false
  }
}

private func encodeClosePayload(code: UInt16, reason: String) -> Data {
  if code == 1005 { return Data() }
  var out = Data(capacity: 2 + reason.utf8.count)
  out.append(UInt8(code >> 8))
  out.append(UInt8(code & 0xFF))
  var reasonBytes = Array(reason.utf8)
  if reasonBytes.count > 123 {
    reasonBytes = Array(reasonBytes.prefix(123))
    while !reasonBytes.isEmpty && String(bytes: reasonBytes, encoding: .utf8) == nil {
      reasonBytes.removeLast()
    }
  }
  out.append(contentsOf: reasonBytes)
  return out
}

private func decodeClosePayload(_ data: Data) -> (UInt16, String)? {
  if data.isEmpty {
    return (1005, "")
  }
  guard data.count >= 2 else { return nil }
  let code = (UInt16(data[data.startIndex]) << 8) | UInt16(data[data.startIndex + 1])
  guard isValidCloseCode(code) else { return nil }
  let reasonSlice = data.dropFirst(2)
  guard let reason = String(data: reasonSlice, encoding: .utf8) else { return nil }
  return (code, reason)
}

private func encodeClientFrame(opcode: UInt8, payload: Data) -> Data {
  let len = payload.count
  let hdrLen = 2 + (len <= 125 ? 0 : (len <= 65535 ? 2 : 8)) + 4
  var out = Data(count: hdrLen + len)
  let maskWord = arc4random()
  let m0 = UInt8(truncatingIfNeeded: maskWord)
  let m1 = UInt8(truncatingIfNeeded: maskWord >> 8)
  let m2 = UInt8(truncatingIfNeeded: maskWord >> 16)
  let m3 = UInt8(truncatingIfNeeded: maskWord >> 24)

  out.withUnsafeMutableBytes { dstRaw in
    let dst = dstRaw.bindMemory(to: UInt8.self)
    dst[0] = 0x80 | (opcode & 0x0F)
    var at = 2
    if len <= 125 {
      dst[1] = 0x80 | UInt8(len)
    } else if len <= 65535 {
      dst[1] = 0x80 | 126
      dst[2] = UInt8((len >> 8) & 0xFF)
      dst[3] = UInt8(len & 0xFF)
      at = 4
    } else {
      dst[1] = 0x80 | 127
      let u = UInt64(len)
      for i in 0..<8 {
        dst[2 + i] = UInt8((u >> ((7 - i) * 8)) & 0xFF)
      }
      at = 10
    }
    dst[at] = m0
    dst[at + 1] = m1
    dst[at + 2] = m2
    dst[at + 3] = m3
    at += 4

    if len > 0 {
      payload.withUnsafeBytes { srcRaw in
        let src = srcRaw.bindMemory(to: UInt8.self)
        var i = 0
        let m64 =
          UInt64(m0)
          | (UInt64(m1) << 8)
          | (UInt64(m2) << 16)
          | (UInt64(m3) << 24)
          | (UInt64(m0) << 32)
          | (UInt64(m1) << 40)
          | (UInt64(m2) << 48)
          | (UInt64(m3) << 56)
        while i + 8 <= len {
          var v: UInt64 = 0
          withUnsafeMutableBytes(of: &v) { vRaw in
            vRaw.copyBytes(from: UnsafeRawBufferPointer(rebasing: srcRaw[i..<(i + 8)]))
          }
          v ^= m64
          withUnsafeBytes(of: v) { vRaw in
            UnsafeMutableRawBufferPointer(rebasing: dstRaw[(at + i)..<(at + i + 8)])
              .copyBytes(from: vRaw)
          }
          i += 8
        }
        let masks = (m0, m1, m2, m3)
        while i < len {
          let m: UInt8
          switch i & 3 {
          case 0: m = masks.0
          case 1: m = masks.1
          case 2: m = masks.2
          default: m = masks.3
          }
          dst[at + i] = src[i] ^ m
          i += 1
        }
      }
    }
  }
  return out
}

// MARK: - Binary framing helpers

private func readWsU32(_ buf: UnsafeBufferPointer<UInt8>, _ at: inout Int) -> Int? {
  guard at + 4 <= buf.count else { return nil }
  let v =
    UInt32(buf[at])
    | (UInt32(buf[at + 1]) << 8)
    | (UInt32(buf[at + 2]) << 16)
    | (UInt32(buf[at + 3]) << 24)
  at += 4
  return Int(v)
}

private func readWsString(_ buf: UnsafeBufferPointer<UInt8>, _ at: inout Int) -> String? {
  guard let len = readWsU32(buf, &at), at + len <= buf.count else { return nil }
  let slice = UnsafeBufferPointer(start: buf.baseAddress?.advanced(by: at), count: len)
  at += len
  return String(decoding: slice, as: UTF8.self)
}

private func decodeConnectSpec(
  _ buf: UnsafeBufferPointer<UInt8>
) -> (url: String, headers: [(String, String)], protocols: [String])? {
  var at = 0
  guard let url = readWsString(buf, &at),
    let hCount = readWsU32(buf, &at)
  else { return nil }
  var headers: [(String, String)] = []
  headers.reserveCapacity(hCount)
  for _ in 0..<hCount {
    guard let k = readWsString(buf, &at), let v = readWsString(buf, &at) else { return nil }
    headers.append((k, v))
  }
  guard let pCount = readWsU32(buf, &at) else { return nil }
  var protocols: [String] = []
  protocols.reserveCapacity(pCount)
  for _ in 0..<pCount {
    guard let p = readWsString(buf, &at) else { return nil }
    protocols.append(p)
  }
  return at == buf.count ? (url, headers, protocols) : nil
}

private func appendWsU32(_ value: UInt32, to out: inout [UInt8]) {
  out.append(UInt8(truncatingIfNeeded: value))
  out.append(UInt8(truncatingIfNeeded: value >> 8))
  out.append(UInt8(truncatingIfNeeded: value >> 16))
  out.append(UInt8(truncatingIfNeeded: value >> 24))
}

private func encodeWsHeaderList(_ headers: [(String, String)]) -> [UInt8] {
  var out: [UInt8] = [0, 0, 0, 0]
  out.reserveCapacity(4 + headers.count * 32)
  var count: UInt32 = 0
  for (name, value) in headers {
    let nu = name.utf8
    let vu = value.utf8
    appendWsU32(UInt32(nu.count), to: &out)
    out.append(contentsOf: nu)
    appendWsU32(UInt32(vu.count), to: &out)
    out.append(contentsOf: vu)
    count += 1
  }
  out[0] = UInt8(truncatingIfNeeded: count)
  out[1] = UInt8(truncatingIfNeeded: count >> 8)
  out[2] = UInt8(truncatingIfNeeded: count >> 16)
  out[3] = UInt8(truncatingIfNeeded: count >> 24)
  return out
}

// MARK: - C FFI entry points

func openLibrarySockets(
  _ context: UnsafeMutableRawPointer?,
  _ onEvent: LibrarySocketsPool.OnEvent?,
  _ release: LibrarySocketsPool.Release?
) -> UnsafeMutableRawPointer? {
  guard let onEvent, let release else { return nil }
  let pool = LibrarySocketsPool(context: context, onEvent: onEvent, release: release)
  return Unmanaged.passRetained(pool).toOpaque()
}

func connectLibrarySocket(
  _ poolPtr: UnsafeMutableRawPointer?,
  _ id: UInt64,
  _ spec: UnsafePointer<UInt8>?,
  _ specLen: Int
) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeUnretainedValue().connect(
    id: id, spec: UnsafeBufferPointer(start: spec, count: specLen))
}

func sendLibrarySocket(
  _ poolPtr: UnsafeMutableRawPointer?,
  _ id: UInt64,
  _ seq: UInt64,
  _ kind: UInt8,
  _ payload: UnsafePointer<UInt8>?,
  _ payloadLen: Int
) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeUnretainedValue().send(
    id: id, seq: seq, kind: kind, payload: UnsafeBufferPointer(start: payload, count: payloadLen))
}

func readLibrarySocket(_ poolPtr: UnsafeMutableRawPointer?, _ id: UInt64, _ credits: UInt32) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeUnretainedValue().read(
    id: id, credits: credits)
}

func closeLibrarySocket(
  _ poolPtr: UnsafeMutableRawPointer?,
  _ id: UInt64,
  _ code: UInt16,
  _ reason: UnsafePointer<UInt8>?,
  _ reasonLen: Int
) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeUnretainedValue().closeSocket(
    id: id, code: code, reasonBuf: UnsafeBufferPointer(start: reason, count: reasonLen))
}

func dropLibrarySocket(_ poolPtr: UnsafeMutableRawPointer?, _ id: UInt64) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeUnretainedValue().dropSocket(id: id)
}

func closeLibrarySockets(_ poolPtr: UnsafeMutableRawPointer?) {
  guard let poolPtr else { return }
  Unmanaged<LibrarySocketsPool>.fromOpaque(poolPtr).takeRetainedValue().closePool()
}

func makeLibrarySocketsHooks() -> ExactLibrarySocketsHooks {
  ExactLibrarySocketsHooks(
    open: openLibrarySockets,
    connect: connectLibrarySocket,
    send: sendLibrarySocket,
    read: readLibrarySocket,
    close_socket: closeLibrarySocket,
    drop_socket: dropLibrarySocket,
    close_pool: closeLibrarySockets
  )
}

func installLibrarySockets(_ worker: UnsafeMutableRawPointer) -> Bool {
  var hooks = makeLibrarySocketsHooks()
  return withUnsafePointer(to: &hooks) { ptr in
    exact_library_sockets_install(worker, ptr)
  }
}
