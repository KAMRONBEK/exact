import Foundation

struct WorldModelClip: Equatable, Sendable {
  let name: String
  let duration: Double
}

/// One per canvas. Close before releasing the canvas handle.
@MainActor final class WorldModels {
  static let placeLimit = 2
  typealias Answer = (Bool, [WorldModelClip], String?) -> Void
  private let configuration: URLSessionConfiguration
  private let submissions = DispatchQueue(label: "Exact.WorldModels")
  private var active: [String: ModelDownload] = [:]
  private var closed = false

  init(configuration: URLSessionConfiguration = .ephemeral) {
    self.configuration = Self.downloadConfiguration(configuration)
  }

  static func downloadConfiguration(_ base: URLSessionConfiguration) -> URLSessionConfiguration {
    let configuration = base.copy() as! URLSessionConfiguration
    configuration.timeoutIntervalForResource = 30
    configuration.urlCache = nil
    configuration.httpCookieStorage = nil
    configuration.urlCredentialStorage = nil
    return configuration
  }

  static func accepts(_ url: URL) -> Bool {
    url.scheme?.lowercased() == "https" && url.host?.isEmpty == false
  }

  func send(
    _ canvas: OpaquePointer, place: String, url: URL?, answer: @escaping (Bool, String?) -> Void
  ) {
    sendWithClips(canvas, place: place, url: url) { shown, _, error in answer(shown, error) }
  }

  func sendWithClips(
    _ canvas: OpaquePointer, place: String, url: URL?,
    answer: @escaping Answer
  ) {
    guard !closed else { return answer(false, [], "The canvas is closed.") }
    if let url, !Self.accepts(url) {
      return answer(false, [], "Use an HTTPS address for the model.")
    }
    guard active[place] != nil || active.count < Self.placeLimit else {
      return answer(false, [], "Wait for a model request to finish before starting another place.")
    }
    let handle = Array(place.utf8).withUnsafeBufferPointer {
      exact_world_model_begin(canvas, $0.baseAddress, $0.count, 96 << 20)
    }
    guard let handle else { return answer(false, [], "The world is not ready for models.") }
    let request = ModelDownload(handle: handle, queue: submissions) {
      [weak self] request, shown, clips, error in
      if self?.active[place] === request { self?.active[place] = nil }
      answer(shown, clips, error)
    }
    let previous = active.updateValue(request, forKey: place)
    request.start(url, configuration: configuration)
    previous?.cancel("Another request replaced this model.")
  }

  func close() {
    closed = true
    let pending = active
    active.removeAll()
    for request in pending.values { request.cancel("The canvas closed.") }
  }
}

/// Only the main actor appends, up to the task's final callback. From then on
/// only the worker touches the handle. Its strong reference lasts through finish.
private final class ModelStream: @unchecked Sendable {
  private(set) var handle: OpaquePointer?
  init(_ handle: OpaquePointer) { self.handle = handle }
  deinit {
    if let handle { exact_world_model_cancel(handle) }
  }

  typealias Reply = (shown: Bool, clips: [WorldModelClip], error: String?)

  func finish(_ load: Bool) -> Reply {
    var result: Reply = (false, [], nil)
    withUnsafeMutablePointer(to: &result) { pointer in
      exact_world_model_finish_with_clips(
        handle!, load, UInt(bitPattern: pointer),
        { context, bytes, count, duration in
          let name = String(
            decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
          UnsafeMutablePointer<Reply>(bitPattern: context)!.pointee.clips.append(
            WorldModelClip(name: name, duration: duration))
        },
        { context, shown, bytes, count in
          let pointer = UnsafeMutablePointer<Reply>(bitPattern: context)!
          pointer.pointee.shown = shown
          pointer.pointee.error = bytes.map {
            String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self)
          }
        })
    }
    handle = nil
    return result
  }
}

@MainActor private final class ModelDownload: NSObject, @preconcurrency URLSessionDataDelegate {
  private var complete: ((ModelDownload, Bool, [WorldModelClip], String?) -> Void)?
  private var stream: ModelStream?
  private var task: URLSessionDataTask?
  private let queue: DispatchQueue

  init(
    handle: OpaquePointer, queue: DispatchQueue,
    complete: @escaping (ModelDownload, Bool, [WorldModelClip], String?) -> Void
  ) {
    stream = ModelStream(handle)
    self.queue = queue
    self.complete = complete
  }

  func start(_ url: URL?, configuration: URLSessionConfiguration) {
    guard let url else { return submit(false) }
    let session = URLSession(configuration: configuration, delegate: self, delegateQueue: .main)
    task = session.dataTask(with: url)
    task?.resume()
    session.finishTasksAndInvalidate()
  }

  func cancel(_ reason: String) {
    task?.cancel()
    reply(false, reason)
  }

  private func reply(_ shown: Bool, _ error: String?, clips: [WorldModelClip] = []) {
    let callback = complete
    complete = nil
    stream = nil
    callback?(self, shown, clips, error)
  }

  private func submit(_ load: Bool) {
    // A replacement releases queued bytes immediately. Once finish starts,
    // later submissions wait for its frame, even if its answer is obsolete.
    queue.async { [weak self, weak stream] in
      guard let stream else { return }
      let (shown, clips, error) = stream.finish(load)
      DispatchQueue.main.async { [weak self] in self?.reply(shown, error, clips: clips) }
    }
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
    cancel(
      "The server redirected the model request (HTTP \(response.statusCode)). Use a direct HTTPS address."
    )
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
      completionHandler(.cancel)
      reply(
        false,
        "The server did not return a model (HTTP \((response as? HTTPURLResponse)?.statusCode ?? 0))."
      )
      return
    }
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    guard let handle = stream?.handle else { return }
    let accepted = data.withUnsafeBytes {
      exact_world_model_append(handle, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
    }
    if !accepted {
      let name = dataTask.originalRequest?.url?.lastPathComponent ?? ""
      cancel("\(name.isEmpty ? "The model" : name) exceeds 96 MiB.")
    }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    self.task = nil
    guard complete != nil else { return }
    if let error { reply(false, error.localizedDescription) } else { submit(true) }
  }
}
