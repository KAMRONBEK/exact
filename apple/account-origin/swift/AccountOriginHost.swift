import Foundation
import os  // https://developer.apple.com/documentation/os/osallocatedunfairlock

private func accountProtocol<T>(
  _ tasks: T, _ task: URLSessionTask, _ metrics: URLSessionTaskMetrics
) {}

/// The host uses the same callbacks with the linked account origin and its test double.
struct AccountOriginEntries {
  /// The origin prepares the plan on its own thread and wakes the host.
  var begin: (_ host: ExactAccountHost, _ plan: String) -> UnsafeMutableRawPointer
  var pump: (UnsafeMutableRawPointer) -> Bool
  var mount: (UnsafeMutableRawPointer) -> UInt64
  var view: (UnsafeMutableRawPointer) -> UnsafeMutableRawPointer?
  var refused: (UnsafeMutableRawPointer) -> String?
  var protectedData: (UnsafeMutableRawPointer) -> Void
  var deadline: (UnsafeMutableRawPointer) -> UInt64
  var free: (UnsafeMutableRawPointer) -> Void
  var authorized: (UnsafeMutableRawPointer?, Int32, UnsafePointer<UInt8>?, Int) -> Void
  /// A request's status, its headers as the origin encodes them, and its body.
  var answered: (UnsafeMutableRawPointer?, Int32, Data, Data) -> Void
  var bodyCeiling: Int
  var picture: ((UnsafeMutableRawPointer) -> ((Data) -> Data?)?)?
  #if KEPT_PICTURES
    var keptPictures: KeptPictures!
  #endif
  var showPictures: ((AnyObject) -> Void)?
}

/// Header pairs as they cross to the origin and back: each name and each value as its length,
/// four bytes little-endian, then its bytes, so a value with a newline stays one value.
enum AccountOriginHeaders {
  static func encode(_ headers: [(String, String)]) -> Data {
    var out = Data()
    for field in headers.flatMap({ [$0.0, $0.1] }) {
      let bytes = Data(field.utf8)
      withUnsafeBytes(of: UInt32(bytes.count).littleEndian) { out.append(contentsOf: $0) }
      out.append(bytes)
    }
    return out
  }

  static func decode(_ data: Data) -> [(String, String)]? {
    var fields: [String] = []
    var at = data.startIndex
    while at < data.endIndex {
      guard data.endIndex - at >= 4 else { return nil }
      let length = data[at..<at + 4].enumerated().reduce(0) {
        $0 | Int($1.element) << (8 * $1.offset)
      }
      at += 4
      guard data.endIndex - at >= length else { return nil }
      guard let field = String(data: data[at..<at + length], encoding: .utf8) else { return nil }
      fields.append(field)
      at += length
    }
    guard fields.count % 2 == 0 else { return nil }
    return stride(from: 0, to: fields.count, by: 2).map { (fields[$0], fields[$0 + 1]) }
  }
}

/// Each session retains this delegate until invalidation. Never retain the carrier or host here.
/// Task identifiers repeat across relay sessions, so key replies by task identity.
/// Return redirects to the caller so each hop gets its own grant and credential checks.
final class AccountOriginTasks: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  struct Pending {
    /// The request's `done`, by address: the origin owns what it points to.
    var done: UInt
    var id: UInt64
    var picture: ((Data) -> Data?)?
    #if KEPT_PICTURES
      var kept: KeptPictures.Request?
    #endif
    var response: HTTPURLResponse?
    var body = Data()
    var refusal: String?
    var proof = RequestProof()
  }

  struct Flight {
    var gone = false
    var pending: [ObjectIdentifier: Pending] = [:]
    var tasks: [UInt64: URLSessionTask] = [:]
  }

  private let answered: (UnsafeMutableRawPointer?, Int32, Data, Data) -> Void
  private let ceiling: Int
  let flight = OSAllocatedUnfairLock(initialState: Flight())

  init(answered: @escaping (UnsafeMutableRawPointer?, Int32, Data, Data) -> Void, ceiling: Int) {
    self.answered = answered
    self.ceiling = ceiling
  }

  /// Create tasks under the lock that closes the session to prevent sends after shutdown.
  func admit(
    _ id: UInt64, _ done: UnsafeMutableRawPointer?, picture: ((Data) -> Data?)? = nil,
    make: () -> URLSessionDataTask
  ) -> URLSessionDataTask? {
    let address = UInt(bitPattern: done)
    return flight.withLock { flight in
      guard !flight.gone else { return nil }
      let task = make()
      flight.pending[ObjectIdentifier(task)] = Pending(
        done: address, id: id, picture: picture)
      flight.tasks[id] = task
      return task
    }
  }

  func cancel(_ id: UInt64) {
    #if KEPT_PICTURES
      flight.withLock { $0.tasks.removeValue(forKey: id) }?.cancel()
    #else
      flight.withLock { $0.tasks[id] }?.cancel()
    #endif
  }

  func close() -> [URLSessionTask] {
    flight.withLock { flight in
      flight.gone = true
      return Array(flight.tasks.values)
    }
  }

  // https://developer.apple.com/documentation/foundation/urlsessiontaskdelegate/urlsession(_:task:willperformhttpredirection:newrequest:completionhandler:)
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    flight.withLock {
      $0.pending[ObjectIdentifier(dataTask)]?.response = response as? HTTPURLResponse
    }
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let over = flight.withLock { flight -> Bool in
      guard var task = flight.pending[ObjectIdentifier(dataTask)], task.refusal == nil else {
        return false
      }
      let count = task.body.count + data.count
      let ceiling = task.picture == nil ? self.ceiling : 16 * 1024 * 1024
      if count > ceiling {
        task.refusal = "the answer's body passed \(ceiling) bytes; answer less"
        task.body = Data()
      } else {
        task.body.append(data)
      }
      flight.pending[ObjectIdentifier(dataTask)] = task
      return task.refusal != nil
    }
    if over { dataTask.cancel() }
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics
  ) {
    flight.withLock { $0.pending[ObjectIdentifier(task)]?.proof.collect(metrics) }
    accountProtocol(self, task, metrics)
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    let ended = flight.withLock { flight -> Pending? in
      guard let ended = flight.pending.removeValue(forKey: ObjectIdentifier(task)) else {
        return nil
      }
      flight.tasks[ended.id] = nil
      return ended
    }
    guard let ended else { return }
    let done = UnsafeMutableRawPointer(bitPattern: ended.done)
    if let refusal = ended.refusal {
      return answered(done, -3, Data(), Data(refusal.utf8))
    }
    #if KEPT_PICTURES
      if ended.kept?.current == false {
        return answered(done, -3, Data(), Data("picture account changed".utf8))
      }
    #endif
    if let response = ended.response, error == nil {
      let headers = response.allHeaderFields.map { ("\($0.key)", "\($0.value)") }
      let body: Data
      if (200..<300).contains(response.statusCode), let picture = ended.picture {
        guard let record = picture(ended.body) else {
          return answered(done, -4, Data(), Data("the reply is no picture".utf8))
        }
        #if KEPT_PICTURES
          ended.kept?.save(ended.body, response)
        #endif
        body = record
      } else {
        body = ended.picture == nil ? ended.body : Data()
      }
      return answered(done, Int32(response.statusCode), AccountOriginHeaders.encode(headers), body)
    }
    let code = (error as? URLError)?.code
    let status: Int32 =
      code == .timedOut ? -2 : code == .cancelled ? -3 : ended.proof.isUnsent(error) ? -5 : -1
    answered(done, status, Data(), Data((error?.localizedDescription ?? "no answer").utf8))
  }
}

/// Wakes can arrive on any thread. Coalesce them into one pump on the host thread.
final class AccountOriginCarrier: @unchecked Sendable {
  typealias Hop = (@escaping () -> Void) -> Void

  static let onMain: Hop = { work in DispatchQueue.main.async(execute: work) }

  /// Authenticated responses must not outlive their requests (LLP 1172.009 E5).
  static func configuration() -> URLSessionConfiguration {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.urlCache = nil
    configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
    configuration.httpCookieStorage = nil
    configuration.httpShouldSetCookies = false
    configuration.urlCredentialStorage = nil
    configuration.timeoutIntervalForRequest = 30
    configuration.timeoutIntervalForResource = 120
    return configuration
  }

  let session: URLSession
  let entries: AccountOriginEntries
  private let tasks: AccountOriginTasks
  private let hop: Hop
  private let queued = OSAllocatedUnfairLock(initialState: false)
  /// Read and written on the host's thread only.
  weak var host: AccountOriginHost?

  init(configuration: URLSessionConfiguration, entries: AccountOriginEntries, hop: @escaping Hop) {
    tasks = AccountOriginTasks(answered: entries.answered, ceiling: entries.bodyCeiling)
    // https://developer.apple.com/documentation/foundation/urlsession/init(configuration:delegate:delegatequeue:)
    session = URLSession(configuration: configuration, delegate: tasks, delegateQueue: nil)
    self.entries = entries
    self.hop = hop
  }

  func wake() {
    let enqueue = queued.withLock { queued -> Bool in
      defer { queued = true }
      return !queued
    }
    guard enqueue else { return }
    hop { [weak self] in
      guard let self else { return }
      self.queued.withLock { $0 = false }
      self.host?.pump()
    }
  }

  func authorize(_ url: String, _ callback: String, _ done: UnsafeMutableRawPointer?) {
    hop { [weak self] in
      guard let self else { return }
      guard let host = self.host else { return self.entries.authorized(done, 2, nil, 0) }
      host.authorize(url, callback) { [entries = self.entries] end, returned in
        guard var returned else { return entries.authorized(done, end, nil, 0) }
        returned.withUTF8 { entries.authorized(done, end, $0.baseAddress, $0.count) }
      }
    }
  }

  func send(
    _ method: String, _ url: String, _ headers: Data, _ body: Data, _ id: UInt64,
    _ done: UnsafeMutableRawPointer?
  ) {
    guard let target = URL(string: url), let headers = AccountOriginHeaders.decode(headers) else {
      return entries.answered(done, -3, Data(), Data("the request does not parse".utf8))
    }
    var request = URLRequest(url: target)
    request.httpMethod = method
    request.httpShouldHandleCookies = false
    request.cachePolicy = .reloadIgnoringLocalCacheData
    for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
    if !body.isEmpty { request.httpBody = body }
    let picture = done.flatMap { entries.picture?($0) }
    #if KEPT_PICTURES
      let kept = picture == nil ? nil : done.flatMap { entries.keptPictures.request($0) }
    #endif
    guard
      let task = tasks.admit(
        id, done, picture: picture,
        make: {
          accountTask(session, request, tasks, done)
        })
    else {
      return entries.answered(done, -3, Data(), Data("the session closed; send again".utf8))
    }
    task.priority =
      (method == "GET" || method == "HEAD")
      ? 0.7
      : 0.9
    #if KEPT_PICTURES
      if let done, let picture, let kept {
        // Claim the completion before borrowing done. Only a live miss hands it
        // back to the delegate. Cancel and close can withdraw the task during decode.
        session.delegateQueue.addOperation { [tasks, entries] in
          let key = ObjectIdentifier(task)
          guard let pending = tasks.flight.withLock({ $0.pending.removeValue(forKey: key) }) else {
            return
          }
          let live = { tasks.flight.withLock { !$0.gone && $0.tasks[id] === task } }
          let hit = kept.lookup(url, live: live, decode: picture)
          let current = kept.current
          let accepted = tasks.flight.withLock { flight -> Bool? in
            let active = current && !flight.gone && flight.tasks[id] === task
            if active && hit == nil {
              var pending = pending
              pending.kept = kept
              flight.pending[key] = pending
              task.resume()
              return nil
            }
            flight.tasks[id] = nil
            return active
          }
          guard let accepted else { return }
          task.cancel()
          if let hit, accepted, kept.current {
            entries.answered(done, 200, Data(), hit)
          } else {
            entries.answered(done, -3, Data(), Data("picture request ended".utf8))
          }
        }
        return
      }
    #endif
    task.resume()
  }

  func cancel(_ id: UInt64) {
    tasks.cancel(id)
  }

  func close() {
    tasks.close().forEach { $0.cancel() }
    // https://developer.apple.com/documentation/foundation/urlsession/invalidateandcancel()
    session.invalidateAndCancel()
  }
}

/// One controller per session, called on the main thread (LLP 1172.026.006 §8).
/// Delay even the delivery manifest read until activation. A launch before
/// first unlock must retry when protected data becomes available.
final class AccountOriginHost {
  /// How a sheet ended: `0` with the callback URL, `1` closed by the person, `2` otherwise.
  typealias SheetDone = (Int32, String?) -> Void

  let carrier: AccountOriginCarrier
  let prewarming: Bool
  let entries: AccountOriginEntries
  private let planPath: () -> String
  private let notifications: NotificationCenter
  private let isActive: () -> Bool
  private var observers: [NSObjectProtocol] = []
  private var origin: UnsafeMutableRawPointer?
  /// A request to begin can arrive before activation.
  private var wanted = false
  private var deadline: DispatchWorkItem?
  /// The mount shown now; 0 while none is.
  private(set) var mounted: UInt64 = 0
  private(set) var refusal: String?
  /// Shows a new mount's view, or none: the old view is freed before the new one is shown.
  var onMount: (UnsafeMutableRawPointer?) -> Void = { _ in }
  var onUpdate: () -> Void = {}
  var onRefusal: (String) -> Void = { _ in }
  var onAuthorize: (String, String, @escaping SheetDone) -> Void = { _, _, done in done(2, nil) }

  init(
    entries: AccountOriginEntries,
    planPath: @escaping () -> String,
    environment: [String: String] = ProcessInfo.processInfo.environment,
    isActive: @escaping () -> Bool = { false },
    notifications: NotificationCenter = .default,
    protectedData: Notification.Name,
    becameActive: Notification.Name,
    configuration: URLSessionConfiguration = AccountOriginCarrier.configuration(),
    hop: @escaping AccountOriginCarrier.Hop = AccountOriginCarrier.onMain
  ) {
    self.entries = entries
    self.planPath = planPath
    self.notifications = notifications
    self.isActive = isActive
    // https://developer.apple.com/documentation/uikit/about-the-app-launch-sequence#Prepare-your-app-for-prewarming
    prewarming = environment["ActivePrewarm"] == "1"
    carrier = AccountOriginCarrier(configuration: configuration, entries: entries, hop: hop)
    carrier.host = self
    observers.append(
      notifications.addObserver(forName: protectedData, object: nil, queue: .main) {
        [weak self] _ in self?.protectedDataAvailable()
      })
    observers.append(
      notifications.addObserver(forName: becameActive, object: nil, queue: .main) {
        [weak self] _ in self?.becameActive()
      })
  }

  deinit {
    observers.forEach(notifications.removeObserver)
    deadline?.cancel()
    carrier.host = nil
    carrier.close()
    if let origin { entries.free(origin) }
  }

  func begin() {
    wanted = true
    guard !prewarming || isActive() else { return }
    start()
  }

  /// A reported push ends prewarming even if UIKit has no active scene.
  func beginForCall() { start() }

  private func start() {
    guard origin == nil else { return }
    let context = Unmanaged.passRetained(carrier).toOpaque()
    let host = ExactAccountHost(
      context: context,
      wake: { Unmanaged<AccountOriginCarrier>.fromOpaque($0!).takeUnretainedValue().wake() },
      authorize: { context, url, urlLength, callback, callbackLength, done in
        let text = { String(decoding: UnsafeBufferPointer(start: $0, count: $1), as: UTF8.self) }
        Unmanaged<AccountOriginCarrier>.fromOpaque(context!).takeUnretainedValue().authorize(
          text(url, urlLength), text(callback, callbackLength), done)
      },
      send: {
        context, method, methodLength, url, urlLength, headers, headersLength, body, length, id,
        done in
        let text = { String(decoding: UnsafeBufferPointer(start: $0, count: $1), as: UTF8.self) }
        let data = { (bytes: UnsafePointer<UInt8>?, count: Int) in
          bytes.map { Data(bytes: $0, count: count) } ?? Data()
        }
        Unmanaged<AccountOriginCarrier>.fromOpaque(context!).takeUnretainedValue().send(
          text(method, methodLength), text(url, urlLength), data(headers, headersLength),
          data(body, length), id, done)
      },
      cancel: { Unmanaged<AccountOriginCarrier>.fromOpaque($0!).takeUnretainedValue().cancel($1) },
      release: { Unmanaged<AccountOriginCarrier>.fromOpaque($0!).release() })
    origin = entries.begin(host, planPath())
    pump()
  }

  /// An activation or unlock can change the mounted engine before this pump.
  func pump() {
    guard let origin else { return }
    _ = entries.pump(origin)
    if refusal == nil, let why = entries.refused(origin) {
      refusal = why
      onRefusal(why)
    }
    remount(origin)
    deadline?.cancel()
    deadline = nil
    let wait = entries.deadline(origin)
    guard wait != UInt64.max else { return }
    let work = DispatchWorkItem { [weak self] in self?.pump() }
    deadline = work
    DispatchQueue.main.asyncAfter(
      deadline: .now() + .nanoseconds(Int(min(wait, 1 << 40))), execute: work)
  }

  private func remount(_ origin: UnsafeMutableRawPointer) {
    let mount = entries.mount(origin)
    guard mount != mounted else {
      if mount != 0 { onUpdate() }
      return
    }
    mounted = mount
    onMount(mount == 0 ? nil : entries.view(origin))
  }

  func authorize(_ url: String, _ callback: String, done: @escaping SheetDone) {
    onAuthorize(url, callback, done)
  }

  /// Another handle may have changed the login while this scene was inactive.
  private func becameActive() {
    guard origin != nil else {
      if wanted { start() }
      return
    }
    pump()
  }

  private func protectedDataAvailable() {
    guard let origin else { return }
    entries.protectedData(origin)
  }
}

/// The scene lends the delivery host to each view for its first pixel and update check.
/// Return it before disposal so the 30-second health check survives a login change
/// and only closing the scene closes the host (LLP 1172.014 E5).
enum AccountOriginRemount {
  static func swap<View>(
    _ old: View?, keep: (View) -> Void, dispose: (View) -> Void, make: () -> View?,
    lend: (View) -> Void
  ) -> View? {
    if let old {
      keep(old)
      dispose(old)
    }
    guard let shown = make() else { return nil }
    lend(shown)
    return shown
  }
}

// ActorHTTP.swift supplies the concrete overload only for actors that use HTTP.
private func accountTask<T>(
  _ session: URLSession, _ request: URLRequest, _ tasks: AccountOriginTasks, _ done: T
) -> URLSessionDataTask {
  session.dataTask(with: request)
}
