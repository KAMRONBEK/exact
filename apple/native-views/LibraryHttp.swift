import Foundation

#if EXACT_BENCH_CA
  import Security
#endif

// Pooled streaming URLSession client for compiled app code on Apple hosts (LLP 1279, step 2 & 5b).
//
// One LibraryHttpPool belongs to each opened library and closes when that opening closes (P12).
// - Pull-based response streaming pauses URLSession via hand-over-hand locking (pool.lock ->
//   entry.flowLock) so task.suspend()/resume() always run in decision order without holding
//   pool.lock across system calls.
// - Direct file downloads write off pool.lock on a per-task serial fileQueue with a 2 MiB
//   in-flight byte bound, suspending the dataTask when disk writes lag.
// - Dispatch queues use autoreleaseFrequency: .workItem and autoreleasepool around per-chunk work
//   so bridged NSData objects free immediately during gigabyte transfers.
// - Background transfers are linked only when the app uses them via makeLibraryTransferHooks()
//   (P9).

final class LibraryHttpPool: NSObject, URLSessionDataDelegate, StreamDelegate, @unchecked Sendable {
  typealias OnEvent =
    @convention(c) (
      UnsafeMutableRawPointer?, UInt64, UInt8, UInt16,
      UnsafePointer<UInt8>?, Int, UInt64
    ) -> Void
  typealias Release = @convention(c) (UnsafeMutableRawPointer?) -> Void

  private static let evHead: UInt8 = 1
  private static let evChunk: UInt8 = 2
  private static let evBodyWant: UInt8 = 3
  private static let evFileDone: UInt8 = 4
  private static let evFailed: UInt8 = 5
  private static let evProgress: UInt8 = 6

  private static let flagReportProgress: UInt8 = 0x80

  private static let netErrOther: UInt16 = 0
  private static let netErrTimeout: UInt16 = 1
  private static let netErrNoConnection: UInt16 = 2
  private static let netErrNameNotFound: UInt16 = 3
  private static let netErrTls: UInt16 = 4
  private static let netErrCancelled: UInt16 = 6
  private static let netErrInvalidInput: UInt16 = 8
  private static let netErrProtocol: UInt16 = 9
  private static let netErrUnsent: UInt16 = 10

  private static let bodyNone: UInt8 = 0
  private static let bodyBytes: UInt8 = 1
  private static let bodyStream: UInt8 = 2
  private static let bodyFile: UInt8 = 3

  private static let destStream: UInt8 = 0
  private static let destFile: UInt8 = 1

  private static let uploadBufferBytes = 256 * 1024
  private static let uploadLowWaterBytes = 64 * 1024
  private static let maxFilePendingBytes = 2 * 1024 * 1024

  private final class ActiveTask {
    let id: UInt64
    let bodyKind: UInt8
    let destKind: UInt8
    let destPath: String?
    let reportProgress: Bool
    let flowLock = NSLock()
    let fileQueue: DispatchQueue?

    var task: URLSessionTask?
    var redirectResponse: HTTPURLResponse?
    var headSent = false
    var proof = RequestProof()
    var expectedLength: Int64 = -1
    var bytesReceived: Int64 = 0
    var credit: Int = 1

    // Flow-control state: desired flags mutated under pool.lock; actualSuspended mutated under
    // flowLock in strict lock order (pool.lock -> flowLock).
    var streamPaused = false
    var filePaused = false
    var actualSuspended = false

    var pendingChunks: [Data] = []
    var finalChunk: Data?
    var completed = false
    var deferredError: (UInt16, String)?

    // Direct file download state (file I/O runs on fileQueue, never under pool.lock).
    var stagedURL: URL?
    var stagedHandle: FileHandle?
    var filePendingBytes = 0
    var fileBytesWritten: UInt64 = 0
    var fileWriteError: String?

    // Upload progress tracking.
    var uploadExpectedBytes: UInt64?
    var lastUploadReported: UInt64 = 0
    var uploadStreamWritten: UInt64 = 0

    // Streaming upload / file-range upload state.
    var uploadOutput: OutputStream?
    var uploadPending: [Data] = []
    var uploadPendingOffset: Int = 0
    var uploadPendingBytes: Int = 0
    var uploadEof = false
    var uploadWantInFlight = false
    var uploadFileHandle: FileHandle?
    var uploadFileAt: Int64 = 0
    var uploadFileEnd: Int64 = 0
    var uploadFileBuffer: [UInt8] = []

    var timer: DispatchWorkItem?
    var cancelled = false
    var timedOut = false

    init(
      id: UInt64, bodyKind: UInt8, destKind: UInt8, destPath: String?, reportProgress: Bool
    ) {
      self.id = id
      self.bodyKind = bodyKind
      self.destKind = destKind
      self.destPath = destPath
      self.reportProgress = reportProgress
      self.fileQueue =
        destKind == LibraryHttpPool.destFile
        ? DispatchQueue(
          label: "exact.library.http.file.\(id)",
          qos: .userInitiated,
          autoreleaseFrequency: .workItem)
        : nil
    }
  }

  private static let unlimitedSeconds: TimeInterval = 7 * 86_400
  private static let defaultIdleSeconds: TimeInterval = 60

  private let lock = NSLock()
  private let context: UnsafeMutableRawPointer?
  private let onEvent: OnEvent
  private let releaseContext: Release
  private let idleTimeout: TimeInterval
  private let dispatchQueue: DispatchQueue
  private let uploadQueue: DispatchQueue
  private let queue: OperationQueue
  private var session: URLSession!
  private var byID: [UInt64: ActiveTask] = [:]
  private var byTaskID: [Int: ActiveTask] = [:]
  private var byOutputStream: [ObjectIdentifier: ActiveTask] = [:]
  private var closed = false
  private var released = false

  init(
    context: UnsafeMutableRawPointer?,
    onEvent: @escaping OnEvent,
    release: @escaping Release,
    idleTimeout: TimeInterval = LibraryHttpPool.defaultIdleSeconds
  ) {
    self.context = context
    self.onEvent = onEvent
    self.releaseContext = release
    self.idleTimeout = idleTimeout
    let dq = DispatchQueue(
      label: "exact.library.http", qos: .userInitiated, autoreleaseFrequency: .workItem)
    self.dispatchQueue = dq
    self.uploadQueue = DispatchQueue(
      label: "exact.library.http.upload", qos: .userInitiated, autoreleaseFrequency: .workItem)
    let queue = OperationQueue()
    queue.name = "exact.library.http"
    queue.qualityOfService = .userInitiated
    queue.maxConcurrentOperationCount = 1
    queue.underlyingQueue = dq
    self.queue = queue
    super.init()
    let config = URLSessionConfiguration.ephemeral
    config.httpCookieStorage = nil
    config.urlCache = nil
    config.urlCredentialStorage = nil
    // Keep no artificial 100-connection ceiling so hundreds of open SSE/streaming replies never
    // stall unrelated requests on the same host.
    config.httpMaximumConnectionsPerHost = 4096
    config.timeoutIntervalForRequest = Self.unlimitedSeconds
    config.timeoutIntervalForResource = Self.unlimitedSeconds
    self.session = URLSession(configuration: config, delegate: self, delegateQueue: queue)
  }

  /// Hand-over-hand transition from `pool.lock` (MUST be held on entry) to `entry.flowLock`.
  /// Unlocks `pool.lock` before invoking `task.suspend()` or `task.resume()` so system calls
  /// never run under `pool.lock` while remaining strictly serialized in decision order.
  private func applyFlowHandOverHand(_ entry: ActiveTask) {
    let desired =
      (entry.streamPaused || entry.filePaused) && !entry.cancelled && !entry.timedOut && !closed
    let task = entry.task
    entry.flowLock.lock()
    lock.unlock()
    if desired != entry.actualSuspended {
      entry.actualSuspended = desired
      if desired {
        task?.suspend()
      } else {
        task?.resume()
      }
    }
    entry.flowLock.unlock()
  }

  /// Hand-over-hand resume (if suspended) and cancel of `entry.task`. `pool.lock` MUST be held
  /// on entry and is unlocked before invoking URLSessionTask methods.
  private func cancelHandOverHand(_ entry: ActiveTask) {
    let task = entry.task
    entry.flowLock.lock()
    lock.unlock()
    if entry.actualSuspended {
      entry.actualSuspended = false
      task?.resume()
    }
    task?.cancel()
    entry.flowLock.unlock()
  }

  func start(
    id: UInt64,
    head: UnsafeBufferPointer<UInt8>,
    bodyKind: UInt8,
    body: UnsafeBufferPointer<UInt8>,
    bodyStart: UInt64,
    bodyLenOpt: Int64,
    destKind: UInt8,
    destPathBuf: UnsafeBufferPointer<UInt8>,
    timeoutKind: UInt8,
    timeoutMs: UInt64
  ) {
    let reportProgress = (timeoutKind & Self.flagReportProgress) != 0
    let realTimeoutKind = timeoutKind & ~Self.flagReportProgress

    guard let parsed = decodeHead(head), let url = URL(string: parsed.url) else {
      emitFailed(id: id, kind: Self.netErrInvalidInput, message: "malformed HTTP request")
      return
    }
    var request = URLRequest(url: url)
    request.httpMethod = parsed.method
    request.cachePolicy = .reloadIgnoringLocalCacheData
    request.httpShouldHandleCookies = false
    switch realTimeoutKind {
    case 1:
      request.timeoutInterval = Self.unlimitedSeconds
    case 2:
      request.timeoutInterval = max(0.001, Double(timeoutMs) / 1000.0)
    default:
      request.timeoutInterval = idleTimeout
    }
    for (name, value) in parsed.headers {
      request.addValue(value, forHTTPHeaderField: name)
    }

    let destPath: String? =
      destKind == Self.destFile && destPathBuf.count > 0
      ? String(decoding: destPathBuf, as: UTF8.self)
      : nil
    if destKind == Self.destFile && (destPath == nil || destPath!.isEmpty) {
      emitFailed(id: id, kind: Self.netErrInvalidInput, message: "missing destination file path")
      return
    }

    let entry = ActiveTask(
      id: id, bodyKind: bodyKind, destKind: destKind, destPath: destPath,
      reportProgress: reportProgress)
    var wholeUploadFileURL: URL?

    switch bodyKind {
    case Self.bodyNone:
      break
    case Self.bodyBytes:
      if body.count > 0, let base = body.baseAddress {
        request.httpBody = Data(bytes: base, count: body.count)
        entry.uploadExpectedBytes = UInt64(body.count)
      }
    case Self.bodyStream:
      if bodyLenOpt >= 0 {
        request.setValue(String(bodyLenOpt), forHTTPHeaderField: "Content-Length")
        entry.uploadExpectedBytes = UInt64(bodyLenOpt)
      }
    case Self.bodyFile:
      let path = String(decoding: body, as: UTF8.self)
      let fileURL = URL(fileURLWithPath: path)
      do {
        let attrs = try FileManager.default.attributesOfItem(atPath: path)
        let fileSize = (attrs[.size] as? NSNumber)?.int64Value ?? 0
        if bodyStart == 0 && bodyLenOpt < 0 {
          wholeUploadFileURL = fileURL
          entry.uploadExpectedBytes = UInt64(max(0, fileSize))
        } else {
          let start = Int64(min(bodyStart, UInt64(Int64.max)))
          let end = bodyLenOpt >= 0 ? start + bodyLenOpt : fileSize
          guard start >= 0, end >= start, end <= fileSize else {
            emitFailed(
              id: id, kind: Self.netErrInvalidInput, message: "upload file range exceeds file size")
            return
          }
          let handle = try FileHandle(forReadingFrom: fileURL)
          entry.uploadFileHandle = handle
          entry.uploadFileAt = start
          entry.uploadFileEnd = end
          entry.uploadFileBuffer = [UInt8](repeating: 0, count: 64 * 1024)
          entry.uploadExpectedBytes = UInt64(end - start)
          request.setValue(String(end - start), forHTTPHeaderField: "Content-Length")
        }
      } catch {
        emitFailed(
          id: id, kind: Self.netErrInvalidInput,
          message: "cannot open upload file \(path): \(error.localizedDescription)")
        return
      }
    default:
      emitFailed(
        id: id, kind: Self.netErrInvalidInput, message: "unsupported request body kind \(bodyKind)")
      return
    }

    lock.lock()
    if closed {
      lock.unlock()
      try? entry.uploadFileHandle?.close()
      return
    }
    let session = self.session!
    let task: URLSessionTask
    if let fileURL = wholeUploadFileURL {
      task = session.uploadTask(with: request, fromFile: fileURL)
    } else if bodyKind == Self.bodyStream || entry.uploadFileHandle != nil {
      task = session.uploadTask(withStreamedRequest: request)
    } else {
      task = session.dataTask(with: request)
    }
    entry.task = task
    byID[id] = entry
    byTaskID[task.taskIdentifier] = entry
    if realTimeoutKind == 2 {
      let item = DispatchWorkItem { [weak self, weak entry] in
        guard let self, let entry else { return }
        self.expire(entry: entry)
      }
      entry.timer = item
      let delayMs = Int(min(timeoutMs, UInt64(Int.max / 2)))
      DispatchQueue.global(qos: .userInitiated).asyncAfter(
        deadline: .now() + .milliseconds(delayMs), execute: item)
    }
    lock.unlock()
    task.resume()
  }

  func readNext(id: UInt64) {
    // Run on dispatchQueue (the serial underlyingQueue of URLSession's delegate OperationQueue)
    // so readNext, didReceive, and didCompleteWithError execute in one strict order: chunks and
    // EOF can never overtake each other and suspend/resume decisions never race.
    dispatchQueue.async { [weak self] in
      guard let self else { return }
      var chunkToSend: Data?
      var finishDone = false
      var finishError: (UInt16, String)?

      self.lock.lock()
      guard let entry = self.byID[id], !entry.cancelled, !self.closed else {
        self.lock.unlock()
        return
      }
      if !entry.pendingChunks.isEmpty {
        chunkToSend = entry.pendingChunks.removeFirst()
        if entry.completed && entry.pendingChunks.isEmpty {
          finishDone = true
          finishError = entry.deferredError
          self.byID.removeValue(forKey: id)
          if let tid = entry.task?.taskIdentifier { self.byTaskID.removeValue(forKey: tid) }
        }
        self.lock.unlock()
      } else if entry.completed {
        finishDone = true
        finishError = entry.deferredError
        self.byID.removeValue(forKey: id)
        if let tid = entry.task?.taskIdentifier { self.byTaskID.removeValue(forKey: tid) }
        self.lock.unlock()
      } else {
        entry.credit += 1
        if entry.streamPaused {
          entry.streamPaused = false
          self.applyFlowHandOverHand(entry)
        } else {
          self.lock.unlock()
        }
      }

      if let chunk = chunkToSend {
        if let (kind, err) = finishError {
          self.emitChunk(id: id, data: chunk, done: false)
          self.emitFailed(id: id, kind: kind, message: err)
        } else {
          self.emitChunk(id: id, data: chunk, done: finishDone)
        }
      } else if finishDone {
        if let (kind, err) = finishError {
          self.emitFailed(id: id, kind: kind, message: err)
        } else {
          self.emitChunk(id: id, data: Data(), done: true)
        }
      }
    }
  }

  func pushBody(id: UInt64, data: UnsafeBufferPointer<UInt8>, eof: Bool) {
    let copy =
      data.count > 0 && data.baseAddress != nil
      ? Data(bytes: data.baseAddress!, count: data.count)
      : Data()
    lock.lock()
    guard let entry = byID[id], !entry.cancelled, !closed else {
      lock.unlock()
      return
    }
    if !copy.isEmpty {
      entry.uploadPending.append(copy)
      entry.uploadPendingBytes += copy.count
    }
    if eof {
      entry.uploadEof = true
    }
    entry.uploadWantInFlight = false
    lock.unlock()

    uploadQueue.async { [weak self, weak entry] in
      guard let self, let entry else { return }
      self.drainUpload(entry: entry)
    }
  }

  private func expire(entry: ActiveTask) {
    lock.lock()
    if entry.cancelled || byID[entry.id] !== entry {
      lock.unlock()
      return
    }
    entry.timedOut = true
    entry.streamPaused = false
    entry.filePaused = false
    cancelHandOverHand(entry)
  }

  func cancel(id: UInt64) {
    lock.lock()
    guard let entry = byID.removeValue(forKey: id) else {
      lock.unlock()
      return
    }
    entry.cancelled = true
    entry.streamPaused = false
    entry.filePaused = false
    entry.timer?.cancel()
    entry.timer = nil
    if let tid = entry.task?.taskIdentifier {
      byTaskID.removeValue(forKey: tid)
    }
    let fileQueue = entry.fileQueue
    cancelHandOverHand(entry)

    if let fileQueue {
      fileQueue.async { [weak self] in
        guard let self else { return }
        self.cleanupStagedFile(entry: entry)
      }
    } else {
      cleanupStagedFile(entry: entry)
    }
    uploadQueue.async { [weak self, weak entry] in
      guard let self, let entry else { return }
      self.closeUploadOutput(entry: entry, closeFile: true)
    }
  }

  private func cleanupStagedFile(entry: ActiveTask) {
    lock.lock()
    let handle = entry.stagedHandle
    let url = entry.stagedURL
    entry.stagedHandle = nil
    entry.stagedURL = nil
    lock.unlock()
    try? handle?.close()
    if let url { try? FileManager.default.removeItem(at: url) }
  }

  func close() {
    lock.lock()
    if closed {
      lock.unlock()
      return
    }
    closed = true
    let active = Array(byID.values)
    byID.removeAll()
    byTaskID.removeAll()
    for entry in active {
      entry.cancelled = true
      entry.streamPaused = false
      entry.filePaused = false
      entry.timer?.cancel()
      entry.timer = nil
    }
    let session = self.session
    lock.unlock()

    for entry in active {
      entry.flowLock.lock()
      if entry.actualSuspended {
        entry.actualSuspended = false
        entry.task?.resume()
      }
      entry.flowLock.unlock()
      if let fq = entry.fileQueue {
        fq.async { [weak self] in self?.cleanupStagedFile(entry: entry) }
      } else {
        cleanupStagedFile(entry: entry)
      }
    }
    session?.invalidateAndCancel()
    uploadQueue.async { [weak self] in
      guard let self else { return }
      for entry in active {
        self.closeUploadOutput(entry: entry, closeFile: true)
      }
    }
  }

  private func closeUploadOutput(entry: ActiveTask, closeFile: Bool = true) {
    lock.lock()
    let out = entry.uploadOutput
    entry.uploadOutput = nil
    if let out {
      byOutputStream.removeValue(forKey: ObjectIdentifier(out))
    }
    let file = closeFile ? entry.uploadFileHandle : nil
    if closeFile {
      entry.uploadFileHandle = nil
    }
    lock.unlock()
    if let out {
      out.delegate = nil
      CFWriteStreamSetDispatchQueue(out, nil)
      out.close()
    }
    try? file?.close()
  }

  private func drainUpload(entry: ActiveTask) {
    autoreleasepool {
      lock.lock()
      guard !entry.cancelled, !closed, let out = entry.uploadOutput else {
        lock.unlock()
        return
      }
      if let file = entry.uploadFileHandle {
        while out.hasSpaceAvailable && entry.uploadFileAt < entry.uploadFileEnd {
          let want = Int(
            min(Int64(entry.uploadFileBuffer.count), entry.uploadFileEnd - entry.uploadFileAt))
          let got = pread(file.fileDescriptor, &entry.uploadFileBuffer, want, entry.uploadFileAt)
          if got <= 0 {
            let err = got == 0 ? "upload file ended early" : String(cString: strerror(errno))
            entry.fileWriteError = err
            cancelHandOverHand(entry)
            return
          }
          let written = out.write(entry.uploadFileBuffer, maxLength: got)
          if written <= 0 {
            break
          }
          entry.uploadFileAt += Int64(written)
          entry.uploadStreamWritten += UInt64(written)
        }
        let finished = entry.uploadFileAt >= entry.uploadFileEnd
        lock.unlock()
        if finished {
          closeUploadOutput(entry: entry, closeFile: true)
        }
        return
      }

      while out.hasSpaceAvailable && !entry.uploadPending.isEmpty {
        let head = entry.uploadPending[0]
        let rem = head.count - entry.uploadPendingOffset
        if rem <= 0 {
          entry.uploadPending.removeFirst()
          entry.uploadPendingOffset = 0
          continue
        }
        let written: Int = head.withUnsafeBytes { raw in
          guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return 0 }
          return out.write(base.advanced(by: entry.uploadPendingOffset), maxLength: rem)
        }
        if written <= 0 {
          break
        }
        entry.uploadPendingOffset += written
        entry.uploadPendingBytes -= written
        entry.uploadStreamWritten += UInt64(written)
        if entry.uploadPendingOffset >= head.count {
          entry.uploadPending.removeFirst()
          entry.uploadPendingOffset = 0
        }
      }

      let shouldClose = entry.uploadEof && entry.uploadPending.isEmpty
      var wantMore = false
      if !shouldClose && !entry.uploadEof && !entry.uploadWantInFlight
        && entry.uploadPendingBytes < Self.uploadLowWaterBytes
      {
        entry.uploadWantInFlight = true
        wantMore = true
      }
      let id = entry.id
      lock.unlock()

      if shouldClose {
        closeUploadOutput(entry: entry, closeFile: true)
      } else if wantMore {
        emitBodyWant(id: id, maxBytes: Self.uploadBufferBytes)
      }
    }
  }

  func stream(_ aStream: Stream, handle eventCode: Stream.Event) {
    guard eventCode == .hasSpaceAvailable || eventCode == .openCompleted else { return }
    lock.lock()
    let entry = byOutputStream[ObjectIdentifier(aStream)]
    lock.unlock()
    guard let entry else { return }
    drainUpload(entry: entry)
  }

  // MARK: - URLSessionTaskDelegate & URLSessionDataDelegate

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    didSendBodyData bytesSent: Int64, totalBytesSent: Int64, totalBytesExpectedToSend: Int64
  ) {
    lock.lock()
    guard let entry = byTaskID[task.taskIdentifier], !entry.cancelled, !closed, entry.reportProgress
    else {
      lock.unlock()
      return
    }
    let done = UInt64(max(0, totalBytesSent))
    let total: UInt64? =
      totalBytesExpectedToSend > 0 ? UInt64(totalBytesExpectedToSend) : entry.uploadExpectedBytes
    entry.lastUploadReported = max(entry.lastUploadReported, done)
    let id = entry.id
    lock.unlock()
    emitProgress(id: id, upload: true, bytesDone: done, bytesTotal: total)
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    needNewBodyStream completionHandler: @escaping (InputStream?) -> Void
  ) {
    lock.lock()
    let entry = byTaskID[task.taskIdentifier]
    lock.unlock()
    guard let entry, !entry.cancelled else {
      completionHandler(nil)
      return
    }
    uploadQueue.async { [weak self, weak entry] in
      guard let self, let entry else {
        completionHandler(nil)
        return
      }
      self.closeUploadOutput(entry: entry, closeFile: false)
      var input: InputStream?
      var output: OutputStream?
      Stream.getBoundStreams(
        withBufferSize: Self.uploadBufferBytes, inputStream: &input, outputStream: &output)
      guard let out = output else {
        completionHandler(nil)
        return
      }
      self.lock.lock()
      entry.uploadOutput = out
      self.byOutputStream[ObjectIdentifier(out)] = entry
      let askInitial =
        entry.uploadFileHandle == nil && !entry.uploadEof && !entry.uploadWantInFlight
      if askInitial {
        entry.uploadWantInFlight = true
      }
      let id = entry.id
      self.lock.unlock()

      out.delegate = self
      CFWriteStreamSetDispatchQueue(out, self.uploadQueue)
      out.open()
      completionHandler(input)
      if askInitial {
        self.emitBodyWant(id: id, maxBytes: Self.uploadBufferBytes)
      }
      self.drainUpload(entry: entry)
    }
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    lock.lock()
    let entry = byTaskID[task.taskIdentifier]
    if let entry, !entry.cancelled {
      entry.redirectResponse = response
    }
    lock.unlock()
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask,
    didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    lock.lock()
    let entry = byTaskID[dataTask.taskIdentifier]
    guard let entry, !entry.cancelled, !closed else {
      lock.unlock()
      completionHandler(.cancel)
      return
    }
    guard let http = response as? HTTPURLResponse else {
      entry.fileWriteError = "non-HTTP response"
      lock.unlock()
      completionHandler(.cancel)
      return
    }
    let status = UInt16(clamping: http.statusCode)
    entry.headSent = true
    let hasEncoding = http.value(forHTTPHeaderField: "Content-Encoding") != nil
    entry.expectedLength = hasEncoding ? -1 : http.expectedContentLength
    let id = entry.id
    let destKind = entry.destKind
    let destPath = entry.destPath
    let finalUploadProgress: (UInt64, UInt64?)?
    if entry.reportProgress && entry.bodyKind != Self.bodyNone {
      let sent = max(
        entry.lastUploadReported,
        max(
          entry.uploadStreamWritten,
          max(UInt64(max(0, dataTask.countOfBytesSent)), entry.uploadExpectedBytes ?? 0)))
      if sent > entry.lastUploadReported || (sent == 0 && entry.uploadExpectedBytes == 0) {
        entry.lastUploadReported = sent
        finalUploadProgress = (sent, entry.uploadExpectedBytes)
      } else {
        finalUploadProgress = nil
      }
    } else {
      finalUploadProgress = nil
    }
    lock.unlock()

    // Stage download file OFF pool.lock so filesystem syscalls never stall other requests.
    if destKind == Self.destFile && (200..<300).contains(http.statusCode), let destPath {
      let destURL = URL(fileURLWithPath: destPath)
      let dirURL = destURL.deletingLastPathComponent()
      let staged = dirURL.appendingPathComponent(
        ".\(destURL.lastPathComponent).exact-part-\(UUID().uuidString)")
      do {
        try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: staged.path, contents: nil)
        let handle = try FileHandle(forWritingTo: staged)
        lock.lock()
        if entry.cancelled || closed {
          lock.unlock()
          try? handle.close()
          try? FileManager.default.removeItem(at: staged)
          completionHandler(.cancel)
          return
        }
        entry.stagedHandle = handle
        entry.stagedURL = staged
        lock.unlock()
      } catch {
        lock.lock()
        entry.fileWriteError =
          "cannot create download file \(destPath): \(error.localizedDescription)"
        lock.unlock()
        completionHandler(.cancel)
        return
      }
    }

    if let (done, total) = finalUploadProgress {
      emitProgress(id: id, upload: true, bytesDone: done, bytesTotal: total)
    }
    emitHead(id: id, status: status, fields: http.allHeaderFields)
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    autoreleasepool {
      var deliverNow: Data?
      var id: UInt64 = 0

      lock.lock()
      guard let entry = byTaskID[dataTask.taskIdentifier], !entry.cancelled, !closed else {
        lock.unlock()
        dataTask.cancel()
        return
      }
      id = entry.id
      entry.bytesReceived += Int64(data.count)

      if entry.destKind == Self.destFile {
        guard let fileQueue = entry.fileQueue, entry.stagedHandle != nil else {
          lock.unlock()
          return
        }
        let chunkSize = data.count
        entry.filePendingBytes += chunkSize
        if entry.filePendingBytes >= Self.maxFilePendingBytes && !entry.filePaused {
          entry.filePaused = true
          applyFlowHandOverHand(entry)
        } else {
          lock.unlock()
        }
        fileQueue.async { [weak self, weak entry] in
          guard let self, let entry else { return }
          self.writeFileChunk(entry: entry, data: data)
        }
        return
      }

      if let prev = entry.finalChunk {
        entry.finalChunk = nil
        entry.pendingChunks.append(prev)
      }
      var flowChanged = false
      if entry.credit > 0 {
        let completeKnown =
          entry.expectedLength >= 0 && entry.bytesReceived == entry.expectedLength
        if completeKnown && entry.pendingChunks.isEmpty && data.count <= 64 * 1024 {
          entry.finalChunk = data
        } else {
          entry.credit -= 1
          deliverNow = data
          if entry.credit == 0 && !completeKnown && !entry.streamPaused {
            entry.streamPaused = true
            flowChanged = true
          }
        }
      } else {
        entry.pendingChunks.append(data)
        if !entry.streamPaused {
          entry.streamPaused = true
          flowChanged = true
        }
      }
      if flowChanged {
        applyFlowHandOverHand(entry)
      } else {
        lock.unlock()
      }

      if let chunk = deliverNow {
        emitChunk(id: id, data: chunk, done: false)
      }
    }
  }

  private func writeFileChunk(entry: ActiveTask, data: Data) {
    autoreleasepool {
      lock.lock()
      guard !entry.cancelled, !closed, entry.fileWriteError == nil, let handle = entry.stagedHandle
      else {
        lock.unlock()
        return
      }
      let report = entry.reportProgress
      let expected = entry.expectedLength
      let id = entry.id
      lock.unlock()

      var writeErr: String?
      do {
        try handle.write(contentsOf: data)
      } catch {
        writeErr = "download write failed: \(error.localizedDescription)"
      }

      var progressToEmit: (UInt64, UInt64?)?
      lock.lock()
      entry.filePendingBytes = max(0, entry.filePendingBytes - data.count)
      if let writeErr {
        entry.fileWriteError = writeErr
        entry.filePaused = false
        cancelHandOverHand(entry)
        return
      }
      entry.fileBytesWritten += UInt64(data.count)
      if report {
        progressToEmit = (
          entry.fileBytesWritten, expected >= 0 ? UInt64(expected) : nil
        )
      }
      if entry.filePaused && entry.filePendingBytes <= Self.maxFilePendingBytes / 2 {
        entry.filePaused = false
        applyFlowHandOverHand(entry)
      } else {
        lock.unlock()
      }

      if let (done, total) = progressToEmit {
        emitProgress(id: id, upload: false, bytesDone: done, bytesTotal: total)
      }
    }
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics
  ) {
    lock.withLock { byTaskID[task.taskIdentifier]?.proof.collect(metrics) }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    lock.lock()
    let entry = byTaskID[task.taskIdentifier]
    guard let entry else {
      lock.unlock()
      return
    }
    entry.timer?.cancel()
    entry.timer = nil
    let isClosed = closed
    let cancelled = entry.cancelled
    let timedOut = entry.timedOut
    let destKind = entry.destKind
    let id = entry.id
    let redirectResp = entry.redirectResponse
    let headSent = entry.headSent
    let fileErr = entry.fileWriteError
    let hasPendingChunks = !entry.pendingChunks.isEmpty
    let hasUpload = entry.uploadOutput != nil || entry.uploadFileHandle != nil

    if cancelled || isClosed {
      byTaskID.removeValue(forKey: task.taskIdentifier)
      byID.removeValue(forKey: id)
      lock.unlock()
      if hasUpload {
        uploadQueue.async { [weak self] in self?.closeUploadOutput(entry: entry) }
      }
      return
    }

    let errPair: (UInt16, String)?
    if timedOut {
      errPair = (Self.netErrTimeout, "The request timed out.")
    } else if let fileErr {
      errPair = (Self.netErrOther, fileErr)
    } else if let error {
      errPair = (
        entry.proof.isUnsent(error) ? Self.netErrUnsent : Self.classifyError(error),
        error.localizedDescription
      )
    } else {
      errPair = nil
    }

    if destKind == Self.destStream
      && (hasPendingChunks || (entry.credit == 0 && entry.finalChunk == nil))
    {
      if let trailing = entry.finalChunk {
        entry.finalChunk = nil
        entry.pendingChunks.append(trailing)
      }
      entry.completed = true
      entry.deferredError = errPair
      byTaskID.removeValue(forKey: task.taskIdentifier)
      lock.unlock()
      if hasUpload {
        uploadQueue.async { [weak self] in self?.closeUploadOutput(entry: entry) }
      }
      return
    }

    let finalChunk = entry.finalChunk
    entry.finalChunk = nil
    byTaskID.removeValue(forKey: task.taskIdentifier)
    byID.removeValue(forKey: id)
    let fileQueue = entry.fileQueue
    let destPath = entry.destPath
    let http = redirectResp ?? (task.response as? HTTPURLResponse)
    let finalUploadProgress: (UInt64, UInt64?)?
    if errPair == nil && entry.reportProgress && entry.bodyKind != Self.bodyNone {
      let sent = max(
        entry.lastUploadReported,
        max(
          entry.uploadStreamWritten,
          max(UInt64(max(0, task.countOfBytesSent)), entry.uploadExpectedBytes ?? 0)))
      if sent > entry.lastUploadReported || (sent == 0 && entry.uploadExpectedBytes == 0) {
        entry.lastUploadReported = sent
        finalUploadProgress = (sent, entry.uploadExpectedBytes)
      } else {
        finalUploadProgress = nil
      }
    } else {
      finalUploadProgress = nil
    }
    lock.unlock()

    if hasUpload {
      uploadQueue.async { [weak self] in self?.closeUploadOutput(entry: entry) }
    }

    if let (done, total) = finalUploadProgress {
      emitProgress(id: id, upload: true, bytesDone: done, bytesTotal: total)
    }

    if destKind == Self.destFile, let fileQueue {
      // Wait behind all queued file writes before closing or publishing the staged file.
      fileQueue.async { [weak self] in
        guard let self else { return }
        self.finishFileDownload(
          entry: entry, id: id, http: http, headSent: headSent, destPath: destPath,
          initialErr: errPair)
      }
      return
    }

    if let (kind, errMessage) = errPair {
      emitFailed(id: id, kind: kind, message: errMessage)
      return
    }
    guard let http else {
      emitFailed(id: id, kind: Self.netErrProtocol, message: "non-HTTP response")
      return
    }
    if !headSent {
      emitHead(id: id, status: UInt16(clamping: http.statusCode), fields: http.allHeaderFields)
    }
    emitChunk(id: id, data: finalChunk ?? Data(), done: true)
  }

  private func finishFileDownload(
    entry: ActiveTask,
    id: UInt64,
    http: HTTPURLResponse?,
    headSent: Bool,
    destPath: String?,
    initialErr: (UInt16, String)?
  ) {
    lock.lock()
    let stagedHandle = entry.stagedHandle
    let stagedURL = entry.stagedURL
    let written = entry.fileBytesWritten
    let lateWriteErr = entry.fileWriteError
    let cancelled = entry.cancelled || closed
    entry.stagedHandle = nil
    entry.stagedURL = nil
    lock.unlock()

    try? stagedHandle?.close()
    if cancelled {
      if let stagedURL { try? FileManager.default.removeItem(at: stagedURL) }
      return
    }

    let errPair: (UInt16, String)? =
      initialErr ?? lateWriteErr.map { (Self.netErrOther, $0) }
    if let (kind, errMessage) = errPair {
      if let stagedURL { try? FileManager.default.removeItem(at: stagedURL) }
      emitFailed(id: id, kind: kind, message: errMessage)
      return
    }
    guard let http else {
      if let stagedURL { try? FileManager.default.removeItem(at: stagedURL) }
      emitFailed(id: id, kind: Self.netErrProtocol, message: "non-HTTP response")
      return
    }
    if !headSent {
      emitHead(id: id, status: UInt16(clamping: http.statusCode), fields: http.allHeaderFields)
    }
    if let stagedURL, let destPath, (200..<300).contains(http.statusCode) {
      let destURL = URL(fileURLWithPath: destPath)
      do {
        if FileManager.default.fileExists(atPath: destPath) {
          _ = try FileManager.default.replaceItemAt(destURL, withItemAt: stagedURL)
        } else {
          try FileManager.default.moveItem(at: stagedURL, to: destURL)
        }
        emitFileDone(id: id, bytesWritten: written)
      } catch {
        try? FileManager.default.removeItem(at: stagedURL)
        emitFailed(
          id: id, kind: Self.netErrOther,
          message: "cannot publish downloaded file: \(error.localizedDescription)")
      }
    } else {
      if let stagedURL { try? FileManager.default.removeItem(at: stagedURL) }
      emitFileDone(id: id, bytesWritten: 0)
    }
  }

  private static func classifyError(_ error: Error) -> UInt16 {
    let ns = error as NSError
    if ns.domain == NSURLErrorDomain {
      switch URLError.Code(rawValue: ns.code) {
      case .timedOut:
        return netErrTimeout
      case .cannotFindHost, .dnsLookupFailed:
        return netErrNameNotFound
      case .secureConnectionFailed,
        .serverCertificateHasBadDate,
        .serverCertificateUntrusted,
        .serverCertificateHasUnknownRoot,
        .serverCertificateNotYetValid,
        .clientCertificateRejected,
        .clientCertificateRequired:
        return netErrTls
      case .cannotConnectToHost,
        .networkConnectionLost,
        .notConnectedToInternet,
        .internationalRoamingOff,
        .dataNotAllowed,
        .callIsActive:
        return netErrNoConnection
      case .cancelled, .userCancelledAuthentication:
        return netErrCancelled
      case .badURL, .unsupportedURL:
        return netErrInvalidInput
      case .badServerResponse,
        .cannotDecodeRawData,
        .cannotDecodeContentData,
        .cannotParseResponse,
        .zeroByteResource,
        .dataLengthExceedsMaximum,
        .httpTooManyRedirects,
        .redirectToNonExistentLocation:
        return netErrProtocol
      default:
        break
      }
    }
    if ns.domain == NSPOSIXErrorDomain {
      switch Int32(ns.code) {
      case ETIMEDOUT: return netErrTimeout
      case ECONNREFUSED, ENETUNREACH, EHOSTUNREACH, ENETDOWN, ECONNRESET, ECONNABORTED, EPIPE:
        return netErrNoConnection
      case ECANCELED: return netErrCancelled
      default: break
      }
    }
    if let underlying = ns.userInfo[NSUnderlyingErrorKey] as? Error {
      let inner = classifyError(underlying)
      if inner != netErrOther { return inner }
    }
    return netErrOther
  }

  #if EXACT_BENCH_CA
    func urlSession(
      _ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
      completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
      if challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
        let trust = challenge.protectionSpace.serverTrust,
        let caPath = ProcessInfo.processInfo.environment["EXACT_BENCH_CA_DER"],
        let caData = try? Data(contentsOf: URL(fileURLWithPath: caPath)),
        let cert = SecCertificateCreateWithData(nil, caData as CFData)
      {
        SecTrustSetAnchorCertificates(trust, [cert] as CFArray)
        SecTrustSetAnchorCertificatesOnly(trust, true)
        if SecTrustEvaluateWithError(trust, nil) {
          completionHandler(.useCredential, URLCredential(trust: trust))
          return
        }
      }
      completionHandler(.performDefaultHandling, nil)
    }
  #endif

  func urlSession(
    _ session: URLSession, didBecomeInvalidWithError error: Error?
  ) {
    lock.lock()
    let shouldRelease = !released
    released = true
    self.session = nil
    lock.unlock()
    if shouldRelease {
      releaseContext(context)
    }
  }

  // MARK: - Event emission helpers

  private func emitHead(id: UInt64, status: UInt16, fields: [AnyHashable: Any]) {
    let encoded = encodeHeaders(fields)
    encoded.withUnsafeBufferPointer { buf in
      onEvent(context, id, Self.evHead, status, buf.baseAddress, buf.count, 0)
    }
  }

  private func emitChunk(id: UInt64, data: Data, done: Bool) {
    data.withUnsafeBytes { raw in
      onEvent(
        context, id, Self.evChunk, 0,
        raw.bindMemory(to: UInt8.self).baseAddress, raw.count, done ? 1 : 0)
    }
  }

  private func emitBodyWant(id: UInt64, maxBytes: Int) {
    onEvent(context, id, Self.evBodyWant, 0, nil, 0, UInt64(maxBytes))
  }

  private func emitProgress(id: UInt64, upload: Bool, bytesDone: UInt64, bytesTotal: UInt64?) {
    let status: UInt16 = upload ? 0 : 1
    if let total = bytesTotal {
      var le = total.littleEndian
      withUnsafeBytes(of: &le) { raw in
        onEvent(
          context, id, Self.evProgress, status,
          raw.bindMemory(to: UInt8.self).baseAddress, raw.count, bytesDone)
      }
    } else {
      onEvent(context, id, Self.evProgress, status, nil, 0, bytesDone)
    }
  }

  private func emitFileDone(id: UInt64, bytesWritten: UInt64) {
    onEvent(context, id, Self.evFileDone, 0, nil, 0, bytesWritten)
  }

  private func emitFailed(id: UInt64, kind: UInt16, message: String) {
    let bytes = Array(message.utf8)
    bytes.withUnsafeBufferPointer { buf in
      onEvent(context, id, Self.evFailed, kind, buf.baseAddress, buf.count, 0)
    }
  }
}

// MARK: - Binary header framing helpers

func readU32(_ buf: UnsafeBufferPointer<UInt8>, _ at: inout Int) -> Int? {
  guard at + 4 <= buf.count else { return nil }
  let v =
    UInt32(buf[at])
    | (UInt32(buf[at + 1]) << 8)
    | (UInt32(buf[at + 2]) << 16)
    | (UInt32(buf[at + 3]) << 24)
  at += 4
  return Int(v)
}

func readString(_ buf: UnsafeBufferPointer<UInt8>, _ at: inout Int) -> String? {
  guard let len = readU32(buf, &at), at + len <= buf.count else { return nil }
  let slice = UnsafeBufferPointer(start: buf.baseAddress?.advanced(by: at), count: len)
  at += len
  return String(decoding: slice, as: UTF8.self)
}

private func decodeHead(
  _ buf: UnsafeBufferPointer<UInt8>
) -> (url: String, method: String, headers: [(String, String)])? {
  var at = 0
  guard let url = readString(buf, &at),
    let method = readString(buf, &at),
    let count = readU32(buf, &at)
  else {
    return nil
  }
  var headers: [(String, String)] = []
  headers.reserveCapacity(count)
  for _ in 0..<count {
    guard let name = readString(buf, &at), let value = readString(buf, &at) else { return nil }
    headers.append((name, value))
  }
  return at == buf.count ? (url, method, headers) : nil
}

private func appendU32(_ value: UInt32, to out: inout [UInt8]) {
  out.append(UInt8(truncatingIfNeeded: value))
  out.append(UInt8(truncatingIfNeeded: value >> 8))
  out.append(UInt8(truncatingIfNeeded: value >> 16))
  out.append(UInt8(truncatingIfNeeded: value >> 24))
}

private func encodeHeaders(_ fields: [AnyHashable: Any]) -> [UInt8] {
  var out: [UInt8] = [0, 0, 0, 0]
  out.reserveCapacity(4 + fields.count * 40)
  var count: UInt32 = 0
  for (k, v) in fields {
    guard let name = k as? String, let value = v as? String else { continue }
    let nu = name.utf8
    let vu = value.utf8
    appendU32(UInt32(nu.count), to: &out)
    out.append(contentsOf: nu)
    appendU32(UInt32(vu.count), to: &out)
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

func openLibraryHTTP(
  _ context: UnsafeMutableRawPointer?,
  _ onEvent: LibraryHttpPool.OnEvent?,
  _ release: LibraryHttpPool.Release?
) -> UnsafeMutableRawPointer? {
  guard let onEvent, let release else { return nil }
  let pool = LibraryHttpPool(context: context, onEvent: onEvent, release: release)
  return Unmanaged.passRetained(pool).toOpaque()
}

func startLibraryHTTP(
  _ poolPtr: UnsafeMutableRawPointer?,
  _ id: UInt64,
  _ head: UnsafePointer<UInt8>?,
  _ headLen: Int,
  _ bodyKind: UInt8,
  _ body: UnsafePointer<UInt8>?,
  _ bodyLen: Int,
  _ bodyStart: UInt64,
  _ bodyLenOpt: Int64,
  _ destKind: UInt8,
  _ destPath: UnsafePointer<UInt8>?,
  _ destPathLen: Int,
  _ timeoutKind: UInt8,
  _ timeoutMs: UInt64
) {
  guard let poolPtr else { return }
  let pool = Unmanaged<LibraryHttpPool>.fromOpaque(poolPtr).takeUnretainedValue()
  pool.start(
    id: id,
    head: UnsafeBufferPointer(start: head, count: headLen),
    bodyKind: bodyKind,
    body: UnsafeBufferPointer(start: body, count: bodyLen),
    bodyStart: bodyStart,
    bodyLenOpt: bodyLenOpt,
    destKind: destKind,
    destPathBuf: UnsafeBufferPointer(start: destPath, count: destPathLen),
    timeoutKind: timeoutKind,
    timeoutMs: timeoutMs)
}

func readNextLibraryHTTP(_ poolPtr: UnsafeMutableRawPointer?, _ id: UInt64) {
  guard let poolPtr else { return }
  Unmanaged<LibraryHttpPool>.fromOpaque(poolPtr).takeUnretainedValue().readNext(id: id)
}

func pushBodyLibraryHTTP(
  _ poolPtr: UnsafeMutableRawPointer?,
  _ id: UInt64,
  _ data: UnsafePointer<UInt8>?,
  _ dataLen: Int,
  _ eof: Bool
) {
  guard let poolPtr else { return }
  Unmanaged<LibraryHttpPool>.fromOpaque(poolPtr).takeUnretainedValue().pushBody(
    id: id, data: UnsafeBufferPointer(start: data, count: dataLen), eof: eof)
}

func cancelLibraryHTTP(_ poolPtr: UnsafeMutableRawPointer?, _ id: UInt64) {
  guard let poolPtr else { return }
  Unmanaged<LibraryHttpPool>.fromOpaque(poolPtr).takeUnretainedValue().cancel(id: id)
}

func closeLibraryHTTP(_ poolPtr: UnsafeMutableRawPointer?) {
  guard let poolPtr else { return }
  Unmanaged<LibraryHttpPool>.fromOpaque(poolPtr).takeRetainedValue().close()
}

func makeLibraryHttpHooks() -> ExactLibraryHttpHooks {
  ExactLibraryHttpHooks(
    open: openLibraryHTTP,
    start: startLibraryHTTP,
    read_next: readNextLibraryHTTP,
    push_body: pushBodyLibraryHTTP,
    cancel: cancelLibraryHTTP,
    close: closeLibraryHTTP
  )
}

func installLibraryHTTP(_ worker: UnsafeMutableRawPointer) -> Bool {
  var httpHooks = makeLibraryHttpHooks()
  let dataDir =
    FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)
    .first?.path ?? NSTemporaryDirectory()
  let cachesDir =
    FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)
    .first?.path ?? NSTemporaryDirectory()
  let dataBytes = Array(dataDir.utf8)
  let cachesBytes = Array(cachesDir.utf8)
  if var transferHooks = makeLibraryTransferHooks() {
    return withUnsafePointer(to: &httpHooks) { hPtr in
      withUnsafePointer(to: &transferHooks) { tPtr in
        dataBytes.withUnsafeBufferPointer { dBuf in
          cachesBytes.withUnsafeBufferPointer { cBuf in
            exact_library_http_install(
              worker, hPtr, tPtr,
              dBuf.baseAddress, dBuf.count,
              cBuf.baseAddress, cBuf.count)
          }
        }
      }
    }
  }
  return withUnsafePointer(to: &httpHooks) { hPtr in
    dataBytes.withUnsafeBufferPointer { dBuf in
      cachesBytes.withUnsafeBufferPointer { cBuf in
        exact_library_http_install(
          worker, hPtr, nil,
          dBuf.baseAddress, dBuf.count,
          cBuf.baseAddress, cBuf.count)
      }
    }
  }
}
