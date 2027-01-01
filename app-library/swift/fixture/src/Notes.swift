// One small app library in Swift, matching `app-library/fixtures/src/lib.rs` and `notes.c`.

import CExactLibrary
@_spi(ExactTesting) import ExactApp

private let notesURL = "https://notes.test/notes"
private let typesDigest = "notes-1"

private let sourceNames = [
  "addNote",
  "putNote",
  "readNotes",
  "count",
  "sum",
  "crash",
  "addThenCrash",
  "signOut",
  "reading",
  "fanOut",
  "spawnWork",
  "makeTable",
  "echoTable",
]

/// A Swift trap ends the process rather than failing only the library, so `crash` and
/// `addThenCrash` throw a non-`ExactError` error that `ExactApp` turns into a failed turn.
private struct Crash: Error {}

private final class AtomicFlag: @unchecked Sendable {
  private let box = ExactLockedBox(false)

  func set() {
    box.withLock { $0 = true }
  }

  func get() -> Bool {
    box.withLock { $0 }
  }
}

private struct BestResult {
  var total: Double
  var active: UInt32
  var row: UInt32
}

/// `price * quantity` over the active rows of a table in the format of `js/value/src/slab.rs`.
private func bestOf(_ table: UnsafeRawBufferPointer) -> BestResult {
  guard table.count >= 44, let base = table.baseAddress else {
    return BestResult(total: 0, active: 0, row: 0)
  }
  let count = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 24, as: UInt32.self))
  let stride = Int(UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 28, as: UInt32.self)))
  let rowsOffset = Int(
    UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 40, as: UInt32.self))
  )
  guard count == 0 || (stride >= 20 && rowsOffset + Int(count - 1) * stride + 20 <= table.count)
  else {
    return BestResult(total: 0, active: 0, row: 0)
  }
  var total = 0.0
  var active: UInt32 = 0
  var bestRow: UInt32 = 0
  var most = -Double.infinity
  var at = rowsOffset
  for row in 0..<count {
    if UInt32(littleEndian: base.loadUnaligned(fromByteOffset: at + 16, as: UInt32.self)) != 0 {
      let price = Double(
        bitPattern: UInt64(
          littleEndian: base.loadUnaligned(fromByteOffset: at, as: UInt64.self)
        )
      )
      let quantity = Double(
        bitPattern: UInt64(
          littleEndian: base.loadUnaligned(fromByteOffset: at + 8, as: UInt64.self)
        )
      )
      let value = price * quantity
      total += value
      active &+= 1
      if value > most {
        most = value
        bestRow = row
      }
    }
    at &+= stride
  }
  return BestResult(total: total, active: active, row: bestRow)
}

private final class Notes: App {
  private var count: UInt32 = 0
  private let afterFailure: Bool
  private let closing = AtomicFlag()
  /// Whether `sum` has read its table once.
  private let reading = AtomicFlag()

  init(afterFailure: Bool) {
    self.afterFailure = afterFailure
  }

  /// Ends the thread of `sum`, which the library waits for before it closes.
  func close() {
    closing.set()
  }

  func call(source: String, args: [Value], tables: [RawTable]) async throws -> Value {
    switch (source, args.count, tables.count) {
    case ("addNote", 1, 0):
      guard case .text(let title) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      return try await add(title)

    case ("putNote", 2, 0):
      guard case .text(let title) = args[0], case .text(let token) = args[1] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      return try await put(title, token: token)

    case ("readNotes", 0, 0):
      return try answer(try await HTTP.get(notesURL).send())

    case ("count", 0, 0):
      count += 1
      return .record([.number(Double(count)), .bool(afterFailure)])

    case ("sum", 1, 1):
      guard case .number(let rounds) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      let kept = try await tables[0].keep()
      return try await sum(rounds: UInt32(rounds), table: kept)

    case ("reading", 0, 0):
      return .bool(reading.get())

    case ("crash", 0, 0):
      // A Swift trap ends the process, so throw an error that ExactApp turns into a failed turn.
      throw Crash()

    case ("addThenCrash", 1, 0):
      guard case .text(let title) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      _ = try await add(title)
      throw Crash()

    case ("signOut", 0, 0):
      try ExactApp.reopen()
      return .unit

    case ("fanOut", 1, 0):
      guard case .number(let n) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      let count = Int(n)
      let ok = try await withThrowingTaskGroup(of: Int.self) { group in
        for _ in 0..<count {
          group.addTask {
            let reply = try await HTTP.get(notesURL).timeout(milliseconds: 2500).send()
            return reply.status == 200 ? 1 : 0
          }
        }
        var sum = 0
        for try await one in group {
          sum += one
        }
        return sum
      }
      return .number(Double(ok))

    case ("spawnWork", 0, 0):
      try ExactApp.spawn {
        _ = try? await HTTP.get("https://notes.test/bg").noTimeout().send()
      }
      return try answer(try await HTTP.get("https://notes.test/fg").send())

    case ("makeTable", 1, 0):
      guard case .number(let size) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      let len = Int(size)
      var bytes = [UInt8](repeating: 0, count: len)
      for i in 0..<len {
        bytes[i] = UInt8(i % 251)
      }
      return .table(bytes)

    case ("echoTable", 1, 1):
      guard case .number(let across) = args[0] else {
        throw ExactError.code("E_ARGUMENTS", source)
      }
      if across == 0 {
        return .passThrough(tables[0])
      }
      let kept = try await tables[0].keep()
      _ = try await HTTP.get(notesURL).send()
      return .passThrough(kept)

    default:
      throw ExactError.code("E_ARGUMENTS", source)
    }
  }

  private func add(_ title: String) async throws -> Value {
    if title.isEmpty {
      throw ExactError.code("E_EMPTY", "A title is required")
    }
    return try answer(
      try await HTTP.post(notesURL, body: title).header("Content-Type", "text/plain").send())
  }

  private func put(_ title: String, token: String) async throws -> Value {
    let reply = try await HTTP.request("PUT", notesURL)
      .header("Authorization", token)
      .header("X-Tag", "a")
      .header("X-Tag", "b")
      .body(title)
      .send()
    let body = try reply.text()
    let etag = reply.header("etag") ?? ""
    let headers = reply.headers.map { Value.list([.text($0.name), .text($0.value)]) }
    return .record([.number(Double(reply.status)), .text(body), .text(etag), .list(headers)])
  }

  private func answer(_ reply: HTTP.Reply) throws -> Value {
    let body = try reply.text()
    return .record([.number(Double(reply.status)), .text(body)])
  }

  /// Reads the table on another thread `rounds` times, or until the library closes for 0.
  private func sum(rounds: UInt32, table: Kept) async throws -> Value {
    let closing = self.closing
    let reading = self.reading
    let waker = try ExactApp.waker()
    let total = try await thread {
      var round: UInt32 = 0
      while true {
        let total = table.withUnsafeBytes { bestOf($0).total }
        reading.set()
        round &+= 1
        if round == rounds || closing.get() {
          return total
        }
        waker.wake()
      }
    }
    return .number(total)
  }
}

private let bestCallback:
  @convention(c) (UnsafePointer<exact_view>?, UnsafeMutableRawPointer?) -> Int32 = { table, out in
    guard let table, let out else { return 1 }
    let bytes = table.pointee.bytes
    let buffer =
      bytes.length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: bytes.data, count: bytes.length)
    let result = bestOf(buffer)
    out.storeBytes(of: result.total, toByteOffset: 0, as: Double.self)
    out.storeBytes(of: result.active, toByteOffset: 8, as: UInt32.self)
    out.storeBytes(of: result.row, toByteOffset: 12, as: UInt32.self)
    return 0
  }

private enum NotesLibrary {
  static let table: LibraryTable = {
    var exports = sourceNames.map { Export.source($0, digest: typesDigest) }
    exports.append(.function("best", digest: typesDigest))
    let bestPtr = unsafeBitCast(bestCallback, to: UnsafeRawPointer.self)
    return makeLibrary(
      exports: Export.encode(exports),
      functions: [bestPtr],
      open: { host in ExactApp.open(Notes.self, host: host) }
    )
  }()
}

private enum NotesSerialLibrary {
  static let table: LibraryTable = {
    var exports = sourceNames.map { Export.source($0, digest: typesDigest) }
    exports.append(.function("best", digest: typesDigest))
    let bestPtr = unsafeBitCast(bestCallback, to: UnsafeRawPointer.self)
    return makeLibrary(
      exports: Export.encode(exports),
      functions: [bestPtr],
      open: { host in ExactApp.openSerialFallback(Notes.self, host: host) }
    )
  }()
}

@_cdecl("exact_library_notes_swift")
public func exactLibraryNotesSwift(_: UnsafePointer<exact_platform>?) -> UnsafePointer<
  exact_library
> {
  NotesLibrary.table.pointer
}

@_cdecl("exact_library_notes_serial_swift")
public func exactLibraryNotesSerialSwift(_: UnsafePointer<exact_platform>?) -> UnsafePointer<
  exact_library
> {
  NotesSerialLibrary.table.pointer
}
