import Foundation

/// One complete generation's resolver. Stored bytes are verified once and
/// retained; an absent name never falls through to another generation.
public final class AssetResolver {
    package let root: URL
    package let publicationID: String
    private let digests: [String: String]?
    private let names: [String]?
    private let nameSet: Set<String>?
    private let read: ((String, Bool) throws -> Data?)?
    /// Loader state tied to this generation's lifetime (such as PlanURL's deferred asset table).
    package let retained: AnyObject?
    package var isComplete: Bool { names != nil }
    package var hasDigests: Bool { digests != nil }
    private var cache: [String: Data] = [:]
    private var files: [String: URL] = [:]
    private var directory: URL?
    private let lock = NSRecursiveLock()
    private var lastRefusal: String?
    /// The root with its symlinks resolved, once: resolving reads each component.
    private lazy var base = root.standardizedFileURL.resolvingSymlinksInPath()
    package var refusal: String? { lock.lock(); defer { lock.unlock() }; return lastRefusal }
    package var encodedCacheBytes: Int { lock.lock(); defer { lock.unlock() }; return cache.values.reduce(0) { $0 + $1.count } }

    package func hasSameAssets(as other: AssetResolver) -> Bool {
        publicationID == other.publicationID || (digests != nil && digests == other.digests)
    }

    /// Compare by manifest digests without reading payload bytes.
    package func hasSameAsset(_ name: String, as other: AssetResolver) -> Bool {
        guard let before = digests, let after = other.digests else { return false }
        return before[name] == after[name]
    }

    /// Compare with verified contents without reopening an old publication.
    package func hasSameAsset(_ name: String, as other: AssetResolver, bytes: Data?) -> Bool {
        if hasDigests && other.hasDigests { return hasSameAsset(name, as: other) }
        guard let bytes else { return false }
        lock.lock(); let saved = cache[name]; lock.unlock()
        return saved == bytes
    }

    /// Verified bytes already in memory for `name`, only when this generation's
    /// manifest digest and byte count match. Performs no I/O.
    package func verifiedBytes(_ name: String, digest: String, count: Int) -> Data? {
        guard digests?[name] == digest else { return nil }
        lock.lock(); let bytes = cache[name]; lock.unlock()
        guard let bytes, bytes.count == count else { return nil }
        return bytes
    }

    /// A complete provider never falls through to the embedded directory.
    public init(root: URL, names: [String], generation: String = UUID().uuidString, read: @escaping (String) throws -> Data?) {
        self.root = root; self.names = names; nameSet = Set(names); self.read = { name, _ in try read(name) }
        publicationID = generation; digests = nil; retained = nil
    }

    /// Own verified payloads without retaining texture heap buffers. The private
    /// files live exactly as long as this generation and can be read after loss.
    package convenience init(root: URL, verified: [String: Data], digests: [String: String]? = nil) throws {
        try self.init(root: root, names: Array(verified.keys), verified: verified, digests: digests, retained: nil, read: nil)
    }

    /// A complete generation with eager verified payloads, manifest digests for
    /// the whole roster, and an optional on-demand reader for deferred names.
    package init(root: URL, names: [String], verified: [String: Data], digests: [String: String]? = nil,
                 retained: AnyObject? = nil, read: ((String, Bool) throws -> Data?)? = nil) throws {
        self.root = root; self.names = names; nameSet = Set(names); self.read = read
        publicationID = UUID().uuidString; self.digests = digests; self.retained = retained
        for name in names {
            guard Self.validPath(name) else { throw CocoaError(.fileReadInvalidFileName) }
        }
        for (name, bytes) in verified {
            guard Self.validPath(name) else { throw CocoaError(.fileReadInvalidFileName) }
            if name.hasSuffix(".tex") { _ = try materialize(name, bytes) }
            else { cache[name] = bytes }
        }
    }

    private func materialize(_ name: String, _ bytes: Data) throws -> URL {
        if directory == nil {
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-generation-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
            directory = dir
        }
        let filename = Data(name.utf8).base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
        let url = directory!.appendingPathComponent(filename)
        try bytes.write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o400], ofItemAtPath: url.path)
        files[name] = url
        return url
    }

    package init(root: URL) {
        self.root = root; names = nil; nameSet = nil; read = nil; digests = nil; retained = nil
        publicationID = "embedded:" + (Bundle.main.infoDictionary?["ExactWidgetGeneration"] as? String ?? root.path)
    }

    deinit { if let directory { try? FileManager.default.removeItem(at: directory) } }

    /// An asset's bytes. Content chooses names (a frame's `src`, a guest page's request), so one that is no asset's, valid
    /// or not, is absent and refuses nothing; an asset that fails to read refuses the generation.
    package func bytes(_ name: String, cacheBytes: Bool = true) -> Data? {
        guard Self.validPath(name) else { return nil }
        do { return try delivery(name, cacheBytes: cacheBytes) } catch { refuse(error.localizedDescription); return nil }
    }

    private func refuse(_ why: String) {
        lock.lock(); defer { lock.unlock() }
        lastRefusal = lastRefusal ?? why
    }

    private enum Source {
        case file(URL, embedded: Bool)
        case provider((String, Bool) throws -> Data?)
    }

    /// Safe on any thread. The bytes are read outside the lock, from a file or
    /// the provider, so a read that blocks (a texture a GPU canvas reads off the
    /// main thread, a file a privacy check holds) holds up no other lookup.
    package func delivery(_ name: String, cacheBytes: Bool = true) throws -> Data? {
        let source: Source
        do {
            lock.lock(); defer { lock.unlock() }
            guard Self.validPath(name) else { throw CocoaError(.fileReadInvalidFileName) }
            if let bytes = cache[name] { return bytes }
            if let url = files[name] { source = .file(url, embedded: false) }
            else if let read {
                guard nameSet?.contains(name) == true else { return nil }
                source = .provider(read)
            } else {
                guard !isComplete, let url = embeddedURL(name) else { return nil }
                source = .file(url, embedded: true)
            }
        }
        switch source {
        case .provider(let read):
            let bytes: Data?
            do { bytes = try read(name, cacheBytes) } catch { refuse(error.localizedDescription); return nil }
            if let bytes, cacheBytes, !name.hasSuffix(".tex") { lock.lock(); cache[name] = bytes; lock.unlock() }
            return bytes
        case .file(let file, let embedded):
            do { return try Data(contentsOf: file) }
            catch let error as CocoaError where embedded && Self.namesNoFile(error) { return nil }
        }
    }

    /// Whether a read failed because its path is no file's: nothing is there, a directory is, or a file is on the way
    private static func namesNoFile(_ error: CocoaError) -> Bool {
        let posix = (error.underlying as? POSIXError)?.code
        return error.code == .fileReadNoSuchFile || posix == .EISDIR || posix == .ENOTDIR
    }

    /// `exact`: a package's lookup (LLP 1067.001 D5). Its copy of an update's file has a directory of its own: two
    /// directories whose names differ only in letter case are one on a case-insensitive volume.
    package func url(_ name: String, maximumBytes: Int? = nil, cacheBytes: Bool = true, exact: Bool = false) -> URL? {
        let key = exact ? "\0" + name : name
        do {
            lock.lock(); defer { lock.unlock() }
            guard isComplete else { return embeddedURL(name, exact: exact) }
            if let url = files[key] { return url }
        }
        // Read outside the lock, as `bytes` does; materialize under it.
        guard let bytes = bytes(name, cacheBytes: cacheBytes) else { return nil }
        if let maximumBytes, bytes.count > maximumBytes { return nil }
        lock.lock(); defer { lock.unlock() }
        if let url = files[key] { return url } // another thread materialized it meanwhile
        do {
            if directory == nil {
                let dir = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true).appendingPathComponent("exact-generation-\(UUID().uuidString)", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
                directory = dir
            }
            let url = exact
                ? directory!.appendingPathComponent(UUID().uuidString).appendingPathComponent((name as NSString).lastPathComponent)
                : directory!.appendingPathComponent(name)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try bytes.write(to: url, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o400], ofItemAtPath: url.path)
            files[key] = url
            return url
        } catch { lastRefusal = lastRefusal ?? "verified asset materialization failed: \(error)"; return nil }
    }

    /// The asset's file in the signed bundle, when this is the embedded
    /// generation and the file is there; a complete generation has none.
    package func bundledURL(_ name: String) -> URL? {
        lock.lock(); defer { lock.unlock() }
        guard !isComplete, let url = embeddedURL(name) else { return nil }
        return url
    }

    /// The complete shader names, without loading the optional GPU module.
    package func shaderSources() -> [String: Data] {
        let names: [String]
        if let completeNames = self.names { names = completeNames.filter { $0.hasPrefix("shaders/") && $0.hasSuffix(".wgsl") } }
        else {
            let fm = FileManager.default
            let prefix = fm.fileExists(atPath: root.appendingPathComponent("shaders").path) ? "shaders" : "gpu/shaders"
            names = ((try? fm.contentsOfDirectory(atPath: root.appendingPathComponent(prefix).path)) ?? []).filter { $0.hasSuffix(".wgsl") }.map { prefix + "/" + $0 }
        }
        var sources: [String: Data] = [:]
        for name in names { if let data = bytes(name) { sources[URL(fileURLWithPath: name).deletingPathExtension().lastPathComponent] = data } }
        return sources
    }

    /// The same cases and byte limit as gpu::asset_name.
    package static func validAssetName(_ name: String) -> Bool {
        let bytes = Array(name.utf8)
        return !bytes.isEmpty && bytes.count <= 128
            && bytes.allSatisfy { $0 >= 32 && $0 < 127 && $0 != 92 }
            && name.split(separator: "/", omittingEmptySubsequences: false).allSatisfy { !$0.isEmpty && $0 != "." && $0 != ".." }
    }

    private static func validPath(_ name: String) -> Bool { validAssetName(name.hasPrefix("assets/") ? String(name.dropFirst(7)) : name) }

    private func embeddedURL(_ name: String, exact: Bool = false) -> URL? {
        guard Self.validPath(name) else { return nil }
        let url = base.appendingPathComponent(name).standardizedFileURL.resolvingSymlinksInPath()
        guard url.path.hasPrefix(base.path + "/") else { return nil }
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), !isDir.boolValue else { return nil }
        if exact {
            guard let basePath = try? base.resourceValues(forKeys: [.canonicalPathKey]).canonicalPath,
                  let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .canonicalPathKey]),
                  values.isRegularFile == true,
                  values.canonicalPath == (basePath == "/" ? "/" : basePath + "/") + name else { return nil }
        }
        return url
    }
}

extension AssetResolver {
    package func widgetNames() throws -> [String] {
        if let names { return names }
        let fm = FileManager.default
        var names: [String] = []
        for tree in ["plans", "assets", "typescript", "activities"] {
            let base = root.appendingPathComponent(tree, isDirectory: true)
            guard let walker = fm.enumerator(at: base, includingPropertiesForKeys: [.isRegularFileKey]) else { continue }
            for case let file as URL in walker where try file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true {
                names.append(tree + "/" + String(file.path.dropFirst(base.path.count + 1)))
            }
        }
        return names
    }
}
