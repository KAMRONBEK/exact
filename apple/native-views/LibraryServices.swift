// Apple host bridge for compiled app-code Step 5a services (LLP 1279 step 5, P12).
// All mutable state hangs off per-session `ExactLibraryServicesHost` (zero global mutable state).

import Foundation
import LocalAuthentication
import UniformTypeIdentifiers

#if os(iOS)
  import UIKit
#elseif os(watchOS)
  import WatchKit
#elseif canImport(AppKit)
  import AppKit
#endif

final class ExpireBox: @unchecked Sendable {
  typealias Callback = @convention(c) (UnsafeMutableRawPointer?, Bool, UInt64) -> Void
  private let lock = NSLock()
  private var ctx: UnsafeMutableRawPointer?
  private let cb: Callback

  init(_ ctx: UnsafeMutableRawPointer?, _ cb: @escaping Callback) {
    self.ctx = ctx
    self.cb = cb
  }

  private func take() -> UnsafeMutableRawPointer? {
    lock.withLock {
      defer { ctx = nil }
      return ctx
    }
  }

  func fire(taskId: UInt64) { if let raw = take() { cb(raw, true, taskId) } }
  deinit { if let raw = take() { cb(raw, false, 0) } }
}

/// Platform hook pair for iOS `UIApplication.beginBackgroundTask(withName:expirationHandler:)`,
/// shared between live UIKit and host unit tests so expiration grace wait and pre-registration
/// races are tested on the exact same state machine.
struct IosBgDriver: @unchecked Sendable {
  let begin: (String, @escaping @Sendable () -> Void) -> (rawId: Int, remainingSeconds: Double)?
  let remainingSeconds: @Sendable () -> Double
  let end: @Sendable (Int) -> Void
}

private final class IosBgTaskState: @unchecked Sendable {
  let cond = NSCondition()
  var rawId: Int? = nil
  var ended = false
  var endedWithSystem = false
  var endSystem: (@Sendable (Int) -> Void)?
}

private struct AuthEntry {
  let opening: UInt64
  let request: UInt64
  weak var context: LAContext?
}

private struct PickKey: Hashable {
  let opening: UInt64
  let request: UInt64
}

final class PickContinuation: @unchecked Sendable {
  typealias Done =
    @convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void
  private let lock = NSLock()
  private var ctx: UnsafeMutableRawPointer?
  private let done: Done
  #if os(iOS)
    var controller: UIDocumentPickerViewController?
    var delegate: AnyObject?
  #elseif canImport(AppKit)
    var panel: NSOpenPanel?
  #endif

  init(_ ctx: UnsafeMutableRawPointer?, _ done: @escaping Done) {
    self.ctx = ctx
    self.done = done
  }

  func resolve(ok: Bool, bytes: [UInt8]) {
    let raw = lock.withLock {
      defer { ctx = nil }
      return ctx
    }
    guard let raw else { return }
    bytes.withUnsafeBufferPointer { done(raw, ok, $0.baseAddress, $0.count) }
  }

  func fail(_ message: String) { resolve(ok: false, bytes: Array(message.utf8)) }
  deinit { fail("E_CANCELLED:picker released") }
}

#if os(iOS)
  @MainActor
  private final class IosPickerDelegate: NSObject, UIDocumentPickerDelegate,
    UIAdaptivePresentationControllerDelegate
  {
    private let onResult: ([URL]?) -> Void
    init(_ onResult: @escaping ([URL]?) -> Void) { self.onResult = onResult }
    func documentPicker(_: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
      onResult(urls)
    }
    func documentPickerWasCancelled(_: UIDocumentPickerViewController) { onResult(nil) }
    func presentationControllerDidDismiss(_: UIPresentationController) { onResult(nil) }
  }
#endif

#if os(watchOS)
  /// Implemented by the watch host's `WKApplicationDelegate` adaptor so lifecycle callbacks
  /// flow into the per-session `ExactLibraryServicesHost` without global mutable state (P12).
  public protocol ExactWatchServicesDelegate: AnyObject {
    func attachServicesHost(_ host: ExactLibraryServicesHost)
  }

  private final class WatchBgTaskState: @unchecked Sendable {
    let cond = NSCondition()
    var started = false
    var ended = false
    var expired = false
  }
#endif

private final class MainResultBox<T>: @unchecked Sendable {
  var done = false
  var value: T?
}

/// Drop-once, reply-once owner for a `exact_app::platform::main_thread` closure queued on the
/// Apple main thread (LLP 1279 step 5c, P12).
final class MainClosureBox: @unchecked Sendable {
  typealias Invoke =
    @convention(c) (
      UnsafeMutableRawPointer?, UInt8, UnsafeRawPointer?, UnsafeRawPointer?, UnsafeRawPointer?,
      UnsafeRawPointer?
    ) -> Void
  typealias DropFn = @convention(c) (UnsafeMutableRawPointer?) -> Void
  typealias Done =
    @convention(c) (UnsafeMutableRawPointer?, Bool, UnsafePointer<UInt8>?, Int) -> Void

  private let lock = NSLock()
  private var closureCtx: UnsafeMutableRawPointer?
  private var replyCtx: UnsafeMutableRawPointer?
  private let invoke: Invoke
  private let dropFn: DropFn
  private let done: Done

  init(
    closureCtx: UnsafeMutableRawPointer?,
    invoke: @escaping Invoke,
    dropFn: @escaping DropFn,
    replyCtx: UnsafeMutableRawPointer?,
    done: @escaping Done
  ) {
    self.closureCtx = closureCtx
    self.invoke = invoke
    self.dropFn = dropFn
    self.replyCtx = replyCtx
    self.done = done
  }

  private func take() -> (UnsafeMutableRawPointer?, UnsafeMutableRawPointer?)? {
    lock.withLock {
      guard closureCtx != nil || replyCtx != nil else { return nil }
      defer {
        closureCtx = nil
        replyCtx = nil
      }
      return (closureCtx, replyCtx)
    }
  }

  func run(
    kind: UInt8,
    _ h0: UnsafeRawPointer?,
    _ h1: UnsafeRawPointer?,
    _ h2: UnsafeRawPointer?,
    _ h3: UnsafeRawPointer?
  ) {
    guard let (c, r) = take() else { return }
    invoke(c, kind, h0, h1, h2, h3)
    done(r, true, nil, 0)
  }

  func cancel(_ reason: String) {
    guard let (c, r) = take() else { return }
    dropFn(c)
    let bytes = Array(reason.utf8)
    bytes.withUnsafeBufferPointer { done(r, false, $0.baseAddress, $0.count) }
  }

  deinit {
    cancel("E_CANCELLED:session closed")
  }
}

#if os(iOS)
  @MainActor
  private func nearestViewController(from view: UIView) -> UIViewController? {
    var responder: UIResponder? = view
    while let current = responder {
      if let vc = current as? UIViewController { return vc }
      responder = current.next
    }
    return view.window?.rootViewController
  }

  @MainActor
  private func resolveIosHandles(presenter: AnyObject?) -> (
    UIWindowScene?, UIWindow?, UIViewController?
  ) {
    var window: UIWindow?
    var vc: UIViewController?
    if let view = presenter as? UIView {
      window = view.window
      vc = nearestViewController(from: view)
    } else if let controller = presenter as? UIViewController {
      vc = controller
      window = controller.viewIfLoaded?.window
    }
    var scene = window?.windowScene
    if scene == nil {
      scene =
        UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .first { $0.activationState == .foregroundActive }
        ?? UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    }
    if window == nil {
      window = scene?.windows.first(where: \.isKeyWindow) ?? scene?.windows.first
    }
    if vc == nil {
      vc = window?.rootViewController
    }
    return (scene, window, vc)
  }
#elseif canImport(AppKit)
  @MainActor
  private func resolveMacWindow(presenter: AnyObject?) -> NSWindow? {
    if let view = presenter as? NSView, let win = view.window { return win }
    if let win = presenter as? NSWindow { return win }
    return NSApp?.keyWindow ?? NSApp?.mainWindow
  }
#endif

/// Persisted schedule state for one watchOS background task (B.7).
struct WatchBgTaskEntry: Codable, Equatable {
  let source: String
  let intervalSec: Double
  var nextRepeatingEpoch: Double?
  var nextOneShotEpoch: Double?

  var earliestEpoch: Double? {
    [nextRepeatingEpoch, nextOneShotEpoch].compactMap { $0 }.min()
  }
}

/// Pure watchOS background refresh scheduler managing watchOS's single pending
/// `WKApplicationRefreshBackgroundTask` slot across repeating, one-shot, and unregistered tasks.
struct WatchBackgroundPlanner {
  var tasks: [String: WatchBgTaskEntry] = [:]

  mutating func register(taskId: String, source: String, intervalSec: Double, now: Double) -> (
    taskId: String, fireEpoch: Double
  )? {
    let sec = max(1.0, intervalSec)
    tasks[taskId] = WatchBgTaskEntry(
      source: source, intervalSec: sec, nextRepeatingEpoch: now + sec,
      nextOneShotEpoch: tasks[taskId]?.nextOneShotEpoch)
    return earliestPending()
  }

  mutating func request(taskId: String, sourceOverride: String, delaySec: Double, now: Double) -> (
    error: String?, next: (taskId: String, fireEpoch: Double)?
  ) {
    let existing = tasks[taskId]
    let resolved = sourceOverride.isEmpty ? (existing?.source ?? "") : sourceOverride
    guard !resolved.isEmpty else {
      return ("background task `\(taskId)` is not registered", nil)
    }
    let sec = max(1.0, delaySec)
    tasks[taskId] = WatchBgTaskEntry(
      source: resolved, intervalSec: existing?.intervalSec ?? sec,
      nextRepeatingEpoch: existing?.nextRepeatingEpoch, nextOneShotEpoch: now + sec)
    return (nil, earliestPending())
  }

  mutating func unregister(taskId: String) -> (taskId: String, fireEpoch: Double)? {
    tasks.removeValue(forKey: taskId)
    return earliestPending()
  }

  func earliestPending() -> (taskId: String, fireEpoch: Double)? {
    var best: (String, Double)?
    for id in tasks.keys.sorted() {
      guard let due = tasks[id]?.earliestEpoch else { continue }
      if best == nil || due < best!.1 { best = (id, due) }
    }
    return best
  }

  /// Resolves a watchOS background refresh wake at `now`, returning `(dueSources, nextToSchedule)`.
  /// Unregistered tasks are ignored and never fall back to taskId or another task's source.
  mutating func handleWake(wokenTaskId: String?, now: Double) -> (
    sources: [String], next: (taskId: String, fireEpoch: Double)?
  ) {
    let skew = 1.0
    var sources: [String] = []
    for id in tasks.keys.sorted() {
      guard var entry = tasks[id] else { continue }
      let oneShotDue = entry.nextOneShotEpoch.map { $0 <= now + skew } ?? false
      let repDue = entry.nextRepeatingEpoch.map { $0 <= now + skew } ?? false
      guard oneShotDue || repDue || wokenTaskId == id else { continue }
      sources.append(entry.source)
      if oneShotDue || repDue {
        if oneShotDue { entry.nextOneShotEpoch = nil }
        if repDue { entry.nextRepeatingEpoch = now + entry.intervalSec }
      } else if let r = entry.nextRepeatingEpoch, let o = entry.nextOneShotEpoch {
        if o <= r {
          entry.nextOneShotEpoch = nil
        } else {
          entry.nextRepeatingEpoch = now + entry.intervalSec
        }
      } else if entry.nextOneShotEpoch != nil {
        entry.nextOneShotEpoch = nil
      } else if entry.nextRepeatingEpoch != nil {
        entry.nextRepeatingEpoch = now + entry.intervalSec
      }
      if entry.earliestEpoch == nil {
        tasks.removeValue(forKey: id)
      } else {
        tasks[id] = entry
      }
    }
    return (sources, earliestPending())
  }
}

/// Deduplicates consecutive foreground (`1`) / background (`2`) callbacks on watchOS
/// (`applicationWillEnterForeground` followed immediately by `applicationDidBecomeActive`, B.8).
struct WatchLifeFilter {
  private var lastVisibility: UInt8?

  mutating func shouldDeliver(_ kind: UInt8) -> Bool {
    guard kind == 1 || kind == 2 else { return true }
    if lastVisibility == kind { return false }
    lastVisibility = kind
    return true
  }
}

/// Per-session Apple services owner for compiled app code (P12).
public final class ExactLibraryServicesHost: @unchecked Sendable {
  private let lock = NSLock()
  private let lifeLock = NSLock()
  private let mainCond = NSCondition()
  private weak var presenter: AnyObject?
  private var closed = false
  private var lifeClosed = false
  private var lifePusher: UnsafeMutableRawPointer?
  private var nextTaskId: UInt64 = 0
  private var nextLeaseId: UInt64 = 0
  private var observers: [NSObjectProtocol] = []
  private var activeAuth: [AuthEntry] = []
  private var activePickers: [PickKey: PickContinuation] = [:]
  private var activeLeases: [UInt64: (url: URL, accessed: Bool)] = [:]
  private var iosTasks: [UInt64: IosBgTaskState] = [:]

  #if canImport(AppKit)
    private var activities: [UInt64: NSObjectProtocol] = [:]
    private var macBgTasks: [String: NSBackgroundActivityScheduler] = [:]
    private var macBgSources: [String: String] = [:]
    private var macBgCancels: [String: [ObjectIdentifier: ExactBgCancel]] = [:]
    private var memorySource: DispatchSourceMemoryPressure?
  #elseif os(watchOS)
    private var watchTasks: [UInt64: WatchBgTaskState] = [:]
    private var watchLifeDeliver: (@Sendable (UInt8, UInt64) -> Void)?
    private var watchLifeFilter = WatchLifeFilter()
    private var watchMemorySource: DispatchSourceMemoryPressure?
    private var watchBgCancels: [String: [ObjectIdentifier: ExactBgCancel]] = [:]
  #endif

  public init(presenter: AnyObject? = nil) { self.presenter = presenter }
  deinit { stop() }

  #if canImport(AppKit)
    var hasActiveMemorySource: Bool { lock.withLock { memorySource != nil } }
  #endif

  func attachLifePusher(_ pusher: UnsafeMutableRawPointer) {
    let attached: Bool = lifeLock.withLock {
      guard !lifeClosed else { return false }
      lifePusher = pusher
      return true
    }
    guard attached else {
      exact_library_life_free(pusher)
      return
    }
    startLifeObserver { [weak self] kind, taskId in
      self?.lifeLock.withLock {
        if let self, !self.lifeClosed, let p = self.lifePusher {
          exact_library_push_life(p, kind, taskId)
        }
      }
    }
  }

  public func startLifeObserver(deliver: @escaping @Sendable (UInt8, UInt64) -> Void) {
    let nc = NotificationCenter.default
    #if os(iOS)
      let pairs: [(Notification.Name, UInt8)] = [
        (UIApplication.willEnterForegroundNotification, 1),
        (UIApplication.didEnterBackgroundNotification, 2),
        (UIApplication.didReceiveMemoryWarningNotification, 3),
      ]
    #elseif canImport(AppKit)
      let pairs: [(Notification.Name, UInt8)] = [
        (NSApplication.didBecomeActiveNotification, 1),
        (NSApplication.didResignActiveNotification, 2),
      ]
    #else
      let pairs: [(Notification.Name, UInt8)] = []
    #endif
    lock.withLock {
      guard !closed else { return }
      for (name, kind) in pairs {
        let obs = nc.addObserver(forName: name, object: nil, queue: nil) { _ in deliver(kind, 0) }
        observers.append(obs)
      }
      #if canImport(AppKit)
        if memorySource == nil {
          let src = DispatchSource.makeMemoryPressureSource(
            eventMask: [.warning, .critical], queue: .global(qos: .utility))
          src.setEventHandler { deliver(3, 0) }
          memorySource = src
          src.resume()
        }
      #elseif os(watchOS)
        watchLifeDeliver = deliver
        if watchMemorySource == nil {
          let src = DispatchSource.makeMemoryPressureSource(
            eventMask: [.warning, .critical], queue: .global(qos: .utility))
          src.setEventHandler { deliver(3, 0) }
          watchMemorySource = src
          src.resume()
        }
      #endif
    }
    #if os(watchOS)
      (presenter as? ExactWatchServicesDelegate)?.attachServicesHost(self)
    #endif
  }

  #if os(watchOS)
    /// Forwards a `WKApplicationDelegate` lifecycle callback (`1` foreground, `2` background,
    /// `3` memory warning) to the attached compiled library session, suppressing duplicate
    /// consecutive foreground/background transitions.
    public func deliverLifeEvent(_ kind: UInt8, taskId: UInt64 = 0) {
      let cb: (@Sendable (UInt8, UInt64) -> Void)? = lock.withLock {
        guard !closed, watchLifeFilter.shouldDeliver(kind) else { return nil }
        return watchLifeDeliver
      }
      cb?(kind, taskId)
    }
  #endif

  func runOnMainAbortable<T>(_ body: @escaping @MainActor () -> T) -> T? {
    if Thread.isMainThread {
      guard lock.withLock({ !closed }) else { return nil }
      return MainActor.assumeIsolated(body)
    }
    let box = MainResultBox<T>()
    mainCond.lock()
    if lock.withLock({ closed }) {
      mainCond.unlock()
      return nil
    }
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      let result: T? =
        self.lock.withLock({ !self.closed }) ? MainActor.assumeIsolated(body) : nil
      self.mainCond.lock()
      box.value = result
      box.done = true
      self.mainCond.broadcast()
      self.mainCond.unlock()
    }
    while !box.done && !lock.withLock({ closed }) {
      mainCond.wait()
    }
    let out = box.done ? box.value : nil
    mainCond.unlock()
    return out
  }

  /// Dispatches a compiled-code closure onto the Apple main thread, lending borrowed platform
  /// handles valid strictly for the duration of the closure (`withExtendedLifetime`). Never
  /// blocks the caller thread; guarantees drop-once and reply-once even if `stop()` races.
  func runPlatformMain(_ box: MainClosureBox) {
    guard lock.withLock({ !closed }) else {
      box.cancel("E_CANCELLED:session closed")
      return
    }
    DispatchQueue.main.async { [weak self] in
      guard let self, self.lock.withLock({ !self.closed }) else {
        box.cancel("E_CANCELLED:session closed")
        return
      }
      MainActor.assumeIsolated {
        #if os(iOS)
          let (scene, window, vc) = resolveIosHandles(presenter: self.presenter)
          withExtendedLifetime((scene, window, vc)) {
            let h0 = scene.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) }
            let h1 = window.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) }
            let h2 = vc.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) }
            box.run(kind: 1, h0, h1, h2, nil)
          }
        #elseif canImport(AppKit)
          let window = resolveMacWindow(presenter: self.presenter)
          withExtendedLifetime(window) {
            let h0 = window.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) }
            box.run(kind: 2, h0, nil, nil, nil)
          }
        #else
          box.run(kind: 0, nil, nil, nil, nil)
        #endif
      }
    }
  }

  /// Longest safe wait inside UIKit's background-task expiration handler.
  ///
  /// Apple UIKit documentation (`UIApplication.beginBackgroundTask(withName:expirationHandler:)`,
  /// `UIApplication.backgroundTimeRemaining`, and "Extending your app's background execution
  /// time"): the system invokes `expirationHandler` on the main thread shortly before remaining
  /// background time reaches 0 (typically ~5 s remaining on iOS) and terminates the app if
  /// `endBackgroundTask(_:)` is not called before time runs out. Leaving a 1 s margin for UIKit
  /// teardown (capped at 4 s) gives app code the longest safe window to finish cleanly.
  static func safeExpirationWaitSeconds(remainingSeconds rem: Double) -> TimeInterval {
    if !rem.isFinite || rem >= 1e9 {
      return 4.0
    }
    if rem <= 0 {
      return 0.0
    }
    if rem <= 1.0 {
      return rem * 0.5
    }
    return min(rem - 1.0, 4.0)
  }

  func beginIosBackgroundTask(
    name: String,
    onExpiring: @escaping @Sendable (UInt64) -> Void,
    driver: IosBgDriver
  ) -> (taskId: UInt64, remainingMs: UInt64?)? {
    let state = IosBgTaskState()
    state.endSystem = driver.end
    // Register `state` in `iosTasks[id]` BEFORE calling `driver.begin` so an expiration handler
    // firing before `begin` returns still finds the task and ensures `rawId` is ended.
    let id: UInt64? = lock.withLock {
      guard !closed else { return nil }
      nextTaskId += 1
      let assigned = nextTaskId
      iosTasks[assigned] = state
      return assigned
    }
    guard let id else { return nil }

    let started = driver.begin(name) { [weak self] in
      onExpiring(id)
      let waitSec = Self.safeExpirationWaitSeconds(remainingSeconds: driver.remainingSeconds())
      let deadline = Date(timeIntervalSinceNow: waitSec)
      state.cond.lock()
      while !state.ended {
        if waitSec <= 0 || !state.cond.wait(until: deadline) {
          break
        }
      }
      state.ended = true
      let idToEnd: Int?
      if let raw = state.rawId, !state.endedWithSystem {
        state.endedWithSystem = true
        idToEnd = raw
      } else {
        idToEnd = nil
      }
      state.cond.unlock()
      _ = self?.lock.withLock { self?.iosTasks.removeValue(forKey: id) }
      if let idToEnd {
        driver.end(idToEnd)
      }
    }

    guard let (rawId, rem) = started else {
      _ = lock.withLock { iosTasks.removeValue(forKey: id) }
      state.cond.lock()
      state.ended = true
      state.cond.broadcast()
      state.cond.unlock()
      return nil
    }

    let hostClosed = lock.withLock { closed }
    var endNow = false
    state.cond.lock()
    state.rawId = rawId
    if (state.ended || hostClosed) && !state.endedWithSystem {
      state.ended = true
      state.endedWithSystem = true
      endNow = true
    }
    state.cond.broadcast()
    state.cond.unlock()

    if endNow {
      _ = lock.withLock { iosTasks.removeValue(forKey: id) }
      driver.end(rawId)
      if hostClosed { return nil }
    }
    let remainingMs = (rem.isFinite && rem >= 0 && rem < 1e9) ? UInt64(rem * 1000.0) : nil
    return (id, remainingMs)
  }

  private func finishIosTaskState(_ state: IosBgTaskState) {
    state.cond.lock()
    state.ended = true
    let idToEnd: Int?
    let endFn = state.endSystem
    if let raw = state.rawId, !state.endedWithSystem {
      state.endedWithSystem = true
      idToEnd = raw
    } else {
      idToEnd = nil
    }
    state.cond.broadcast()
    state.cond.unlock()
    if let idToEnd, let endFn {
      endFn(idToEnd)
    }
  }

  public func beginBackgroundTask(
    name: String, onExpiring: @escaping @Sendable (UInt64) -> Void
  ) -> (taskId: UInt64, remainingMs: UInt64?)? {
    #if os(iOS)
      final class AppBox: @unchecked Sendable {
        var app: UIApplication?
      }
      let appBox = AppBox()
      let driver = IosBgDriver(
        begin: { [weak self] taskName, handler in
          guard let self else { return nil }
          return self.runOnMainAbortable {
            let app = UIApplication.shared
            appBox.app = app
            let uiId = app.beginBackgroundTask(withName: taskName, expirationHandler: handler)
            guard uiId != .invalid else { return nil }
            return (uiId.rawValue, app.backgroundTimeRemaining)
          } ?? nil
        },
        remainingSeconds: {
          if Thread.isMainThread {
            return MainActor.assumeIsolated { UIApplication.shared.backgroundTimeRemaining }
          }
          return -1.0
        },
        end: { raw in
          // `UIApplication.endBackgroundTask(_:)` is `NS_SWIFT_NONISOLATED` (safe from any thread),
          // so calling it on the captured `UIApplication` works even while the main thread waits
          // inside `expirationHandler`.
          appBox.app?.endBackgroundTask(UIBackgroundTaskIdentifier(rawValue: raw))
        }
      )
      return beginIosBackgroundTask(name: name, onExpiring: onExpiring, driver: driver)
    #elseif os(watchOS)
      let state = WatchBgTaskState()
      let id: UInt64? = lock.withLock {
        guard !closed else { return nil }
        nextTaskId += 1
        let assigned = nextTaskId
        watchTasks[assigned] = state
        return assigned
      }
      guard let id else { return nil }
      ProcessInfo.processInfo.performExpiringActivity(withReason: name) { [weak self] expired in
        if expired {
          state.cond.lock()
          let alreadyEnded = state.ended
          state.expired = true
          state.cond.broadcast()
          state.cond.unlock()
          if !alreadyEnded {
            onExpiring(id)
            let deadline = Date(timeIntervalSinceNow: 2.0)
            state.cond.lock()
            while !state.ended {
              if !state.cond.wait(until: deadline) { break }
            }
            state.ended = true
            state.cond.unlock()
          }
          _ = self?.lock.withLock { self?.watchTasks.removeValue(forKey: id) }
          return
        }
        state.cond.lock()
        state.started = true
        state.cond.broadcast()
        while !state.ended && !state.expired {
          state.cond.wait()
        }
        state.cond.unlock()
        _ = self?.lock.withLock { self?.watchTasks.removeValue(forKey: id) }
      }
      let startDeadline = Date(timeIntervalSinceNow: 1.0)
      state.cond.lock()
      while !state.started && !state.ended && !state.expired {
        if !state.cond.wait(until: startDeadline) { break }
      }
      let accepted = state.started && !state.expired
      state.cond.unlock()
      if !accepted {
        endBackgroundTask(id)
        return nil
      }
      return (id, nil)
    #elseif canImport(AppKit)
      let id: UInt64? = lock.withLock {
        guard !closed else { return nil }
        nextTaskId += 1
        return nextTaskId
      }
      guard let id else { return nil }
      let token = ProcessInfo.processInfo.beginActivity(
        options: [.userInitiated, .suddenTerminationDisabled, .automaticTerminationDisabled],
        reason: name)
      let ok = lock.withLock {
        guard !closed else { return false }
        activities[id] = token
        return true
      }
      if !ok {
        ProcessInfo.processInfo.endActivity(token)
        return nil
      }
      return (id, nil)
    #else
      let id: UInt64? = lock.withLock {
        guard !closed else { return nil }
        nextTaskId += 1
        return nextTaskId
      }
      return id.map { ($0, nil) }
    #endif
  }

  public func endBackgroundTask(_ id: UInt64) {
    if let state = lock.withLock({ iosTasks.removeValue(forKey: id) }) {
      finishIosTaskState(state)
      return
    }
    #if canImport(AppKit)
      if let token = lock.withLock({ activities.removeValue(forKey: id) }) {
        ProcessInfo.processInfo.endActivity(token)
      }
    #elseif os(watchOS)
      if let state = lock.withLock({ watchTasks.removeValue(forKey: id) }) {
        state.cond.lock()
        state.ended = true
        state.cond.broadcast()
        state.cond.unlock()
      }
    #endif
  }

  public static func makeAuthContext(prompt: String?) -> LAContext {
    let context = LAContext()
    #if !os(watchOS)
      if let prompt, !prompt.isEmpty { context.localizedReason = prompt }
    #endif
    return context
  }

  func makeTrackedAuthContext(
    opening: UInt64, request: UInt64, prompt: String?
  ) -> LAContext? {
    lock.withLock {
      guard !closed else { return nil }
      activeAuth.removeAll { $0.context == nil }
      let ctx = Self.makeAuthContext(prompt: prompt)
      activeAuth.append(AuthEntry(opening: opening, request: request, context: ctx))
      return ctx
    }
  }

  func cancelAuth(opening: UInt64, request: UInt64) {
    let hits: [LAContext] = lock.withLock {
      var list: [LAContext] = []
      activeAuth.removeAll { entry in
        guard let ctx = entry.context else { return true }
        let hit = entry.opening == opening && (request == 0 || entry.request == request)
        if hit { list.append(ctx) }
        return hit
      }
      return list
    }
    for ctx in hits { ctx.invalidate() }
  }

  public static func appFolders(appGroupId: String?) -> (
    data: String, caches: String, temp: String, shared: String?, assets: String?
  ) {
    let fm = FileManager.default
    let dataUrl =
      fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
      ?? URL(fileURLWithPath: NSTemporaryDirectory())
    let cachesUrl =
      fm.urls(for: .cachesDirectory, in: .userDomainMask).first
      ?? URL(fileURLWithPath: NSTemporaryDirectory())
    try? fm.createDirectory(at: dataUrl, withIntermediateDirectories: true)
    try? fm.createDirectory(at: cachesUrl, withIntermediateDirectories: true)
    let shared = appGroupId.flatMap {
      fm.containerURL(forSecurityApplicationGroupIdentifier: $0)?.path
    }
    let assets = Bundle.main.resourceURL?.appendingPathComponent("assets").path
    return (dataUrl.path, cachesUrl.path, NSTemporaryDirectory(), shared, assets)
  }

  public static func bookmark(for url: URL) throws -> String {
    let accessed = url.startAccessingSecurityScopedResource()
    defer { if accessed { url.stopAccessingSecurityScopedResource() } }
    #if os(macOS)
      let opts: URL.BookmarkCreationOptions = [.withSecurityScope]
    #else
      let opts: URL.BookmarkCreationOptions = [.minimalBookmark]
    #endif
    return try url.bookmarkData(
      options: opts, includingResourceValuesForKeys: nil, relativeTo: nil
    ).base64EncodedString()
  }

  public func openPicked(bookmark base64: String) throws -> (leaseId: UInt64, path: String) {
    guard let data = Data(base64Encoded: base64) else {
      throw NSError(
        domain: "ExactFiles", code: 1, userInfo: [NSLocalizedDescriptionKey: "invalid bookmark"])
    }
    var stale = false
    #if os(macOS)
      let opts: URL.BookmarkResolutionOptions = [.withSecurityScope]
    #else
      let opts: URL.BookmarkResolutionOptions = []
    #endif
    let url = try URL(
      resolvingBookmarkData: data, options: opts, relativeTo: nil, bookmarkDataIsStale: &stale)
    let accessed = url.startAccessingSecurityScopedResource()
    let leaseId: UInt64? = lock.withLock {
      guard !closed else { return nil }
      nextLeaseId += 1
      activeLeases[nextLeaseId] = (url, accessed)
      return nextLeaseId
    }
    guard let leaseId else {
      if accessed { url.stopAccessingSecurityScopedResource() }
      throw NSError(
        domain: "ExactFiles", code: 2, userInfo: [NSLocalizedDescriptionKey: "session closed"])
    }
    return (leaseId, url.path)
  }

  public func releasePicked(leaseId: UInt64) {
    if let entry = lock.withLock({ activeLeases.removeValue(forKey: leaseId) }), entry.accessed {
      entry.url.stopAccessingSecurityScopedResource()
    }
  }

  func startPick(
    opening: UInt64, request: UInt64, isDir: Bool, multiple: Bool, types: [String],
    continuation: PickContinuation
  ) {
    let key = PickKey(opening: opening, request: request)
    guard
      lock.withLock({
        guard !closed else { return false }
        activePickers[key] = continuation
        return true
      })
    else {
      continuation.fail("E_CANCELLED:session closed")
      return
    }
    let utTypes = resolveContentTypes(types, isDir: isDir)
    DispatchQueue.main.async { [weak self] in
      guard let self else { return continuation.fail("E_CANCELLED:session closed") }
      self.presentPickerOnMain(
        key: key, isDir: isDir, multiple: multiple, utTypes: utTypes, continuation: continuation)
    }
  }

  @MainActor
  private func presentPickerOnMain(
    key: PickKey, isDir: Bool, multiple: Bool, utTypes: [UTType], continuation: PickContinuation
  ) {
    guard lock.withLock({ !closed && activePickers[key] === continuation }) else {
      return continuation.fail("E_CANCELLED:picker cancelled")
    }
    #if os(iOS)
      guard let vc = resolvePresentingViewController() else {
        _ = lock.withLock { activePickers.removeValue(forKey: key) }
        return continuation.fail("E_UNAVAILABLE:no active view controller")
      }
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: utTypes, asCopy: false)
      picker.allowsMultipleSelection = !isDir && multiple
      let delegate = IosPickerDelegate { [weak self] urls in
        self?.finishPick(key: key, continuation: continuation, urls: urls)
      }
      picker.delegate = delegate
      picker.presentationController?.delegate = delegate
      continuation.controller = picker
      continuation.delegate = delegate
      vc.present(picker, animated: true)
    #elseif canImport(AppKit)
      let panel = NSOpenPanel()
      panel.canChooseDirectories = isDir
      panel.canChooseFiles = !isDir
      panel.allowsMultipleSelection = !isDir && multiple
      if !isDir && !utTypes.isEmpty { panel.allowedContentTypes = utTypes }
      continuation.panel = panel
      let done: (NSApplication.ModalResponse) -> Void = { [weak self] resp in
        self?.finishPick(key: key, continuation: continuation, urls: resp == .OK ? panel.urls : nil)
      }
      if let view = presenter as? NSView, let window = view.window ?? NSApp.keyWindow {
        panel.beginSheetModal(for: window, completionHandler: done)
      } else {
        panel.begin(completionHandler: done)
      }
    #else
      _ = lock.withLock { activePickers.removeValue(forKey: key) }
      continuation.fail("E_UNSUPPORTED:document picker unavailable on watchOS")
    #endif
  }

  private func finishPick(key: PickKey, continuation: PickContinuation, urls: [URL]?) {
    #if os(iOS)
      continuation.controller = nil
      continuation.delegate = nil
    #elseif canImport(AppKit)
      continuation.panel = nil
    #endif
    let removed = lock.withLock {
      guard activePickers[key] === continuation else { return false }
      activePickers.removeValue(forKey: key)
      return true
    }
    guard removed else { return }
    guard let urls, !urls.isEmpty else {
      return continuation.fail("E_CANCELLED:user cancelled file picker")
    }
    do {
      var encoded: [UInt8] = []
      appendU32(UInt32(urls.count), to: &encoded)
      for url in urls {
        appendString(try Self.bookmark(for: url), to: &encoded)
        appendString(url.lastPathComponent, to: &encoded)
        let isDir = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
        encoded.append(isDir ? 1 : 0)
        appendString(url.path, to: &encoded)
      }
      continuation.resolve(ok: true, bytes: encoded)
    } catch {
      continuation.fail("E_IO:\(error.localizedDescription)")
    }
  }

  func cancelPick(opening: UInt64, request: UInt64) {
    let cancelled: [PickContinuation] = lock.withLock {
      let keys = activePickers.keys.filter {
        $0.opening == opening && (request == 0 || $0.request == request)
      }
      return keys.compactMap { activePickers.removeValue(forKey: $0) }
    }
    dismissPickers(cancelled, reason: "E_CANCELLED:picker cancelled")
  }

  private func dismissPickers(_ pickers: [PickContinuation], reason: String) {
    guard !pickers.isEmpty else { return }
    for cont in pickers { cont.fail(reason) }
    DispatchQueue.main.async {
      for cont in pickers {
        #if os(iOS)
          cont.controller?.dismiss(animated: false)
          cont.controller = nil
          cont.delegate = nil
        #elseif canImport(AppKit)
          if let panel = cont.panel {
            if let parent = panel.sheetParent {
              parent.endSheet(panel, returnCode: .cancel)
            } else {
              panel.cancel(nil)
            }
          }
          cont.panel = nil
        #endif
      }
    }
  }

  #if os(iOS)
    @MainActor
    private func resolvePresentingViewController() -> UIViewController? {
      var base = resolveIosHandles(presenter: presenter).2
      while let next = base?.presentedViewController { base = next }
      return base
    }
  #elseif canImport(AppKit)
    func runTrackedMacBackground(
      taskId: String, source: String, invoke: @Sendable (String, ExactBgCancel) -> Void
    ) -> Bool {
      let cancel = ExactBgCancel()
      let key = ObjectIdentifier(cancel)
      let admitted: Bool = lock.withLock {
        guard !closed else { return false }
        macBgCancels[taskId, default: [:]][key] = cancel
        return true
      }
      guard admitted else {
        cancel.close()
        return false
      }
      defer {
        lock.withLock {
          macBgCancels[taskId]?.removeValue(forKey: key)
          if macBgCancels[taskId]?.isEmpty == true {
            macBgCancels.removeValue(forKey: taskId)
          }
        }
        cancel.close()
      }
      invoke(source, cancel)
      return true
    }

    func macBackgroundOp(
      action: UInt8, taskId: String, source: String, earliestMs: Int64,
      invoke: @escaping @Sendable (String, ExactBgCancel) -> Void
    ) -> String? {
      let recurringKey = "r:\(taskId)"
      let oneShotKey = "o:\(taskId)"
      if action == 3 {
        let (removed, cancels): ([NSBackgroundActivityScheduler], [ExactBgCancel]) = lock.withLock {
          macBgSources.removeValue(forKey: taskId)
          let active = macBgCancels.removeValue(forKey: taskId).map { Array($0.values) } ?? []
          let scheds = [
            macBgTasks.removeValue(forKey: recurringKey),
            macBgTasks.removeValue(forKey: oneShotKey),
          ].compactMap { $0 }
          return (scheds, active)
        }
        for s in removed { s.invalidate() }
        for c in cancels { c.trigger() }
        return nil
      }

      let resolvedSource: String? = lock.withLock {
        guard !closed else { return nil }
        if action == 1 {
          guard !source.isEmpty else { return "" }
          macBgSources[taskId] = source
          return source
        }
        return source.isEmpty ? (macBgSources[taskId] ?? "") : source
      }
      guard let resolvedSource else { return "session closed" }
      guard !resolvedSource.isEmpty else {
        return "background task `\(taskId)` is not registered"
      }

      let key = action == 1 ? recurringKey : oneShotKey
      let suffix = action == 1 ? "bg.\(taskId)" : "bg.once.\(taskId)"
      let sched = NSBackgroundActivityScheduler(
        identifier: "\(Bundle.main.bundleIdentifier ?? "dev.exact.app").\(suffix)")
      sched.qualityOfService = .utility
      sched.repeats = action == 1
      let sec = max(1.0, Double(earliestMs > 0 ? earliestMs : 60_000) / 1000.0)
      sched.interval = sec
      sched.tolerance = min(sec * 0.2, 60.0)
      let (inserted, prev): (Bool, NSBackgroundActivityScheduler?) = lock.withLock {
        guard !closed else { return (false, nil) }
        let old = macBgTasks[key]
        macBgTasks[key] = sched
        return (true, old)
      }
      guard inserted else { return "session closed" }
      prev?.invalidate()
      sched.schedule { [weak self] completion in
        guard let self, self.lock.withLock({ !self.closed }) else {
          return completion(.finished)
        }
        if sched.shouldDefer { return completion(.deferred) }
        _ = self.runTrackedMacBackground(taskId: taskId, source: resolvedSource, invoke: invoke)
        completion(.finished)
      }
      return nil
    }
  #elseif os(watchOS)
    private static func watchBgDefaultsKey() -> String {
      "exact.watch.bg.tasks.\(Bundle.main.bundleIdentifier ?? "dev.exact.watch")"
    }

    static func loadWatchPlanner() -> WatchBackgroundPlanner {
      guard let data = UserDefaults.standard.data(forKey: watchBgDefaultsKey()),
        let tasks = try? JSONDecoder().decode([String: WatchBgTaskEntry].self, from: data)
      else {
        return WatchBackgroundPlanner()
      }
      return WatchBackgroundPlanner(tasks: tasks)
    }

    private static func saveWatchPlanner(_ planner: WatchBackgroundPlanner) {
      if let data = try? JSONEncoder().encode(planner.tasks) {
        UserDefaults.standard.set(data, forKey: watchBgDefaultsKey())
      }
    }

    private static func scheduleWatchRefreshSync(_ target: (taskId: String, fireEpoch: Double))
      -> String?
    {
      let fireDate = Date(timeIntervalSince1970: target.fireEpoch)
      let sem = DispatchSemaphore(value: 0)
      final class ErrBox: @unchecked Sendable { var error: Error? }
      let box = ErrBox()
      DispatchQueue.main.async {
        let app = WKApplication.shared()
        if let del = app.delegate, del.responds(to: Selector(("handleBackgroundTasks:"))) {
          app.scheduleBackgroundRefresh(
            withPreferredDate: fireDate, userInfo: target.taskId as NSString
          ) { err in
            box.error = err
            sem.signal()
          }
        } else {
          sem.signal()
        }
      }
      _ = sem.wait(timeout: .now() + .seconds(5))
      return box.error?.localizedDescription
    }

    func watchBackgroundOp(
      action: UInt8, taskId: String, source: String, earliestMs: Int64
    ) -> String? {
      let now = Date().timeIntervalSince1970
      let delaySec = max(1.0, Double(earliestMs > 0 ? earliestMs : 900_000) / 1000.0)
      if action == 3 {
        let (cancels, next) = lock.withLock {
          var planner = Self.loadWatchPlanner()
          let next = planner.unregister(taskId: taskId)
          Self.saveWatchPlanner(planner)
          let active = watchBgCancels.removeValue(forKey: taskId).map { Array($0.values) } ?? []
          return (active, next)
        }
        for c in cancels { c.trigger() }
        if let next { _ = Self.scheduleWatchRefreshSync(next) }
        return nil
      }
      let (err, next): (String?, (taskId: String, fireEpoch: Double)?) = lock.withLock {
        guard !closed else { return ("session closed", nil) }
        var planner = Self.loadWatchPlanner()
        let res: (String?, (taskId: String, fireEpoch: Double)?)
        if action == 1 {
          guard !source.isEmpty else { return ("background task requires a source name", nil) }
          res = (
            nil, planner.register(taskId: taskId, source: source, intervalSec: delaySec, now: now)
          )
        } else {
          res = planner.request(
            taskId: taskId, sourceOverride: source, delaySec: delaySec, now: now)
        }
        if res.0 == nil { Self.saveWatchPlanner(planner) }
        return res
      }
      if let err { return err }
      return next.flatMap { Self.scheduleWatchRefreshSync($0) }
    }

    static func handleWatchBackgroundTasks(
      _ tasks: Set<WKRefreshBackgroundTask>,
      invoke: @escaping @Sendable (String, ExactBgCancel) -> Bool
    ) {
      let now = Date().timeIntervalSince1970
      for task in tasks {
        guard let refreshTask = task as? WKApplicationRefreshBackgroundTask else {
          task.setTaskCompletedWithSnapshot(false)
          continue
        }
        var planner = loadWatchPlanner()
        let (sources, next) = planner.handleWake(
          wokenTaskId: refreshTask.userInfo as? String, now: now)
        saveWatchPlanner(planner)
        // Schedule the next earliest refresh BEFORE running any due task so repeating/queued
        // tasks survive expiration or crash during execution.
        if let next {
          let fireDate = Date(timeIntervalSince1970: next.fireEpoch)
          WKApplication.shared().scheduleBackgroundRefresh(
            withPreferredDate: fireDate, userInfo: next.taskId as NSString
          ) { _ in }
        }
        guard !sources.isEmpty else {
          refreshTask.setTaskCompletedWithSnapshot(false)
          continue
        }
        let cancel = ExactBgCancel()
        let expired = NSLock()
        var isExpired = false
        refreshTask.expirationHandler = {
          expired.withLock { isExpired = true }
          cancel.trigger()
        }
        DispatchQueue.global(qos: .utility).async {
          for source in sources {
            if expired.withLock({ isExpired }) { break }
            _ = invoke(source, cancel)
          }
          cancel.close()
          refreshTask.setTaskCompletedWithSnapshot(false)
        }
      }
    }
  #endif

  public func stop() {
    let pusher = lifeLock.withLock {
      lifeClosed = true
      defer { lifePusher = nil }
      return lifePusher
    }
    let (obs, auth, pickers, leases, pendingIos, tasks, bgCancels):
      (
        [NSObjectProtocol], [LAContext], [PickContinuation], [(url: URL, accessed: Bool)],
        [IosBgTaskState], [Any], [ExactBgCancel]
      ) = lock.withLock {
        closed = true
        defer {
          observers.removeAll()
          activeAuth.removeAll()
          activePickers.removeAll()
          activeLeases.removeAll()
          iosTasks.removeAll()
        }
        #if canImport(AppKit)
          memorySource?.cancel()
          memorySource = nil
          for sched in macBgTasks.values { sched.invalidate() }
          macBgTasks.removeAll()
          macBgSources.removeAll()
          let cancels = macBgCancels.values.flatMap { $0.values }
          macBgCancels.removeAll()
          defer { activities.removeAll() }
          let t: [Any] = Array(activities.values)
        #elseif os(watchOS)
          watchLifeDeliver = nil
          watchMemorySource?.cancel()
          watchMemorySource = nil
          let cancels = watchBgCancels.values.flatMap { $0.values }
          watchBgCancels.removeAll()
          let t: [Any] = Array(watchTasks.values)
          watchTasks.removeAll()
        #else
          let t: [Any] = []
          let cancels: [ExactBgCancel] = []
        #endif
        return (
          observers, activeAuth.compactMap(\.context), Array(activePickers.values),
          Array(activeLeases.values), Array(iosTasks.values), t, cancels
        )
      }
    mainCond.lock()
    mainCond.broadcast()
    mainCond.unlock()
    for c in bgCancels { c.trigger() }
    for o in obs { NotificationCenter.default.removeObserver(o) }
    if let pusher { exact_library_life_free(pusher) }
    for ctx in auth { ctx.invalidate() }
    dismissPickers(pickers, reason: "E_CANCELLED:session closed")
    for entry in leases where entry.accessed { entry.url.stopAccessingSecurityScopedResource() }
    for state in pendingIos { finishIosTaskState(state) }
    #if canImport(AppKit)
      for case let token as NSObjectProtocol in tasks {
        ProcessInfo.processInfo.endActivity(token)
      }
    #elseif os(watchOS)
      for case let state as WatchBgTaskState in tasks {
        state.cond.lock()
        state.ended = true
        state.cond.broadcast()
        state.cond.unlock()
      }
    #endif
  }
}

private func resolveContentTypes(_ types: [String], isDir: Bool) -> [UTType] {
  if isDir { return [.folder] }
  let resolved: [UTType] = types.compactMap { raw in
    guard !raw.isEmpty else { return nil }
    if let ut = UTType(raw) { return ut }
    if raw.contains("/") { return UTType(mimeType: raw) }
    return UTType(filenameExtension: raw.hasPrefix(".") ? String(raw.dropFirst()) : raw)
  }
  return resolved.isEmpty ? [.item] : resolved
}

private func appendU32(_ v: UInt32, to out: inout [UInt8]) {
  out.append(contentsOf: [
    UInt8(truncatingIfNeeded: v), UInt8(truncatingIfNeeded: v >> 8),
    UInt8(truncatingIfNeeded: v >> 16), UInt8(truncatingIfNeeded: v >> 24),
  ])
}

private func appendString(_ s: String, to out: inout [UInt8]) {
  let bytes = Array(s.utf8)
  appendU32(UInt32(bytes.count), to: &out)
  out.append(contentsOf: bytes)
}

private func decodeUtf8(_ ptr: UnsafePointer<UInt8>?, _ len: Int) -> String {
  guard let ptr, len > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
}

func exactWithAppleFolders<R>(
  appGroupId: String?, _ body: (UnsafePointer<ExactAppleFolders>) -> R
) -> R {
  let f = ExactLibraryServicesHost.appFolders(appGroupId: appGroupId)
  let (d, c, t, s, a) = (
    Array(f.data.utf8), Array(f.caches.utf8), Array(f.temp.utf8),
    Array((f.shared ?? "").utf8), Array((f.assets ?? "").utf8)
  )
  return d.withUnsafeBufferPointer { db in
    c.withUnsafeBufferPointer { cb in
      t.withUnsafeBufferPointer { tb in
        s.withUnsafeBufferPointer { sb in
          a.withUnsafeBufferPointer { ab in
            var folders = ExactAppleFolders(
              data: db.baseAddress, data_len: db.count, caches: cb.baseAddress,
              caches_len: cb.count,
              temp: tb.baseAddress, temp_len: tb.count, shared: sb.baseAddress,
              shared_len: sb.count,
              assets: ab.baseAddress, assets_len: ab.count)
            return withUnsafePointer(to: &folders, body)
          }
        }
      }
    }
  }
}

private func hostFrom(_ ptr: UnsafeMutableRawPointer?) -> ExactLibraryServicesHost? {
  ptr.map { Unmanaged<ExactLibraryServicesHost>.fromOpaque($0).takeUnretainedValue() }
}

func installLibraryServices(_ worker: UnsafeMutableRawPointer, _ presenter: AnyObject?)
  -> AnyObject?
{
  let host = ExactLibraryServicesHost(presenter: presenter)
  let retained = Unmanaged.passRetained(host).toOpaque()
  var hooks = ExactAppleServicesHooks(
    release_host: { ptr in
      if let ptr { Unmanaged<ExactLibraryServicesHost>.fromOpaque(ptr).takeRetainedValue().stop() }
    },
    begin_task: { ptr, namePtr, nameLen, expireCtx, onExpire, outId, outRem in
      guard let onExpire else { return false }
      let box = ExpireBox(expireCtx, onExpire)
      guard let host = hostFrom(ptr) else { return false }
      guard
        let res = host.beginBackgroundTask(
          name: decodeUtf8(namePtr, nameLen), onExpiring: { taskId in box.fire(taskId: taskId) })
      else {
        return false
      }
      outId?.pointee = res.taskId
      outRem?.pointee = res.remainingMs.map { Int64(min($0, UInt64(Int64.max))) } ?? -1
      return true
    },
    end_task: { ptr, id in hostFrom(ptr)?.endBackgroundTask(id) },
    make_la_context: { ptr, opening, req, _, promptPtr, promptLen in
      guard let host = hostFrom(ptr) else { return nil }
      let prompt = decodeUtf8(promptPtr, promptLen)
      guard
        let ctx = host.makeTrackedAuthContext(
          opening: opening, request: req, prompt: prompt.isEmpty ? nil : prompt)
      else { return nil }
      return UnsafeRawPointer(Unmanaged.passRetained(ctx).toOpaque())
    },
    cancel_la: { ptr, opening, req in hostFrom(ptr)?.cancelAuth(opening: opening, request: req) },
    pick_files: { ptr, opening, req, isDir, multiple, _, typesPtr, typesLen, ctx, done in
      guard let done else { return }
      let cont = PickContinuation(ctx, done)
      guard let host = hostFrom(ptr) else { return cont.fail("E_CANCELLED:missing host") }
      let raw = decodeUtf8(typesPtr, typesLen)
      let types = raw.isEmpty ? [] : raw.split(separator: "\0").map(String.init)
      host.startPick(
        opening: opening, request: req, isDir: isDir, multiple: multiple, types: types,
        continuation: cont)
    },
    cancel_pick: { ptr, opening, req in hostFrom(ptr)?.cancelPick(opening: opening, request: req) },
    open_picked: { ptr, bmPtr, bmLen, _, outLease, ctx, done in
      guard let host = hostFrom(ptr), let done else { return false }
      do {
        let opened = try host.openPicked(bookmark: decodeUtf8(bmPtr, bmLen))
        outLease?.pointee = opened.leaseId
        Array(opened.path.utf8).withUnsafeBufferPointer {
          done(ctx, true, $0.baseAddress, $0.count)
        }
        return true
      } catch {
        Array("E_IO:\(error.localizedDescription)".utf8).withUnsafeBufferPointer {
          done(ctx, false, $0.baseAddress, $0.count)
        }
        return false
      }
    },
    release_picked: { ptr, id in hostFrom(ptr)?.releasePicked(leaseId: id) },
    bg_op: { ptr, act, tidP, tidL, kP, kL, sP, sL, ms, net, pwr, ctx, done in
      let err = exactLibraryBackgroundOp(
        hostFrom(ptr), act, decodeUtf8(tidP, tidL), decodeUtf8(kP, kL), decodeUtf8(sP, sL), ms,
        net, pwr)
      if let err {
        Array(err.utf8).withUnsafeBufferPointer { done?(ctx, false, $0.baseAddress, $0.count) }
        return false
      }
      done?(ctx, true, nil, 0)
      return true
    },
    platform_main: { ptr, closureCtx, invoke, dropFn, replyCtx, done in
      guard let invoke, let dropFn, let done else { return }
      let box = MainClosureBox(
        closureCtx: closureCtx, invoke: invoke, dropFn: dropFn, replyCtx: replyCtx, done: done)
      guard let host = hostFrom(ptr) else {
        box.cancel("E_CANCELLED:missing host")
        return
      }
      host.runPlatformMain(box)
    }
  )
  let pusher: UnsafeMutableRawPointer? = exactWithAppleFolders(appGroupId: exactLibraryAppGroupId())
  {
    folders in
    withUnsafePointer(to: &hooks) {
      exact_library_services_install(worker, retained, $0, folders, nil, 0)
    }
  }
  guard let pusher else {
    host.stop()
    return nil
  }
  host.attachLifePusher(pusher)
  return host
}

func closeLibraryServices(_ services: AnyObject?) {
  (services as? ExactLibraryServicesHost)?.stop()
}

final class ExactBgCancel: @unchecked Sendable {
  private let lock = NSLock()
  private var raw: UnsafeMutableRawPointer?

  init() {
    self.raw = exact_library_background_cancel_new()
  }

  var pointer: UnsafeMutableRawPointer? {
    lock.lock()
    defer { lock.unlock() }
    return raw
  }

  func trigger() {
    lock.lock()
    if let raw { exact_library_background_cancel_trigger(raw) }
    lock.unlock()
  }

  func close() {
    lock.lock()
    let ptr = raw
    raw = nil
    lock.unlock()
    if let ptr { exact_library_background_cancel_free(ptr) }
  }
}
