// Crash capture: on a fatal signal, write one pending record, then re-raise with the
// action the signal had before, so a handler installed earlier still runs. The record's text
// is formatted at launch into static memory, so the handler only calls the async-signal-safe
// `open`, `write`, `close`, `sigaction` and `raise`.
// The service reads the record at the next launch and attributes it to the crashed session.
import Foundation

enum ObserveCrash {
    nonisolated(unsafe) static var path: UnsafeMutablePointer<CChar>?
    nonisolated(unsafe) static var head: UnsafeMutablePointer<UInt8>?
    nonisolated(unsafe) static var headLength = 0
    /// Scratch for the signal number and "}\n", allocated at install: the handler must not allocate.
    nonisolated(unsafe) static var tail: UnsafeMutablePointer<UInt8>?
    /// Each signal's action from before the first install, by signal number.
    nonisolated(unsafe) static var previous: UnsafeMutablePointer<sigaction>?
    /// Where the host notes a Rust panic's message before the abort that the handler records.
    static func panicPath(directory: String, session: String) -> String {
        "\(directory)/exact-observe-panic-\(session).json"
    }

    static let signals: [Int32] = [SIGABRT, SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP]

    /// `build` is the running build's `appVersion`, `appBuildNumber`, `easBuildId` and `environment`: the next
    /// launch may be another build, and the crash belongs to this one.
    static func install(directory: String, session: String, build: [String: String], redact: Bool = false) {
        // The app-specific Application Support directory already exists; create the file only on a crash
        path = strdup("\(directory)/exact-observe-pending-\(session).json")
        var record: [String: Any] = ["session": session, "sessionStart": Date().timeIntervalSince1970, "build": build,
                                     "processId": Int(getpid())]
        if redact { record["redaction"] = 1 }
        // Strings and a finite number always serialize.
        let object = try! JSONSerialization.data(withJSONObject: record, options: [.sortedKeys])
        let bytes = Array(object.dropLast()) + Array(",\"signal\":".utf8)
        head = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes.count)
        head!.initialize(from: bytes, count: bytes.count)
        headLength = bytes.count
        tail = UnsafeMutablePointer<UInt8>.allocate(capacity: 8)
        // A second install, as a host with two sessions makes, keeps the actions from before the
        // first: chaining to this handler would re-raise forever.
        guard previous == nil else { return }
        let actions = UnsafeMutablePointer<sigaction>.allocate(capacity: Int(NSIG))
        actions.initialize(repeating: sigaction(), count: Int(NSIG))
        previous = actions
        var action = sigaction()
        action.__sigaction_u.__sa_handler = handler
        sigemptyset(&action.sa_mask)
        for s in signals { sigaction(s, &action, actions + Int(s)) }
    }

    static let handler: @convention(c) (Int32) -> Void = { sig in
        if let path = ObserveCrash.path, let head = ObserveCrash.head, let tail = ObserveCrash.tail {
            let fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0o644)
            if fd >= 0 {
                _ = write(fd, head, ObserveCrash.headLength)
                // The signal number in decimal, then "}\n": formatting functions aren't async-signal-safe.
                var n = Int(sig), start = 6
                tail[6] = 125
                tail[7] = 10
                repeat { start -= 1; tail[start] = UInt8(48 + n % 10); n /= 10 } while n > 0 && start > 0
                _ = write(fd, tail + start, 8 - start)
                close(fd)
            }
        }
        if let previous = ObserveCrash.previous { sigaction(sig, previous + Int(sig), nil) } else { signal(sig, SIG_DFL) }
        raise(sig)
    }
}
