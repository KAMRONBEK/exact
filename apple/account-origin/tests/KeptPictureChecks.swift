import Foundation

private final class GonePicture: URLProtocol {
  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func startLoading() {
    let gone = HTTPURLResponse(
      url: request.url!, statusCode: 410, httpVersion: nil, headerFields: nil)!
    client?.urlProtocol(self, didReceive: gone, cacheStoragePolicy: .notAllowed)
    client?.urlProtocolDidFinishLoading(self)
  }
  override func stopLoading() {}
}

func checkKeptPictures(
  _ tasks: AccountOriginTasks, _ store: SourcePictures, _ raw: UnsafeMutableRawPointer, _ png: Data
) throws {
  let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: root) }
  let address = "https://photos.example/thumb"
  let url = URL(string: address)!
  let session = URLSession(configuration: .ephemeral)
  defer { session.invalidateAndCancel() }
  var source = "thumb"
  var refresh = false
  var live = true
  func open(_ id: String, login: UInt64? = nil, worker: UInt64 = 0) -> KeptPictures {
    let folder = worker == 0 ? root : root.appendingPathComponent("worker")
    let cache = KeptPictures(sources: ["thumb", "cover"], root: folder) { _, context, read in
      if live {
        Array(source.utf8).withUnsafeBufferPointer {
          read(context, $0.baseAddress, $0.count, refresh, worker)
        }
      }
    }
    if let login {
      cache.observeLogin(Data(id.utf8), version: login, clear: false)
    } else {
      cache.observe(Data(id.utf8), version: 0, clear: false)
    }
    return cache
  }
  let cache = open("one")
  let decode = store.receive(raw)!
  func missed(_ request: KeptPictures.Request) -> Bool {
    request.lookup(address, decode: decode) == nil
  }
  func response(_ headers: [String: String] = [:], status: Int = 200) -> HTTPURLResponse {
    HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: headers)!
  }
  func hold(_ request: KeptPictures.Request) -> URLSessionDataTask {
    precondition(missed(request))
    let task = tasks.admit(91, raw, picture: decode) { session.dataTask(with: url) }!
    tasks.flight.withLock { $0.pending[ObjectIdentifier(task)]?.kept = request }
    return task
  }
  func release(_ task: URLSessionDataTask, _ response: HTTPURLResponse, _ data: Data) {
    tasks.urlSession(session, dataTask: task, didReceive: response) { _ in }
    tasks.urlSession(session, dataTask: task, didReceive: data)
    tasks.urlSession(session, task: task, didCompleteWithError: nil)
    task.cancel()
  }
  var failures = [String]()
  func check(_ pass: Bool, _ reason: String) {
    if !pass { failures.append(reason) }
  }
  for (headers, accept) in [
    (["Vary": ""], true), (["Vary": "Accept-Encoding, "], true),
    (["Cache-Control": "max-age=00"], false), (["Cache-Control": "max-age=-1"], false),
  ] {
    check(KeptPictures.Request.permitted(response(headers)) == accept, "\(headers)")
  }

  // Put two writers in the same directory clock tick.
  let manager = FileManager.default
  let reader = open("one")
  let writer = open("one")
  let write = writer.request(raw)!
  precondition(missed(write))
  func directory() throws -> URL {
    try manager.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)
      .first { UUID(uuidString: $0.lastPathComponent) != nil }!
  }
  let folder = try directory()
  let stamp: [FileAttributeKey: Any] = [.modificationDate: Date(timeIntervalSince1970: 4)]
  try manager.setAttributes(stamp, ofItemAtPath: folder.path)
  precondition(missed(reader.request(raw)!))
  write.save(png, response())
  try manager.setAttributes(stamp, ofItemAtPath: folder.path)
  check(!missed(reader.request(raw)!), "other window missed a write in the same tick")

  // Hold the delegate queue before lookup, or stop the request during decode.
  let cases: [(String, Int32, Int)] = [
    ("cancel", -3, 0), ("close", -3, 0), ("decode", -3, 1), ("leave", -3, 1),
    ("hit", 200, 1), ("miss", 410, 0), ("cancel miss", -3, 0),
  ]
  for (stop, status, decodes) in cases {
    let window = open("one")
    let done = DispatchSemaphore(value: 0)
    var statuses = [Int32]()
    var decoded = 0
    var carrier: AccountOriginCarrier!
    var entries = AccountOriginEntries(
      begin: { _, _ in raw }, pump: { _ in false }, mount: { _ in 0 }, view: { _ in nil },
      refused: { _ in nil }, protectedData: { _ in }, deadline: { _ in 0 }, free: { _ in },
      authorized: { _, _, _, _ in },
      answered: { _, status, _, _ in
        statuses.append(status)
        done.signal()
      }, bodyCeiling: 64)
    entries.keptPictures = window
    entries.picture = { _ in
      { bytes in
        decoded += 1
        if stop == "decode" { carrier.cancel(1) }
        if stop == "leave" { window.observe(Data("two".utf8), version: 0, clear: false) }
        return decode(bytes)
      }
    }
    let config = AccountOriginCarrier.configuration()
    config.protocolClasses = [GonePicture.self]
    carrier = AccountOriginCarrier(configuration: config, entries: entries, hop: { $0() })
    let queue = carrier.session.delegateQueue
    queue.isSuspended = true
    let target = stop.hasSuffix("miss") ? address + "/absent" : address
    carrier.send("GET", target, Data(), Data(), 1, raw)
    if stop.hasPrefix("cancel") { carrier.cancel(1) }
    if stop == "close" { carrier.close() }
    queue.isSuspended = false
    precondition(done.wait(timeout: .now() + 10) == .success, "missing answer after \(stop)")
    if stop != "close" { carrier.close() }
    queue.waitUntilAllOperationsAreFinished()
    check(statuses == [status], "\(stop) answered \(statuses)")
    check(decoded == decodes, "\(stop) decoded \(decoded) pictures")
    carrier = nil
  }

  // While the first hit is decoding, retire a queued hit and a forced read.
  let engine = DispatchQueue(label: "picture test")
  let boundary = CarrierBoundary()
  let carrier = URLCarrier(queue: engine)
  carrier.attach(session: Unmanaged.passUnretained(boundary).toOpaque(), changed: {})
  carrier.keptPictures = cache
  let decoding = DispatchSemaphore(value: 0)
  let resume = DispatchSemaphore(value: 0)
  var count = 0
  carrier.picture = { _ in
    { data in
      count += 1
      if count == 1 {
        decoding.signal()
        precondition(resume.wait(timeout: .now() + 10) == .success)
      }
      return decode(data)
    }
  }
  let released = DispatchSemaphore(value: 0)
  func send(_ cancelled: Bool) {
    engine.sync {
      let call = CarrierCall(address, "GET", Data())
      call.released = { released.signal() }
      let next = Unmanaged.passRetained(call).toOpaque()
      boundary.next = next
      if cancelled { boundary.cancel = exact_carrier_ticket(next) }
      carrier.pump()
    }
  }
  send(false)
  precondition(decoding.wait(timeout: .now() + 10) == .success)
  send(true)
  refresh = true
  send(true)
  refresh = false
  resume.signal()
  for _ in 0..<3 {
    precondition(released.wait(timeout: .now() + 10) == .success)
  }
  engine.sync { carrier.close() }
  check(count == 1, "decoded \(count) queued hits")
  check(!missed(open("one").request(raw)!), "cancelled refresh deleted picture")

  // An old request can outlive lookup, preparation of the GET or the worker handoff.
  let local = "http://127.0.0.1:1/held"
  let seed = cache.request(raw)!
  precondition(seed.lookup(local, decode: decode) == nil)
  seed.save(png, response())
  for end in ["cancel", "account change", "change during send", "worker sign-out"] {
    let cancel = end == "cancel"
    let worker = end == "worker sign-out"
    let window = open("one", worker: worker ? 1 : 0)
    if worker { window.observe(Data(), version: 2, clear: true) }
    let boundary = CarrierBoundary()
    let carrier = URLCarrier(queue: engine)
    carrier.attach(session: Unmanaged.passUnretained(boundary).toOpaque(), changed: {})
    carrier.keptPictures = window
    var starts = 0
    var preparations = 0
    carrier.didStart = { _ in starts += 1 }
    carrier.picture = { [unowned carrier] request in
      { _ in
        engine.sync {
          if cancel {
            boundary.cancel = exact_carrier_ticket(request)
            carrier.pump()
          } else if end == "account change" {
            window.observe(Data("two".utf8), version: 0, clear: false)
          }
        }
        return nil
      }
    }
    engine.sync {
      let call = CarrierCall(local, "GET", Data())
      call.preparing = {
        preparations += 1
        if end == "change during send" {
          window.observe(Data("two".utf8), version: 0, clear: false)
        }
      }
      call.released = { released.signal() }
      boundary.next = Unmanaged.passRetained(call).toOpaque()
      carrier.pump()
    }
    precondition(released.wait(timeout: .now() + 10) == .success)
    engine.sync { carrier.close() }
    check(
      preparations == (end == "change during send" ? 1 : 0),
      "\(end) prepared \(preparations) requests")
    check(starts == 0, "\(end) miss started \(starts) requests")
    check(carrier.delivered == (cancel ? 0 : 1), "\(end) miss delivered \(carrier.delivered) times")
    check(cancel || boundary.answer.kind == 1, "stale miss was not refused")
  }

  let id = Data("one".utf8)
  let door = open("one", login: 1)
  let initial = door.request(raw)!
  precondition(missed(initial))
  initial.save(png, response())
  check(!missed(open("one", login: 1).request(raw)!), "same login missed a saved file")
  check(missed(open("one", login: 3).request(raw)!), "cold launch found an earlier login")
  door.observeLogin(Data(), version: 1, clear: false)
  precondition(door.request(raw) == nil)
  door.observeLogin(id, version: 1, clear: false)
  check(!initial.current && !missed(door.request(raw)!), "unlock did not retain only the file")
  let prior = door.request(raw)!
  let second = address + "?later"
  precondition(prior.lookup(second, decode: decode) == nil)
  door.observeLogin(id, version: 3, clear: false)
  prior.save(png, response())
  check(missed(door.request(raw)!), "same account found an earlier login")
  check(door.request(raw)!.lookup(second, decode: decode) == nil, "old login published a reply")
  precondition(failures.isEmpty, failures.joined(separator: ", "))
  for rejected in [
    response(["Cache-Control": "private, No-Store"]),
    response(["Cache-Control": "no-cache=\"X\""]),
    response(["Cache-Control": "Max-Age = \"00\""]),
    response(["Vary": "Accept-Encoding, Authorization"]),
    response(status: 206), response(status: 403),
  ] {
    release(hold(cache.request(raw)!), rejected, png)
  }
  release(hold(cache.request(raw)!), response(), Data([1]))
  let held = hold(cache.request(raw)!)
  cache.observe(Data("two".utf8), version: 0, clear: false)
  cache.observe(Data("one".utf8), version: 0, clear: false)
  release(held, response(), png)
  let cancelled = hold(cache.request(raw)!)
  live = false
  release(cancelled, response(), png)
  live = true
  release(hold(cache.request(raw)!), response(["Vary": "Accept-Encoding"]), png)
  precondition(!missed(open("one").request(raw)!))
  precondition(missed(open("two").request(raw)!))
  source = "ignored"
  precondition(cache.request(raw) == nil)
  source = "cover"
  precondition(missed(cache.request(raw)!))
  source = "thumb"
  precondition(cache.request(raw)!.lookup(address + "?v=2", decode: decode) == nil)
  let folder2 = try directory()
  let file = try FileManager.default.contentsOfDirectory(
    at: folder2, includingPropertiesForKeys: nil
  ).first!
  try Data([1]).write(to: folder2.appendingPathComponent("next"))
  for data in [Data([1]), Data(repeating: 7, count: png.count + 32)] {
    try data.write(to: file)
    let again = open("one")
    release(hold(again.request(raw)!), response(), png)
    precondition(!missed(again.request(raw)!))
  }
  precondition(!FileManager.default.fileExists(atPath: folder2.appendingPathComponent("next").path))
  refresh = true
  // Occupy the destination after lookup so the rename fails on an indexed store.
  let blocked = hold(cache.request(raw)!)
  try Data([1]).write(to: file)
  release(blocked, response(), png)
  precondition(
    !manager.fileExists(atPath: folder2.appendingPathComponent("next").path),
    "failed rename left a staged picture")
  release(hold(cache.request(raw)!), response(["Cache-Control": "no-store"]), png)
  refresh = false
  let other = open("one")
  let pending = hold(other.request(raw)!)
  release(hold(cache.request(raw)!), response(), png)
  cache.observe(Data(), version: 0, clear: false)
  precondition(cache.request(raw) == nil)
  cache.observe(Data("one".utf8), version: 0, clear: false)
  precondition(missed(cache.request(raw)!))
  release(pending, response(), png)
  precondition(missed(open("one").request(raw)!))

  // Count actual entries at the two limits. Sparse files stand in for large replies.
  let active = try directory()
  func fill(_ count: Int, bytes: Int) throws {
    for i in 0..<count {
      let path = active.appendingPathComponent(String(format: "%064x", i))
      try Data([0]).write(to: path)
      let handle = try FileHandle(forWritingTo: path)
      try handle.truncate(atOffset: UInt64(32 + bytes))
      try handle.close()
      if i == 0 {
        try manager.setAttributes(
          [.modificationDate: Date(timeIntervalSince1970: 1)], ofItemAtPath: path.path)
      }
    }
  }
  func files() throws -> [URL] {
    try manager.contentsOfDirectory(at: active, includingPropertiesForKeys: nil)
  }
  for (count, bytes) in [(4096, 1), (8, 16 << 20)] {
    try fill(count, bytes: bytes)
    let window = open("one")
    release(hold(window.request(raw)!), response(), png)
    let saved = try files()
    precondition(saved.count == count)
    precondition(!saved.contains { $0.lastPathComponent == String(repeating: "0", count: 64) })
    precondition(!missed(open("one").request(raw)!))
    for path in saved { try manager.removeItem(at: path) }
  }
}
