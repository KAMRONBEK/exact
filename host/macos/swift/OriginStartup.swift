import AppKit
import Foundation
import os

/// Coalesce writer notifications for one start and the windows it serves.
private final class MacOriginWake: Sendable {
  private let queued = OSAllocatedUnfairLock(initialState: false)
  private let drain: @MainActor @Sendable () -> Void

  init(_ drain: @escaping @MainActor @Sendable () -> Void) { self.drain = drain }

  func signal() {
    let pending = queued.withLock { value in
      defer { value = true }
      return value
    }
    guard !pending else { return }
    DispatchQueue.main.async {
      self.queued.withLock { $0 = false }
      self.drain()
    }
  }
}

@MainActor
class MacOriginStartup {
  private weak var hostView: SessionView?
  private var start: OpaquePointer?
  private var deadline: DispatchWorkItem?
  private var first: UInt64 = 1
  private lazy var wake = MacOriginWake { [weak self] in self?.pump() }

  deinit {
    deadline?.cancel()
    if let start { exact_origin_drop(start) }
  }

  func begin(in hostView: SessionView) {
    self.hostView = hostView
    first = hostView.sessionId
    guard let planPath = Bundle.main.path(forResource: "origin", ofType: "plan") else {
      return refuse("Missing Resources/origin.plan. Rebuild the app.")
    }
    let dirPath: String
    let args = ProcessInfo.processInfo.arguments
    if let idx = args.firstIndex(of: "--exact-origin-dir"), idx + 1 < args.count {
      dirPath = args[idx + 1]
    } else {
      let files = FileManager.default
      let bundleId = Bundle.main.bundleIdentifier ?? "org.exact.macos"
      let appSupport =
        (try? files.url(
          for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true))
        ?? files.temporaryDirectory
      let bundleDir = appSupport.appendingPathComponent(bundleId, isDirectory: true)
      try? files.createDirectory(at: bundleDir, withIntermediateDirectories: true)
      dirPath = bundleDir.appendingPathComponent("Origin", isDirectory: true).path
    }
    let w = Float(max(1, hostView.bounds.width))
    let h = Float(max(1, hostView.bounds.height))
    let font = Float(NSFont.systemFontSize)
    let ctx = Unmanaged.passRetained(wake).toOpaque()
    start = exact_origin_begin(
      planPath, dirPath, w, h, font, measureStyledTextMac, Int(truncatingIfNeeded: first), ctx,
      { ptr, _ in Unmanaged<MacOriginWake>.fromOpaque(ptr!).takeUnretainedValue().signal() },
      { Unmanaged<MacOriginWake>.fromOpaque($0!).release() })
    pump()
  }

  func resume() {
    guard let hostView, let raw = hostView.session else { return }
    exact_origin_session_pump(raw)
    hostView.take()
  }

  func mount(_ raw: UnsafeMutableRawPointer, first: UInt64) {
    guard let hostView, !hostView.retired else { return exact_session_free(raw) }
    hostView.mountPreparedOriginSession(raw)
  }

  func refuse(_ message: String) {
    if let hostView { showRefusal(message, in: hostView) }
  }

  func showRefusal(_ message: String, in hostView: SessionView) {
    let label = NSTextField(wrappingLabelWithString: message)
    let bounds = hostView.bounds
    label.frame = bounds.insetBy(dx: min(20, bounds.width / 10), dy: min(20, bounds.height / 10))
    label.autoresizingMask = [.width, .height]
    hostView.addSubview(label)
    hostView.presentRefusal("origin refusal: \(message)")
  }

  private func pump() {
    guard let start else { return resume() }
    deadline?.cancel()
    var session: UnsafeMutableRawPointer?
    switch exact_origin_pump(start, &session) {
    case ExactOriginWaiting:
      let ns = exact_origin_deadline_ns(start)
      let clampedNs = Int(min(ns, UInt64(Int.max)))
      let item = DispatchWorkItem { [weak self] in self?.pump() }
      deadline = item
      DispatchQueue.main.asyncAfter(deadline: .now() + .nanoseconds(clampedNs), execute: item)
    case ExactOriginReady:
      exact_origin_drop(start)
      self.start = nil
      guard let session else { return }
      mount(session, first: first)
    default:
      let msg = exact_origin_message(start).map { String(cString: $0) } ?? "origin refused"
      exact_origin_drop(start)
      self.start = nil
      refuse(msg)
    }
  }
}
