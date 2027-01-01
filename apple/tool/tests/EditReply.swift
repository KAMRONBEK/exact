import Foundation

final class OpenPresentation {
  enum End {
    case presented
    case refused(String)
  }
  var end: End?
}

final class Listener {
  var connection = 1
  let pipe = Pipe()
  var client: Int32 { pipe.fileHandleForReading.fileDescriptor }
  var buffer = Data()
  var automation = false
  func argument(_ key: String) -> String? { key == "--host-socket" && !automation ? nil : key }
  func previewRequest(_: Listener, _: Data) -> [String: Any]? { nil }
  func act(_ bytes: Data) { answers.append(bytes == Data([42])) }
  func request(_ bytes: [UInt8]) {
    pipe.fileHandleForWriting.write(Data(bytes))
    pipe.fileHandleForWriting.closeFile()
    receive()
  }
  var host: Listener { self }
  var session: Int? = 1, state = 0
  var currentUrl = "/notes/42"
  let attached = true
  var frame: OpenPresentation?
  var answers = [Bool]()
  var urls = [String]()
  var pending: (() -> Void)?
  var edits = 0
  func settled(_ done: @escaping () -> Void) { pending = done }
  func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
    var count = 0
    guard let ptr = read(&count) else { return "" }
    return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
  }
  func exact_session_url(_: Int, _ count: UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>? {
    let bytes = Array(currentUrl.utf8)
    count.pointee = bytes.count
    let copy = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes.count)
    copy.initialize(from: bytes, count: bytes.count)
    return UnsafePointer(copy)
  }
  func exact_host_edit(_: Int, _: Int?, _ bytes: UnsafePointer<UInt8>?, _ length: Int) -> Bool {
    edits += 1
    return length == 1 && bytes?.pointee == 42
  }
  func takeOpening(_ attempt: OpenPresentation) { frame = attempt }
  var reason: String?
  func sessionError() -> String { "program changed" }
  func send(_ reply: [String: Any]) {
    answers.append(reply["applied"] as! Bool)
    reason = reply["reason"] as? String
  }
  func send(_ reply: [String: String]) { urls.append(reply["url"]!) }
  func disconnect() { connection += 1 }
  // receiveEdit
  func run(_ leave: Int, _ accept: Bool) -> Bool {
    request([0, 0, 0, 1, 42])
    if leave == 1 { receive() }
    pending?()
    if leave == 1 { return edits == 0 && answers.isEmpty }
    guard answers.isEmpty, let frame else { return false }
    if leave == 2 { receive() }
    frame.end = accept ? .presented : .refused("frame refused")
    pending?()
    return answers == (leave == 2 ? [] : [accept]) && connection == 2
      && reason == (leave == 2 || accept ? nil : "frame refused")
  }
}

for leave in 0...2 {
  for accept in [false, true] {
    precondition(Listener().run(leave, accept))
  }
}

let refused = Listener()
refused.request([0, 0, 0, 1, 0])
refused.pending?()
precondition(
  refused.reason == "program changed" && refused.answers == [false] && refused.frame == nil)

let short = Listener()
short.request([0, 0, 0, 2, 42])
short.receive()
precondition(short.connection == 2 && short.pending == nil)

let both = Listener()
both.automation = true
both.request([42, 10])
both.pending?()
precondition(both.answers == [true])

let query = Listener()
query.request([0, 0, 0, 0])
precondition(query.urls == ["/notes/42"] && query.connection == 2 && query.edits == 0)
