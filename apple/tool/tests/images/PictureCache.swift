import UIKit

var release: (() -> Void)?
@discardableResult func exact_request_picture(
  _ request: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer?,
  _ drop: @escaping (UnsafeMutableRawPointer?) -> Void
) -> Bool {
  if let context { release = { drop(context) } }
  return true
}

extension SourcePictures {
  func callbacks(_ name: String) -> Int {
    lock.withLock { stored[name]?.evictions.count ?? 0 }
  }
}

let loader = ImageLoader()
let pictures = loader.pictures
let png = UIGraphicsImageRenderer(size: CGSize(width: 24, height: 24)).pngData {
  $0.fill(CGRect(x: 0, y: 0, width: 24, height: 24))
}
let inline = "data:image/png;base64," + png.base64EncodedString()
precondition(PictureSource(name: inline).name.isEmpty, "kept an inline image for release")
let receive = pictures.receive(Unmanaged.passUnretained(loader).toOpaque())!
let record = try JSONSerialization.jsonObject(with: receive(png)!) as! [String: Any]
let name = record["src"] as! String
func load(_ side: Int, into reader: ImageLoader = loader, expecting count: Int) {
  var loaded = false
  reader.loadAsset(name, pixels: CGSize(width: side, height: side)) { result in
    guard case .success = result else { fatalError("decode failed") }
    loaded = true
  }
  let end = Date().addingTimeInterval(10)
  while !loaded && Date() < end { RunLoop.main.run(mode: .default, before: end) }
  precondition(loaded)
  let actual = pictures.callbacks(name)
  precondition(actual == count, "expected \(count) callbacks, found \(actual)")
}

loader.setDecodedLimit(1)
load(48, expecting: 0)
loader.setDecodedLimit(1024 * 1024)
for side in [48, 256, 48] {
  load(side, expecting: 1)
  loader.trimDecodedCache(to: 0)
  precondition(pictures.callbacks(name) == 0, "evicted size still registered")
}
load(48, expecting: 1)
autoreleasepool {
  let second = ImageLoader()
  second.pictures = pictures
  load(48, into: second, expecting: 2)
}
precondition(pictures.callbacks(name) == 1, "closed window still registered")
release!()
let end = Date().addingTimeInterval(10)
while loader.decodedBytes > 0 && Date() < end { RunLoop.main.run(mode: .default, before: end) }
precondition(loader.decodedBytes == 0 && pictures.expired(name))

// Drive both request paths through the delegate, returning to the original URL.
func answerRedirect(_ reader: ImageLoader, _ task: URLSessionDataTask) {
  let url = task.originalRequest!.url!
  let session = reader.session
  let delegate = reader.delegate
  for next in [url.appendingPathComponent("away"), url] {
    let moved = HTTPURLResponse(url: url, statusCode: 302, httpVersion: nil, headerFields: nil)!
    delegate.urlSession(
      session, task: task, willPerformHTTPRedirection: moved, newRequest: URLRequest(url: next)
    ) { precondition($0 != nil) }
  }
  let status = url.path == "/picture" ? 200 : 304
  let response = HTTPURLResponse(
    url: url, statusCode: status, httpVersion: nil, headerFields: ["Cache-Control": "max-age=600"])!
  delegate.urlSession(session, dataTask: task, didReceive: response) { _ in }
  if status == 200 { delegate.urlSession(session, dataTask: task, didReceive: png) }
  delegate.urlSession(session, task: task, didCompleteWithError: nil)
}

func checkRedirect(_ path: String) {
  let url = URL(string: "https://\(UUID().uuidString).test/\(path)")!
  let cache = loader.diskCache
  defer { cache.remove(url) }
  let stale = HTTPURLResponse(
    url: url, statusCode: 200, httpVersion: nil,
    headerFields: ["Cache-Control": "max-age=0", "ETag": "old"])!
  let small = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2)).pngData { _ in }
  cache.store(url, response: stale, data: small)
  let old = cache.lookup(url)!
  loader.revalidateBackground(url, existing: old)
  precondition(cache.lookup(url)!.meta.maxAgeMs == 0, "background refreshed stale metadata")
  for _ in 0..<(path == "picture" ? 2 : 1) {
    var done = false
    loader.load(url, pixels: ImagePixels.whole, fit: 2) { result in
      switch result {
      case .success(let image):
        precondition(path == "picture" && image.natural.width >= 24, "revived stale picture")
      case .failure(let error):
        precondition((error as NSError).code == 304, "decoded stale bytes: \(error)")
        precondition(loader.flights[url] == nil, "scheduled an empty decode")
      }
      done = true
    }
    let deadline = Date().addingTimeInterval(10)
    while !done && Date() < deadline { RunLoop.main.run(mode: .default, before: deadline) }
    precondition(done)
    loader.trimDecodedCache(to: 0)
    let entry = cache.lookup(url)!
    precondition(entry.data == old.data && entry.meta.maxAgeMs == 0, "redirect replaced disk entry")
  }
}
checkRedirect("picture")
checkRedirect("empty")

// One loader per launch, even when a fallback brings back a name a newer release drew.
func releasePictureReader(_ reader: ImageLoader, _ path: String) -> (() throws -> (Data, CGFloat)?)?
{
  guard path == "assets/mark.svg" else { return nil }
  let scale: CGFloat = reader === loader ? 3 : 1
  let bytes = png
  return { (bytes, scale) }
}

func checkRelease(_ reader: ImageLoader, scale: CGFloat) {
  var size: CGSize?
  reader.loadAsset("assets/mark.svg", pixels: CGSize(width: 48, height: 48)) {
    size = try! $0.get().natural
  }
  let end = Date().addingTimeInterval(10)
  while size == nil && Date() < end { RunLoop.main.run(mode: .default, before: end) }
  let edge = CGFloat(UIImage(data: png)!.cgImage!.width) / scale
  precondition(size == CGSize(width: edge, height: edge))
}
checkRelease(loader, scale: 3)
checkRelease(ImageLoader(), scale: 1)
checkRelease(loader, scale: 3)
