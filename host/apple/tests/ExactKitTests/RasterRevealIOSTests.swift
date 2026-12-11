#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactImages

/// LLP 1145 D6 on iOS: the pictures a batch affects take the results ready
/// for them, and a picture still decoding lands in a later frame.
final class RasterRevealIOSTests: XCTestCase {
    /// Counts the screen's frames and records the first in which the picture shows.
    private final class Frames: NSObject {
        private(set) var count = 0
        private(set) var shown: Int?
        private let shows: () -> Bool
        private var link: CADisplayLink?
        init(_ screen: UIScreen, until shows: @escaping () -> Bool) {
            self.shows = shows
            super.init()
            link = screen.displayLink(withTarget: self, selector: #selector(tick))
            link?.add(to: .main, forMode: .common)
        }
        @objc private func tick(_: CADisplayLink) {
            count += 1
            if shown == nil, shows() { shown = count }
        }
        func stop() { link?.invalidate() }
    }

    private func makeAppPNG(in dir: URL, name: String, width: Int, height: Int) throws -> String {
        let url = dir.appendingPathComponent(name)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let data = UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format).pngData { ctx in
            UIColor.systemTeal.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        }
        try data.write(to: url)
        AppFiles.learn(["roots": ["tmp": dir.path]])
        return "app:/tmp/\(name)"
    }

    private func show(_ presenter: Presenter, in scene: UIWindowScene) -> UIWindow {
        let window = UIWindow(windowScene: scene)
        let controller = UIViewController()
        window.rootViewController = controller
        window.makeKeyAndVisible()
        presenter.viewport.frame = window.bounds
        controller.view.addSubview(presenter.viewport)
        return window
    }

    private func mountBatch(id: UInt32, source: String, size: Int) -> Batch {
        wireBatch([
            ["op": "create", "id": id, "kind": "image", "props": ["imageSource": source], "style": ["width": "\(size)px", "height": "\(size)px"]],
            ["op": "roots", "ids": [id]],
            ["op": "frame", "id": id, "x": 8.0, "y": 8.0, "w": Double(size), "h": Double(size)],
        ])
    }

    func testTakeReadyPixelsReturnsImmediatelyWhenNoDeliveryWaits() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "hosted test app required") }
        ExactImages.install()
        let session = ExactApp.shared.makeSession(label: "d6-ready-pixels-noop")
        let presenter = session.presenter
        let window = show(presenter, in: scene)
        defer { session.destroy(); window.isHidden = true }
        let loader = try XCTUnwrap(session.rasters as? RasterLoader)

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("d6-noop-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let appPath = try makeAppPNG(in: dir, name: "settled-\(UUID().uuidString).png", width: 32, height: 32)

        session.applyNow(mountBatch(id: 30, source: appPath, size: 32))
        waitFor("settled image delivered") { presenter.views[30]?.raster != nil }
        let root = try XCTUnwrap(presenter.views[30])

        let before = loader.reveal.testReadyPixelScans
        for _ in 0..<10 {
            loader.takeReadyPixels(under: root)
        }
        XCTAssertEqual(loader.reveal.testReadyPixelScans, before,
                       "takeReadyPixels(under:) must return immediately without scanning interests when no delivery waits")
    }

    /// The batch shows while the picture is still decoding. A later frame shows its pixels.
    func testAColdPictureABatchShowsLandsInALaterFrame() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "hosted test app required") }
        ExactImages.install()
        let session = ExactApp.shared.makeSession(label: "picture-lateness")
        let presenter = session.presenter
        let window = show(presenter, in: scene)
        let frames = Frames(window.screen) { presenter.views[40]?.imageContentLayer?.contents != nil }
        defer { frames.stop(); session.destroy(); window.isHidden = true }

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("lateness-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let appPath = try makeAppPNG(in: dir, name: "cold-\(UUID().uuidString).png", width: 64, height: 64)

        let loader = try XCTUnwrap(session.rasters as? RasterLoader)
        let lastFrameWhilePending: Int
        do {
            let decodeStarted = XCTestExpectation(description: "the worker reaches ImageIO")
            let releaseDecode = DispatchGroup()
            releaseDecode.enter()
            defer { releaseDecode.leave() }
            loader.testBackend.testBeforeDecode = {
                decodeStarted.fulfill()
                if releaseDecode.wait(timeout: .now() + 30) == .timedOut {
                    XCTFail("The cold picture's decode was still held after 30 seconds")
                }
            }

            let frameBeforeApply = frames.count
            session.applyNow(mountBatch(id: 40, source: appPath, size: 48))
            let view = try XCTUnwrap(presenter.views[40])
            XCTAssertNil(view.imageContentLayer?.contents, "the batch applies while the worker is held")
            wait(for: [decodeStarted], timeout: 30)
            waitFor("a frame while the decode is held") { frames.count > frameBeforeApply }
            XCTAssertNil(frames.shown, "the first frame advances without the picture")
            lastFrameWhilePending = frames.count
        }

        waitFor("the pixels land") { frames.shown != nil }
        let shown = try XCTUnwrap(frames.shown)
        XCTAssertGreaterThan(shown, lastFrameWhilePending)
    }
}
#endif
