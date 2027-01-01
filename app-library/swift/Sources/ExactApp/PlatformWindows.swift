// Windows (Win32) synchronization, threading, and OS primitives for `ExactApp` (LLP 1279 D6).

#if os(Windows)

  import WinSDK
  import ucrt

  internal let exactIsWasm = false

  internal final class ExactMutex: @unchecked Sendable {
    internal var raw = SRWLOCK()

    init() {
      InitializeSRWLock(&raw)
    }

    func lock() {
      AcquireSRWLockExclusive(&raw)
    }

    func unlock() {
      ReleaseSRWLockExclusive(&raw)
    }

    func withLock<T>(_ body: () throws -> T) rethrows -> T {
      AcquireSRWLockExclusive(&raw)
      defer { ReleaseSRWLockExclusive(&raw) }
      return try body()
    }
  }

  internal final class ExactCondVar: @unchecked Sendable {
    private var raw = CONDITION_VARIABLE()

    init() {
      InitializeConditionVariable(&raw)
    }

    func wait(_ mutex: ExactMutex) {
      _ = SleepConditionVariableSRW(&raw, &mutex.raw, INFINITE, 0)
    }

    func timedWait(_ mutex: ExactMutex, seconds: Int) -> Bool {
      let ms = DWORD(clamping: max(0, seconds) * 1000)
      let ok = SleepConditionVariableSRW(&raw, &mutex.raw, ms, 0)
      return !ok && GetLastError() == DWORD(ERROR_TIMEOUT)
    }

    func signal() {
      WakeConditionVariable(&raw)
    }

    func broadcast() {
      WakeAllConditionVariable(&raw)
    }
  }

  @_spi(ExactTesting)
  public final class ExactLockedBox<Value>: @unchecked Sendable {
    private let mutex = ExactMutex()
    private var value: Value

    @_spi(ExactTesting)
    public init(_ initial: Value) {
      self.value = initial
    }

    @_spi(ExactTesting)
    public func withLock<T>(_ body: (inout Value) throws -> T) rethrows -> T {
      try mutex.withLock { try body(&value) }
    }
  }

  internal struct ExactThreadHandle: @unchecked Sendable {
    fileprivate let handle: HANDLE?
    fileprivate let tid: DWORD
  }

  private final class WinThreadClosure: @unchecked Sendable {
    let body: @Sendable () -> Void

    init(_ body: @escaping @Sendable () -> Void) {
      self.body = body
    }
  }

  private let winThreadEntry: @convention(c) (LPVOID?) -> DWORD = { raw in
    guard let raw else { return 0 }
    let box = Unmanaged<WinThreadClosure>.fromOpaque(raw).takeRetainedValue()
    box.body()
    return 0
  }

  @_spi(ExactTesting)
  public func exactCurrentThreadID() -> UInt64 {
    UInt64(GetCurrentThreadId())
  }

  internal func exactSelfThread() -> ExactThreadHandle {
    ExactThreadHandle(handle: nil, tid: GetCurrentThreadId())
  }

  internal func exactThreadsEqual(_ a: ExactThreadHandle, _ b: ExactThreadHandle) -> Bool {
    a.tid == b.tid
  }

  internal func exactYieldThread() {
    _ = SwitchToThread()
  }

  internal func exactSpawnThread(_ body: @escaping @Sendable () -> Void) throws
    -> ExactThreadHandle
  {
    let raw = Unmanaged.passRetained(WinThreadClosure(body)).toOpaque()
    var tid: DWORD = 0
    guard let handle = CreateThread(nil, 0, winThreadEntry, raw, 0, &tid) else {
      Unmanaged<WinThreadClosure>.fromOpaque(raw).release()
      throw ExactError.code("E_THREAD", "CreateThread failed with error \(GetLastError())")
    }
    return ExactThreadHandle(handle: handle, tid: tid)
  }

  internal func exactJoinThread(_ handle: ExactThreadHandle) {
    guard let h = handle.handle else { return }
    _ = WaitForSingleObject(h, INFINITE)
    _ = CloseHandle(h)
  }

  internal func exactCloseFd(_ fd: Int32) {
    _ = _close(fd)
  }

  internal func exactIsMainThread() -> Bool {
    false
  }

  internal func exactBytesEqual(
    _ lhs: UnsafeRawPointer,
    _ rhs: UnsafeRawPointer,
    count: Int
  ) -> Bool {
    memcmp(lhs, rhs, count) == 0
  }

  internal func exactWallTime() -> (secs: Int64, nanos: Int32) {
    var ft = FILETIME()
    GetSystemTimeAsFileTime(&ft)
    let ticks = (UInt64(ft.dwHighDateTime) << 32) | UInt64(ft.dwLowDateTime)
    let unixEpochTicks: UInt64 = 116_444_736_000_000_000
    guard ticks >= unixEpochTicks else { return (0, 0) }
    let sinceEpoch = ticks - unixEpochTicks
    return (Int64(sinceEpoch / 10_000_000), Int32((sinceEpoch % 10_000_000) * 100))
  }

  internal func exactWasmRead(
    handle: UInt64,
    from: Int,
    length: Int,
    into: UnsafeMutablePointer<UInt8>
  ) -> Bool {
    false
  }

#endif
