import ExactModules
import Foundation
import ObjectiveC

#if os(macOS)
  import AppKit
  public typealias ExactPresenter = NSWindow
#else
  import UIKit
  public typealias ExactPresenter = UIViewController
#endif

// Record types and fields start with a letter, so none can shadow this type
// in a generated binding.
public struct _ExactUnsafeInteger: LocalizedError {
  public let message: String
  public var errorDescription: String? { message }

  @usableFromInline
  init(_ path: [any CodingKey]) {
    var field = ""
    for key in path {
      if key.intValue == nil {
        field += (field.isEmpty ? "" : ".") + key.stringValue
      } else {
        field += "[]"
      }
    }
    let subject = field.isEmpty ? "The module result" : "Field \(field)"
    message =
      "\(subject) contains an integer outside the JavaScript safe integer range. Return a decimal string instead."
  }

  @inlinable
  public static func checked<T>(
    _ value: T, at path: @autoclosure () -> [any CodingKey] = [], _ valid: (T) -> Bool
  ) throws -> T {
    guard valid(value) else { throw Self(path()) }
    return value
  }
}

/// A dedicated result channel. The first valid result wins. The SDK never has
/// to infer a destination from whichever screen is currently visible.
@MainActor
public final class ExactSDKReply<Value: Sendable> {
  private var finish: ((Result<Value, Error>) -> Bool)?

  fileprivate init(_ finish: @escaping (Result<Value, Error>) -> Bool) {
    self.finish = finish
  }

  @discardableResult
  public func send(_ value: Value) -> Bool { consume(.success(value)) }

  @discardableResult
  public func fail(_ error: Error) -> Bool { consume(.failure(error)) }

  private func consume(_ result: Result<Value, Error>) -> Bool {
    let action = finish
    finish = nil
    return action?(result) ?? false
  }
}

/// The host creates a coordinator for one session. No callback or reservation
/// lives in static storage.
@MainActor
public final class ExactSDKHost {
  private struct Request {
    let call: CallContext
    let live: () -> Bool
    var resolve: ((_ starting: Bool) -> ExactPresenter?)?
    var presenting = false
    var ownsPresentation: Bool { !presenting || resolve?(false) != nil }
    var module: ObjectIdentifier?
    var grants: Set<String> = []
  }

  @MainActor private final class Slot {
    let ticket: UInt64
    var retire: (() -> Void)?
    var stop: (() -> Void)?
    var cancelled = false
    init(_ ticket: UInt64) { self.ticket = ticket }
  }

  private static let presenterKey = NSObject()
  private weak var anchor: ExactNativeView?

  // Multiple sessions can share a window. Reserve the presenting surface
  // even before the SDK has installed its sheet or child controller.
  private func reserveWindow(_ window: NSObject) throws -> () -> Void {
    let key = UnsafeRawPointer(Unmanaged.passUnretained(Self.presenterKey).toOpaque())
    guard objc_getAssociatedObject(window, key) == nil else {
      throw ModuleCallError.busy(resource: "presentation")
    }
    let reservation = NSObject()
    objc_setAssociatedObject(window, key, reservation, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return { [weak window] in
      guard let window, objc_getAssociatedObject(window, key) as? NSObject === reservation else {
        return
      }
      objc_setAssociatedObject(window, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }
  private var requests: [UInt64: Request] = [:]
  private var slots: [String: Slot] = [:]
  private var closed = false

  public init() { self.anchor = nil }
  public init(anchor: ExactNativeView) { self.anchor = anchor }

  public func begin(
    _ call: CallContext, resolve: ((Bool) -> ExactPresenter?)? = nil, live: @escaping () -> Bool
  ) {
    guard !closed, requests[call.requestId] == nil else { return }
    requests[call.requestId] = Request(call: call, live: live, resolve: resolve)
  }

  public func ownsPresentation(_ ticket: UInt64) -> Bool {
    requests[ticket]?.ownsPresentation == true
  }

  public func retireDetachedPresentation() -> UInt64? {
    guard let ticket = slots["presentation"]?.ticket, !ownsPresentation(ticket) else { return nil }
    retire(ticket)
    return ticket
  }

  public func bind(_ module: ExactModuleContext, _ call: CallContext, grants: Set<String>) {
    guard var request = requests[call.requestId], request.call == call, request.module == nil else {
      return
    }
    request.module = ObjectIdentifier(module)
    request.grants = grants
    requests[call.requestId] = request
    module.services = self
  }

  public func retire(_ ticket: UInt64) {
    requests.removeValue(forKey: ticket)
    for (key, slot) in slots where slot.ticket == ticket { cancel(key, slot) }
  }

  public func close() {
    closed = true
    for ticket in Array(requests.keys) { retire(ticket) }
    closePickedFiles(self)
    anchor = nil
  }

  private func cancel(_ key: String, _ slot: Slot) {
    guard slots[key] === slot else { return }
    slots.removeValue(forKey: key)
    slot.cancelled = true
    slot.retire?()
    slot.stop?()
  }

  fileprivate func require(_ call: CallContext, module: ExactModuleContext, grant: String? = nil)
    throws
  {
    guard !closed, let request = requests[call.requestId], request.call == call,
      request.module == ObjectIdentifier(module), request.live(), request.ownsPresentation,
      !Task.isCancelled
    else { throw ModuleCallError.cancelled(requestId: call.requestId) }
    if let grant, !request.grants.contains(grant) {
      throw ModuleCallError.grantDenied(capability: grant)
    }
  }

  fileprivate func reservePresenter(_ call: CallContext) throws -> (ExactPresenter, () -> Void) {
    let inactive = ModuleCallError.declaredRefusal(
      reason: "Presentation needs a live foreground user action")
    guard call.userActivation, call.foreground, let anchor else { throw inactive }
    #if os(macOS)
      guard let window = anchor.window else { throw inactive }
      guard window.isVisible, NSApp.isActive, window.attachedSheet == nil else {
        throw ModuleCallError.busy(resource: "presentation")
      }
      return (window, try reserveWindow(window))
    #else
      // UIKit detaches the session view while an opaque full-screen route is visible.
      guard let owner = requests[call.requestId]?.resolve?(true),
        let window = owner.viewIfLoaded?.window,
        window.windowScene?.activationState == .foregroundActive,
        anchor.window == nil || anchor.window === window, owner.presentedViewController == nil,
        !owner.isBeingPresented, !owner.isBeingDismissed, owner.transitionCoordinator == nil
      else {
        throw ModuleCallError.busy(resource: "presentation")
      }
      let release = try reserveWindow(window)
      requests[call.requestId]?.presenting = true
      return (owner, release)
    #endif
  }

  fileprivate func run<Value: Sendable>(
    _ call: CallContext, module: ExactModuleContext, key: String,
    start: @MainActor (ExactSDKReply<Value>) throws -> () -> Void
  ) async throws -> Value {
    try require(call, module: module)
    guard slots[key] == nil else { throw ModuleCallError.busy(resource: key) }
    let slot = Slot(call.requestId)
    slots[key] = slot
    let result: Result<Value, Error> = await withTaskCancellationHandler {
      await withCheckedContinuation { continuation in
        slot.retire = {
          continuation.resume(
            returning: .failure(ModuleCallError.cancelled(requestId: call.requestId)))
        }
        let reply = ExactSDKReply<Value> { [weak self, weak slot] result in
          guard let self, let slot, self.slots[key] === slot else { return false }
          guard let request = self.requests[call.requestId], request.live(),
            request.ownsPresentation
          else {
            self.cancel(key, slot)
            return false
          }
          self.slots.removeValue(forKey: key)
          continuation.resume(returning: result)
          return true
        }
        do {
          let stop = try start(reply)
          if slot.cancelled { stop() } else { slot.stop = stop }
        } catch {
          reply.fail(error)
        }
      }
    } onCancel: {
      Task { @MainActor [weak self, weak slot] in
        if let slot { self?.cancel(key, slot) }
      }
    }
    try require(call, module: module)
    return try result.get()
  }
}

extension ExactModuleContext {
  func sdk(_ call: CallContext, grant: String? = nil) throws -> ExactSDKHost {
    guard let host = services as? ExactSDKHost else {
      throw ModuleCallError.cancelled(requestId: call.requestId)
    }
    try host.require(call, module: self, grant: grant)
    return host
  }

  /// Reserve a session facility until its correlated callback finishes. Return
  /// a cancellation action that unregisters the callback from the SDK.
  public func withSDKResult<Value: Sendable>(
    _ call: CallContext, facility: String,
    start: @MainActor (ExactSDKReply<Value>) throws -> () -> Void
  ) async throws -> Value {
    try await sdk(call).run(call, module: self, key: "sdk." + facility, start: start)
  }

  /// Present from the originating foreground scene only. The returned action
  /// dismisses the SDK screen when the engine revokes the request.
  public func present<Value: Sendable>(
    _ call: CallContext,
    start: @MainActor (ExactPresenter, ExactSDKReply<Value>) throws -> () -> Void
  ) async throws -> Value {
    let host = try sdk(call)
    let (presenter, release) = try host.reservePresenter(call)
    defer { release() }
    return try await host.run(call, module: self, key: "presentation") { reply in
      try start(presenter, reply)
    }
  }
}

// The file provider supplies the concrete overload only for apps with a temporary file grant.
private func closePickedFiles(_: some AnyObject) {}
