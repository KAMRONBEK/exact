// Feeds wire.json's events through ObserveService and prints the metrics and logs
// bodies it would send, as {"metrics": …, "logs": …}. wire.test.mjs compiles and runs it.
import Foundation
import SQLite3

// Observe loads on the UI thread; record SQLite opens without changing their behavior
private enum SQLiteThreads {
    static let lock = NSLock()
    static var mainOpens = 0
    static var totalOpens = 0
    static let original = sqlite3_vfs_find(nil)!
    static let monitored: UnsafeMutablePointer<sqlite3_vfs> = {
        let copy = UnsafeMutablePointer<sqlite3_vfs>.allocate(capacity: 1)
        copy.initialize(to: original.pointee)
        copy.pointee.zName = UnsafePointer(strdup("observe-wire-threads"))
        copy.pointee.xOpen = { _, name, file, flags, output in
            lock.lock()
            totalOpens += 1
            if Thread.isMainThread { mainOpens += 1 }
            lock.unlock()
            return original.pointee.xOpen!(original, name, file, flags, output)
        }
        return copy
    }()

    static func install() {
        precondition(sqlite3_vfs_register(monitored, 1) == SQLITE_OK)
    }

    static func counts() -> [String: Int] {
        lock.lock(); defer { lock.unlock() }
        return ["mainOpens": mainOpens, "totalOpens": totalOpens]
    }
}

@main
enum WireHarness {
    static func main() throws {
        let args = CommandLine.arguments
        let fixture = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: args[1]))) as! [String: Any]
        let root = URL(fileURLWithPath: args[2], isDirectory: true)
        let app = fixture["app"] as! [String: Any]
        let config: [String: Any] = [
            "session": fixture["session"]!, "sessionStart": fixture["sessionStart"]!, "environment": fixture["environment"]!,
            "app.CFBundleIdentifier": app["id"]!, "app.CFBundleName": app["name"]!, "app.CFBundleShortVersionString": app["version"]!,
        ]
        // The handoff is length-prefixed JSON records. The device record holds the state at TTI.
        let record = try JSONSerialization.data(withJSONObject: ["kind": "device", "params": fixture["device"]!])
        var handoff = withUnsafeBytes(of: UInt32(record.count).littleEndian) { Data($0) }
        handoff.append(record)
        SQLiteThreads.install()
        let began = DispatchTime.now().uptimeNanoseconds
        let service = ObserveService(config: config, handoff: handoff, root: root, clientId: UUID(uuidString: fixture["clientId"] as! String)!)
        let constructed = DispatchTime.now().uptimeNanoseconds
        for e in fixture["events"] as! [Any] { service.event(try JSONSerialization.data(withJSONObject: e)) }
        var out: [String: Any] = service.queue.sync {
            var out: [String: Any] = ["metrics": service.chunk("metrics", limit: 200)?.body ?? [:], "logs": service.chunk("logs", limit: 200)?.body ?? [:],
                                     "recent": service.query(["op": "recent", "limit": 3]), "unknown": service.query(["op": "everything"])]
            service.dispatch()
            out["refused"] = service.query(["op": "recent", "limit": 500])
            if let first = service.store?.rows("SELECT MIN(id) FROM metrics", []).first?.first as? Int64 {
                service.store?.acknowledge("metrics", from: first, through: first)
            }
            out["acknowledged"] = service.query(["op": "recent", "limit": 500])
            return out
        }
        let ready = DispatchTime.now().uptimeNanoseconds
        out["initialization"] = ["returnedMs": Double(constructed - began) / 1_000_000, "readyMs": Double(ready - began) / 1_000_000,
                                 "threads": SQLiteThreads.counts()] as [String: Any]
        out["retry"] = try retryState(fixture, config: config, root: root.appendingPathComponent("retry"))
        out["crash"] = try crashState(fixture, config: config, root: root.appendingPathComponent("crash"))
        let metricKit = URL(fileURLWithPath: args[1]).deletingLastPathComponent().appendingPathComponent("metrickit.json")
        out["systemFrames"] = systemFramesState()
        out["metricKit"] = try metricKitState(fixture, config: config, root: root.appendingPathComponent("metrickit"), payloads: metricKit)
        out["outOfSample"] = try outOfSampleState(fixture, config: config, root: root.appendingPathComponent("sample"))
        // Foundation randomizes object order and startup iterates a dictionary. Fix key order
        // and feed a single startup metric so we can compare the actual encoded values byte for byte.
        func bytes(_ options: [String: Any], at directory: String) throws -> [Data] {
            let probe = ObserveService(config: options, handoff: handoff, root: root.appendingPathComponent(directory), clientId: service.clientId)
            for var e in fixture["events"] as! [[String: Any]] {
                if e["kind"] as? String == "startup" { e["metrics"] = ["timeToInteractive": 0.2] }
                probe.event(try JSONSerialization.data(withJSONObject: e))
            }
            return try probe.queue.sync {
                try ["metrics", "logs"].map { try JSONSerialization.data(withJSONObject: probe.chunk($0, limit: 200)!.body, options: [.sortedKeys]) }
            }
        }
        var disabled = config
        disabled["redact"] = false
        out["sameBytes"] = try bytes(config, at: "absent") == bytes(disabled, at: "off")
        out["redacted"] = try [false, true].map { protectedFirst in
            try redactedState(fixture, root: root.appendingPathComponent("reader-\(protectedFirst)"), protectedFirst: protectedFirst)
        }
        out["buildIds"] = ["0b4c5a1e-3f0d-4c62-9d1a-7e2f8b6c4d10", "0B4C5A1E-3F0D-4C62-9D1A-7E2F8B6C4D10",
                           "0b4c5a1e-3f0d-4c62-0d1a-7e2f8b6c4d10", "local-build"].map(ObserveWire.ingestUUID)
        FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: out))
    }

    /// A pending crash record across a launch whose store refuses the row, then one that stores it.
    private static func crashState(_ fixture: [String: Any], config: [String: Any], root: URL) throws -> [String: Any] {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let record = root.appendingPathComponent("exact-observe-pending-crashed.json")
        try JSONSerialization.data(withJSONObject: ["session": "crashed", "sessionStart": 1, "signal": 11]).write(to: record)
        // The record the launch part writes for a crash of build 5, read by a later build.
        ObserveCrash.install(directory: root.path, session: "older",
                             build: ["appBuildNumber": "5", "easBuildId": "0b4c5a1e-3f0d-4c62-9d1a-7e2f8b6c4d10", "environment": "staging"])
        for s in ObserveCrash.signals { signal(s, SIG_DFL) }
        var older = Data(bytes: ObserveCrash.head!, count: ObserveCrash.headLength)
        older.append(Data("6}\n".utf8))
        try older.write(to: root.appendingPathComponent("exact-observe-pending-older.json"))
        // The host's note of the panic that aborted, and of one that did not end its process.
        let note = ["message": "index out of bounds", "location": "src/lib.rs:7"]
        try JSONSerialization.data(withJSONObject: note).write(to: URL(fileURLWithPath: ObserveCrash.panicPath(directory: root.path, session: "older")))
        // A panic that unwound before a fault, and notes of panics that did not end their
        // process: one old enough to remove and one too recent.
        for session in ["crashed", "caught", "recent"] {
            try JSONSerialization.data(withJSONObject: note).write(to: URL(fileURLWithPath: ObserveCrash.panicPath(directory: root.path, session: session)))
        }
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -120)],
                                              ofItemAtPath: ObserveCrash.panicPath(directory: root.path, session: "caught"))
        // Records another process is still writing, and one left unfinished long ago.
        let writing = root.appendingPathComponent("exact-observe-pending-writing.json")
        let unfinished = root.appendingPathComponent("exact-observe-pending-unfinished.json")
        for file in [writing, unfinished] { try Data("{\"session\":".utf8).write(to: file) }
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -120)], ofItemAtPath: unfinished.path)
        let clientId = UUID(uuidString: fixture["clientId"] as! String)!
        let crashes = { (service: ObserveService) in
            service.queue.sync { service.store?.rows("SELECT COUNT(*) FROM logs WHERE name = 'native.exception'", []).first?.first as? Int64 ?? -1 }
        }
        let schema = ObserveStore(directory: root)!
        schema.run("CREATE TRIGGER refuse BEFORE INSERT ON logs BEGIN SELECT RAISE(ABORT, 'refused'); END", [])
        let refused = ObserveService(config: config, handoff: Data(), root: root, clientId: clientId)
        let refusedRows = crashes(refused)
        let keptAfterRefusal = FileManager.default.fileExists(atPath: record.path)
        schema.run("DROP TRIGGER refuse", [])
        let stored = ObserveService(config: config, handoff: Data(), root: root, clientId: clientId)
        let builds = stored.queue.sync {
            ["crashed", "older"].map { id -> [String: Any] in
                let json = stored.store?.rows("SELECT metadata FROM sessions WHERE id = ?", [id]).first?.first as? String ?? "{}"
                let m = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] ?? [:]
                return m.filter { ["appVersion", "appBuildNumber", "easBuildId", "environment"].contains($0.key) }
            }
        }
        // A second record of a session that has its crash, as after a process died between storing the row and removing the record.
        try JSONSerialization.data(withJSONObject: ["session": "crashed", "sessionStart": 1, "signal": 6]).write(to: record)
        let again = ObserveService(config: config, handoff: Data(), root: root, clientId: clientId)
        let rowsAfterSecondRecord = crashes(again)
        let crashedSessions = stored.queue.sync {
            stored.store?.rows("SELECT session, attributes FROM logs WHERE name = 'native.exception' ORDER BY session", []).map { row -> [String: Any] in
                let a = (try? JSONSerialization.jsonObject(with: Data((row[1] as? String ?? "{}").utf8))) as? [String: Any] ?? [:]
                return ["session": row[0] as? String ?? "", "type": a["exception.type"] ?? "", "message": a["exception.message"] ?? "",
                        "stacktrace": a["exception.stacktrace"] ?? NSNull()]
            } ?? []
        }
        let notesLeft = ((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []).filter { $0.hasPrefix("exact-observe-panic-") }
        return ["refusedRows": refusedRows, "keptAfterRefusal": keptAfterRefusal,
                "storedRows": crashes(stored), "crashedSessions": crashedSessions, "notesLeft": notesLeft, "keptAfterStore": FileManager.default.fileExists(atPath: record.path), "builds": builds,
                "rowsAfterSecondRecord": rowsAfterSecondRecord,
                "unreadableLeft": [writing, unfinished].filter { FileManager.default.fileExists(atPath: $0.path) }.map(\.lastPathComponent)]
    }

    /// metrickit.json's diagnostics from a phone: a Rust panic and a SIGSEGV, each with its
    /// crashed process's unsent row; then the panic's again, and one for a process that stored
    /// no session. Then, in another store, the SIGSEGV's for a row already sent.
    private static func metricKitState(_ fixture: [String: Any], config: [String: Any], root: URL, payloads: URL) throws -> [String: Any] {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let payload = try JSONSerialization.jsonObject(with: Data(contentsOf: payloads)) as! [String: [String: Any]]
        let service = ObserveService(config: config, handoff: Data(), root: root, clientId: UUID(uuidString: fixture["clientId"] as! String)!)
        let feed = { (service: ObserveService, name: String, pid: Int?) in
            var diagnostic = payload[name]!["diagnostic"] as! [String: Any]
            if let pid {
                var meta = diagnostic["diagnosticMetaData"] as! [String: Any]
                meta["pid"] = pid
                diagnostic["diagnosticMetaData"] = meta
            }
            service.ingestDiagnostic(diagnostic, objc: nil, begin: payload[name]!["begin"] as! Double, end: payload[name]!["end"] as! Double)
        }
        let crash = { (store: ObserveStore, session: String, start: Double, pid: Int, attrs: [String: Any]) in
                store.saveSession(session, start: start, metadata: ["appVersion": "0.1.0", "processId": pid])
            store.addLog(session: session, time: start, severity: "fatal", name: "native.exception", body: nil,
                         attributes: attrs.merging(["expo.error.source": "nativeCrash", "expo.error.is_fatal": true]) { a, _ in a }, dropped: 0)
        }
        let segv: [String: Any] = ["exception.type": "SIGSEGV", "exception.message": "fatal signal 11"]
        let sent = ObserveService(config: config, handoff: Data(), root: root.appendingPathComponent("sent"), clientId: UUID())
        let sentKept: Bool = sent.queue.sync {
            let store = sent.store!
            crash(store, "faulted", 1_796_460_066, 88531, segv)
            store.setCursor("logs", store.maxId("logs"))
            let before = store.rows("SELECT attributes FROM logs", [])
            feed(sent, "segv", nil)
            let after = store.rows("SELECT attributes FROM logs", [])
            return after.count == 1 && before.first?.first as? String == after.first?.first as? String
        }
        return service.queue.sync {
            let store = service.store!
            crash(store, "panicked", 1_796_459_988, 88528, ["exception.type": "panic", "exception.message": "observe crash test: a Rust panic",
                                                            "exception.stacktrace": "at apps/hello/data/src/lib.rs:18"])
            // A session from before sessions named their process, with an app event of the crash log's name.
            store.saveSession("faulted", start: 1_796_460_066, metadata: ["appVersion": "0.1.0"])
            store.addLog(session: "faulted", time: 1_796_460_066, severity: "info", name: "native.exception", body: nil, attributes: [:], dropped: 0)
            store.addLog(session: "faulted", time: 1_796_460_067, severity: "fatal", name: "native.exception", body: nil,
                         attributes: segv.merging(["expo.error.source": "nativeCrash", "expo.error.is_fatal": true]) { a, _ in a }, dropped: 0)
            feed(service, "panic", nil)
            feed(service, "segv", nil)
            let completed = store.rows("SELECT attributes FROM logs WHERE session = 'panicked'", []).first?.first as? String
            feed(service, "panic", nil)
            feed(service, "panic", 4242)
            let rows = store.rows("SELECT logs.session, logs.attributes, sessions.metadata FROM logs JOIN sessions ON sessions.id = logs.session WHERE logs.severity = 'fatal' ORDER BY logs.id", [])
            // Of two sessions with the crashed process's ID, one that started before the latest session to start before the window.
            let reused: [(id: String, start: Double, processId: Int?)] = [("old", 10, 7), ("between", 50, 8)]
            let reusedMatch = [true, false].map { ObserveMetricKit.session(begin: 100, end: 200, processId: 7, in: reused, oneInstance: $0) ?? "none" }
            return ["replayKept": completed == rows[0][1] as? String, "sentKept": sentKept, "reusedProcessId": reusedMatch,
                    "rows": rows.map { r -> [String: Any] in
                        let a = (try? JSONSerialization.jsonObject(with: Data((r[1] as? String ?? "{}").utf8))) as? [String: Any] ?? [:]
                        let m = (try? JSONSerialization.jsonObject(with: Data((r[2] as? String ?? "{}").utf8))) as? [String: Any] ?? [:]
                        let stack = (a["exception.stacktrace"] as? String)?.split(separator: "\n").map(String.init) ?? []
                        return ["session": ["panicked", "faulted"].contains(r[0] as? String ?? "") ? r[0] as! String : "new",
                                "type": a["exception.type"] ?? "", "message": a["exception.message"] ?? "",
                                "stack": Array(stack.prefix(2)), "frames": stack.count, "uuids": a["expo.crash.binary_uuids"] ?? [],
                                "exceptionType": a["expo.crash.exception_type"] ?? NSNull(), "threads": a["expo.crash.thread_count"] ?? NSNull(),
                                "build": [m["appVersion"], m["appBuildNumber"], m["processId"]].map { $0 ?? NSNull() }]
                    }] as [String: Any]
        }
    }

    /// Frames at `getpid` in this process's libsystem_kernel: at the top of a stack, as a caller's
    /// return address, with another build's UUID, and in a binary that is not a system library.
    private static func systemFramesState() -> [String] {
        var info = Dl_info()
        let pid: @convention(c) () -> pid_t = getpid
        dladdr(unsafeBitCast(pid, to: UnsafeRawPointer.self), &info)
        let offset = Int(bitPattern: UInt(bitPattern: unsafeBitCast(pid, to: UnsafeRawPointer.self)) - UInt(bitPattern: info.dli_fbase))
        let uuid = ObserveMetricKit.systemImages["libsystem_kernel.dylib"]?.uuid ?? ""
        let frame = { (name: String, uuid: String) -> [String: Any] in ["binaryName": name, "binaryUUID": uuid, "offsetIntoBinaryTextSegment": offset] }
        return [ObserveMetricKit.render(frame("libsystem_kernel.dylib", uuid), top: true), ObserveMetricKit.render(frame("libsystem_kernel.dylib", uuid), top: false),
                ObserveMetricKit.render(frame("libsystem_kernel.dylib", UUID().uuidString), top: true), ObserveMetricKit.render(frame("Crash Test", uuid), top: true)]
            .map { $0.replacingOccurrences(of: " + \(offset)", with: " + N") }
    }

    // A protected launch followed by a default reader, and a protected reader with older rows.
    private static func redactedState(_ fixture: [String: Any], root: URL, protectedFirst: Bool) throws -> [String: Any] {
        precondition(URLProtocol.registerClass(SampleTransport.self))
        defer { URLProtocol.unregisterClass(SampleTransport.self) }
        let first = SampleTransport.sent.count
        let id = UUID()
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        if !protectedFirst {
            // The prior session predates redaction. Recovering its panic must not
            // let the next default reader add text or mark the entire session as safe.
            let old = ObserveStore(directory: root)!
            old.saveSession("prior", start: Date().timeIntervalSince1970, metadata: ["processId": 4241])
        }
        let panic = ["message": "e-330", "location": "raw-stack"]
        try JSONSerialization.data(withJSONObject: panic).write(to: URL(fileURLWithPath: ObserveCrash.panicPath(directory: root.path, session: "prior")))
        let pending: [String: Any] = ["session": "prior", "sessionStart": Date().timeIntervalSince1970, "signal": 6, "processId": 4241]
        try JSONSerialization.data(withJSONObject: pending).write(to: root.appendingPathComponent("exact-observe-pending-prior.json"))
        func open(_ redact: Bool) -> ObserveService {
            ObserveService(config: ["projectId": "fixture", "endpoint": "https://sample.example", "redact": redact],
                           handoff: Data(), root: root, clientId: id)
        }
        let writer = open(true)
        for e in fixture["redaction"] as! [Any] { writer.event(try JSONSerialization.data(withJSONObject: e)) }
        let recovered = writer.queue.sync {
            writer.store!.rows("SELECT attributes FROM logs WHERE session = 'prior'", []).compactMap { $0.first as? String }
        }
        let other = open(false)
        let reason = ObserveMetricKit.ObjCReason(name: "EXC_872", type: "e-554", message: "e-554")
        let frames: [[String: Any]] = [
            ["binaryName": "raw-stack", "binaryUUID": fixture["clientId"]!, "offsetIntoBinaryTextSegment": 42],
            ["binaryName": "raw-stack", "binaryUUID": "e-554", "offsetIntoBinaryTextSegment": 99],
            ["binaryName": "raw-stack", "binaryUUID": fixture["clientId"]!, "offsetIntoBinaryTextSegment": "e-789"],
        ]
        func diagnostic(_ service: ObserveService, pid: Int, signal: Int) {
            let now = Date().timeIntervalSince1970
            let meta: [String: Any] = ["pid": pid, "signal": signal, "exceptionType": 13, "terminationReason": "e-330", "virtualMemoryRegionInfo": "e-554"]
            service.ingestDiagnostic(["diagnosticMetaData": meta, "callStackTree": ["callStacks": [["callStackRootFrames": frames]]]],
                                     objc: reason, begin: now - 5, end: now)
        }
        writer.queue.sync { diagnostic(writer, pid: 4242, signal: 30) }
        let stored = other.queue.sync { () -> [[Any]] in
            diagnostic(other, pid: 4241, signal: 6)
            return ["metrics", "logs"].flatMap { table in
                other.store!.rows("SELECT * FROM \(table)", []).map { $0.compactMap { $0 } }
            }
        }
        if protectedFirst {
            other.event(try JSONSerialization.data(withJSONObject: ["kind": "app.error", "message": "legacy", "stack": "raw-stack"]))
            other.event(try JSONSerialization.data(withJSONObject: ["kind": "navigation", "route": "/legacy", "name": "tti", "value": 1]))
            other.queue.sync {}
        }
        for sender in protectedFirst ? [writer, other] : [other, writer] {
            let done = DispatchSemaphore(value: 0)
            sender.queue.async { sender.dispatch { done.signal() } }
            precondition(done.wait(timeout: .now() + 10) == .success)
        }
        return ["recovered": recovered, "stored": stored, "requests": SampleTransport.sent.dropFirst(first).map(\.request)]
    }

    /// Only feedback is sent and acknowledged for an install outside the sample.
    private static func outOfSampleState(_ fixture: [String: Any], config: [String: Any], root: URL) throws -> [String: Any] {
        precondition(URLProtocol.registerClass(SampleTransport.self))
        defer { URLProtocol.unregisterClass(SampleTransport.self) }
        var config = config
        config["projectId"] = "fixture"
        config["endpoint"] = "https://sample.example"
        config["sampleRate"] = 0.0
        let service = ObserveService(config: config, handoff: Data(), root: root,
                                     clientId: UUID(uuidString: fixture["clientId"] as! String)!)
        for event in fixture["events"] as! [Any] {
            service.event(try JSONSerialization.data(withJSONObject: event))
        }
        service.queue.sync { service.dispatch() }
        try waitForIdle(service, requests: 1) { SampleTransport.sent.count }
        return service.queue.sync {
            let store = service.store!
            let delivered = store.rows("SELECT logs.name FROM logs JOIN delivered ON delivered.signal = 'logs' AND delivered.id = logs.id ORDER BY logs.id", [])
            return ["requests": SampleTransport.sent.map(\.path), "names": SampleTransport.sent.flatMap(\.names),
                    "delivered": delivered.compactMap { $0.first as? String },
                    "processed": store.cursor("metrics") == store.maxId("metrics") && store.cursor("logs") == store.maxId("logs")] as [String: Any]
        }
    }

    private static func retryState(_ fixture: [String: Any], config: [String: Any], root: URL) throws -> [String: Any] {
        precondition(URLProtocol.registerClass(RetryTransport.self))
        defer { URLProtocol.unregisterClass(RetryTransport.self) }
        var config = config
        config["projectId"] = "fixture"
        config["endpoint"] = "https://observe.example"
        let service = ObserveService(config: config, handoff: Data(), root: root,
                                     clientId: UUID(uuidString: fixture["clientId"] as! String)!)
        for event in fixture["events"] as! [Any] {
            service.event(try JSONSerialization.data(withJSONObject: event))
        }
        // Let the initial flush wake itself; no event arrives after the failed request
        try waitForIdle(service, requests: 1)
        var result = service.queue.sync { ["scheduled": service.scheduled, "requests": RetryTransport.paths] as [String: Any] }
        result["earlyFlushRearms"] = service.queue.sync {
            // Model a flush that woke before the retry deadline
            service.scheduled = false
            service.dispatch()
            return service.scheduled
        }
        service.queue.sync {
            // Model the scheduled retry waking at its deadline without waiting a minute
            service.gate.after = Date.distantPast
            service.scheduled = false
            service.dispatch()
        }
        try waitForIdle(service, requests: 3)
        result["resent"] = service.queue.sync { service.query(["op": "recent", "limit": 500]) }
        result["finalRequests"] = RetryTransport.paths
        return result
    }

    private static func waitForIdle(_ service: ObserveService, requests: Int, count: @escaping () -> Int = { RetryTransport.paths.count }) throws {
        let finished = DispatchSemaphore(value: 0)
        let observer = DispatchSource.makeTimerSource(queue: service.queue)
        observer.schedule(deadline: .now(), repeating: .milliseconds(1))
        observer.setEventHandler {
            if count() >= requests && !service.sending {
                finished.signal()
            }
        }
        observer.resume()
        defer { observer.cancel() }
        guard finished.wait(timeout: .now() + 20) == .success else {
            throw NSError(domain: "ObserveWireTest", code: 1, userInfo: [NSLocalizedDescriptionKey: "The exporter did not finish its expected requests"])
        }
    }
}

private final class RetryTransport: URLProtocol {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var recorded: [String] = []
    static var paths: [String] {
        lock.lock()
        defer { lock.unlock() }
        return recorded
    }

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == "observe.example" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        Self.lock.lock()
        let status = Self.recorded.isEmpty ? 503 : 200
        Self.recorded.append(request.url!.lastPathComponent)
        Self.lock.unlock()
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: ["Retry-After": "60"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}

/// Answers 200 and records each request's path and its log records' event names.
private final class SampleTransport: URLProtocol {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var recorded: [(path: String, names: [String], request: [String: Any])] = []
    static var sent: [(path: String, names: [String], request: [String: Any])] {
        lock.lock()
        defer { lock.unlock() }
        return recorded
    }

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == "sample.example" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        var body = request.httpBody ?? Data()
        if let stream = request.httpBodyStream {
            stream.open()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let n = stream.read(&buffer, maxLength: buffer.count)
                if n <= 0 { break }
                body.append(buffer, count: n)
            }
            stream.close()
        }
        let json = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] ?? [:]
        let records = (json["resourceLogs"] as? [[String: Any]] ?? [])
            .flatMap { ($0["scopeLogs"] as? [[String: Any]] ?? []).flatMap { $0["logRecords"] as? [[String: Any]] ?? [] } }
        let names = records.compactMap { record in
            (record["attributes"] as? [[String: Any]])?.first { $0["key"] as? String == "event.name" }
                .flatMap { ($0["value"] as? [String: Any])?["stringValue"] as? String }
        }
        Self.lock.lock()
        let path = request.url!.lastPathComponent
        Self.recorded.append((path, names, ["path": path, "url": request.url!.absoluteString, "headers": request.allHTTPHeaderFields ?? [:], "body": json]))
        Self.lock.unlock()
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}
