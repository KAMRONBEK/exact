import Foundation

final class LentBytes {
  let pointer: UnsafeMutablePointer<UInt8>
  let count: Int
  init(_ data: Data) {
    count = data.count
    pointer = .allocate(capacity: max(1, count))
    data.copyBytes(to: pointer, count: count)
  }
  convenience init(_ text: String) { self.init(Data(text.utf8)) }
  deinit { pointer.deallocate() }
  func lend(_ n: UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8> {
    n.pointee = count
    return UnsafePointer(pointer)
  }
}
final class CarrierCall {
  var kept = false
  var destination = ""
  var reader: UnsafeMutableRawPointer?
  var headers: [(LentBytes, LentBytes)] = []
  var preparing: (() -> Void)?
  var released: (() -> Void)?
  deinit { released?() }
  let url: LentBytes
  let method: LentBytes
  let body: LentBytes
  init(_ url: String, _ method: String, _ body: Data) {
    self.url = LentBytes(url)
    self.method = LentBytes(method)
    self.body = LentBytes(body)
  }
}
final class CarrierAnswer {
  var message = ""
  let kind: UInt32
  let status: UInt16
  init(kind: UInt32 = 0, status: UInt16 = 0) {
    self.kind = kind
    self.status = status
  }
}
final class CarrierBoundary {
  let done = DispatchSemaphore(value: 0)
  let accepted = LentBytes("Accepted")
  var next: UnsafeMutableRawPointer?
  var cancel: UInt64?
  var answer = CarrierAnswer()
}
func call(_ raw: UnsafeRawPointer) -> CarrierCall {
  Unmanaged<CarrierCall>.fromOpaque(raw).takeUnretainedValue()
}
func exact_carrier_ticket(_ raw: UnsafeRawPointer) -> UInt64 { UInt64(UInt(bitPattern: raw)) }
func exact_carrier_poll(
  _ engine: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer,
  _ start: (UnsafeMutableRawPointer?, UnsafeMutableRawPointer?, UInt32) -> Void,
  _ abort: (UnsafeMutableRawPointer?, UInt64) -> Void
) {
  let boundary = Unmanaged<CarrierBoundary>.fromOpaque(engine).takeUnretainedValue()
  if let next = boundary.next {
    boundary.next = nil
    start(context, next, 0)
  }
  if let ticket = boundary.cancel {
    boundary.cancel = nil
    abort(context, ticket)
  }
}
func exact_carrier_url(_ raw: UnsafeRawPointer, _ n: UnsafeMutablePointer<Int>) -> UnsafePointer<
  UInt8
>? { call(raw).url.lend(n) }
func exact_carrier_method(_ raw: UnsafeRawPointer, _ n: UnsafeMutablePointer<Int>) -> UnsafePointer<
  UInt8
>? {
  let request = call(raw)
  request.preparing?()
  return request.method.lend(n)
}
func exact_carrier_request_body(_ raw: UnsafeRawPointer, _ n: UnsafeMutablePointer<Int>)
  -> UnsafePointer<UInt8>?
{ call(raw).body.lend(n) }
func exact_carrier_header_count(_ raw: UnsafeRawPointer) -> Int { call(raw).headers.count }
func exact_carrier_header_name(
  _ raw: UnsafeRawPointer, _ index: Int, _ n: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? { call(raw).headers[index].0.lend(n) }
func exact_carrier_header_value(
  _ raw: UnsafeRawPointer, _ index: Int, _ n: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? { call(raw).headers[index].1.lend(n) }
func exact_carrier_body_ceiling() -> Int { 1_048_576 }
func exact_carrier_release(_ raw: UnsafeMutableRawPointer) {
  Unmanaged<CarrierCall>.fromOpaque(raw).release()
}
func exact_carrier_request_debug(_ raw: UnsafeRawPointer, _ n: UnsafeMutablePointer<Int>)
  -> UnsafePointer<UInt8>?
{
  let pointer = UnsafeMutablePointer<UInt8>.allocate(capacity: 2)
  pointer.initialize(from: Array("{}".utf8), count: 2)
  n.pointee = 2
  return UnsafePointer(pointer)
}
func exact_carrier_debug_free(_ raw: UnsafeMutablePointer<UInt8>, _ n: Int) { raw.deallocate() }
func exact_carrier_failure(_ message: UnsafePointer<CChar>, _ kind: UInt32)
  -> UnsafeMutableRawPointer?
{
  let answer = CarrierAnswer(kind: kind)
  answer.message = String(cString: message)
  return Unmanaged.passRetained(answer).toOpaque()
}
func exact_carrier_response(_ status: UInt16) -> UnsafeMutableRawPointer? {
  Unmanaged.passRetained(CarrierAnswer(status: status)).toOpaque()
}
func exact_carrier_header(
  _ raw: UnsafeMutableRawPointer, _ name: UnsafePointer<CChar>, _ value: UnsafePointer<CChar>
) {}
func exact_carrier_body(_ raw: UnsafeMutableRawPointer, _ body: UnsafePointer<UInt8>?, _ n: Int) {}
func exact_carrier_deliver(
  _ engine: UnsafeMutableRawPointer, _ request: UnsafeMutableRawPointer,
  _ reply: UnsafeMutableRawPointer, _ n: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  let boundary = Unmanaged<CarrierBoundary>.fromOpaque(engine).takeUnretainedValue()
  boundary.answer = Unmanaged<CarrierAnswer>.fromOpaque(reply).takeRetainedValue()
  boundary.done.signal()
  return boundary.accepted.lend(n)
}
#if !KEPT_PICTURES
  struct ExactAccountHost {}
  final class AccountOriginHost {
    func pump() {}
    func authorize(_ url: String, _ callback: String, _ done: (Int32, String?) -> Void) {}
  }
  func ibexReadsBody(_ head: [String]) -> Bool { head.first == "stream" }
  func exact_account_origin_proxy(_ done: UnsafeMutableRawPointer?) -> UInt16 { 0 }
  func exact_account_origin_streaming(_ done: UnsafeMutableRawPointer?) -> Bool {
    UInt(bitPattern: done) == 2
  }
  func exact_account_origin_part(
    _ done: UnsafeMutableRawPointer, _ status: UInt16, _ data: UnsafePointer<UInt8>?, _ count: Int
  ) -> Bool { true }
#endif
