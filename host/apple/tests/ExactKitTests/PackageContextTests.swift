import XCTest
import ExactPackage
@testable import ExactCore
@testable import ExactKit
@testable import ExactNativeViews

/// A package's context names the session's directories and a label the same
/// at every launch (#315): what the host makes a session's module with, which
/// `ExactExtensions.context` hands each package's context.
final class PackageContextTests: XCTestCase {
    func testTheSampleHostsSessionsKeepDistinctLabelsAcrossLaunches() throws {
        // Each round is a launch: the sample host makes `a` and `b` again.
        for _ in 0..<2 {
            let a = ExactApp.shared.makeSession(label: "a"), b = ExactApp.shared.makeSession(label: "b")
            defer { a.destroy(); b.destroy() }
            for (session, label) in [(a, "a"), (b, "b")] {
                let made = NativeViews.moduleContext(session), roots = NativeViews.roots(session: session)
                XCTAssertEqual(made["session"] as? String, label)
                XCTAssertEqual(made["data"] as? String, roots.data)
                XCTAssertEqual(made["cache"] as? String, roots.cache)
                XCTAssertEqual(made["temporary"] as? String, roots.temporary)
            }
        }
    }

    func testUnnamedSessionsTakeTheFirstFreeLabel() {
        let first = ExactApp.shared.makeSession(), second = ExactApp.shared.makeSession()
        defer { second.destroy() }
        XCTAssertNotEqual(first.label, second.label)
        XCTAssertTrue(first.label.hasPrefix("session-"), first.label)
        let label = first.label
        first.destroy()
        let again = ExactApp.shared.makeSession()
        defer { again.destroy() }
        XCTAssertEqual(again.label, label, "the same order of sessions, the same labels")
    }

    func testAPackageContextCarriesTheLabelAndRoots() {
        let base = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true).appendingPathComponent("package-roots")
        let (data, cache, temporary) = (base.appendingPathComponent("data"), base.appendingPathComponent("cache"), base.appendingPathComponent("temporary"))
        let context = ExactPackageContext(agent: true, session: "2", hostSession: "owner", label: "b",
                                          data: data, cache: cache, temporary: temporary,
                                          changed: { _ in }, log: { _ in }, now: { 0 })
        XCTAssertEqual(context.label, "b")
        XCTAssertEqual([context.data, context.cache, context.temporary], [data, cache, temporary])
        // A context made with no label (a test's) is labelled by its session.
        XCTAssertEqual(ExactPackageContext(agent: false, session: "7", changed: { _ in }, log: { _ in }, now: { 0 }).label, "7")
        XCTAssertNil(context.asset("assets/x.png"))
        let custom = URL(fileURLWithPath: "/tmp/custom.png")
        let wired = ExactPackageContext(agent: false, session: "8", changed: { _ in }, log: { _ in }, now: { 0 }, asset: { $0 == "assets/x.png" ? custom : nil })
        XCTAssertEqual(wired.asset("assets/x.png"), custom)
        XCTAssertNil(wired.asset("assets/other.png"))
    }

    func testAPackageResolvesAppAssetsAndRejectsInvalidPaths() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-pkg-asset-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets/sub", isDirectory: true), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets/assets", isDirectory: true), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("typescript", isDirectory: true), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let xFile = dir.appendingPathComponent("assets/x.png")
        let nestedFile = dir.appendingPathComponent("assets/sub/nested.png")
        let doubleFile = dir.appendingPathComponent("assets/assets/x.png")
        try Data("emb-x".utf8).write(to: xFile)
        try Data("emb-nested".utf8).write(to: nestedFile)
        try Data("emb-double".utf8).write(to: doubleFile)
        try Data("secret".utf8).write(to: dir.appendingPathComponent("Info.plist"))
        try Data("bytecode".utf8).write(to: dir.appendingPathComponent("typescript/app.hbc"))
        let pinFile = dir.appendingPathComponent("assets/Pin.png")
        try Data("emb-pin".utf8).write(to: pinFile)
        // Matching files for URL forms: package lookup must still reject them before resolution.
        try Data("url-data".utf8).write(to: dir.appendingPathComponent("assets/data:,pin"))
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets/app:/data", isDirectory: true), withIntermediateDirectories: true)
        try Data("url-app".utf8).write(to: dir.appendingPathComponent("assets/app:/data/pin.png"))
        try Data("url-scheme".utf8).write(to: dir.appendingPathComponent("assets/store:night.png"))
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets/pins", isDirectory: true), withIntermediateDirectories: true)
        try Data("emb-colon".utf8).write(to: dir.appendingPathComponent("assets/pins/store:night.png"))
        XCTAssertEqual(mkfifo(dir.appendingPathComponent("assets/fifo.png").path, 0o600), 0)
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent("assets/escape.png"), withDestinationURL: dir.appendingPathComponent("Info.plist"))
        let caseInsensitive = FileManager.default.fileExists(atPath: dir.appendingPathComponent("assets/pin.png").path)

        let resolver = AssetResolver(root: dir)
        for table in [hatchHostTable, hatchHostTableOff] {
            let probe = try PackageAssetBridgeProbe(table: table) { name, strict in
                resolver.url(name, maximumBytes: 128 * 1024 * 1024, cacheBytes: false, exact: strict)
            }
            defer { probe.close() }

            let bare = try XCTUnwrap(probe.asset("x.png"))
            let prefixed = try XCTUnwrap(probe.asset("assets/x.png"))
            XCTAssertEqual(bare.resolvingSymlinksInPath(), xFile.resolvingSymlinksInPath())
            XCTAssertEqual(prefixed.resolvingSymlinksInPath(), bare.resolvingSymlinksInPath())
            XCTAssertEqual(try Data(contentsOf: bare), Data("emb-x".utf8))

            let nested = try XCTUnwrap(probe.asset("sub/nested.png"))
            XCTAssertEqual(nested.resolvingSymlinksInPath(), nestedFile.resolvingSymlinksInPath())
            XCTAssertEqual(try XCTUnwrap(probe.asset("assets/sub/nested.png")).resolvingSymlinksInPath(), nested.resolvingSymlinksInPath())

            let doublePrefixed = try XCTUnwrap(probe.asset("assets/assets/x.png"))
            XCTAssertEqual(doublePrefixed.resolvingSymlinksInPath(), doubleFile.resolvingSymlinksInPath())
            // Only a first segment's colon is a URL's scheme.
            XCTAssertEqual(try Data(contentsOf: XCTUnwrap(probe.asset("pins/store:night.png"))), Data("emb-colon".utf8))

            let offMain = try XCTUnwrap(probe.asset("assets/x.png", worker: true))
            XCTAssertEqual(offMain.resolvingSymlinksInPath(), xFile.resolvingSymlinksInPath())

            let rejected = [
                "", "assets/", "../secret", "assets/../x", "assets/sub/../x", "assets/./x",
                "/assets/x.png", "/etc/passwd", "https://example.com/x.png", "data:image/png;base64,AA==",
                "data:,pin", "assets/data:,pin", "app:/data/pin.png", "assets/app:/data/pin.png", "store:night.png",
                "assets\\x.png", "assets/sub", "assets/sub/", "assets/missing.png",
                "Info.plist", "typescript/app.hbc", String(repeating: "a", count: 129), "é.png",
            ]
            for bad in rejected {
                XCTAssertNil(try probe.asset(bad), "expected nil for \(bad)")
            }

            // A package gets a regular file at exactly the name it asked for, as an update's roster
            // answers; the module form answers as it did, by the volume's case rule.
            XCTAssertEqual(try XCTUnwrap(probe.asset("Pin.png")).resolvingSymlinksInPath(), pinFile.resolvingSymlinksInPath())
            for name in ["pin.png", "assets/pin.png", "fifo.png", "escape.png"] {
                XCTAssertNil(try probe.asset(name), "expected nil for \(name)")
            }
            XCTAssertEqual(probe.moduleAsset("pin.png")?.resolvingSymlinksInPath(), caseInsensitive ? pinFile.resolvingSymlinksInPath() : nil)
        }
    }
}

private final class PackageAssetBridgeProbe {
    private typealias Changed = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, UInt32) -> Void
    private typealias Now = @convention(c) (UnsafeMutableRawPointer?) -> Double
    private typealias Create = @convention(c) (UnsafePointer<UInt8>?, UInt32, UnsafeMutableRawPointer?, Changed?, Now?, UnsafeMutablePointer<UInt8>?, UInt32) -> UnsafeMutableRawPointer?
    private typealias Destroy = @convention(c) (UnsafeMutableRawPointer?) -> Void
    private typealias Connect = @convention(c) (UnsafeMutableRawPointer?, UnsafeRawPointer?) -> Void
    private typealias Reply = @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafePointer<UInt8>?, Int) -> Void
    private typealias Later = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, UnsafeMutableRawPointer?, Reply?) -> Void

    private final class AnswerBox {
        let done = DispatchSemaphore(value: 0)
        var body: [String: Any]?
    }

    private let destroyFn: Destroy
    private let laterFn: Later
    private var instance: UnsafeMutableRawPointer?
    private var host: UnsafeMutableRawPointer?

    init(table hostTable: UnsafeRawPointer, resolve: @escaping (String, Bool) -> URL?) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_PACKAGE_REGISTRATION_MODULE"])
        guard let library = dlopen(path, RTLD_NOW | RTLD_LOCAL) else {
            throw NSError(domain: "PackageAssetBridgeProbe", code: 1, userInfo: [NSLocalizedDescriptionKey: String(cString: dlerror())])
        }
        let symbol = try XCTUnwrap(dlsym(library, "exact_native_abi"))
        let abi = unsafeBitCast(symbol, to: (@convention(c) () -> UnsafeRawPointer).self)()
        let create = abi.load(fromByteOffset: 72, as: Create.self)
        destroyFn = abi.load(fromByteOffset: 80, as: Destroy.self)
        laterFn = abi.load(fromByteOffset: 88, as: Later.self)
        let connect = abi.load(fromByteOffset: 120, as: Connect.self)
        let hostPtr = Unmanaged.passUnretained(self).toOpaque()
        host = hostPtr
        registerHatchAssetResolver(host: hostPtr, resolve: resolve)
        let config = Array("{}".utf8)
        instance = try config.withUnsafeBufferPointer { buf in
            try XCTUnwrap(create(buf.baseAddress, UInt32(buf.count), hostPtr, { _, _, _ in }, { _ in 0 }, nil, 0))
        }
        connect(instance, hostTable)
    }

    func asset(_ path: String, worker: Bool = false) throws -> URL? {
        guard let instance else { return nil }
        let req = try JSONSerialization.data(withJSONObject: [
            "extension": "registration-probe", "source": "asset", "args": ["path": path, "worker": worker],
        ])
        let box = AnswerBox()
        let onReply: Reply = { ctx, _, bytes, count in
            guard let ctx else { return }
            let box = Unmanaged<AnswerBox>.fromOpaque(ctx).takeRetainedValue()
            if let bytes { box.body = try? JSONSerialization.jsonObject(with: Data(bytes: bytes, count: count)) as? [String: Any] }
            box.done.signal()
        }
        req.withUnsafeBytes { buf in
            laterFn(instance, buf.bindMemory(to: UInt8.self).baseAddress, req.count, Unmanaged.passRetained(box).toOpaque(), onReply)
        }
        XCTAssertEqual(box.done.wait(timeout: .now() + 5), .success)
        return (box.body?["path"] as? String).map(URL.init(fileURLWithPath:))
    }

    /// `ExactModuleContext.asset(_:)`'s answer for the same session, through the host's slot.
    func moduleAsset(_ path: String) -> URL? {
        let input = Array(path.utf8)
        var out = [UInt8](repeating: 0, count: 4096)
        let count = Int(hatchAsset(host, input, UInt32(input.count), &out, UInt32(out.count)))
        return count > 0 ? URL(fileURLWithPath: String(decoding: out.prefix(count), as: UTF8.self)) : nil
    }

    func close() {
        if let host { unregisterHatchAssetResolver(host: host); self.host = nil }
        if let instance { self.instance = nil; destroyFn(instance) }
    }

    deinit { close() }
}
