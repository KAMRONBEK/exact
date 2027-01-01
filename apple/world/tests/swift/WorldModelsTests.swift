import Foundation

final class Canvas {
  var ready = true
  static func borrow(_ handle: OpaquePointer) -> Canvas {
    Unmanaged<Canvas>.fromOpaque(UnsafeRawPointer(handle)).takeUnretainedValue()
  }
  let streams = DispatchGroup()
  let drawing = NSLock()
  let resume = DispatchSemaphore(value: 0)
  var handle: OpaquePointer { OpaquePointer(Unmanaged.passUnretained(self).toOpaque()) }
}

private final class BundleBytes {
  let canvas: Canvas
  var data = Data()

  init(_ handle: OpaquePointer) {
    canvas = Canvas.borrow(handle)
    canvas.streams.enter()
  }
}

func exact_world_model_begin(
  _ canvas: OpaquePointer, _ place: UnsafePointer<UInt8>?, _ count: Int, _ limit: Int
) -> OpaquePointer? {
  guard Canvas.borrow(canvas).ready else { return nil }
  precondition(limit == 96 << 20)
  let name = String(decoding: UnsafeBufferPointer(start: place, count: count), as: UTF8.self)
  precondition(["stage", "other"].contains(name))
  return OpaquePointer(Unmanaged.passRetained(BundleBytes(canvas)).toOpaque())
}

private func bytes(_ handle: OpaquePointer) -> Unmanaged<BundleBytes> {
  Unmanaged.fromOpaque(UnsafeRawPointer(handle))
}

func exact_world_model_cancel(_ handle: OpaquePointer) {
  bytes(handle).takeRetainedValue().canvas.streams.leave()
}

func exact_world_model_append(_ handle: OpaquePointer, _ chunk: UnsafePointer<UInt8>?, _ count: Int)
  -> Bool
{
  let file = bytes(handle).takeUnretainedValue()
  file.data.append(chunk!, count: count)
  return file.data.count <= 3
}

func exact_world_model_finish_with_clips(
  _ handle: OpaquePointer, _ load: Bool, _ context: UInt,
  _ clip: (UInt, UnsafePointer<UInt8>?, Int, Double) -> Void,
  _ answer: (UInt, Bool, UnsafePointer<UInt8>?, Int) -> Void
) {
  precondition(!Thread.isMainThread)
  let file = bytes(handle).takeRetainedValue()
  let canvas = file.canvas
  precondition(canvas.drawing.try(), "two submissions for one canvas")
  defer {
    canvas.drawing.unlock()
    canvas.streams.leave()
  }
  if file.data == Data([1, 2, 5]) {
    precondition(load)
    NotificationCenter.default.post(name: .init("drawing"), object: nil)
    canvas.resume.wait()
  } else {
    precondition(file.data == (load ? Data([1, 2, 3]) : Data()))
  }
  if load {
    for (name, seconds) in [("Left", 0.5), ("Look up ↑", 1.25), ("Right", 2.0)] {
      Array(name.utf8).withUnsafeBufferPointer { clip(context, $0.baseAddress, $0.count, seconds) }
    }
  }
  answer(context, load, nil, 0)
}

private final class Download: URLProtocol {
  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func startLoading() {
    let url = request.url!
    precondition(url.path != "/redirected", "followed a redirect")
    if let status = Int(url.lastPathComponent) {
      let target = URL(string: "https://example.org/redirected")!
      let response = HTTPURLResponse(
        url: url, statusCode: status, httpVersion: nil,
        headerFields: ["Location": target.absoluteString])!
      client!.urlProtocol(
        self, wasRedirectedTo: URLRequest(url: target), redirectResponse: response)
      return
    }
    if url.path == "/slow" {
      NotificationCenter.default.post(name: .init("started"), object: nil)
      return
    }
    client!.urlProtocol(
      self,
      didReceive: HTTPURLResponse(
        url: url, statusCode: url.path == "/missing" ? 404 : 200, httpVersion: nil,
        headerFields: nil)!, cacheStoragePolicy: .notAllowed)
    client!.urlProtocol(self, didLoad: Data([1, 2]))
    let last: [UInt8]
    switch url.path {
    case "/large.glb": last = [3, 4]
    case "/draw": last = [5]
    default: last = [3]
    }
    client!.urlProtocol(self, didLoad: Data(last))
    client!.urlProtocolDidFinishLoading(self)
  }
  override func stopLoading() {
    if request.url!.path == "/slow" {
      NotificationCenter.default.post(name: .init("stopped"), object: nil)
    }
  }
}

@main struct WorldModelsTests {
  @MainActor static func main() async {
    DispatchQueue.global().asyncAfter(deadline: .now() + 10) { exit(1) }
    let policy = WorldModels.downloadConfiguration(.default)
    precondition(policy.timeoutIntervalForResource == 30)
    precondition(
      policy.urlCache == nil && policy.httpCookieStorage == nil
        && policy.urlCredentialStorage == nil)

    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Download.self]
    await checkModelCanvas(config)
    let models = WorldModels(configuration: config)
    let world = Canvas()
    let canvas = world.handle
    func send(_ path: String?, _ answer: @escaping (Bool, String?) -> Void) {
      models.send(
        canvas, place: "stage", url: path.map { URL(string: "https://example.org/" + $0)! },
        answer: answer)
    }
    let drawing = NotificationCenter.default.notifications(named: .init("drawing"))
      .makeAsyncIterator()
    var replaced = 0
    send("draw") { shown, error in
      precondition(!shown && error?.contains("replaced") == true)
      replaced += 1
    }
    _ = await drawing.next()
    await withCheckedContinuation { done in
      send(nil) { shown, error in
        precondition(!shown && error == nil)
        done.resume()
      }
      precondition(replaced == 1)
      // Another canvas can finish a frame while the unload waits for this one.
      let other = Canvas()
      let independent = WorldModels(configuration: config)
      independent.send(other.handle, place: "stage", url: nil) { shown, error in
        precondition(!shown && error == nil)
        independent.close()
        world.resume.signal()
      }
    }
    precondition(replaced == 1 && world.streams.wait(timeout: .now()) == .success)

    let clips = [
      WorldModelClip(name: "Left", duration: 0.5),
      WorldModelClip(name: "Look up ↑", duration: 1.25),
      WorldModelClip(name: "Right", duration: 2),
    ]
    for url in [URL(string: "https://example.org/good"), nil] {
      await withCheckedContinuation { done in
        models.sendWithClips(canvas, place: "stage", url: url) { shown, list, error in
          precondition(error == nil && shown == (url != nil))
          precondition(list == (shown ? clips : []))
          done.resume()
        }
      }
    }
    let redirects = ["301", "302", "307", "308"].map { ($0, $0) }
    for (path, why) in [("missing", "404"), ("large.glb", "large.glb exceeds 96 MiB")] + redirects {
      await withCheckedContinuation { done in
        send(path) { shown, error in
          precondition(!shown && error?.contains(why) == true)
          precondition(world.streams.wait(timeout: .now()) == .success, "still holds the stream")
          send("good") { shown, error in
            precondition(shown && error == nil)
            done.resume()
          }
        }
      }
    }
    for address in ["file:///preview.model", "https://", "https:///foo.model", "https://:443/x"] {
      var refused = false
      models.send(canvas, place: "stage", url: URL(string: address)!) { shown, error in
        refused = !shown && error?.contains("HTTPS") == true
      }
      precondition(refused, address)
    }
    for action in ["good", "clear", "close"] {
      let started = NotificationCenter.default.notifications(named: .init("started"))
        .makeAsyncIterator()
      let stopped = NotificationCenter.default.notifications(named: .init("stopped"))
        .makeAsyncIterator()
      var cancelled = 0
      send("slow") { _, error in
        precondition(error != nil)
        cancelled += 1
      }
      _ = await started.next()
      if action == "close" {
        let slow = URL(string: "https://example.org/slow")!
        models.send(canvas, place: "other", url: slow) { _, error in
          precondition(error != nil)
          cancelled += 1
        }
        _ = await started.next()
        models.send(canvas, place: "third", url: slow) { _, error in
          precondition(error?.contains("Wait") == true)
        }
        models.close()
        _ = await stopped.next()
      } else {
        await withCheckedContinuation { done in
          send(action == "clear" ? nil : action) { shown, error in
            precondition(error == nil && shown == (action == "good"))
            done.resume()
          }
        }
      }
      _ = await stopped.next()
      precondition(cancelled == (action == "close" ? 2 : 1))
    }
    var refused = false
    send("good") { shown, error in refused = !shown && error?.contains("closed") == true }
    precondition(refused)

    let closing = WorldModels(configuration: config)
    var closed = 0
    closing.send(canvas, place: "stage", url: URL(string: "https://example.org/draw")!) {
      shown, error in
      precondition(!shown && error?.contains("closed") == true)
      closed += 1
    }
    _ = await drawing.next()
    closing.close()
    precondition(closed == 1)
    world.resume.signal()
    await withCheckedContinuation { done in
      world.streams.notify(queue: .main) { done.resume() }
    }
    precondition(closed == 1)
  }
}
