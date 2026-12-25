import Foundation

struct VideoSource: Equatable {
  let url: URL
  let jpeg: Bool

  init?(_ source: String, format: String) {
    guard ["mjpeg", "avcc"].contains(format), let url = URL(string: source),
      let host = url.host, !host.isEmpty, url.user == nil, url.password == nil,
      let scheme = url.scheme?.lowercased(),
      scheme == "https" || (scheme == "http" && ["127.0.0.1", "::1"].contains(host))
    else { return nil }
    self.url = url
    jpeg = format == "mjpeg"
  }
}

// URLSession serializes delegate calls. Only that queue mutates the reader.
private final class Receiver: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  private var reader: FrameReader
  private let units: AsyncStream<AccessUnit>.Continuation

  init(_ source: VideoSource, units: AsyncStream<AccessUnit>.Continuation) {
    reader = FrameReader(jpeg: source.jpeg)
    self.units = units
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    // Declining the redirect alone can leave the task reading an unbounded response.
    task.cancel()
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask,
    didReceive response: URLResponse,
    completionHandler: @escaping @Sendable (URLSession.ResponseDisposition) -> Void
  ) {
    completionHandler((response as? HTTPURLResponse)?.statusCode == 200 ? .allow : .cancel)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    do {
      try reader.append(data) { units.yield($0) }
    } catch {
      dataTask.cancel()
    }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    units.finish()
  }
}

final class VideoStream {
  let frames: AsyncStream<VideoFrame>
  let decode: Task<Void, Never>

  init(_ source: VideoSource) {
    let (input, units) = AsyncStream.makeStream(
      of: AccessUnit.self,
      bufferingPolicy: .bufferingNewest(source.jpeg ? 1 : 8))
    let (frames, sink) = AsyncStream.makeStream(
      of: VideoFrame.self, bufferingPolicy: .bufferingNewest(1))
    self.frames = frames
    let config = URLSessionConfiguration.ephemeral
    config.urlCache = nil
    config.httpCookieStorage = nil
    config.urlCredentialStorage = nil
    let session = URLSession(
      configuration: config, delegate: Receiver(source, units: units), delegateQueue: nil)
    decode = Task.detached(priority: .userInitiated) {
      defer {
        session.invalidateAndCancel()
        sink.finish()
      }
      let decoder = FrameDecoder()
      for await unit in input {
        guard !Task.isCancelled else { return }
        do {
          try decoder.decode(unit) { sink.yield($0) }
        } catch { return }
      }
    }
    session.dataTask(with: source.url).resume()
  }

  deinit { decode.cancel() }
}
