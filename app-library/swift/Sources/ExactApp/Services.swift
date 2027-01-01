// Exact-held services for app.swift: exact OS / test-clock timers, clock, random, app life
// streams and background finish tasks, grants-checked secrets and hardware keys, app folders,
// assets, user-picked file leases, OS file watchers, and scheduled headless background work
// (LLP 1279 step 5).

import CExactLibrary

// MARK: - Time, Timers, Clock, Random

/// Monotonic point in time following Exact's session or `exact test` clock (`EXACT_CLOCK`).
public struct ExactInstant: Sendable, Equatable, Comparable, Hashable {
  public let nanoseconds: UInt64

  public init(nanoseconds: UInt64) {
    self.nanoseconds = nanoseconds
  }

  public static func now() -> ExactInstant {
    ExactInstant(nanoseconds: monoNs())
  }

  public var elapsedNanoseconds: UInt64 {
    let cur = monoNs()
    return cur >= nanoseconds ? cur - nanoseconds : 0
  }

  public var elapsedMilliseconds: UInt64 {
    elapsedNanoseconds / 1_000_000
  }

  public func elapsed() -> Duration {
    durationFromNanoseconds(elapsedNanoseconds)
  }

  public func duration(since earlier: ExactInstant) -> Duration {
    let diff = nanoseconds >= earlier.nanoseconds ? nanoseconds - earlier.nanoseconds : 0
    return durationFromNanoseconds(diff)
  }

  public func advanced(by duration: Duration) -> ExactInstant {
    let addNs = nanosecondsFromDuration(duration)
    return ExactInstant(nanoseconds: nanoseconds &+ addNs)
  }

  public static func < (lhs: ExactInstant, rhs: ExactInstant) -> Bool {
    lhs.nanoseconds < rhs.nanoseconds
  }
}

/// Error thrown by `withTimeout` when the deadline elapses before the operation finishes.
public struct ExactTimeoutError: Error, Equatable, Sendable {
  public init() {}
}

private func durationParts(_ duration: Duration) -> (seconds: UInt64, nanos: UInt32) {
  let (secs, atto) = duration.components
  if secs < 0 || (secs == 0 && atto <= 0) {
    return (0, 0)
  }
  var s = secs
  var ns = atto / 1_000_000_000
  if ns < 0 {
    s -= 1
    ns += 1_000_000_000
  }
  if s < 0 {
    return (0, 0)
  }
  return (UInt64(s), UInt32(ns))
}

private func nanosecondsFromDuration(_ duration: Duration) -> UInt64 {
  let (s, ns) = durationParts(duration)
  let (mul, overflow) = s.multipliedReportingOverflow(by: 1_000_000_000)
  if overflow { return UInt64.max }
  let (sum, o2) = mul.addingReportingOverflow(UInt64(ns))
  return o2 ? UInt64.max : sum
}

private func durationFromNanoseconds(_ ns: UInt64) -> Duration {
  let secs = Int64(clamping: ns / 1_000_000_000)
  let atto = Int64(ns % 1_000_000_000) * 1_000_000_000
  return Duration(secondsComponent: secs, attosecondsComponent: atto)
}

private func durationMilliseconds(_ duration: Duration) -> UInt64 {
  let (s, ns) = durationParts(duration)
  return s &* 1000 &+ UInt64(ns / 1_000_000)
}

/// Sleeps for `duration` using the host's native timer (`kqueue` on Apple) or the `exact test`
/// clock. Cancels its OS timer immediately if the surrounding Swift task is cancelled.
public func sleep(for duration: Duration) async throws {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "sleep must run on the library's turn thread")
  }
  let (secs, nanos) = durationParts(duration)
  try await runtime.sleep(seconds: secs, nanos: nanos)
}

/// Sleeps for `milliseconds` following the host timer or `exact test` clock.
public func sleep(milliseconds: UInt64) async throws {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "sleep must run on the library's turn thread")
  }
  try await runtime.sleep(
    seconds: milliseconds / 1000, nanos: UInt32((milliseconds % 1000) * 1_000_000))
}

/// Repeating timer `AsyncSequence` yielding the monotonic `ExactInstant` of each tick.
/// If the process slept past multiple periods, jumps forward instead of bursting.
public struct TimerInterval: AsyncSequence, Sendable {
  public typealias Element = ExactInstant

  public let period: Duration

  public init(period: Duration) {
    self.period = period
  }

  public struct AsyncIterator: AsyncIteratorProtocol {
    private let periodNs: UInt64
    private var nextDueNs: UInt64?

    internal init(period: Duration) {
      self.periodNs = nanosecondsFromDuration(period)
    }

    public mutating func next() async throws -> ExactInstant? {
      if Task.isCancelled { return nil }
      let now = monoNs()
      let target: UInt64
      if let prev = nextDueNs {
        target = prev &+ periodNs
      } else {
        target = now &+ periodNs
      }
      let waitNs = target > now ? target - now : 0
      do {
        try await sleep(for: durationFromNanoseconds(waitNs))
      } catch is CancellationError {
        return nil
      }
      let fired = monoNs()
      if fired >= target &+ periodNs {
        nextDueNs = fired
      } else {
        nextDueNs = target
      }
      return ExactInstant(nanoseconds: fired)
    }
  }

  public func makeAsyncIterator() -> AsyncIterator {
    AsyncIterator(period: period)
  }
}

/// Creates a repeating timer `AsyncSequence` that ticks every `period`.
public func interval(_ period: Duration) -> TimerInterval {
  TimerInterval(period: period)
}

/// Creates a repeating timer `AsyncSequence` that ticks every `milliseconds`.
public func interval(milliseconds: UInt64) -> TimerInterval {
  TimerInterval(period: .milliseconds(Int64(clamping: milliseconds)))
}

/// Races `operation` against `duration` on Exact's turn thread, cancelling the loser and clearing
/// the timer immediately if `operation` wins. Works on both macOS 15+ / iOS 18+ (`TaskExecutor`)
/// and macOS 14 / iOS 16–17 (`SerialExecutor`).
public func withTimeout<T: Sendable>(
  _ duration: Duration,
  operation: @escaping @Sendable () async throws -> T
) async throws -> T {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "withTimeout must run on the library's turn thread")
  }
  let (secs, nanos) = durationParts(duration)
  let shared = runtime.shared
  let race = Waiter<T>()
  let (timerId, timerWaiter) = runtime.armTimer(seconds: secs, nanos: nanos)

  let opTask = runtime.startChildTask {
    do {
      let value = try await operation()
      if race.resolve(.success(value)) {
        shared.scheduleTimerClear(timerId)
      }
    } catch {
      if race.resolve(.failure(error)) {
        shared.scheduleTimerClear(timerId)
      }
    }
  }

  let timerTask = runtime.startChildTask {
    do {
      try await timerWaiter.wait()
      // What arrived in this turn wins over the time limit: `operation` may already hold bytes
      // that nothing can read again.
      await Task.yield()
      if race.resolve(.failure(ExactTimeoutError())) {
        opTask.cancel()
      }
    } catch {
      // Timer cleared or cancelled.
    }
  }

  do {
    let result = try await race.wait {
      opTask.cancel()
      timerTask.cancel()
      shared.scheduleTimerClear(timerId)
    }
    timerTask.cancel()
    return result
  } catch {
    opTask.cancel()
    timerTask.cancel()
    shared.scheduleTimerClear(timerId)
    throw error
  }
}

/// Races `operation` against `milliseconds` on Exact's turn thread.
public func withTimeout<T: Sendable>(
  milliseconds: UInt64,
  operation: @escaping @Sendable () async throws -> T
) async throws -> T {
  try await withTimeout(.milliseconds(Int64(clamping: milliseconds)), operation: operation)
}

/// Current wall-clock time since Unix epoch as a `Duration`.
public func nowDuration() -> Duration {
  guard let runtime = currentRuntimeOnTurnThread() else { return .zero }
  if runtime.hasClock {
    return Duration(
      secondsComponent: Int64(clamping: runtime.wallSecs),
      attosecondsComponent: Int64(runtime.wallNanos) * 1_000_000_000
    )
  }
  let (secs, nanos) = exactWallTime()
  return Duration(
    secondsComponent: secs,
    attosecondsComponent: Int64(nanos) * 1_000_000_000
  )
}

/// Current wall-clock milliseconds since Unix epoch following the host or `exact test` clock.
public func nowMs() -> UInt64 {
  guard let runtime = currentRuntimeOnTurnThread() else { return 0 }
  if runtime.hasClock {
    return runtime.wallSecs &* 1000 &+ UInt64(runtime.wallNanos / 1_000_000)
  }
  let (secs, nanos) = exactWallTime()
  return UInt64(max(0, secs)) &* 1000 &+ UInt64(max(0, nanos) / 1_000_000)
}

/// Current monotonic nanoseconds since library open following the host or `exact test` clock.
public func monoNs() -> UInt64 {
  guard let runtime = currentRuntimeOnTurnThread() else { return 0 }
  return runtime.monoSecs &* 1_000_000_000 &+ UInt64(runtime.monoNanos)
}

/// Draws `count` cryptographically secure random bytes. Inside a call they follow the test's seed
/// in `exact test`; on any other thread they come from the system.
public func randomBytes(_ count: Int) -> [UInt8] {
  if let runtime = currentRuntimeOnTurnThread(), runtime.random.seeded {
    return runtime.random.bytes(count)
  }
  var system = SystemRandomNumberGenerator()
  return (0..<max(count, 0)).map { _ in UInt8.random(in: .min ... .max, using: &system) }
}

/// Namespace mirror for timers, clock, and randomness (`Time.sleep`, `Time.interval`, etc.).
public enum Time {
  public typealias Instant = ExactInstant
  public typealias Interval = TimerInterval
  public typealias TimeoutError = ExactTimeoutError

  public static func now() -> Duration { nowDuration() }
  public static func nowMs() -> UInt64 { ExactApp.nowMs() }
  public static func monoNs() -> UInt64 { ExactApp.monoNs() }
  public static func instant() -> ExactInstant { ExactInstant.now() }
  public static func sleep(for duration: Duration) async throws {
    try await ExactApp.sleep(for: duration)
  }
  public static func sleep(milliseconds: UInt64) async throws {
    try await ExactApp.sleep(milliseconds: milliseconds)
  }
  public static func interval(_ period: Duration) -> TimerInterval {
    ExactApp.interval(period)
  }
  public static func interval(milliseconds: UInt64) -> TimerInterval {
    ExactApp.interval(milliseconds: milliseconds)
  }
  public static func timeout<T: Sendable>(
    _ duration: Duration,
    operation: @escaping @Sendable () async throws -> T
  ) async throws -> T {
    try await ExactApp.withTimeout(duration, operation: operation)
  }
  public static func timeout<T: Sendable>(
    milliseconds: UInt64,
    operation: @escaping @Sendable () async throws -> T
  ) async throws -> T {
    try await ExactApp.withTimeout(milliseconds: milliseconds, operation: operation)
  }
}

// MARK: - App Life

public enum LifeState: Sendable, Equatable {
  case foreground
  case background
}

public enum LifeEvent: Sendable, Equatable {
  case foreground
  case background
  case memoryWarning
  case taskExpiring(UInt64)
}

public struct LifeTaskInfo: Sendable, Equatable {
  public let id: UInt64
  public let remainingMs: UInt64?
}

internal struct ServiceDataReply: Sendable {
  let data: [UInt8]?
  let meta: Value
}

private final class LifeSubscriptionBox: @unchecked Sendable {
  private let closed = ExactLockedBox(false)
  let subId: UInt64
  let shared: SharedState
  unowned let runtime: Runtime

  init(subId: UInt64, shared: SharedState, runtime: Runtime) {
    self.subId = subId
    self.shared = shared
    self.runtime = runtime
  }

  func unsubscribe() {
    let alreadyClosed = closed.withLock { flag -> Bool in
      if flag { return true }
      flag = true
      return false
    }
    if alreadyClosed { return }
    shared.scheduleUnsubscribeLife(subId)
  }

  deinit {
    unsubscribe()
  }
}

/// Broadcast `AsyncSequence` of lifecycle events for this open library. Each subscriber receives
/// every event delivered after subscription until dropped or cancelled.
public struct LifeStream: AsyncSequence, Sendable {
  public typealias Element = LifeEvent

  private let box: LifeSubscriptionBox

  internal init(subId: UInt64, runtime: Runtime) {
    self.box = LifeSubscriptionBox(subId: subId, shared: runtime.shared, runtime: runtime)
  }

  /// Awaits the next lifecycle event, returning `nil` if cancelled or the library closes.
  public func next() async -> LifeEvent? {
    guard currentRuntimeOnTurnThread() === box.runtime else { return nil }
    return await box.runtime.nextLifeEvent(subId: box.subId)
  }

  /// Stops receiving lifecycle events early.
  public func stop() {
    box.unsubscribe()
  }

  public struct AsyncIterator: AsyncIteratorProtocol {
    private let stream: LifeStream

    internal init(stream: LifeStream) {
      self.stream = stream
    }

    public mutating func next() async -> LifeEvent? {
      await stream.next()
    }
  }

  public func makeAsyncIterator() -> AsyncIterator {
    AsyncIterator(stream: self)
  }
}

/// Active OS background finish task begun with `Life.beginBackgroundTask(name:)`.
/// Dropping the handle automatically ends the task with the OS.
public final class BackgroundTask: @unchecked Sendable {
  public let id: UInt64
  public let remainingMs: UInt64?
  private let shared: SharedState
  private let ended = ExactLockedBox(false)

  internal init(id: UInt64, remainingMs: UInt64?, shared: SharedState) {
    self.id = id
    self.remainingMs = remainingMs
    self.shared = shared
  }

  public var remaining: Duration? {
    remainingMs.map { .milliseconds(Int64(clamping: $0)) }
  }

  /// Explicitly finishes the background task early. Idempotent and safe from any thread.
  public func end() {
    let alreadyEnded = ended.withLock { flag -> Bool in
      if flag { return true }
      flag = true
      return false
    }
    if alreadyEnded { return }
    shared.scheduleLifeEndTask(id)
  }

  deinit {
    end()
  }
}

/// App lifecycle state, broadcast `AsyncSequence`, and OS background finish tasks.
public enum Life {
  public typealias State = LifeState
  public typealias Event = LifeEvent
  public typealias Stream = LifeStream
  public typealias Task = BackgroundTask

  public static func state() -> LifeState {
    currentRuntimeOnTurnThread()?.lifeState ?? .foreground
  }

  /// Subscribes to the app's lifecycle events as a broadcast `AsyncSequence`.
  public static func events() throws -> LifeStream {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Life.events must run on the library's turn thread")
    }
    let subId = runtime.subscribeLife()
    return LifeStream(subId: subId, runtime: runtime)
  }

  /// Asks the OS for extra background execution time (`UIApplication.beginBackgroundTask` on iOS,
  /// `ProcessInfo.beginActivity` on macOS).
  public static func beginBackgroundTask(name: String) async throws -> BackgroundTask {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_THREAD", "Life.beginBackgroundTask must run on the library's turn thread")
    }
    let info = try await runtime.beginLifeTask(name: name)
    return BackgroundTask(id: info.id, remainingMs: info.remainingMs, shared: runtime.shared)
  }
}

/// Current app lifecycle state.
public func lifeState() -> LifeState {
  Life.state()
}

/// Subscribes to the app's lifecycle events as a broadcast `AsyncSequence`.
public func life() throws -> LifeStream {
  try Life.events()
}

/// Requests a host background finish task (`UIApplication.beginBackgroundTask` / `ProcessInfo`).
public func beginBackgroundTask(name: String) async throws -> BackgroundTask {
  try await Life.beginBackgroundTask(name: name)
}

/// Ends a host background finish task by raw id.
public func endBackgroundTask(_ id: UInt64) {
  currentRuntimeOnTurnThread()?.endLifeTask(id)
}

// MARK: - Secrets and Hardware Keys

/// Grants-checked system secret store (`secret.keep`) and hardware-backed P-256 keys (Secure
/// Enclave on Apple).
public enum Secrets {
  /// When a stored secret may be read relative to device lock state and backups.
  public enum Accessible: Sendable, Equatable {
    case afterFirstUnlockThisDeviceOnly
    case afterFirstUnlock
    case whenUnlockedThisDeviceOnly
    case whenUnlocked
    case whenPasscodeSetThisDeviceOnly

    internal var wire: UInt8 {
      switch self {
      case .afterFirstUnlockThisDeviceOnly:
        return UInt8(EXACT_SECRET_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY)
      case .afterFirstUnlock:
        return UInt8(EXACT_SECRET_AFTER_FIRST_UNLOCK)
      case .whenUnlockedThisDeviceOnly:
        return UInt8(EXACT_SECRET_WHEN_UNLOCKED_THIS_DEVICE_ONLY)
      case .whenUnlocked:
        return UInt8(EXACT_SECRET_WHEN_UNLOCKED)
      case .whenPasscodeSetThisDeviceOnly:
        return UInt8(EXACT_SECRET_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY)
      }
    }
  }

  /// Interactive user presence required before reading a secret or using a hardware key.
  public enum UnlockPolicy: Sendable, Equatable {
    case none
    case userPresence
    case biometryAny
    case biometryCurrentSet
    case devicePasscode

    internal var wire: UInt8 {
      switch self {
      case .none: return UInt8(EXACT_SECRET_UNLOCK_NONE)
      case .userPresence: return UInt8(EXACT_SECRET_UNLOCK_USER_PRESENCE)
      case .biometryAny: return UInt8(EXACT_SECRET_UNLOCK_BIOMETRY_ANY)
      case .biometryCurrentSet: return UInt8(EXACT_SECRET_UNLOCK_BIOMETRY_CURRENT_SET)
      case .devicePasscode: return UInt8(EXACT_SECRET_UNLOCK_DEVICE_PASSCODE)
      }
    }
  }

  /// Store options for `Secrets.read`, `Secrets.write`, and `Secrets.delete`.
  public struct Options: Sendable, Equatable {
    public var accessible: Accessible
    public var unlock: UnlockPolicy
    public var prompt: String?
    public var accessGroup: String?

    public init(
      accessible: Accessible = .afterFirstUnlockThisDeviceOnly,
      unlock: UnlockPolicy = .none,
      prompt: String? = nil,
      accessGroup: String? = nil
    ) {
      self.accessible = accessible
      self.unlock = unlock
      self.prompt = prompt
      self.accessGroup = accessGroup
    }

    internal func encode() -> Value {
      .list([
        .number(Double(accessible.wire)),
        .number(Double(unlock.wire)),
        prompt.map { .option(.text($0)) } ?? .option(nil),
        accessGroup.map { .option(.text($0)) } ?? .option(nil),
      ])
    }
  }

  public static func read(_ key: String, options: Options = Options()) async throws -> [UInt8]? {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.read must run on the library's turn thread")
    }
    let reply = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_READ), key: key, data: nil, options: options.encode())
    guard reply.meta.bool == true else { return nil }
    return reply.data ?? []
  }

  public static func readString(_ key: String, options: Options = Options()) async throws
    -> String?
  {
    guard let bytes = try await read(key, options: options) else { return nil }
    guard let text = decodeValidUTF8(bytes) else {
      throw ExactError.code("E_UTF8", "secret bytes are not valid UTF-8")
    }
    return text
  }

  public static func write(
    _ key: String, bytes: [UInt8], options: Options = Options()
  ) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.write must run on the library's turn thread")
    }
    _ = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_WRITE), key: key, data: bytes, options: options.encode())
  }

  public static func write(
    _ key: String, string: String, options: Options = Options()
  ) async throws {
    try await write(key, bytes: Array(string.utf8), options: options)
  }

  public static func delete(_ key: String, options: Options = Options()) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.delete must run on the library's turn thread")
    }
    _ = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_DELETE), key: key, data: nil, options: options.encode())
  }

  /// Hardware-backed P-256 keys (Secure Enclave on Apple) whose private key material never leaves
  /// secure hardware. Call Apple Security (`SecKeyCreateRandomKey` / `SecKeyCreateSignature`)
  /// directly for key types beyond P-256.
  public enum Keys {
    public struct KeyOptions: Sendable, Equatable {
      public var accessible: Accessible
      public var unlock: UnlockPolicy
      public var prompt: String?
      public var accessGroup: String?
      public var requireHardware: Bool

      public init(
        accessible: Accessible = .afterFirstUnlockThisDeviceOnly,
        unlock: UnlockPolicy = .none,
        prompt: String? = nil,
        accessGroup: String? = nil,
        requireHardware: Bool = false
      ) {
        self.accessible = accessible
        self.unlock = unlock
        self.prompt = prompt
        self.accessGroup = accessGroup
        self.requireHardware = requireHardware
      }

      internal func encode() -> Value {
        .list([
          .number(Double(accessible.wire)),
          .number(Double(unlock.wire)),
          prompt.map { .option(.text($0)) } ?? .option(nil),
          accessGroup.map { .option(.text($0)) } ?? .option(nil),
          .bool(requireHardware),
        ])
      }
    }

    public struct KeyInfo: Sendable, Equatable {
      public let algorithm: String
      /// Uncompressed X9.63 P-256 public key bytes (`0x04 || X || Y`, 65 bytes).
      public let publicKey: [UInt8]
      public let hardwareBacked: Bool
      public let strongBox: Bool
    }

    private static func decodeKeyInfo(_ meta: Value, data: [UInt8]?) throws -> KeyInfo {
      guard case .list(let items) = meta, items.count == 3,
        let algorithm = items[0].text
      else {
        throw ExactError.code("E_PROTOCOL", "invalid key metadata")
      }
      return KeyInfo(
        algorithm: algorithm,
        publicKey: data ?? [],
        hardwareBacked: items[1].bool == true,
        strongBox: items[2].bool == true
      )
    }

    public static func make(_ name: String, options: KeyOptions = KeyOptions()) async throws
      -> KeyInfo
    {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code("E_THREAD", "Secrets.Keys.make must run on the library's turn thread")
      }
      let reply = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_MAKE), key: name, data: nil, options: options.encode())
      return try decodeKeyInfo(reply.meta, data: reply.data)
    }

    public static func publicKey(_ name: String, options: KeyOptions = KeyOptions()) async throws
      -> KeyInfo?
    {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Secrets.Keys.publicKey must run on the library's turn thread")
      }
      let reply = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_PUBLIC), key: name, data: nil, options: options.encode())
      if case .option(let inner) = reply.meta {
        guard let inner else { return nil }
        return try decodeKeyInfo(inner, data: reply.data)
      }
      return try decodeKeyInfo(reply.meta, data: reply.data)
    }

    public static func sign(
      _ name: String, data: [UInt8], options: KeyOptions = KeyOptions()
    ) async throws -> [UInt8] {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code("E_THREAD", "Secrets.Keys.sign must run on the library's turn thread")
      }
      let reply = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_SIGN), key: name, data: data, options: options.encode())
      return reply.data ?? []
    }

    public static func decrypt(
      _ name: String, ciphertext: [UInt8], options: KeyOptions = KeyOptions()
    ) async throws -> [UInt8] {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Secrets.Keys.decrypt must run on the library's turn thread")
      }
      let reply = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_DECRYPT),
        key: name,
        data: ciphertext,
        options: options.encode()
      )
      return reply.data ?? []
    }

    public static func agree(
      _ name: String, peerPublicKey: [UInt8], options: KeyOptions = KeyOptions()
    ) async throws -> [UInt8] {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Secrets.Keys.agree must run on the library's turn thread")
      }
      let reply = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_AGREE),
        key: name,
        data: peerPublicKey,
        options: options.encode()
      )
      return reply.data ?? []
    }

    public static func delete(_ name: String, options: KeyOptions = KeyOptions()) async throws {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Secrets.Keys.delete must run on the library's turn thread")
      }
      _ = try await runtime.secretOp(
        action: UInt8(EXACT_SECRET_KEY_DELETE), key: name, data: nil, options: options.encode())
    }
  }
}

// MARK: - Files, Picked Handles, Watchers, and Private Storage

/// App directories, bundled assets, persistent user-picked file leases, OS file watchers, and
/// app-private file storage.
public enum Files {
  public struct Dirs: Sendable, Equatable {
    public let data: String
    public let caches: String
    public let temp: String
    public let shared: String?
    public let assets: String?
  }

  public struct PickOptions: Sendable, Equatable {
    public var directory: Bool
    public var multiple: Bool
    public var writable: Bool
    public var types: [String]

    public init(
      directory: Bool = false,
      multiple: Bool = false,
      writable: Bool = false,
      types: [String] = []
    ) {
      self.directory = directory
      self.multiple = multiple
      self.writable = writable
      self.types = types
    }
  }

  public struct Picked: Sendable, Equatable {
    public let token: String
    public let name: String
    public let isDir: Bool
    public let path: String?
  }

  /// Active OS access lease for a picked file or folder (security-scoped URL on Apple).
  /// Dropping the handle automatically releases the OS lease.
  public final class PickedHandle: @unchecked Sendable {
    public let leaseId: UInt64
    public let path: String?
    public let fd: Int32?
    private let shared: SharedState
    private let closed = ExactLockedBox(false)

    internal init(leaseId: UInt64, path: String?, fd: Int32?, shared: SharedState) {
      self.leaseId = leaseId
      self.path = path
      self.fd = fd
      self.shared = shared
    }

    public func close() {
      let alreadyClosed = closed.withLock { flag -> Bool in
        if flag { return true }
        flag = true
        return false
      }
      if alreadyClosed { return }
      shared.scheduleClosePicked(leaseId)
    }

    deinit {
      close()
    }
  }

  public enum ChangeKind: Sendable, Equatable {
    case created
    case modified
    case removed
    case renamed
    case rescan

    internal init?(wire: UInt8) {
      switch Int32(wire) {
      case Int32(EXACT_FILE_CHANGE_CREATED): self = .created
      case Int32(EXACT_FILE_CHANGE_MODIFIED): self = .modified
      case Int32(EXACT_FILE_CHANGE_REMOVED): self = .removed
      case Int32(EXACT_FILE_CHANGE_RENAMED): self = .renamed
      case Int32(EXACT_FILE_CHANGE_RESCAN): self = .rescan
      default: return nil
      }
    }
  }

  public struct Change: Sendable, Equatable {
    public let kind: ChangeKind
    public let path: String
  }

  private final class WatcherBox: @unchecked Sendable {
    private let stopped = ExactLockedBox(false)
    let watchId: UInt64
    let shared: SharedState
    unowned let runtime: Runtime

    init(watchId: UInt64, shared: SharedState, runtime: Runtime) {
      self.watchId = watchId
      self.shared = shared
      self.runtime = runtime
    }

    func stop() {
      let alreadyStopped = stopped.withLock { flag -> Bool in
        if flag { return true }
        flag = true
        return false
      }
      if alreadyStopped { return }
      shared.scheduleStopWatch(watchId)
    }

    deinit {
      stop()
    }
  }

  /// Active OS path watcher (`AsyncSequence` of `Files.Change`). Dropping the watcher stops it on
  /// the host automatically.
  public struct Watcher: AsyncSequence, Sendable {
    public typealias Element = Change

    private let box: WatcherBox

    internal init(watchId: UInt64, runtime: Runtime) {
      self.box = WatcherBox(watchId: watchId, shared: runtime.shared, runtime: runtime)
    }

    /// Awaits the next change notification for the watched path.
    public func next() async -> Change? {
      guard currentRuntimeOnTurnThread() === box.runtime else { return nil }
      return await box.runtime.nextWatchChange(box.watchId)
    }

    /// Stops watching early.
    public func stop() {
      box.stop()
    }

    public struct AsyncIterator: AsyncIteratorProtocol {
      private let watcher: Watcher

      internal init(watcher: Watcher) {
        self.watcher = watcher
      }

      public mutating func next() async -> Change? {
        await watcher.next()
      }
    }

    public func makeAsyncIterator() -> AsyncIterator {
      AsyncIterator(watcher: self)
    }
  }

  public static func dirs() async throws -> Dirs {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.dirs must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_DIRS), arg: "", data: nil, extra: .unit)
    guard case .list(let items) = reply.meta, items.count == 5,
      let data = items[0].text, let caches = items[1].text, let temp = items[2].text
    else {
      throw ExactError.code("E_PROTOCOL", "invalid dirs reply")
    }
    let shared: String? = {
      if case .option(let inner) = items[3] { return inner?.text }
      return nil
    }()
    let assets: String? = {
      if case .option(let inner) = items[4] { return inner?.text }
      return nil
    }()
    return Dirs(data: data, caches: caches, temp: temp, shared: shared, assets: assets)
  }

  public static func asset(_ path: String) async throws -> [UInt8] {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.asset must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_ASSET), arg: path, data: nil, extra: .unit)
    return reply.data ?? []
  }

  public static func assetString(_ path: String) async throws -> String {
    let bytes = try await asset(path)
    guard let text = decodeValidUTF8(bytes) else {
      throw ExactError.code("E_UTF8", "asset bytes are not valid UTF-8")
    }
    return text
  }

  public static func pick(_ options: PickOptions = PickOptions()) async throws -> [Picked] {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.pick must run on the library's turn thread")
    }
    let extra = Value.list([
      .bool(options.directory),
      .bool(options.multiple),
      .list(options.types.map { .text($0) }),
      .bool(options.writable),
    ])
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_PICK), arg: "", data: nil, extra: extra)
    guard case .list(let rows) = reply.meta else {
      throw ExactError.code("E_PROTOCOL", "invalid pick reply")
    }
    var out: [Picked] = []
    out.reserveCapacity(rows.count)
    for row in rows {
      guard case .list(let fields) = row, fields.count == 4 else {
        throw ExactError.code("E_PROTOCOL", "invalid picked item")
      }
      let token = fields[0].text ?? ""
      let name = fields[1].text ?? ""
      let isDir = fields[2].bool == true
      let path: String? = {
        if case .option(let inner) = fields[3] { return inner?.text }
        return nil
      }()
      out.append(Picked(token: token, name: name, isDir: isDir, path: path))
    }
    return out
  }

  public static func openPicked(_ token: String, writable: Bool = false) async throws
    -> PickedHandle
  {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.openPicked must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_OPEN_PICKED), arg: token, data: nil, extra: .bool(writable))
    guard case .list(let fields) = reply.meta, fields.count == 3 else {
      throw ExactError.code("E_PROTOCOL", "invalid openPicked reply")
    }
    let leaseId = fields[0].whole ?? 0
    let path: String? = {
      if case .option(let inner) = fields[1] { return inner?.text }
      return nil
    }()
    let fd: Int32? = {
      if case .option(let inner) = fields[2], let n = inner?.number { return Int32(n) }
      return nil
    }()
    return PickedHandle(leaseId: leaseId, path: path, fd: fd, shared: runtime.shared)
  }

  public static func watch(_ path: String, recursive: Bool = false) async throws -> Watcher {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.watch must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_WATCH_START), arg: path, data: nil, extra: .bool(recursive))
    guard let watchId = reply.meta.whole, watchId > 0 else {
      throw ExactError.code("E_PROTOCOL", "invalid watch id")
    }
    runtime.registerWatch(watchId)
    return Watcher(watchId: watchId, runtime: runtime)
  }

  /// Cross-platform app-private file storage (`dirs.data/private` on native hosts and `exact test`).
  public enum Private {
    public static func read(_ path: String) async throws -> [UInt8]? {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Files.Private.read must run on the library's turn thread")
      }
      let reply = try await runtime.fileOp(
        action: UInt8(EXACT_FILE_PRIVATE_READ), arg: path, data: nil, extra: .unit)
      guard reply.meta.bool == true else { return nil }
      return reply.data ?? []
    }

    public static func readString(_ path: String) async throws -> String? {
      guard let bytes = try await read(path) else { return nil }
      guard let text = decodeValidUTF8(bytes) else {
        throw ExactError.code("E_UTF8", "private file bytes are not valid UTF-8")
      }
      return text
    }

    public static func write(_ path: String, data: [UInt8]) async throws {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Files.Private.write must run on the library's turn thread")
      }
      _ = try await runtime.fileOp(
        action: UInt8(EXACT_FILE_PRIVATE_WRITE), arg: path, data: data, extra: .unit)
    }

    public static func write(_ path: String, string: String) async throws {
      try await write(path, data: Array(string.utf8))
    }

    public static func remove(_ path: String) async throws {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Files.Private.remove must run on the library's turn thread")
      }
      _ = try await runtime.fileOp(
        action: UInt8(EXACT_FILE_PRIVATE_REMOVE), arg: path, data: nil, extra: .unit)
    }

    public static func list(_ dir: String = "") async throws -> [String] {
      guard let runtime = currentRuntimeOnTurnThread() else {
        throw ExactError.code(
          "E_THREAD", "Files.Private.list must run on the library's turn thread")
      }
      let reply = try await runtime.fileOp(
        action: UInt8(EXACT_FILE_PRIVATE_LIST), arg: dir, data: nil, extra: .unit)
      guard case .list(let items) = reply.meta else {
        throw ExactError.code("E_PROTOCOL", "invalid private list reply")
      }
      var names: [String] = []
      names.reserveCapacity(items.count)
      for item in items {
        guard let name = item.text else {
          throw ExactError.code("E_PROTOCOL", "invalid entry name")
        }
        names.append(name)
      }
      return names
    }
  }
}

// MARK: - Background Work

/// Scheduled headless background work (`BGTaskScheduler` on iOS, while-running scheduler on macOS,
/// deterministic test clock in `exact test`).
public enum Background {
  public enum TaskKind: String, Sendable, Equatable {
    case refresh = "refresh"
    case processing = "processing"
  }

  public struct Availability: Sendable, Equatable {
    public let lifetime: String
    public let reason: String
  }

  public struct TaskSpec: Sendable, Equatable {
    public var kind: TaskKind
    public var source: String
    public var earliestMs: UInt64?
    public var requiresNetwork: Bool
    public var requiresPower: Bool

    public init(
      kind: TaskKind,
      source: String,
      earliest: Duration? = nil,
      earliestMs: UInt64? = nil,
      requiresNetwork: Bool = false,
      requiresPower: Bool = false
    ) {
      self.kind = kind
      self.source = source
      self.earliestMs = earliestMs ?? earliest.map(durationMilliseconds)
      self.requiresNetwork = requiresNetwork
      self.requiresPower = requiresPower
    }

    public static func refresh(
      _ source: String,
      earliest: Duration? = nil,
      earliestMs: UInt64? = nil,
      requiresNetwork: Bool = false,
      requiresPower: Bool = false
    ) -> TaskSpec {
      TaskSpec(
        kind: .refresh,
        source: source,
        earliest: earliest,
        earliestMs: earliestMs,
        requiresNetwork: requiresNetwork,
        requiresPower: requiresPower
      )
    }

    public static func processing(
      _ source: String,
      earliest: Duration? = nil,
      earliestMs: UInt64? = nil,
      requiresNetwork: Bool = false,
      requiresPower: Bool = false
    ) -> TaskSpec {
      TaskSpec(
        kind: .processing,
        source: source,
        earliest: earliest,
        earliestMs: earliestMs,
        requiresNetwork: requiresNetwork,
        requiresPower: requiresPower
      )
    }
  }

  public struct RequestSpec: Sendable, Equatable {
    public var earliestMs: UInt64?
    public var requiresNetwork: Bool
    public var requiresPower: Bool

    public init(
      earliest: Duration? = nil,
      earliestMs: UInt64? = nil,
      requiresNetwork: Bool = false,
      requiresPower: Bool = false
    ) {
      self.earliestMs = earliestMs ?? earliest.map(durationMilliseconds)
      self.requiresNetwork = requiresNetwork
      self.requiresPower = requiresPower
    }
  }

  public static func availability() async throws -> Availability {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_THREAD", "Background.availability must run on the library's turn thread")
    }
    let val = try await runtime.bgOp(action: UInt8(EXACT_BG_AVAILABILITY), taskId: "", extra: .unit)
    guard case .list(let items) = val, items.count == 2,
      let lifetime = items[0].text, let reason = items[1].text
    else {
      throw ExactError.code("E_PROTOCOL", "invalid background availability")
    }
    return Availability(lifetime: lifetime, reason: reason)
  }

  public static func register(_ taskId: String, spec: TaskSpec) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Background.register must run on the library's turn thread")
    }
    let earliest: Value = spec.earliestMs.map { .option(.number(Double($0))) } ?? .option(nil)
    let extra = Value.list([
      .text(spec.kind.rawValue),
      .text(spec.source),
      earliest,
      .bool(spec.requiresNetwork),
      .bool(spec.requiresPower),
    ])
    _ = try await runtime.bgOp(action: UInt8(EXACT_BG_REGISTER), taskId: taskId, extra: extra)
  }

  public static func request(_ taskId: String, spec: RequestSpec = RequestSpec()) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Background.request must run on the library's turn thread")
    }
    let earliest: Value = spec.earliestMs.map { .option(.number(Double($0))) } ?? .option(nil)
    let extra = Value.list([
      earliest,
      .bool(spec.requiresNetwork),
      .bool(spec.requiresPower),
    ])
    _ = try await runtime.bgOp(action: UInt8(EXACT_BG_REQUEST), taskId: taskId, extra: extra)
  }

  public static func unregister(_ taskId: String) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_THREAD", "Background.unregister must run on the library's turn thread")
    }
    _ = try await runtime.bgOp(action: UInt8(EXACT_BG_UNREGISTER), taskId: taskId, extra: .unit)
  }
}
