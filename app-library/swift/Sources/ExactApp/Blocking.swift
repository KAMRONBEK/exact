// Per-opening blocking worker pool so native file I/O and CPU work never stall the library's
// turn thread (LLP 1279 step 5, P12).
//
// No process-wide global pool: workers belong to the open library, reuse warm idle threads with a
// 10 s idle timeout, spawn without an artificial concurrency cap, and join when the opening closes.

import CExactLibrary

private let idleTimeoutSecs: Int = 10

/// Per-opening warm worker pool (zero process-wide state, P12; unbounded concurrency).
internal final class BlockingPool: @unchecked Sendable {
  private let mutex = ExactMutex()
  private let cond = ExactCondVar()
  private var jobs: [@Sendable () -> Void] = []
  private var jobHead = 0
  private var idle = 0
  private var closed = false
  private var activeWorkers = 0
  private var threads: [ExactThreadHandle] = []
  private var finishedThreads: [ExactThreadHandle] = []

  init() {}

  private func popJobLocked() -> (@Sendable () -> Void)? {
    guard jobHead < jobs.count else { return nil }
    let job = jobs[jobHead]
    jobHead += 1
    if jobHead == jobs.count {
      jobs.removeAll(keepingCapacity: true)
      jobHead = 0
    } else if jobHead > 32 && jobHead * 2 >= jobs.count {
      jobs.removeFirst(jobHead)
      jobHead = 0
    }
    return job
  }

  private func pendingJobCountLocked() -> Int {
    jobs.count - jobHead
  }

  func submit(_ job: @escaping @Sendable () -> Void) throws {
    var toJoin: [ExactThreadHandle] = []
    mutex.lock()
    if !finishedThreads.isEmpty {
      toJoin = finishedThreads
      finishedThreads.removeAll(keepingCapacity: true)
    }
    if closed {
      mutex.unlock()
      for h in toJoin { exactJoinThread(h) }
      throw ExactError.code("E_CANCELLED", "library is closing")
    }
    if idle > pendingJobCountLocked() {
      jobs.append(job)
      cond.signal()
      mutex.unlock()
      for h in toJoin { exactJoinThread(h) }
      return
    }
    activeWorkers += 1
    mutex.unlock()

    for h in toJoin { exactJoinThread(h) }

    // No idle worker available: spawn a fresh worker handing `job` directly so concurrent
    // blocking calls run concurrently without an artificial cap.
    let handle: ExactThreadHandle
    do {
      handle = try exactSpawnThread { [self] in
        self.workerLoop(firstJob: job)
      }
    } catch {
      mutex.lock()
      activeWorkers -= 1
      mutex.unlock()
      throw error
    }
    mutex.lock()
    threads.append(handle)
    mutex.unlock()
  }

  fileprivate func workerLoop(firstJob: (@Sendable () -> Void)?) {
    firstJob?()
    let me = exactSelfThread()
    mutex.lock()
    while true {
      if let next = popJobLocked() {
        mutex.unlock()
        next()
        mutex.lock()
        continue
      }
      if closed {
        break
      }
      idle += 1
      let timedOut = cond.timedWait(mutex, seconds: idleTimeoutSecs)
      idle -= 1
      if let next = popJobLocked() {
        mutex.unlock()
        next()
        mutex.lock()
        continue
      }
      if closed || timedOut {
        break
      }
    }
    activeWorkers -= 1
    if !closed {
      if let idx = threads.firstIndex(where: { exactThreadsEqual($0, me) }) {
        let removed = threads.remove(at: idx)
        finishedThreads.append(removed)
      }
    }
    mutex.unlock()
  }

  func shutdown() {
    mutex.lock()
    closed = true
    cond.broadcast()
    let live = threads
    let done = finishedThreads
    threads.removeAll()
    finishedThreads.removeAll()
    mutex.unlock()

    for h in done {
      exactJoinThread(h)
    }
    for h in live {
      exactJoinThread(h)
    }
  }
}

/// Runs `work` off Exact's turn thread on this opening's warm blocking pool and resumes on the
/// turn thread when finished. The opening waits for all workers to finish when closing (P12).
public func blocking<T: Sendable>(
  _ work: @escaping @Sendable () throws -> T
) async throws -> T {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  if exactIsWasm {
    return try work()
  }
  let waiter = Waiter<T>()
  try runtime.submitBlocking {
    let outcome: Result<T, any Error>
    do {
      outcome = .success(try work())
    } catch {
      outcome = .failure(error)
    }
    waiter.resolve(outcome)
  }
  return try await waiter.wait()
}
