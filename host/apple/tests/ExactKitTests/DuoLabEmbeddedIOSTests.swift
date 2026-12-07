#if os(iOS)
@testable import ExactKit
import UIKit
import XCTest

/// Duo Lab's `embedded` fixture (LLP 1123 C6, C41): a session in a host app's controller that reserves its own chrome
/// with `additionalSafeAreaInsets` and registers itself as the target `embedder`. The route's band holds the addition
/// below its bar, Exact never takes it out, and a box reads the embedder's insets by name.
@MainActor
final class DuoLabEmbeddedIOSTests: XCTestCase {
    private var window: UIWindow?
    private var session: ExactSession?

    override func tearDown() {
        session?.destroy()
        session = nil
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    func testTheEmbeddersInsetsEnterTheBandAndReadByName() throws {
        let plan = try fixturePlan("DUO_LAB_EMBEDDED")
        let session = ExactApp.shared.makeSession(label: "embedded")
        self.session = session
        let scene = hostedWindowScene()
        let bounds = scene?.coordinateSpace.bounds ?? CGRect(x: 0, y: 0, width: 402, height: 874)
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: bounds)
        window.frame = bounds
        let host = UIViewController()
        window.rootViewController = host
        window.makeKeyAndVisible()
        self.window = window
        // The host app's controller: its own header over Exact's content, 44 points, and a footer of 20
        let embedder = UIViewController()
        host.addChild(embedder)
        embedder.view.frame = host.view.bounds
        host.view.addSubview(embedder.view)
        embedder.didMove(toParent: host)
        embedder.additionalSafeAreaInsets = UIEdgeInsets(top: 44, left: 0, bottom: 20, right: 0)
        let view = ExactView(session: session)
        view.frame = embedder.view.bounds
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        embedder.view.addSubview(view)
        let target = try ExactNativeTarget.register(name: "embedder", controller: embedder, in: session)
        XCTAssertNil(session.boot(plan: plan, size: bounds.size).error)
        let checks = ["embedded-target-top", "embedded-target-bottom", "embedded-band-top", "embedded-band-bottom",
                      "embedded-root-top", "embedded-root-left", "embedded-root-right", "embedded-root-bottom"]
        until("every check holds") { checks.allSatisfy { text(session, "\($0)-verdict") == "holds" } }
        for check in checks {
            XCTAssertEqual(text(session, "\(check)-verdict"), "holds", "\(check): \(text(session, "\(check)-read") ?? "not shown")")
        }
        // What the boxes read is UIKit's own: the embedder's insets, the addition in them
        let inset = embedder.view.safeAreaInsets
        XCTAssertEqual(try size(session, "embedded-embedder-top").height, inset.top)
        XCTAssertEqual(try size(session, "embedded-embedder-bottom").height, inset.bottom)
        XCTAssertEqual(inset.top, window.safeAreaInsets.top + 44)
        withExtendedLifetime(target) {}
    }

    private func text(_ session: ExactSession, _ id: String) -> String? {
        session.presenter.views.values.first { $0.props["testId"] == id }?.props["text"]
    }

    private func size(_ session: ExactSession, _ id: String) throws -> CGSize {
        try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == id }, id).frame.size
    }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }
}
#endif
