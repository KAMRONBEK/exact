// The redirects that pictures follow (LLP 1240.003 D1), with the delegates of UIKit and AppKit.
// Nothing leaves the process: this protocol answers for every server.
final class FakeWeb: URLProtocol {
  final class Trace { var asked: [URLRequest] = [] }

  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func stopLoading() {}

  override func startLoading() {
    let trace = Self.property(forKey: "trace", in: request) as? Trace ?? Trace()
    trace.asked.append(request)
    let url = request.url!
    var next: String?
    if url.path == "/disk", request.value(forHTTPHeaderField: "Returned") == nil {
      next = url.absoluteString
    }
    if let to = url.query { next = to }
    if url.path == "/return" && trace.asked.count == 1 { next = "https://a.test/back" }
    if url.path == "/back" { next = "https://a.test/return" }
    if url.path.hasPrefix("/loop") {
      next = "https://a.test/loop/\(Int(url.lastPathComponent)! + 1)"
    }
    guard let next else {
      let found = HTTPURLResponse(
        url: url, statusCode: 200, httpVersion: nil, headerFields: ["Cache-Control": "max-age=600"])!
      client?.urlProtocol(self, didReceive: found, cacheStoragePolicy: .notAllowed)
      let bytes =
        url.path == "/disk"
        ? try! Data(contentsOf: URL(fileURLWithPath: "tests/mail/assets/sender.png"))
        : Data("picture".utf8)
      client?.urlProtocol(self, didLoad: bytes)
      client?.urlProtocolDidFinishLoading(self)
      return
    }
    let moved = HTTPURLResponse(
      url: url, statusCode: 302, httpVersion: nil, headerFields: ["Location": next])!
    var request = request
    if url.path == "/disk" { request.setValue("1", forHTTPHeaderField: "Returned") }
    request.url = URL(string: next)!
    client?.urlProtocol(self, wasRedirectedTo: request, redirectResponse: moved)
    // The end of this answer can overtake a redirect that the session follows. It is for a
    // session that refuses one: for an address without TLS, or after five of them.
    if next.hasPrefix("https:") && trace.asked.count < 6 { return }
    client?.urlProtocol(self, didReceive: moved, cacheStoragePolicy: .notAllowed)
    client?.urlProtocolDidFinishLoading(self)
  }
}

func check<Delegate: URLSessionDataDelegate>(
  _ delegate: Delegate,
  _ register: (URLSessionDataTask, @escaping (Data?, HTTPURLResponse?, Error?, Bool) -> Void) ->
    Void
) {
  let settings = URLSessionConfiguration.ephemeral
  settings.protocolClasses = [FakeWeb.self]
  let session = URLSession(configuration: settings, delegate: delegate, delegateQueue: nil)
  defer { session.invalidateAndCancel() }
  func load(_ url: String) -> (
    asked: [String], data: Data?, from: String?, error: Error?, moved: Bool
  ) {
    let trace = FakeWeb.Trace()
    let request = NSMutableURLRequest(url: URL(string: url)!)
    URLProtocol.setProperty(trace, forKey: "trace", in: request)
    request.setValue("date", forHTTPHeaderField: "If-Modified-Since")
    request.setValue("\"1\"", forHTTPHeaderField: "If-None-Match")
    let done = DispatchSemaphore(value: 0)
    var answer: (Data?, String?, Error?, Bool) = (nil, nil, nil, false)
    let task = session.dataTask(with: request as URLRequest)
    register(task) { data, response, error, moved in
      answer = (data, response?.url?.absoluteString, error, moved)
      done.signal()
    }
    task.resume()
    precondition(done.wait(timeout: .now() + 10) == .success, "no answer for \(url)")
    for hop in trace.asked.dropFirst() {
      precondition(hop.value(forHTTPHeaderField: "If-None-Match") == nil)
      precondition(hop.value(forHTTPHeaderField: "If-Modified-Since") == nil)
    }
    return (trace.asked.map { $0.url!.absoluteString }, answer.0, answer.1, answer.2, answer.3)
  }
  let far = "https://b.test/photo.png"
  let cover = load("https://a.test/cover?\(far)")
  precondition(cover.asked == ["https://a.test/cover?\(far)", far], "\(cover.asked)")
  precondition(cover.data == Data("picture".utf8) && cover.error == nil)
  precondition(cover.from == far, "the loader cannot tell that the picture moved")
  let returned = load("https://a.test/return")
  precondition(returned.asked.count == 3 && returned.moved && returned.data != nil)
  precondition(!load(far).moved)
  let plain = load("https://a.test/cover?http://b.test/photo.png")
  precondition(plain.asked.count == 1 && plain.data == nil && plain.error != nil)
  let loop = load("https://a.test/loop/0")
  precondition(loop.asked.count == 6 && loop.data == nil && loop.error != nil, "\(loop.asked)")
}

let hostless = URLRequest(url: URL(string: "https:///path")!)
precondition(ImagePixels.redirect(hostless, hop: 1) == nil)

let appKit = MacImageSessionDelegate()
check(appKit) { appKit.register($0, done: $1) }
let uiKit = ImageSessionDelegate()
check(uiKit) { uiKit.register($0, done: $1) }

extension MacImageLoader {
  func checkRedirectDisk() {
    cacheDir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: cacheDir) }
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [FakeWeb.self]
    session = URLSession(configuration: config, delegate: delegate, delegateQueue: nil)
    let url = URL(string: "https://a.test/disk")!
    var loaded = false
    loadRemote(url, pixels: ImagePixels.whole, fit: 2) { result in
      guard case .success = result else { fatalError("redirect failed: \(result)") }
      loaded = true
    }
    let deadline = Date().addingTimeInterval(10)
    while !loaded && Date() < deadline { RunLoop.main.run(mode: .default, before: deadline) }
    precondition(loaded)
    precondition(!FileManager.default.fileExists(atPath: diskFile(for: url).path))
  }
}
MacImageLoader().checkRedirectDisk()
