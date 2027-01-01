// Runtime transport for generated typed device package bindings (`ExactPackages`)
// (LLP 1279 step 5c).

import CExactLibrary

internal struct PackageReplyData: Sendable {
  let value: Value
  let views: [[UInt8]]
}

internal final class PackageSubState {
  let call: UInt64
  var queue: [Result<PackageReplyData, ExactError>] = []
  var ended = false
  var waiters = WaiterQueue<PackageReplyData?>()

  init(call: UInt64) {
    self.call = call
  }
}

/// Async sequence of typed events or samples emitted by a device package.
///
/// Dropping `PackageEvents` automatically unsubscribes (`EXACT_PACKAGE_UNSUBSCRIBE`).
public final class PackageEvents<Element: Sendable>: AsyncSequence, @unchecked Sendable {
  private let subId: UInt64
  private let shared: SharedState
  private let decode: @Sendable (Value, inout [[UInt8]]) throws -> Element
  private var closed = false

  internal init(
    subId: UInt64,
    shared: SharedState,
    decode: @escaping @Sendable (Value, inout [[UInt8]]) throws -> Element
  ) {
    self.subId = subId
    self.shared = shared
    self.decode = decode
  }

  /// Awaits the next event or sample, returning `nil` when the subscription ends cleanly.
  ///
  /// A cancelled wait, or an event that does not decode, leaves the subscription open.
  public func next() async throws -> Element? {
    if closed { return nil }
    guard let runtime = currentRuntimeOnTurnThread() else { return nil }
    let item: PackageReplyData?
    do {
      item = try await runtime.nextPackageEvent(subId: subId)
    } catch let error as ExactError {
      closed = true
      throw error
    }
    guard let item else {
      closed = true
      return nil
    }
    var mutableViews = item.views
    return try decode(item.value, &mutableViews)
  }

  /// Cancels the subscription immediately.
  public func cancel() {
    guard !closed else { return }
    closed = true
    if let runtime = currentRuntimeOnTurnThread() {
      runtime.unsubscribePackageOnTurnThread(subId)
    } else {
      shared.scheduleUnsubscribePackage(subId)
    }
  }

  deinit {
    if !closed {
      closed = true
      shared.scheduleUnsubscribePackage(subId)
    }
  }

  public struct AsyncIterator: AsyncIteratorProtocol {
    private let stream: PackageEvents<Element>
    internal init(stream: PackageEvents<Element>) { self.stream = stream }
    public mutating func next() async throws -> Element? {
      try await stream.next()
    }
  }

  public func makeAsyncIterator() -> AsyncIterator {
    AsyncIterator(stream: self)
  }
}

/// Low-level package transport used by generated `ExactPackages` modules.
public enum Packages {
  public static func call(
    package: String,
    operation: String,
    args: Value,
    views: [[UInt8]] = []
  ) async throws -> (Value, [[UInt8]]) {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_CONTEXT", "only the code of a source can do this, on the library's thread")
    }
    let reply = try await runtime.packageCall(
      package: package, operation: operation, args: args, views: views)
    return (reply.value, reply.views)
  }

  public static func subscribe<T: Sendable>(
    package: String,
    event: String,
    args: Value,
    views: [[UInt8]] = [],
    decode: @escaping @Sendable (Value, inout [[UInt8]]) -> T?
  ) throws -> PackageEvents<T> {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_CONTEXT", "only the code of a source can do this, on the library's thread")
    }
    let subId = runtime.packageSubscribe(
      package: package, event: event, args: args, views: views)
    let label = "\(package).\(event)"
    return PackageEvents(subId: subId, shared: runtime.shared) { val, viewList in
      guard let item = decode(val, &viewList) else {
        throw ExactError.code("E_PROTOCOL", "unexpected event from \(label)")
      }
      return item
    }
  }

  /// Encodes sidecar binary bytes for package arguments (`"@<idx>"`).
  public static func encodeBytes(_ data: [UInt8], views: inout [[UInt8]]) -> Value {
    let idx = views.count
    views.append(data)
    return .text("@\(idx)")
  }

  /// Decodes sidecar binary bytes (`"@<idx>"`) or base64 text from a package reply or event.
  public static func decodeBytes(_ val: Value, views: inout [[UInt8]]) -> [UInt8]? {
    guard let text = val.text else { return nil }
    if text.hasPrefix("@"), let idx = Int(text.dropFirst()), idx >= 0 && idx < views.count {
      let bytes = views[idx]
      views[idx] = []
      return bytes
    }
    return decodeExactBase64(text)
  }
}

extension Runtime {
  internal func packageCall(
    package: String,
    operation: String,
    args: Value,
    views: [[UInt8]]
  ) async throws -> PackageReplyData {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<PackageReplyData>()
    serviceReplies[number] = (call: call, slot: .package(waiter))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .packageOp(
          kind: UInt8(EXACT_PACKAGE_CALL),
          id: number,
          package: package,
          name: operation,
          args: args,
          views: views
        ),
        body: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  internal func packageSubscribe(
    package: String,
    event: String,
    args: Value,
    views: [[UInt8]]
  ) -> UInt64 {
    let call = CurrentContext.callID
    nextPkgSub += 1
    let subId = nextPkgSub
    pkgSubs[subId] = PackageSubState(call: call)
    work.pushBack(
      WorkItem(
        call: call,
        request: nil,
        payload: .packageOp(
          kind: UInt8(EXACT_PACKAGE_SUBSCRIBE),
          id: subId,
          package: package,
          name: event,
          args: args,
          views: views
        ),
        body: nil,
        viewIndex: nil
      )
    )
    return subId
  }

  internal func nextPackageEvent(subId: UInt64) async throws -> PackageReplyData? {
    guard let sub = pkgSubs[subId] else { return nil }
    if !sub.queue.isEmpty {
      let item = sub.queue.removeFirst()
      if sub.ended && sub.queue.isEmpty {
        pkgSubs.removeValue(forKey: subId)
      }
      return try item.get()
    }
    if sub.ended {
      pkgSubs.removeValue(forKey: subId)
      return nil
    }
    return try await sub.waiters.add().wait()
  }

  internal func unsubscribePackageOnTurnThread(_ subId: UInt64) {
    if let sub = pkgSubs.removeValue(forKey: subId) {
      sub.waiters.finish(.success(nil))
      work.pushBack(
        WorkItem(
          call: UInt64(EXACT_SESSION),
          request: nil,
          payload: .record([
            .number(Double(EXACT_PACKAGE_UNSUBSCRIBE)),
            .number(Double(subId)),
          ]),
          body: nil,
          viewIndex: nil
        )
      )
    }
  }

  internal func readPackageViewsList(_ value: Value, views: UnsafeBufferPointer<exact_view>)
    -> [[UInt8]]?
  {
    guard case .list(let places) = value else { return nil }
    var out: [[UInt8]] = []
    out.reserveCapacity(places.count)
    for p in places {
      guard let idx = p.whole, idx < UInt64(views.count),
        let data = readEventViewBytes(views[Int(idx)])
      else { return nil }
      out.append(data)
    }
    return out
  }

  internal func hearPackageResult(
    fields: [Value], views: UnsafeBufferPointer<exact_view>
  ) -> Bool {
    guard fields.count == 7,
      let req = fields[1].whole,
      let ok = fields[2].bool,
      let viewBytes = readPackageViewsList(fields[4], views: views),
      let code = fields[5].text,
      let msg = fields[6].text
    else { return false }
    if let entry = serviceReplies.removeValue(forKey: req) {
      switch entry.slot {
      case .package(let waiter):
        if ok {
          waiter.resolve(.success(PackageReplyData(value: fields[3], views: viewBytes)))
        } else {
          waiter.resolve(.failure(ExactError.code(code, msg)))
        }
      default:
        entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
      }
    }
    return true
  }

  internal func hearPackageEvent(
    fields: [Value], views: UnsafeBufferPointer<exact_view>
  ) -> Bool {
    guard fields.count == 7,
      let subId = fields[1].whole,
      let evKindRaw = fields[2].whole,
      let evKind = UInt8(exactly: evKindRaw),
      let viewBytes = readPackageViewsList(fields[4], views: views),
      let code = fields[5].text,
      let msg = fields[6].text
    else { return false }
    guard let sub = pkgSubs[subId] else { return true }
    switch Int32(evKind) {
    case Int32(EXACT_PKG_EVENT_ITEM):
      let item = PackageReplyData(value: fields[3], views: viewBytes)
      if !sub.waiters.give(item) {
        sub.queue.append(.success(item))
      }
    case Int32(EXACT_PKG_EVENT_END):
      sub.ended = true
      if !sub.waiters.isEmpty {
        sub.waiters.finish(.success(nil))
        pkgSubs.removeValue(forKey: subId)
      }
    case Int32(EXACT_PKG_EVENT_ERROR):
      let err = ExactError.code(code, msg)
      sub.ended = true
      if sub.waiters.isEmpty {
        sub.queue.append(.failure(err))
      } else {
        sub.waiters.finish(.failure(err))
        pkgSubs.removeValue(forKey: subId)
      }
    default:
      return false
    }
    return true
  }

  internal func dropCallPackages(id: UInt64) {
    for (subId, sub) in pkgSubs where sub.call == id {
      pkgSubs.removeValue(forKey: subId)
      sub.ended = true
      sub.waiters.finish(.success(nil))
    }
  }

  internal func clearPackagesOnClose() {
    for (_, sub) in pkgSubs {
      sub.ended = true
      sub.waiters.finish(.success(nil))
    }
    pkgSubs.removeAll()
  }
}
