// Test-only Swift apps exercising ExactApp's executor, batch limits, table rules, and value codec.

import CExactLibrary
@_spi(ExactTesting) import ExactApp

private func currentTid() -> UInt64 {
  exactCurrentThreadID()
}

private struct ProbeState {
  var readAtClose: Int32 = -1
  var deinitCount: UInt32 = 0
  var bgFinished: Bool = false
  var bgBytesOk: Bool = false
}

private final class TestProbe: @unchecked Sendable {
  private let state = ExactLockedBox(ProbeState())

  func setReadAtClose(_ ok: Bool) {
    state.withLock { $0.readAtClose = ok ? 1 : 0 }
  }

  func takeReadAtClose() -> Int32 {
    state.withLock {
      let value = $0.readAtClose
      $0.readAtClose = -1
      return value
    }
  }

  func resetCloseProbes() {
    state.withLock {
      $0.deinitCount = 0
      $0.bgFinished = false
      $0.bgBytesOk = false
    }
  }

  func recordDeinit() {
    state.withLock { $0.deinitCount += 1 }
  }

  func loadDeinitCount() -> UInt32 {
    state.withLock { $0.deinitCount }
  }

  func recordBgDone(bytesOk: Bool) {
    state.withLock {
      $0.bgFinished = true
      $0.bgBytesOk = bytesOk
    }
  }

  func loadBgStatus() -> Int32 {
    state.withLock { !$0.bgFinished ? 0 : ($0.bgBytesOk ? 2 : 1) }
  }
}

private final class AtomicFlag: @unchecked Sendable {
  private let box = ExactLockedBox(false)

  func set() {
    box.withLock { $0 = true }
  }

  func get() -> Bool {
    box.withLock { $0 }
  }
}

/// Test-only probe read by Rust tests after `close()`. Not part of `ExactApp`.
private let probe = TestProbe()

private struct StopEarly: Error {}
private struct CarelessCrash: Error {}

private final class Careless: App {
  private var heldTable: RawTable?
  private var closeCheckTable: RawTable?
  private var lentOutcome: Result<Value, any Error>?
  private var borrower: CheckedContinuation<Value, any Error>?
  private var trackDeinit = false
  private let closing = AtomicFlag()
  private let bgEntered = AtomicFlag()
  private let rules = Rules()

  init(afterFailure: Bool) {}

  func close() {
    closing.set()
    if let borrower = self.borrower {
      self.borrower = nil
      borrower.resume(throwing: CancellationError())
    }
    if let table = closeCheckTable {
      closeCheckTable = nil
      let ok = (try? table.read { $0.count }) != nil
      probe.setReadAtClose(ok)
    }
  }

  deinit {
    if trackDeinit {
      probe.recordDeinit()
    }
  }

  func call(source: String, args: [Value], tables: [RawTable]) async throws -> Value {
    switch source {
    case "keep twice":
      let table = tables[0]
      let keptTwo: Kept = try await {
        async let first = table.keep()
        async let second = table.keep()
        _ = try await first
        return try await second
      }()
      // `first` has left scope, so a premature `EXACT_RELEASE` would free `table` before the
      // reply arrives on the next turn.
      _ = try? await HTTP.get("https://notes.test/").send()
      let total = keptTwo.withUnsafeBytes { bytes -> Int in
        guard let base = bytes.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
        var sum = 0
        for i in 0..<bytes.count { sum += Int(base[i]) }
        return sum
      }
      return .number(Double(total))

    case "keep and cancel":
      let table = tables[0]
      async let keptTwo = table.keep()
      // Start a second concurrent `keep()` in this same turn, then cancel it before the turn
      // ends so Exact receives one `EXACT_KEEP` and `EXACT_KEPT` finds one live waiter.
      do {
        try await withThrowingTaskGroup(of: Void.self) { group in
          group.addTask {
            _ = try await table.keep()
          }
          group.addTask {
            await Task.yield()
            throw StopEarly()
          }
          for try await _ in group {}
        }
      } catch is StopEarly {}
      let kept = try await keptTwo
      _ = try? await HTTP.get("https://notes.test/").send()
      let total = kept.withUnsafeBytes { bytes -> Int in
        guard let base = bytes.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
        var sum = 0
        for i in 0..<bytes.count { sum += Int(base[i]) }
        return sum
      }
      return .number(Double(total))

    case "send":
      for _ in 0..<3 {
        _ = try await HTTP.get("https://notes.test/").send()
      }
      return .number(3)

    case "sign out":
      try ExactApp.reopen()
      return .number(0)

    case "spin":
      while !Task.isCancelled {
        await Task.yield()
      }
      return .number(0)

    case "spin uncooperative":
      while true {
        await Task.yield()
      }

    case "large":
      return .text(String(repeating: "x", count: 18 << 20))

    case "large post":
      let body = [UInt8](repeating: 42, count: 18 << 20)
      let reply = try await HTTP.post("https://notes.test/", body: body).send()
      return .number(Double(reply.status))

    case "keep large":
      let kept = try await tables[0].keep()
      _ = try await HTTP.get("https://notes.test/").send()
      return .number(Double(kept.count))

    case "deep":
      let depth = args.first?.number.map(Int.init) ?? 100
      var value: Value = .unit
      for _ in 0..<depth {
        value = .some(value)
      }
      return value

    case "crash":
      throw CarelessCrash()

    case "noop":
      return .unit

    case "keep and wait":
      let kept = try await tables[0].keep()
      _ = try await HTTP.get("https://notes.test/").send()
      return .number(Double(kept.count))

    case "track deinit":
      trackDeinit = true
      return .unit

    case "bg kept task":
      // Unstructured Task holding Kept, awaited by this call. When `close()` runs,
      // `close()` must signal the app and wait until the Task finishes reading `kept`
      // and this call drops its own copy of `kept`.
      let kept = try await tables[0].keep()
      let closing = self.closing
      let bgEntered = self.bgEntered
      let task = Task.detached { () -> Bool in
        bgEntered.set()
        var ok = true
        while !closing.get() {
          ok = ok && Self.verifyBytes(kept, expected: 0x5a)
        }
        // Keep scanning for a deterministic number of passes after close starts so an
        // early return from `close()` is immediately caught.
        for _ in 0..<500 {
          ok = ok && Self.verifyBytes(kept, expected: 0x5a)
        }
        probe.recordBgDone(bytesOk: ok)
        return ok
      }
      let ok = await task.value
      return .bool(ok)

    case "bg kept detached":
      // Fire-and-forget detached Task reading Kept until close, tested beside an
      // uncooperative spinning call.
      let kept = try await tables[0].keep()
      let closing = self.closing
      let bgEntered = self.bgEntered
      Task.detached {
        bgEntered.set()
        var ok = true
        while !closing.get() {
          ok = ok && Self.verifyBytes(kept, expected: 0x5a)
        }
        for _ in 0..<500 {
          ok = ok && Self.verifyBytes(kept, expected: 0x5a)
        }
        probe.recordBgDone(bytesOk: ok)
      }
      return .unit

    case "bg entered":
      return .bool(bgEntered.get())

    case "lend":
      let outcome: Result<Value, any Error>
      do {
        _ = try await HTTP.get("https://notes.test/").send()
        outcome = .success(.unit)
      } catch {
        outcome = .failure(error)
      }
      if let borrower = self.borrower {
        self.borrower = nil
        borrower.resume(with: outcome)
      } else {
        self.lentOutcome = outcome
      }
      return .unit

    case "borrow":
      if let outcome = self.lentOutcome {
        self.lentOutcome = nil
        return try outcome.get()
      }
      return try await withCheckedThrowingContinuation { continuation in
        self.borrower = continuation
      }

    case "flood":
      let count = args.first?.number.map(Int.init) ?? 40_000
      try await withThrowingTaskGroup(of: Void.self) { group in
        for _ in 0..<count {
          group.addTask {
            _ = try await HTTP.get("https://notes.test/").send()
          }
        }
        for try await _ in group {}
      }
      return .number(0)

    case "burst":
      try await withThrowingTaskGroup(of: Void.self) { group in
        for _ in 0..<5 {
          group.addTask {
            _ = try await HTTP.get("https://notes.test/").send()
          }
        }
        for try await _ in group {}
      }
      return .number(5)

    case "hold":
      heldTable = tables[0]
      let length = try tables[0].read { $0.count }
      return .number(Double(length))

    case "hold for close":
      closeCheckTable = tables[0]
      let length = try tables[0].read { $0.count }
      return .number(Double(length))

    case "read stale":
      guard let table = heldTable else {
        throw ExactError.code("E_MISSING", "no table held")
      }
      let length = try table.read { $0.count }
      return .number(Double(length))

    case "keep stale":
      guard let table = heldTable else {
        throw ExactError.code("E_MISSING", "no table held")
      }
      _ = try await table.keep()
      return .number(0)

    case "read on thread":
      let table = tables[0]
      let count = try await thread {
        try table.read { $0.count }
      }
      return .number(Double(count))

    case "reopen off thread":
      try await thread {
        try ExactApp.reopen()
      }
      return .unit

    case "reopen off task":
      let task = Task.detached {
        try ExactApp.reopen()
      }
      try await task.value
      return .unit

    case "read range":
      let table = tables[0]
      let (baseAddr, subAddr, subBytes) = try table.read { whole -> (UInt, UInt, [UInt8]) in
        let base = UInt(bitPattern: whole.baseAddress)
        return try table.readRange(10..<26) { slice in
          (base, UInt(bitPattern: slice.baseAddress), Array(slice))
        }
      }
      let kept = try await table.keep()
      let keptBase = kept.withUnsafeBytes { UInt(bitPattern: $0.baseAddress) }
      let (keptSub, keptBytes) = try kept.readRange(10..<26) { slice in
        (UInt(bitPattern: slice.baseAddress), Array(slice))
      }
      let sum = subBytes.reduce(0) { $0 + Int($1) }
      return .record([
        .bool(table.count == 64 && !table.isEmpty),
        .bool(kept.count == 64 && !kept.isEmpty),
        .bool(subAddr == baseAddr + 10),
        .bool(keptSub == keptBase + 10),
        .bool(subBytes == keptBytes),
        .number(Double(sum)),
      ])

    case "bad range":
      _ = try tables[0].readRange(0..<100) { $0.count }
      return .unit

    case "thread panic":
      let v: Int = try await thread {
        throw CarelessCrash()
      }
      return .number(Double(v))

    case "thread exact error":
      let v: Int = try await thread {
        throw ExactError.code("E_CUSTOM", "from thread")
      }
      return .number(Double(v))

    case "platform main":
      let callerTid = currentTid()
      let (onUi, kindTag, winAddr, vcAddr) = try await Platform.mainThread { handles in
        let isOtherThread = currentTid() != callerTid
        let kind: Double
        switch handles.kind {
        case .ios: kind = 1
        case .macos: kind = 2
        default: kind = 0
        }
        let win = UInt(bitPattern: handles.rawMacOSWindow)
        let vc = UInt(bitPattern: handles.rawIOSViewController)
        return (isOtherThread, kind, win, vc)
      }
      return .record([
        .bool(onUi),
        .number(kindTag),
        .number(Double(winAddr)),
        .number(Double(vcAddr)),
      ])

    case "thread checks":
      let entryTid = currentTid()
      let helperTid = await asyncHelper()
      await Task.yield()
      let afterYieldTid = currentTid()
      async let childTidValue = currentTid()
      let asyncLetTid = await childTidValue
      let groupTid = await withTaskGroup(of: UInt64.self) { group in
        group.addTask { currentTid() }
        var found: UInt64 = 0
        for await tid in group { found = tid }
        return found
      }
      _ = try await HTTP.get("https://notes.test/").send()
      let afterHttpTid = currentTid()
      let workerTid = try await thread { currentTid() }
      let afterThreadTid = currentTid()
      // An unstructured Task started by the author runs on the global pool; awaiting it
      // wakes Exact via `host.wake` and resumes on the turn thread.
      let authorTask = Task { () -> UInt64 in
        currentTid()
      }
      let authorTaskTid = await authorTask.value
      let afterAuthorTaskTid = currentTid()
      return .record([
        .bool(helperTid == entryTid),
        .bool(afterYieldTid == entryTid),
        .bool(asyncLetTid == entryTid),
        .bool(groupTid == entryTid),
        .bool(afterHttpTid == entryTid),
        .bool(workerTid != entryTid),
        .bool(afterThreadTid == entryTid),
        .bool(authorTaskTid != entryTid),
        .bool(afterAuthorTaskTid == entryTid),
        .number(Double(entryTid & 0xFFFF_FFFF)),
      ])

    case "svc begin task":
      let task = try await Life.beginBackgroundTask(name: "save")
      task.end()
      return .number(Double(task.remaining?.components.seconds ?? 0))

    case "svc open picked":
      let handle = try await Files.openPicked("tok-1")
      handle.close()
      return .unit

    case "svc watch first":
      let watcher = try await Files.watch("/tmp/watch-dir")
      defer { watcher.stop() }
      for await ev in watcher {
        return .text("\(ev.kind):\(ev.path)")
      }
      return .text("closed")

    case "svc with timeout fast":
      let v: Int = try await withTimeout(milliseconds: 60_000) {
        _ = try await HTTP.get("https://notes.test/").send()
        return 7
      }
      return .number(Double(v))

    case "svc secrets get":
      _ = try await Secrets.read("k")
      return .unit

    case "5bc ws roundtrip":
      let sock = try await Socket.connect("wss://chat.test/live")
        .header("X-Client", "swift")
        .protocol("chat.v1")
        .open()
      let (tx, rx) = sock.split()
      try await tx.sendText("hi-ws")
      try await tx.sendBinary([1, 2, 3])
      try await tx.flush()
      guard case .text(let first) = try await rx.recv() else {
        throw ExactError.code("E_MSG", "expected text")
      }
      var collected: [String] = [first]
      for try await msg in rx {
        if case .text(let s) = msg {
          collected.append(s)
          break
        }
      }
      let info = try await tx.close(code: 4001, reason: "bye")
      return .text(
        "\(sock.protocol):\(sock.header("x-server") ?? ""):\(collected.joined(separator: ",")):\(info.code):\(info.reason)"
      )

    case "5bc http stream upload":
      let (tx, body) = HTTP.bodyChannel()
      try ExactApp.spawn {
        try? await tx.send("part1-")
        try? await tx.send("part2")
        tx.close()
      }
      var progressSeen: [UInt64] = []
      let reply = try await HTTP.post("https://api.test/up")
        .bodyStream(body)
        .onProgress { p in progressSeen.append(p.bytesDone) }
        .open()
      var parts: [String] = []
      for try await chunk in reply {
        parts.append(String(decoding: chunk, as: UTF8.self))
      }
      return .text(
        "\(reply.status):\(reply.header("x-mode") ?? ""):\(parts.joined()):\(progressSeen.count)")

    case "5bc http save file":
      let saved = try await HTTP.get("https://api.test/dl")
        .saveToFile("out.bin")
      return .text("\(saved.status):\(saved.bytesWritten)")

    case "5bc transfer":
      let events = try HTTP.transferEvents()
      let info = try await HTTP.backgroundDownload("https://api.test/f", to: "f.bin")
        .id("t-1")
        .start()
      var doneStatus: UInt16 = 0
      for await ev in events {
        if case .completed(let id, let st, _, _, _) = ev, id == "t-1" {
          doneStatus = st
          break
        }
      }
      events.cancel()
      return .text("\(info.id):\(doneStatus)")

    case "5bc packages":
      let (val, views) = try await Packages.call(
        package: "@exact/device", operation: "getInfo", args: .list([]))
      let sub = try Packages.subscribe(
        package: "@exact/device", event: "network", args: .list([])
      ) { v, _ in v.text }
      var evText = ""
      for try await item in sub {
        evText = item
        break
      }
      sub.cancel()
      return .text("\(val.text ?? ""):\(views.count):\(evText)")

    case "5bc platform cancel":
      _ = try await Platform.mainThread { _ in
        probe.setReadAtClose(true)
        return 1
      }
      return .unit

    case "5bc stream every":
      let out = try EveryStream<Double>._openForCurrentCall(capacity: 2)
      var deadlockCode = ""
      do {
        try out.sendBlocking(0.0)
      } catch let err as ExactError {
        deadlockCode = err.code
      }
      guard deadlockCode == "E_WOULD_DEADLOCK" else {
        throw ExactError.code("E_TEST", "expected E_WOULD_DEADLOCK, got \(deadlockCode)")
      }
      try await out.send(1.0)
      try await out.send(2.0)
      // Third send from background OS thread blocks until host grants demand!
      try await thread {
        try out.sendBlocking(3.0)
      }
      out.close()
      return .streamDone

    case "5bc stream bytes":
      let out = try Stream<Bytes>._openForCurrentCall()
      try out.push(Bytes("zero-copy-bytes"))
      // Let ARC deinit close the stream without calling `out.close()`!
      return .streamDone

    case "5bc ping":
      return .text("pong")

    case "5bc refresh":
      let r = try refresher()
      try await thread {
        r.refresh("notes")
        r.refreshMany(["a", "b"])
      }
      return .text("refreshed")

    default:
      return try await rules.call(source: source)
    }
  }

  private func asyncHelper() async -> UInt64 {
    currentTid()
  }

  private static func verifyBytes(_ kept: Kept, expected: UInt8) -> Bool {
    kept.withUnsafeBytes { bytes in
      guard let base = bytes.baseAddress?.assumingMemoryBound(to: UInt8.self) else {
        return bytes.count == 0
      }
      for i in 0..<bytes.count where base[i] != expected {
        return false
      }
      return bytes.count > 0
    }
  }
}

private final class Waiting: App {
  init(afterFailure: Bool) {}

  func call(source: String, args: [Value], tables: [RawTable]) async throws -> Value {
    if source == "jobs" {
      return .number(Double(ExactApp.lastTurnJobCount()))
    }
    _ = try await HTTP.get("https://notes.test/").send()
    return .unit
  }
}

private enum CarelessLibrary {
  static let table: LibraryTable = makeLibrary(
    exports: Export.encode([
      .source("notes", digest: ""),
      .source("a", digest: ""),
      .source("b", digest: ""),
    ]),
    functions: [],
    open: { host in ExactApp.open(Careless.self, host: host) }
  )
}

private enum WaitingLibrary {
  static let table: LibraryTable = makeLibrary(
    exports: Export.encode([]),
    functions: [],
    open: { host in ExactApp.open(Waiting.self, host: host) }
  )
}

@_cdecl("exact_library_careless_swift")
public func exactLibraryCarelessSwift(_: UnsafePointer<exact_platform>?) -> UnsafePointer<
  exact_library
> {
  CarelessLibrary.table.pointer
}

@_cdecl("exact_library_waiting_swift")
public func exactLibraryWaitingSwift(_: UnsafePointer<exact_platform>?) -> UnsafePointer<
  exact_library
> {
  WaitingLibrary.table.pointer
}

@_cdecl("swift_careless_take_read_at_close")
public func swiftCarelessTakeReadAtClose() -> Int32 {
  probe.takeReadAtClose()
}

@_cdecl("swift_careless_reset_close_probes")
public func swiftCarelessResetCloseProbes() {
  probe.resetCloseProbes()
}

@_cdecl("swift_careless_deinit_count")
public func swiftCarelessDeinitCount() -> UInt32 {
  probe.loadDeinitCount()
}

@_cdecl("swift_careless_bg_status")
public func swiftCarelessBgStatus() -> Int32 {
  probe.loadBgStatus()
}

/// Decodes `input` with `ExactApp.Value` and re-encodes it into `out`. Returns the encoded byte
/// count, or -1 if decoding failed or `out` is too small.
@_cdecl("swift_value_roundtrip")
public func swiftValueRoundtrip(
  _ input: UnsafePointer<UInt8>?,
  _ inputLength: Int,
  _ out: UnsafeMutablePointer<UInt8>?,
  _ outCapacity: Int
) -> Int {
  let buffer =
    inputLength == 0
    ? UnsafeRawBufferPointer(start: nil, count: 0)
    : UnsafeRawBufferPointer(start: input, count: inputLength)
  guard let decoded = Value.decode(buffer), let encoded = try? decoded.encoded() else { return -1 }
  guard encoded.count <= outCapacity else { return -1 }
  if !encoded.isEmpty, let out {
    encoded.withUnsafeBytes { src in
      if let base = src.baseAddress {
        UnsafeMutableRawPointer(out).copyMemory(from: base, byteCount: encoded.count)
      }
    }
  }
  return encoded.count
}

/// Encodes the same sample record as `app-library/sdk/src/value.rs` into `out`.
@_cdecl("swift_value_encode_sample")
public func swiftValueEncodeSample(
  _ out: UnsafeMutablePointer<UInt8>?,
  _ outCapacity: Int
) -> Int {
  let sample = Value.record([
    .number(-1.5),
    .bool(true),
    .text("héllo"),
    .unit,
    .none,
    .some(.list([.text(""), .number(9e15)])),
  ])
  guard let encoded = try? sample.encoded(), encoded.count <= outCapacity else { return -1 }
  if let out {
    encoded.withUnsafeBytes { src in
      if let base = src.baseAddress {
        UnsafeMutableRawPointer(out).copyMemory(from: base, byteCount: encoded.count)
      }
    }
  }
  return encoded.count
}
