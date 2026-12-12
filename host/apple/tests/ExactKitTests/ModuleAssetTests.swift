import XCTest
@testable import ExactCore
@testable import ExactKit
@testable import ExactNativeViews

final class ModuleAssetTests: XCTestCase {
    private func callHatchAsset(host: UnsafeMutableRawPointer?, path: String, table: UnsafeRawPointer = hatchHostTable) -> URL? {
        guard table.load(as: UInt32.self) >= 216,
              let raw = table.load(fromByteOffset: 208, as: UnsafeRawPointer?.self) else { return nil }
        let fn = unsafeBitCast(raw, to: HatchAssetFn.self)
        let input = Array(path.utf8)
        var cap = 16 // intentionally small to exercise two-call resize
        for _ in 0..<3 {
            var buf = [UInt8](repeating: 0, count: cap)
            let needed = input.withUnsafeBufferPointer { s in
                buf.withUnsafeMutableBufferPointer { d in
                    Int(fn(host, s.baseAddress, UInt32(s.count), d.baseAddress, UInt32(d.count)))
                }
            }
            guard needed > 0 else { return nil }
            if needed <= cap { return String(bytes: buf.prefix(needed), encoding: .utf8).map(URL.init(fileURLWithPath:)) }
            cap = needed
        }
        return nil
    }

    func testEmbeddedResolverRejectsMissingAndDirectories() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-asset-emb-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets/sub", isDirectory: true), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("assets/ding.txt")
        try Data("hello".utf8).write(to: file)

        let resolver = AssetResolver(root: dir)
        XCTAssertEqual(resolver.url("assets/ding.txt")?.resolvingSymlinksInPath(), file.resolvingSymlinksInPath())
        XCTAssertNil(resolver.url("assets/missing.txt"))
        XCTAssertNil(resolver.url("assets/sub"))
        XCTAssertNil(resolver.bundledURL("assets/sub"))
        XCTAssertNil(resolver.url("assets/../Info.plist"))
    }

    func testBridgeCanonicalizesAssetsNamespaceAndBlocksInternalFiles() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-asset-bridge-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets", isDirectory: true), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("typescript", isDirectory: true), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let assetFile = dir.appendingPathComponent("assets/clip.bin")
        try Data("clip".utf8).write(to: assetFile)
        try Data("secret".utf8).write(to: dir.appendingPathComponent("Info.plist"))
        try Data("bytecode".utf8).write(to: dir.appendingPathComponent("typescript/app.hbc"))

        let resolver = AssetResolver(root: dir)
        let host = UnsafeMutableRawPointer(bitPattern: 0x1067_0001)!
        registerHatchAssetResolver(host: host) { name, _ in resolver.url(name, maximumBytes: 1024 * 1024, cacheBytes: false) }
        defer { unregisterHatchAssetResolver(host: host) }

        XCTAssertEqual(callHatchAsset(host: host, path: "clip.bin")?.resolvingSymlinksInPath(), assetFile.resolvingSymlinksInPath())
        XCTAssertEqual(callHatchAsset(host: host, path: "assets/clip.bin")?.resolvingSymlinksInPath(), assetFile.resolvingSymlinksInPath())
        XCTAssertNil(callHatchAsset(host: host, path: "Info.plist"))
        XCTAssertNil(callHatchAsset(host: host, path: "typescript/app.hbc"))
        XCTAssertNil(callHatchAsset(host: host, path: "../Info.plist"))
        XCTAssertNil(callHatchAsset(host: host, path: "assets/missing.bin"))
    }

    func testOTAMaterializationWorksOffMainThreadAndStaysPinnedAcrossSwap() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-asset-ota-\(UUID().uuidString)", isDirectory: true)
        var reads = 0
        let payload = Data("verified-ota-bytes".utf8)
        let gen1 = AssetResolver(root: dir, names: ["assets/model.bin"], read: { name in
            reads += 1
            return name == "assets/model.bin" ? payload : nil
        })
        let gen2 = AssetResolver(root: dir, names: ["assets/model.bin"], read: { name in
            return name == "assets/model.bin" ? Data("gen2-bytes".utf8) : nil
        })

        let lock = NSLock()
        var current: AssetResolver = gen1
        var pinned: [ObjectIdentifier: AssetResolver] = [:]
        let host = UnsafeMutableRawPointer(bitPattern: 0x1067_0002)!
        registerHatchAssetResolver(host: host) { name, _ in
            let r = lock.withLock { current }
            guard let url = r.url(name, maximumBytes: 1024 * 1024, cacheBytes: false) else { return nil }
            if r.isComplete { lock.withLock { pinned[ObjectIdentifier(r)] = r } }
            return url
        }
        defer { unregisterHatchAssetResolver(host: host) }

        let exp = expectation(description: "background resolve")
        var resolved1: URL?
        DispatchQueue.global(qos: .userInitiated).async {
            resolved1 = self.callHatchAsset(host: host, path: "model.bin")
            exp.fulfill()
        }
        wait(for: [exp], timeout: 5.0)
        let url1 = try XCTUnwrap(resolved1)
        XCTAssertEqual(try Data(contentsOf: url1), payload)
        XCTAssertEqual(reads, 1)

        // Swap to gen2: url1 stays readable because gen1 is pinned until teardown.
        lock.withLock { current = gen2 }
        XCTAssertEqual(try Data(contentsOf: url1), payload)
        let url2 = try XCTUnwrap(callHatchAsset(host: host, path: "assets/model.bin"))
        XCTAssertEqual(try Data(contentsOf: url2), Data("gen2-bytes".utf8))
    }

    func testHatchesOffTableZeroesUISlotsAndKeepsAssetSlot() throws {
        XCTAssertEqual(hatchHostTableOff.load(as: UInt32.self), 216)
        for offset in stride(from: 8, to: 208, by: 8) {
            XCTAssertNil(hatchHostTableOff.load(fromByteOffset: offset, as: UnsafeRawPointer?.self), "slot \(offset) must be nil when hatches are off")
        }
        XCTAssertNotNil(hatchHostTableOff.load(fromByteOffset: 208, as: UnsafeRawPointer?.self))

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("exact-asset-off-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("assets", isDirectory: true), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("assets/tone.wav")
        try Data("wav".utf8).write(to: file)
        let resolver = AssetResolver(root: dir)
        let host = UnsafeMutableRawPointer(bitPattern: 0x1067_0003)!
        registerHatchAssetResolver(host: host) { name, _ in resolver.url(name, maximumBytes: 1024 * 1024, cacheBytes: false) }
        defer { unregisterHatchAssetResolver(host: host) }

        XCTAssertEqual(callHatchAsset(host: host, path: "tone.wav", table: hatchHostTableOff)?.resolvingSymlinksInPath(), file.resolvingSymlinksInPath())
    }

    func testAPackageFollowsAnUpdateAndKeepsWhatItWasHandedUntilTheSessionEnds() throws {
        typealias Changed = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, UInt32) -> Void
        typealias Now = @convention(c) (UnsafeMutableRawPointer?) -> Double
        typealias Create = @convention(c) (UnsafePointer<UInt8>?, UInt32, UnsafeMutableRawPointer?, Changed?, Now?, UnsafeMutablePointer<UInt8>?, UInt32) -> UnsafeMutableRawPointer?
        typealias Destroy = @convention(c) (UnsafeMutableRawPointer?) -> Void
        typealias Connect = @convention(c) (UnsafeMutableRawPointer?, UnsafeRawPointer?) -> Void
        typealias Reply = @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafePointer<UInt8>?, Int) -> Void
        typealias Later = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int, UnsafeMutableRawPointer?, Reply?) -> Void

        final class Box {
            let done = DispatchSemaphore(value: 0)
            var body: [String: Any]?
        }

        let app = ExactApp.shared
        let plan = try fixturePlan("LAYOUT_ONLY_ROW")
        let previous = app.lastPlan.map { ExactGeneration(plan: $0, assets: app.resolver, token: app.selectedToken, module: app.lastModule) }
        // From here only the app holds the first generation: after the swap, only the session can keep it.
        weak var gen1: AssetResolver?
        do {
            let installed = try AssetResolver(root: app.assetRoot, verified: [
                "assets/pin.png": Data("gen1-pin".utf8),
                "assets/removed.png": Data("only-gen1".utf8),
                "assets/Pins/a.png": Data("pin-a".utf8),
                "assets/pins/b.png": Data("pin-b".utf8),
            ])
            gen1 = installed
            app.installInitial(ExactGeneration(plan: plan, assets: installed))
        }
        let gen2 = try AssetResolver(root: app.assetRoot, verified: [
            "assets/pin.png": Data("gen2-pin".utf8),
        ])
        defer {
            if let previous { app.installInitial(previous) } else {
                app.installInitial(ExactGeneration(plan: plan, assets: gen2, token: 754))
                _ = app.fallBackFromInitial(reason: "fixture finished")
            }
        }

        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_PACKAGE_REGISTRATION_MODULE"])
        guard let library = dlopen(path, RTLD_NOW | RTLD_LOCAL) else {
            return XCTFail(String(cString: dlerror()))
        }
        let symbol = try XCTUnwrap(dlsym(library, "exact_native_abi"))
        let abi = unsafeBitCast(symbol, to: (@convention(c) () -> UnsafeRawPointer).self)()
        let create = abi.load(fromByteOffset: 72, as: Create.self)
        let destroy = abi.load(fromByteOffset: 80, as: Destroy.self)
        let later = abi.load(fromByteOffset: 88, as: Later.self)
        let connect = abi.load(fromByteOffset: 120, as: Connect.self)

        // The session's lookup, as `NativeViews` makes it for the session's handle when the module is made.
        let host = UnsafeMutableRawPointer(bitPattern: 0x1067_0004)!
        let assets = SessionAssets(app: app, host: host)
        let config = Array("{}".utf8)
        let instance = try config.withUnsafeBufferPointer { buf in
            try XCTUnwrap(create(buf.baseAddress, UInt32(buf.count), host, { _, _, _ in }, { _ in 0 }, nil, 0))
        }
        defer {
            destroy(instance)
            assets.end()
        }
        connect(instance, hatchHostTable)

        func ask(_ assetPath: String, worker: Bool = false) throws -> URL? {
            let req = try JSONSerialization.data(withJSONObject: [
                "extension": "registration-probe", "source": "asset", "args": ["path": assetPath, "worker": worker],
            ])
            let box = Box()
            let onReply: Reply = { ctx, _, bytes, count in
                guard let ctx else { return }
                let box = Unmanaged<Box>.fromOpaque(ctx).takeRetainedValue()
                if let bytes { box.body = try? JSONSerialization.jsonObject(with: Data(bytes: bytes, count: count)) as? [String: Any] }
                box.done.signal()
            }
            req.withUnsafeBytes { buf in
                later(instance, buf.bindMemory(to: UInt8.self).baseAddress, req.count, Unmanaged.passRetained(box).toOpaque(), onReply)
            }
            XCTAssertEqual(box.done.wait(timeout: .now() + 5), .success)
            return (box.body?["path"] as? String).map(URL.init(fileURLWithPath:))
        }

        let first = try XCTUnwrap(ask("pin.png", worker: true))
        XCTAssertEqual(try Data(contentsOf: first), Data("gen1-pin".utf8))
        XCTAssertEqual(try XCTUnwrap(ask("assets/pin.png")), first)
        XCTAssertEqual(try Data(contentsOf: XCTUnwrap(ask("assets/removed.png"))), Data("only-gen1".utf8))
        // An update answers by its roster's exact names, even for two whose directories differ only in
        // letter case and so are one directory on a case-insensitive volume.
        XCTAssertEqual(try Data(contentsOf: XCTUnwrap(ask("assets/Pins/a.png"))), Data("pin-a".utf8))
        XCTAssertEqual(try Data(contentsOf: XCTUnwrap(ask("assets/pins/b.png"))), Data("pin-b".utf8))
        XCTAssertNil(try ask("assets/pins/a.png"))
        XCTAssertNil(try ask("assets/Pins/b.png"))

        XCTAssertEqual(app.applyGeneration(ExactGeneration(plan: plan, assets: gen2)) { true }, .applied)
        XCTAssertNotNil(gen1, "the session keeps the generation it handed a file from")
        XCTAssertEqual(try Data(contentsOf: first), Data("gen1-pin".utf8))
        let second = try XCTUnwrap(ask("assets/pin.png"))
        XCTAssertNotEqual(second, first)
        XCTAssertEqual(try Data(contentsOf: second), Data("gen2-pin".utf8))
        XCTAssertEqual(try XCTUnwrap(ask("pin.png")), second)
        XCTAssertNil(try ask("assets/removed.png"))

        assets.end()
        XCTAssertNil(gen1, "the session's end lets the generation go")
        XCTAssertFalse(FileManager.default.fileExists(atPath: first.path))
        XCTAssertNil(try ask("assets/pin.png"), "an ended session's handle resolves nothing")
    }
}
