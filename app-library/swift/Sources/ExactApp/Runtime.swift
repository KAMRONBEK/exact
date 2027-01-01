// Open library session, turn loop, batching with `EXACT_AGAIN`, and `close` (LLP 1279 D1,
// LLP 1279.000 D3, D5).

import CExactLibrary

/// Maximum job waves per `exact_turn`, bounding a task that yields forever while letting normal
/// calls with multiple structured hops settle in one turn.
private let maxWavesPerTurn = 16

/// Maximum drain turns in `close` for tasks that ignore cancellation.
private let maxCloseTurns = 64

/// Task-local context binding a running task to its open library and call id.
internal enum CurrentContext {
  @TaskLocal static var runtime: Runtime?
  @TaskLocal static var callID: UInt64 = 0
}

internal func currentRuntimeOnTurnThread() -> Runtime? {
  guard let runtime = CurrentContext.runtime, runtime.shared.isOnTurnThread() else {
    return nil
  }
  return runtime
}

/// Copies the bytes of an event `exact_view` delivered in `exact_turn`. On native hosts the bytes
/// are inline in `view.bytes.data`; on WebAssembly `carrier.mjs` sets `data == nil` and serves
/// them via the imported `exact.read` function.
internal func readEventViewBytes(_ view: exact_view) -> [UInt8]? {
  let len = view.bytes.length
  if len == 0 { return [] }
  if let ptr = view.bytes.data {
    return Array(UnsafeBufferPointer(start: ptr, count: len))
  }
  if exactIsWasm {
    var out = [UInt8](repeating: 0, count: len)
    let ok = out.withUnsafeMutableBufferPointer { buf in
      guard let base = buf.baseAddress else { return false }
      return exactWasmRead(handle: view.handle, from: 0, length: len, into: base)
    }
    return ok ? out : nil
  }
  return nil
}

/// Maximum records emitted per batch before continuing in the next turn with `EXACT_AGAIN`.
private let maxRecordsPerBatch = 4_096

/// An outgoing answer, failure, table handoff, HTTP send, or host service op waiting for a batch.
internal struct WorkItem {
  enum Payload {
    case record([Value])
    case answerTable(SlabBox)
    case answerHandle(UInt64, Kept?, ExactHoldBox?)
    case platformMain(PendingMainClosure)
    case httpOpen(fields: [Value], bodyBytes: [UInt8]?)
    case packageOp(
      kind: UInt8, id: UInt64, package: String, name: String, args: Value, views: [[UInt8]])
    case streamEmitView(SlabBox, isBytes: Bool)
    case streamEmitHandle(UInt64, ExactHoldBox?, isBytes: Bool)
  }

  let call: UInt64
  let request: UInt64?
  var payload: Payload
  let body: [UInt8]?
  let viewIndex: Int?
}

private enum OutView {
  case body([UInt8])
  case ownedTable(SlabBox)
}

/// O(1) amortized FIFO deque with front push-back for batch overflow.
internal struct WorkQueue {
  private var front: [WorkItem] = []
  private var back: [WorkItem] = []
  private var backHead = 0

  mutating func pushBack(_ item: WorkItem) {
    back.append(item)
  }

  mutating func pushFront(_ item: WorkItem) {
    front.append(item)
  }

  mutating func popFront() -> WorkItem? {
    if let item = front.popLast() {
      return item
    }
    guard backHead < back.count else { return nil }
    let item = back[backHead]
    backHead += 1
    if backHead == back.count {
      back.removeAll(keepingCapacity: true)
      backHead = 0
    } else if backHead > 64 && backHead * 2 >= back.count {
      back.removeFirst(backHead)
      backHead = 0
    }
    return item
  }

  mutating func removeAll(where shouldRemove: (WorkItem) -> Bool) {
    front.removeAll(where: shouldRemove)
    if backHead > 0 {
      back.removeFirst(backHead)
      backHead = 0
    }
    back.removeAll(where: shouldRemove)
  }

  mutating func removeAll() {
    front.removeAll()
    back.removeAll()
    backHead = 0
  }
}

/// Pins C buffers returned from `exact_turn` until `exact_release` or `exact_close`.
private final class OutBuffer {
  private var recordsData: UnsafeMutablePointer<UInt8>?
  private var recordsCapacity = 0
  private var viewsData: UnsafeMutablePointer<exact_view>?
  private var viewsCapacity = 0
  private var bodies: [UnsafeMutableBufferPointer<UInt8>] = []
  private var wasmOwnedTables: [SlabBox] = []

  deinit {
    freeAll()
  }

  func prepare(records: [UInt8], views inputViews: [OutView]) -> exact_batch {
    releaseBodies()

    if records.count > recordsCapacity {
      recordsData?.deallocate()
      let newCap = max(records.count, 256)
      recordsData = UnsafeMutablePointer<UInt8>.allocate(capacity: newCap)
      recordsCapacity = newCap
    }
    if !records.isEmpty, let dest = recordsData {
      records.withUnsafeBytes { src in
        if let base = src.baseAddress {
          UnsafeMutableRawPointer(dest).copyMemory(from: base, byteCount: records.count)
        }
      }
    }

    if inputViews.count > viewsCapacity {
      viewsData?.deallocate()
      let newCap = max(inputViews.count, 8)
      viewsData = UnsafeMutablePointer<exact_view>.allocate(capacity: newCap)
      viewsCapacity = newCap
    }

    if !inputViews.isEmpty, let viewsPtr = viewsData {
      bodies.reserveCapacity(inputViews.count)
      for (index, item) in inputViews.enumerated() {
        switch item {
        case .body(let body):
          if body.isEmpty {
            viewsPtr[index] = exact_view(handle: 0, bytes: exact_bytes(data: nil, length: 0))
          } else {
            let buf = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: body.count)
            _ = buf.initialize(from: body)
            bodies.append(buf)
            viewsPtr[index] = exact_view(
              handle: 0,
              bytes: exact_bytes(data: UnsafePointer(buf.baseAddress), length: body.count)
            )
          }
        case .ownedTable(let box):
          if exactIsWasm {
            wasmOwnedTables.append(box)
            viewsPtr[index] = exact_view(
              handle: 0,
              bytes: exact_bytes(data: box.data, length: box.length)
            )
          } else {
            let handle = UInt64(UInt(bitPattern: Unmanaged.passRetained(box).toOpaque()))
            viewsPtr[index] = exact_view(
              handle: handle,
              bytes: exact_bytes(data: box.data, length: box.length)
            )
          }
        }
      }
    }

    return exact_batch(
      records: exact_bytes(
        data: records.isEmpty ? nil : UnsafePointer(recordsData),
        length: records.count
      ),
      views: inputViews.isEmpty ? nil : UnsafePointer(viewsData),
      view_count: inputViews.count
    )
  }

  func release() {
    releaseBodies()
    // Shrink huge buffers so a single multi-megabyte batch does not stay resident.
    if recordsCapacity > 65_536 {
      recordsData?.deallocate()
      recordsData = nil
      recordsCapacity = 0
    }
    if viewsCapacity > 64 {
      viewsData?.deallocate()
      viewsData = nil
      viewsCapacity = 0
    }
  }

  func freeAll() {
    releaseBodies()
    recordsData?.deallocate()
    recordsData = nil
    recordsCapacity = 0
    viewsData?.deallocate()
    viewsData = nil
    viewsCapacity = 0
  }

  private func releaseBodies() {
    for body in bodies {
      body.deallocate()
    }
    bodies.removeAll(keepingCapacity: true)
    wasmOwnedTables.removeAll(keepingCapacity: true)
  }
}

internal struct SpawnBox: @unchecked Sendable {
  let run: () async -> Void
}

/// Safe wrapper for passing `any App` into call tasks that strictly execute on the single turn
/// thread owned by this library's executor.
internal struct AppBox: @unchecked Sendable {
  let app: any App
}

private struct KeepEntry {
  let bytes: exact_bytes
  var waiters: [Waiter<Kept>]
}

/// Turn-thread runtime state of one open library.
internal final class Runtime: @unchecked Sendable {
  let shared: SharedState
  let executor: ExecutorDriver
  var serialActor: TurnActor?

  var turn: UInt64 = 0
  var afterFailure = false
  var lastTurnJobCount = 0
  var reopenRequested = false
  var turnFailed = false

  fileprivate var calls: [UInt64: Task<Void, Never>] = [:]
  fileprivate var spawned: [UInt64: Task<Void, Never>] = [:]
  fileprivate var nextSpawned: UInt64 = 0
  internal var work = WorkQueue()
  fileprivate var keeps: [UInt64] = []
  internal var nextRequest: UInt64 = 0
  fileprivate var keeping: [UInt64: KeepEntry] = [:]
  fileprivate var threads: [TrackedThread] = []
  internal var blockingPool: BlockingPool?
  var hasClock = false
  var wallSecs: UInt64 = 0
  var wallNanos: UInt32 = 0
  var monoSecs: UInt64 = 0
  var monoNanos: UInt32 = 0
  var random = ChaChaRandom()
  internal var nextTimer: UInt64 = 0
  internal var timers: [UInt64: (call: UInt64, waiter: Waiter<Void>)] = [:]
  var lifeState: LifeState = .foreground
  internal var nextLifeSub: UInt64 = 0
  internal var lifeSubs: [UInt64: LifeSubState] = [:]
  internal var watchers: [UInt64: WatchState] = [:]
  internal var serviceReplies: [UInt64: (call: UInt64, slot: ServiceSlot)] = [:]
  internal var net = NetState()
  internal var nextPkgSub: UInt64 = 0
  internal var pkgSubs: [UInt64: PackageSubState] = [:]
  internal var streams: [UInt64: any AnyStreamSource] = [:]

  var opening: UInt64 {
    shared.host.opening
  }

  init(host: exact_host, forceSerial: Bool = false) {
    let shared = SharedState(host: host)
    let driver = ExecutorDriver(shared: shared, forceSerial: forceSerial)
    self.shared = shared
    self.executor = driver
    if let serial = driver.serialExec {
      self.serialActor = TurnActor(executor: serial, runtime: self)
    }
  }

  func requestReopen() {
    reopenRequested = true
  }

  func registerThread(_ tracked: TrackedThread) {
    threads.append(tracked)
  }

  func reapFinishedThreads() {
    var index = 0
    while index < threads.count {
      if threads[index].isFinished {
        let tracked = threads.remove(at: index)
        if let handle = tracked.handle {
          exactJoinThread(handle)
        }
      } else {
        index += 1
      }
    }
  }

  func joinAllThreads() {
    let all = threads
    threads.removeAll()
    for tracked in all {
      if let handle = tracked.handle {
        exactJoinThread(handle)
      }
    }
    if let pool = blockingPool {
      blockingPool = nil
      pool.shutdown()
    }
  }

  func keep(handle: UInt64, bytes: exact_bytes) async throws -> Kept {
    let waiter = Waiter<Kept>()
    if keeping[handle] != nil {
      keeping[handle]?.waiters.append(waiter)
    } else {
      if exactIsWasm && keeps.count >= maxRecordsPerBatch / 2 {
        throw ExactError.code(
          "E_MEMORY", "WebAssembly memory limit: Exact cannot keep another table")
      }
      keeps.append(handle)
      keeping[handle] = KeepEntry(bytes: bytes, waiters: [waiter])
    }
    return try await waiter.wait()
  }

  fileprivate func refuse(
    call: UInt64,
    request: UInt64?,
    code: String = "E_TOO_LARGE",
    why: String = "it is larger than Exact takes from a library at once"
  ) {
    if let request {
      let err = ExactError.code(code, why)
      if let stream = net.httpStreams.removeValue(forKey: request) {
        stream.fail(HTTP.Error(kind: .invalidInput, code: code, message: why))
      } else if let entry = serviceReplies.removeValue(forKey: request) {
        entry.slot.fail(err)
      }
    } else {
      work.pushFront(
        WorkItem(
          call: call,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(call)),
            .text(code),
            .text(why),
          ]),
          body: nil,
          viewIndex: nil
        )
      )
    }
  }

  func startSpawned(_ body: @escaping () async -> Void) {
    nextSpawned += 1
    let sid = nextSpawned
    let runtime = self
    let driver = self.executor
    let box = SpawnBox(run: body)
    let task: Task<Void, Never>
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = driver.taskExecutor
    {
      task = CurrentContext.$runtime.withValue(runtime) {
        CurrentContext.$callID.withValue(UInt64(EXACT_SESSION)) {
          Task(executorPreference: taskExec) {
            _ = driver
            await runtime.runSpawned(sid: sid, box: box)
          }
        }
      }
    } else {
      let actor = runtime.serialActor!
      task = actor.assumeIsolated { $0.startSpawnedTask(sid: sid, box: box) }
    }
    spawned[sid] = task
  }

  internal func runSpawned(sid: UInt64, box: SpawnBox) async {
    defer { spawned.removeValue(forKey: sid) }
    guard !Task.isCancelled else { return }
    await box.run()
  }

  fileprivate func startCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) {
    let runtime = self
    let driver = self.executor
    let task: Task<Void, Never>
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = driver.taskExecutor
    {
      task = CurrentContext.$runtime.withValue(runtime) {
        CurrentContext.$callID.withValue(id) {
          Task(executorPreference: taskExec) {
            _ = driver
            await runtime.runCall(
              id: id,
              app: app,
              source: source,
              args: args,
              tables: tables
            )
          }
        }
      }
    } else {
      let actor = runtime.serialActor!
      task = actor.assumeIsolated {
        $0.startCallTask(
          id: id,
          app: app,
          source: source,
          args: args,
          tables: tables
        )
      }
    }
    calls[id] = task
  }

  internal func recordCallResult(id: UInt64, value: Value) {
    if case .streamDone = value {
      return
    }
    let payload: WorkItem.Payload
    switch value {
    case .table(let bytes):
      payload = .answerTable(SlabBox(copying: bytes))
    case .slabBox(let box):
      payload = .answerTable(box)
    case .tableHandle(let handle):
      payload = .answerHandle(handle, nil, nil)
    case .keptTable(let kept):
      payload = .answerHandle(kept.handle, kept, nil)
    case .exactHold(let hold):
      payload = .answerHandle(hold.handle, nil, hold)
    default:
      payload = .record([
        .number(Double(EXACT_ANSWER)),
        .number(Double(id)),
        value,
      ])
    }
    work.pushBack(
      WorkItem(
        call: id,
        request: nil,
        payload: payload,
        body: nil,
        viewIndex: nil
      )
    )
  }

  internal func recordCallFailure(id: UInt64, error: Error) {
    if let stream = streams.removeValue(forKey: id) {
      stream.closeFromHost()
    }
    if let err = error as? any ExactFailError {
      work.pushBack(
        WorkItem(
          call: id,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(id)),
            .text(err.exactCode),
            .text(err.exactMessage),
          ]),
          body: nil,
          viewIndex: nil
        )
      )
    } else if error is CancellationError {
      work.pushBack(
        WorkItem(
          call: id,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(id)),
            .text("E_CANCELLED"),
            .text("the call was cancelled"),
          ]),
          body: nil,
          viewIndex: nil
        )
      )
    } else {
      turnFailed = true
    }
  }

  internal func runCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) async {
    defer {
      calls.removeValue(forKey: id)
    }
    guard calls[id] != nil && !Task.isCancelled else { return }
    do {
      let value = try await app.app.call(source: source, args: args, tables: tables)
      guard calls[id] != nil else { return }
      recordCallResult(id: id, value: value)
    } catch {
      guard calls[id] != nil else { return }
      recordCallFailure(id: id, error: error)
    }
  }

  fileprivate func dropCall(id: UInt64) {
    let task = calls.removeValue(forKey: id)
    work.removeAll { $0.call == id }

    let dropErr = ExactError.code("E_CANCELLED", "the call was dropped")
    for (tid, entry) in timers where entry.call == id {
      timers.removeValue(forKey: tid)
      entry.waiter.resolve(.failure(dropErr))
      emitTimerClear(tid)
    }
    for (req, entry) in serviceReplies where entry.call == id {
      // Leave resource-acquiring slots in `serviceReplies` with their waiter marked failed so a
      // late host reply still triggers immediate OS cleanup (`LIFE_END_TASK`, `FILE_CLOSE_PICKED`
      // + `close(fd)`, or `FILE_WATCH_STOP`).
      switch entry.slot {
      case .lifeTask, .fileOpenPicked, .fileWatchStart:
        entry.slot.fail(dropErr)
      default:
        serviceReplies.removeValue(forKey: req)
        entry.slot.fail(dropErr)
      }
    }
    dropCallNet(id: id)
    dropCallPackages(id: id)
    if let source = streams.removeValue(forKey: id) {
      source.closeFromHost()
    }
    task?.cancel()
  }
}

/// One open library instance owned by Exact between `open` and `close`.
internal final class OpenSession {
  private let makeApp: (Bool) -> any App
  private var app: (any App)?
  private let runtime: Runtime
  private let outBuffer = OutBuffer()
  private var recordsScratch: [UInt8] = []

  init(host: exact_host, makeApp: @escaping (Bool) -> any App, forceSerial: Bool = false) {
    self.makeApp = makeApp
    self.runtime = Runtime(host: host, forceSerial: forceSerial)
  }

  func turn(events: UnsafePointer<exact_batch>, out: UnsafeMutablePointer<exact_batch>) -> Int32 {
    let tid = currentThreadID()
    runtime.shared.beginTurn(tid: tid)
    defer {
      // Invalidate this turn's RawTable handles before returning and before any later `close`.
      runtime.turn &+= 1
    }

    let batch = events.pointee
    let recordBytes =
      batch.records.length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: batch.records.data, count: batch.records.length)
    let views =
      batch.view_count == 0
      ? UnsafeBufferPointer<exact_view>(start: nil, count: 0)
      : UnsafeBufferPointer(start: batch.views, count: batch.view_count)

    guard case .list(let records) = Value.decode(recordBytes) else {
      _ = runtime.shared.endTurn()
      return 2
    }

    let allowSync = records.count == 1
    for record in records {
      guard case .list(let fields) = record,
        hear(fields: fields, views: views, allowSync: allowSync)
      else {
        _ = runtime.shared.endTurn()
        return 2
      }
    }

    let ran = runtime.executor.drain(maxWaves: maxWavesPerTurn, shouldStop: { runtime.turnFailed })
    runtime.lastTurnJobCount = ran
    runtime.reapFinishedThreads()

    if runtime.turnFailed {
      _ = runtime.shared.endTurn()
      return 1
    }

    out.pointee = buildOutput()
    return 0
  }

  func release() {
    outBuffer.release()
  }

  func close() {
    outBuffer.freeAll()
    runtime.shared.beginClosing()

    // Cancel every running call and spawned task and fail all pending continuations.
    do {
      let activeCalls = runtime.calls
      runtime.calls.removeAll()
      for (_, task) in activeCalls {
        task.cancel()
      }
      let activeSpawned = runtime.spawned
      runtime.spawned.removeAll()
      for (_, task) in activeSpawned {
        task.cancel()
      }
    }

    let pendingKeeps = runtime.keeping
    runtime.keeping.removeAll()
    for (_, entry) in pendingKeeps {
      for waiter in entry.waiters {
        waiter.resolve(.failure(CancellationError()))
      }
    }
    for (_, entry) in runtime.timers { entry.waiter.resolve(.failure(CancellationError())) }
    runtime.timers.removeAll()
    for (_, sub) in runtime.lifeSubs { sub.waiters.finish(.success(nil)) }
    runtime.lifeSubs.removeAll()
    for (_, w) in runtime.watchers { w.waiters.finish(.success(nil)) }
    runtime.watchers.removeAll()
    for (_, entry) in runtime.serviceReplies { entry.slot.fail(CancellationError()) }
    runtime.serviceReplies.removeAll()
    runtime.clearNetOnClose()
    runtime.clearPackagesOnClose()
    for (_, src) in runtime.streams { src.closeFromHost() }
    runtime.streams.removeAll()
    runtime.work.removeAll()
    runtime.keeps.removeAll()

    // Tell the app it is closing before draining so it can signal background threads and
    // cancel any stored continuations.
    app?.close()

    // Run cancelled tasks until they exit or a bounded number of turns elapses.
    for _ in 0..<maxCloseTurns {
      let batch = runtime.shared.takeQueuedJobs()
      if batch.isEmpty { break }
      runtime.executor.runBatch(batch)
    }

    // Drop `app` while `runtime.turn` is already invalidated so `deinit` cannot read a `RawTable`.
    CurrentContext.$runtime.withValue(runtime) {
      app = nil
    }

    // Wait for every thread spawned through `ExactApp.thread`, then wait until no thread holds
    // any `Kept` or auto-kept `Table` (draining continuations whose cleanup drops holds).
    runtime.joinAllThreads()
    runtime.shared.waitForAllHoldsReleased { batch in
      runtime.executor.runBatch(batch)
    }

    runtime.shared.markClosed()
    runtime.serialActor = nil
  }

  private func hear(
    fields: [Value], views: UnsafeBufferPointer<exact_view>, allowSync: Bool
  ) -> Bool {
    guard let first = fields.first, let kind = first.whole, let kindCode = Int32(exactly: kind)
    else { return false }
    switch kindCode {
    case Int32(EXACT_OPENED):
      guard fields.count == 2, let afterFailure = fields[1].bool else { return false }
      runtime.afterFailure = afterFailure
      app = CurrentContext.$runtime.withValue(runtime) {
        makeApp(afterFailure)
      }
      return true

    case Int32(EXACT_CALL):
      guard fields.count == 5,
        let id = fields[1].whole,
        let source = fields[2].text,
        case .list(let args) = fields[3],
        case .list(let places) = fields[4],
        let app
      else { return false }
      var tables: [RawTable] = []
      tables.reserveCapacity(places.count)
      for placeValue in places {
        guard let place = placeValue.whole, place < UInt64(views.count) else {
          return false
        }
        let view = views[Int(place)]
        tables.append(
          RawTable(
            opening: runtime.opening,
            turn: runtime.turn,
            handle: view.handle,
            bytes: view.bytes
          )
        )
      }
      if allowSync {
        do {
          let syncValue: Value? = try CurrentContext.$runtime.withValue(runtime) {
            try CurrentContext.$callID.withValue(id) {
              try app.callSync(source: source, args: args, tables: tables)
            }
          }
          if let value = syncValue {
            runtime.recordCallResult(id: id, value: value)
            return true
          }
        } catch {
          runtime.recordCallFailure(id: id, error: error)
          return true
        }
      }
      runtime.startCall(
        id: id,
        app: AppBox(app: app),
        source: source,
        args: args,
        tables: tables
      )
      return true

    case Int32(EXACT_DROPPED):
      guard fields.count == 2, let id = fields[1].whole else { return false }
      runtime.dropCall(id: id)
      return true

    case Int32(EXACT_KEPT):
      guard fields.count == 3,
        let handle = fields[1].whole,
        let ok = fields[2].bool
      else { return false }
      if let entry = runtime.keeping.removeValue(forKey: handle) {
        if ok {
          runtime.shared.addHolds(handle: handle, count: entry.waiters.count)
          for waiter in entry.waiters {
            let hold = Hold(shared: runtime.shared, handle: handle, bytes: entry.bytes)
            waiter.resolve(.success(Kept(hold: hold)))
          }
        } else {
          let error = ExactError.code("E_MEMORY", "Exact cannot keep another table")
          for waiter in entry.waiters {
            waiter.resolve(.failure(error))
          }
        }
        return true
      }
      if runtime.shared.consumeAutoKeepAck(handle: handle) {
        if !ok {
          runtime.turnFailed = true
        }
        return true
      }
      return false

    default:
      return runtime.hearService(kindCode: kindCode, fields: fields, views: views)
    }
  }

  /// Encodes outgoing work, chunking very long bursts with `EXACT_AGAIN` while placing no byte
  /// size limit on native answers, tables, or request bodies.
  private func buildOutput() -> exact_batch {
    recordsScratch.removeAll(keepingCapacity: true)
    recordsScratch.append(UInt8(EXACT_LIST))
    appendLittleEndian(UInt32(0), to: &recordsScratch)

    var count = 0
    var views: [OutView] = []

    if !runtime.keeps.isEmpty {
      let keeps = runtime.keeps
      runtime.keeps.removeAll(keepingCapacity: true)
      for handle in keeps {
        appendControlRecord(UInt8(EXACT_KEEP), handle: handle, to: &recordsScratch)
        count += 1
      }
    }

    // Drain deferred cleanups from task cancellation or `deinit` (any thread).
    let cleanups = runtime.shared.drainServiceCleanups()
    for subId in cleanups.lifeSubs {
      runtime.unsubscribeLifeOnTurnThread(subId)
    }
    for tid in cleanups.timers {
      runtime.clearTimerOnTurnThread(tid)
    }
    for taskId in cleanups.lifeTasks {
      runtime.endLifeTask(taskId)
    }
    for leaseId in cleanups.pickedLeases {
      runtime.emitClosePickedLease(leaseId)
    }
    for watchId in cleanups.watches {
      runtime.emitStopWatch(watchId)
    }
    let netCleanups = runtime.shared.drainNetAndPackageCleanups()
    for req in netCleanups.httpCancels {
      runtime.httpCancelOnTurnThread(req)
    }
    for upload in netCleanups.uploads {
      runtime.uploadClose(state: upload)
    }
    for sid in netCleanups.wsCloses {
      runtime.wsCloseOnTurnThread(sid)
    }
    for subId in netCleanups.transferSubs {
      runtime.unsubscribeTransferOnTurnThread(subId)
    }
    for subId in netCleanups.pkgSubs {
      runtime.unsubscribePackageOnTurnThread(subId)
    }
    runtime.drainStreamsAndRefreshes()

    var more = false
    var emittedWork = 0
    var viewsBytes = 0
    // A table that arrived must be kept in the same turn, so its record has a place before the work.
    let batchRecordCap =
      exactIsWasm
      ? max(count + 1, maxRecordsPerBatch - 64 - runtime.shared.arrivedTables())
      : maxRecordsPerBatch
    let wasmByteCap = 16_777_216 - 4_096
    while let item = runtime.work.popFront() {
      if emittedWork >= batchRecordCap || (exactIsWasm && count >= batchRecordCap) {
        runtime.work.pushFront(item)
        more = true
        break
      }
      let start = recordsScratch.count
      let viewsStart = views.count
      var addedViewBytes = 0
      switch item.payload {
      case .answerTable(let box):
        let place = views.count
        views.append(.ownedTable(box))
        addedViewBytes = box.length
        let fields: [Value] = [
          .number(Double(EXACT_ANSWER_VIEW)),
          .number(Double(item.call)),
          .number(Double(place)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)

      case .answerHandle(let handle, _, _):
        let fields: [Value] = [
          .number(Double(EXACT_ANSWER_HANDLE)),
          .number(Double(item.call)),
          .number(Double(handle)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)
      // Any `Kept` or `ExactHoldBox` attached to this item drops as `item` leaves scope.

      case .platformMain(let closure):
        guard let req = item.request else { continue }
        let place = views.count
        let closureBytes = closure.takeBytes()
        addedViewBytes = closureBytes.count
        views.append(.body(closureBytes))
        let fields: [Value] = [
          .number(Double(EXACT_PLATFORM_MAIN)),
          .number(Double(item.call)),
          .number(Double(req)),
          .number(Double(place)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)

      case .httpOpen(var fields, let bodyBytes):
        if let bodyBytes {
          let place = views.count
          fields[6] = .list([
            .number(Double(EXACT_HTTP_BODY_BYTES)),
            .number(Double(place)),
          ])
          if !Value.list(fields).tryEncode(into: &recordsScratch, depth: 1) {
            recordsScratch.removeSubrange(start..<recordsScratch.count)
            runtime.refuse(
              call: item.call,
              request: item.request,
              code: "E_TOO_DEEP",
              why: "value exceeds maximum nesting depth"
            )
            continue
          }
          addedViewBytes = bodyBytes.count
          views.append(.body(bodyBytes))
        } else {
          if !Value.list(fields).tryEncode(into: &recordsScratch, depth: 1) {
            recordsScratch.removeSubrange(start..<recordsScratch.count)
            runtime.refuse(
              call: item.call,
              request: item.request,
              code: "E_TOO_DEEP",
              why: "value exceeds maximum nesting depth"
            )
            continue
          }
        }

      case .packageOp(let kind, let opId, let pkg, let name, let args, let sideViews):
        let basePlace = views.count
        var places: [Value] = []
        places.reserveCapacity(sideViews.count)
        for i in 0..<sideViews.count {
          places.append(.number(Double(basePlace + i)))
        }
        let fields: [Value] = [
          .number(Double(kind)),
          .number(Double(item.call)),
          .number(Double(opId)),
          .text(pkg),
          .text(name),
          args,
          .list(places),
        ]
        if !Value.list(fields).tryEncode(into: &recordsScratch, depth: 1) {
          recordsScratch.removeSubrange(start..<recordsScratch.count)
          runtime.refuse(
            call: item.call,
            request: item.request,
            code: "E_TOO_DEEP",
            why: "value exceeds maximum nesting depth"
          )
          continue
        }
        for v in sideViews {
          addedViewBytes += v.count
          views.append(.body(v))
        }

      case .streamEmitView(let box, let isBytes):
        let place = views.count
        views.append(.ownedTable(box))
        addedViewBytes = box.length
        let fields: [Value] = [
          .number(Double(EXACT_STREAM_EMIT_VIEW)),
          .number(Double(item.call)),
          .number(Double(place)),
          .bool(isBytes),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)

      case .streamEmitHandle(let handle, _, let isBytes):
        let fields: [Value] = [
          .number(Double(EXACT_STREAM_EMIT_HANDLE)),
          .number(Double(item.call)),
          .number(Double(handle)),
          .bool(isBytes),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)

      case .record(var fields):
        if let viewIdx = item.viewIndex {
          fields[viewIdx] =
            item.body != nil ? .option(.number(Double(views.count))) : .option(nil)
        }
        if !Value.list(fields).tryEncode(into: &recordsScratch, depth: 1) {
          recordsScratch.removeSubrange(start..<recordsScratch.count)
          runtime.refuse(
            call: item.call,
            request: item.request,
            code: "E_TOO_DEEP",
            why: "value exceeds maximum nesting depth"
          )
          continue
        }
        if let body = item.body {
          addedViewBytes = body.count
          views.append(.body(body))
        }
      }

      if exactIsWasm && (recordsScratch.count + viewsBytes + addedViewBytes > wasmByteCap) {
        recordsScratch.removeSubrange(start..<recordsScratch.count)
        views.removeSubrange(viewsStart..<views.count)
        if emittedWork > 0 {
          runtime.work.pushFront(item)
          more = true
          break
        }
        runtime.refuse(
          call: item.call,
          request: item.request,
          code: "E_MEMORY",
          why: "WebAssembly batch exceeds 16 MiB"
        )
        continue
      }
      viewsBytes += addedViewBytes
      count += 1
      emittedWork += 1
    }

    // Finish the turn under a single lock: emit `EXACT_KEEP` for any incoming typed `Table<Row>`
    // still alive after this turn's work, emit `EXACT_RELEASE` for freed holds, and end the turn.
    // The carrier of a page takes 4,096 records in a turn. The last one can ask for another turn.
    let done = runtime.shared.finishTurn(
      records: exactIsWasm ? maxRecordsPerBatch - 1 - count : Int.max)
    for handle in done.autoKeeps {
      appendControlRecord(UInt8(EXACT_KEEP), handle: handle, to: &recordsScratch)
      count += 1
    }
    for handle in done.freed {
      appendControlRecord(UInt8(EXACT_RELEASE), handle: handle, to: &recordsScratch)
      count += 1
    }

    let reopen = !more && runtime.reopenRequested
    if more || done.hasMoreWork || reopen {
      let tag = reopen ? UInt8(EXACT_REOPEN) : UInt8(EXACT_AGAIN)
      appendControlRecord(tag, handle: nil, to: &recordsScratch)
      count += 1
    }

    var leCount = UInt32(count).littleEndian
    withUnsafeBytes(of: &leCount) { bytes in
      for i in 0..<4 {
        recordsScratch[1 + i] = bytes[i]
      }
    }

    return outBuffer.prepare(records: recordsScratch, views: views)
  }
}

private func appendControlRecord(_ kind: UInt8, handle: UInt64?, to out: inout [UInt8]) {
  var fields: [Value] = [.number(Double(kind))]
  if let handle {
    fields.append(.number(Double(handle)))
  }
  _ = Value.list(fields).tryEncode(into: &out, depth: 1)
}

internal let exactTurnCallback:
  @convention(c) (
    UnsafeMutableRawPointer?, UnsafePointer<exact_batch>?, UnsafeMutablePointer<exact_batch>?
  ) -> Int32 = { app, events, work in
    guard let app, let events, let work else { return 2 }
    let session = Unmanaged<OpenSession>.fromOpaque(app).takeUnretainedValue()
    return session.turn(events: events, out: work)
  }

internal let exactReleaseCallback: @convention(c) (UnsafeMutableRawPointer?) -> Void = { app in
  guard let app else { return }
  let session = Unmanaged<OpenSession>.fromOpaque(app).takeUnretainedValue()
  session.release()
}

internal let exactCloseCallback: @convention(c) (UnsafeMutableRawPointer?) -> Void = { app in
  guard let app else { return }
  let session = Unmanaged<OpenSession>.fromOpaque(app).takeRetainedValue()
  session.close()
}

internal let exactDropViewCallback: @convention(c) (UInt64) -> Void = { handle in
  guard handle != 0, let raw = UnsafeRawPointer(bitPattern: UInt(handle)) else { return }
  Unmanaged<SlabBox>.fromOpaque(raw).release()
}
