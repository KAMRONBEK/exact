import CoreFoundation
import CryptoKit
import Dispatch
import Foundation

#if MAC_QUIT_HTTP
  import AppKit
#endif

private func carrierText(_ get: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var n = 0
  guard let p = get(&n) else {
    fatalError("transport boundary returned no bytes; inspect the session")
  }
  return String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
}
private func carrierProtocol<T>(
  _ carrier: T, _ task: URLSessionTask, _ metrics: URLSessionTaskMetrics
) {}
#if CARRIER_CHECK || DEVELOPMENT
  extension Array {
    /// An app with a live feed can run for days, so a list keeps only its latest records.
    fileprivate mutating func keep(_ record: Element) {
      if count == 512 { removeFirst(256) }
      append(record)
    }
  }
#endif
#if !CARRIER_CHECK && !DEVELOPMENT
  private struct PreloadKey: Hashable {
    let method: String
    let url: String
    let headers: [String]
    let body: Data
  }
  private final class PreloadEntry {
    var task: URLSessionDataTask?
    var done = false
    var response: HTTPURLResponse?
    var body = Data()
    var message: String?
    var kind: UInt32 = 0
  }
  /// Method, address, headers, body, and the milliseconds the source allows or 0.
  private typealias LaunchRow = (String, String, [(String, String)], Data, UInt32)
  private final class CollectedLaunchRequests {
    var items: [LaunchRow] = []
  }
#endif
public final class URLCarrier: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  private var engine: UnsafeMutableRawPointer?, changed: (() -> Void)?
  let queue: DispatchQueue
  private let wire = DispatchQueue(label: "Exact URLSession")
  private let admission = NSLock()
  #if MAC_HEADER_SECRETS
    private var headerSeal = ""
    private var issued: [Int: [Data]] = [:]
  #endif
  private var live: Set<UInt64> = []
  let turn = DispatchSpecificKey<Bool>()
  private var client: URLSession!, observer: CFRunLoopObserver?
  private var closed = false
  #if CARRIER_DATA_ONLY
    private var picture: ((UnsafeMutableRawPointer) -> ((Data) -> Data?)?)? { nil }
    private struct Pending {
      let raw: UnsafeMutableRawPointer
      var picture: ((Data) -> Data?)? { nil }
      init(raw: UnsafeMutableRawPointer, picture _: ((Data) -> Data?)?) {
        self.raw = raw
      }
    }
  #else
    public var picture: ((UnsafeMutableRawPointer) -> ((Data) -> Data?)?)?
    private typealias Pending = (raw: UnsafeMutableRawPointer, picture: ((Data) -> Data?)?)
  #endif
  /// Runs after each pump, so after each turn, also one that sends and answers nothing.
  public var pumped: (() -> Void)?
  #if KEPT_PICTURES
    public var keptPictures: KeptPictures!
    private var saving: [UInt64: KeptPictures.Request] = [:]
  #endif
  private var tasks: [UInt64: URLSessionDataTask] = [:]
  private var requests: [Int: Pending] = [:]
  private var bodies: [Int: Data] = [:], refusals: [Int: String] = [:]
  var responses: [Int: HTTPURLResponse] = [:]
  private var proofs: [Int: RequestProof] = [:]
  #if !CARRIER_CHECK && !DEVELOPMENT
    private var preloadsByKey: [PreloadKey: PreloadEntry] = [:]
    private var preloadsByTask: [Int: PreloadEntry] = [:]
    private var verifiedExlsPlanURL: URL?
  #endif
  #if CARRIER_CHECK || DEVELOPMENT
    public var origin = ""
    public var didPump: ((Bool, Double) -> Void)?, didDeliver: (() -> Void)?
    public var didWait: ((Double) -> Void)?, didStart: ((Double) -> Void)?
    public var seed = "", released: [[String: Any]] = [], cancelled: [UInt64] = [],
      deliveries: [String] = [], answers: [String] = [], violations: [String] = []
    public var waiter: (() -> Void)?, sent = 0, delivered = 0, waited = 0
  #endif
  public init(queue: DispatchQueue) {
    self.queue = queue
    super.init()
    queue.setSpecific(key: turn, value: true)
    wire.async { [self] in
      let configuration = URLSessionConfiguration.ephemeral
      configuration.urlCache = nil
      configuration.httpCookieStorage = nil
      configuration.urlCredentialStorage = nil
      configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
      configuration.timeoutIntervalForRequest = 30
      configuration.timeoutIntervalForResource = 120
      let delegates = OperationQueue()
      delegates.maxConcurrentOperationCount = 1
      delegates.underlyingQueue = wire
      client = URLSession(configuration: configuration, delegate: self, delegateQueue: delegates)
    }
  }
  #if CARRIER_CHECK || DEVELOPMENT
    public convenience init(
      session: UnsafeMutableRawPointer, queue: DispatchQueue, changed: @escaping () -> Void
    ) {
      self.init(queue: queue)
      attach(session: session, changed: changed)
    }
  #endif
  public func attach(session: UnsafeMutableRawPointer, changed: @escaping () -> Void) {
    precondition(engine == nil && !closed, "attach a fresh transport to one session")
    engine = session
    self.changed = changed
  }
  public func install() {
    observer = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0
    ) { [weak self] _, _ in
      guard let self else { return }
      #if CARRIER_CHECK || DEVELOPMENT
        if let first = self.didWait {
          self.didWait = nil
          first(Date().timeIntervalSince1970)
        }
      #endif
      self.pump()
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
  }
  public func close() {
    guard !closed else { return }
    admission.withLock { live.removeAll() }
    closed = true
    if let observer = observer { CFRunLoopObserverInvalidate(observer) }
    observer = nil
    wire.async { [self] in
      #if !CARRIER_CHECK && !DEVELOPMENT
        preloadsByKey.removeAll()
        preloadsByTask.removeAll()
      #endif
      client.invalidateAndCancel()
      client = nil
    }
  }
  #if !CARRIER_CHECK && !DEVELOPMENT
    public func preload(planURL: URL?, location: String) {
      guard let planURL else { return }
      wire.async { [self] in
        guard !closed, verifiedExlsPlanURL != planURL,
          let data = try? Data(contentsOf: planURL), !data.isEmpty
        else {
          return
        }
        preloadPlanData(data, location: location)
      }
    }
    public func preload(planData: Data, location: String) {
      guard !planData.isEmpty else { return }
      wire.async { [self] in
        guard !closed else { return }
        preloadPlanData(planData, location: location)
      }
    }
    /// Fire pre-URL, guard-safe requests directly from baked `launch.exls` bytes (`LLP 1240.002` D3).
    /// When `planURL` is supplied, verifies the 8-byte SHA-256 plan digest prefix fail-closed.
    public func preload(exlsURL: URL?, planURL: URL? = nil) {
      guard let exlsURL else { return }
      wire.async { [self] in
        guard !closed, let client, let data = try? Data(contentsOf: exlsURL) else { return }
        let planBytes = planURL.map { try? Data(contentsOf: $0) }
        if case .some(nil) = planBytes { return }
        guard let decoded = Self.decodeExls(data, planData: planBytes ?? nil) else { return }
        // Only skip a later bundled plan read for this URL when its digest was verified
        // and bit 1 (deferred or unencodable rows) is clear.
        verifiedExlsPlanURL = (planBytes != nil && (decoded.flags & 2) == 0) ? planURL : nil
        for row in decoded.rows { startPreload(client, row) }
      }
    }
    private func preloadPlanData(_ data: Data, location: String) {
      guard !closed, let client else { return }
      let collected = CollectedLaunchRequests()
      let loc = Array(location.utf8)
      data.withUnsafeBytes { rawPlan in
        loc.withUnsafeBufferPointer { rawLoc in
          exact_carrier_launch_requests(
            rawPlan.bindMemory(to: UInt8.self).baseAddress, data.count, rawLoc.baseAddress,
            rawLoc.count, Unmanaged.passUnretained(collected).toOpaque()
          ) { ctx, limit, m, mLen, u, uLen, h, hLen, b, bLen in
            guard let ctx, let m, let u else { return }
            let method = String(
              decoding: UnsafeBufferPointer(start: m, count: mLen), as: UTF8.self)
            let url = String(decoding: UnsafeBufferPointer(start: u, count: uLen), as: UTF8.self)
            var pairs: [(String, String)] = []
            if let h, hLen > 0 {
              let parts = UnsafeBufferPointer(start: h, count: hLen).split(
                separator: 0, omittingEmptySubsequences: false)
              var i = 0
              while i + 1 < parts.count {
                let k = String(decoding: parts[i], as: UTF8.self)
                let v = String(decoding: parts[i + 1], as: UTF8.self)
                if !k.isEmpty { pairs.append((k, v)) }
                i += 2
              }
            }
            let body = (b != nil && bLen > 0) ? Data(bytes: b!, count: bLen) : Data()
            Unmanaged<CollectedLaunchRequests>.fromOpaque(ctx).takeUnretainedValue().items.append(
              (method, url, pairs, body, limit))
          }
        }
      }
      for row in collected.items { startPreload(client, row) }
    }
    private func startPreload(_ client: URLSession, _ row: LaunchRow) {
      let (method, address, hdrs, reqBody, limit) = row
      guard let url = URL(string: address),
        ["https", "http"].contains(url.scheme?.lowercased() ?? "")
      else { return }
      let key = PreloadKey(
        method: method,
        url: address,
        headers: hdrs.compactMap {
          let lower = $0.0.lowercased()
          return (lower == "if-none-match" || lower == "if-modified-since")
            ? nil : "\(lower):\($0.1)"
        }.sorted(),
        body: reqBody)
      guard preloadsByKey[key] == nil else { return }
      var req = URLRequest(url: url)
      Self.allow(limit, &req)
      req.httpMethod = method
      for (k, v) in hdrs { req.addValue(v, forHTTPHeaderField: k) }
      if !reqBody.isEmpty { req.httpBody = reqBody }
      let task = client.dataTask(with: req)
      task.priority = 0.7
      let entry = PreloadEntry()
      entry.task = task
      preloadsByKey[key] = entry
      preloadsByTask[task.taskIdentifier] = entry
      bodies[task.taskIdentifier] = Data()
      task.resume()
      wire.asyncAfter(deadline: .now() + .seconds(10)) { [weak self, weak entry] in
        guard let self, let entry, self.preloadsByKey[key] === entry else { return }
        self.preloadsByKey.removeValue(forKey: key)
        if let t = entry.task {
          self.preloadsByTask.removeValue(forKey: t.taskIdentifier)
          self.bodies.removeValue(forKey: t.taskIdentifier)
          self.responses.removeValue(forKey: t.taskIdentifier)
          self.refusals.removeValue(forKey: t.taskIdentifier)
          t.cancel()
          entry.task = nil
        }
      }
    }
    private static func isAllowedExlsURL(
      _ raw: String,
      allowArbitraryLoads: Bool
    ) -> Bool {
      guard !raw.isEmpty,
        !raw.utf8.contains(where: { $0 < 0x21 || $0 == 0x7F || $0 == 0x5C }),
        let components = URLComponents(string: raw),
        let scheme = components.scheme?.lowercased(),
        scheme == "https" || scheme == "http",
        components.user == nil,
        components.password == nil,
        let host = components.host,
        !host.isEmpty
      else { return false }
      guard raw.lowercased().hasPrefix("\(scheme)://") else { return false }
      let afterScheme = raw.dropFirst(scheme.count + 3)
      let authority = afterScheme.prefix { $0 != "/" && $0 != "?" && $0 != "#" }
      guard !authority.isEmpty, !authority.contains("@") else { return false }
      if authority.hasPrefix("[") {
        guard let close = authority.firstIndex(of: "]") else { return false }
        let afterBracket = authority[authority.index(after: close)...]
        if !afterBracket.isEmpty {
          guard afterBracket.hasPrefix(":") else { return false }
          let portStr = afterBracket.dropFirst()
          guard !portStr.isEmpty, portStr.allSatisfy({ $0 >= "0" && $0 <= "9" }),
            let port = Int(portStr), (0...65535).contains(port)
          else { return false }
        }
      } else {
        guard !authority.contains("["), !authority.contains("]") else { return false }
        if let colon = authority.firstIndex(of: ":") {
          let portStr = authority[authority.index(after: colon)...]
          guard !portStr.isEmpty, portStr.allSatisfy({ $0 >= "0" && $0 <= "9" }),
            let port = Int(portStr), (0...65535).contains(port)
          else { return false }
        }
      }
      if scheme == "https" { return true }
      if allowArbitraryLoads { return true }
      if authority.hasPrefix("[") { return host == "[::1]" || host == "::1" }
      var normalized = host.lowercased()
      while normalized.last == "." { normalized.removeLast() }
      return normalized == "localhost" || normalized == "127.0.0.1"
    }
    private static func decodeExls(
      _ data: Data, planData: Data? = nil
    ) -> (flags: UInt16, rows: [LaunchRow])? {
      guard data.count >= 17, data.count <= 65_536,
        data[0] == 0x45, data[1] == 0x58, data[2] == 0x4C, data[3] == 0x53
      else { return nil }
      let ver = UInt16(data[4]) | (UInt16(data[5]) << 8)
      let flags = UInt16(data[6]) | (UInt16(data[7]) << 8)
      guard ver == 1, (flags & ~7) == 0 else { return nil }
      if let planData {
        let digest = Array(SHA256.hash(data: planData).prefix(8))
        guard Array(data[8..<16]) == digest else { return nil }
      }
      let count = Int(data[16])
      guard count <= 8 else { return nil }
      var pos = 17
      func readU32() -> UInt32? {
        guard pos + 4 <= data.count else { return nil }
        defer { pos += 4 }
        return (0..<4).reduce(0) { $0 | UInt32(data[pos + $1]) << (8 * $1) }
      }
      func readStr() -> String? {
        guard pos + 2 <= data.count else { return nil }
        let len = Int(data[pos]) | (Int(data[pos + 1]) << 8)
        pos += 2
        guard pos + len <= data.count else { return nil }
        let s = String(data: data[pos..<(pos + len)], encoding: .utf8)
        pos += len
        return s
      }
      let allowArbitraryLoads =
        (Bundle.main.object(forInfoDictionaryKey: "NSAppTransportSecurity") as? [String: Any])?[
          "NSAllowsArbitraryLoads"] as? Bool == true
      var rows: [LaunchRow] = []
      for _ in 0..<count {
        guard let method = readStr(), method == "GET" || method == "POST",
          let url = readStr(),
          Self.isAllowedExlsURL(url, allowArbitraryLoads: allowArbitraryLoads),
          pos < data.count
        else { return nil }
        let hcount = Int(data[pos])
        pos += 1
        guard hcount <= 16 else { return nil }
        var hdrs: [(String, String)] = []
        for _ in 0..<hcount {
          guard let k = readStr(), let v = readStr(), !k.isEmpty,
            !v.contains("\r"), !v.contains("\n"), !v.contains("\0")
          else { return nil }
          hdrs.append((k, v))
        }
        guard let blen = readU32().map(Int.init), blen <= 32_768, pos + blen <= data.count
        else { return nil }
        let body = blen > 0 ? Data(data[pos..<(pos + blen)]) : Data()
        pos += blen
        guard let limit = (flags & 4) == 0 ? 0 : readU32() else { return nil }
        rows.append((method, url, hdrs, body, limit))
      }
      return pos == data.count ? (flags, rows) : nil
    }
  #endif
  #if !CARRIER_CHECK
    public func openKept(location: String, kept: Data) -> Bool {
      guard !closed, let engine else { return false }
      let bytes = Array(location.utf8)
      return bytes.withUnsafeBufferPointer { u in
        kept.withUnsafeBytes { k in
          exact_carrier_open_kept(
            engine, u.baseAddress, u.count, k.bindMemory(to: UInt8.self).baseAddress, k.count)
        }
      }
    }
    public func takeKept() -> Data? {
      guard !closed, let engine else { return nil }
      var count = 0
      guard let raw = exact_carrier_take_kept(engine, &count) else { return nil }
      let data = Data(bytes: raw, count: count)
      exact_carrier_free_bytes(UnsafeMutablePointer(mutating: raw), count)
      return data
    }
  #endif
  public func pump() {
    guard !closed, let engine else { return }
    #if CARRIER_CHECK || DEVELOPMENT
      let before = didPump.map { _ in (released.count, Date().timeIntervalSince1970) }
    #endif
    #if MAC_HEADER_SECRETS
      headerSeal = carrierText { exact_origin_header_seal(engine, $0) }
    #endif
    exact_carrier_poll(
      engine, Unmanaged.passUnretained(self).toOpaque(),
      { ctx, request, limit in
        Unmanaged<URLCarrier>.fromOpaque(ctx!).takeUnretainedValue().start(request!, limit)
      },
      { ctx, ticket in
        let c = Unmanaged<URLCarrier>.fromOpaque(ctx!).takeUnretainedValue()
        #if CARRIER_CHECK || DEVELOPMENT
          c.cancelled.append(ticket)
          if c.seed == "no-cancel" { return }
        #endif
        _ = c.retire(ticket)
        c.wire.async { c.tasks.removeValue(forKey: ticket)?.cancel() }
      })
    #if CARRIER_CHECK || DEVELOPMENT
      if let before, let first = didPump {
        didPump = nil
        first(released.count > before.0, before.1)
      }
    #endif
    pumped?()
  }
  private func retire(_ ticket: UInt64) -> Bool {
    admission.withLock { live.remove(ticket) != nil }
  }
  private func start(_ raw: UnsafeMutableRawPointer, _ limit: UInt32) {
    let ticket = exact_carrier_ticket(raw)
    #if MAC_HEADER_SECRETS
      let seal = headerSeal
    #else
      let seal = ""
    #endif
    _ = admission.withLock { live.insert(ticket) }
    #if CARRIER_CHECK || DEVELOPMENT
      var debugCount = 0
      let p = exact_carrier_request_debug(raw, &debugCount)!
      sent += 1
      released.keep(
        try! JSONSerialization.jsonObject(with: Data(bytes: p, count: debugCount)) as! [String: Any]
      )
      exact_carrier_debug_free(UnsafeMutablePointer(mutating: p), debugCount)
      let overrideOrigin = origin
      let started = didStart
    #else
      let overrideOrigin = ""
    #endif
    #if KEPT_PICTURES
      let kept = keptPictures.request(raw)
    #endif
    wire.async { [self] in
      #if KEPT_PICTURES
        let live = { [self] in admission.withLock { self.live.contains(ticket) } }
        guard live() else { return exact_carrier_release(raw) }
        if let kept {
          let url = carrierText { exact_carrier_url(raw, $0) }
          let hit = picture?(raw).flatMap { kept.lookup(url, live: live, decode: $0) }
          guard live() else { return exact_carrier_release(raw) }
          if let hit, let address = URL(string: url) {
            return postPicture(raw, ticket, kept, hit: (address, hit))
          }
          guard kept.current else { return postPicture(raw, ticket, kept) }
          saving[ticket] = kept
        }
      #endif
      let sent = send(raw, limit, ticket: ticket, overrideOrigin: overrideOrigin, seal: seal)
      #if KEPT_PICTURES
        if !sent { saving[ticket] = nil }
      #endif
      #if CARRIER_CHECK || DEVELOPMENT
        if sent, let started {
          let time = Date().timeIntervalSince1970
          queue.async { started(time) }
        }
      #endif
    }
  }
  #if KEPT_PICTURES
    private func postPicture(
      _ raw: UnsafeMutableRawPointer, _ ticket: UInt64, _ kept: KeptPictures.Request,
      hit: (URL, Data)? = nil
    ) {
      postReply { [self] in
        defer { exact_carrier_release(raw) }
        guard !closed, retire(ticket) else { return }
        if let (url, body) = hit, kept.current {
          let response = HTTPURLResponse(
            url: url, statusCode: 200, httpVersion: nil, headerFields: nil)
          finish(raw, response, body, nil, 1)
        } else {
          finish(raw, nil, Data(), "picture account changed", 1)
        }
        changed?()
      }
    }
  #endif
  /// Wait for data at least as long as the source's `timeout` allows, if it is longer than the
  /// session's limit. The session's limit for a whole transfer still applies.
  private static func allow(_ limit: UInt32, _ request: inout URLRequest) {
    if limit > 30_000 { request.timeoutInterval = Double(limit) / 1000 }
  }
  private func send(
    _ raw: UnsafeMutableRawPointer, _ limit: UInt32, ticket: UInt64, overrideOrigin: String,
    seal: String
  ) -> Bool {
    var address = carrierText { exact_carrier_url(raw, $0) }
    #if CARRIER_CHECK || DEVELOPMENT
      if !overrideOrigin.isEmpty {
        address = address.replacingOccurrences(of: "https://notes.example", with: overrideOrigin)
        address = address.replacingOccurrences(of: "https://shop.example", with: overrideOrigin)
      }
    #endif
    guard let url = URL(string: address),
      ["https", "http"].contains(url.scheme?.lowercased() ?? "")
    else {
      postReply { [self] in
        defer { exact_carrier_release(raw) }
        guard !closed else { return }
        let live = retire(ticket)
        #if CARRIER_CHECK || DEVELOPMENT
          if !live && seed != "late" { return }
        #else
          guard live else { return }
        #endif
        finish(raw, nil, Data(), "request-url: supply an absolute HTTP URL", 1)
        changed?()
      }
      return false
    }
    let method = carrierText { exact_carrier_method(raw, $0) }
    var hdrs: [(String, String)] = []
    for i in 0..<exact_carrier_header_count(raw) {
      hdrs.append(
        (
          carrierText { exact_carrier_header_name(raw, i, $0) },
          carrierText { exact_carrier_header_value(raw, i, $0) }
        ))
    }
    var n = 0
    let bytes = exact_carrier_request_body(raw, &n)
    let bodyData = (bytes != nil && n > 0) ? Data(bytes: bytes!, count: n) : Data()
    let store = picture?(raw)
    #if !CARRIER_CHECK && !DEVELOPMENT
      if (method == "GET" || method == "POST") && store == nil {
        let key = PreloadKey(
          method: method,
          url: address,
          headers: hdrs.compactMap {
            let lower = $0.0.lowercased()
            return (lower == "if-none-match" || lower == "if-modified-since")
              ? nil : "\(lower):\($0.1)"
          }.sorted(),
          body: bodyData)
        if let entry = preloadsByKey.removeValue(forKey: key) {
          if entry.done {
            guard admission.withLock({ live.contains(ticket) }) else {
              exact_carrier_release(raw)
              return false
            }
            let (resp, body, msg, kind) = (entry.response, entry.body, entry.message, entry.kind)
            postReply { [self] in
              defer { exact_carrier_release(raw) }
              guard !closed, retire(ticket) else { return }
              finish(raw, resp, body, msg, kind)
              changed?()
            }
            return true
          } else if let task = entry.task {
            preloadsByTask.removeValue(forKey: task.taskIdentifier)
            guard admission.withLock({ live.contains(ticket) }) else {
              task.cancel()
              bodies.removeValue(forKey: task.taskIdentifier)
              responses.removeValue(forKey: task.taskIdentifier)
              refusals.removeValue(forKey: task.taskIdentifier)
              exact_carrier_release(raw)
              return false
            }
            task.priority = 0.7
            tasks[ticket] = task
            requests[task.taskIdentifier] = Pending(raw: raw, picture: store)
            return true
          }
        }
      }
    #endif
    #if MAC_HEADER_SECRETS
      guard admission.withLock({ live.contains(ticket) }) else {
        exact_carrier_release(raw)
        return false
      }
      var secrets = HeaderSecrets(seal: seal)
      defer { if let reader = secrets.reader { exact_header_close(reader) } }
      if let reason = secrets.fill(&hdrs, at: url) {
        postReply { [self] in
          defer { exact_carrier_release(raw) }
          guard !closed, retire(ticket) else { return }
          let kept = exact_origin_kept_write(engine!, raw)
          finish(raw, nil, Data(), reason, kept ? 4 : 1)
          changed?()
        }
        return false
      }
    #endif
    var request = URLRequest(url: url)
    Self.allow(limit, &request)
    request.httpMethod = method
    for (k, v) in hdrs { request.addValue(v, forHTTPHeaderField: k) }
    if n > 0 { request.httpBody = Data(bytes: bytes!, count: n) }
    let task = client.dataTask(with: request)
    if (ticket & (UInt64(1) << 63)) != 0 {
      task.priority = 0.3
    } else if method == "GET" || method == "HEAD" {
      task.priority = 0.7
    } else {
      task.priority = 0.9
    }
    guard
      admission.withLock({
        guard live.contains(ticket) else { return false }
        #if KEPT_PICTURES
          if let kept = saving[ticket] { return kept.resumeIfCurrent(task) }
        #endif
        task.resume()
        return true
      })
    else {
      task.cancel()
      #if KEPT_PICTURES
        if let kept = saving[ticket] {
          postPicture(raw, ticket, kept)
          return false
        }
      #endif
      exact_carrier_release(raw)
      return false
    }
    #if MAC_HEADER_SECRETS
      if !secrets.values.isEmpty {
        issued[task.taskIdentifier] = secrets.values.values.map { Data($0.utf8) }
      }
    #endif
    tasks[ticket] = task
    requests[task.taskIdentifier] = Pending(raw: raw, picture: store)
    bodies[task.taskIdentifier] = Data()
    return true
  }
  public func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    responses[dataTask.taskIdentifier] = response as? HTTPURLResponse
    completionHandler(.allow)
  }
  public func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data)
  {
    let id = dataTask.taskIdentifier
    guard refusals[id] == nil else { return }
    let count = (bodies[id]?.count ?? 0) + data.count
    let limit = requests[id]?.picture == nil ? exact_carrier_body_ceiling() : 16 * 1024 * 1024
    var bounded = count > limit
    #if CARRIER_CHECK || DEVELOPMENT
      if seed == "no-bound" { bounded = false }
    #endif
    if bounded {
      bodies[id] = nil
      refusals[id] =
        "body-ceiling: \(count) bytes exceeds bound \(limit); reduce the reply or raise the loader body ceiling"
      dataTask.cancel()
      return
    }
    bodies[id, default: Data()].append(data)
  }
  public func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    #if CARRIER_CHECK || DEVELOPMENT
      if seed == "redirect" {
        completionHandler(request)
        return
      }
    #endif
    refusals[task.taskIdentifier] =
      "redirect-admission: the engine must admit the next hop before a redirect; request the destination explicitly"
    completionHandler(nil)
  }
  public func urlSession(
    _ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics
  ) {
    let id = task.taskIdentifier
    proofs[id, default: RequestProof()].collect(metrics)
    carrierProtocol(self, task, metrics)
  }
  public func urlSession(
    _ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?
  ) {
    let id = task.taskIdentifier
    let unsent = proofs.removeValue(forKey: id)?.isUnsent(error) == true
    guard let pending = requests.removeValue(forKey: id) else {
      #if !CARRIER_CHECK && !DEVELOPMENT
        if let entry = preloadsByTask.removeValue(forKey: id) {
          entry.task = nil
          entry.done = true
          entry.body = bodies.removeValue(forKey: id) ?? Data()
          entry.response = responses.removeValue(forKey: id)
          let refusal = refusals.removeValue(forKey: id)
          entry.message = refusal ?? error?.localizedDescription
          entry.kind =
            refusal != nil ? 1 : (error as? URLError)?.code == .timedOut ? 2 : unsent ? 4 : 0
        }
      #endif
      return
    }
    let raw = pending.raw
    let ticket = exact_carrier_ticket(raw)
    tasks.removeValue(forKey: ticket)
    let body = bodies.removeValue(forKey: id) ?? Data()
    let response = responses.removeValue(forKey: id)
    #if MAC_HEADER_SECRETS
      var credentialed = false
      if let secrets = issued.removeValue(forKey: id) {
        let fields = (response?.allHeaderFields ?? [:]).flatMap { key, value in
          [Data(String(describing: key).utf8), Data(String(describing: value).utf8)]
        }
        if secrets.contains(where: { secret in
          body.range(of: secret) != nil
            || fields.contains(where: { field in field.range(of: secret) != nil })
        }) || HeaderSecrets.echoes(secrets, in: body) {
          refusals[id] = "the reply contains a kept secret"
        }
        credentialed = true
      }
    #endif
    let refusal = refusals.removeValue(forKey: id)
    #if MAC_HEADER_SECRETS
      let message =
        refusal
        ?? error.map { credentialed ? "the credentialed request failed" : $0.localizedDescription }
    #else
      let message = refusal ?? error?.localizedDescription
    #endif
    let kind: UInt32 =
      refusal != nil ? 1 : (error as? URLError)?.code == .timedOut ? 2 : unsent ? 4 : 0
    let answer: Data?
    if let store = pending.picture {
      answer =
        message == nil && (200..<300).contains(response?.statusCode ?? 0) ? store(body) : Data()
    } else {
      answer = body
    }
    #if KEPT_PICTURES
      let kept = saving.removeValue(forKey: ticket)
      if answer != nil, message == nil, let response {
        kept?.save(body, response)
      }
    #endif
    let complete = { [self] in
      defer { exact_carrier_release(raw) }
      guard !closed else { return }
      let live = retire(ticket)
      #if CARRIER_CHECK || DEVELOPMENT
        if (answer?.count ?? 0) > exact_carrier_body_ceiling() {
          violations.append("body-ceiling: excess retained")
        }
        if !live && seed != "late" { return }
      #else
        guard live else { return }
      #endif
      #if KEPT_PICTURES
        if kept?.current == false {
          finish(raw, nil, Data(), "picture account changed", 1)
          changed?()
          return
        }
      #endif
      if let answer {
        finish(raw, response, answer, message, kind)
      } else {
        finish(raw, nil, Data(), "the reply is no picture", 3)
      }
      changed?()
    }
    #if CARRIER_CHECK || DEVELOPMENT
      if seed == "off-turn" {
        complete()
        return
      }
    #endif
    postReply(complete)
  }

  private func postReply(_ complete: @escaping () -> Void) {
    #if MAC_QUIT_HTTP
      // AppKit can hold the main dispatch queue until the app answers a deferred quit.
      RunLoop.main.perform(inModes: [.common, .modalPanel], block: complete)
    #else
      queue.async(execute: complete)
    #endif
  }
  private func finish(
    _ raw: UnsafeMutableRawPointer, _ response: HTTPURLResponse?, _ body: Data, _ message: String?,
    _ kind: UInt32
  ) {
    guard DispatchQueue.getSpecific(key: turn) == true else {
      fatalError("engine-turn: delegate completion must be posted")
    }
    let reply: UnsafeMutableRawPointer
    if let message = message {
      reply = message.withCString { exact_carrier_failure($0, kind)! }
    } else if let response = response {
      guard let status = UInt16(exactly: response.statusCode) else {
        reply = "invalid-status: HTTP status \(response.statusCode) out of range".withCString {
          exact_carrier_failure($0, 0)!
        }
        let verdict = carrierText { exact_carrier_deliver(engine!, raw, reply, $0) }
        #if CARRIER_CHECK || DEVELOPMENT
          checkRetired(raw, verdict)
          answers.keep("network")
          deliveries.keep(verdict)
          delivered += 1
        #endif
        return
      }
      reply = exact_carrier_response(status)!
      for (name, value) in response.allHeaderFields {
        String(describing: name).withCString { n in
          String(describing: value).withCString { exact_carrier_header(reply, n, $0) }
        }
      }
      body.withUnsafeBytes {
        exact_carrier_body(reply, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
      }
    } else {
      reply = "response-missing: retry the request".withCString { exact_carrier_failure($0, 0)! }
    }
    let verdict = carrierText { exact_carrier_deliver(engine!, raw, reply, $0) }
    #if CARRIER_CHECK || DEVELOPMENT
      checkRetired(raw, verdict)
      answers.keep(
        message?.hasPrefix("body-ceiling") == true
          ? "body-ceiling"
          : message?.hasPrefix("redirect-admission") == true
            ? "redirect-admission" : message != nil ? "network" : "status-\(response!.statusCode)")
      if verdict == "Accepted" { didDeliver?() }
      deliveries.keep(verdict)
      delivered += 1
      if seed == "twice" {
        let duplicate = exact_carrier_response(200)!
        deliveries.append(carrierText { exact_carrier_deliver(engine!, raw, duplicate, $0) })
      }
      if let waiter = waiter {
        self.waiter = nil
        waited = delivered
        waiter()
      }
    #else
      if verdict != "Accepted" { NSLog("Exact transport delivery: %@", verdict) }
    #endif
  }
  #if CARRIER_CHECK || DEVELOPMENT
    // A queued reply can run after the engine retires its request and before the next poll says
    // so. The engine drops it. Delivery is a fault only once the poll has named the ticket.
    private func checkRetired(_ raw: UnsafeMutableRawPointer, _ verdict: String) {
      if verdict == "Cancelled" && cancelled.contains(exact_carrier_ticket(raw)) {
        violations.append("retired request delivered")
      }
    }
    public func waitForDelivery(_ action: @escaping () -> Void) {
      if delivered > waited {
        waited = delivered
        action()
        return
      }
      waiter = action
      queue.asyncAfter(deadline: .now() + 10) { [weak self] in
        guard let self = self, let waiter = self.waiter else { return }
        self.waiter = nil
        self.violations.append("delivery timeout")
        waiter()
      }
    }
  #endif
}
