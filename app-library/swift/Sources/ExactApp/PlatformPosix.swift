// POSIX synchronization, threading, and OS primitives for `ExactApp` on Apple (Darwin),
// Android (Bionic), and Linux (Glibc/Musl) (LLP 1279 D6).

#if os(macOS) || os(iOS) || os(watchOS) || os(tvOS) || os(Linux) || os(Android)

  #if canImport(Darwin)
    import Darwin
  #elseif canImport(Android)
    import Android
  #elseif canImport(Glibc)
    import Glibc
  #elseif canImport(Musl)
    import Musl
  #endif

  internal let exactIsWasm = false

  internal final class ExactMutex: @unchecked Sendable {
    internal var raw = pthread_mutex_t()

    init() {
      pthread_mutex_init(&raw, nil)
    }

    deinit {
      pthread_mutex_destroy(&raw)
    }

    func lock() {
      pthread_mutex_lock(&raw)
    }

    func unlock() {
      pthread_mutex_unlock(&raw)
    }

    func withLock<T>(_ body: () throws -> T) rethrows -> T {
      pthread_mutex_lock(&raw)
      defer { pthread_mutex_unlock(&raw) }
      return try body()
    }
  }

  internal final class ExactCondVar: @unchecked Sendable {
    private var raw = pthread_cond_t()

    init() {
      pthread_cond_init(&raw, nil)
    }

    deinit {
      pthread_cond_destroy(&raw)
    }

    func wait(_ mutex: ExactMutex) {
      pthread_cond_wait(&raw, &mutex.raw)
    }

    /// Waits up to `seconds` while holding `mutex`. Returns `true` if the timeout elapsed.
    func timedWait(_ mutex: ExactMutex, seconds: Int) -> Bool {
      var ts = timespec()
      #if canImport(Darwin)
        var tv = timeval()
        gettimeofday(&tv, nil)
        ts.tv_sec = tv.tv_sec + seconds
        ts.tv_nsec = Int(tv.tv_usec) * 1000
      #else
        clock_gettime(CLOCK_REALTIME, &ts)
        ts.tv_sec += numericCast(seconds)
      #endif
      return pthread_cond_timedwait(&raw, &mutex.raw, &ts) == ETIMEDOUT
    }

    func signal() {
      pthread_cond_signal(&raw)
    }

    func broadcast() {
      pthread_cond_broadcast(&raw)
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
    fileprivate let raw: pthread_t
  }

  private final class PosixThreadClosure: @unchecked Sendable {
    let body: @Sendable () -> Void

    init(_ body: @escaping @Sendable () -> Void) {
      self.body = body
    }
  }

  #if canImport(Darwin)
    private let posixThreadEntry:
      @convention(c) (UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? = { raw in
        let box = Unmanaged<PosixThreadClosure>.fromOpaque(raw).takeRetainedValue()
        box.body()
        return nil
      }
  #else
    private let posixThreadEntry:
      @convention(c) (UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? = { raw in
        guard let raw else { return nil }
        let box = Unmanaged<PosixThreadClosure>.fromOpaque(raw).takeRetainedValue()
        box.body()
        return nil
      }
  #endif

  @_spi(ExactTesting)
  public func exactCurrentThreadID() -> UInt64 {
    #if canImport(Darwin)
      var tid: UInt64 = 0
      pthread_threadid_np(nil, &tid)
      return tid
    #elseif canImport(Android)
      return UInt64(UInt(bitPattern: pthread_self()))
    #else
      return UInt64(pthread_self())
    #endif
  }

  internal func exactSelfThread() -> ExactThreadHandle {
    ExactThreadHandle(raw: pthread_self())
  }

  internal func exactThreadsEqual(_ a: ExactThreadHandle, _ b: ExactThreadHandle) -> Bool {
    pthread_equal(a.raw, b.raw) != 0
  }

  internal func exactYieldThread() {
    sched_yield()
  }

  internal func exactSpawnThread(_ body: @escaping @Sendable () -> Void) throws
    -> ExactThreadHandle
  {
    let raw = Unmanaged.passRetained(PosixThreadClosure(body)).toOpaque()
    #if canImport(Darwin)
      var handle: pthread_t?
    #else
      var handle = pthread_t()
    #endif
    let rc = pthread_create(&handle, nil, posixThreadEntry, raw)
    if rc != 0 {
      Unmanaged<PosixThreadClosure>.fromOpaque(raw).release()
      throw ExactError.code("E_THREAD", "pthread_create failed with code \(rc)")
    }
    #if canImport(Darwin)
      guard let handle else {
        throw ExactError.code("E_THREAD", "pthread_create returned a nil handle")
      }
      return ExactThreadHandle(raw: handle)
    #else
      return ExactThreadHandle(raw: handle)
    #endif
  }

  internal func exactJoinThread(_ handle: ExactThreadHandle) {
    pthread_join(handle.raw, nil)
  }

  internal func exactCloseFd(_ fd: Int32) {
    #if canImport(Darwin)
      _ = Darwin.close(fd)
    #elseif canImport(Android)
      _ = Android.close(fd)
    #elseif canImport(Glibc)
      _ = Glibc.close(fd)
    #elseif canImport(Musl)
      _ = Musl.close(fd)
    #endif
  }

  internal func exactIsMainThread() -> Bool {
    #if canImport(Darwin)
      pthread_main_np() != 0
    #else
      false
    #endif
  }

  internal func exactBytesEqual(
    _ lhs: UnsafeRawPointer,
    _ rhs: UnsafeRawPointer,
    count: Int
  ) -> Bool {
    memcmp(lhs, rhs, count) == 0
  }

  internal func exactWallTime() -> (secs: Int64, nanos: Int32) {
    var tv = timeval()
    gettimeofday(&tv, nil)
    return (Int64(tv.tv_sec), Int32(tv.tv_usec) * 1_000)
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
