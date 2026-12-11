#if os(iOS)
import ImageIO
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactImages

/// LLP 1145 D6 on iOS: the pictures a batch affects take the results ready
/// for them, and a picture still decoding lands in a later frame.
final class RasterRevealIOSTests: XCTestCase {
    /// Counts the screen's frames, and keeps the first in which `shows` holds and when it was displayed.
    private final class Frames: NSObject {
        private(set) var count = 0
        private(set) var shown: (frame: Int, at: CFTimeInterval)?
        private let shows: () -> Bool
        private var link: CADisplayLink?
        init(_ screen: UIScreen, until shows: @escaping () -> Bool) {
            self.shows = shows
            super.init()
            link = screen.displayLink(withTarget: self, selector: #selector(tick))
            link?.add(to: .main, forMode: .common)
        }
        @objc private func tick(_ link: CADisplayLink) {
            count += 1
            if shown == nil, shows() { shown = (count, link.timestamp) }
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

    /// A measurement: how many of the screen's frames after its batch applied
    /// a cold picture's pixels land, with no frame waiting for its decode.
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

        // Load ImageIO first, so the measure is the picture's decode and not a fresh process's first use of the framework
        let warm = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2)).pngData { _ in }
        if let source = CGImageSourceCreateWithData(warm as CFData, nil) { _ = CGImageSourceCreateImageAtIndex(source, 0, nil) }
        let applied = (frames: frames.count, at: CACurrentMediaTime())
        session.applyNow(mountBatch(id: 40, source: appPath, size: 48))
        let view = try XCTUnwrap(presenter.views[40])
        XCTAssertNil(view.imageContentLayer?.contents, "the batch's own frame does not wait for the decode")
        waitFor("the pixels land") { frames.shown != nil }
        let shown = try XCTUnwrap(frames.shown)
        print("picture lateness: pixels in frame \(shown.frame - applied.frames), \(String(format: "%.1f", (shown.at - applied.at) * 1000)) ms after the batch applied")
    }
}
#endif
