#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

final class PushedBarlessRouteIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private struct Sample {
        let rootHeight: Int
        let colHeight: Int
        let hasList: Bool
        let collapseIsList: Bool
        let edgeIsList: Bool
        let inTransition: Bool
    }

    private func mount(scene: UIWindowScene, label: String) throws -> (ExactSession, UIWindow) {
        let plan = try fixturePlan("PUSHED_BARLESS_ROUTE")
        let session = ExactApp.shared.makeSession(label: label)
        sessions.append(session)
        let exactView = ExactView(session: session)
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.screen.bounds
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(exactView)
        exactView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.window = window
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        exactView.frame = host.view.bounds
        exactView.layoutIfNeeded()
        waitFor("home ready") { session.presenter.views.values.contains { $0.props["testId"] == "open" } }
        return (session, window)
    }

    private func press(_ session: ExactSession, testId: String) throws {
        let view = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == testId }, "missing \(testId)")
        session.presenter.press(view.id)
    }

    private func observePush(in session: ExactSession, whileRunning body: () throws -> Void) throws -> [Sample] {
        var samples: [Sample] = []
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_000_001) { _, _ in
            guard let route = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-route" }),
                  let root = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-root" }),
                  let col = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-col" }) else { return }
            let list = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-rows" })
            let c = session.presenter.navigationHost.controllers[route.id]
            let sample = Sample(
                rootHeight: Int(root.bounds.height.rounded()),
                colHeight: Int(col.bounds.height.rounded()),
                hasList: list != nil,
                collapseIsList: list != nil && c?.collapseScroll === list,
                edgeIsList: list != nil && c?.edgeScroll === list,
                inTransition: c?.navigationController?.transitionCoordinator != nil
            )
            samples.append(sample)
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        defer { CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, .commonModes) }
        try body()
        waitFor("push settles") {
            guard let route = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-route" }),
                  let c = session.presenter.navigationHost.controllers[route.id] else { return false }
            return c.navigationController?.transitionCoordinator == nil && !samples.isEmpty
        }
        return samples
    }

    /// The height of the pushed route's content root, its window's less what it clears (LLP 1123 D3), which its flex-1
    /// column fills.
    private func contentRootHeight(_ session: ExactSession, _ window: UIWindow) throws -> Int {
        let route = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "detail-route" })
        let cleared = try XCTUnwrap(session.presenter.owners.ownerCleared[route.id], "the route's content root clears its band")
        return Int((window.bounds.height - cleared.top - cleared.bottom).rounded())
    }

    private func assertListAtEnd(_ session: ExactSession, file: StaticString = #filePath, line: UInt = #line) throws {
        waitFor("list at end") {
            guard let list = session.presenter.views.values.first(where: { $0.props["testId"] == "detail-rows" }),
                  let sv = list.scrollView else { return false }
            let inset = sv.adjustedContentInset
            let end = max(-inset.top, sv.contentSize.height + inset.bottom - sv.bounds.height)
            return abs(sv.contentOffset.y - end) <= 1.0
        }
        let list = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "detail-rows" }, file: file, line: line)
        let sv = try XCTUnwrap(list.scrollView, file: file, line: line)
        let inset = sv.adjustedContentInset
        let end = max(-inset.top, sv.contentSize.height + inset.bottom - sv.bounds.height)
        XCTAssertLessThanOrEqual(abs(sv.contentOffset.y - end), 1.0,
                                 "expected list at end (\(end)), got \(sv.contentOffset.y)", file: file, line: line)
    }

    func testPushedBarlessRouteKeepsColumnHeightAndListEndThroughPush() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit containment requires a window scene") }
        let (session, window) = try mount(scene: scene, label: "pushed-barless-immediate")
        let samples = try observePush(in: session) {
            try press(session, testId: "open")
        }
        let fullHeight = try contentRootHeight(session, window)
        let first = try XCTUnwrap(samples.first)
        let last = try XCTUnwrap(samples.last)
        XCTAssertTrue(samples.allSatisfy { $0.colHeight == fullHeight }, "flex-1 column should never shrink on push: \(samples.map(\.colHeight))")
        XCTAssertTrue(samples.allSatisfy { $0.collapseIsList && $0.edgeIsList }, "list should own both scroll edges on every frame")
        XCTAssertEqual(first.rootHeight, last.rootHeight, "route absolute area should not step when the push ends")
        try assertListAtEnd(session)

        // An explicit scrollIntoView to the end marker keeps the list at 0 pt from the end.
        try press(session, testId: "scroll-end")
        var idle = false
        session.whenIdle { idle = true }
        waitFor("scroll end settles") { idle && session.presenter.elementScrolls.names.isEmpty }
        try assertListAtEnd(session)
    }

    func testPushedBarlessEmptyListFilledMidPushStaysFullHeightAndAtEnd() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit containment requires a window scene") }
        let (session, window) = try mount(scene: scene, label: "pushed-barless-empty")
        try press(session, testId: "empty-list")
        let samples = try observePush(in: session) {
            try press(session, testId: "open")
            waitFor("detail mounted mid-push") { session.presenter.views.values.contains { $0.props["testId"] == "fill-rows" } }
            try press(session, testId: "fill-rows")
        }
        let fullHeight = try contentRootHeight(session, window)
        XCTAssertTrue(samples.allSatisfy { $0.colHeight == fullHeight }, "empty-then-filled list column should never shrink")
        XCTAssertTrue(samples.allSatisfy { $0.collapseIsList && $0.edgeIsList }, "empty-then-filled list should keep both scroll edges")
        try assertListAtEnd(session)
    }

    func testPushedBarlessDelayedListSettlesMidPush() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit containment requires a window scene") }
        let (session, window) = try mount(scene: scene, label: "pushed-barless-delayed")
        try press(session, testId: "delay-list")
        let samples = try observePush(in: session) {
            try press(session, testId: "open")
            waitFor("detail mounted mid-push") { session.presenter.views.values.contains { $0.props["testId"] == "mount-list" } }
            try press(session, testId: "mount-list")
        }
        let fullHeight = try contentRootHeight(session, window)
        let settledMidPush = samples.contains { $0.inTransition && $0.hasList && $0.collapseIsList && $0.edgeIsList && $0.colHeight == fullHeight }
        XCTAssertTrue(settledMidPush, "a list mounted mid-push should adopt scroll edges before the push finishes")
        let last = try XCTUnwrap(samples.last)
        XCTAssertEqual(last.colHeight, fullHeight)
        XCTAssertTrue(last.collapseIsList && last.edgeIsList)
        try assertListAtEnd(session)
    }
}
#endif
