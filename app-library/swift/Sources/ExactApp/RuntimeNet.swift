// Step 5b networking runtime plumbing for `ExactApp`: streaming HTTP replies, incremental and
// file upload bodies, foreground progress callbacks, background transfers, and credit-paced
// WebSockets (LLP 1279 step 5b).

import CExactLibrary

#if canImport(Darwin)
  import Darwin
#elseif canImport(Glibc)
  import Glibc
#elseif canImport(Android)
  import Android
#elseif canImport(Musl)
  import Musl
#endif

private let maxUploadChunkBytes = 256 * 1024
private let wsMaxInFlightFrames = 64
private let wsMaxInFlightBytes = 256 * 1024

internal enum OpenBody {
  case none
  case bytes([UInt8])
  case stream(length: UInt64?, state: UploadChannelState)
  case file(path: String, start: UInt64, length: UInt64?)
}

internal enum OpenResponse {
  case stream
  case file(path: String)
}

/// The body of one upload. Everything but `closeOffThread` runs on the turn thread.
internal final class UploadChannelState: @unchecked Sendable {
  var requestId: UInt64?
  var wantBytes: Int = 0
  var wantWaiters = WaiterQueue<Void>()
  var eofSent = false
  var failed: HTTP.Error?

  private var mutex = pthread_mutex_t()
  private var shared: SharedState?
  private var isClosed = false

  /// `shared` is nil when no library runs on this thread; the request then brings its own.
  init(shared: SharedState?) {
    self.shared = shared
    pthread_mutex_init(&mutex, nil)
  }

  deinit {
    pthread_mutex_destroy(&mutex)
  }

  var closed: Bool {
    pthread_mutex_lock(&mutex)
    defer { pthread_mutex_unlock(&mutex) }
    return isClosed
  }

  /// Closes the body, and returns the library that has to hear of it.
  @discardableResult
  func markClosed() -> SharedState? {
    pthread_mutex_lock(&mutex)
    defer { pthread_mutex_unlock(&mutex) }
    isClosed = true
    return shared
  }

  func attach(to request: UInt64, of shared: SharedState) {
    requestId = request
    pthread_mutex_lock(&mutex)
    self.shared = shared
    pthread_mutex_unlock(&mutex)
  }

  func closeOffThread() {
    markClosed()?.scheduleUploadClose(self)
  }

  /// Ends every send, now and later, with `error`.
  func fail(_ error: HTTP.Error) {
    if failed == nil { failed = error }
    wantWaiters.finish(.success(()))
  }
}

internal struct HttpHeadReply: Sendable {
  let status: UInt16
  let headers: [HTTP.Header]
}

internal final class HttpStreamState: @unchecked Sendable {
  let call: UInt64
  var head: Result<HttpHeadReply, HTTP.Error>?
  var headWaiters = WaiterQueue<HttpHeadReply>()
  var chunks: [[UInt8]] = []
  var chunkHead = 0
  var done = false
  var fileDone: UInt64?
  var fileWaiters = WaiterQueue<UInt64>()
  var error: HTTP.Error?
  var chunkWaiters = WaiterQueue<[UInt8]?>()
  /// True while a response chunk has already been demanded (initial open grants 1 chunk).
  var readInFlight: Bool
  let upload: UploadChannelState?
  var progress: ((HTTP.Progress) -> Void)?

  init(
    call: UInt64,
    readInFlight: Bool,
    upload: UploadChannelState?,
    progress: ((HTTP.Progress) -> Void)?
  ) {
    self.call = call
    self.readInFlight = readInFlight
    self.upload = upload
    self.progress = progress
  }

  /// Ends the request, and every wait on it, with `error`.
  func fail(_ error: HTTP.Error) {
    if head == nil { head = .failure(error) }
    if self.error == nil { self.error = error }
    done = true
    finishWaiters(error)
    upload?.fail(error)
  }

  func finishWaiters(_ error: any Error) {
    headWaiters.finish(.failure(error))
    chunkWaiters.finish(.failure(error))
    fileWaiters.finish(.failure(error))
  }

  /// Ends the upload of a request that is over.
  func endUpload() {
    guard let upload, !upload.eofSent else { return }
    upload.fail(
      HTTP.Error(
        kind: .other, code: "E_CLOSED",
        message: "the reply ended before the request body was sent"))
  }

  func popChunk() -> [UInt8]? {
    guard chunkHead < chunks.count else { return nil }
    let chunk = chunks[chunkHead]
    chunkHead += 1
    if chunkHead == chunks.count {
      chunks.removeAll(keepingCapacity: true)
      chunkHead = 0
    } else if chunkHead > 32 && chunkHead * 2 >= chunks.count {
      chunks.removeFirst(chunkHead)
      chunkHead = 0
    }
    return chunk
  }
}

internal struct WsOpenedInfo: Sendable {
  let protocolName: String
  let headers: [HTTP.Header]
}

internal final class WsSocketState: @unchecked Sendable {
  let openCall: UInt64
  /// The host opened the socket, so it no longer ends with the call that asked for it.
  var isOpen = false
  var opened: Result<WsOpenedInfo, Socket.Error>?
  var openWaiters = WaiterQueue<WsOpenedInfo>()
  var messages: [Socket.Message] = []
  var msgHead = 0
  var recvWaiters = WaiterQueue<Socket.Message?>()
  var readPending = false
  var nextSendSeq: UInt64 = 0
  var pendingSends: [UInt64: Int] = [:]
  var pendingSendBytes = 0
  var sendWaiters = WaiterQueue<Void>()
  var sendError: Socket.Error?
  var closed: Socket.CloseInfo?
  var failed: Socket.Error?
  var closeWaiters = WaiterQueue<Socket.CloseInfo>()
  var closeSent = false

  init(openCall: UInt64) {
    self.openCall = openCall
  }

  /// Ends the socket, and every wait on it, with `error`.
  func fail(_ error: Socket.Error) {
    if opened == nil { opened = .failure(error) }
    if failed == nil { failed = error }
    finishWaiters(error)
  }

  func finishWaiters(_ error: any Error) {
    openWaiters.finish(.failure(error))
    recvWaiters.finish(.failure(error))
    sendWaiters.finish(.failure(error))
    closeWaiters.finish(.failure(error))
  }

  var bufferedMessageCount: Int {
    messages.count - msgHead
  }

  func popMessage() -> Socket.Message? {
    guard msgHead < messages.count else { return nil }
    let msg = messages[msgHead]
    msgHead += 1
    if msgHead == messages.count {
      messages.removeAll(keepingCapacity: true)
      msgHead = 0
    } else if msgHead > 32 && msgHead * 2 >= messages.count {
      messages.removeFirst(msgHead)
      msgHead = 0
    }
    return msg
  }
}

internal final class TransferSubState {
  var queue: [HTTP.TransferEvent] = []
  var waiters = WaiterQueue<HTTP.TransferEvent?>()
}

internal final class NetState {
  var httpStreams: [UInt64: HttpStreamState] = [:]
  var nextTransferSub: UInt64 = 0
  var transferSubs: [UInt64: TransferSubState] = [:]
  var nextSocket: UInt64 = 0
  var sockets: [UInt64: WsSocketState] = [:]
}

extension Runtime {
  internal func httpOpen(
    method: String,
    url: String,
    headers: [HTTP.Header],
    body: OpenBody,
    response: OpenResponse,
    timeout: HTTP.Timeout,
    progress: ((HTTP.Progress) -> Void)?
  ) -> (requestId: UInt64, state: HttpStreamState) {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let encodedHeaders = Value.list(headers.map { .list([.text($0.name), .text($0.value)]) })

    var uploadState: UploadChannelState? = nil
    var sendEofAfter = false
    var bodyBytes: [UInt8]? = nil
    let bodySpec: Value
    switch body {
    case .none:
      bodySpec = .list([.number(Double(EXACT_HTTP_BODY_NONE))])
    case .bytes(let data):
      bodyBytes = data
      bodySpec = .list([.number(Double(EXACT_HTTP_BODY_BYTES)), .number(0)])
    case .stream(let length, let state):
      state.attach(to: number, of: self.shared)
      if state.closed && !state.eofSent {
        state.eofSent = true
        sendEofAfter = true
      }
      uploadState = state
      bodySpec = .list([
        .number(Double(EXACT_HTTP_BODY_STREAM)),
        .option(length.map { .number(Double($0)) }),
      ])
    case .file(let path, let start, let length):
      bodySpec = .list([
        .number(Double(EXACT_HTTP_BODY_FILE)),
        .text(path),
        .number(Double(start)),
        .option(length.map { .number(Double($0)) }),
      ])
    }

    let isStream: Bool
    let respSpec: Value
    switch response {
    case .stream:
      isStream = true
      respSpec = .list([.number(Double(EXACT_HTTP_RESPONSE_STREAM))])
    case .file(let path):
      isStream = false
      respSpec = .list([.number(Double(EXACT_HTTP_RESPONSE_FILE)), .text(path)])
    }

    let encodedTimeout: Value
    switch timeout {
    case .idle: encodedTimeout = .option(nil)
    case .none: encodedTimeout = .option(.number(0))
    case .milliseconds(let ms): encodedTimeout = .option(.number(Double(ms)))
    }

    let streamState = HttpStreamState(
      call: call,
      readInFlight: isStream,
      upload: uploadState,
      progress: progress
    )
    net.httpStreams[number] = streamState

    let fields: [Value] = [
      .number(Double(EXACT_HTTP_OPEN)),
      .number(Double(call)),
      .number(Double(number)),
      .text(method),
      .text(url),
      encodedHeaders,
      bodySpec,
      respSpec,
      encodedTimeout,
      .bool(progress != nil),
    ]
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .httpOpen(fields: fields, bodyBytes: bodyBytes),
        body: nil,
        viewIndex: nil
      )
    )
    if sendEofAfter {
      httpBodyChunk(requestId: number, chunk: nil, eof: true)
    }
    return (number, streamState)
  }

  internal func httpAwaitHead(
    requestId: UInt64,
    state: HttpStreamState
  ) async throws -> HttpHeadReply {
    if let head = state.head {
      state.head = nil
      return try head.get()
    }
    let shared = self.shared
    return try await state.headWaiters.add().wait {
      shared.scheduleHttpCancel(requestId)
    }
  }

  internal func httpAwaitFileDone(
    requestId: UInt64,
    state: HttpStreamState
  ) async throws -> UInt64 {
    if let written = state.fileDone {
      return written
    }
    if let err = state.error {
      state.error = nil
      throw err
    }
    if state.done {
      throw HTTP.Error(
        kind: .protocol,
        code: "E_PROTOCOL",
        message: "file download ended without completion status"
      )
    }
    let shared = self.shared
    return try await state.fileWaiters.add().wait {
      shared.scheduleHttpCancel(requestId)
    }
  }

  internal func httpRead(requestId: UInt64) {
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_HTTP_READ)),
          .number(Double(requestId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  internal func httpBodyChunk(requestId: UInt64, chunk: [UInt8]?, eof: Bool) {
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_HTTP_BODY_CHUNK)),
          .number(Double(requestId)),
          .option(nil),
          .bool(eof),
        ]),
        body: chunk,
        viewIndex: 2
      )
    )
  }

  internal func httpCancelOnTurnThread(_ requestId: UInt64) {
    guard let st = net.httpStreams.removeValue(forKey: requestId) else { return }
    st.fail(HTTP.Error(kind: .cancelled, code: "E_NETWORK", message: "request cancelled"))
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_HTTP_CANCEL)),
          .number(Double(requestId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  internal func nextHttpChunk(requestId: UInt64, state: HttpStreamState) async throws -> [UInt8]? {
    if let chunk = state.popChunk() {
      return chunk
    }
    if let err = state.error {
      state.error = nil
      throw err
    }
    if state.done {
      return nil
    }
    if !state.readInFlight {
      state.readInFlight = true
      httpRead(requestId: requestId)
    }
    return try await state.chunkWaiters.add().wait()
  }

  internal func uploadSend(state: UploadChannelState, bytes: [UInt8]) async throws {
    if bytes.isEmpty {
      if let err = state.failed { throw err }
      if state.closed {
        throw HTTP.Error(
          kind: .invalidInput, code: "E_INVALID", message: "upload body stream is closed")
      }
      return
    }
    var offset = 0
    while offset < bytes.count {
      if let err = state.failed { throw err }
      if state.closed {
        throw HTTP.Error(
          kind: .invalidInput, code: "E_INVALID", message: "upload body stream is closed")
      }
      guard let reqId = state.requestId, state.wantBytes > 0 else {
        try await state.wantWaiters.add().wait()
        continue
      }
      let take = min(bytes.count - offset, min(state.wantBytes, maxUploadChunkBytes))
      state.wantBytes -= take
      let slice: [UInt8]
      if offset == 0 && take == bytes.count {
        slice = bytes
        offset = bytes.count
      } else {
        slice = Array(bytes[offset..<(offset + take)])
        offset += take
      }
      httpBodyChunk(requestId: reqId, chunk: slice, eof: false)
    }
  }

  internal func uploadClose(state: UploadChannelState) {
    state.markClosed()
    // A send that still waits sees that the body is closed.
    state.wantWaiters.finish(.success(()))
    if state.failed == nil && !state.eofSent, let reqId = state.requestId {
      state.eofSent = true
      httpBodyChunk(requestId: reqId, chunk: nil, eof: true)
    }
  }

  internal func transferOp(action: UInt8, transferId: String, extra: Value) async throws -> Value {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<Value>()
    serviceReplies[number] = (call: call, slot: .transfer(waiter))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_TRANSFER)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(transferId),
          extra,
        ]),
        body: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  internal func subscribeTransfer() -> UInt64 {
    net.nextTransferSub += 1
    let id = net.nextTransferSub
    net.transferSubs[id] = TransferSubState()
    return id
  }

  internal func unsubscribeTransferOnTurnThread(_ subId: UInt64) {
    if let sub = net.transferSubs.removeValue(forKey: subId) {
      sub.waiters.finish(.success(nil))
    }
  }

  internal func nextTransferEvent(subId: UInt64) async -> HTTP.TransferEvent? {
    guard let sub = net.transferSubs[subId] else { return nil }
    if !sub.queue.isEmpty {
      return sub.queue.removeFirst()
    }
    let waiter = sub.waiters.add()
    do {
      return try await waiter.wait()
    } catch {
      return nil
    }
  }

  // MARK: - WebSockets

  internal func wsConnect(
    url: String,
    headers: [HTTP.Header],
    protocols: [String]
  ) -> (socketId: UInt64, state: WsSocketState) {
    let call = CurrentContext.callID
    net.nextSocket += 1
    let socketId = net.nextSocket
    let state = WsSocketState(openCall: call)
    net.sockets[socketId] = state
    let hdrs = Value.list(headers.map { .list([.text($0.name), .text($0.value)]) })
    let protos = Value.list(protocols.map { .text($0) })
    work.pushBack(
      WorkItem(
        call: call,
        request: nil,
        payload: .record([
          .number(Double(EXACT_WS_CONNECT)),
          .number(Double(call)),
          .number(Double(socketId)),
          .text(url),
          hdrs,
          protos,
        ]),
        body: nil,
        viewIndex: nil
      )
    )
    return (socketId, state)
  }

  internal func wsAwaitOpen(
    socketId: UInt64,
    state: WsSocketState,
    shared: SharedState
  ) async throws -> WsOpenedInfo {
    if let res = state.opened {
      state.opened = nil
      return try res.get()
    }
    return try await state.openWaiters.add().wait {
      shared.scheduleWsClose(socketId)
    }
  }

  internal func wsSend(
    socketId: UInt64,
    state: WsSocketState,
    kind: UInt8,
    payload: [UInt8]
  ) async throws {
    let len = payload.count
    while true {
      if let err = state.failed { throw err }
      if let err = state.sendError { throw err }
      if state.closed != nil || state.closeSent {
        throw Socket.Error(kind: .noConnection, message: "WebSocket is closed")
      }
      if !state.pendingSends.isEmpty
        && (state.pendingSends.count >= wsMaxInFlightFrames
          || state.pendingSendBytes + len > wsMaxInFlightBytes)
      {
        try await state.sendWaiters.add().wait()
        continue
      }
      state.nextSendSeq += 1
      let seq = state.nextSendSeq
      state.pendingSends[seq] = len
      state.pendingSendBytes += len
      work.pushBack(
        WorkItem(
          call: UInt64(EXACT_SESSION),
          request: nil,
          payload: .record([
            .number(Double(EXACT_WS_SEND)),
            .number(Double(socketId)),
            .number(Double(seq)),
            .number(Double(kind)),
            .option(nil),
          ]),
          body: payload.isEmpty ? nil : payload,
          viewIndex: 4
        )
      )
      return
    }
  }

  internal func wsFlush(state: WsSocketState) async throws {
    while true {
      if let err = state.sendError { throw err }
      if let err = state.failed { throw err }
      if state.pendingSends.isEmpty { return }
      if state.closed != nil {
        throw Socket.Error(
          kind: .noConnection, message: "WebSocket closed before queued sends finished")
      }
      try await state.sendWaiters.add().wait()
    }
  }

  private func wsRead(socketId: UInt64, state: WsSocketState) {
    guard !state.readPending, state.closed == nil, state.failed == nil,
      state.bufferedMessageCount == 0
    else { return }
    state.readPending = true
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_WS_READ)),
          .number(Double(socketId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  internal func wsRecv(socketId: UInt64, state: WsSocketState) async throws -> Socket.Message? {
    if let msg = state.popMessage() { return msg }
    if let err = state.failed { throw err }
    if state.closed != nil { return nil }
    wsRead(socketId: socketId, state: state)
    return try await state.recvWaiters.add().wait()
  }

  internal func wsSendClose(
    socketId: UInt64, state: WsSocketState, code: UInt16, reason: String
  ) {
    guard !state.closeSent && state.closed == nil && state.failed == nil else { return }
    state.closeSent = true
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_WS_CLOSE)),
          .number(Double(socketId)),
          .number(Double(code)),
          .text(reason),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  internal func wsCloseOnTurnThread(_ socketId: UInt64) {
    if let state = net.sockets[socketId] {
      wsSendClose(socketId: socketId, state: state, code: 1000, reason: "")
    }
  }

  internal func wsClose(
    socketId: UInt64, state: WsSocketState, code: UInt16, reason: String
  ) async throws -> Socket.CloseInfo {
    _ = try? await wsFlush(state: state)
    wsSendClose(socketId: socketId, state: state, code: code, reason: reason)
    if let info = state.closed { return info }
    if let err = state.failed { throw err }
    return try await state.closeWaiters.add().wait()
  }

  internal func dropCallNet(id: UInt64) {
    let httpErr = HTTP.Error(
      kind: .cancelled, code: "E_NETWORK", message: "the call that sent it was dropped")
    for (req, st) in net.httpStreams where st.call == id {
      net.httpStreams.removeValue(forKey: req)
      st.fail(httpErr)
    }
    let wsErr = Socket.Error(
      kind: .cancelled, message: "the call that opened the WebSocket was dropped")
    for (sid, st) in net.sockets where st.openCall == id && !st.isOpen {
      net.sockets.removeValue(forKey: sid)
      wsSendClose(socketId: sid, state: st, code: 1000, reason: "")
      st.fail(wsErr)
    }
  }

  internal func clearNetOnClose() {
    let cancel = CancellationError()
    for (_, st) in net.httpStreams {
      st.done = true
      st.finishWaiters(cancel)
      st.upload?.wantWaiters.finish(.failure(cancel))
    }
    net.httpStreams.removeAll()
    for (_, sub) in net.transferSubs {
      sub.waiters.finish(.success(nil))
    }
    net.transferSubs.removeAll()
    for (_, st) in net.sockets { st.finishWaiters(cancel) }
    net.sockets.removeAll()
  }

  internal func hearNet(
    kindCode: Int32, fields: [Value], views: UnsafeBufferPointer<exact_view>
  ) -> Bool {
    switch kindCode {
    case Int32(EXACT_HTTP_HEAD):
      guard fields.count == 4,
        let req = fields[1].whole,
        let statusRaw = fields[2].whole,
        let status = UInt16(exactly: statusRaw),
        let headers = decodeExactHeaders(fields[3])
      else { return false }
      if let st = net.httpStreams[req] {
        let reply = HttpHeadReply(status: status, headers: headers)
        if !st.headWaiters.give(reply) { st.head = .success(reply) }
      }
      return true

    case Int32(EXACT_HTTP_CHUNK):
      guard fields.count == 4,
        let req = fields[1].whole,
        let done = fields[3].bool
      else { return false }
      var bytes: [UInt8]? = nil
      switch fields[2] {
      case .option(nil): bytes = nil
      case .option(let inner?):
        guard let place = inner.whole, place < UInt64(views.count) else { return false }
        let vb = views[Int(place)].bytes
        if vb.length == 0 {
          bytes = []
        } else if let ptr = vb.data {
          bytes = Array(UnsafeBufferPointer(start: ptr, count: vb.length))
        } else {
          return false
        }
      default: return false
      }
      let st = done ? net.httpStreams.removeValue(forKey: req) : net.httpStreams[req]
      if let st {
        st.readInFlight = false
        // A task waits only when no chunk does.
        if let chunk = bytes, !chunk.isEmpty, !st.chunkWaiters.give(chunk) {
          st.chunks.append(chunk)
        }
        if done {
          st.done = true
          st.chunkWaiters.finish(.success(nil))
          st.endUpload()
        } else if !st.chunkWaiters.isEmpty {
          st.readInFlight = true
          httpRead(requestId: req)
        }
      }
      return true

    case Int32(EXACT_HTTP_BODY_WANT):
      guard fields.count == 3,
        let req = fields[1].whole,
        let maxBytes = fields[2].whole
      else { return false }
      if let up = net.httpStreams[req]?.upload {
        let clamped = Int(clamping: maxBytes)
        up.wantBytes = up.wantBytes &+ clamped
        up.wantWaiters.finish(.success(()))
      }
      return true

    case Int32(EXACT_HTTP_FILE_DONE):
      guard fields.count == 3,
        let req = fields[1].whole,
        let written = fields[2].whole
      else { return false }
      if let st = net.httpStreams.removeValue(forKey: req) {
        st.fileDone = written
        st.done = true
        st.fileWaiters.finish(.success(written))
        st.endUpload()
      }
      return true

    case Int32(EXACT_HTTP_PROGRESS):
      guard fields.count == 5,
        let req = fields[1].whole,
        let dir = fields[2].whole,
        let done = fields[3].whole
      else { return false }
      let total: UInt64?
      switch fields[4] {
      case .option(nil): total = nil
      case .option(let inner?):
        guard let n = inner.whole else { return false }
        total = n
      default: return false
      }
      if let st = net.httpStreams[req], let cb = st.progress {
        cb(HTTP.Progress(upload: dir == 0, bytesDone: done, bytesTotal: total))
      }
      return true

    case Int32(EXACT_HTTP_FAILED):
      guard fields.count == 4,
        let req = fields[1].whole,
        let kindRaw = fields[2].whole,
        let kindByte = UInt8(exactly: kindRaw),
        let reason = fields[3].text
      else { return false }
      let err = HTTP.Error.fromWire(kindCode: kindByte, message: reason)
      net.httpStreams.removeValue(forKey: req)?.fail(err)
      return true

    case Int32(EXACT_TRANSFER_RESULT):
      guard fields.count == 6,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[4].text,
        let msg = fields[5].text
      else { return false }
      if let entry = serviceReplies.removeValue(forKey: req) {
        switch entry.slot {
        case .transfer(let waiter):
          if ok {
            waiter.resolve(.success(fields[3]))
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_TRANSFER_EVENT):
      guard fields.count == 9,
        let tid = fields[1].text,
        let evKindRaw = fields[2].whole,
        let evKind = UInt8(exactly: evKindRaw),
        let bytesDone = fields[3].whole,
        let headers = decodeExactHeaders(fields[7])
      else { return false }
      let bytesTotal: UInt64?
      switch fields[4] {
      case .option(nil): bytesTotal = nil
      case .option(let inner?):
        guard let n = inner.whole else { return false }
        bytesTotal = n
      default: return false
      }
      let status: UInt16?
      switch fields[5] {
      case .option(nil): status = nil
      case .option(let inner?):
        guard let n = inner.whole, let u = UInt16(exactly: n) else { return false }
        status = u
      default: return false
      }
      let errMsg: String?
      switch fields[6] {
      case .option(nil): errMsg = nil
      case .option(let inner?):
        guard let s = inner.text else { return false }
        errMsg = s
      default: return false
      }
      let body: [UInt8]?
      switch fields[8] {
      case .option(nil): body = nil
      case .option(let inner?):
        guard let b64 = inner.text, let dec = decodeExactBase64(b64) else { return false }
        body = dec
      default: return false
      }
      if let ev = HTTP.TransferEvent.fromWire(
        id: tid,
        kind: evKind,
        bytesDone: bytesDone,
        bytesTotal: bytesTotal,
        status: status,
        error: errMsg,
        responseHeaders: headers,
        responseBody: body
      ) {
        for sub in net.transferSubs.values where !sub.waiters.give(ev) {
          sub.queue.append(ev)
        }
      }
      return true

    case Int32(EXACT_WS_OPENED):
      guard fields.count == 4,
        let sid = fields[1].whole,
        let proto = fields[2].text,
        let headers = decodeExactHeaders(fields[3])
      else { return false }
      if let st = net.sockets[sid] {
        let info = WsOpenedInfo(protocolName: proto, headers: headers)
        st.isOpen = true
        if !st.openWaiters.give(info) { st.opened = .success(info) }
      }
      return true

    case Int32(EXACT_WS_MESSAGE):
      guard fields.count == 4,
        let sid = fields[1].whole,
        let msgKindRaw = fields[2].whole,
        let msgKind = UInt8(exactly: msgKindRaw)
      else { return false }
      let payload: [UInt8]
      switch fields[3] {
      case .option(nil): payload = []
      case .option(let inner?):
        guard let place = inner.whole, place < UInt64(views.count) else { return false }
        let vb = views[Int(place)].bytes
        if vb.length == 0 {
          payload = []
        } else if let ptr = vb.data {
          payload = Array(UnsafeBufferPointer(start: ptr, count: vb.length))
        } else {
          return false
        }
      default: return false
      }
      guard let st = net.sockets[sid] else { return true }
      st.readPending = false
      func deliver(_ kind: UInt8, _ bytes: [UInt8]) -> Bool {
        let msg: Socket.Message
        switch Int32(kind) {
        case Int32(EXACT_WS_TEXT):
          guard let text = decodeValidUTF8(bytes) else {
            net.sockets.removeValue(forKey: sid)
            wsSendClose(socketId: sid, state: st, code: 1007, reason: "invalid UTF-8")
            st.fail(
              Socket.Error(kind: .protocol, message: "WebSocket text message is not valid UTF-8"))
            return true
          }
          msg = .text(text)
        case Int32(EXACT_WS_BINARY): msg = .binary(bytes)
        case Int32(EXACT_WS_PING): msg = .ping(bytes)
        case Int32(EXACT_WS_PONG): msg = .pong(bytes)
        default: return false
        }
        if !st.recvWaiters.give(msg) { st.messages.append(msg) }
        return true
      }
      if msgKind != 0 && !deliver(msgKind, payload) { return false }
      var at = msgKind == 0 ? 0 : payload.count
      while at < payload.count && st.failed == nil {
        guard payload.count - at >= 5 else { return false }
        let kind = payload[at]
        var size = 0
        for i in 0..<4 { size |= Int(payload[at + 1 + i]) << (8 * i) }
        at += 5
        guard size <= payload.count - at, deliver(kind, Array(payload[at..<(at + size)])) else {
          return false
        }
        at += size
      }
      if !st.recvWaiters.isEmpty { wsRead(socketId: sid, state: st) }
      return true

    case Int32(EXACT_WS_SENT):
      guard fields.count == 5,
        let sid = fields[1].whole,
        let seq = fields[2].whole,
        let ok = fields[3].bool,
        let reason = fields[4].text
      else { return false }
      if let st = net.sockets[sid] {
        if let len = st.pendingSends.removeValue(forKey: seq) {
          st.pendingSendBytes = max(0, st.pendingSendBytes - len)
        }
        if !ok && st.sendError == nil {
          st.sendError = Socket.Error(kind: .noConnection, message: reason)
        }
        st.sendWaiters.finish(.success(()))
      }
      return true

    case Int32(EXACT_WS_CLOSED):
      guard fields.count == 5,
        let sid = fields[1].whole,
        let codeRaw = fields[2].whole,
        let code = UInt16(exactly: codeRaw),
        let reason = fields[3].text,
        let clean = fields[4].bool
      else { return false }
      if let st = net.sockets.removeValue(forKey: sid) {
        let info = Socket.CloseInfo(code: code, reason: reason, clean: clean)
        if !st.isOpen {
          let openErr = Socket.Error(
            kind: .noConnection,
            message: "WebSocket closed before opening (\(code): \(reason))"
          )
          st.opened = .failure(openErr)
          st.openWaiters.finish(.failure(openErr))
        }
        st.closed = info
        st.recvWaiters.finish(.success(nil))
        st.sendWaiters.finish(.success(()))
        st.closeWaiters.finish(.success(info))
      }
      return true

    case Int32(EXACT_WS_FAILED):
      guard fields.count == 6,
        let sid = fields[1].whole,
        let kindRaw = fields[2].whole,
        let kindByte = UInt8(exactly: kindRaw),
        let reason = fields[3].text,
        let headers = decodeExactHeaders(fields[5])
      else { return false }
      let status: UInt16?
      switch fields[4] {
      case .option(nil): status = nil
      case .option(let inner?):
        guard let n = inner.whole, let u = UInt16(exactly: n) else { return false }
        status = u
      default: return false
      }
      let err = Socket.Error.fromWire(
        kindCode: kindByte, message: reason, status: status, headers: headers)
      net.sockets.removeValue(forKey: sid)?.fail(err)
      return true

    default:
      return false
    }
  }
}
