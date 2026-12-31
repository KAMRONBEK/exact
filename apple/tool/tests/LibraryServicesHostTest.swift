// Swift host lifecycle, teardown, zero-deadlock, and concurrency tests for
// `apple/native-views/LibraryServices.swift` (`LLP 1279 step 5`, `P12`).

import Foundation
import LocalAuthentication

// Stubs required by `LibraryServices.swift` when compiled standalone.
func exactLibraryAppGroupId() -> String? { nil }
func exactLibraryBackgroundOp(
  _: AnyObject?, _: UInt8, _: String, _: String, _: String, _: Int64, _: Bool, _: Bool
) -> String? { nil }

private func check(_ cond: Bool, _ msg: String) {
  if !cond {
    fputs("FAIL: \(msg)\n", stderr)
    exit(1)
  }
}

private final class AtomicBox: @unchecked Sendable {
  private let lock = NSLock()
  var ok = false
  var msg = ""
  var count = 0
  let sem = DispatchSemaphore(value: 0)

  func finish(ok: Bool, msg: String) {
    lock.withLock {
      self.ok = ok
      self.msg = msg
      self.count += 1
    }
    sem.signal()
  }
}

private let pickDoneCb: PickContinuation.Done = { ctx, ok, ptr, len in
  guard let ctx else { return }
  let box = Unmanaged<AtomicBox>.fromOpaque(ctx).takeUnretainedValue()
  let text =
    (ptr != nil && len > 0)
    ? String(decoding: UnsafeBufferPointer(start: ptr!, count: len), as: UTF8.self)
    : ""
  box.finish(ok: ok, msg: text)
}

private final class ExpireLog: @unchecked Sendable {
  private let lock = NSLock()
  var fires: [(Bool, UInt64)] = []
  func record(_ fired: Bool, _ taskId: UInt64) { lock.withLock { fires.append((fired, taskId)) } }
}

private let expireCb: ExpireBox.Callback = { ctx, fired, taskId in
  guard let ctx else { return }
  Unmanaged<ExpireLog>.fromOpaque(ctx).takeUnretainedValue().record(fired, taskId)
}

@main
struct LibraryServicesHostTest {
  static func main() {
    testExpireBoxOwnership()
    testExactBgCancelConcurrency()
    testHostTeardownAndScopedCancellation()
    testRunOnMainAbortableNeverDeadlocksOnStop()
    testAttachLifePusherRacingWithStop()
    testIosBackgroundTaskWaitAndEarlyExpiration()
    testMacBackgroundOpRequestAndClosedGuard()
    testPlatformMainRunsOnMainAndDropsOnceOnCancel()
    testWatchBackgroundPlannerAndLifeDedup()
    print("LibraryServicesHostTest passed")
  }

  static func testExpireBoxOwnership() {
    let log = ExpireLog()
    let raw = Unmanaged.passUnretained(log).toOpaque()
    do {
      let b1 = ExpireBox(raw, expireCb)
      b1.fire(taskId: 42)
      b1.fire(taskId: 99)  // second fire is a no-op
    }
    do {
      let _ = ExpireBox(raw, expireCb)  // deinit without fire -> cb(raw, false, 0)
    }
    check(
      log.fires.count == 2 && log.fires[0] == (true, 42) && log.fires[1] == (false, 0),
      "ExpireBox fires mismatch: \(log.fires)"
    )
  }

  static func testPlatformMainRunsOnMainAndDropsOnceOnCancel() {
    final class Probe: @unchecked Sendable {
      let lock = NSLock()
      var invoked = 0
      var dropped = 0
      var sawMain = false
      var sawKind: UInt8 = 255
      var doneOk = false
      var doneCount = 0
      let sem = DispatchSemaphore(value: 0)
    }

    let invokeCb: MainClosureBox.Invoke = { ctx, kind, _, _, _, _ in
      guard let ctx else { return }
      let p = Unmanaged<Probe>.fromOpaque(ctx).takeUnretainedValue()
      p.lock.withLock {
        p.invoked += 1
        p.sawMain = Thread.isMainThread
        p.sawKind = kind
      }
    }
    let dropCb: MainClosureBox.DropFn = { ctx in
      guard let ctx else { return }
      let p = Unmanaged<Probe>.fromOpaque(ctx).takeUnretainedValue()
      p.lock.withLock { p.dropped += 1 }
    }
    let doneCb: MainClosureBox.Done = { ctx, ok, _, _ in
      guard let ctx else { return }
      let p = Unmanaged<Probe>.fromOpaque(ctx).takeUnretainedValue()
      p.lock.withLock {
        p.doneOk = ok
        p.doneCount += 1
      }
      p.sem.signal()
    }

    // 1. Live host runs closure on main thread and invokes done(true) once without dropping.
    let host = ExactLibraryServicesHost(presenter: nil)
    let p1 = Probe()
    let raw1 = Unmanaged.passUnretained(p1).toOpaque()
    let box1 = MainClosureBox(
      closureCtx: raw1, invoke: invokeCb, dropFn: dropCb, replyCtx: raw1, done: doneCb)
    DispatchQueue.global().async { host.runPlatformMain(box1) }
    // Pump main runloop briefly so DispatchQueue.main.async executes during the CLI test.
    let deadline = Date(timeIntervalSinceNow: 2.0)
    while p1.lock.withLock({ p1.doneCount == 0 }) && Date() < deadline {
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.005))
    }
    check(
      p1.lock.withLock {
        p1.invoked == 1 && p1.dropped == 0 && p1.sawMain && p1.doneOk && p1.doneCount == 1
      },
      "platformMain live run mismatch")
    check(p1.lock.withLock { p1.sawKind == 2 }, "expected macOS platform kind (2)")

    // 2. Closed host never runs closure and invokes dropFn + done(false) strictly once.
    host.stop()
    let p2 = Probe()
    let raw2 = Unmanaged.passUnretained(p2).toOpaque()
    let box2 = MainClosureBox(
      closureCtx: raw2, invoke: invokeCb, dropFn: dropCb, replyCtx: raw2, done: doneCb)
    host.runPlatformMain(box2)
    check(p2.sem.wait(timeout: .now() + 1.0) == .success, "closed platformMain did not reply")
    check(
      p2.lock.withLock { p2.invoked == 0 && p2.dropped == 1 && !p2.doneOk && p2.doneCount == 1 },
      "platformMain closed cancel mismatch")
  }

  static func testExactBgCancelConcurrency() {
    let group = DispatchGroup()
    let q = DispatchQueue.global(qos: .userInitiated)
    for _ in 0..<200 {
      let cancel = ExactBgCancel()
      group.enter()
      q.async {
        cancel.trigger()
        group.leave()
      }
      cancel.close()
      cancel.trigger()  // late trigger after close must be a safe no-op
      group.wait()
    }
    check(test_bg_cancel_uaf_count() == 0, "ExactBgCancel triggered after free")
    check(test_bg_cancel_double_free_count() == 0, "ExactBgCancel double-freed")
    check(test_bg_cancel_live_count() == 0, "ExactBgCancel leaked handles")
  }

  static func testHostTeardownAndScopedCancellation() {
    let host = ExactLibraryServicesHost(presenter: nil)
    let pusher = test_life_pusher_new()!
    host.attachLifePusher(pusher)

    // Scoped auth tracking across two openings.
    let c11 = host.makeTrackedAuthContext(opening: 1, request: 1, prompt: "One")
    let c12 = host.makeTrackedAuthContext(opening: 1, request: 2, prompt: "Two")
    let c21 = host.makeTrackedAuthContext(opening: 2, request: 1, prompt: "Other")
    check(c11?.localizedReason == "One", "prompt not applied to LAContext")
    check(c12 != nil && c21 != nil, "expected tracked contexts")
    host.cancelAuth(opening: 1, request: 1)
    host.cancelAuth(opening: 1, request: 0)

    // Scoped picker cancellation across two openings + session stop.
    let b1 = AtomicBox()
    let b2 = AtomicBox()
    let p1 = PickContinuation(Unmanaged.passUnretained(b1).toOpaque(), pickDoneCb)
    let p2 = PickContinuation(Unmanaged.passUnretained(b2).toOpaque(), pickDoneCb)
    host.startPick(
      opening: 1, request: 10, isDir: false, multiple: false, types: [], continuation: p1)
    host.startPick(
      opening: 2, request: 20, isDir: false, multiple: false, types: [], continuation: p2)

    host.cancelPick(opening: 1, request: 10)
    check(b1.sem.wait(timeout: .now() + .seconds(2)) == .success, "opening 1 picker did not cancel")
    check(!b1.ok && b1.msg.hasPrefix("E_CANCELLED:"), "unexpected b1 msg: \(b1.msg)")
    check(b2.count == 0, "cancelling opening 1 must not cancel opening 2 picker")

    // Start an activity on macOS so stop() ends it cleanly.
    let task = host.beginBackgroundTask(name: "flush") { _ in }
    check(task != nil, "beginBackgroundTask should succeed before stop")

    // Stop the session: cancels remaining opening 2 picker, frees lifePusher once, rejects new ops.
    host.stop()
    host.stop()  // idempotent
    check(
      b2.sem.wait(timeout: .now() + .seconds(2)) == .success, "stop did not cancel opening 2 picker"
    )
    check(!b2.ok && b2.msg.hasPrefix("E_CANCELLED:"), "unexpected b2 msg: \(b2.msg)")
    check(
      host.makeTrackedAuthContext(opening: 3, request: 1, prompt: nil) == nil,
      "closed host must refuse auth")
    check(
      host.beginBackgroundTask(name: "after-stop") { _ in } == nil, "closed host must refuse tasks")
    check(test_life_free_count() == 1, "lifePusher must be freed strictly once")
    check(test_life_uaf_count() == 0, "lifePusher used after free")
  }

  static func testRunOnMainAbortableNeverDeadlocksOnStop() {
    // We are ON the main thread and NOT pumping RunLoop.main.
    // A worker thread calling `runOnMainAbortable` would deadlock forever under `DispatchQueue.main.sync`,
    // whereas `runOnMainAbortable` must unblock promptly when the main thread calls `host.stop()`.
    let host = ExactLibraryServicesHost(presenter: nil)
    let started = DispatchSemaphore(value: 0)
    let finished = DispatchSemaphore(value: 0)
    let gotValue = AtomicBox()
    DispatchQueue.global(qos: .userInitiated).async {
      started.signal()
      let res = host.runOnMainAbortable { 42 }
      gotValue.finish(ok: res == nil, msg: "\(String(describing: res))")
      finished.signal()
    }
    check(started.wait(timeout: .now() + .seconds(2)) == .success, "worker did not start")
    // Brief yield so the worker enters `mainCond.wait()`, then main thread tears down without pumping main queue.
    Thread.sleep(forTimeInterval: 0.02)
    host.stop()
    check(
      finished.wait(timeout: .now() + .seconds(2)) == .success,
      "runOnMainAbortable deadlocked when main thread called stop()"
    )
    check(gotValue.ok, "aborted runOnMainAbortable must return nil, got \(gotValue.msg)")
  }

  static func testAttachLifePusherRacingWithStop() {
    let baseFreed = test_life_free_count()
    let baseUaf = test_life_uaf_count()
    let iters = 300
    let q = DispatchQueue.global(qos: .userInteractive)
    for i in 0..<iters {
      let host = ExactLibraryServicesHost(presenter: nil)
      let pusher = test_life_pusher_new()!
      let start = DispatchSemaphore(value: 0)
      let done = DispatchGroup()
      done.enter()
      q.async {
        start.wait()
        host.stop()
        done.leave()
      }
      start.signal()
      host.attachLifePusher(pusher)
      done.wait()
      // Do NOT call host.stop() a second time: a single stop() racing attachLifePusher must
      // guarantee the pusher is freed strictly once and no memory-pressure source remains.
      withExtendedLifetime(host) {
        let freedSoFar = test_life_free_count() - baseFreed
        check(
          freedSoFar == i + 1,
          "attachLifePusher vs single stop leaked pusher on iter \(i): freed \(freedSoFar), expected \(i + 1)"
        )
        check(
          !host.hasActiveMemorySource,
          "attachLifePusher vs stop kept an active DispatchSourceMemoryPressure on iter \(i)"
        )
      }
    }
    let freed = test_life_free_count() - baseFreed
    let uaf = test_life_uaf_count() - baseUaf
    check(freed == iters, "attachLifePusher vs stop leaked pushers: freed \(freed) of \(iters)")
    check(uaf == 0, "attachLifePusher vs stop had \(uaf) UAF/double-frees")
  }

  static func testIosBackgroundTaskWaitAndEarlyExpiration() {
    // 0. Check safe wait calculation against UIKit's ~5 s expiration window.
    check(
      abs(ExactLibraryServicesHost.safeExpirationWaitSeconds(remainingSeconds: 5.0) - 4.0) < 0.001,
      "expected 4.0 s grace wait for 5.0 s remaining"
    )
    check(
      abs(ExactLibraryServicesHost.safeExpirationWaitSeconds(remainingSeconds: 1.25) - 0.25)
        < 0.001,
      "expected 0.25 s grace wait for 1.25 s remaining"
    )
    check(
      abs(ExactLibraryServicesHost.safeExpirationWaitSeconds(remainingSeconds: 0.5) - 0.25) < 0.001,
      "expected 0.25 s grace wait for 0.5 s remaining"
    )
    check(
      abs(
        ExactLibraryServicesHost.safeExpirationWaitSeconds(
          remainingSeconds: Double.greatestFiniteMagnitude) - 4.0) < 0.001,
      "expected 4.0 s cap when backgroundTimeRemaining is unbounded"
    )
    check(
      ExactLibraryServicesHost.safeExpirationWaitSeconds(remainingSeconds: 0.0) == 0.0,
      "expected 0.0 s wait when remaining is 0"
    )

    // 1. Expiration waits for the app to call endBackgroundTask rather than ending at once.
    do {
      let host = ExactLibraryServicesHost(presenter: nil)
      let lock = NSLock()
      var endedIds: [Int] = []
      var savedHandler: (@Sendable () -> Void)? = nil
      let expiringSeen = DispatchSemaphore(value: 0)
      var expiredTaskId: UInt64 = 0
      let driver = IosBgDriver(
        begin: { _, handler in
          lock.withLock { savedHandler = handler }
          return (101, 29.5)
        },
        remainingSeconds: { 5.0 },
        end: { raw in lock.withLock { endedIds.append(raw) } }
      )
      let started = host.beginIosBackgroundTask(
        name: "flush",
        onExpiring: { tid in
          lock.withLock { expiredTaskId = tid }
          expiringSeen.signal()
        },
        driver: driver
      )
      check(started != nil && started!.remainingMs == 29_500, "beginIosBackgroundTask failed")
      let taskId = started!.taskId

      let handlerDone = DispatchSemaphore(value: 0)
      let t0 = Date()
      DispatchQueue.global(qos: .userInitiated).async {
        let h = lock.withLock { savedHandler }
        h?()
        handlerDone.signal()
      }
      check(expiringSeen.wait(timeout: .now() + .seconds(2)) == .success, "onExpiring not fired")
      check(lock.withLock { expiredTaskId } == taskId, "onExpiring got wrong taskId")
      // App takes 60 ms to flush: task must NOT have been ended immediately.
      Thread.sleep(forTimeInterval: 0.06)
      check(lock.withLock { endedIds.isEmpty }, "task ended immediately before app finished")

      host.endBackgroundTask(taskId)
      check(
        handlerDone.wait(timeout: .now() + .seconds(1)) == .success,
        "expirationHandler did not wake promptly after endBackgroundTask"
      )
      let elapsed = Date().timeIntervalSince(t0)
      check(elapsed < 1.0, "expirationHandler waited too long after app ended: \(elapsed)s")
      check(lock.withLock { endedIds } == [101], "expected system end([101]), got \(endedIds)")
      host.stop()
    }

    // 2. If the app never ends the task, expirationHandler waits the safe budget then ends it once.
    do {
      let host = ExactLibraryServicesHost(presenter: nil)
      let lock = NSLock()
      var endedIds: [Int] = []
      var savedHandler: (@Sendable () -> Void)? = nil
      let driver = IosBgDriver(
        begin: { _, handler in
          lock.withLock { savedHandler = handler }
          return (202, 1.25)
        },
        remainingSeconds: { 1.25 },  // safe wait = 0.25 s
        end: { raw in lock.withLock { endedIds.append(raw) } }
      )
      let started = host.beginIosBackgroundTask(name: "slow", onExpiring: { _ in }, driver: driver)
      check(started != nil, "beginIosBackgroundTask failed for timeout case")
      let t0 = Date()
      lock.withLock { savedHandler }?()
      let elapsed = Date().timeIntervalSince(t0)
      check(elapsed >= 0.20, "expirationHandler returned too early (\(elapsed)s < 0.20s)")
      check(elapsed < 1.5, "expirationHandler waited too long (\(elapsed)s)")
      check(lock.withLock { endedIds } == [202], "expected auto-end [202], got \(endedIds)")
      host.stop()
    }

    // 3. Pre-registration expiration race: expiration fires BEFORE begin returns rawId -> still ended!
    do {
      let host = ExactLibraryServicesHost(presenter: nil)
      let lock = NSLock()
      var endedIds: [Int] = []
      var expiredTaskId: UInt64 = 0
      let driver = IosBgDriver(
        begin: { _, handler in
          // Fire synchronously before returning rawId = 303!
          handler()
          return (303, 0.0)
        },
        remainingSeconds: { 0.0 },
        end: { raw in lock.withLock { endedIds.append(raw) } }
      )
      let started = host.beginIosBackgroundTask(
        name: "early-expire",
        onExpiring: { tid in lock.withLock { expiredTaskId = tid } },
        driver: driver
      )
      check(started != nil, "early-expire beginIosBackgroundTask returned nil")
      check(
        lock.withLock { expiredTaskId } == started!.taskId && expiredTaskId != 0,
        "wrong early taskId")
      check(lock.withLock { endedIds } == [303], "early-expired task 303 was leaked: \(endedIds)")
      // Subsequent endBackgroundTask must be a safe no-op (no double-end).
      host.endBackgroundTask(started!.taskId)
      check(lock.withLock { endedIds } == [303], "early-expired task 303 was double-ended")
      host.stop()
    }

    // 4. stop() while expirationHandler is waiting unblocks it immediately and ends rawId once.
    do {
      let host = ExactLibraryServicesHost(presenter: nil)
      let lock = NSLock()
      var endedIds: [Int] = []
      var savedHandler: (@Sendable () -> Void)? = nil
      let expiringSeen = DispatchSemaphore(value: 0)
      let driver = IosBgDriver(
        begin: { _, handler in
          lock.withLock { savedHandler = handler }
          return (404, 5.0)
        },
        remainingSeconds: { 5.0 },
        end: { raw in lock.withLock { endedIds.append(raw) } }
      )
      let started = host.beginIosBackgroundTask(
        name: "stop-race", onExpiring: { _ in expiringSeen.signal() }, driver: driver)
      check(started != nil, "beginIosBackgroundTask failed for stop-race")
      let handlerDone = DispatchSemaphore(value: 0)
      DispatchQueue.global(qos: .userInitiated).async {
        lock.withLock { savedHandler }?()
        handlerDone.signal()
      }
      check(expiringSeen.wait(timeout: .now() + .seconds(2)) == .success, "onExpiring not fired")
      Thread.sleep(forTimeInterval: 0.03)
      host.stop()
      check(
        handlerDone.wait(timeout: .now() + .seconds(1)) == .success,
        "stop() did not unblock waiting expirationHandler"
      )
      check(lock.withLock { endedIds } == [404], "expected single end([404]), got \(endedIds)")
    }
  }

  static func testMacBackgroundOpRequestAndClosedGuard() {
    let host = ExactLibraryServicesHost(presenter: nil)
    // Requesting an unregistered task with empty source must fail instead of scheduling "".
    let unregErr = host.macBackgroundOp(
      action: 2, taskId: "missing", source: "", earliestMs: 10_000, invoke: { _, _ in })
    check(unregErr != nil, "macBackgroundOp(request) on unregistered task must return an error")

    // Registering records the source so action=2 with empty source succeeds without clobbering.
    let regErr = host.macBackgroundOp(
      action: 1, taskId: "sync", source: "bg_sync", earliestMs: 60_000, invoke: { _, _ in })
    check(regErr == nil, "macBackgroundOp(register) failed: \(String(describing: regErr))")
    let reqErr = host.macBackgroundOp(
      action: 2, taskId: "sync", source: "", earliestMs: 10_000, invoke: { _, _ in })
    check(
      reqErr == nil,
      "macBackgroundOp(request) for registered task failed: \(String(describing: reqErr))")

    // Active macOS background runs receive a live ExactBgCancel that unregister/stop trigger
    // immediately without leaking handles.
    let beforeLive = test_bg_cancel_live_count()
    let beforeTriggers = test_bg_cancel_trigger_count()
    let started = DispatchSemaphore(value: 0)
    let release = DispatchSemaphore(value: 0)
    let finished = DispatchSemaphore(value: 0)
    var sawPtr = false
    DispatchQueue.global(qos: .userInitiated).async {
      _ = host.runTrackedMacBackground(taskId: "sync", source: "bg_sync") { _, cancel in
        sawPtr = cancel.pointer != nil
        started.signal()
        _ = release.wait(timeout: .now() + .seconds(2))
      }
      finished.signal()
    }
    check(started.wait(timeout: .now() + .seconds(2)) == .success, "tracked mac bg did not start")
    let unregOk = host.macBackgroundOp(
      action: 3, taskId: "sync", source: "", earliestMs: -1, invoke: { _, _ in })
    check(unregOk == nil, "macBackgroundOp(unregister) failed")
    check(
      test_bg_cancel_trigger_count() == beforeTriggers + 1,
      "unregister must trigger active macOS ExactBgCancel")
    release.signal()
    check(finished.wait(timeout: .now() + .seconds(2)) == .success, "tracked mac bg did not end")
    check(sawPtr, "tracked mac bg must pass live cancel pointer")
    check(test_bg_cancel_live_count() == beforeLive, "tracked mac bg leaked ExactBgCancel")

    let afterUnreg = host.macBackgroundOp(
      action: 2, taskId: "sync", source: "", earliestMs: 10_000, invoke: { _, _ in })
    check(afterUnreg != nil, "macBackgroundOp(request) after unregister must fail")

    // stop() cancels any in-flight macOS background run and refuses new ones.
    let beforeStopTriggers = test_bg_cancel_trigger_count()
    let started2 = DispatchSemaphore(value: 0)
    let release2 = DispatchSemaphore(value: 0)
    let finished2 = DispatchSemaphore(value: 0)
    DispatchQueue.global(qos: .userInitiated).async {
      _ = host.runTrackedMacBackground(taskId: "stop-sync", source: "bg_sync") { _, _ in
        started2.signal()
        _ = release2.wait(timeout: .now() + .seconds(2))
      }
      finished2.signal()
    }
    check(
      started2.wait(timeout: .now() + .seconds(2)) == .success, "second tracked bg did not start")
    host.stop()
    check(
      test_bg_cancel_trigger_count() == beforeStopTriggers + 1,
      "stop() must trigger active macOS ExactBgCancel")
    release2.signal()
    check(
      finished2.wait(timeout: .now() + .seconds(2)) == .success, "second tracked bg did not end")
    check(test_bg_cancel_uaf_count() == 0, "stop() triggered freed ExactBgCancel")
    check(test_bg_cancel_live_count() == beforeLive, "stop() leaked ExactBgCancel")
    let afterStop = host.macBackgroundOp(
      action: 1, taskId: "sync", source: "bg_sync", earliestMs: 60_000, invoke: { _, _ in })
    check(afterStop == "session closed", "macBackgroundOp after stop must return session closed")
  }

  static func testWatchBackgroundPlannerAndLifeDedup() {
    var planner = WatchBackgroundPlanner()

    // 1. Registering a later task must keep scheduling the earliest due task (B.7).
    let n1 = planner.register(taskId: "fast", source: "bgFast", intervalSec: 60, now: 1000)
    check(n1?.taskId == "fast" && n1?.fireEpoch == 1060, "expected fast at 1060, got \(String(describing: n1))")
    let n2 = planner.register(taskId: "slow", source: "bgSlow", intervalSec: 300, now: 1000)
    check(n2?.taskId == "fast" && n2?.fireEpoch == 1060, "registering slow must keep earliest fast at 1060")

    // 2. Wake at 1060 runs fast and reschedules fast for 1120 BEFORE returning (repeating!).
    let w1 = planner.handleWake(wokenTaskId: "fast", now: 1060)
    check(w1.sources == ["bgFast"], "expected [bgFast], got \(w1.sources)")
    check(w1.next?.taskId == "fast" && w1.next?.fireEpoch == 1120, "repeating fast must reschedule to 1120")

    // 3. Second wake at 1305: BOTH fast (1120) and slow (1300) are due -> runs BOTH and schedules next earliest (fast at 1365).
    let w2 = planner.handleWake(wokenTaskId: "fast", now: 1305)
    check(w2.sources == ["bgFast", "bgSlow"], "expected both due tasks, got \(w2.sources)")
    check(w2.next?.taskId == "fast" && w2.next?.fireEpoch == 1365, "expected next fast at 1365")

    // 4. One-shot request on slow for t=1320 overrides earliest without clobbering slow's repeating schedule (1605).
    let req = planner.request(taskId: "slow", sourceOverride: "", delaySec: 15, now: 1305)
    check(req.error == nil && req.next?.taskId == "slow" && req.next?.fireEpoch == 1320, "expected one-shot slow at 1320")
    let w3 = planner.handleWake(wokenTaskId: "slow", now: 1320)
    check(w3.sources == ["bgSlow"], "expected one-shot bgSlow, got \(w3.sources)")
    check(w3.next?.taskId == "fast" && w3.next?.fireEpoch == 1365, "after one-shot, earliest must return to fast at 1365")
    check(planner.tasks["slow"]?.nextRepeatingEpoch == 1605, "one-shot must preserve repeating epoch 1605")

    // 5. Unregistered task firing later must run NOTHING (never fall back to taskId or first registered source).
    _ = planner.unregister(taskId: "fast")
    let wUnreg = planner.handleWake(wokenTaskId: "fast", now: 1400)
    check(wUnreg.sources.isEmpty, "unregistered task must run nothing, got \(wUnreg.sources)")
    check(wUnreg.next?.taskId == "slow" && wUnreg.next?.fireEpoch == 1605, "slow must remain scheduled at 1605")

    // 6. Request on an unregistered task must fail.
    let badReq = planner.request(taskId: "fast", sourceOverride: "", delaySec: 10, now: 1400)
    check(badReq.error != nil, "request on unregistered watch task must fail")

    // 7. Watch life deduplicator suppresses double FOREGROUND from willEnterForeground + didBecomeActive (B.8).
    var filter = WatchLifeFilter()
    check(filter.shouldDeliver(1) == true, "first FOREGROUND delivers")
    check(filter.shouldDeliver(1) == false, "duplicate FOREGROUND suppressed")
    check(filter.shouldDeliver(3) == true, "MEMORY_WARNING always delivers")
    check(filter.shouldDeliver(3) == true, "second MEMORY_WARNING always delivers")
    check(filter.shouldDeliver(2) == true, "BACKGROUND delivers after FOREGROUND")
    check(filter.shouldDeliver(2) == false, "duplicate BACKGROUND suppressed")
    check(filter.shouldDeliver(1) == true, "FOREGROUND delivers after BACKGROUND")
    check(filter.shouldDeliver(1) == false, "duplicate FOREGROUND suppressed again")
  }
}
