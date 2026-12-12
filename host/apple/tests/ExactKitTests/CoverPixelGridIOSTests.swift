#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// A route's side of a fraction no binary number holds, as a sidebar 495⅔ points wide at an iPhone Duo's partial fold,
/// settles: the owner's band is UIKit's safe area, told as UIKit gives it and never measured back from the box laid
/// out in it (LLP 1123 D2, D3), so laying the route out in it tells no new side.
final class CoverPixelGridIOSTests: XCTestCase {
    func testASideOfAFractionalPointSettles() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a route's safe area is UIKit's only in a window a scene holds")
        }
        let session = try fixture("cover-pixel-grid", scene.screen.bounds.size)
        let p = session.presenter, agent = Agent(session: session)
        p.press(try node(session, "home-open-viewport").id)
        XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let route = try XCTUnwrap(nav.topViewController as? RouteController)
        let scale = route.view.traitCollection.displayScale
        // A third of a point no binary fraction holds, as a sidebar's width at a partial fold
        let side = (495.67 * scale).rounded(.down) / scale
        let insets = route.additionalSafeAreaInsets
        route.additionalSafeAreaInsets = UIEdgeInsets(top: insets.top, left: side, bottom: insets.bottom, right: insets.right)
        route.view.layoutIfNeeded()
        waitFor("the route is told its left side") {
            p.owners.toldUpdates[route.node.id]?.band.map { abs($0.left - route.view.safeAreaInsets.left) < 0.001 } == true
        }
        XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true, "the route settles in the side it was told")
        // A side told back an ulp off would lay the route out again and again
        let applied = session.appliedBatches, told = p.owners.toldUpdates[route.node.id]
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        XCTAssertEqual(session.appliedBatches, applied, "no layout follows once it settles")
        XCTAssertEqual(p.owners.toldUpdates[route.node.id], told, "nor another band")
    }

    private var window: UIWindow?
    private var host: UIViewController?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        host = nil
        super.tearDown()
    }

    /// The pushed-title fixture booted in a window of the test host's scene, `size` large.
    private func fixture(_ label: String, _ size: CGSize) throws -> ExactSession {
        let key = "EXACT_PUSHED_TITLE_PLAN"
        let plan = try Data(contentsOf: URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment[key], "build.mjs --test --ios compiles \(key)")))
        let session = ExactApp.shared.makeSession(label: label)
        sessions.append(session)
        let view = ExactView(session: session)
        let host = UIViewController()
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let frame = CGRect(origin: .zero, size: size)
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: frame)
        window.frame = frame
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        self.host = host
        XCTAssertNil(session.boot(plan: plan, size: size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        waitFor("the stack is installed") { session.presenter.navigationHost.primaryOwner != nil }
        if session.firstDrawMs == nil { session.firstDrawMs = ExactEnv.wall() }
        return session
    }

    private func node(_ session: ExactSession, _ testId: String) throws -> NodeView {
        try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == testId }, "no \(testId)")
    }
}
#endif
