// Step 5a service runtime plumbing for `ExactApp`: timers, broadcast lifecycle subscriptions,
// secrets/hardware keys, files/picked leases/watchers, and background task dispatch (LLP 1279 step 5).

import CExactLibrary

internal enum ServiceSlot {
  case lifeTask(Waiter<LifeTaskInfo>)
  case secret(Waiter<ServiceDataReply>)
  case file(Waiter<ServiceDataReply>)
  case fileOpenPicked(Waiter<ServiceDataReply>)
  case fileWatchStart(Waiter<ServiceDataReply>)
  case bg(Waiter<Value>)
  case transfer(Waiter<Value>)
  case package(Waiter<PackageReplyData>)
  case platformMain(Waiter<Void>, (@Sendable () -> Void)?)

  func fail(_ error: any Error) {
    switch self {
    case .lifeTask(let w): w.resolve(.failure(error))
    case .secret(let w), .file(let w), .fileOpenPicked(let w), .fileWatchStart(let w):
      w.resolve(.failure(error))
    case .bg(let w), .transfer(let w): w.resolve(.failure(error))
    case .package(let w): w.resolve(.failure(error))
    case .platformMain(let w, let onCancel):
      onCancel?()
      w.resolve(.failure(error))
    }
  }
}

internal final class LifeSubState {
  var queue: [LifeEvent] = []
  var waiters = WaiterQueue<LifeEvent?>()
}

internal final class WatchState {
  var queue: [Files.Change] = []
  var waiters = WaiterQueue<Files.Change?>()
}

extension Runtime {
  func submitBlocking(_ job: @escaping @Sendable () -> Void) throws {
    let pool =
      blockingPool
      ?? {
        let created = BlockingPool()
        blockingPool = created
        return created
      }()
    try pool.submit(job)
  }

  func updateClock(
    wallSecs: UInt64, wallNanos: UInt32, monoSecs: UInt64, monoNanos: UInt32, entropy: [UInt32]
  ) {
    self.hasClock = true
    self.wallSecs = wallSecs
    self.wallNanos = wallNanos
    self.monoSecs = monoSecs
    self.monoNanos = monoNanos
    random.reseed(entropy)
  }

  func armTimer(seconds: UInt64, nanos: UInt32) -> (id: UInt64, waiter: Waiter<Void>) {
    let call = CurrentContext.callID
    nextTimer += 1
    let id = nextTimer
    let waiter = Waiter<Void>()
    timers[id] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: nil,
        payload: .record([
          .number(Double(EXACT_TIMER_SET)),
          .number(Double(call)),
          .number(Double(id)),
          .number(Double(seconds)),
          .number(Double(nanos)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
    return (id, waiter)
  }

  func clearTimerOnTurnThread(_ timerId: UInt64) {
    if timers.removeValue(forKey: timerId) != nil {
      emitTimerClear(timerId)
    }
  }

  func emitTimerClear(_ timerId: UInt64) {
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_TIMER_CLEAR)),
          .number(Double(timerId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  func sleep(seconds: UInt64, nanos: UInt32) async throws {
    let (id, waiter) = armTimer(seconds: seconds, nanos: nanos)
    let shared = self.shared
    try await waiter.wait {
      shared.scheduleTimerClear(id)
    }
  }

  func startChildTask(_ body: @escaping @Sendable () async -> Void) -> Task<Void, Never> {
    let runtime = self
    let driver = self.executor
    let callID = CurrentContext.callID
    let box = SpawnBox(run: body)
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = driver.taskExecutor
    {
      return CurrentContext.$runtime.withValue(runtime) {
        CurrentContext.$callID.withValue(callID) {
          Task(executorPreference: taskExec) {
            _ = driver
            await box.run()
          }
        }
      }
    } else {
      let actor = runtime.serialActor!
      return actor.assumeIsolated { $0.startChildTask(callID: callID, box: box) }
    }
  }

  func subscribeLife() -> UInt64 {
    nextLifeSub += 1
    let id = nextLifeSub
    lifeSubs[id] = LifeSubState()
    return id
  }

  func unsubscribeLifeOnTurnThread(_ subId: UInt64) {
    if let sub = lifeSubs.removeValue(forKey: subId) {
      sub.waiters.finish(.success(nil))
    }
  }

  func nextLifeEvent(subId: UInt64) async -> LifeEvent? {
    guard let sub = lifeSubs[subId] else { return nil }
    if !sub.queue.isEmpty {
      return sub.queue.removeFirst()
    }
    let waiter = sub.waiters.add()
    do {
      return try await waiter.wait()
    } catch {
      return nil
    }
  }

  func beginLifeTask(name: String) async throws -> LifeTaskInfo {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<LifeTaskInfo>()
    serviceReplies[number] = (call: call, slot: .lifeTask(waiter))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_LIFE_BEGIN_TASK)),
          .number(Double(call)),
          .number(Double(number)),
          .text(name),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  func endLifeTask(_ taskId: UInt64) {
    guard taskId != 0 else { return }
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_LIFE_END_TASK)),
          .number(Double(taskId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  func secretOp(action: UInt8, key: String, data: [UInt8]?, options: Value) async throws
    -> ServiceDataReply
  {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<ServiceDataReply>()
    serviceReplies[number] = (call: call, slot: .secret(waiter))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_SECRET)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(key),
          .option(nil),
          options,
        ]),
        body: data,
        viewIndex: 5
      )
    )
    return try await waiter.wait()
  }

  func fileOp(action: UInt8, arg: String, data: [UInt8]?, extra: Value) async throws
    -> ServiceDataReply
  {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<ServiceDataReply>()
    let slot: ServiceSlot
    if action == UInt8(EXACT_FILE_OPEN_PICKED) {
      slot = .fileOpenPicked(waiter)
    } else if action == UInt8(EXACT_FILE_WATCH_START) {
      slot = .fileWatchStart(waiter)
    } else {
      slot = .file(waiter)
    }
    serviceReplies[number] = (call: call, slot: slot)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_FILE)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(arg),
          .option(nil),
          extra,
        ]),
        body: data,
        viewIndex: 5
      )
    )
    return try await waiter.wait()
  }

  func emitClosePickedLease(_ leaseId: UInt64) {
    guard leaseId != 0 else { return }
    nextRequest += 1
    let number = nextRequest
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: number,
        payload: .record([
          .number(Double(EXACT_FILE)),
          .number(Double(EXACT_SESSION)),
          .number(Double(number)),
          .number(Double(EXACT_FILE_CLOSE_PICKED)),
          .text(""),
          .option(nil),
          .number(Double(leaseId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  func registerWatch(_ watchId: UInt64) {
    if watchers[watchId] == nil {
      watchers[watchId] = WatchState()
    }
  }

  func nextWatchChange(_ watchId: UInt64) async -> Files.Change? {
    guard let state = watchers[watchId] else { return nil }
    if !state.queue.isEmpty {
      return state.queue.removeFirst()
    }
    let waiter = state.waiters.add()
    do {
      return try await waiter.wait()
    } catch {
      return nil
    }
  }

  func emitStopWatch(_ watchId: UInt64) {
    guard watchId != 0 else { return }
    if let state = watchers.removeValue(forKey: watchId) {
      state.waiters.finish(.success(nil))
    }
    nextRequest += 1
    let number = nextRequest
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: number,
        payload: .record([
          .number(Double(EXACT_FILE)),
          .number(Double(EXACT_SESSION)),
          .number(Double(number)),
          .number(Double(EXACT_FILE_WATCH_STOP)),
          .text(""),
          .option(nil),
          .number(Double(watchId)),
        ]),
        body: nil,
        viewIndex: nil
      )
    )
  }

  func bgOp(action: UInt8, taskId: String, extra: Value) async throws -> Value {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<Value>()
    serviceReplies[number] = (call: call, slot: .bg(waiter))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_BG)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(taskId),
          extra,
        ]),
        body: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  func platformMain(
    _ closure: PendingMainClosure,
    onCancel: (@Sendable () -> Void)? = nil
  ) async throws {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<Void>()
    serviceReplies[number] = (call: call, slot: .platformMain(waiter, onCancel))
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .platformMain(closure),
        body: nil,
        viewIndex: nil
      )
    )
    try await waiter.wait(onCancel: onCancel)
  }

  func hearService(kindCode: Int32, fields: [Value], views: UnsafeBufferPointer<exact_view>) -> Bool
  {
    switch kindCode {
    case Int32(EXACT_CLOCK):
      guard fields.count == 6,
        let ws = fields[1].whole,
        let wn = fields[2].whole,
        let ms = fields[3].whole,
        let mn = fields[4].whole,
        case .list(let words) = fields[5],
        words.count == 8
      else { return false }
      var entropy: [UInt32] = []
      entropy.reserveCapacity(8)
      for w in words {
        guard let v = w.whole else { return false }
        entropy.append(UInt32(truncatingIfNeeded: v))
      }
      updateClock(
        wallSecs: ws, wallNanos: UInt32(truncatingIfNeeded: wn),
        monoSecs: ms, monoNanos: UInt32(truncatingIfNeeded: mn),
        entropy: entropy
      )
      return true

    case Int32(EXACT_TIMER_FIRED):
      guard fields.count == 2, let tid = fields[1].whole else { return false }
      if let entry = timers.removeValue(forKey: tid) {
        entry.waiter.resolve(.success(()))
      }
      return true

    case Int32(EXACT_LIFE):
      guard fields.count == 3,
        let kind = fields[1].whole,
        let taskId = fields[2].whole
      else { return false }
      let ev: LifeEvent?
      switch Int32(kind) {
      case Int32(EXACT_LIFE_FOREGROUND):
        lifeState = .foreground
        ev = .foreground
      case Int32(EXACT_LIFE_BACKGROUND):
        lifeState = .background
        ev = .background
      case Int32(EXACT_LIFE_MEMORY_WARNING):
        ev = .memoryWarning
      case Int32(EXACT_LIFE_TASK_EXPIRING):
        ev = .taskExpiring(taskId)
      default:
        ev = nil
      }
      if let ev {
        for sub in lifeSubs.values where !sub.waiters.give(ev) {
          sub.queue.append(ev)
        }
      }
      return true

    case Int32(EXACT_LIFE_TASK_RESULT):
      guard fields.count == 7,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let taskId = fields[3].whole,
        let code = fields[5].text,
        let msg = fields[6].text
      else { return false }
      let rem: UInt64? = {
        if case .option(let inner) = fields[4] { return inner?.whole }
        return nil
      }()
      if let entry = serviceReplies.removeValue(forKey: req) {
        switch entry.slot {
        case .lifeTask(let waiter):
          if ok {
            if !waiter.resolve(.success(LifeTaskInfo(id: taskId, remainingMs: rem))) {
              if taskId != 0 {
                endLifeTask(taskId)
              }
            }
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_SECRET_RESULT):
      guard fields.count == 7,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[5].text,
        let msg = fields[6].text
      else { return false }
      var bytes: [UInt8]? = nil
      if case .option(let somePlace) = fields[3], let place = somePlace?.whole {
        guard place < UInt64(views.count),
          let data = readEventViewBytes(views[Int(place)])
        else { return false }
        bytes = data
      }
      if let entry = serviceReplies.removeValue(forKey: req) {
        switch entry.slot {
        case .secret(let waiter):
          let res: Result<ServiceDataReply, any Error> =
            ok
            ? .success(ServiceDataReply(data: bytes, meta: fields[4]))
            : .failure(ExactError.code(code, msg))
          waiter.resolve(res)
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_FILE_RESULT):
      guard fields.count == 7,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[5].text,
        let msg = fields[6].text
      else { return false }
      var bytes: [UInt8]? = nil
      if case .option(let somePlace) = fields[3], let place = somePlace?.whole {
        guard place < UInt64(views.count),
          let data = readEventViewBytes(views[Int(place)])
        else { return false }
        bytes = data
      }
      if let entry = serviceReplies.removeValue(forKey: req) {
        let meta = fields[4]
        switch entry.slot {
        case .file(let waiter):
          let res: Result<ServiceDataReply, any Error> =
            ok
            ? .success(ServiceDataReply(data: bytes, meta: meta))
            : .failure(ExactError.code(code, msg))
          waiter.resolve(res)
        case .fileOpenPicked(let waiter):
          if ok {
            if !waiter.resolve(.success(ServiceDataReply(data: bytes, meta: meta))) {
              if case .list(let items) = meta {
                if let leaseId = items.first?.whole, leaseId != 0 {
                  emitClosePickedLease(leaseId)
                }
                if items.count >= 3, case .option(let inner) = items[2],
                  let fdNum = inner?.number, fdNum >= 0
                {
                  let fd = Int32(fdNum)
                  exactCloseFd(fd)
                }
              }
            }
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        case .fileWatchStart(let waiter):
          if ok {
            let watchId = meta.whole ?? 0
            // Register BEFORE resolving and BEFORE any later FILE_CHANGED in the same batch.
            if watchId != 0 {
              registerWatch(watchId)
            }
            if !waiter.resolve(.success(ServiceDataReply(data: bytes, meta: meta))) {
              if watchId != 0 {
                emitStopWatch(watchId)
              }
            }
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_FILE_CHANGED):
      guard fields.count == 4,
        let watchId = fields[1].whole,
        let kindRaw = fields[2].whole,
        let path = fields[3].text
      else { return false }
      if let kind = Files.ChangeKind(wire: UInt8(truncatingIfNeeded: kindRaw)),
        let state = watchers[watchId]
      {
        let change = Files.Change(kind: kind, path: path)
        if !state.waiters.give(change) { state.queue.append(change) }
      }
      return true

    case Int32(EXACT_BG_RESULT):
      guard fields.count == 6,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[4].text,
        let msg = fields[5].text
      else { return false }
      if let entry = serviceReplies.removeValue(forKey: req) {
        switch entry.slot {
        case .bg(let waiter):
          if ok {
            waiter.resolve(.success(fields[3]))
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_PLATFORM_MAIN_RESULT):
      guard fields.count == 5,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[3].text,
        let msg = fields[4].text
      else { return false }
      if let entry = serviceReplies.removeValue(forKey: req) {
        switch entry.slot {
        case .platformMain(let waiter, _):
          if ok {
            waiter.resolve(.success(()))
          } else {
            waiter.resolve(.failure(ExactError.code(code, msg)))
          }
        default:
          entry.slot.fail(ExactError.code("E_PROTOCOL", "mismatched service reply"))
        }
      }
      return true

    case Int32(EXACT_PACKAGE_RESULT):
      return hearPackageResult(fields: fields, views: views)

    case Int32(EXACT_PACKAGE_EVENT):
      return hearPackageEvent(fields: fields, views: views)

    case Int32(EXACT_STREAM_DEMAND):
      guard fields.count == 3,
        let call = fields[1].whole,
        let creditsRaw = fields[2].whole,
        let credits = UInt32(exactly: creditsRaw)
      else { return false }
      if let source = streams[call] {
        source.grantDemand(credits)
      }
      return true

    default:
      return hearNet(kindCode: kindCode, fields: fields, views: views)
    }
  }
}
