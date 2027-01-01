// Per-library executor (TaskExecutor on macOS 15+/iOS 18+/non-Apple; SerialExecutor + TurnActor
// fallback on macOS 14 / iOS 16–17) and background thread helper (LLP 1279.000 D5).

import CExactLibrary

internal func currentThreadID() -> UInt64 {
  exactCurrentThreadID()
}

private struct AutoHoldEntry {
  var count: Int
  var pendingKeep: Bool
  var keptSent: Bool
}

/// Cross-thread state belonging to one open library. Nothing is shared across openings (P12).
internal final class SharedState: @unchecked Sendable {
  let host: exact_host
  private let mutex = ExactMutex()
  private let released = ExactCondVar()
  private var queue: [UnownedJob] = []
  private var turning = false
  private var closing = false
  private var closed = false
  private var activeTid: UInt64 = 0
  /// Live explicit `Kept` references per handle.
  private var held: [UInt64: Int] = [:]
  /// Live auto-kept `Table<Row>` references per handle.
  private var autoHeld: [UInt64: AutoHoldEntry] = [:]
  /// Newly acquired auto-kept handles during the current turn (O(1) drain at turn end).
  private var newAutoKeeps: [UInt64] = []
  /// Auto-kept handles whose `EXACT_KEEP` was sent and awaiting `EXACT_KEPT`.
  private var pendingAutoKeeps: Set<UInt64> = []
  /// Handles whose last hold dropped after `EXACT_KEEP`, waiting for `EXACT_RELEASE`.
  private var free: [UInt64] = []
  /// Deferred service cleanup items enqueued safely from any thread (task cancellation or `deinit`).
  private var cancelledTimers: [UInt64] = []
  private var endedLifeTasks: [UInt64] = []
  private var closedPickedLeases: [UInt64] = []
  private var stoppedWatches: [UInt64] = []
  private var unsubscribedLifeSubs: [UInt64] = []
  private var cancelledHttp: [UInt64] = []
  private var closedUploads: [UploadChannelState] = []
  private var closedSockets: [UInt64] = []
  private var unsubscribedTransfers: [UInt64] = []
  private var unsubscribedPkgSubs: [UInt64] = []
  private var readyStreams: Set<UInt64> = []
  private var refreshAllFlag = false
  private var refreshNames: [String] = []

  init(host: exact_host) {
    self.host = host
  }

  func wakeHost() {
    host.wake?(host.context, host.opening)
  }

  func enqueue(_ job: UnownedJob) {
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    queue.append(job)
    if closing {
      released.broadcast()
    }
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake {
      wakeHost()
    }
  }

  func prependJobs(_ jobs: ArraySlice<UnownedJob>) {
    guard !jobs.isEmpty else { return }
    mutex.lock()
    if !closed {
      queue.insert(contentsOf: jobs, at: 0)
    }
    mutex.unlock()
  }

  func beginTurn(tid: UInt64) {
    mutex.lock()
    turning = true
    activeTid = tid
    mutex.unlock()
  }

  func isOnTurnThread() -> Bool {
    let tid = currentThreadID()
    mutex.lock()
    let matches = turning && activeTid == tid
    mutex.unlock()
    return matches
  }

  func takeQueuedJobs() -> [UnownedJob] {
    mutex.lock()
    if queue.isEmpty {
      mutex.unlock()
      return []
    }
    let batch = queue
    queue.removeAll(keepingCapacity: true)
    mutex.unlock()
    return batch
  }

  func drainFree(limit: Int) -> [UInt64] {
    guard limit > 0 else { return [] }
    mutex.lock()
    if free.isEmpty {
      mutex.unlock()
      return []
    }
    let count = min(free.count, limit)
    let taken = Array(free[0..<count])
    free.removeFirst(count)
    mutex.unlock()
    return taken
  }

  /// Registers an incoming typed `Table<Row>` so it emits `EXACT_KEEP` only if still live at turn
  /// end, costing zero ABI messages when dropped within the same turn.
  func acquireAutoHold(handle: UInt64) {
    mutex.lock()
    if var existing = autoHeld[handle] {
      existing.count += 1
      autoHeld[handle] = existing
    } else {
      autoHeld[handle] = AutoHoldEntry(count: 1, pendingKeep: true, keptSent: false)
      newAutoKeeps.append(handle)
    }
    mutex.unlock()
  }

  func releaseAutoHold(handle: UInt64) {
    mutex.lock()
    guard var existing = autoHeld[handle] else {
      mutex.unlock()
      return
    }
    existing.count -= 1
    if existing.count == 0 {
      autoHeld.removeValue(forKey: handle)
      let emitRelease = existing.keptSent && held[handle] == nil
      if emitRelease {
        free.append(handle)
      }
      released.broadcast()
      let shouldWake = emitRelease && !turning && !closing && !closed
      mutex.unlock()
      if shouldWake {
        wakeHost()
      }
    } else {
      autoHeld[handle] = existing
      mutex.unlock()
    }
  }

  /// Collects handles that arrived in this turn and are still live as typed `Table<Row>` values.
  func takeAutoKeeps() -> [UInt64] {
    mutex.lock()
    guard !newAutoKeeps.isEmpty else {
      mutex.unlock()
      return []
    }
    var out: [UInt64] = []
    for handle in newAutoKeeps {
      if var entry = autoHeld[handle], entry.pendingKeep {
        entry.pendingKeep = false
        entry.keptSent = true
        autoHeld[handle] = entry
        pendingAutoKeeps.insert(handle)
        out.append(handle)
      }
    }
    newAutoKeeps.removeAll(keepingCapacity: true)
    mutex.unlock()
    return out
  }

  /// How many tables of this turn can still need a record that keeps them.
  func arrivedTables() -> Int {
    mutex.lock()
    defer { mutex.unlock() }
    return newAutoKeeps.count
  }

  /// Finishes the turn under a single mutex acquisition, collecting any pending auto-keeps,
  /// released handles, and whether another turn is needed. Handles beyond `records` wait for it.
  func finishTurn(records: Int) -> (autoKeeps: [UInt64], freed: [UInt64], hasMoreWork: Bool) {
    mutex.lock()
    var autoKeeps: [UInt64] = []
    if !newAutoKeeps.isEmpty {
      for handle in newAutoKeeps {
        if var entry = autoHeld[handle], entry.pendingKeep {
          entry.pendingKeep = false
          entry.keptSent = true
          autoHeld[handle] = entry
          pendingAutoKeeps.insert(handle)
          autoKeeps.append(handle)
        }
      }
      newAutoKeeps.removeAll(keepingCapacity: true)
    }
    let freed = Array(free.prefix(max(0, records - autoKeeps.count)))
    free.removeFirst(freed.count)
    turning = false
    activeTid = 0
    let hasMoreWork =
      !queue.isEmpty || !free.isEmpty || !cancelledTimers.isEmpty || !endedLifeTasks.isEmpty
      || !closedPickedLeases.isEmpty || !stoppedWatches.isEmpty || !cancelledHttp.isEmpty
      || !closedUploads.isEmpty || !closedSockets.isEmpty || !unsubscribedPkgSubs.isEmpty
      || !readyStreams.isEmpty || refreshAllFlag || !refreshNames.isEmpty
    mutex.unlock()
    return (autoKeeps, freed, hasMoreWork)
  }

  /// Consumes one `EXACT_KEPT` acknowledgment for an auto-kept typed `Table<Row>`.
  func consumeAutoKeepAck(handle: UInt64) -> Bool {
    mutex.lock()
    let existed = pendingAutoKeeps.remove(handle) != nil
    mutex.unlock()
    return existed
  }

  /// Ends the turn and returns whether queued jobs or pending releases need another turn.
  func endTurn() -> Bool {
    mutex.lock()
    turning = false
    activeTid = 0
    let hasWork =
      !queue.isEmpty || !free.isEmpty || !cancelledTimers.isEmpty || !endedLifeTasks.isEmpty
      || !closedPickedLeases.isEmpty || !stoppedWatches.isEmpty || !cancelledHttp.isEmpty
      || !closedUploads.isEmpty || !closedSockets.isEmpty || !unsubscribedPkgSubs.isEmpty
      || !readyStreams.isEmpty || refreshAllFlag || !refreshNames.isEmpty
    mutex.unlock()
    return hasWork
  }

  func scheduleTimerClear(_ timerId: UInt64) {
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    cancelledTimers.append(timerId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleLifeEndTask(_ taskId: UInt64) {
    guard taskId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    endedLifeTasks.append(taskId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleClosePicked(_ leaseId: UInt64) {
    guard leaseId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    closedPickedLeases.append(leaseId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleStopWatch(_ watchId: UInt64) {
    guard watchId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    stoppedWatches.append(watchId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleUnsubscribeLife(_ subId: UInt64) {
    mutex.lock()
    if !closed {
      unsubscribedLifeSubs.append(subId)
    }
    mutex.unlock()
  }

  func scheduleHttpCancel(_ requestId: UInt64) {
    guard requestId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    cancelledHttp.append(requestId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleUploadClose(_ upload: UploadChannelState) {
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    closedUploads.append(upload)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleWsClose(_ socketId: UInt64) {
    guard socketId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    closedSockets.append(socketId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func scheduleUnsubscribeTransfer(_ subId: UInt64) {
    mutex.lock()
    if !closed {
      unsubscribedTransfers.append(subId)
    }
    mutex.unlock()
  }

  func scheduleUnsubscribePackage(_ subId: UInt64) {
    guard subId != 0 else { return }
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    unsubscribedPkgSubs.append(subId)
    let shouldWake = !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func wakeStream(_ call: UInt64) {
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    let inserted = readyStreams.insert(call).inserted
    let shouldWake = inserted && !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func pushRefreshAll() {
    mutex.lock()
    if closed {
      mutex.unlock()
      return
    }
    let needWake = !refreshAllFlag && refreshNames.isEmpty
    refreshAllFlag = true
    refreshNames.removeAll(keepingCapacity: true)
    let shouldWake = needWake && !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func pushRefreshNames(_ names: [String]) {
    mutex.lock()
    if closed || refreshAllFlag {
      mutex.unlock()
      return
    }
    let wasEmpty = refreshNames.isEmpty
    for name in names where !name.isEmpty {
      if !refreshNames.contains(name) {
        refreshNames.append(name)
      }
    }
    let shouldWake = wasEmpty && !refreshNames.isEmpty && !turning && !closing
    mutex.unlock()
    if shouldWake { wakeHost() }
  }

  func takeReadyStreamsAndRefreshes() -> (
    streams: [UInt64], refreshAll: Bool, refreshNames: [String]
  ) {
    mutex.lock()
    let streams: [UInt64]
    if readyStreams.isEmpty {
      streams = []
    } else {
      streams = readyStreams.sorted()
      readyStreams.removeAll(keepingCapacity: true)
    }
    let all = refreshAllFlag
    refreshAllFlag = false
    let names = refreshNames
    if !names.isEmpty { refreshNames.removeAll(keepingCapacity: true) }
    mutex.unlock()
    return (streams, all, names)
  }

  func drainNetAndPackageCleanups() -> (
    httpCancels: [UInt64], uploads: [UploadChannelState], wsCloses: [UInt64],
    transferSubs: [UInt64],
    pkgSubs: [UInt64]
  ) {
    mutex.lock()
    let hc = cancelledHttp
    let cu = closedUploads
    let wc = closedSockets
    let ts = unsubscribedTransfers
    let ps = unsubscribedPkgSubs
    if !hc.isEmpty { cancelledHttp.removeAll(keepingCapacity: true) }
    if !cu.isEmpty { closedUploads.removeAll(keepingCapacity: true) }
    if !wc.isEmpty { closedSockets.removeAll(keepingCapacity: true) }
    if !ts.isEmpty { unsubscribedTransfers.removeAll(keepingCapacity: true) }
    if !ps.isEmpty { unsubscribedPkgSubs.removeAll(keepingCapacity: true) }
    mutex.unlock()
    return (hc, cu, wc, ts, ps)
  }

  func drainServiceCleanups() -> (
    timers: [UInt64], lifeTasks: [UInt64], pickedLeases: [UInt64], watches: [UInt64],
    lifeSubs: [UInt64]
  ) {
    mutex.lock()
    let t = cancelledTimers
    let lt = endedLifeTasks
    let pl = closedPickedLeases
    let w = stoppedWatches
    let ls = unsubscribedLifeSubs
    if !t.isEmpty { cancelledTimers.removeAll(keepingCapacity: true) }
    if !lt.isEmpty { endedLifeTasks.removeAll(keepingCapacity: true) }
    if !pl.isEmpty { closedPickedLeases.removeAll(keepingCapacity: true) }
    if !w.isEmpty { stoppedWatches.removeAll(keepingCapacity: true) }
    if !ls.isEmpty { unsubscribedLifeSubs.removeAll(keepingCapacity: true) }
    mutex.unlock()
    return (t, lt, pl, w, ls)
  }

  func beginClosing() {
    mutex.lock()
    closing = true
    turning = false
    activeTid = 0
    mutex.unlock()
  }

  func markClosed() {
    mutex.lock()
    closing = false
    closed = true
    queue.removeAll()
    pendingAutoKeeps.removeAll()
    mutex.unlock()
  }

  func addHolds(handle: UInt64, count: Int) {
    guard count > 0 else { return }
    mutex.lock()
    held[handle, default: 0] += count
    mutex.unlock()
  }

  func releaseHold(handle: UInt64) {
    mutex.lock()
    guard let current = held[handle] else {
      mutex.unlock()
      return
    }
    let next = current - 1
    if next == 0 {
      held.removeValue(forKey: handle)
      let emitRelease = autoHeld[handle] == nil
      if emitRelease {
        free.append(handle)
      }
      released.broadcast()
      let shouldWake = emitRelease && !turning && !closing && !closed
      mutex.unlock()
      if shouldWake {
        wakeHost()
      }
    } else {
      held[handle] = next
      mutex.unlock()
    }
  }

  func waitForAllHoldsReleased(drain: ([UnownedJob]) -> Void) {
    if exactIsWasm {
      return
    }
    while true {
      mutex.lock()
      while (!held.isEmpty || !autoHeld.isEmpty) && queue.isEmpty {
        released.wait(mutex)
      }
      if held.isEmpty && autoHeld.isEmpty {
        mutex.unlock()
        return
      }
      let batch = queue
      queue.removeAll(keepingCapacity: true)
      mutex.unlock()
      drain(batch)
      exactYieldThread()
    }
  }
}

/// Holds one reference to a raw table that Exact keeps. When the last `Hold` for a handle drops,
/// `SharedState` schedules one `EXACT_RELEASE`.
internal final class Hold: @unchecked Sendable {
  private let shared: SharedState
  let handle: UInt64
  let data: UnsafePointer<UInt8>?
  let length: Int

  init(shared: SharedState, handle: UInt64, bytes: exact_bytes) {
    self.shared = shared
    self.handle = handle
    self.data = bytes.data
    self.length = bytes.length
  }

  deinit {
    shared.releaseHold(handle: handle)
  }
}

/// Preferred TaskExecutor used on macOS 15+, iOS 18+, watchOS 11+, and non-Apple Swift 6 hosts.
/// Runs every job and structured child task (`withThrowingTaskGroup`) strictly on Exact's turn
/// thread with zero global-pool hops.
@available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *)
internal final class LibraryTaskExecutor: TaskExecutor, @unchecked Sendable {
  let shared: SharedState

  init(shared: SharedState) {
    self.shared = shared
  }

  func enqueue(_ job: consuming ExecutorJob) {
    shared.enqueue(UnownedJob(job))
  }

  func asUnownedTaskExecutor() -> UnownedTaskExecutor {
    UnownedTaskExecutor(ordinary: self)
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    let unowned = asUnownedTaskExecutor()
    var ran = 0
    for _ in 0..<maxWaves {
      if shouldStop() { return ran }
      let batch = shared.takeQueuedJobs()
      if batch.isEmpty { return ran }
      for index in batch.indices {
        if shouldStop() {
          shared.prependJobs(batch[index...])
          return ran
        }
        ran += 1
        batch[index].runSynchronously(on: unowned)
      }
    }
    return ran
  }
}

/// SerialExecutor fallback used on macOS 14 and iOS 16–17 where `TaskExecutor` is unavailable in
/// the OS `libswift_Concurrency.dylib`. Combined with `NonisolatedNonsendingByDefault`, all
/// `App` methods run serially on Exact's turn thread.
internal final class LibrarySerialExecutor: SerialExecutor, @unchecked Sendable {
  let shared: SharedState

  init(shared: SharedState) {
    self.shared = shared
  }

  func enqueue(_ job: UnownedJob) {
    shared.enqueue(job)
  }

  func asUnownedSerialExecutor() -> UnownedSerialExecutor {
    UnownedSerialExecutor(ordinary: self)
  }

  func checkIsolated() {
    precondition(shared.isOnTurnThread(), "TurnActor accessed off Exact's turn thread")
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    let unowned = asUnownedSerialExecutor()
    var ran = 0
    for _ in 0..<maxWaves {
      if shouldStop() { return ran }
      let batch = shared.takeQueuedJobs()
      if batch.isEmpty { return ran }
      for index in batch.indices {
        if shouldStop() {
          shared.prependJobs(batch[index...])
          return ran
        }
        ran += 1
        batch[index].runSynchronously(on: unowned)
      }
    }
    return ran
  }
}

/// Actor bound to `LibrarySerialExecutor` for macOS 14 / iOS 16–17.
internal actor TurnActor {
  private let executor: LibrarySerialExecutor
  private unowned let runtime: Runtime

  init(executor: LibrarySerialExecutor, runtime: Runtime) {
    self.executor = executor
    self.runtime = runtime
  }

  nonisolated var unownedExecutor: UnownedSerialExecutor {
    executor.asUnownedSerialExecutor()
  }

  func startCallTask(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) -> Task<Void, Never> {
    let runtime = self.runtime
    return CurrentContext.$runtime.withValue(runtime) {
      CurrentContext.$callID.withValue(id) {
        Task {
          await self.runCall(id: id, app: app, source: source, args: args, tables: tables)
        }
      }
    }
  }

  func startSpawnedTask(sid: UInt64, box: SpawnBox) -> Task<Void, Never> {
    let runtime = self.runtime
    return CurrentContext.$runtime.withValue(runtime) {
      CurrentContext.$callID.withValue(UInt64(EXACT_SESSION)) {
        Task {
          await self.runSpawned(sid: sid, box: box)
        }
      }
    }
  }

  func startChildTask(callID: UInt64, box: SpawnBox) -> Task<Void, Never> {
    let runtime = self.runtime
    return CurrentContext.$runtime.withValue(runtime) {
      CurrentContext.$callID.withValue(callID) {
        Task {
          await box.run()
        }
      }
    }
  }

  private func runCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) async {
    await runtime.runCall(id: id, app: app, source: source, args: args, tables: tables)
  }

  private func runSpawned(sid: UInt64, box: SpawnBox) async {
    await runtime.runSpawned(sid: sid, box: box)
  }

  func send(_ request: HTTP.Request) async throws -> HTTP.Reply {
    try await request.sendOnTurnThread()
  }
}

/// Unified executor facade dispatching to `LibraryTaskExecutor` on macOS 15+/iOS 18+ and
/// `LibrarySerialExecutor` on macOS 14 / iOS 16–17.
internal final class ExecutorDriver: @unchecked Sendable {
  let shared: SharedState
  private let taskExecStorage: AnyObject?
  let serialExec: LibrarySerialExecutor?

  init(shared: SharedState, forceSerial: Bool = false) {
    self.shared = shared
    if !forceSerial, #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *) {
      self.taskExecStorage = LibraryTaskExecutor(shared: shared)
      self.serialExec = nil
    } else {
      self.taskExecStorage = nil
      self.serialExec = LibrarySerialExecutor(shared: shared)
    }
  }

  @available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *)
  var taskExecutor: LibraryTaskExecutor? {
    taskExecStorage as? LibraryTaskExecutor
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = taskExecutor
    {
      return taskExec.drain(maxWaves: maxWaves, shouldStop: shouldStop)
    }
    return serialExec?.drain(maxWaves: maxWaves, shouldStop: shouldStop) ?? 0
  }

  func runBatch(_ batch: [UnownedJob]) {
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = taskExecutor
    {
      let unowned = taskExec.asUnownedTaskExecutor()
      for job in batch {
        job.runSynchronously(on: unowned)
      }
      return
    }
    if let serialExec {
      let unowned = serialExec.asUnownedSerialExecutor()
      for job in batch {
        job.runSynchronously(on: unowned)
      }
    }
  }
}

/// Bridges an asynchronous result or cancellation onto a `CheckedContinuation`, ensuring the
/// continuation is resumed at most once even if cancellation races with completion across threads.
internal final class Waiter<T: Sendable>: @unchecked Sendable {
  private let mutex = ExactMutex()
  private var continuation: CheckedContinuation<T, any Error>?
  private var resolved: Result<T, any Error>?

  init() {}

  func wait() async throws -> T {
    try await wait(onCancel: nil)
  }

  func wait(onCancel extraCancel: (@Sendable () -> Void)?) async throws -> T {
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { continuation in
        mutex.lock()
        if let resolved {
          mutex.unlock()
          continuation.resume(with: resolved)
        } else {
          self.continuation = continuation
          mutex.unlock()
        }
      }
    } onCancel: {
      if self.resolve(.failure(CancellationError())) {
        extraCancel?()
      }
    }
  }

  /// False once the wait has a result or was cancelled.
  var isWaiting: Bool {
    mutex.withLock { resolved == nil }
  }

  @discardableResult
  func resolve(_ result: Result<T, any Error>) -> Bool {
    mutex.lock()
    if resolved != nil {
      mutex.unlock()
      return false
    }
    resolved = result
    let continuation = self.continuation
    self.continuation = nil
    mutex.unlock()
    continuation?.resume(with: result)
    return true
  }
}

/// The tasks that wait on one reply, socket, or subscription, served in the order they came.
internal struct WaiterQueue<T: Sendable> {
  private var waiters: [Waiter<T>] = []

  /// Whether no task waits. A cancelled task no longer does.
  var isEmpty: Bool { !waiters.contains { $0.isWaiting } }

  mutating func add() -> Waiter<T> {
    waiters.removeAll { !$0.isWaiting }
    let waiter = Waiter<T>()
    waiters.append(waiter)
    return waiter
  }

  /// Gives `value` to the first task that still waits, and returns whether there was one.
  mutating func give(_ value: T) -> Bool {
    while !waiters.isEmpty {
      if waiters.removeFirst().resolve(.success(value)) { return true }
    }
    return false
  }

  /// Ends every wait with `result`.
  mutating func finish(_ result: Result<T, any Error>) {
    let ended = waiters
    waiters.removeAll()
    for waiter in ended { waiter.resolve(result) }
  }
}

/// Tracks one OS thread started by `ExactApp.thread` so the library joins it before closing.
internal final class TrackedThread: @unchecked Sendable {
  private let finished = ExactLockedBox(false)
  private var runBody: (@Sendable () -> (@Sendable () -> Void))?
  var handle: ExactThreadHandle?

  init(_ body: @escaping @Sendable () -> (@Sendable () -> Void)) {
    self.runBody = body
  }

  private func takeAndRun() -> (@Sendable () -> Void)? {
    let body = runBody
    runBody = nil
    return body?()
  }

  func execute() {
    // Destroy `runBody` and everything `work` captured (such as `Kept`) and mark `finished`
    // before resolving the waiter so the woken turn reaps the thread and releases the hold at once.
    let notify = takeAndRun()
    finished.withLock { $0 = true }
    notify?()
  }

  var isFinished: Bool {
    finished.withLock { $0 }
  }
}

/// Runs `work` on a new OS thread and returns its result on the library's turn thread.
/// The library waits for all threads started through this function before `close` returns.
public func thread<T: Sendable>(
  _ work: @escaping @Sendable () throws -> T
) async throws -> T {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  let waiter = Waiter<T>()
  let tracked = TrackedThread {
    let outcome: Result<T, any Error>
    do {
      outcome = .success(try work())
    } catch let error as ExactError {
      outcome = .failure(error)
    } catch {
      outcome = .failure(ExactError.code("E_PANIC", String(describing: error)))
    }
    return { waiter.resolve(outcome) }
  }
  tracked.handle = try exactSpawnThread {
    tracked.execute()
  }
  runtime.registerThread(tracked)
  return try await waiter.wait()
}
