// Zero-copy IBSL v1 typed tables (`Table<Row>`, `Rows<Row>`, `TableBuilder<Row>`,
// `TableEditor<Row>`) matching `app-library/slab/src/lib.rs` (LLP 1279 D1, D4).

import CExactLibrary

// Direct-function C ABI error codes (matching `app-library/sdk/src/slab.rs`).
public let exactErrPanic: Int32 = -1
public let exactErrInvalid: Int32 = -2
public let exactErrTable: Int32 = -3
public let exactErrUTF8: Int32 = -4

@usableFromInline internal let slabMagic: UInt32 = 0x4C53_4249  // "IBSL"
@usableFromInline internal let slabVersion: UInt32 = 1
@usableFromInline internal let slabHeaderBytes = 64
@usableFromInline internal let slabDirEntryBytes = 24
@usableFromInline internal let slabFlagASCIIOnly: UInt32 = 1 << 0
@usableFromInline internal let slabFlagStrOffsUTF16: UInt32 = 1 << 1
@usableFromInline internal let slabFlagHasNullMask: UInt32 = 1 << 2
#if _pointerBitWidth(_64)
  @usableFromInline internal let slabMaxBytes: Int = 0xFFFF_FFF8
#else
  @usableFromInline internal let slabMaxBytes: Int = 0x7FFF_FFF8
#endif

/// Validated IBSL v1 header section bounds.
public struct SlabHeader: Equatable, Sendable {
  public let rowCount: Int
  public let rowsOffset: Int
  public let poolOffset: Int
  public let poolEnd: Int
  public let flags: UInt32

  @inlinable
  public init(rowCount: Int, rowsOffset: Int, poolOffset: Int, poolEnd: Int, flags: UInt32) {
    self.rowCount = rowCount
    self.rowsOffset = rowsOffset
    self.poolOffset = poolOffset
    self.poolEnd = poolEnd
    self.flags = flags
  }

  public static func open(
    _ bytes: UnsafeRawBufferPointer,
    schemaId: UInt64,
    rowStride: Int,
    hasNullMask: Bool
  ) -> SlabHeader? {
    openHeader(
      bytes,
      totalLength: bytes.count,
      schemaId: schemaId,
      rowStride: rowStride,
      hasNullMask: hasNullMask
    )
  }

  public static func openHeader(
    _ bytes: UnsafeRawBufferPointer,
    totalLength: Int,
    schemaId: UInt64,
    rowStride: Int,
    hasNullMask: Bool
  ) -> SlabHeader? {
    guard bytes.count >= slabHeaderBytes, totalLength >= slabHeaderBytes,
      let base = bytes.baseAddress
    else { return nil }
    let magic = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 0, as: UInt32.self))
    let version = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 4, as: UInt32.self))
    guard magic == slabMagic && version == slabVersion else { return nil }
    let gotSchema = UInt64(littleEndian: base.loadUnaligned(fromByteOffset: 8, as: UInt64.self))
    guard gotSchema == schemaId else { return nil }
    let rowCount = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 24, as: UInt32.self)))
    let stride = Int(UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 28, as: UInt32.self)))
    let flags = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 32, as: UInt32.self))
    guard stride == rowStride else { return nil }
    let allowedFlags = slabFlagASCIIOnly | slabFlagStrOffsUTF16 | slabFlagHasNullMask
    guard (flags & ~allowedFlags) == 0,
      (flags & slabFlagStrOffsUTF16) == 0,
      ((flags & slabFlagHasNullMask) != 0) == hasNullMask
    else { return nil }
    let dirOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 36, as: UInt32.self)))
    let rowsOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 40, as: UInt32.self)))
    let poolOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 44, as: UInt32.self)))
    let poolLen = Int(UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 48, as: UInt32.self)))
    let totalBytes = UInt64(littleEndian: base.loadUnaligned(fromByteOffset: 56, as: UInt64.self))
    let (dirBytes, o1) = rowCount.multipliedReportingOverflow(by: slabDirEntryBytes)
    guard !o1 else { return nil }
    let (expRows, o2) = slabHeaderBytes.addingReportingOverflow(dirBytes)
    guard !o2 else { return nil }
    let (rowsBytes, o3) = rowCount.multipliedReportingOverflow(by: stride)
    guard !o3 else { return nil }
    let (expPool, o4) = rowsOffset.addingReportingOverflow(rowsBytes)
    guard !o4 else { return nil }
    let (poolEnd, o5) = poolOffset.addingReportingOverflow(poolLen)
    guard !o5 else { return nil }
    guard dirOffset == slabHeaderBytes,
      rowsOffset == expRows,
      poolOffset == expPool,
      totalBytes == UInt64(totalLength),
      poolEnd <= totalLength
    else { return nil }
    return SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOffset,
      poolOffset: poolOffset,
      poolEnd: poolEnd,
      flags: flags
    )
  }
}

@inlinable @inline(__always)
internal func align8(_ n: Int) -> Int {
  (n + 7) & ~7
}

@inlinable @inline(__always)
internal func bytesAreASCII(_ base: UnsafePointer<UInt8>, count: Int) -> Bool {
  var i = 0
  let raw = UnsafeRawPointer(base)
  while i + 8 <= count {
    let word = raw.loadUnaligned(fromByteOffset: i, as: UInt64.self)
    if (word & 0x8080_8080_8080_8080) != 0 { return false }
    i &+= 8
  }
  while i < count {
    if base[i] >= 0x80 { return false }
    i &+= 1
  }
  return true
}

@inlinable @inline(__always)
internal func writeDirectoryEntries(to base: UnsafeMutableRawPointer, rowCount: Int) {
  var off = slabHeaderBytes
  for _ in 0..<rowCount {
    base.storeBytes(of: UInt64(0), toByteOffset: off, as: UInt64.self)
    base.storeBytes(of: UInt64(1).littleEndian, toByteOffset: off &+ 8, as: UInt64.self)
    base.storeBytes(of: UInt64(0), toByteOffset: off &+ 16, as: UInt64.self)
    off &+= slabDirEntryBytes
  }
}

@inlinable @inline(__always)
internal func writeSlabHeader(
  to base: UnsafeMutableRawPointer,
  schemaId: UInt64,
  rowCount: UInt32,
  rowStride: UInt32,
  hasNullMask: Bool,
  asciiOnly: Bool,
  rowsOffset: UInt32,
  poolOffset: UInt32,
  poolLen: UInt32,
  totalBytes: UInt64
) {
  let flags: UInt32 = (asciiOnly ? slabFlagASCIIOnly : 0) | (hasNullMask ? slabFlagHasNullMask : 0)
  base.storeBytes(of: slabMagic.littleEndian, toByteOffset: 0, as: UInt32.self)
  base.storeBytes(of: slabVersion.littleEndian, toByteOffset: 4, as: UInt32.self)
  base.storeBytes(of: schemaId.littleEndian, toByteOffset: 8, as: UInt64.self)
  base.storeBytes(of: UInt64(1).littleEndian, toByteOffset: 16, as: UInt64.self)
  base.storeBytes(of: rowCount.littleEndian, toByteOffset: 24, as: UInt32.self)
  base.storeBytes(of: rowStride.littleEndian, toByteOffset: 28, as: UInt32.self)
  base.storeBytes(of: flags.littleEndian, toByteOffset: 32, as: UInt32.self)
  base.storeBytes(of: UInt32(slabHeaderBytes).littleEndian, toByteOffset: 36, as: UInt32.self)
  base.storeBytes(of: rowsOffset.littleEndian, toByteOffset: 40, as: UInt32.self)
  base.storeBytes(of: poolOffset.littleEndian, toByteOffset: 44, as: UInt32.self)
  base.storeBytes(of: poolLen.littleEndian, toByteOffset: 48, as: UInt32.self)
  base.storeBytes(of: UInt32(0), toByteOffset: 52, as: UInt32.self)
  base.storeBytes(of: totalBytes.littleEndian, toByteOffset: 56, as: UInt64.self)
}

/// Low-level IBSL v1 row column readers used by generated `ExactRow` conformances.
@inlinable @inline(__always)
public func slabIsNull(_ rowBase: UnsafeRawPointer, column: Int) -> Bool {
  let mask = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: 0, as: UInt64.self))
  return (mask & (UInt64(1) << UInt64(column))) != 0
}

@inlinable @inline(__always)
public func slabReadDouble(_ rowBase: UnsafeRawPointer, offset: Int) -> Double {
  let bits = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt64.self))
  return Double(bitPattern: bits)
}

@inlinable @inline(__always)
public func slabReadBool(_ rowBase: UnsafeRawPointer, offset: Int) -> Bool {
  UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt32.self)) != 0
}

@inlinable @inline(__always)
public func slabReadStringBytes(
  _ rowBase: UnsafeRawPointer,
  pool: UnsafeRawBufferPointer,
  offset: Int
) -> UnsafeBufferPointer<UInt8> {
  let start = Int(
    UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt32.self)))
  let length = Int(
    UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset &+ 4, as: UInt32.self)))
  guard length > 0, start >= 0, start &+ length <= pool.count, let base = pool.baseAddress else {
    return UnsafeBufferPointer(start: nil, count: 0)
  }
  return UnsafeBufferPointer(
    start: base.advanced(by: start).assumingMemoryBound(to: UInt8.self),
    count: length
  )
}

@inlinable @inline(__always)
public func slabReadString(
  _ rowBase: UnsafeRawPointer,
  pool: UnsafeRawBufferPointer,
  offset: Int
) -> String {
  let bytes = slabReadStringBytes(rowBase, pool: pool, offset: offset)
  guard bytes.count > 0 else { return "" }
  return String(decoding: bytes, as: UTF8.self)
}

/// Growable raw byte buffer backing `TableBuilder` without double-zeroing or `Array` closure
/// overhead per pushed row.
@usableFromInline
internal final class SlabBuilderStorage {
  @usableFromInline internal var rowPtr: UnsafeMutableRawPointer?
  @usableFromInline internal var rowLen: Int = 0
  @usableFromInline internal var rowCap: Int = 0
  @usableFromInline internal var poolPtr: UnsafeMutableRawPointer?
  @usableFromInline internal var poolLen: Int = 0
  @usableFromInline internal var poolCap: Int = 0

  @usableFromInline
  internal init(rowCapacity: Int, poolCapacity: Int) {
    if rowCapacity > 0 {
      let cap = max(align8(rowCapacity), 64)
      rowPtr = UnsafeMutableRawPointer.allocate(byteCount: cap, alignment: 8)
      rowCap = cap
    }
    if poolCapacity > 0 {
      let cap = max(align8(poolCapacity), 64)
      poolPtr = UnsafeMutableRawPointer.allocate(byteCount: cap, alignment: 8)
      poolCap = cap
    }
  }

  @usableFromInline
  internal func copy() -> SlabBuilderStorage {
    let dup = SlabBuilderStorage(rowCapacity: rowCap, poolCapacity: poolCap)
    if rowLen > 0, let src = rowPtr, let dst = dup.rowPtr {
      dst.copyMemory(from: src, byteCount: rowLen)
      dup.rowLen = rowLen
    }
    if poolLen > 0, let src = poolPtr, let dst = dup.poolPtr {
      dst.copyMemory(from: src, byteCount: poolLen)
      dup.poolLen = poolLen
    }
    return dup
  }

  @inlinable @inline(__always)
  internal func ensureRowSpace(_ extra: Int) -> UnsafeMutableRawPointer {
    let needed = rowLen &+ extra
    if needed > rowCap {
      growRows(to: needed)
    }
    return rowPtr!.advanced(by: rowLen)
  }

  @usableFromInline
  internal func growRows(to needed: Int) {
    let nextCap = max(align8(needed), max(rowCap &* 2, 256))
    let next = UnsafeMutableRawPointer.allocate(byteCount: nextCap, alignment: 8)
    if rowLen > 0, let old = rowPtr {
      next.copyMemory(from: old, byteCount: rowLen)
    }
    rowPtr?.deallocate()
    rowPtr = next
    rowCap = nextCap
  }

  @inlinable @inline(__always)
  internal func ensurePoolSpace(_ extra: Int) -> UnsafeMutableRawPointer {
    let needed = poolLen &+ extra
    if needed > poolCap {
      growPool(to: needed)
    }
    return poolPtr!.advanced(by: poolLen)
  }

  @usableFromInline
  internal func growPool(to needed: Int) {
    let nextCap = max(align8(needed), max(poolCap &* 2, 256))
    let next = UnsafeMutableRawPointer.allocate(byteCount: nextCap, alignment: 8)
    if poolLen > 0, let old = poolPtr {
      next.copyMemory(from: old, byteCount: poolLen)
    }
    poolPtr?.deallocate()
    poolPtr = next
    poolCap = nextCap
  }

  @usableFromInline
  internal func reset() {
    rowLen = 0
    poolLen = 0
  }

  deinit {
    rowPtr?.deallocate()
    poolPtr?.deallocate()
  }
}

/// Sink passed to `ExactRow.writeRow(into:)` when encoding rows into IBSL v1.
public struct SlabRowWriter {
  @usableFromInline
  internal enum PoolTarget {
    case direct(
      base: UnsafeMutableRawPointer,
      capacity: Int,
      len: UnsafeMutablePointer<Int>,
      asciiOnly: UnsafeMutablePointer<Bool>
    )
    case builder(
      storage: SlabBuilderStorage,
      asciiOnly: UnsafeMutablePointer<Bool>
    )
  }

  @usableFromInline internal let rowBase: UnsafeMutableRawPointer
  @usableFromInline internal let pool: PoolTarget

  @inlinable @inline(__always)
  internal init(
    rowBase: UnsafeMutableRawPointer,
    rowStride: Int,
    pool: PoolTarget
  ) {
    self.rowBase = rowBase
    self.pool = pool
    rowBase.initializeMemory(as: UInt8.self, repeating: 0, count: rowStride)
  }

  @inlinable @inline(__always)
  public mutating func setNull(column: Int) {
    let cur = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: 0, as: UInt64.self))
    let next = cur | (UInt64(1) << UInt64(column))
    rowBase.storeBytes(of: next.littleEndian, toByteOffset: 0, as: UInt64.self)
  }

  @inlinable @inline(__always)
  public mutating func writeDouble(_ value: Double, offset: Int) throws {
    guard value.isFinite else {
      throw ExactError.code("E_TABLE", "table number column must be finite")
    }
    rowBase.storeBytes(of: value.bitPattern.littleEndian, toByteOffset: offset, as: UInt64.self)
  }

  @inlinable @inline(__always)
  public mutating func writeBool(_ value: Bool, offset: Int) {
    let raw: UInt32 = value ? 1 : 0
    rowBase.storeBytes(of: raw.littleEndian, toByteOffset: offset, as: UInt32.self)
  }

  @inlinable @inline(__always)
  public mutating func writeString(_ value: String, offset: Int) throws {
    var copy = value
    let (start, len): (Int, Int) = try copy.withUTF8 { buf in
      let count = buf.count
      switch pool {
      case .direct(let base, let capacity, let lenPtr, let asciiPtr):
        let cur = lenPtr.pointee
        guard cur &+ count <= capacity else {
          throw ExactError.code("E_TABLE", "table string pool overflow")
        }
        if count > 0, let src = buf.baseAddress {
          base.advanced(by: cur).copyMemory(from: src, byteCount: count)
          if asciiPtr.pointee && !bytesAreASCII(src, count: count) {
            asciiPtr.pointee = false
          }
        }
        lenPtr.pointee = cur &+ count
        return (cur, count)
      case .builder(let storage, let asciiPtr):
        let cur = storage.poolLen
        guard UInt32(exactly: cur &+ count) != nil else {
          throw ExactError.code("E_TABLE", "table string pool exceeds 4 GiB")
        }
        if count > 0, let src = buf.baseAddress {
          let dst = storage.ensurePoolSpace(count)
          dst.copyMemory(from: src, byteCount: count)
          if asciiPtr.pointee && !bytesAreASCII(src, count: count) {
            asciiPtr.pointee = false
          }
          storage.poolLen = cur &+ count
        }
        return (cur, count)
      }
    }
    rowBase.storeBytes(of: UInt32(start).littleEndian, toByteOffset: offset, as: UInt32.self)
    rowBase.storeBytes(of: UInt32(len).littleEndian, toByteOffset: offset &+ 4, as: UInt32.self)
  }
}

/// Generated for every flat Contract record in `ExactTypes`.
public protocol ExactRow: Sendable {
  associatedtype RowRef

  static var contractName: String { get }
  static var schemaId: UInt64 { get }
  static var rowStride: Int { get }
  static var hasNullMask: Bool { get }

  static func readRow(rowBase: UnsafeRawPointer, pool: UnsafeRawBufferPointer, owner: SlabOwner)
    -> RowRef
  static func toOwned(_ row: RowRef) -> Self
  var utf8ByteCount: Int { get }
  func writeRow(into writer: inout SlabRowWriter) throws
}

/// Common reference-counted owner base class for `SlabBox`, `ExactHoldBox`, and `_DirectSlabScope`
/// so `Table<Row>`, `Rows<Row>`, and `RowRef` hold a single concrete class reference with no
/// existential boxing.
public class SlabOwner: @unchecked Sendable {
  @usableFromInline internal final var isValid: Bool = true
  @usableFromInline internal static let unowned = SlabOwner()
  @inlinable public init() {}
}

/// Scope guard created for each borrowed `Rows<Row>` direct-call parameter and invalidated when
/// the direct function returns so stored `Rows` or `RowRef` values trap instead of reading freed
/// memory.
public final class _DirectSlabScope: SlabOwner, @unchecked Sendable {
  @inlinable public override init() { super.init() }
  @inlinable @inline(__always) public func invalidate() { isValid = false }
}

@usableFromInline @inline(never)
internal func _slabDirectCallExpired() -> Never {
  fatalError(
    "these rows were only valid during the direct call; copy with toArray() or Row.toOwned()")
}

@inlinable @inline(__always)
public func slabCheckValid(_ owner: SlabOwner) {
  if !owner.isValid {
    _slabDirectCallExpired()
  }
}

/// Reference-counted 8-byte-aligned owned IBSL v1 byte image.
///
/// Handed to Exact with zero copies via `EXACT_ANSWER_VIEW` (or direct return `exact_view`), and
/// freed from any thread when Exact invokes `exactDropViewCallback`.
public final class SlabBox: SlabOwner, @unchecked Sendable {
  @usableFromInline internal var pointer: UnsafeMutableRawPointer
  @usableFromInline internal var capacity: Int
  public internal(set) var length: Int
  @usableFromInline internal var header: SlabHeader

  @usableFromInline
  internal init(capacity: Int, length: Int, header: SlabHeader) {
    let alloc = max(align8(capacity), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    raw.initializeMemory(as: UInt8.self, repeating: 0, count: alloc)
    self.pointer = raw
    self.capacity = alloc
    self.length = length
    self.header = header
  }

  /// Allocates an 8-byte-aligned slab without zeroing the full payload; callers initialize all
  /// header, directory, row, pool, and trailing alignment bytes explicitly.
  @usableFromInline
  internal init(uninitializedCapacity capacity: Int, length: Int, header: SlabHeader) {
    let alloc = max(align8(capacity), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    self.pointer = raw
    self.capacity = alloc
    self.length = length
    self.header = header
  }

  internal init(copying bytes: [UInt8]) {
    let alloc = max(align8(bytes.count), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    if !bytes.isEmpty {
      bytes.withUnsafeBytes { src in
        if let base = src.baseAddress {
          raw.copyMemory(from: base, byteCount: bytes.count)
        }
      }
    }
    if alloc > bytes.count {
      raw.advanced(by: bytes.count).initializeMemory(
        as: UInt8.self, repeating: 0, count: alloc - bytes.count)
    }
    self.pointer = raw
    self.capacity = alloc
    self.length = bytes.count
    self.header = SlabHeader(rowCount: 0, rowsOffset: 0, poolOffset: 0, poolEnd: 0, flags: 0)
  }

  internal init(copying slice: UnsafeRawBufferPointer, header: SlabHeader) {
    let alloc = max(align8(slice.count), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    if !slice.isEmpty, let base = slice.baseAddress {
      raw.copyMemory(from: base, byteCount: slice.count)
    }
    if alloc > slice.count {
      raw.advanced(by: slice.count).initializeMemory(
        as: UInt8.self, repeating: 0, count: alloc - slice.count)
    }
    self.pointer = raw
    self.capacity = alloc
    self.length = slice.count
    self.header = header
  }

  internal func grow(to newCapacity: Int) {
    let alloc = max(align8(newCapacity), 8)
    guard alloc > capacity else { return }
    let next = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    next.copyMemory(from: pointer, byteCount: length)
    next.advanced(by: length).initializeMemory(as: UInt8.self, repeating: 0, count: alloc - length)
    pointer.deallocate()
    pointer = next
    capacity = alloc
  }

  @usableFromInline
  internal func finishBuild(length: Int, header: SlabHeader) {
    self.length = length
    self.header = header
  }

  public var data: UnsafePointer<UInt8> {
    UnsafePointer(pointer.assumingMemoryBound(to: UInt8.self))
  }

  @inlinable
  public var rawBuffer: UnsafeRawBufferPointer {
    UnsafeRawBufferPointer(start: pointer, count: length)
  }

  deinit {
    pointer.deallocate()
  }
}

/// Reference-counted holder for an Exact-owned IBSL v1 table handle.
///
/// Acquires an auto-keep entry on the library's `SharedState`; if dropped in the same turn, zero
/// `EXACT_KEEP`/`EXACT_RELEASE` traffic occurs. If still live at turn end, `buildOutput()` emits
/// `EXACT_KEEP`, and `deinit` schedules `EXACT_RELEASE`.
public final class ExactHoldBox: SlabOwner, @unchecked Sendable {
  private let shared: SharedState
  internal let handle: UInt64
  @usableFromInline internal let data: UnsafePointer<UInt8>?
  @usableFromInline internal let length: Int
  @usableFromInline internal let header: SlabHeader

  internal init(shared: SharedState, handle: UInt64, bytes: exact_bytes, header: SlabHeader) {
    self.shared = shared
    self.handle = handle
    self.data = bytes.data
    self.length = bytes.length
    self.header = header
  }

  @inlinable
  var rawBuffer: UnsafeRawBufferPointer {
    length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: data, count: length)
  }

  deinit {
    shared.releaseAutoHold(handle: handle)
  }
}

/// Zero-copy read-only random-access view over an IBSL v1 table (used in direct calls and `Table`).
///
/// A `Rows` obtained from `table.rows` retains its owning `Table` for as long as the view or any
/// `RowRef` from it lives. A `Rows` passed to a synchronous direct function is valid only during
/// that direct call; copy it with `toArray()` or copy individual rows with `Row.toOwned()` before
/// keeping them after the call returns.
public struct Rows<Row: ExactRow>: RandomAccessCollection {
  @usableFromInline internal let rowsBase: UnsafeRawPointer?
  @usableFromInline internal let pool: UnsafeRawBufferPointer
  @usableFromInline internal let owner: SlabOwner
  public let count: Int

  @inlinable
  internal init(bytes: UnsafeRawBufferPointer, header: SlabHeader, owner: SlabOwner) {
    self.count = header.rowCount
    self.owner = owner
    if header.rowCount > 0, let base = bytes.baseAddress {
      self.rowsBase = base.advanced(by: header.rowsOffset)
    } else {
      self.rowsBase = nil
    }
    let poolLen = header.poolEnd - header.poolOffset
    if poolLen > 0, let base = bytes.baseAddress {
      self.pool = UnsafeRawBufferPointer(
        start: base.advanced(by: header.poolOffset), count: poolLen)
    } else {
      self.pool = UnsafeRawBufferPointer(start: nil, count: 0)
    }
  }

  @inlinable
  internal init(
    rowsBase: UnsafeRawPointer?,
    pool: UnsafeRawBufferPointer,
    owner: SlabOwner,
    count: Int
  ) {
    self.rowsBase = rowsBase
    self.pool = pool
    self.owner = owner
    self.count = count
  }

  /// Opens a direct-call `exact_view` in O(1) without copying.
  public static func openDirect(_ view: exact_view) -> Rows<Row>? {
    guard view.bytes.length >= slabHeaderBytes, let data = view.bytes.data else { return nil }
    let buf = UnsafeRawBufferPointer(start: data, count: view.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else { return nil }
    return Rows(bytes: buf, header: header, owner: SlabOwner.unowned)
  }

  /// Opens a direct-call `exact_view` in O(1) with a scope guard that the generated bridge
  /// invalidates when the direct call returns.
  @inlinable @inline(__always)
  public static func _openDirectScoped(_ view: exact_view) -> (Rows<Row>, _DirectSlabScope)? {
    guard view.bytes.length >= slabHeaderBytes, let data = view.bytes.data else { return nil }
    let buf = UnsafeRawBufferPointer(start: data, count: view.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else { return nil }
    let scope = _DirectSlabScope()
    return (Rows(bytes: buf, header: header, owner: scope), scope)
  }

  @inlinable @inline(__always) public var startIndex: Int { 0 }
  @inlinable @inline(__always) public var endIndex: Int { count }
  @inlinable @inline(__always) public var isEmpty: Bool { count == 0 }

  @inlinable @inline(__always)
  public subscript(index: Int) -> Row.RowRef {
    slabCheckValid(owner)
    precondition(index >= 0 && index < count, "row index \(index) out of range 0..<\(count)")
    let rowBase = rowsBase!.advanced(by: index &* Row.rowStride)
    return Row.readRow(rowBase: rowBase, pool: pool, owner: owner)
  }

  @inlinable @inline(__always)
  public func get(_ index: Int) -> Row.RowRef? {
    slabCheckValid(owner)
    guard index >= 0 && index < count else { return nil }
    return self[index]
  }

  @inlinable
  public func toArray() -> [Row] {
    slabCheckValid(owner)
    return withExtendedLifetime(owner) {
      var result: [Row] = []
      result.reserveCapacity(count)
      for row in self {
        result.append(Row.toOwned(row))
      }
      return result
    }
  }
}

/// An immutable, reference-counted IBSL v1 table of flat Contract `Row` records (LLP 1279 D4).
///
/// `Table<Row>` is `Sendable`: copying shares the underlying buffer with zero row copies. It can be
/// read in place (`for row in table`, `table[i]`, `table.get(i)`), stored on `App`, held across
/// `await` or threads, edited copy-on-write via `table.edit()`, and returned from sources or direct
/// functions without copying.
public struct Table<Row: ExactRow>: @unchecked Sendable, RandomAccessCollection {
  @usableFromInline internal var storage: SlabOwner
  @usableFromInline internal let rowsBase: UnsafeRawPointer?
  @usableFromInline internal let pool: UnsafeRawBufferPointer
  public let count: Int

  @inlinable
  internal init(slabBox: SlabBox) {
    self.storage = slabBox
    let h = slabBox.header
    self.count = h.rowCount
    self.rowsBase =
      h.rowCount > 0 ? UnsafeRawPointer(slabBox.pointer).advanced(by: h.rowsOffset) : nil
    let poolLen = h.poolEnd - h.poolOffset
    self.pool =
      poolLen > 0
      ? UnsafeRawBufferPointer(
        start: UnsafeRawPointer(slabBox.pointer).advanced(by: h.poolOffset), count: poolLen)
      : UnsafeRawBufferPointer(start: nil, count: 0)
  }

  @inlinable
  internal init(exactHold: ExactHoldBox) {
    self.storage = exactHold
    let h = exactHold.header
    self.count = h.rowCount
    if h.rowCount > 0, let base = exactHold.data {
      self.rowsBase = UnsafeRawPointer(base).advanced(by: h.rowsOffset)
    } else {
      self.rowsBase = nil
    }
    let poolLen = h.poolEnd - h.poolOffset
    if poolLen > 0, let base = exactHold.data {
      self.pool = UnsafeRawBufferPointer(
        start: UnsafeRawPointer(base).advanced(by: h.poolOffset), count: poolLen)
    } else {
      self.pool = UnsafeRawBufferPointer(start: nil, count: 0)
    }
  }

  /// Creates an empty table with zero rows.
  @inlinable
  public init() {
    let header = SlabHeader(
      rowCount: 0,
      rowsOffset: slabHeaderBytes,
      poolOffset: slabHeaderBytes,
      poolEnd: slabHeaderBytes,
      flags: slabFlagASCIIOnly | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    let box = SlabBox(capacity: slabHeaderBytes, length: slabHeaderBytes, header: header)
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: 0,
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: true,
      rowsOffset: UInt32(slabHeaderBytes),
      poolOffset: UInt32(slabHeaderBytes),
      poolLen: 0,
      totalBytes: UInt64(slabHeaderBytes)
    )
    self.init(slabBox: box)
  }

  /// Builds a table from an array of rows in a single 8-byte-aligned allocation.
  @inlinable
  public init(_ rows: [Row]) throws {
    if rows.isEmpty {
      self.init()
      return
    }
    let rowCount = rows.count
    guard UInt32(exactly: rowCount) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    var poolCap = 0
    for row in rows {
      let (next, overflow) = poolCap.addingReportingOverflow(row.utf8ByteCount)
      guard !overflow else {
        throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
      }
      poolCap = next
    }
    guard UInt32(exactly: poolCap) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    let (dirBytes, o1) = rowCount.multipliedReportingOverflow(by: slabDirEntryBytes)
    guard !o1 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let rowsOff = align8(slabHeaderBytes + dirBytes)
    let (rowsBytes, o2) = rowCount.multipliedReportingOverflow(by: Row.rowStride)
    guard !o2 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let poolOff = align8(rowsOff + rowsBytes)
    let (rawTotal, o3) = poolOff.addingReportingOverflow(poolCap)
    guard !o3 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let total = align8(rawTotal)
    guard total <= slabMaxBytes, UInt32(exactly: rowsOff) != nil, UInt32(exactly: poolOff) != nil
    else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }

    let placeholderHeader = SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOff,
      poolOffset: poolOff,
      poolEnd: poolOff,
      flags: 0
    )
    let box = SlabBox(uninitializedCapacity: total, length: total, header: placeholderHeader)
    writeDirectoryEntries(to: box.pointer, rowCount: rowCount)
    let rowsEnd = rowsOff &+ rowsBytes
    if poolOff > rowsEnd {
      box.pointer.advanced(by: rowsEnd).initializeMemory(
        as: UInt8.self, repeating: 0, count: poolOff - rowsEnd)
    }

    var poolLen = 0
    var asciiOnly = true
    let poolBase = box.pointer.advanced(by: poolOff)
    try withUnsafeMutablePointer(to: &poolLen) { lenPtr in
      try withUnsafeMutablePointer(to: &asciiOnly) { asciiPtr in
        var rowPtr = box.pointer.advanced(by: rowsOff)
        let stride = Row.rowStride
        for row in rows {
          var writer = SlabRowWriter(
            rowBase: rowPtr,
            rowStride: stride,
            pool: .direct(base: poolBase, capacity: poolCap, len: lenPtr, asciiOnly: asciiPtr)
          )
          try row.writeRow(into: &writer)
          rowPtr = rowPtr.advanced(by: stride)
        }
      }
    }
    let poolEnd = poolOff &+ poolLen
    let finalTotal = align8(poolEnd)
    if finalTotal > poolEnd {
      box.pointer.advanced(by: poolEnd).initializeMemory(
        as: UInt8.self, repeating: 0, count: finalTotal - poolEnd)
    }
    box.finishBuild(
      length: finalTotal,
      header: SlabHeader(
        rowCount: rowCount,
        rowsOffset: rowsOff,
        poolOffset: poolOff,
        poolEnd: poolEnd,
        flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
      )
    )
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(rowsOff),
      poolOffset: UInt32(poolOff),
      poolLen: UInt32(poolLen),
      totalBytes: UInt64(finalTotal)
    )
    self.init(slabBox: box)
  }

  @inlinable
  public static func builder() -> TableBuilder<Row> {
    TableBuilder()
  }

  @inlinable
  public static func withCapacity(_ capacity: Int) -> TableBuilder<Row> {
    TableBuilder(capacity: capacity)
  }

  /// Opens a raw incoming turn table as a typed `Table<Row>`, automatically keeping it if live
  /// past the current turn.
  public static func fromRaw(_ raw: RawTable) throws -> Table<Row> {
    guard let runtime = currentRuntimeOnTurnThread(),
      runtime.opening == raw.opening,
      runtime.turn == raw.turn
    else {
      throw TableError(description: "this table was good for an earlier turn; keep it")
    }
    if exactIsWasm && raw.bytes.data == nil {
      let len = raw.bytes.length
      guard len >= slabHeaderBytes else {
        throw ExactError.code(
          "E_TABLE", "table schema or framing does not match \(Row.contractName)")
      }
      let mut = UnsafeMutablePointer<UInt8>.allocate(capacity: len)
      defer { mut.deallocate() }
      guard exactWasmRead(handle: raw.handle, from: 0, length: len, into: mut) else {
        throw TableError(description: "Exact refused to read table handle \(raw.handle)")
      }
      let buf = UnsafeRawBufferPointer(start: mut, count: len)
      guard
        let header = SlabHeader.open(
          buf,
          schemaId: Row.schemaId,
          rowStride: Row.rowStride,
          hasNullMask: Row.hasNullMask
        )
      else {
        throw ExactError.code(
          "E_TABLE", "table schema or framing does not match \(Row.contractName)")
      }
      return Table(slabBox: SlabBox(copying: buf, header: header))
    }
    let buf =
      raw.bytes.length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: raw.bytes.data, count: raw.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else {
      throw ExactError.code("E_TABLE", "table schema or framing does not match \(Row.contractName)")
    }
    runtime.shared.acquireAutoHold(handle: raw.handle)
    let hold = ExactHoldBox(
      shared: runtime.shared,
      handle: raw.handle,
      bytes: raw.bytes,
      header: header
    )
    return Table(exactHold: hold)
  }

  /// Opens an owned `Table<Row>` parameter inside a direct function (O(1) retain when `view.handle`
  /// belongs to this library; single copy when created by JavaScript).
  public static func fromDirect(_ view: exact_view) -> Table<Row>? {
    guard view.bytes.length >= slabHeaderBytes, let data = view.bytes.data else { return nil }
    let buf = UnsafeRawBufferPointer(start: data, count: view.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else { return nil }
    if view.handle != 0, let rawPtr = UnsafeRawPointer(bitPattern: UInt(view.handle)) {
      let box = Unmanaged<SlabBox>.fromOpaque(rawPtr).takeUnretainedValue()
      guard box.length == view.bytes.length && box.data == view.bytes.data else { return nil }
      return Table(slabBox: box)
    }
    return Table(slabBox: SlabBox(copying: buf, header: header))
  }

  /// Transfers one retained `SlabBox` view to Exact for direct-function return (`drop_view` frees).
  public func intoDirectView() -> exact_view {
    let box: SlabBox
    if let owned = storage as? SlabBox {
      box = owned
    } else {
      let hold = storage as! ExactHoldBox
      box = withExtendedLifetime(hold) {
        SlabBox(copying: hold.rawBuffer, header: hold.header)
      }
    }
    let handle = UInt64(UInt(bitPattern: Unmanaged.passRetained(box).toOpaque()))
    return exact_view(handle: handle, bytes: exact_bytes(data: box.data, length: box.length))
  }

  /// Converts this table into an outgoing source answer value (zero copy for both owned and Exact).
  public func intoValue() -> Value {
    if let box = storage as? SlabBox {
      return .slabBox(box)
    }
    return .exactHold(storage as! ExactHoldBox)
  }

  /// Converts this table into a zero-copy stream sample payload.
  public func intoStreamWire() -> StreamSampleWire {
    if let box = storage as? SlabBox {
      return .ownedView(box, isBytes: false)
    }
    return .exactHandle(storage as! ExactHoldBox, isBytes: false)
  }

  @inlinable
  internal var header: SlabHeader {
    if let box = storage as? SlabBox { return box.header }
    return (storage as! ExactHoldBox).header
  }

  @inlinable
  internal var rawBuffer: UnsafeRawBufferPointer {
    if let box = storage as? SlabBox { return box.rawBuffer }
    return (storage as! ExactHoldBox).rawBuffer
  }

  @inlinable @inline(__always) public var startIndex: Int { 0 }
  @inlinable @inline(__always) public var endIndex: Int { count }
  @inlinable @inline(__always) public var isEmpty: Bool { count == 0 }
  @inlinable public var byteCount: Int { rawBuffer.count }

  @inlinable @inline(__always)
  public var rows: Rows<Row> {
    Rows(rowsBase: rowsBase, pool: pool, owner: storage, count: count)
  }

  @inlinable @inline(__always)
  public subscript(index: Int) -> Row.RowRef {
    precondition(index >= 0 && index < count, "row index \(index) out of range 0..<\(count)")
    let rowBase = rowsBase!.advanced(by: index &* Row.rowStride)
    return Row.readRow(rowBase: rowBase, pool: pool, owner: storage)
  }

  @inlinable @inline(__always)
  public func get(_ index: Int) -> Row.RowRef? {
    guard index >= 0 && index < count else { return nil }
    return self[index]
  }

  @inlinable
  public func toArray() -> [Row] {
    rows.toArray()
  }

  /// Copies the raw IBSL v1 slab bytes.
  public func copyBytes() -> [UInt8] {
    withExtendedLifetime(storage) {
      Array(rawBuffer)
    }
  }

  /// Returns an editor for mutating rows; edits in place without copying when this `Table` holds
  /// the sole owned reference.
  public consuming func edit() -> TableEditor<Row> {
    var ref = (consume self).storage
    let unique = isKnownUniquelyReferenced(&ref)
    if let owned = ref as? SlabBox {
      if unique {
        return TableEditor(box: owned, inPlace: true)
      }
      return TableEditor(
        box: withExtendedLifetime(owned) {
          SlabBox(copying: owned.rawBuffer, header: owned.header)
        },
        inPlace: false
      )
    }
    let hold = ref as! ExactHoldBox
    return TableEditor(
      box: withExtendedLifetime(hold) {
        SlabBox(copying: hold.rawBuffer, header: hold.header)
      },
      inPlace: false
    )
  }
}

extension Table: ExactJSONEncodable where Row: ExactJSONEncodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeByte(0x5B)  // [
    for (index, row) in self.enumerated() {
      if index != 0 { writer.writeByte(0x2C) }
      try Row.toOwned(row).encodeJSON(into: &writer)
    }
    writer.writeByte(0x5D)  // ]
  }
}

extension Table: ExactJSONDecodable where Row: ExactJSONDecodable {
  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> Table<Row>
  {
    var builder = TableBuilder<Row>()
    try reader.readArray(path: &path) { _, r, p in
      let row = try Row.decodeJSON(from: &r, path: &p)
      try builder.push(row)
    }
    return builder.finish()
  }
}

/// Incrementally builds a typed IBSL v1 `Table<Row>` on any thread.
public struct TableBuilder<Row: ExactRow> {
  @usableFromInline internal var storage: SlabBuilderStorage
  @usableFromInline internal var rowCount = 0
  @usableFromInline internal var asciiOnly = true

  @inlinable
  public init(capacity: Int = 0) {
    let rowCap = capacity > 0 ? capacity * Row.rowStride : 0
    let poolCap = capacity > 0 ? capacity * 16 : 0
    self.storage = SlabBuilderStorage(rowCapacity: rowCap, poolCapacity: poolCap)
  }

  @inlinable public var count: Int { rowCount }
  @inlinable public var isEmpty: Bool { rowCount == 0 }

  @inlinable @inline(__always)
  public mutating func push(_ row: Row) throws {
    let nextCount = rowCount &+ 1
    guard UInt32(exactly: nextCount) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    if !isKnownUniquelyReferenced(&storage) {
      storage = storage.copy()
    }
    let stride = Row.rowStride
    let savedRowLen = storage.rowLen
    let savedPoolLen = storage.poolLen
    let rowPtr = storage.ensureRowSpace(stride)
    storage.rowLen = savedRowLen &+ stride
    do {
      try withUnsafeMutablePointer(to: &self.asciiOnly) { asciiPtr in
        var writer = SlabRowWriter(
          rowBase: rowPtr,
          rowStride: stride,
          pool: .builder(storage: storage, asciiOnly: asciiPtr)
        )
        try row.writeRow(into: &writer)
      }
    } catch {
      storage.rowLen = savedRowLen
      storage.poolLen = savedPoolLen
      throw error
    }
    rowCount = nextCount
  }

  @inlinable
  public mutating func finish() -> Table<Row> {
    if rowCount == 0 {
      return Table<Row>()
    }
    let rowsLen = storage.rowLen
    let poolLen = storage.poolLen
    let rowsOff = align8(slabHeaderBytes + rowCount * slabDirEntryBytes)
    let poolOff = align8(rowsOff + rowsLen)
    let poolEnd = poolOff + poolLen
    let total = align8(poolEnd)
    let header = SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOff,
      poolOffset: poolOff,
      poolEnd: poolEnd,
      flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    let box = SlabBox(uninitializedCapacity: total, length: total, header: header)
    writeDirectoryEntries(to: box.pointer, rowCount: rowCount)
    if rowsLen > 0, let src = storage.rowPtr {
      box.pointer.advanced(by: rowsOff).copyMemory(from: src, byteCount: rowsLen)
    }
    let rowsEnd = rowsOff + rowsLen
    if poolOff > rowsEnd {
      box.pointer.advanced(by: rowsEnd).initializeMemory(
        as: UInt8.self, repeating: 0, count: poolOff - rowsEnd)
    }
    if poolLen > 0, let src = storage.poolPtr {
      box.pointer.advanced(by: poolOff).copyMemory(from: src, byteCount: poolLen)
    }
    if total > poolEnd {
      box.pointer.advanced(by: poolEnd).initializeMemory(
        as: UInt8.self, repeating: 0, count: total - poolEnd)
    }
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(rowsOff),
      poolOffset: UInt32(poolOff),
      poolLen: UInt32(poolLen),
      totalBytes: UInt64(total)
    )
    storage.reset()
    rowCount = 0
    asciiOnly = true
    return Table(slabBox: box)
  }
}

/// Copy-on-write editor for an existing `Table<Row>`. Mutates in place when sole owner.
public struct TableEditor<Row: ExactRow> {
  private var box: SlabBox
  private var asciiOnly: Bool
  /// Whether this editor took sole ownership of the backing slab without copying.
  public let editedInPlace: Bool

  internal init(box: SlabBox, inPlace: Bool) {
    self.box = box
    self.asciiOnly = (box.header.flags & slabFlagASCIIOnly) != 0
    self.editedInPlace = inPlace
  }

  public var count: Int { box.header.rowCount }
  public var isEmpty: Bool { box.header.rowCount == 0 }

  public mutating func set(_ index: Int, _ row: Row) throws {
    guard index >= 0 && index < box.header.rowCount else {
      throw ExactError.code("E_TABLE", "row index \(index) out of range")
    }
    if !isKnownUniquelyReferenced(&box) {
      let prev = box
      box = withExtendedLifetime(prev) {
        SlabBox(copying: prev.rawBuffer, header: prev.header)
      }
    }
    let header = box.header
    var poolLen = header.poolEnd - header.poolOffset
    let neededEnd = align8(header.poolOffset + poolLen + row.utf8ByteCount)
    guard neededEnd <= slabMaxBytes else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    if neededEnd > box.capacity {
      box.grow(to: max(neededEnd, box.capacity * 2))
    }
    let rowPtr = box.pointer.advanced(by: header.rowsOffset + index * Row.rowStride)
    let poolBase = box.pointer.advanced(by: header.poolOffset)
    let poolCapacity = box.capacity - header.poolOffset
    try withUnsafeMutablePointer(to: &poolLen) { lenPtr in
      try withUnsafeMutablePointer(to: &self.asciiOnly) { asciiPtr in
        var writer = SlabRowWriter(
          rowBase: rowPtr,
          rowStride: Row.rowStride,
          pool: .direct(base: poolBase, capacity: poolCapacity, len: lenPtr, asciiOnly: asciiPtr)
        )
        try row.writeRow(into: &writer)
      }
    }
    let newTotal = align8(header.poolOffset + poolLen)
    if newTotal > box.length {
      // Zero padding tail after new pool end.
      let tailStart = header.poolOffset + poolLen
      if newTotal > tailStart {
        box.pointer.advanced(by: tailStart).initializeMemory(
          as: UInt8.self, repeating: 0, count: newTotal - tailStart)
      }
    }
    box.length = newTotal
    box.header = SlabHeader(
      rowCount: header.rowCount,
      rowsOffset: header.rowsOffset,
      poolOffset: header.poolOffset,
      poolEnd: header.poolOffset + poolLen,
      flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(header.rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(header.rowsOffset),
      poolOffset: UInt32(header.poolOffset),
      poolLen: UInt32(poolLen),
      totalBytes: UInt64(newTotal)
    )
  }

  public func finish() -> Table<Row> {
    Table(slabBox: box)
  }
}

extension Table: ExactStreamPayload {}

/// Validates and decodes an `exact_bytes` direct-function string argument.
public func readDirectString(_ bytes: exact_bytes) -> String? {
  if bytes.length == 0 { return "" }
  guard let data = bytes.data else { return nil }
  return decodeValidUTF8(UnsafeRawBufferPointer(start: data, count: bytes.length))
}

/// Transfers an owned UTF-8 `String` into an `exact_view` released by `exactDropViewCallback`.
public func intoDirectStringView(_ text: String) -> exact_view {
  intoDirectBytesView(Array(text.utf8))
}

public func intoDirectBytesView(_ text: [UInt8]) -> exact_view {
  if text.isEmpty {
    return exact_view(handle: 0, bytes: exact_bytes(data: nil, length: 0))
  }
  let box = SlabBox(copying: text)
  let ptr = Unmanaged.passRetained(box).toOpaque()
  let handle = UInt64(UInt(bitPattern: ptr))
  return exact_view(
    handle: handle,
    bytes: exact_bytes(
      data: UnsafePointer(box.pointer.assumingMemoryBound(to: UInt8.self)),
      length: box.length
    )
  )
}
