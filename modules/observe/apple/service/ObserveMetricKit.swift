// MetricKit's crash diagnostics, which come at a later launch with the crashed thread's stack.
// A diagnostic completes its session's crash row while that row is unsent. A panic keeps its
// type and message, so it groups the same whether its diagnostic came before or after the
// send. A signal's row takes an Objective-C exception's name and the termination reason when
// the diagnostic has them, so that crash groups by them only when the diagnostic came first.
// Frames render as expo-observe renders them, which Observe's server symbolicates with the
// build's dSYM.
import Foundation
import MachO

enum ObserveMetricKit {
    /// The frames rendered, as expo-observe renders.
    static let maxFrames = 50

    static func signalName(_ signal: Int) -> String {
        [4: "SIGILL", 5: "SIGTRAP", 6: "SIGABRT", 8: "SIGFPE", 9: "SIGKILL", 10: "SIGBUS", 11: "SIGSEGV"][signal] ?? "SIG\(signal)"
    }

    static func exceptionName(_ type: Int) -> String {
        [1: "EXC_BAD_ACCESS", 2: "EXC_BAD_INSTRUCTION", 3: "EXC_ARITHMETIC", 4: "EXC_EMULATION", 5: "EXC_SOFTWARE",
         6: "EXC_BREAKPOINT", 10: "EXC_CRASH", 11: "EXC_RESOURCE", 12: "EXC_GUARD"][type] ?? "EXC_\(type)"
    }

    /// An Objective-C exception's name and message, which MetricKit reports from iOS 17.
    struct ObjCReason {
        let name: String
        let type: String
        let message: String
    }

    /// Crash attributes and any more specific cause the diagnostic supplies.
    struct Report {
        var attributes: [String: Any] = [:]
        var type: String?
        var message: String?
        var signal: Int?
    }

    static func report(_ diagnostic: [String: Any], objc: ObjCReason?, redact: Bool) -> Report {
        let meta = diagnostic["diagnosticMetaData"] as? [String: Any] ?? [:]
        var r = Report()
        let number = { (key: String) in redact ? ObserveRules.integer(meta[key]) : meta[key] as? Int }
        r.signal = number("signal")
        var a: [String: Any] = [:]
        if let type = number("exceptionType") {
            a["expo.crash.exception_type"] = exceptionName(type)
            a["expo.crash.exception_type_code"] = type
        }
        if let code = number("exceptionCode") { a["expo.crash.exception_code"] = code }
        if let signal = r.signal {
            a["expo.crash.signal"] = signalName(signal)
            a["expo.crash.signal_number"] = signal
        }
        if !redact {
            let termination = (meta["terminationReason"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            if let termination { a["expo.crash.termination_reason"] = termination }
            if let region = meta["virtualMemoryRegionInfo"] as? String { a["expo.crash.virtual_memory_region"] = region }
            if let objc {
                a["expo.crash.objc_exception_type"] = objc.type
                a["expo.crash.objc_exception_message"] = objc.message
                r.type = objc.name
            }
            let message = [termination, objc?.message].compactMap { $0 }.filter { !$0.isEmpty }
            if !message.isEmpty { r.message = message.joined(separator: "\n") }
        }
        let stacks = (diagnostic["callStackTree"] as? [String: Any])?["callStacks"] as? [[String: Any]] ?? []
        a["expo.crash.thread_count"] = stacks.count
        let attributed = stacks.filter { $0["threadAttributed"] as? Bool == true }
        a["expo.crash.thread_attributed"] = !attributed.isEmpty
        var frames: [(frame: [String: Any], top: Bool)] = [], total = 0
        func collect(_ list: [[String: Any]], top: Bool) {
            for (i, f) in list.enumerated() {
                total += 1
                if frames.count < maxFrames { frames.append((f, top && i == 0)) }
                collect(f["subFrames"] as? [[String: Any]] ?? [], top: false)
            }
        }
        for s in attributed.isEmpty ? stacks : attributed { collect(s["callStackRootFrames"] as? [[String: Any]] ?? [], top: true) }
        var uuids: [String: String] = [:]
        var lines: [String] = []
        for (f, top) in frames {
            if redact {
                // Use the canonical UUID itself as the image key. A binary name can contain arbitrary text.
                guard let id = f["binaryUUID"] as? String, let uuid = UUID(uuidString: id)?.uuidString,
                      let offset = ObserveRules.integer(f["offsetIntoBinaryTextSegment"]), offset >= 0 else { continue }
                uuids[uuid] = uuid
                lines.append("\(uuid) + \(offset)")
            } else {
                lines.append(render(f, top: top))
                if let name = f["binaryName"] as? String, let uuid = f["binaryUUID"] as? String { uuids[name] = uuid }
            }
        }
        if !redact && total > frames.count { lines.append("… +\(total - frames.count) more frames") }
        if !lines.isEmpty {
            a["exception.stacktrace"] = lines.joined(separator: "\n")
            a["expo.crash.rendered_frame_count"] = redact ? lines.count : frames.count
            a["expo.crash.total_frame_count"] = total
        }
        if !uuids.isEmpty { a["expo.crash.binary_uuids"] = uuids.sorted { $0.key < $1.key }.map { "\($0.key):\($0.value)" } }
        r.attributes = a
        return r
    }

    /// `<binary> + <offset>`, the offset in decimal, or the address when there is no offset.
    /// A frame in a system library is `<symbol> (<binary> + <offset>)`.
    static func render(_ frame: [String: Any], top: Bool) -> String {
        if let name = frame["binaryName"] as? String, let offset = frame["offsetIntoBinaryTextSegment"] as? Int {
            if let symbol = systemSymbol(name, uuid: frame["binaryUUID"] as? String, offset: top ? offset : offset - 1) { return "\(symbol) (\(name) + \(offset))" }
            return "\(name) + \(offset)"
        }
        if let address = frame["address"] as? Int { return "0x\(String(address, radix: 16))" }
        return frame["binaryName"] as? String ?? "<unknown>"
    }

    /// The system libraries loaded in this process, by name: where each starts and its UUID.
    /// Apple publishes no symbols for them, so Observe cannot name their frames from an upload;
    /// the device names a frame in the same library, as expo-observe does, and Observe then asks
    /// for no upload for it. The app's own binaries are named from their dSYM.
    static let systemImages: [String: (start: UInt, uuid: String)] = {
        var images: [String: (start: UInt, uuid: String)] = [:]
        for i in 0..<_dyld_image_count() {
            guard let header = _dyld_get_image_header(i), let name = _dyld_get_image_name(i) else { continue }
            let path = String(cString: name)
            guard path.hasPrefix("/usr/lib/") || path.hasPrefix("/System/") else { continue }
            var command = UnsafeRawPointer(header).advanced(by: MemoryLayout<mach_header_64>.size)
            for _ in 0..<header.pointee.ncmds {
                let load = command.load(as: load_command.self)
                if load.cmd == LC_UUID {
                    let uuid = UUID(uuid: command.load(as: uuid_command.self).uuid).uuidString
                    images[(path as NSString).lastPathComponent] = (UInt(bitPattern: header), uuid)
                    break
                }
                command = command.advanced(by: Int(load.cmdsize))
            }
        }
        return images
    }()

    /// The symbol at `offset` into a system library's `__TEXT`, which starts at its header, when
    /// this process has the same build of it loaded. A caller's frame is its return address, so
    /// its lookup is one byte earlier, inside the call. `dladdr` names the nearest symbol at or
    /// below, which in a library with few symbols is far away and wrong; past 8 KB, as
    /// expo-observe judges, the frame stays unnamed. Swift names stay mangled: the demangler is
    /// not public API.
    static func systemSymbol(_ name: String, uuid: String?, offset: Int) -> String? {
        guard offset >= 0, let image = systemImages[name], uuid?.caseInsensitiveCompare(image.uuid) == .orderedSame else { return nil }
        let address = image.start + UInt(offset)
        var info = Dl_info()
        guard dladdr(UnsafeRawPointer(bitPattern: address), &info) != 0, let symbol = info.dli_sname, let start = info.dli_saddr,
              address >= UInt(bitPattern: start), address - UInt(bitPattern: start) <= 8 * 1024 else { return nil }
        return String(cString: symbol)
    }

    /// A crash row's attributes with the diagnostic's. A Rust panic keeps its type, message and
    /// location, above the frames.
    static func completed(_ row: [String: Any], with report: Report) -> [String: Any] {
        var a = row.merging(report.attributes) { _, new in new }
        if row["exception.type"] as? String == "panic" {
            a["exception.type"] = "panic"
            a["exception.message"] = row["exception.message"]
            if let at = row["exception.stacktrace"] as? String {
                a["exception.stacktrace"] = [at, report.attributes["exception.stacktrace"] as? String].compactMap { $0 }.joined(separator: "\n")
            }
        } else {
            if let type = report.type { a["exception.type"] = type }
            if let message = report.message { a["exception.message"] = message }
        }
        return a
    }

    /// The session that crashed. With a process ID: that process's latest session to start by the
    /// window's end, which on a Mac may run beside later ones. Else, of the sessions that overlap
    /// the window, the latest, where a session with no end overlaps when it is the last to start
    /// before the window, or starts in it; a window of zero width, as Xcode's simulated payloads
    /// have, takes the latest session when none overlaps. A session stored before sessions named
    /// their process matches as one without a process ID. Where one instance runs at a time, a
    /// process ID matches only a session that overlaps: an older one may have had the same ID.
    static func session(begin: Double, end: Double, processId: Int?, in sessions: [(id: String, start: Double, processId: Int?)],
                        oneInstance: Bool) -> String? {
        let latestBefore = sessions.map(\.start).filter { $0 < begin }.max() ?? -.infinity
        if let processId, let id = sessions.filter({ $0.processId == processId && $0.start <= end && (!oneInstance || $0.start >= latestBefore) })
            .max(by: { $0.start < $1.start })?.id {
            return id
        }
        let overlapping = sessions.filter { $0.start <= end && $0.start >= latestBefore && (processId == nil || $0.processId == nil) }
        if processId != nil { return overlapping.max { $0.start < $1.start }?.id }
        let candidates = overlapping.isEmpty && begin == end ? sessions : overlapping
        return candidates.max { $0.start < $1.start }?.id
    }
}

extension ObserveService {
    /// Stores a diagnostic of a payload from `begin` to `end` (seconds since 1970). On the queue.
    func ingestDiagnostic(_ diagnostic: [String: Any], objc: ObserveMetricKit.ObjCReason?, begin: Double, end: Double) {
        guard let store else { return }
        let facts = diagnostic["diagnosticMetaData"] as? [String: Any] ?? [:]
        let pid = (facts["pid"] as? Int).flatMap { $0 > 0 ? $0 : nil }
        let sessions = store.rows("SELECT id, start, metadata FROM sessions WHERE id != ?", [session]).compactMap { row -> (id: String, start: Double, processId: Int?)? in
            guard let id = row[0] as? String, let start = row[1] as? Double else { return nil }
            let meta = (try? JSONSerialization.jsonObject(with: Data((row[2] as? String ?? "{}").utf8))) as? [String: Any]
            return (id, start, meta?["processId"] as? Int)
        }
        #if os(macOS)
        let oneInstance = false
        #else
        let oneInstance = true
        #endif
        var crashed = ObserveMetricKit.session(begin: begin, end: end, processId: pid, in: sessions, oneInstance: oneInstance)
        if crashed == nil, let pid {
            // A process that stored no session, such as one the watchdog killed during launch.
            let id = UUID().uuidString
            var meta = metadata
            meta["appVersion"] = facts["appVersion"] as? String
            meta["appBuildNumber"] = facts["appBuildVersion"] as? String
            meta["easBuildId"] = nil
            meta["processId"] = pid
            store.saveSession(id, start: begin, metadata: meta)
            crashed = id
        }
        guard let crashed else {
            fputs("observe: a MetricKit crash matches no session and is dropped\n", stderr)
            return
        }
        // A different build may complete the row. Either launch can require redaction.
        let protected = redact || ObserveRules.redactCrash(store.metadata(crashed))
        let report = ObserveMetricKit.report(diagnostic, objc: objc, redact: protected)
        let existing = store.rows("""
            SELECT id, attributes FROM logs WHERE session = ? AND name = 'native.exception' AND severity = 'fatal'
            AND json_extract(attributes, '$."expo.error.source"') = 'nativeCrash' ORDER BY id LIMIT 1
            """, [crashed]).first
        guard let existing, let id = existing[0] as? Int64 else {
            let type = report.type ?? report.signal.map(ObserveMetricKit.signalName) ?? "NativeCrash"
            let message = report.message ?? report.signal.map { "fatal signal \($0)" } ?? type
            var attrs = ObserveMetricKit.completed(["exception.type": type, "exception.message": message,
                                                    "expo.error.source": "nativeCrash", "expo.error.is_fatal": true], with: report)
            attrs["exception.type"] = type
            if store.addLog(session: crashed, time: end, severity: "fatal", name: "native.exception", body: nil, attributes: attrs, dropped: 0) {
                scheduleDispatch()
            }
            return
        }
        let row = (try? JSONSerialization.jsonObject(with: Data((existing[1] as? String ?? "{}").utf8))) as? [String: Any] ?? [:]
        // A row already sent, or one a diagnostic completed (MetricKit gives a payload again), stays.
        // A row in a request that is still sending goes without the stack.
        guard id > store.cursor("logs"), row["expo.crash.thread_count"] == nil else { return }
        var base = row
        if protected {
            // No text from an earlier panic note or an unverified stack can survive an update.
            let signal = report.signal ?? ObserveRules.integer(row["expo.crash.signal_number"])
            let type = row["exception.type"] as? String == "panic" ? "panic" : signal.map(ObserveMetricKit.signalName) ?? "NativeCrash"
            base = ["exception.type": type, "exception.message": signal.map { "fatal signal \($0)" } ?? type,
                    "expo.error.source": "nativeCrash", "expo.error.is_fatal": true]
            base["expo.crash.signal_number"] = signal
        }
        let attrs = ObserveMetricKit.completed(base, with: report)
        let json = String(decoding: (try? JSONSerialization.data(withJSONObject: attrs, options: [.sortedKeys])) ?? Data("{}".utf8), as: UTF8.self)
        _ = store.run("UPDATE logs SET attributes = ? WHERE id = ?", [json, id])
    }
}

#if canImport(MetricKit) && !os(tvOS)
import MetricKit

/// Hands each crash diagnostic to the service, on its queue.
final class ObserveMetricKitSubscriber: NSObject, MXMetricManagerSubscriber {
    weak var service: ObserveService?

    init(_ service: ObserveService) {
        self.service = service
        super.init()
        MXMetricManager.shared.add(self)
        didReceive(MXMetricManager.shared.pastDiagnosticPayloads)
    }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        for payload in payloads {
            for d in payload.crashDiagnostics ?? [] {
                guard let json = (try? JSONSerialization.jsonObject(with: d.jsonRepresentation())) as? [String: Any] else { continue }
                let objc = d.exceptionReason.map { ObserveMetricKit.ObjCReason(name: $0.exceptionName, type: $0.exceptionType, message: $0.composedMessage) }
                let (begin, end) = (payload.timeStampBegin.timeIntervalSince1970, payload.timeStampEnd.timeIntervalSince1970)
                service?.queue.async { [weak service] in service?.ingestDiagnostic(json, objc: objc, begin: begin, end: end) }
            }
        }
    }
}
#endif
