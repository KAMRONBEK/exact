// The transfer carrier (LLP 1133.017 D8, D10): two background
// `URLSession`s, `<bundle id>.transfers` and
// `<bundle id>.transfers.discretionary`, their delegate, and a durable
// record per registration. A session the system relaunches the app for must
// be made again with the same identifier before its events arrive, which is
// before a package's Swift loads, so the carrier is the host's, and a
// package reaches it through `context.transfers`.
//
// The module side reaches it through `NotificationCenter`
// (`exact.transfers`, an `NSMutableDictionary` whose `reply` the carrier
// sets): `{op: start, package, id, requests, discretionary, downloadTotal}`,
// `{op: abort, package, id}`, `{op: retire, package, id}`, `{op: record,
// package, id}`, `{op: ids, package}`. It posts `exact.transfers.changed`
// `{package, id}` as a registration's bytes move, at most once a second,
// and when it ends.
//
// The record is the truth and the event a notice of it (D10): a
// registration whose requests have all ended is offered to its package as
// a wake of kind `transfer`, its key the registration's id, at once while
// the app runs; after a relaunch for the session's events, at
// `urlSessionDidFinishEvents`, whose completion handler is called when the
// wake is done; and again at each later launch, once a module is ready,
// until the package retires it.
import Foundation
import ExactKit

public enum TransferCarrier {
    struct Key: Hashable {
        var package: String, id: String
    }

    struct Record: Codable {
        var id: String, package: String, discretionary: Bool
        var requests: [Item]
        var result = "", failureReason = ""
        var cancelledReason: Int?
        /// The wakes this registration's ending was offered in.
        var delivered = 0
        /// The web's ceiling on the bytes downloaded, past which it fails.
        var downloadTotal: Int64?
        /// Per-start token distinguishing live tasks from retired or replaced ones.
        var generation: String?
        var ended: Bool { requests.allSatisfy(\.ended) }
    }

    struct Item: Codable {
        var index: Int, method: String
        /// Without its user name, password, query or fragment, which may
        /// carry a credential.
        var url: String
        var upload: Bool
        var ended = false
        var status: Int?, contentType: String?, location: String?, error: String?
        var length: Int64?
        var bodyLost = false
        /// The app file the response body goes to (`saveTo`), which the
        /// package moves it to; the carrier keeps it as given.
        var saveTo: String?
        /// The request body's size, and the bytes sent and received so far;
        /// optional, so a record an earlier build wrote still reads.
        var size: Int64?, sent: Int64?, received: Int64?
    }

    static var records: [Key: Record] = [:]
    /// On-disk folder per key: namespaced `<package>.<id>`, or a legacy `<id>` folder loaded on launch.
    private static var folders: [Key: URL] = [:]
    private static var preparing: Set<Key> = []
    private static var sessions: [Bool: URLSession] = [:]
    /// The completion handler of a relaunch for each session's events.
    private static var relaunched: [String: () -> Void] = [:]
    private static let delegate = Delegate()
    private static var installed = false
    /// Registrations in a wake now, not offered again until it is done.
    private static var offering: Set<Key> = []
    /// When each registration's progress was last told.
    private static var told: [Key: Date] = [:]
    /// Test hook replacing background `URLSession.getAllTasks` cancellation.
    static var cancelSessionTasks: ((Bool, String) -> Void)?

    private static var bundle: String { Bundle.main.bundleIdentifier ?? "app" }
    private static func identifier(_ discretionary: Bool) -> String { bundle + (discretionary ? ".transfers.discretionary" : ".transfers") }

    /// Under the app's support directory, not purgeable; on the Mac under its bundle id.
    static let directory: URL = {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        #if os(macOS)
        let dir = support.appendingPathComponent(Bundle.main.bundleIdentifier ?? "app").appendingPathComponent("transfers")
        #else
        let dir = support.appendingPathComponent("exact-transfers")
        #endif
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }()

    private static func defaultFolderName(_ key: Key) -> String { safe(key.package) + "." + safe(key.id) }
    private static func defaultFolder(_ key: Key) -> URL { directory.appendingPathComponent(defaultFolderName(key)) }
    static func folder(_ key: Key) -> URL { folders[key] ?? defaultFolder(key) }
    private static func body(_ key: Key, _ index: Int) -> URL { folder(key).appendingPathComponent("\(index)") }
    private static func safe(_ id: String) -> String {
        id.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-_"))) ?? id
    }

    /// At launch: the records read back, and the sessions made again if a
    /// transfer is in flight, so its events are heard.
    static func install() {
        guard !installed else { return }
        installed = true
        for name in (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? [] {
            if name.hasPrefix(".start-") {
                try? FileManager.default.removeItem(at: directory.appendingPathComponent(name))
                continue
            }
            let dir = directory.appendingPathComponent(name)
            let file = dir.appendingPathComponent("record.json")
            if let data = try? Data(contentsOf: file), let r = try? JSONDecoder().decode(Record.self, from: data) {
                let key = Key(package: r.package, id: r.id)
                if records[key] == nil || name == defaultFolderName(key) {
                    records[key] = r
                    folders[key] = dir
                }
            }
        }
        NotificationCenter.default.addObserver(forName: Notification.Name("exact.transfers"), object: nil, queue: nil) { note in
            guard let box = note.object as? NSMutableDictionary else { return }
            let args = box as? [String: Any] ?? [:]
            box["reply"] = args["op"] as? String == "start" ? handle(args) : onMain { handle(args) }
        }
        if records.values.contains(where: { !$0.ended }) {
            DispatchQueue.main.async { for d in Set(records.values.filter { !$0.ended }.map(\.discretionary)) { _ = session(d) } }
        }
    }

    private static func onMain<T>(_ work: () -> T) -> T {
        Thread.isMainThread ? work() : DispatchQueue.main.sync(execute: work)
    }

    private static func session(_ discretionary: Bool) -> URLSession {
        if let s = sessions[discretionary] { return s }
        let c = URLSessionConfiguration.background(withIdentifier: identifier(discretionary))
        c.isDiscretionary = discretionary
        #if os(iOS)
        c.sessionSendsLaunchEvents = true
        #endif
        let s = URLSession(configuration: c, delegate: delegate, delegateQueue: .main)
        sessions[discretionary] = s
        return s
    }

    /// iOS relaunched the app for `identifier`'s events: the session made
    /// again before this returns, `completion` called when the wake its
    /// endings raise is done.
    static func events(_ identifier: String, _ completion: @escaping () -> Void) {
        install()
        guard identifier == self.identifier(false) || identifier == self.identifier(true) else { return completion() }
        relaunched[identifier] = completion
        _ = session(identifier == self.identifier(true))
        WakeStore.log("transfers: relaunched for \(identifier)")
    }

    private static func keep(_ r: Record) {
        let key = Key(package: r.package, id: r.id)
        records[key] = r
        let dir = folder(key)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if let data = try? JSONEncoder().encode(r) { try? data.write(to: dir.appendingPathComponent("record.json"), options: .atomic) }
    }

    private static func cancelTasks(for r: Record) {
        let token = r.generation ?? r.id
        if let cancel = cancelSessionTasks { cancel(r.discretionary, token); return }
        guard !r.ended || sessions[r.discretionary] != nil else { return }
        let s = sessions[r.discretionary] ?? session(r.discretionary)
        s.getAllTasks { tasks in
            for t in tasks where belongs(t.taskDescription, to: token) { t.cancel() }
        }
    }

    private static func handle(_ box: [String: Any]) -> Any? {
        guard let package = box["package"] as? String else { return nil }
        let id = box["id"] as? String ?? ""
        let key = Key(package: package, id: id)
        switch box["op"] as? String {
        case "start":
            let total = (box["downloadTotal"] as? NSNumber)?.int64Value
            return start(package, id, box["requests"] as? [[String: Any]] ?? [], discretionary: box["discretionary"] as? Bool ?? false, downloadTotal: total, roots: box["roots"] as? [String: URL] ?? [:])
        case "abort":
            guard let r = records[key], !r.ended else { return false }
            cancelTasks(for: r)
            return true
        case "retire":
            guard let r = records.removeValue(forKey: key) else { return nil }
            let dir = folder(key)
            folders[key] = nil
            told[key] = nil
            offering.remove(key)
            try? FileManager.default.removeItem(at: dir)
            cancelTasks(for: r)
            return nil
        case "record": return records[key].map(shown)
        case "ids": return records.values.filter { $0.package == package }.map(\.id).sorted()
        default: return nil
        }
    }

    /// Reserve the key on the main queue while the caller prepares immutable upload files.
    private static func start(_ package: String, _ id: String, _ requests: [[String: Any]], discretionary: Bool, downloadTotal: Int64?, roots: [String: URL]) -> String? {
        let key = Key(package: package, id: id)
        guard !id.isEmpty, !requests.isEmpty, onMain({
            (records[key].map { $0.ended } ?? true) && preparing.insert(key).inserted
        }) else { return "TypeError" }
        defer { _ = onMain { preparing.remove(key) } }
        var planned: [(request: URLRequest, item: Item, boundary: String?)] = []
        for (index, r) in requests.enumerated() {
            guard let text = r["url"] as? String, let url = URL(string: text), ["http", "https"].contains(url.scheme ?? "") else { return "TypeError" }
            var request = URLRequest(url: url)
            let form = r["form"] != nil, body = r["bodyFrom"] != nil
            request.httpMethod = r["method"] as? String ?? (body || form ? "POST" : "GET")
            if body || form {
                guard !(body && form), !["GET", "HEAD"].contains(request.httpMethod?.uppercased() ?? "") else { return "TypeError" }
            }
            for (k, v) in r["headers"] as? [String: String] ?? [:] { request.setValue(v, forHTTPHeaderField: k) }
            let boundary = form ? "exact-" + UUID().uuidString : nil
            if let boundary {
                guard request.value(forHTTPHeaderField: "Content-Type") == nil,
                      let parts = r["form"] as? [[String: Any]], parts.count <= 256,
                      let metadata = try? JSONSerialization.data(withJSONObject: parts, options: .withoutEscapingSlashes),
                      metadata.count <= 64 * 1024 else { return "TypeError" }
                request.setValue("multipart/form-data; boundary=" + boundary, forHTTPHeaderField: "Content-Type")
            }
            var shown = URLComponents(url: url, resolvingAgainstBaseURL: false)
            shown?.user = nil
            shown?.password = nil
            shown?.query = nil
            shown?.fragment = nil
            guard let shownURL = shown?.string else { return "TypeError" }
            var item = Item(index: index, method: request.httpMethod ?? "GET", url: shownURL, upload: body || form)
            item.saveTo = r["saveTo"] as? String
            planned.append((request, item, boundary))
        }
        // Beside the registrations' folders, under a name none has: `safe`
        // escapes a dot.
        let files = FileManager.default
        let generation = UUID().uuidString
        let staging = directory.appendingPathComponent(".start-" + generation)
        try? files.removeItem(at: staging)
        do { try files.createDirectory(at: staging, withIntermediateDirectories: true) } catch { return "UnknownError" }
        for (index, r) in requests.enumerated() {
            guard planned[index].item.upload else { continue }
            let copy = staging.appendingPathComponent("upload-\(index)")
            do {
                if let parts = r["form"] as? [[String: Any]],
                   let boundary = planned[index].boundary {
                    try writeForm(parts, boundary: boundary, roots: roots, to: copy)
                } else if let from = r["bodyFrom"] as? String {
                    try files.copyItem(at: URL(fileURLWithPath: from), to: copy)
                } else { throw InvalidForm() }
            } catch {
                try? files.removeItem(at: staging)
                return error is InvalidForm ? "TypeError" : "NotAllowedError"
            }
            planned[index].item.size = try? files.attributesOfItem(atPath: copy.path)[.size] as? Int64
        }
        var record = Record(id: id, package: package, discretionary: discretionary, requests: planned.map(\.item))
        record.downloadTotal = downloadTotal
        record.generation = generation
        do {
            try JSONEncoder().encode(record).write(to: staging.appendingPathComponent("record.json"))
        } catch {
            try? files.removeItem(at: staging)
            return "UnknownError"
        }
        return onMain {
            let target = defaultFolder(key), previous = folders[key]
            do {
                if files.fileExists(atPath: target.path) { _ = try files.replaceItemAt(target, withItemAt: staging) } else { try files.moveItem(at: staging, to: target) }
            } catch {
                try? files.removeItem(at: staging)
                return "UnknownError"
            }
            if let previous, previous != target { try? files.removeItem(at: previous) }
            folders[key] = target
            records[key] = record
            told[key] = nil
            let s = session(discretionary)
            for (request, item, _) in planned {
                let task = item.upload ? s.uploadTask(with: request, fromFile: target.appendingPathComponent("upload-\(item.index)")) : s.downloadTask(with: request)
                task.taskDescription = "\(generation) \(item.index)"
                task.resume()
            }
            return nil
        }
    }

    private struct InvalidForm: Error {}

    static func writeForm(_ parts: [[String: Any]], boundary: String, roots: [String: URL], to file: URL) throws {
        func lines(_ s: String) -> String {
            s.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n").replacingOccurrences(of: "\n", with: "\r\n")
        }
        // HTML's multipart/form-data encoding makes a name's line breaks CRLF, as a text value's,
        // but not a filename's; then "for field names and filenames for file fields, the result of
        // the encoding in the previous bullet point must be escaped by replacing any 0x0A (LF) bytes
        // with the byte sequence `%0A`, 0x0D (CR) with `%0D` and 0x22 (") with `%22`."
        // https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart-form-data
        func quoted(_ s: String) -> String {
            s.replacingOccurrences(of: "\r", with: "%0D").replacingOccurrences(of: "\n", with: "%0A").replacingOccurrences(of: "\"", with: "%22")
        }
        try Data().write(to: file, options: .withoutOverwriting)
        let output = try FileHandle(forWritingTo: file)
        defer { try? output.close() }
        func write(_ s: String) throws { try output.write(contentsOf: Data(s.utf8)) }
        for part in parts {
            func string(_ key: String) throws -> String? {
                guard let value = part[key], !(value is NSNull) else { return nil }
                guard let s = value as? String else { throw InvalidForm() }
                return s
            }
            guard let name = try string("name") else { throw InvalidForm() }
            let value = try string("value"), from = try string("from")
            let filename = try string("filename"), type = try string("contentType")
            try write("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(quoted(lines(name)))\"")
            if let value, from == nil, filename == nil, type == nil {
                try write("\r\n\r\n\(lines(value))\r\n")
            } else if let from, value == nil {
                let mime = type.flatMap { $0.isEmpty ? nil : $0 } ?? "application/octet-stream"
                guard mime.utf8.allSatisfy({ (32...126).contains($0) }) else { throw InvalidForm() }
                let last = (from as NSString).lastPathComponent
                try write("; filename=\"\(quoted(filename ?? last))\"\r\nContent-Type: \(mime)\r\n\r\n")
                guard let input = AppFileWalk.open(from, roots: roots) else { throw CocoaError(.fileReadNoPermission) }
                defer { try? input.close() }
                while let chunk = try input.read(upToCount: 64 * 1024), !chunk.isEmpty {
                    try output.write(contentsOf: chunk)
                }
                try write("\r\n")
            } else { throw InvalidForm() }
        }
        try write("--\(boundary)--\r\n")
        try output.synchronize()
    }

    /// What a package reads of a record: never a header, a query or a
    /// user name or password.
    private static func shown(_ r: Record) -> [String: Any] {
        let key = Key(package: r.package, id: r.id)
        var out: [String: Any] = ["id": r.id, "result": r.result, "failureReason": r.failureReason,
                                  "uploadTotal": r.requests.reduce(0) { $0 + ($1.size ?? 0) }, "uploaded": r.requests.reduce(0) { $0 + ($1.sent ?? 0) },
                                  "downloadTotal": r.downloadTotal ?? 0, "downloaded": r.requests.reduce(0) { $0 + ($1.received ?? 0) }]
        if let c = r.cancelledReason { out["apple"] = ["cancelledReason": c] }
        out["records"] = r.requests.map { i -> [String: Any] in
            let file = body(key, i.index)
            var o: [String: Any] = ["index": i.index, "url": i.url, "status": i.status ?? 0, "contentType": i.contentType ?? "", "bodyLost": i.bodyLost]
            if FileManager.default.fileExists(atPath: file.path) { o["path"] = file.path }
            if let l = i.location { o["location"] = l }
            if let t = i.saveTo { o["saveTo"] = t }
            return o
        }
        return out
    }

    // MARK: endings

    private static func resolve(_ task: URLSessionTask) -> (key: Key, record: Record, index: Int)? {
        guard let (token, index) = which(task.taskDescription), index >= 0 else { return nil }
        if let found = records.first(where: { $0.value.generation == token }), index < found.value.requests.count {
            return (found.key, found.value, index)
        }
        let legacy = records.filter { $0.value.generation == nil && $0.value.id == token }
        if legacy.count == 1, let found = legacy.first, index < found.value.requests.count {
            return (found.key, found.value, index)
        }
        return nil
    }

    static func received(_ task: URLSessionTask, _ data: Data) {
        guard let (key, _, index) = resolve(task) else { return }
        let file = body(key, index)
        try? FileManager.default.createDirectory(at: folder(key), withIntermediateDirectories: true)
        if let h = try? FileHandle(forWritingTo: file) { h.seekToEndOfFile(); h.write(data); h.closeFile() } else { try? data.write(to: file) }
        progressed(task) { $0.received = ($0.received ?? 0) + Int64(data.count) }
    }

    /// A request's bytes moved: kept in memory, written with the ending, and
    /// told at most once a second. A download past `downloadTotal` cancels
    /// every task in the registration and fails `download-total-exceeded`.
    static func progressed(_ task: URLSessionTask, _ change: (inout Item) -> Void) {
        guard var (key, r, index) = resolve(task) else { return }
        change(&r.requests[index])
        if let ceiling = r.downloadTotal, ceiling > 0, r.requests.reduce(0, { $0 + ($1.received ?? 0) }) > ceiling, r.failureReason.isEmpty {
            r.failureReason = "download-total-exceeded"
            task.cancel()
            cancelTasks(for: r)
        }
        records[key] = r
        if told[key].map({ Date().timeIntervalSince($0) >= 1 }) ?? true {
            told[key] = Date()
            tell(r)
        }
    }

    private static func tell(_ r: Record) {
        let body: [String: Any] = ["package": r.package, "id": r.id]
        NotificationCenter.default.post(name: Notification.Name("exact.transfers.changed"), object: body as NSDictionary)
    }

    static func downloaded(_ task: URLSessionTask, to location: URL) {
        guard let (key, _, index) = resolve(task) else { return }
        let file = body(key, index)
        try? FileManager.default.createDirectory(at: folder(key), withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: file)
        try? FileManager.default.moveItem(at: location, to: file)
    }

    static func completed(_ task: URLSessionTask, _ error: Error?) {
        guard var (key, r, index) = resolve(task) else { return }
        var i = r.requests[index]
        let http = task.response as? HTTPURLResponse
        i.ended = true
        i.status = http?.statusCode
        i.contentType = http?.value(forHTTPHeaderField: "Content-Type")
        i.location = http?.value(forHTTPHeaderField: "Location")
        i.length = http.map { $0.expectedContentLength }
        // A small body's progress may never be told; the task's counts are final here.
        i.sent = max(i.sent ?? 0, task.countOfBytesSent)
        i.received = max(i.received ?? 0, task.countOfBytesReceived)
        let have = (try? FileManager.default.attributesOfItem(atPath: body(key, index).path)[.size] as? Int64) ?? 0
        i.bodyLost = error == nil && (i.length ?? 0) > have
        if let e = error as NSError? {
            i.error = e.localizedDescription
            if e.code == NSURLErrorCancelled && r.failureReason == "download-total-exceeded" {
                // Cancelled by the carrier at the ceiling, not by the app.
            } else if e.code == NSURLErrorCancelled {
                r.failureReason = "aborted"
                r.cancelledReason = e.userInfo[NSURLErrorBackgroundTaskCancelledReasonKey] as? Int
            } else if r.failureReason.isEmpty {
                r.failureReason = "fetch-error"
            }
        } else if let s = i.status, !(200..<300).contains(s), r.failureReason.isEmpty {
            r.failureReason = "bad-status"
        }
        r.requests[index] = i
        if r.ended { r.result = r.failureReason.isEmpty ? "success" : "failure" }
        keep(r)
        tell(r)
        WakeStore.log("transfers: \(r.id) \(index) ended \(i.status.map(String.init) ?? i.error ?? "?")\(i.bodyLost ? ", its body lost" : "")")
        // While the app runs and no relaunch waits on these events, the ending is offered now.
        if r.ended, relaunched[identifier(r.discretionary)] == nil { offer([key]) }
    }

    fileprivate static func finished(_ session: URLSession) {
        guard let identifier = session.configuration.identifier, let completion = relaunched.removeValue(forKey: identifier) else { return }
        let discretionary = identifier == self.identifier(true)
        let ended = records.filter { $0.value.discretionary == discretionary && $0.value.ended && $0.value.delivered < 3 }.map(\.key)
        WakeStore.log("transfers: \(identifier)'s events are in: \(ended.count) ended")
        offer(ended, completion: completion)
    }

    /// The ended registrations not yet retired, once a module is ready at a launch (D10).
    static func ready() {
        let held = records.filter { $0.value.ended && !offering.contains($0.key) }.map(\.key)
        if !held.isEmpty { offer(held) }
    }

    private static func offer(_ keys: [Key], completion: (() -> Void)? = nil) {
        guard !keys.isEmpty else { completion?(); return }
        offering.formUnion(keys)
        for key in keys { records[key]?.delivered += 1; records[key].map(keep) }
        WakeStore.transfer(keys.compactMap { key in records[key].map { ($0.package, $0.id) } }) { _ in
            offering.subtract(keys)
            completion?()
        }
    }

    private static func which(_ task: URLSessionTask) -> (String, Int)? { which(task.taskDescription) }

    /// Whether a task of this description is one of registration `id`'s:
    /// `"album 2 0"` is `"album 2"`'s, not `"album"`'s.
    static func belongs(_ description: String?, to id: String) -> Bool { which(description)?.0 == id }

    /// The registration id and request index a task's description names
    /// (`"<id> <index>"`); the id may hold spaces.
    private static func which(_ description: String?) -> (String, Int)? {
        guard let d = description, let space = d.lastIndex(of: " "), let index = Int(d[d.index(after: space)...]) else { return nil }
        return (String(d[..<space]), index)
    }

    private final class Delegate: NSObject, URLSessionDataDelegate, URLSessionDownloadDelegate {
        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) { received(dataTask, data) }
        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
            downloaded(downloadTask, to: location)
        }
        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) { completed(task, error) }
        func urlSession(_ session: URLSession, task: URLSessionTask, didSendBodyData bytesSent: Int64, totalBytesSent: Int64, totalBytesExpectedToSend: Int64) {
            progressed(task) { $0.sent = totalBytesSent }
        }
        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64, totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
            progressed(downloadTask) { $0.received = totalBytesWritten }
        }
        func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) { finished(session) }
    }
}

extension ExactApp {
    /// `application(_:handleEventsForBackgroundURLSession:completionHandler:)`:
    /// the carrier's session made again before it returns (LLP 1133.017 D10).
    public func handleTransferEvents(_ identifier: String, completion: @escaping () -> Void) {
        TransferCarrier.events(identifier, completion)
    }
}
