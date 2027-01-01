// Low-level turn table (`RawTable`) and explicit kept table (`Kept`) held by Exact (LLP 1279 D4).
//
// `RawTable` is valid only during the turn that delivered it. Typed app code receives `Table<Row>`
// (in `Slab.swift`), which automatically keeps an incoming table if held past its turn.

import CExactLibrary

/// Non-`ExactError` failure for invalid table access so `runCall` ends the library, matching Rust.
internal struct TableError: Error, CustomStringConvertible {
  let description: String
}

/// A raw byte-level table that Exact holds for one turn. Read it in place during that turn, or
/// `keep()` it for longer.
public struct RawTable: @unchecked Sendable {
  internal let opening: UInt64
  internal let turn: UInt64
  internal let handle: UInt64
  internal let bytes: exact_bytes

  internal init(opening: UInt64, turn: UInt64, handle: UInt64, bytes: exact_bytes) {
    self.opening = opening
    self.turn = turn
    self.handle = handle
    self.bytes = bytes
  }

  public var count: Int {
    bytes.length
  }

  public var isEmpty: Bool {
    bytes.length == 0
  }

  /// Reads the table's bytes in place. Ends the library if the turn that brought it has ended,
  /// if the library is closing, or if called off the library's turn thread.
  public func read<T>(_ body: (UnsafeRawBufferPointer) throws -> T) throws -> T {
    try readRange(0..<bytes.length, body)
  }

  /// Reads `range` of the table in place. Ends the library if the turn has ended or `range` is
  /// outside `0..<count`.
  public func readRange<T>(_ range: Range<Int>, _ body: (UnsafeRawBufferPointer) throws -> T)
    throws -> T
  {
    _ = try validatedRuntime()
    if exactIsWasm && bytes.data == nil {
      return try readRangeWasm(handle: handle, totalLength: bytes.length, range: range, body)
    }
    let slice = try sliceBuffer(base: bytes.data, length: bytes.length, range: range)
    return try body(slice)
  }

  /// Asks Exact in this turn to hold the table for longer. The answer arrives in a later turn.
  /// Ends the library immediately if the turn that brought the table has already ended.
  public func keep() async throws -> Kept {
    let runtime = try validatedRuntime()
    return try await runtime.keep(handle: handle, bytes: bytes)
  }

  private func validatedRuntime() throws -> Runtime {
    guard let runtime = currentRuntimeOnTurnThread(),
      runtime.opening == opening,
      runtime.turn == turn
    else {
      throw TableError(description: "this table was good for an earlier turn; keep it")
    }
    return runtime
  }
}

/// A kept raw table that any thread can read in place. The library does not finish closing before
/// the last copy is gone.
public struct Kept: Sendable, Equatable {
  private let hold: Hold

  internal init(hold: Hold) {
    self.hold = hold
  }

  internal var handle: UInt64 {
    hold.handle
  }

  public static func == (lhs: Kept, rhs: Kept) -> Bool {
    lhs.hold === rhs.hold
  }

  public var count: Int {
    hold.length
  }

  public var isEmpty: Bool {
    hold.length == 0
  }

  public func withUnsafeBytes<T>(_ body: (UnsafeRawBufferPointer) throws -> T) rethrows -> T {
    if exactIsWasm && hold.data == nil {
      return try withExtendedLifetime(hold) {
        if hold.length == 0 {
          return try body(UnsafeRawBufferPointer(start: nil, count: 0))
        }
        let ptr = UnsafeMutablePointer<UInt8>.allocate(capacity: hold.length)
        defer { ptr.deallocate() }
        guard exactWasmRead(handle: hold.handle, from: 0, length: hold.length, into: ptr) else {
          return try body(UnsafeRawBufferPointer(start: nil, count: 0))
        }
        return try body(UnsafeRawBufferPointer(start: ptr, count: hold.length))
      }
    }
    return try withExtendedLifetime(hold) {
      let buffer =
        hold.length == 0
        ? UnsafeRawBufferPointer(start: nil, count: 0)
        : UnsafeRawBufferPointer(start: hold.data, count: hold.length)
      return try body(buffer)
    }
  }

  /// Reads `range` of the kept table in place. Ends the library if `range` is outside `0..<count`.
  public func readRange<T>(_ range: Range<Int>, _ body: (UnsafeRawBufferPointer) throws -> T)
    throws -> T
  {
    try withExtendedLifetime(hold) {
      if exactIsWasm && hold.data == nil {
        return try readRangeWasm(
          handle: hold.handle, totalLength: hold.length, range: range, body)
      }
      let slice = try sliceBuffer(base: hold.data, length: hold.length, range: range)
      return try body(slice)
    }
  }
}

private func readRangeWasm<T>(
  handle: UInt64,
  totalLength: Int,
  range: Range<Int>,
  _ body: (UnsafeRawBufferPointer) throws -> T
) throws -> T {
  guard range.lowerBound >= 0 && range.upperBound <= totalLength else {
    throw TableError(
      description:
        "range \(range.lowerBound)..<\(range.upperBound) is outside table of \(totalLength) bytes"
    )
  }
  if range.isEmpty {
    return try body(UnsafeRawBufferPointer(start: nil, count: 0))
  }
  let ptr = UnsafeMutablePointer<UInt8>.allocate(capacity: range.count)
  defer { ptr.deallocate() }
  guard exactWasmRead(handle: handle, from: range.lowerBound, length: range.count, into: ptr)
  else {
    throw TableError(description: "Exact refused to read table handle \(handle)")
  }
  return try body(UnsafeRawBufferPointer(start: ptr, count: range.count))
}

private func sliceBuffer(
  base: UnsafePointer<UInt8>?,
  length: Int,
  range: Range<Int>
) throws -> UnsafeRawBufferPointer {
  guard range.lowerBound >= 0 && range.upperBound <= length else {
    throw TableError(
      description:
        "range \(range.lowerBound)..<\(range.upperBound) is outside table of \(length) bytes"
    )
  }
  if range.isEmpty {
    return UnsafeRawBufferPointer(start: nil, count: 0)
  }
  guard let base else {
    throw TableError(description: "table has no backing bytes")
  }
  return UnsafeRawBufferPointer(start: base.advanced(by: range.lowerBound), count: range.count)
}
