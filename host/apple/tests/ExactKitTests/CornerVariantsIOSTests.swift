#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1123 D8 and D10 over `host/apple/tests/fixtures/corner-variants.contract`: a box's corner variants are what
/// UIKit's `UIView.LayoutRegion` gives a plain view at the box's frame, on the display the test runs on. Each box pads
/// by a variant around a child, so the child's frame shows what the box read.
final class CornerVariantsIOSTests: XCTestCase {
    private var session: ExactSession?

    override func tearDown() {
        session?.destroy()
        session = nil
        super.tearDown()
    }

    func testABoxsCornerVariantsAreUIKitsAtItsFrame() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the regions are a view's in a scene's window") }
        try compare(in: scene)
    }

    /// The same on the open iPhone Duo, whose corners and camera housing differ from the closed one's.
    func testABoxsCornerVariantsAreUIKitsAtItsFrameOnTheOpenDuo() throws {
        guard let scene = hostedWindowScene(), scene.coordinateSpace.bounds.width > 900 else { throw missing("hinge", "the open Duo's scene") }
        try compare(in: scene)
    }

    private func compare(in scene: UIWindowScene) throws {
        guard #available(iOS 26.0, *) else { throw XCTSkip("UIView.LayoutRegion is iOS 26's") }
        let session = ExactApp.shared.makeSession(label: "corner-variants")
        self.session = session
        let view = ExactView(session: session)
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.coordinateSpace.bounds
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        XCTAssertNil(session.boot(plan: try fixturePlan("CORNER_VARIANTS"), size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        func node(_ testId: String) -> NodeView? { session.presenter.views.values.first { $0.props["testId"] == testId && $0.window != nil } }
        func onScreen(_ view: UIView) -> CGRect { view.convert(view.bounds, to: nil) }
        waitFor("the route fills the window") { node("route").map { onScreen($0).size == window.bounds.size } ?? false }
        let route = try XCTUnwrap(node("route"))
        let controller = try XCTUnwrap(session.presenter.navigationHost.controllers[route.id])
        typealias Region = (UIView.LayoutRegion.AdaptivityAxis?) -> UIView.LayoutRegion
        let margins: Region = { .margins(cornerAdaptation: $0) }
        let safe: Region = { .safeArea(cornerAdaptation: $0) }
        let cases: [(String, Region, Bool)] = [
            ("full", margins, true), ("top", margins, true), ("low", margins, true), ("side", margins, true), ("shifted", margins, true),
            ("safe", safe, true), ("readable", { .readableContent(cornerAdaptation: $0) }, true),
            ("unsafe", margins, false), ("unsafe-low", margins, false),
            ("overhang", safe, true), ("offscreen", safe, true),
        ]
        for (name, region, fromSafeArea) in cases {
            let box = try XCTUnwrap(node(name), name)
            // UIKit's view at the box's frame, in the controller's view as the box is in its owner
            let plain = UIView(frame: controller.view.convert(onScreen(box), from: nil))
            plain.insetsLayoutMarginsFromSafeArea = fromSafeArea
            controller.view.addSubview(plain)
            defer { plain.removeFromSuperview() }
            window.layoutIfNeeded()
            let across = plain.edgeInsets(for: region(.horizontal)), down = plain.edgeInsets(for: region(.vertical))
            let uikit = [down.top, across.right, down.bottom, across.left]
            func read() -> [CGFloat]? {
                guard let child = node("\(name)-inner") else { return nil }
                let (outer, inner) = (onScreen(box), onScreen(child))
                return [inner.minY - outer.minY, outer.maxX - inner.maxX, outer.maxY - inner.maxY, inner.minX - outer.minX]
            }
            // A third of a point is the display's pixel, which each inset rounds to
            waitFor("\(name) reads UIKit's \(uikit)", facts: { "read \(read() ?? []) at \(onScreen(box)), corners \(String(describing: WindowCornersIOS.corners(of: window)))" }) {
                read().map { zip($0, uikit).allSatisfy { abs($0 - $1) < 0.34 } } ?? false
            }
        }
        // The variants differ from the plain regions here, so the comparison is of the adaptation
        let full = try XCTUnwrap(node("full")), inner = try XCTUnwrap(node("full-inner"))
        let plainSides = controller.view.safeAreaInsets.left + UIView().layoutMargins.left
        XCTAssertGreaterThan(onScreen(inner).minX - onScreen(full).minX, plainSides + 1, "the full box's left reads its corner")
        // A fresh window's first `WindowCornersIOS.corners(of:)` read lays out its reader and reports non-zero radii
        let fresh = UIWindow(windowScene: scene)
        fresh.frame = scene.coordinateSpace.bounds
        fresh.rootViewController = UIViewController()
        fresh.makeKeyAndVisible()
        defer { fresh.isHidden = true }
        let first = try XCTUnwrap(WindowCornersIOS.corners(of: fresh))
        XCTAssertTrue(first.radii.contains { $0 > 0 }, "first read reports the window's radii: \(first)")
    }
}
#endif
