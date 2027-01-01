// Single-threaded WebAssembly (`wasm32-unknown-wasip1`) primitives and linear-memory ABI exports
// for `ExactApp` (LLP 1279 D6).

#if os(WASI) || arch(wasm32)

  import CExactLibrary
  #if canImport(WASILibc)
    import WASILibc
  #endif

  internal let exactIsWasm = true

  internal final class ExactMutex: @unchecked Sendable {
    init() {}
    func lock() {}
    func unlock() {}
    func withLock<T>(_ body: () throws -> T) rethrows -> T { try body() }
  }

  internal final class ExactCondVar: @unchecked Sendable {
    init() {}
    func wait(_ mutex: ExactMutex) {}
    func timedWait(_ mutex: ExactMutex, seconds: Int) -> Bool { true }
    func signal() {}
    func broadcast() {}
  }

  @_spi(ExactTesting)
  public final class ExactLockedBox<Value>: @unchecked Sendable {
    private var value: Value

    @_spi(ExactTesting)
    public init(_ initial: Value) {
      self.value = initial
    }

    @_spi(ExactTesting)
    public func withLock<T>(_ body: (inout Value) throws -> T) rethrows -> T {
      try body(&value)
    }
  }

  internal struct ExactThreadHandle: @unchecked Sendable {}

  @_spi(ExactTesting)
  public func exactCurrentThreadID() -> UInt64 { 1 }

  internal func exactSelfThread() -> ExactThreadHandle { ExactThreadHandle() }

  internal func exactThreadsEqual(_ a: ExactThreadHandle, _ b: ExactThreadHandle) -> Bool { true }

  internal func exactYieldThread() {}

  internal func exactSpawnThread(_ body: @escaping @Sendable () -> Void) throws
    -> ExactThreadHandle
  {
    throw ExactError.code("E_UNSUPPORTED", "WebAssembly does not support OS threads")
  }

  internal func exactJoinThread(_ handle: ExactThreadHandle) {}

  internal func exactCloseFd(_ fd: Int32) {}

  internal func exactIsMainThread() -> Bool { false }

  internal func exactBytesEqual(
    _ lhs: UnsafeRawPointer,
    _ rhs: UnsafeRawPointer,
    count: Int
  ) -> Bool {
    let a = UnsafeRawBufferPointer(start: lhs, count: count)
    let b = UnsafeRawBufferPointer(start: rhs, count: count)
    for i in 0..<count {
      if a[i] != b[i] { return false }
    }
    return true
  }

  internal func exactWallTime() -> (secs: Int64, nanos: Int32) {
    (0, 0)
  }

  internal func exactWasmRead(
    handle: UInt64,
    from: Int,
    length: Int,
    into: UnsafeMutablePointer<UInt8>
  ) -> Bool {
    exact_wasm_read(handle, from, length, into) == 0
  }

  private let exactWasmWakeTrampoline: @convention(c) (UnsafeMutableRawPointer?, UInt64) -> Void = {
    _, opening in
    exact_wasm_wake(opening)
  }

  /// Opens one library instance from `exact_open`, bridging `exact_host.wake` to the imported
  /// `exact.wake` WebAssembly function.
  public func exactWasmOpen(
    _ host: UnsafePointer<exact_host>?,
    table: UnsafePointer<exact_library>
  ) -> UnsafeMutableRawPointer? {
    guard let host, let openFn = table.pointee.open else { return nil }
    var bridged = exact_host(
      opening: host.pointee.opening,
      context: host.pointee.context,
      wake: exactWasmWakeTrampoline
    )
    return withUnsafePointer(to: &bridged) { openFn($0) }
  }

  private nonisolated(unsafe) var wasmReservePtr: UnsafeMutableRawPointer? = nil
  private nonisolated(unsafe) var wasmReserveCap: Int = 0

  @_cdecl("exact_reserve")
  public func exactWasmReserve(_ length: Int) -> UnsafeMutableRawPointer? {
    guard length >= 0, length <= Int(EXACT_WASM_BYTES) else { return nil }
    let need = max(length, 8)
    if let existing = wasmReservePtr, wasmReserveCap >= need {
      if wasmReserveCap > 262_144 && need <= 65_536 {
        existing.deallocate()
        wasmReservePtr = nil
        wasmReserveCap = 0
      } else {
        return existing
      }
    }
    if let existing = wasmReservePtr {
      existing.deallocate()
      wasmReservePtr = nil
      wasmReserveCap = 0
    }
    let ptr = UnsafeMutableRawPointer.allocate(byteCount: need, alignment: 8)
    wasmReservePtr = ptr
    wasmReserveCap = need
    return ptr
  }

  @_cdecl("exact_alloc")
  public func exactWasmAlloc(_ length: Int) -> UnsafeMutableRawPointer? {
    guard length >= 0, length <= Int(EXACT_WASM_BYTES) else { return nil }
    let need = max(length, 8)
    return UnsafeMutableRawPointer.allocate(byteCount: need, alignment: 8)
  }

  @_cdecl("exact_free")
  public func exactWasmFree(_ ptr: UnsafeMutableRawPointer?, _ length: Int) {
    guard let ptr, length >= 0 else { return }
    ptr.deallocate()
  }

  @_cdecl("exact_drop_view")
  public func exactWasmDropView(_ handle: UInt64) {
    exactDropViewCallback(handle)
  }

  @_cdecl("exact_turn")
  public func exactWasmTurn(
    _ app: UnsafeMutableRawPointer?,
    _ events: UnsafePointer<exact_batch>?,
    _ work: UnsafeMutablePointer<exact_batch>?
  ) -> Int32 {
    exactTurnCallback(app, events, work)
  }

  @_cdecl("exact_release")
  public func exactWasmRelease(_ app: UnsafeMutableRawPointer?) {
    exactReleaseCallback(app)
  }

  @_cdecl("exact_close")
  public func exactWasmClose(_ app: UnsafeMutableRawPointer?) {
    exactCloseCallback(app)
  }

#endif
