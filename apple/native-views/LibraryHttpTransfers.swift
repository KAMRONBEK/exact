import Foundation
import ObjectiveC

#if os(iOS)
  import UIKit
#elseif os(watchOS)
  import WatchKit
#elseif canImport(AppKit)
  import AppKit
#endif

// Background URLSession transfer manager surviving suspension and relaunch for compiled app code
// on Apple hosts (LLP 1279, step 5b, P9, P12).
//
// - Persists its manifest in Application Support/exact-transfers with isExcludedFromBackup = true
//   and container-relative file paths so app updates relocating the container keep every record
//   valid.
// - Reconciles live system tasks asynchronously via DispatchGroup (never blocking init/main).
// - Refuses duplicate running IDs with E_ALREADY_RUNNING, supports forget(id), prunes finished
//   records older than 7 days or past 256 entries, and marks orphaned running records as failed.
// - Captures and persists upload response status, headers, and body (up to 4 MiB) across relaunch,
//   and treats non-2xx downloads as failed without writing or overwriting the destination file.
// - Attaches per-AppDelegate ExactLibraryTransfersHost (zero global mutable state, P12) to wire
//   application(_:handleEventsForBackgroundURLSession:completionHandler:) on iOS.

final class LibraryBackgroundTransferManager: NSObject, URLSessionDownloadDelegate,
  URLSessionDataDelegate, @unchecked Sendable
{
  typealias OnUpdate =
    @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void
  typealias Release = @convention(c) (UnsafeMutableRawPointer?) -> Void

  private static let maxFinishedRecords = 256
  private static let finishedTtlMs: UInt64 = 7 * 86_400 * 1_000
  private static let maxUploadReplyBodyBytes = 4 * 1024 * 1024

  struct StoredRecord: Codable {
    var id: String
    var direction: String
    var method: String
    var url: String
    var relativeFilePath: String?
    var filePath: String?
    var state: String
    var bytesDone: UInt64
    var bytesTotal: UInt64?
    var status: UInt16?
    var error: String?
    var responseHeaders: [[String]]?
    var responseBodyBase64: String?
    var updatedAtMs: UInt64?
  }

  struct WireRecord: Encodable {
    var id: String
    var direction: String
    var method: String
    var url: String
    var filePath: String
    var state: String
    var bytesDone: UInt64
    var bytesTotal: UInt64?
    var status: UInt16?
    var error: String?
    var responseHeaders: [[String]]
    var responseBodyBase64: String?
  }

  struct UpdatePayload: Encodable {
    var id: String
    var kind: String
    var bytesDone: UInt64
    var bytesTotal: UInt64?
    var status: UInt16?
    var error: String?
    var responseHeaders: [[String]]
    var responseBodyBase64: String?
  }

  private struct Listener {
    let context: UnsafeMutableRawPointer?
    let onUpdate: OnUpdate?
    let release: Release?
  }

  let identifier: String
  private let lock = NSLock()
  /// Held while listeners run and while they are removed or released, so each context outlives
  /// every call into it. Taken before `lock`.
  private let listenerLock = NSLock()
  private let containerRoot: String
  private let storeDirURL: URL
  private let storeURL: URL
  private let reconcileGroup = DispatchGroup()
  private var listeners: [UInt64: Listener] = [:]
  private var nextListenerId: UInt64 = 1
  private var session: URLSession!
  private var records: [String: StoredRecord] = [:]
  private var startedAfterInit: Set<String> = []
  private var tasksById: [String: URLSessionTask] = [:]
  private var uploadReplies: [String: Data] = [:]
  private struct Delivery {
    var needsEvents: Bool
    var needsWake: Bool
    let complete: () -> Void
  }

  // Session recreation can deliver the last event before the application delegate registers.
  private var finishedEarly = false
  private var expiredBeforeFinish = false
  private var deliveries: [UInt64: Delivery] = [:]
  private var released = false
  private var ownerRefs = 1

  init(
    identifier: String,
    storeDir: String,
    containerRoot: String = NSHomeDirectory(),
    context: UnsafeMutableRawPointer?,
    onUpdate: OnUpdate?,
    release: Release?
  ) {
    self.identifier = identifier
    self.containerRoot = Self.canonicalPath(containerRoot)
    let dir = URL(fileURLWithPath: storeDir)
    self.storeDirURL = dir
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    Self.excludeFromBackup(dir)
    self.storeURL = dir.appendingPathComponent("exact-bg-transfers.json")
    if onUpdate != nil || release != nil {
      self.listeners[1] = Listener(context: context, onUpdate: onUpdate, release: release)
      self.nextListenerId = 2
    }
    super.init()

    let now = Self.nowEpochMs()
    if let data = try? Data(contentsOf: storeURL),
      let saved = try? JSONDecoder().decode([StoredRecord].self, from: data)
    {
      for var rec in saved {
        if rec.updatedAtMs == nil { rec.updatedAtMs = now }
        records[rec.id] = rec
      }
      _ = pruneLocked(nowMs: now)
    }

    let config = URLSessionConfiguration.background(withIdentifier: identifier)
    config.sessionSendsLaunchEvents = true
    config.isDiscretionary = false
    config.httpCookieStorage = nil
    config.urlCache = nil
    let dq = DispatchQueue(
      label: "exact.library.bg.transfers", qos: .utility, autoreleaseFrequency: .workItem)
    let q = OperationQueue()
    q.name = "exact.library.bg.transfers"
    q.qualityOfService = .utility
    q.maxConcurrentOperationCount = 1
    q.underlyingQueue = dq
    self.session = URLSession(configuration: config, delegate: self, delegateQueue: q)

    // Reconcile surviving system tasks asynchronously so init() never blocks the caller or main
    // thread. Operations (which run off the turn thread) synchronize on reconcileGroup.
    reconcileGroup.enter()
    self.session.getAllTasks { [weak self] tasks in
      guard let self else { return }
      self.lock.lock()
      let nowMs = Self.nowEpochMs()
      var liveIds = Set<String>()
      for task in tasks {
        if let id = task.taskDescription, !id.isEmpty {
          liveIds.insert(id)
          self.tasksById[id] = task
          if var rec = self.records[id], rec.state == "queued" || rec.state == "running" {
            rec.state = "running"
            rec.bytesDone = UInt64(max(0, task.countOfBytesReceived + task.countOfBytesSent))
            rec.updatedAtMs = nowMs
            self.records[id] = rec
          }
        }
      }
      // Any persisted active record with no live system task (and not started since init) was lost.
      for (id, var rec) in self.records {
        if (rec.state == "queued" || rec.state == "running")
          && !liveIds.contains(id)
          && !self.startedAfterInit.contains(id)
        {
          rec.state = "failed"
          rec.error = rec.error ?? "transfer did not survive relaunch"
          rec.updatedAtMs = nowMs
          self.records[id] = rec
        }
      }
      _ = self.pruneLocked(nowMs: nowMs)
      self.persistLocked()
      self.lock.unlock()
      self.reconcileGroup.leave()
    }
  }

  private static func nowEpochMs() -> UInt64 {
    UInt64(max(0, Date().timeIntervalSince1970 * 1000.0))
  }

  private static func canonicalPath(_ path: String) -> String {
    let resolved = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().path
    if resolved.count > 1 && resolved.hasSuffix("/") {
      return String(resolved.dropLast())
    }
    return resolved
  }

  private static func excludeFromBackup(_ url: URL) {
    var mutable = url
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? mutable.setResourceValues(values)
  }

  private func splitContainerPath(_ path: String) -> (relative: String?, absolute: String?) {
    let resolved = Self.canonicalPath(path)
    let prefix = containerRoot == "/" ? "/" : containerRoot + "/"
    if resolved.hasPrefix(prefix) {
      let rel = String(resolved.dropFirst(prefix.count))
      if !rel.isEmpty {
        return (rel, nil)
      }
    }
    return (nil, path)
  }

  private func resolvedFilePath(for rec: StoredRecord) -> String {
    if let rel = rec.relativeFilePath, !rel.isEmpty {
      return URL(fileURLWithPath: containerRoot).appendingPathComponent(rel).path
    }
    return rec.filePath ?? ""
  }

  private func toWire(_ rec: StoredRecord) -> WireRecord {
    WireRecord(
      id: rec.id,
      direction: rec.direction,
      method: rec.method,
      url: rec.url,
      filePath: resolvedFilePath(for: rec),
      state: rec.state,
      bytesDone: rec.bytesDone,
      bytesTotal: rec.bytesTotal,
      status: rec.status,
      error: rec.error,
      responseHeaders: rec.responseHeaders ?? [],
      responseBodyBase64: rec.responseBodyBase64)
  }

  private func waitForReconcile() {
    _ = reconcileGroup.wait(timeout: .now() + .seconds(2))
  }

  private func pruneLocked(nowMs: UInt64) -> Bool {
    var changed = false
    let expired = records.values.filter { rec in
      rec.state != "queued" && rec.state != "running"
        && nowMs > (rec.updatedAtMs ?? nowMs)
        && (nowMs - (rec.updatedAtMs ?? nowMs)) > Self.finishedTtlMs
    }
    for rec in expired {
      records.removeValue(forKey: rec.id)
      changed = true
    }
    let finished = records.values
      .filter { $0.state != "queued" && $0.state != "running" }
      .sorted { ($0.updatedAtMs ?? 0) < ($1.updatedAtMs ?? 0) }
    if finished.count > Self.maxFinishedRecords {
      let dropCount = finished.count - Self.maxFinishedRecords
      for rec in finished.prefix(dropCount) {
        records.removeValue(forKey: rec.id)
        changed = true
      }
    }
    return changed
  }

  /// The owner token also distinguishes simultaneous tasks for one session identifier.
  fileprivate func receive(
    _ token: UInt64, completion: @escaping () -> Void,
    wake: ((String, LibraryBackgroundTransferManager, @escaping () -> Void) -> Void)?
  ) -> () -> Void {
    lock.lock()
    let launch = listeners.isEmpty ? wake : nil
    deliveries[token] = Delivery(
      needsEvents: !finishedEarly, needsWake: launch != nil, complete: completion)
    finishedEarly = false
    completeIfReady(token)
    lock.unlock()

    launch?(identifier, self) { [self] in
      lock.withLock {
        deliveries[token]?.needsWake = false
        completeIfReady(token)
      }
    }
    let expire = { [weak self] in
      guard let self else { return }
      self.lock.withLock { self.completeIfReady(token, expired: true) }
    }
    #if os(iOS)
      if launch != nil {
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(25), execute: expire)
      }
    #endif
    return expire
  }

  /// Remove under the session lock so expiry and either callback can race safely.
  private func completeIfReady(_ token: UInt64, expired: Bool = false) {
    guard let task = deliveries[token],
      expired || (!task.needsEvents && !task.needsWake)
    else { return }
    if task.needsEvents { expiredBeforeFinish = true }
    deliveries.removeValue(forKey: token)
    DispatchQueue.main.async { [self] in
      releaseOwner(listenerId: token)
      task.complete()
    }
  }

  /// Attaches an additional C listener (e.g. a windowless background task running alongside an
  /// open window) without disturbing existing listeners, returning the handle token to release.
  func addListener(
    context newCtx: UnsafeMutableRawPointer?,
    onUpdate newUpdate: OnUpdate?,
    release newRelease: Release?
  ) -> UInt64 {
    listenerLock.lock()
    defer { listenerLock.unlock() }
    lock.lock()
    let id = nextListenerId
    nextListenerId &+= 1
    if newUpdate != nil || newRelease != nil {
      listeners[id] = Listener(context: newCtx, onUpdate: newUpdate, release: newRelease)
    }
    ownerRefs += 1
    lock.unlock()
    return id
  }

  private func persistLocked() {
    let list = records.values.sorted { $0.id < $1.id }
    if let data = try? JSONEncoder().encode(list) {
      try? data.write(to: storeURL, options: .atomic)
      Self.excludeFromBackup(storeURL)
    }
  }

  private func emitUpdate(_ payload: UpdatePayload) {
    guard let data = try? JSONEncoder().encode(payload) else { return }
    listenerLock.lock()
    defer { listenerLock.unlock() }
    lock.lock()
    let active = Array(listeners.values)
    lock.unlock()
    guard !active.isEmpty else { return }
    data.withUnsafeBytes { raw in
      let base = raw.bindMemory(to: UInt8.self).baseAddress
      for listener in active {
        listener.onUpdate?(listener.context, base, raw.count)
      }
    }
  }

  private static func extractHeaders(_ response: URLResponse?) -> [[String]] {
    guard let http = response as? HTTPURLResponse else { return [] }
    var out: [[String]] = []
    out.reserveCapacity(http.allHeaderFields.count)
    for (k, v) in http.allHeaderFields {
      guard let name = k as? String, let value = v as? String else { continue }
      out.append([name, value])
    }
    out.sort { $0[0].lowercased() < $1[0].lowercased() }
    return out
  }

  enum StartOutcome {
    case ok(Data)
    case err(String)
  }

  func start(
    id: String,
    direction: String,
    method: String,
    url urlStr: String,
    headers: [(String, String)],
    filePath: String
  ) -> StartOutcome {
    waitForReconcile()
    guard let url = URL(string: urlStr) else {
      return .err("E_INVALID:invalid URL: \(urlStr)")
    }
    var req = URLRequest(url: url)
    req.httpMethod = method
    req.cachePolicy = .reloadIgnoringLocalCacheData
    req.httpShouldHandleCookies = false
    for (k, v) in headers {
      req.addValue(v, forHTTPHeaderField: k)
    }

    var bytesTotal: UInt64?
    var uploadFileURL: URL?
    if direction == "upload" {
      let fileURL = URL(fileURLWithPath: filePath)
      guard FileManager.default.fileExists(atPath: filePath) else {
        return .err("E_INVALID:upload file does not exist: \(filePath)")
      }
      if let attrs = try? FileManager.default.attributesOfItem(atPath: filePath),
        let size = (attrs[.size] as? NSNumber)?.uint64Value
      {
        bytesTotal = size
      }
      uploadFileURL = fileURL
    }

    let (relPath, absPath) = splitContainerPath(filePath)
    let nowMs = Self.nowEpochMs()

    lock.lock()
    if let existing = records[id], existing.state == "queued" || existing.state == "running" {
      lock.unlock()
      return .err("E_ALREADY_RUNNING:transfer '\(id)' is already running")
    }
    let task: URLSessionTask
    if let uploadFileURL {
      task = session.uploadTask(with: req, fromFile: uploadFileURL)
    } else {
      task = session.downloadTask(with: req)
    }
    task.taskDescription = id

    let rec = StoredRecord(
      id: id,
      direction: direction,
      method: method,
      url: urlStr,
      relativeFilePath: relPath,
      filePath: absPath,
      state: "running",
      bytesDone: 0,
      bytesTotal: bytesTotal,
      status: nil,
      error: nil,
      responseHeaders: nil,
      responseBodyBase64: nil,
      updatedAtMs: nowMs)
    records[id] = rec
    startedAfterInit.insert(id)
    tasksById[id] = task
    uploadReplies.removeValue(forKey: id)
    persistLocked()
    let wire = toWire(rec)
    lock.unlock()

    task.resume()
    guard let json = try? JSONEncoder().encode(wire) else {
      return .err("failed to encode transfer record")
    }
    return .ok(json)
  }

  func listJSON() -> Data {
    waitForReconcile()
    lock.lock()
    if pruneLocked(nowMs: Self.nowEpochMs()) {
      persistLocked()
    }
    let list = records.values.sorted { $0.id < $1.id }.map { toWire($0) }
    lock.unlock()
    return (try? JSONEncoder().encode(list)) ?? Data("[]".utf8)
  }

  func statusJSON(id: String) -> Data? {
    waitForReconcile()
    lock.lock()
    if pruneLocked(nowMs: Self.nowEpochMs()) {
      persistLocked()
    }
    let wire = records[id].map { toWire($0) }
    lock.unlock()
    guard let wire else { return nil }
    return try? JSONEncoder().encode(wire)
  }

  func cancel(id: String) -> Bool {
    waitForReconcile()
    lock.lock()
    guard var rec = records[id], rec.state == "queued" || rec.state == "running" else {
      lock.unlock()
      return false
    }
    let task = tasksById.removeValue(forKey: id)
    uploadReplies.removeValue(forKey: id)
    rec.state = "cancelled"
    rec.updatedAtMs = Self.nowEpochMs()
    records[id] = rec
    _ = pruneLocked(nowMs: rec.updatedAtMs ?? Self.nowEpochMs())
    persistLocked()
    lock.unlock()
    task?.cancel()
    emitUpdate(
      UpdatePayload(
        id: id, kind: "cancelled", bytesDone: rec.bytesDone, bytesTotal: rec.bytesTotal,
        status: nil, error: nil, responseHeaders: [], responseBodyBase64: nil))
    return true
  }

  func forget(id: String) -> Bool {
    waitForReconcile()
    lock.lock()
    guard let rec = records[id], rec.state != "queued" && rec.state != "running" else {
      lock.unlock()
      return false
    }
    records.removeValue(forKey: id)
    persistLocked()
    lock.unlock()
    return true
  }

  func releaseOwner(listenerId: UInt64? = nil) {
    listenerLock.lock()
    defer { listenerLock.unlock() }
    lock.lock()
    let removed = listenerId.flatMap { listeners.removeValue(forKey: $0) }
    ownerRefs -= 1
    let shouldInvalidate = ownerRefs <= 0
    if !shouldInvalidate {
      lock.unlock()
      if let rel = removed?.release { rel(removed?.context) }
      return
    }
    let sess = session
    lock.unlock()
    if let rel = removed?.release { rel(removed?.context) }
    sess?.finishTasksAndInvalidate()
  }

  // MARK: - URLSessionDownloadDelegate & URLSessionDataDelegate

  func urlSession(
    _ session: URLSession, downloadTask: URLSessionDownloadTask,
    didWriteData bytesWritten: Int64, totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64
  ) {
    guard let id = downloadTask.taskDescription else { return }
    let done = UInt64(max(0, totalBytesWritten))
    let total: UInt64? = totalBytesExpectedToWrite > 0 ? UInt64(totalBytesExpectedToWrite) : nil
    lock.lock()
    if var rec = records[id] {
      rec.bytesDone = done
      rec.bytesTotal = total
      rec.updatedAtMs = Self.nowEpochMs()
      records[id] = rec
    }
    lock.unlock()
    emitUpdate(
      UpdatePayload(
        id: id, kind: "progress", bytesDone: done, bytesTotal: total, status: nil, error: nil,
        responseHeaders: [], responseBodyBase64: nil))
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    didSendBodyData bytesSent: Int64, totalBytesSent: Int64, totalBytesExpectedToSend: Int64
  ) {
    guard let id = task.taskDescription else { return }
    let done = UInt64(max(0, totalBytesSent))
    let total: UInt64? = totalBytesExpectedToSend > 0 ? UInt64(totalBytesExpectedToSend) : nil
    lock.lock()
    if var rec = records[id] {
      rec.bytesDone = done
      rec.bytesTotal = total
      rec.updatedAtMs = Self.nowEpochMs()
      records[id] = rec
    }
    lock.unlock()
    emitUpdate(
      UpdatePayload(
        id: id, kind: "progress", bytesDone: done, bytesTotal: total, status: nil, error: nil,
        responseHeaders: [], responseBodyBase64: nil))
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    guard let id = dataTask.taskDescription else { return }
    lock.lock()
    var buf = uploadReplies[id] ?? Data()
    let remaining = Self.maxUploadReplyBodyBytes - buf.count
    if remaining > 0 {
      if data.count <= remaining {
        buf.append(data)
      } else {
        buf.append(data.prefix(remaining))
      }
      uploadReplies[id] = buf
    }
    lock.unlock()
  }

  func urlSession(
    _ session: URLSession, downloadTask: URLSessionDownloadTask,
    didFinishDownloadingTo location: URL
  ) {
    guard let id = downloadTask.taskDescription else { return }
    let status = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 200
    let headers = Self.extractHeaders(downloadTask.response)
    lock.lock()
    guard let rec = records[id] else {
      lock.unlock()
      return
    }
    let destPath = resolvedFilePath(for: rec)
    lock.unlock()

    var moveErr: String?
    var size: UInt64 = 0
    let okStatus = (200..<300).contains(status)
    if okStatus {
      let destURL = URL(fileURLWithPath: destPath)
      do {
        try FileManager.default.createDirectory(
          at: destURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        if FileManager.default.fileExists(atPath: destPath) {
          _ = try FileManager.default.replaceItemAt(destURL, withItemAt: location)
        } else {
          try FileManager.default.moveItem(at: location, to: destURL)
        }
        if let attrs = try? FileManager.default.attributesOfItem(atPath: destPath),
          let n = (attrs[.size] as? NSNumber)?.uint64Value
        {
          size = n
        }
      } catch {
        moveErr = "cannot save background download: \(error.localizedDescription)"
      }
    } else {
      moveErr = "HTTP status \(status)"
    }
    lock.lock()
    if var cur = records[id] {
      cur.status = UInt16(clamping: status)
      cur.responseHeaders = headers
      cur.bytesDone = okStatus && moveErr == nil ? size : 0
      cur.updatedAtMs = Self.nowEpochMs()
      if let moveErr {
        cur.state = "failed"
        cur.error = moveErr
      } else {
        cur.state = "completed"
      }
      records[id] = cur
      persistLocked()
    }
    lock.unlock()
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    guard let id = task.taskDescription else { return }
    let httpResp = task.response as? HTTPURLResponse
    let headers = Self.extractHeaders(task.response)

    lock.lock()
    tasksById.removeValue(forKey: id)
    let replyData = uploadReplies.removeValue(forKey: id)
    guard var rec = records[id] else {
      lock.unlock()
      return
    }
    if rec.state == "cancelled" {
      lock.unlock()
      return
    }
    let nowMs = Self.nowEpochMs()
    rec.updatedAtMs = nowMs
    if !headers.isEmpty {
      rec.responseHeaders = headers
    }
    let update: UpdatePayload
    if let error {
      rec.state = "failed"
      rec.error = error.localizedDescription
      if let code = httpResp?.statusCode {
        rec.status = UInt16(clamping: code)
      }
      update = UpdatePayload(
        id: id, kind: "failed", bytesDone: rec.bytesDone, bytesTotal: rec.bytesTotal,
        status: rec.status, error: rec.error, responseHeaders: rec.responseHeaders ?? [],
        responseBodyBase64: nil)
    } else if rec.state == "failed" {
      update = UpdatePayload(
        id: id, kind: "failed", bytesDone: rec.bytesDone, bytesTotal: rec.bytesTotal,
        status: rec.status, error: rec.error, responseHeaders: rec.responseHeaders ?? [],
        responseBodyBase64: nil)
    } else {
      let status = UInt16(clamping: httpResp?.statusCode ?? Int(rec.status ?? 200))
      rec.status = status
      if rec.direction == "download" && !(200..<300).contains(Int(status)) {
        rec.state = "failed"
        rec.error = "HTTP status \(status)"
        rec.bytesDone = 0
        update = UpdatePayload(
          id: id, kind: "failed", bytesDone: 0, bytesTotal: rec.bytesTotal,
          status: status, error: rec.error, responseHeaders: rec.responseHeaders ?? [],
          responseBodyBase64: nil)
      } else {
        rec.state = "completed"
        if rec.direction == "upload" {
          rec.bytesDone = max(rec.bytesDone, UInt64(max(0, task.countOfBytesSent)))
          rec.responseBodyBase64 = (replyData ?? Data()).base64EncodedString()
        }
        update = UpdatePayload(
          id: id, kind: "completed", bytesDone: rec.bytesDone, bytesTotal: rec.bytesTotal,
          status: status, error: nil, responseHeaders: rec.responseHeaders ?? [],
          responseBodyBase64: rec.responseBodyBase64)
      }
    }
    records[id] = rec
    _ = pruneLocked(nowMs: nowMs)
    persistLocked()
    lock.unlock()
    emitUpdate(update)
  }

  func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
    lock.withLock {
      finishedEarly = deliveries.isEmpty && !expiredBeforeFinish
      expiredBeforeFinish = false
      for token in deliveries.keys {
        deliveries[token]?.needsEvents = false
        completeIfReady(token)
      }
    }
  }

  func urlSession(_ session: URLSession, didBecomeInvalidWithError error: Error?) {
    listenerLock.lock()
    defer { listenerLock.unlock() }
    lock.lock()
    let shouldRelease = !released
    released = true
    let remaining = Array(listeners.values)
    listeners.removeAll()
    self.session = nil
    lock.unlock()
    if shouldRelease {
      for listener in remaining {
        listener.release?(listener.context)
      }
    }
  }
}

// MARK: - Per-AppDelegate background transfer host (zero global mutable state, P12)

private let libraryTransfersHostKey = unsafeBitCast(
  ExactLibraryTransfersHost.self, to: UnsafeRawPointer.self)

final class ExactLibraryTransfersHost: NSObject, @unchecked Sendable {
  private let lock = NSLock()
  /// One manager for each identifier, kept as long as the app runs. iOS allows one background
  /// session for an identifier, and a closing one traps when a transfer is started on it, so a
  /// window or background run that ends leaves the session open for the next.
  private var managers: [String: LibraryBackgroundTransferManager] = [:]

  static func attached(to owner: AnyObject) -> ExactLibraryTransfersHost {
    if let existing = objc_getAssociatedObject(owner, libraryTransfersHostKey)
      as? ExactLibraryTransfersHost
    {
      return existing
    }
    let created = ExactLibraryTransfersHost()
    objc_setAssociatedObject(
      owner, libraryTransfersHostKey, created, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return created
  }

  /// The manager of `identifier`, and the listener's token in it.
  func open(
    identifier: String,
    storeDir: String,
    context: UnsafeMutableRawPointer? = nil,
    onUpdate: LibraryBackgroundTransferManager.OnUpdate? = nil,
    release: LibraryBackgroundTransferManager.Release? = nil
  ) -> (LibraryBackgroundTransferManager, UInt64) {
    lock.lock()
    if let live = managers[identifier] {
      lock.unlock()
      return (live, live.addListener(context: context, onUpdate: onUpdate, release: release))
    }
    defer { lock.unlock() }
    let created = LibraryBackgroundTransferManager(
      identifier: identifier, storeDir: storeDir, context: context,
      onUpdate: onUpdate, release: release)
    _ = created.addListener(context: nil, onUpdate: nil, release: nil)
    managers[identifier] = created
    return (created, 1)
  }

  @discardableResult
  func handleBackgroundURLSession(
    identifier: String,
    storeDir: String,
    completionHandler: @escaping () -> Void,
    wakeLibrary: ((String, LibraryBackgroundTransferManager, @escaping () -> Void) -> Void)?
  ) -> () -> Void {
    let (manager, token) = open(identifier: identifier, storeDir: storeDir)
    return manager.receive(token, completion: completionHandler, wake: wakeLibrary)
  }
}

func defaultLibraryTransferIdentifier() -> String {
  "exact.app.transfers.\(Bundle.main.bundleIdentifier ?? "app")"
}

func defaultLibraryTransferStoreDir() -> String {
  let appSupport =
    FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    ?? URL(fileURLWithPath: NSTemporaryDirectory())
  return appSupport.appendingPathComponent("exact-transfers").path
}

@discardableResult
func exactHandleLibraryBackgroundURLSession(
  _ owner: AnyObject,
  identifier: String,
  completionHandler: @escaping () -> Void,
  wakeLibrary: ((String, LibraryBackgroundTransferManager, @escaping () -> Void) -> Void)? = nil
) -> () -> Void {
  let host = ExactLibraryTransfersHost.attached(to: owner)
  return host.handleBackgroundURLSession(
    identifier: identifier,
    storeDir: defaultLibraryTransferStoreDir(),
    completionHandler: completionHandler,
    wakeLibrary: wakeLibrary)
}

// MARK: - Background transfer C FFI entry points

func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? {
  ExactLibraryTransferHooks(
    open: openLibraryTransfers,
    start: startLibraryTransfer,
    list: listLibraryTransfers,
    status: statusLibraryTransfer,
    cancel: cancelLibraryTransfer,
    forget: forgetLibraryTransfer,
    close: closeLibraryTransfers
  )
}

private final class LibraryTransferHandle {
  let manager: LibraryBackgroundTransferManager
  let listenerId: UInt64

  init(manager: LibraryBackgroundTransferManager, listenerId: UInt64) {
    self.manager = manager
    self.listenerId = listenerId
  }
}

private func currentTransfersHost() -> ExactLibraryTransfersHost? {
  #if os(iOS)
    if Thread.isMainThread {
      return MainActor.assumeIsolated {
        UIApplication.shared.delegate.map { ExactLibraryTransfersHost.attached(to: $0) }
      }
    }
    var host: ExactLibraryTransfersHost?
    DispatchQueue.main.sync {
      host = UIApplication.shared.delegate.map { ExactLibraryTransfersHost.attached(to: $0) }
    }
    return host
  #elseif os(watchOS)
    let current = { @MainActor in ExactLibraryTransfersHost.attached(to: WKApplication.shared()) }
    if Thread.isMainThread { return MainActor.assumeIsolated(current) }
    return DispatchQueue.main.sync { current() }
  #elseif canImport(AppKit)
    if Thread.isMainThread {
      return MainActor.assumeIsolated {
        NSApp?.delegate.map { ExactLibraryTransfersHost.attached(to: $0) }
      }
    }
    // Only hop to `DispatchQueue.main` when an AppKit run loop is actually pumping it;
    // headless test/CLI hosts leave `NSApp` nil or not running, where `main.sync` deadlocks.
    guard let app = NSApp, app.isRunning else { return nil }
    var host: ExactLibraryTransfersHost?
    DispatchQueue.main.sync {
      host = app.delegate.map { ExactLibraryTransfersHost.attached(to: $0) }
    }
    return host
  #else
    return nil
  #endif
}

func openLibraryTransfers(
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int,
  _ dirPtr: UnsafePointer<UInt8>?, _ dirLen: Int,
  _ context: UnsafeMutableRawPointer?,
  _ onUpdate: LibraryBackgroundTransferManager.OnUpdate?,
  _ release: LibraryBackgroundTransferManager.Release?
) -> UnsafeMutableRawPointer? {
  guard let onUpdate, let release else { return nil }
  let identifier =
    idPtr != nil && idLen > 0
    ? String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
    : defaultLibraryTransferIdentifier()
  let storeDir =
    dirPtr != nil && dirLen > 0
    ? String(decoding: UnsafeBufferPointer(start: dirPtr, count: dirLen), as: UTF8.self)
    : defaultLibraryTransferStoreDir()

  if let host = currentTransfersHost() {
    let (manager, token) = host.open(
      identifier: identifier, storeDir: storeDir, context: context,
      onUpdate: onUpdate, release: release)
    return Unmanaged.passRetained(LibraryTransferHandle(manager: manager, listenerId: token))
      .toOpaque()
  }

  let mgr = LibraryBackgroundTransferManager(
    identifier: identifier, storeDir: storeDir, context: context,
    onUpdate: onUpdate, release: release)
  return Unmanaged.passRetained(LibraryTransferHandle(manager: mgr, listenerId: 1)).toOpaque()
}

func startLibraryTransfer(
  _ mgrPtr: UnsafeMutableRawPointer?,
  _ specPtr: UnsafePointer<UInt8>?, _ specLen: Int,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  guard let mgrPtr, let outCb else { return }
  let mgr = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeUnretainedValue().manager
  let buf = UnsafeBufferPointer(start: specPtr, count: specLen)
  var at = 0
  guard let id = readString(buf, &at),
    let direction = readString(buf, &at),
    let method = readString(buf, &at),
    let url = readString(buf, &at),
    let filePath = readString(buf, &at),
    let hCount = readU32(buf, &at)
  else {
    let msg = Array("E_INVALID:malformed transfer spec".utf8)
    msg.withUnsafeBufferPointer { outCb(outCtx, false, $0.baseAddress, $0.count) }
    return
  }
  var headers: [(String, String)] = []
  headers.reserveCapacity(hCount)
  for _ in 0..<hCount {
    guard let k = readString(buf, &at), let v = readString(buf, &at) else {
      let msg = Array("E_INVALID:malformed transfer headers".utf8)
      msg.withUnsafeBufferPointer { outCb(outCtx, false, $0.baseAddress, $0.count) }
      return
    }
    headers.append((k, v))
  }
  switch mgr.start(
    id: id, direction: direction, method: method, url: url, headers: headers, filePath: filePath)
  {
  case .ok(let json):
    json.withUnsafeBytes { raw in
      outCb(outCtx, true, raw.bindMemory(to: UInt8.self).baseAddress, raw.count)
    }
  case .err(let msg):
    let bytes = Array(msg.utf8)
    bytes.withUnsafeBufferPointer { outCb(outCtx, false, $0.baseAddress, $0.count) }
  }
}

func listLibraryTransfers(
  _ mgrPtr: UnsafeMutableRawPointer?,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  guard let mgrPtr, let outCb else { return }
  let mgr = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeUnretainedValue().manager
  let json = mgr.listJSON()
  json.withUnsafeBytes { raw in
    outCb(outCtx, true, raw.bindMemory(to: UInt8.self).baseAddress, raw.count)
  }
}

func statusLibraryTransfer(
  _ mgrPtr: UnsafeMutableRawPointer?,
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int,
  _ outCtx: UnsafeMutableRawPointer?,
  _ outCb: (@convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void)?
) {
  guard let mgrPtr, let outCb else { return }
  let mgr = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeUnretainedValue().manager
  let id = String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
  if let json = mgr.statusJSON(id: id) {
    json.withUnsafeBytes { raw in
      outCb(outCtx, true, raw.bindMemory(to: UInt8.self).baseAddress, raw.count)
    }
  } else {
    outCb(outCtx, true, nil, 0)
  }
}

func cancelLibraryTransfer(
  _ mgrPtr: UnsafeMutableRawPointer?,
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int
) -> Bool {
  guard let mgrPtr else { return false }
  let mgr = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeUnretainedValue().manager
  let id = String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
  return mgr.cancel(id: id)
}

func forgetLibraryTransfer(
  _ mgrPtr: UnsafeMutableRawPointer?,
  _ idPtr: UnsafePointer<UInt8>?, _ idLen: Int
) -> Bool {
  guard let mgrPtr else { return false }
  let mgr = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeUnretainedValue().manager
  let id = String(decoding: UnsafeBufferPointer(start: idPtr, count: idLen), as: UTF8.self)
  return mgr.forget(id: id)
}

func closeLibraryTransfers(_ mgrPtr: UnsafeMutableRawPointer?) {
  guard let mgrPtr else { return }
  let handle = Unmanaged<LibraryTransferHandle>.fromOpaque(mgrPtr).takeRetainedValue()
  handle.manager.releaseOwner(listenerId: handle.listenerId)
}
