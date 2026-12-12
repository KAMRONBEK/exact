#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1123 D2, D3, D9 and D13 over `scripts/fixtures/bar-insets.contract`: a
/// route lays out in its content root, clear of its controller's safe area,
/// the navigation bar's height in it, and its owner is told that band; its
/// content reads 0 there, and a background reaches up under the bar without a
/// hard-coded height, on an iPhone and an iPad alike; a box outside every
/// route reads the screen's insets. And over
/// `scripts/fixtures/bar-hero.contract`, a scroller at a route's top that
/// ignores its top edge (D4) brings its first box under the bar. And
/// over `scripts/fixtures/bar-control.contract`, a box between the bar and
/// the scroller is content: the scroller gets no inset for it.
/// And over `scripts/fixtures/root-overlay.contract`, a box over the routes
/// covers the screen and pads its rows by the insets it reads.
/// And over `host/apple/tests/fixtures/route-own-inset.contract`, a route its
/// own side inset places.
final class LocalInsetsIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }

    /// The fixture in a window of the test host's scene, the screen's size.
    private func fixture(_ scene: UIWindowScene, _ key: String = "BAR_INSETS") throws -> (ExactSession, ExactView) {
        let session = ExactApp.shared.makeSession(label: "bar-insets")
        sessions.append(session)
        let view = ExactView(session: session)
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.screen.bounds
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.window = window
        XCTAssertNil(session.boot(plan: try fixturePlan(key), size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        return (session, view)
    }

    private func node(_ session: ExactSession, _ testId: String) -> NodeView? {
        session.presenter.views.values.first { $0.props["testId"] == testId && $0.window != nil }
    }

    private func onScreen(_ view: UIView) -> CGRect { view.convert(view.bounds, to: nil) }

    /// The band `id`'s owner update last told, top, right, bottom, left: the safe area its content reads as
    /// `var(--exact-safe-area-inset-*)` (LLP 1123 D2, D9).
    private func told(_ session: ExactSession, _ id: UInt32) -> [CGFloat]? {
        session.presenter.owners.toldUpdates[id]?.band.map { [$0.top, $0.right, $0.bottom, $0.left] }
    }

    /// Under a transparent bar a scroller's hero starts under the bar, which insets none of it, and captures the band it
    /// lies under, the bar's included, to stand its control below the bar, while `env()` stays the document's 0 (LLP
    /// 1123 D5, D9, D14).
    func testATransparentBarsContentReadsTheBandItLiesUnderWhileTheDocumentInsetIsZero() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "a transparent bar requires UIKit containment") }
        let (session, _) = try fixture(scene, "TRANSPARENT_BAR")
        let p = session.presenter
        waitFor("the transparent route appears") {
            guard let route = self.node(session, "route-home"), let c = p.navigationHost.controllers[route.id] else { return false }
            return c.viewIfLoaded?.window != nil && c.view.safeAreaInsets.top > 0 && !p.navigationHost.inTransition
        }
        let route = try XCTUnwrap(node(session, "route-home"))
        let controller = try XCTUnwrap(p.navigationHost.controllers[route.id])
        let scroll = try XCTUnwrap(node(session, "home-scroll")?.scrollView)
        waitFor("the hero's control clears the bar by the band the hero captures", facts: {
            "control=\(self.node(session, "hero-control").map(self.onScreen) ?? .zero), hero=\(self.node(session, "hero").map(self.onScreen) ?? .zero), safe=\(controller.view.safeAreaInsets), told=\(self.told(session, route.id) ?? []), offset=\(scroll.contentOffset)"
        }) {
            guard let control = self.node(session, "hero-control") else { return false }
            return abs(self.onScreen(control).minY - controller.view.safeAreaInsets.top) < 0.5
        }
        XCTAssertGreaterThan(controller.view.safeAreaInsets.top, try XCTUnwrap(window).safeAreaInsets.top)
        XCTAssertEqual(onScreen(try XCTUnwrap(node(session, "hero"))).minY, 0, accuracy: 0.5)
        XCTAssertEqual(scroll.adjustedContentInset.top, 0, accuracy: 0.5, "the bar insets none of the scroller")
        XCTAssertEqual(try XCTUnwrap(node(session, "document-inset")).bounds.height, 0)
        XCTAssertEqual(p.insets.top, 0, "env() remains the document's inset under auto")
    }

    func testARoutesContentClearsItsBarsAndABackgroundReachesUnderThem() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        let (session, view) = try fixture(scene)
        until("the route shows under its bar") {
            guard let route = node(session, "route"), let c = session.presenter.navigationHost.controllers[route.id] else { return false }
            return c.viewIfLoaded?.window != nil && c.view.safeAreaInsets.top > view.safeAreaInsets.top
        }
        let route = try XCTUnwrap(node(session, "route"))
        let c = try XCTUnwrap(session.presenter.navigationHost.controllers[route.id])
        let bars = c.view.safeAreaInsets
        until("the content reads the route's safe area") {
            guard let first = self.node(session, "sidebar-first") else { return false }
            return abs(self.onScreen(first).minY - bars.top) < 0.5
        }
        let sidebar = try XCTUnwrap(node(session, "sidebar")), list = try XCTUnwrap(node(session, "list"))
        XCTAssertEqual(route.convert(route.laidOutBox, to: nil).minY, bars.top, accuracy: 0.5, "the route lays out in its content root, below the bar")
        XCTAssertEqual(sidebar.convert(sidebar.laidOutBox, to: nil).minY, bars.top, accuracy: 0.5, "the sidebar's margin reads 0 there")
        XCTAssertEqual(onScreen(sidebar).minY, 0, accuracy: 0.5, "its background reaches the screen's top, under the bar (LLP 1123 D13)")
        let first = try XCTUnwrap(node(session, "sidebar-first"))
        XCTAssertEqual(onScreen(first).minY, bars.top, accuracy: 0.5, "its content starts below the bar: \(bars.top) points, read, not written")
        XCTAssertEqual(list.convert(list.laidOutBox, to: nil).minY, bars.top, accuracy: 0.5, "the list beside it already cleared the bar and stays")
        let absolute = try XCTUnwrap(node(session, "absolute-probe"))
        XCTAssertEqual(onScreen(absolute).minY, bars.top, accuracy: 0.5, "the absolute child, which reads 0, clears the bar once")
        let probe = try XCTUnwrap(node(session, "root-probe"))
        XCTAssertEqual(probe.bounds.height, view.safeAreaInsets.top, accuracy: 0.5, "outside every route, the screen's top inset, though env() is 0")
        XCTAssertEqual(session.presenter.insets.top, 0, "env() stays the document's")
    }

    /// A route placed by its own left inset (`left="var(--exact-safe-area-inset-left)"`,
    /// `host/apple/tests/fixtures/route-own-inset.contract`) is set in by a side band once: its content root starts
    /// past the band (LLP 1123 D3), where the route's inset reads 0, so the card in its padded column starts at the
    /// band's width plus the padding, and it settles there: were it to read the band it moved past, it would move again.
    /// The owner's band stays the controller's, 62 points on the left (D2).
    func testARoutePlacedByItsOwnSideInsetIsSetInByTheBandOnce() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the bars and the safe area are a scene window's") }
        let (session, view) = try fixture(scene, "ROUTE_OWN_INSET")
        let navigation = session.presenter.navigationHost, agent = Agent(session: session)
        waitFor("the route shows") { self.node(session, "card") != nil }
        let route = try XCTUnwrap(node(session, "route")), card = try XCTUnwrap(node(session, "card"))
        // A side band, as a landscape iPhone's, past any the device has
        let band = view.safeAreaInsets.left + 62
        try XCTUnwrap(window?.rootViewController).additionalSafeAreaInsets.left = 62
        func facts() -> String {
            "route=\(onScreen(route)), card=\(onScreen(card)), safe=\(view.safeAreaInsets), local=\(String(describing: self.told(session, route.id)))"
        }
        func rests() -> Bool {
            abs(view.safeAreaInsets.left - band) < 0.5 && abs(onScreen(route).minX - band) < 0.5 && abs(onScreen(card).minX - band - 16) < 0.5
                && abs((self.told(session, route.id)?[3] ?? 0) - band) < 0.5 && !navigation.coversAnswerOwed && session.isIdle && !agent.nativeInFlight()
        }
        waitFor("the route rests past the band, where it reads no left inset, its card 16 points in", facts: facts) { rests() }
        // A measure taken at rest moves nothing
        navigation.reportCovers()
        waitFor("the measure is answered", facts: facts) { session.isIdle && !navigation.coversAnswerOwed }
        XCTAssertTrue(rests(), "the route stays where it rested. \(facts())")
    }

    func testABoxOverTheRoutesCoversTheScreenAndPadsItsRows() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the overlay needs a screen-sized window") }
        _ = try rootOverlay(in: scene)
    }

    func testATouchPressesTheFirstRowOfABoxOverTheRoutes() throws {
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "iOS keeps a touch on the status bar from the app, which the window's hit test does not show")
        }
        try touchFirstRow()
    }

    private func touchFirstRow() throws {
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        let (session, first) = try rootOverlay(in: try XCTUnwrap(hostedWindowScene()))
        let window = try XCTUnwrap(window), taps = try XCTUnwrap(node(session, "taps"))
        waitFor("the window is in front") { Agent.frontRefusal(window) == nil }
        CATransaction.flush()
        waitForMainQueue()
        XCTAssertEqual(taps.drawnContent, "0")
        var request = try TouchRunner.aim(first.convert(CGPoint(x: first.bounds.midX, y: first.bounds.midY), to: window), in: window)
        request["op"] = "tap"
        XCTAssertEqual(try touch.ask(request)["done"] as? Bool, true)
        waitFor("the touch pressed the first row") { taps.drawnContent == "1" }
    }

    /// The fixture at rest, its boxes over the routes checked; the padded box's first row.
    private func rootOverlay(in scene: UIWindowScene) throws -> (ExactSession, NodeView) {
        let (session, view) = try fixture(scene, "ROOT_OVERLAY")
        let window = try XCTUnwrap(window)
        guard window.safeAreaInsets.top > 0 else {
            throw XCTSkip("no status bar above the box to clear: the iPhone Duo's is in a side column")
        }
        let navigation = session.presenter.navigationHost
        func facts() -> String {
            let overlay = node(session, "overlay").map(onScreen)
            let first = node(session, "first").map(onScreen)
            let last = node(session, "last").map(onScreen)
            let bare = node(session, "bare-row").map(onScreen)
            return "overlay=\(String(describing: overlay)), first=\(String(describing: first)), last=\(String(describing: last)), "
                + "bare=\(String(describing: bare)), safe=\(view.safeAreaInsets)"
        }
        waitFor("the route shows under its bar, the covers are answered and the box's first row starts below the status bar", facts: facts) {
            guard let route = node(session, "route"), let controller = navigation.controllers[route.id],
                  controller.viewIfLoaded?.window === window, let first = node(session, "first"),
                  first.window === window else { return false }
            return !navigation.inTransition && !navigation.coversAnswerOwed && view.safeAreaInsets.top > 0
                && controller.view.safeAreaInsets.top > view.safeAreaInsets.top && abs(onScreen(first).minY - view.safeAreaInsets.top) <= 0.5
        }

        let safeArea = view.safeAreaInsets
        let measured = facts()
        XCTAssertEqual(session.presenter.insets.top, 0, accuracy: 0.5, "env() stays the document's. \(measured)")
        for box in ["overlay", "bare"] {
            let frame = onScreen(try XCTUnwrap(node(session, box), measured))
            XCTAssertEqual(frame.minX, window.bounds.minX, accuracy: 0.5, "\(box). \(measured)")
            XCTAssertEqual(frame.minY, window.bounds.minY, accuracy: 0.5, "\(box). \(measured)")
            XCTAssertEqual(frame.width, window.bounds.width, accuracy: 0.5, "\(box). \(measured)")
            XCTAssertEqual(frame.height, window.bounds.height, accuracy: 0.5, "\(box). \(measured)")
        }
        let first = try XCTUnwrap(node(session, "first"), measured)
        let last = try XCTUnwrap(node(session, "last"), measured)
        XCTAssertEqual(onScreen(first).minY, safeArea.top, accuracy: 0.5, measured)
        XCTAssertEqual(onScreen(last).maxY, window.bounds.height - safeArea.bottom, accuracy: 0.5, measured)
        XCTAssertEqual(onScreen(try XCTUnwrap(node(session, "bare-row"), measured)).minY, 0, accuracy: 0.5, "a box that pads nothing is cleared of nothing. \(measured)")
        let centre = first.convert(CGPoint(x: first.bounds.midX, y: first.bounds.midY), to: window)
        let hit = try XCTUnwrap(window.hitTest(centre, with: nil), measured)
        XCTAssertTrue(hit === first || hit.isDescendant(of: first), "the first row is over the navigation container. \(measured)")
        return (session, first)
    }

    /// A sheet's route lays out in its content root, clear of the sheet's own bottom band, which its owner is told: its
    /// content reads 0 there (LLP 1123 D2, D3, D9).
    func testASheetsContentLiesClearOfTheSheetsBand() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        let (session, _) = try fixture(scene)
        until("the route shows") { self.node(session, "open") != nil }
        _ = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "open")).id)])
        until("the sheet is presented") {
            guard let sheet = self.node(session, "sheet"), let c = session.presenter.navigationHost.controllers[sheet.id] else { return false }
            return c.presentingViewController != nil && c.viewIfLoaded?.window != nil
        }
        let sheet = try XCTUnwrap(node(session, "sheet"))
        let c = try XCTUnwrap(session.presenter.navigationHost.controllers[sheet.id])
        until("the sheet's owner is told its own bottom band") {
            c.view.safeAreaInsets.bottom > 0 && abs((self.told(session, sheet.id)?[2] ?? 0) - c.view.safeAreaInsets.bottom) < 0.5
        }
        let probe = try XCTUnwrap(node(session, "sheet-probe"))
        XCTAssertEqual(probe.bounds.height, 0, accuracy: 0.5, "its content, clear of the band, reads none of it")
    }

    /// The sides a sheet's content reads while the sheet moves in are the ones it lands with, so nothing in it moves
    /// as it lands. Only a screen with a side inset (the iPhone Duo's button strip) can fail it: elsewhere both are 0.
    func testASheetsContentReadsTheSidesItLandsWithFromItsFirstFrame() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost
        until("the route shows") { self.node(session, "open") != nil }
        _ = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "open")).id)])
        var first: [CGFloat]?
        until("the sheet's first insets are reported") {
            first = self.node(session, "sheet").flatMap { self.told(session, $0.id) }
            return first != nil
        }
        let sheet = try XCTUnwrap(node(session, "sheet"))
        let c = try XCTUnwrap(navigation.controllers[sheet.id])
        until("the sheet lands") { c.presentingViewController != nil && c.transitionCoordinator == nil }
        let box = sheet.convert(sheet.bounds, to: c.surface), safe = c.surface.safeAreaInsets
        let reported = try XCTUnwrap(first)
        XCTAssertEqual(reported[1], max(0, safe.right - max(0, c.surface.bounds.maxX - box.maxX)), accuracy: 0.5, "right")
        XCTAssertEqual(reported[3], max(0, safe.left - max(0, box.minX)), accuracy: 0.5, "left")
    }

    /// A full-screen route reads its landed top and bottom insets from its first frame and keeps them steady
    /// across its animated presentation and dismissal, both barless (expo/exact#2126) and with a native
    /// navigation bar, and takes route-owned `additionalSafeAreaInsets`.
    func testAFullScreenRouteReadsItsTopInsetFromItsFirstFrameThroughPresentationAndDismissal() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "a full-screen presentation requires a window scene")
        }
        let (session, view) = try fixture(scene)
        let navigation = session.presenter.navigationHost
        until("the home route shows") { self.node(session, "open-cover") != nil }
        try XCTSkipUnless(view.safeAreaInsets.top > 1, "simulator reports no nonzero status-bar top inset")
        let openTap = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "open-cover")).id)])
        XCTAssertNil(openTap["error"], "open-cover tap succeeded: \(openTap)")

        var first: [CGFloat]?
        var sawInFlight = false
        var observedTops: [CGFloat] = []
        var observedBarHeights: [CGFloat] = []
        let deadline = Date().addingTimeInterval(5)
        var coverNode: NodeView?
        var coverController: RouteController?
        while Date() < deadline {
            if let cover = node(session, "cover"), let c = navigation.controllers[cover.id] {
                coverNode = cover
                coverController = c
                let inFlight = c.inPresentation || c.transitionCoordinator != nil
                if let insets = self.told(session, cover.id) {
                    if first == nil { first = insets }
                    observedTops.append(insets[0])
                    if inFlight { sawInFlight = true }
                }
                if let bar = node(session, "cover-bar"), bar.bounds.height > 0 {
                    observedBarHeights.append(bar.bounds.height)
                }
                if c.presentingViewController != nil && !inFlight { break }
            }
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.005))
        }
        let cover = try XCTUnwrap(coverNode, "the full-screen cover appeared")
        let c = try XCTUnwrap(coverController, "the full-screen cover has a controller")
        XCTAssertTrue(c.presentingViewController != nil && c.transitionCoordinator == nil && !c.inPresentation, "the full-screen cover landed")
        let landedTop = c.surface.safeAreaInsets.top
        let landedBottom = c.surface.safeAreaInsets.bottom
        XCTAssertGreaterThan(landedTop, 1, "the full-screen cover sits under the status bar")
        XCTAssertTrue(sawInFlight, "the test must observe the cover while its animated presentation is in flight")
        let reported = try XCTUnwrap(first, "the cover told its band during presentation")
        XCTAssertEqual(reported[0], landedTop, accuracy: 0.5, "top inset matches from the very first frame")
        XCTAssertEqual(reported[2], landedBottom, accuracy: 0.5, "bottom inset matches from the very first frame")
        for top in observedTops {
            XCTAssertEqual(top, landedTop, accuracy: 0.5, "top inset never dipped during presentation: \(observedTops)")
        }
        until("the cover bar settled at 44 + top inset") {
            guard let bar = self.node(session, "cover-bar") else { return false }
            return abs(bar.bounds.height - (44 + landedTop)) < 0.5
        }
        XCTAssertFalse(observedBarHeights.isEmpty, "the cover bar rendered during presentation")
        for h in observedBarHeights {
            XCTAssertEqual(h, 44 + landedTop, accuracy: 0.5, "bar height never slid in under the status bar: \(observedBarHeights)")
        }

        // The route's own additionalSafeAreaInsets reach its band
        c.additionalSafeAreaInsets.left = 20
        defer { c.additionalSafeAreaInsets.left = 0 }
        until("route-owned additionalSafeAreaInsets reaches the band") {
            abs((self.told(session, cover.id)?[3] ?? 0) - 20) < 0.5
        }
        c.additionalSafeAreaInsets.left = 0

        // Retain the enclosing presented controller so we verify UIKit actually completes dismissal.
        var presentedModal: UIViewController = c
        while let parent = presentedModal.parent { presentedModal = parent }
        let closeTap = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "close-cover")).id)])
        XCTAssertNil(closeTap["error"], "close-cover tap succeeded: \(closeTap)")
        var dismissTops: [CGFloat] = []
        let dismissDeadline = Date().addingTimeInterval(5)
        var dismissed = false
        while Date() < dismissDeadline {
            if let insets = self.told(session, cover.id) {
                dismissTops.append(insets[0])
            }
            if presentedModal.presentingViewController == nil && presentedModal.viewIfLoaded?.window == nil {
                dismissed = true
                break
            }
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.005))
        }
        XCTAssertTrue(dismissed, "the full-screen cover's presented modal completed dismissal")
        for top in dismissTops {
            XCTAssertEqual(top, landedTop, accuracy: 0.5, "top inset stays steady during dismissal: \(dismissTops)")
        }

        // A full-screen route with a native navigation bar includes both the status bar and the bar's height from frame 0
        until("home is back on screen") { self.node(session, "open-cover-nav") != nil }
        let navTap = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "open-cover-nav")).id)])
        XCTAssertNil(navTap["error"], "open-cover-nav tap succeeded: \(navTap)")
        var navFirst: [CGFloat]?
        var navObservedTops: [CGFloat] = []
        var navSawInFlight = false
        var navController: RouteController?
        let navDeadline = Date().addingTimeInterval(5)
        while Date() < navDeadline {
            if let navCover = node(session, "cover-nav"), let nc = navigation.controllers[navCover.id] {
                navController = nc
                let inFlight = nc.inPresentation || nc.transitionCoordinator != nil
                if let insets = self.told(session, navCover.id) {
                    if navFirst == nil { navFirst = insets }
                    navObservedTops.append(insets[0])
                    if inFlight { navSawInFlight = true }
                }
                if nc.presentingViewController != nil && !inFlight { break }
            }
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.005))
        }
        let nc = try XCTUnwrap(navController, "the bar-bearing full-screen cover appeared")
        XCTAssertTrue(nc.presentingViewController != nil && nc.transitionCoordinator == nil && !nc.inPresentation, "cover-nav landed")
        let navLandedTop = nc.surface.safeAreaInsets.top
        XCTAssertGreaterThan(navLandedTop, view.safeAreaInsets.top + 20, "bar-bearing cover includes status bar + nav bar")
        XCTAssertTrue(navSawInFlight, "observed cover-nav in flight")
        let navReported = try XCTUnwrap(navFirst)
        XCTAssertEqual(navReported[0], navLandedTop, accuracy: 0.5, "bar-bearing cover top inset matches from frame 0")
        for top in navObservedTops {
            XCTAssertEqual(top, navLandedTop, accuracy: 0.5, "bar-bearing cover top inset never jumped: \(navObservedTops)")
        }

        // Dismiss cover-nav via its bar button and verify its presented modal leaves the window.
        var navModal: UIViewController = nc
        while let parent = navModal.parent { navModal = parent }
        let doneTap = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "close-cover-nav")).id)])
        XCTAssertNil(doneTap["error"], "close-cover-nav tap succeeded: \(doneTap)")
        until("the bar-bearing full-screen cover's presented modal completed dismissal") {
            navModal.presentingViewController == nil && navModal.viewIfLoaded?.window == nil
        }
    }

    /// A route coming back in a pop is told the sides it returns to while the pop runs, as UIKit gives them to it, not the
    /// ones it left with, and keeps its top and bottom, which the bars' transition moves, until the pop ends (LLP 1123 D2).
    func testARouteComingBackInAPopIsToldItsNewSidesDuringThePop() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost
        until("the route shows") { self.node(session, "more") != nil }
        let route = try XCTUnwrap(node(session, "route"))
        let c = try XCTUnwrap(navigation.controllers[route.id]), nav = try XCTUnwrap(c.navigationController)
        until("the first route's band is told") { self.told(session, route.id) != nil }
        let before = try XCTUnwrap(self.told(session, route.id))
        _ = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "more")).id)])
        until("the pushed route lands, the first out of the window") {
            nav.viewControllers.count == 2 && nav.transitionCoordinator == nil && c.viewIfLoaded?.window == nil
        }
        // The pose changes while the first route is away: a side inset it has not seen
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets.left += 20
        window?.layoutIfNeeded()
        XCTAssertEqual(self.told(session, route.id), before, "away, it keeps what it had")
        nav.popViewController(animated: true)
        var during: (left: CGFloat, top: CGFloat)?, timeline: [String] = []
        until("the pop lands") {
            let moving = nav.transitionCoordinator != nil, shown = c.viewIfLoaded?.window != nil
            let told = self.told(session, route.id) ?? before
            timeline.append("moving \(moving) shown \(shown) left \(c.surface.safeAreaInsets.left) told \(told)")
            if moving, shown, during == nil, abs(told[3] - before[3]) > 0.5 { during = (told[3], told[0]) }
            return !moving && nav.viewControllers.count == 1 && timeline.count > 2
        }
        let read = try XCTUnwrap(during, "the route was told no new side before the pop landed: \(timeline.suffix(8).joined(separator: " | "))")
        XCTAssertEqual(read.left, before[3] + 20, accuracy: 0.5, "the route is told the left side it returns to while the pop runs")
        XCTAssertEqual(read.top, before[0], accuracy: 0.5, "its top holds until the pop ends")
    }

    /// A scroller at a route's top that ignores its top edge brings its first box under the bar, padding its text by the
    /// band it observes there, with no inset for it (`bar-hero.contract`, LLP 1123 D4, D14). A route that ignores its
    /// own top while its scroller does not extends under the bar, and the scroller's inset still takes the band, as a
    /// `UITableView` pinned to its controller view's top does (`route-scroll-edges.contract`).
    func testAScrollerAtTheTopOptsOutAndItsFirstBoxReachesUnderTheBar() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        try checkTopClearance(in: scene, plan: "BAR_HERO", scrollerIgnores: true)
        try checkTopClearance(in: scene, plan: "ROUTE_SCROLL_EDGES", scrollerIgnores: false)
    }

    private func checkTopClearance(in scene: UIWindowScene, plan: String, scrollerIgnores: Bool) throws {
        let (session, _) = try fixture(scene, plan)
        until("the route shows under its bar") {
            guard let route = self.node(session, "route"), let c = session.presenter.navigationHost.controllers[route.id] else { return false }
            return c.viewIfLoaded?.window != nil && c.view.safeAreaInsets.top > 0 && c.collapseScroll != nil
        }
        let route = try XCTUnwrap(node(session, "route"))
        let c = try XCTUnwrap(session.presenter.navigationHost.controllers[route.id])
        let list = try XCTUnwrap(node(session, "list")), sv = try XCTUnwrap(list.scrollView)
        let top = c.view.safeAreaInsets.top
        until("the hero's text clears the bar") {
            guard let text = self.node(session, "hero-text") else { return false }
            return abs(self.onScreen(text).minY - top) < 0.5
        }
        let hero = try XCTUnwrap(node(session, "hero"))
        XCTAssertEqual(onScreen(sv).minY, 0, accuracy: 0.5, "the scroll view starts at the screen's top, under the bar")
        XCTAssertEqual(onScreen(hero).minY, scrollerIgnores ? 0 : top, accuracy: 0.5,
                       scrollerIgnores ? "the hero's background starts under the bar" : "the hero starts below the bar, the inset taking it")
        XCTAssertEqual(sv.adjustedContentInset.top, scrollerIgnores ? 0 : top, accuracy: 0.5)
        XCTAssertEqual(sv.contentOffset.y + sv.adjustedContentInset.top, 0, accuracy: 0.5, "at its start")
        guard plan == "ROUTE_SCROLL_EDGES" else { return }
        let tabs = try XCTUnwrap(session.presenter.navigationHost.tabController)
        XCTAssertEqual(onScreen(sv).maxY, onScreen(tabs.view).maxY, accuracy: 0.5)
        XCTAssertEqual(sv.adjustedContentInset.bottom, c.view.safeAreaInsets.bottom, accuracy: 0.5)
        // The tab bar adds its height where UIKit sets it along the bottom; an iPhone Duo sets it in its vertical bar,
        // which adds to the side instead
        if c.traitCollection.placesVerticalBar {
            XCTAssertEqual(sv.adjustedContentInset.bottom, try XCTUnwrap(window).safeAreaInsets.bottom, accuracy: 0.5)
        } else {
            XCTAssertGreaterThan(sv.adjustedContentInset.bottom, try XCTUnwrap(window).safeAreaInsets.bottom)
        }
        let bar = try XCTUnwrap(c.navigationController?.navigationBar)
        let expanded = bar.bounds.height
        sv.setContentOffset(CGPoint(x: 0, y: 600), animated: false)
        // An iPhone Duo's bar shows no large title to collapse: UIKit lays it out at its inline height (58 points on
        // the cover display, measured before and after this scroll)
        guard !c.traitCollection.placesVerticalBar else { return }
        waitFor("scrolling collapses the large title") { bar.bounds.height < expanded - 1 }
    }

    func testRouteScrollInsetsMatchUIKitOnEachEdge() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the tab and navigation bars need a scene") }
        try checkScrollEdges(in: scene, cover: false)
    }

    func testCoverRouteGivesItsBottomInsetToTheScrollerThatReachesTheTabBar() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the tab bar needs a window") }
        let (session, _) = try fixture(scene, "COVER_SCROLL_EDGES")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let tabs = try XCTUnwrap(route.tabBarController)
        guard let bar = RouteGeometry.shownBar(tabs.tabBar), onScreen(bar).midY > scene.screen.bounds.midY else {
            throw XCTSkip("the fixture needs a bottom tab bar")
        }
        func press(_ id: String) throws {
            session.presenter.press(try XCTUnwrap(node(session, id)).id)
            session.presenter.settlePump()
        }
        let foot = onScreen(tabs.view).maxY, safe = onScreen(bar).minY
        try press("clipped")
        let clip = try XCTUnwrap(node(session, "clip"))
        let clipped = try XCTUnwrap(node(session, "clipped-list")?.scrollView)
        // A wrapper that clips stops its scroller's reach, so both end at the route's content root, above the bar, and the
        // list meets no band there (LLP 1123 D13)
        until("the last scroller and its clipping wrapper end above the tab bar together") {
            abs(self.onScreen(clip).maxY - safe) < 0.5 && abs(self.onScreen(clipped).maxY - safe) < 0.5
                && abs(clipped.adjustedContentInset.bottom) < 0.5
        }
        // Hiding the tab bar is iOS 18's (`setTabBarHidden`)
        if #available(iOS 18.0, *) {
            // With the bar hidden, the list is the route's bottom scroller, its edge meeting the band, and ends with its
            // wrapper above the home indicator, which the wrapper keeps it from reaching (LLP 1123 rule 4, D13, D14)
            let home = try XCTUnwrap(window).safeAreaInsets.bottom
            try press("tabs")
            waitFor("the separate list takes the bottom edge and ends above the home indicator", facts: {
                "edge \(route.edgeScroll.map { $0.props["testId"] ?? "?" } ?? "none"), clip foot \(route.node.convert(ControlBars.laid(clip), from: clip.superview).maxY) of \(route.node.bounds.maxY), list \(self.onScreen(clipped)) to \(foot), inset \(clipped.adjustedContentInset) of \(clipped.contentInset), home \(home), reach \(self.node(session, "clipped-list")?.reach.bottom ?? -1), tab bar \(self.onScreen(bar))"
            }) {
                route.edgeScroll === self.node(session, "clipped-list")
                    && abs(route.node.convert(ControlBars.laid(clip), from: clip.superview).maxY - route.node.bounds.maxY) < 0.5
                    && abs(self.onScreen(clipped).maxY - (foot - home)) < 0.5
                    && abs(clipped.adjustedContentInset.bottom) < 0.5
            }
            XCTAssertTrue(clipped.writerHolds, "D14's writer holds it, with its row's policy (LLP 1123 D14)")
            try press("tabs")
        }
        let listNode = try XCTUnwrap(node(session, "list"))
        let page = try XCTUnwrap(listNode.scrollView)
        try press("footer")
        until("the footer keeps the list above the bar") {
            self.onScreen(page).maxY < safe && abs(page.adjustedContentInset.bottom) < 0.5 && listNode.reach.bottom == 0
                && route.edgeScroll === listNode
        }
        try press("padded")
        // The route's own padding lies inside its content root, so the list ends that far above it and meets no band
        let padded = safe - (try XCTUnwrap(window)).safeAreaInsets.bottom
        until("the authored padding keeps the list above the bar") {
            abs(self.onScreen(page).maxY - padded) < 0.5 && abs(page.adjustedContentInset.bottom) < 0.5
                && listNode.reach.bottom == 0 && route.edgeScroll === listNode
        }
        try press("short-route")
        until("a route ending above the bar keeps the list clear of it") {
            self.onScreen(page).maxY < safe && abs(page.adjustedContentInset.bottom) < 0.5
                && listNode.reach.bottom == 0 && route.edgeScroll === listNode
        }
        try press("top")
        try press("barless")
        until("a route without a navigation bar still runs under the tabs") {
            route.navigationController?.isNavigationBarHidden == true && abs(self.onScreen(page).maxY - foot) < 0.5
                && abs(page.adjustedContentInset.bottom - (foot - safe)) < 0.5
        }
    }

    func testCoverRouteWithoutTabsGivesItsBottomEdgeToItsScroller() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the home indicator needs a window") }
        let (session, _) = try fixture(scene, "COVER_SCROLL")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let list = try XCTUnwrap(node(session, "home-scroll"))
        let page = try XCTUnwrap(list.scrollView)
        // UIKit's own: a scroll view filling a large-title screen's view, which UIKit insets past the home indicator
        let reference = UIViewController()
        reference.title = "Home"
        let native = UIScrollView(frame: reference.view.bounds)
        native.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        native.contentSize = CGSize(width: 100, height: 2500)
        reference.view.addSubview(native)
        reference.setContentScrollView(native, for: .all)
        let stack = UINavigationController(rootViewController: reference)
        stack.navigationBar.prefersLargeTitles = true
        let oracle = UIWindow(windowScene: scene)
        oracle.rootViewController = stack
        oracle.isHidden = false
        defer { oracle.isHidden = true }
        waitFor("UIKit insets its own scroll view past the home indicator") {
            oracle.layoutIfNeeded()
            return native.adjustedContentInset.bottom > 0
        }
        waitFor("the route's list reaches the bottom edge with UIKit's inset", facts: {
            "list \(self.onScreen(page)), inset \(page.adjustedContentInset); UIKit's \(self.onScreen(native)), inset \(native.adjustedContentInset)"
        }) {
            abs(self.onScreen(page).maxY - self.onScreen(native).maxY) < 0.5
                && abs(page.adjustedContentInset.bottom - native.adjustedContentInset.bottom) < 0.5
        }
        XCTAssertTrue(route.edgeScroll === list)
        // The window changes size with the app still in the foreground, as an iPhone Duo unfolds after a folded
        // launch: the list follows to the new foot with UIKit's inset, with no trip to the background to refresh it
        let window = try XCTUnwrap(self.window), resized = CGRect(origin: .zero, size: CGSize(width: window.bounds.width, height: window.bounds.height - 120))
        let footBefore = onScreen(native).maxY
        window.frame = resized
        oracle.frame = resized
        waitFor("after the resize the list reaches the new foot with UIKit's inset", facts: {
            "list \(self.onScreen(page)), inset \(page.adjustedContentInset); UIKit's \(self.onScreen(native)), inset \(native.adjustedContentInset)"
        }) {
            oracle.layoutIfNeeded()
            return abs(self.onScreen(native).maxY - (footBefore - 120)) < 0.5
                && abs(self.onScreen(page).maxY - self.onScreen(native).maxY) < 0.5
                && abs(page.adjustedContentInset.bottom - native.adjustedContentInset.bottom) < 0.5
                && route.edgeScroll === list
        }
    }

    func testCoverRouteScrollInsetsMatchUIKitOnEachEdge() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the tab and navigation bars need a scene") }
        try checkScrollEdges(in: scene, cover: true)
    }

    private func checkScrollEdges(in scene: UIWindowScene, cover: Bool) throws {
        let (session, _) = try fixture(scene, cover ? "COVER_SCROLL_EDGES" : "ROUTE_SCROLL_EDGES")
        let navigation = session.presenter.navigationHost
        waitFor("the tab's large-title route appears") {
            navigation.tabController?.selectedViewController != nil && self.node(session, "end") != nil && !navigation.inTransition
        }
        let tabs = try XCTUnwrap(navigation.tabController)
        let nav = try XCTUnwrap(tabs.selectedViewController as? UINavigationController)
        let bottomTabs = RouteGeometry.shownBar(tabs.tabBar).map {
            $0.bounds.width > $0.bounds.height && onScreen($0).midY > onScreen(tabs.view).midY
        } ?? false
        session.presenter.press(try XCTUnwrap(node(session, "open")).id)
        waitFor("UIKit takes the pushed route") { nav.viewControllers.count == 2 }
        let route = try XCTUnwrap(nav.topViewController as? RouteController)
        XCTAssertNotNil(route.edgeScroll, "UIKit takes the pushed route's bottom scroller")
        waitFor("the orientation route is on screen") {
            nav.viewControllers.count == 2 && !navigation.inTransition && self.node(session, "open") == nil
        }
        let window = try XCTUnwrap(window)
        let top = try XCTUnwrap(node(session, "window-top")).bounds.height
        let bottom = try XCTUnwrap(node(session, "window-bottom")).bounds.height
        XCTAssertEqual(top, cover ? window.safeAreaInsets.top : 0, accuracy: 0.5)
        XCTAssertEqual(bottom, cover ? window.safeAreaInsets.bottom : 0, accuracy: 0.5)
        let list = try XCTUnwrap(node(session, "list"))
        let page = try XCTUnwrap(list.scrollView)
        XCTAssertTrue(page.isDescendant(of: route.view))
        if !bottomTabs {
            // Tabs at the top or in a sidebar leave the route the screen's foot, under either fit
            waitFor("the list runs under the home indicator, inset by it", facts: {
                "frame \(self.onScreen(page)), inset \(page.adjustedContentInset), window \(window.safeAreaInsets)"
            }) {
                route.edgeScroll === list && abs(self.onScreen(page).maxY - self.onScreen(tabs.view).maxY) < 0.5
                    && abs(page.adjustedContentInset.bottom - window.safeAreaInsets.bottom) < 0.5
            }
            return
        }
        let last = try XCTUnwrap(node(session, "end"))

        let reference = UIViewController()
        let opaque = UINavigationBarAppearance()
        opaque.configureWithOpaqueBackground()
        reference.navigationItem.standardAppearance = opaque
        reference.navigationItem.scrollEdgeAppearance = opaque
        reference.title = "Window"
        reference.navigationItem.largeTitleDisplayMode = .always
        let native = UIScrollView()
        reference.view.addSubview(native)
        native.frame = reference.view.bounds
        native.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        native.contentSize = CGSize(width: 100, height: 2500)
        reference.setContentScrollView(native, for: .all)
        let stack = UINavigationController(rootViewController: UIViewController())
        stack.pushViewController(reference, animated: false)
        stack.navigationBar.prefersLargeTitles = true
        let container = UITabBarController()
        container.viewControllers = [stack]
        let oracle = UIWindow(windowScene: scene)
        oracle.rootViewController = container
        oracle.isHidden = false
        defer { oracle.isHidden = true }
        waitFor("both controllers have their bars") {
            oracle.layoutIfNeeded()
            return native.safeAreaInsets.bottom > oracle.safeAreaInsets.bottom && route.view.safeAreaInsets.bottom > oracle.safeAreaInsets.bottom
        }

        func press(_ id: String) throws {
            session.presenter.press(try XCTUnwrap(node(session, id)).id)
            session.presenter.settlePump()
        }
        // The scroller ignores the edges the route does, as UIKit's reference scroll view stops adjusting them
        try press("scroller")
        for transparent in [false, true] {
            if transparent {
                try press("bar")
                let appearance = UINavigationBarAppearance()
                appearance.configureWithTransparentBackground()
                reference.navigationItem.scrollEdgeAppearance = appearance
            }
            // Toggling one edge at a time also exercises changes on the same mounted scroller.
            for (topOff, bottomOff, toggle) in [(true, false, ""), (true, true, "bottom"), (false, true, "top"), (false, false, "bottom")] {
                if !toggle.isEmpty { try press(toggle) }
                let underTop = topOff || transparent
                let label = "top off \(topOff), bottom off \(bottomOff), transparent \(transparent)"
                // UIKit selects automatic adjustment for the whole scroll view. With an explicit
                // top, give it the bottom band by hand. With an automatic top, cancel an opted-out bottom.
                native.contentInsetAdjustmentBehavior = underTop ? .never : .automatic
                native.contentInset.bottom = underTop ? (bottomOff ? 0 : native.safeAreaInsets.bottom) : (bottomOff ? -native.safeAreaInsets.bottom : 0)
                native.setContentOffset(CGPoint(x: 0, y: -native.adjustedContentInset.top), animated: false)
                page.setContentOffset(CGPoint(x: 0, y: -page.adjustedContentInset.top), animated: false)
                waitForMainQueue()
                oracle.layoutIfNeeded()
                session.presenter.settlePump()
                waitFor("the scroller reaches the same bottom edge as UIKit: \(label)", facts: {
                    "adjusted \(page.adjustedContentInset), content \(page.contentInset), frame \(self.onScreen(page)), route \(route.node.contentBox())"
                }) {
                    abs(page.adjustedContentInset.bottom - native.adjustedContentInset.bottom) < 0.5 && abs(self.onScreen(page).maxY - self.onScreen(native).maxY) < 0.5
                }
                XCTAssertEqual(RouteGeometry.transparentBar(route.node), transparent, label)
                XCTAssertEqual(onScreen(page).minY, onScreen(native).minY, accuracy: 0.5, label)
                XCTAssertEqual(page.adjustedContentInset.top, native.adjustedContentInset.top, accuracy: 0.5, label)
                XCTAssertEqual(session.presenter.scrollOwnedChanges(list), [], "Exact's own insets are not a hatch write: \(label)")
                XCTAssertTrue(route.contentScrollView(for: .top) === page, label)
                if !bottomOff { XCTAssertTrue(route.contentScrollView(for: .bottom) === page, label) }

                waitFor("the last row rests at the end: \(label)", facts: { "\(self.onScreen(last)), offset \(page.contentOffset), size \(page.contentSize)" }) {
                    session.presenter.settlePump()
                    for scroller in [native, page] {
                        let end = scroller.contentSize.height + scroller.adjustedContentInset.bottom - scroller.bounds.height
                        if abs(scroller.contentOffset.y - end) > 0.5 {
                            scroller.setContentOffset(CGPoint(x: 0, y: end), animated: false)
                            return false
                        }
                    }
                    return abs(self.onScreen(last).maxY - (self.onScreen(native).maxY - native.adjustedContentInset.bottom)) < 1
                }
                if !bottomOff { XCTAssertLessThanOrEqual(onScreen(last).maxY, onScreen(tabs.tabBar).minY + 1, label) }
                XCTAssertEqual(nav.navigationBar.bounds.height, stack.navigationBar.bounds.height, accuracy: 0.5, "the scrolled title: \(label)")
                for scroller in [native, page] {
                    scroller.setContentOffset(CGPoint(x: 0, y: -scroller.adjustedContentInset.top), animated: false)
                }
                waitForMainQueue()
            }
            if #available(iOS 18.0, *), cover {
                try press("tabs")
                waitFor("with the tab bar hidden the list runs under the home indicator, inset by it", facts: {
                    "frame \(self.onScreen(page)), inset \(page.adjustedContentInset), edge \(String(describing: route.edgeScroll))"
                }) {
                    route.edgeScroll === list && abs(self.onScreen(page).maxY - self.onScreen(tabs.view).maxY) < 0.5
                        && abs(page.adjustedContentInset.bottom - window.safeAreaInsets.bottom) < 0.5
                }
                try press("tabs")
                waitFor("the scroller takes the tab bar again") {
                    route.edgeScroll === list && abs(page.adjustedContentInset.bottom - native.adjustedContentInset.bottom) < 0.5
                }
            }
            if !transparent { try press("top") }
        }

        // A list that ends above its route's content root meets no band at the foot: it reaches nothing there and takes
        // no bottom inset (LLP 1123 D13, D14)
        try press("height")
        waitFor("the height-limited list ends above the tab bar with no bottom inset", facts: {
            "frame \(self.onScreen(page)), bar \(self.onScreen(tabs.tabBar)), adjusted \(page.adjustedContentInset), safe \(page.safeAreaInsets)"
        }) {
            abs(self.onScreen(page).maxY - (self.onScreen(tabs.tabBar).minY - 44)) < 0.5 && abs(page.adjustedContentInset.bottom) < 0.5
        }
        try press("height")
        waitFor("the list regains its bottom inset when it grows under the bar") {
            abs(self.onScreen(page).maxY - self.onScreen(native).maxY) < 0.5 && abs(page.adjustedContentInset.bottom - native.adjustedContentInset.bottom) < 0.5
        }
    }

    func testAScrollerBelowAControlBarGetsNoInsetForIt() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "the bars and the safe area are a scene window's")
        }
        let (session, _) = try fixture(scene, "BAR_CONTROL")
        until("the route shows its scroller under its bar") {
            guard let route = self.node(session, "route"), let c = session.presenter.navigationHost.controllers[route.id] else { return false }
            return c.viewIfLoaded?.window != nil && c.view.safeAreaInsets.top > 0 && self.node(session, "first") != nil
        }
        let route = try XCTUnwrap(node(session, "route"))
        let c = try XCTUnwrap(session.presenter.navigationHost.controllers[route.id])
        let control = try XCTUnwrap(node(session, "control")), list = try XCTUnwrap(node(session, "list"))
        let sv = try XCTUnwrap(list.scrollView)
        // The route clears the bar, the control sits under it and the scroller under the control
        XCTAssertEqual(onScreen(control).minY, c.view.safeAreaInsets.top, accuracy: 0.5, "the control under the bar")
        XCTAssertEqual(onScreen(list).minY, onScreen(control).maxY, accuracy: 0.5, "the scroller under the control")
        until("the first row starts at the scroller's top") {
            guard let first = self.node(session, "first") else { return false }
            return abs(self.onScreen(first).minY - self.onScreen(list).minY) < 0.5
        }
        XCTAssertEqual(sv.adjustedContentInset.top, 0, accuracy: 0.5, "no inset: the scroller overlaps no safe area")
    }

    /// A departing route holds its told band and its content root's width steady through an interactive pop (and
    /// resamples cleanly if the pop cancels), even as UIKit translates its view past a side safe-area strip such as an
    /// open iPhone Duo's vertical bar (LLP 1123 D2, D3).
    func testADepartingRouteKeepsItsWidthAndBandDuringAnInteractivePop() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "interactive pop transitions need a window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost
        until("the root route shows") { self.node(session, "more") != nil && self.node(session, "route") != nil }
        let rootNode = try XCTUnwrap(node(session, "route"))
        let rootController = try XCTUnwrap(navigation.controllers[rootNode.id])
        let rootRestingRight = rootController.surface.safeAreaInsets.right
        let rootResting = try XCTUnwrap(told(session, rootNode.id))
        let host = try XCTUnwrap(window?.rootViewController)
        _ = Agent(session: session).tap(["id": Int(try XCTUnwrap(node(session, "more")).id)])
        var nav: UINavigationController?
        var pushSnapshots: [String] = []
        until("the pushed detail route settles") {
            guard let detail = self.node(session, "detail"),
                  let c = navigation.controllers[detail.id],
                  let stack = c.navigationController else { return false }
            nav = stack
            if stack.transitionCoordinator != nil {
                pushSnapshots.append("rootSafeR=\(rootController.surface.safeAreaInsets.right) root=\(String(describing: self.told(session, rootNode.id))) detailSafeR=\(c.surface.safeAreaInsets.right) detail=\(String(describing: self.told(session, detail.id)))")
            }
            return stack.viewControllers.count == 2 && stack.transitionCoordinator == nil
                && self.told(session, detail.id) != nil
        }
        let detail = try XCTUnwrap(node(session, "detail"))
        let fill = try XCTUnwrap(node(session, "detail-fill"))
        let c = try XCTUnwrap(navigation.controllers[detail.id])
        let stack = try XCTUnwrap(nav)
        // On a screen without a native vertical bar (non-Duo), simulate an 84 pt trailing strip.
        // On an open iPhone Duo, UIKit's own vertical bar already supplies the trailing inset.
        let simulatedStrip = c.surface.safeAreaInsets.right < 1
        if simulatedStrip {
            host.additionalSafeAreaInsets.right = 84
            window?.layoutIfNeeded()
            until("simulated trailing strip reaches detail") {
                c.surface.safeAreaInsets.right > 1 && (self.told(session, detail.id)?[1] ?? 0) > 1
            }
        }
        let expectedRight = c.surface.safeAreaInsets.right
        XCTAssertGreaterThan(expectedRight, 1, "detail has a trailing side strip")
        until("detail's content root settles inside the strip") {
            abs(fill.bounds.width - (c.surface.bounds.width - expectedRight - c.surface.safeAreaInsets.left)) < 1
        }
        let restingWidth = fill.bounds.width
        let restingBand = try XCTUnwrap(self.told(session, detail.id))

        // Drive an interactive pop that slides `detail` rightward past the trailing strip
        // (matching UIKit's interactive pop animation on an open iPhone Duo).
        final class SlidePop: NSObject, UINavigationControllerDelegate, UIViewControllerAnimatedTransitioning {
            let interaction = UIPercentDrivenInteractiveTransition()
            func navigationController(_ nav: UINavigationController, animationControllerFor op: UINavigationController.Operation,
                                      from: UIViewController, to: UIViewController) -> UIViewControllerAnimatedTransitioning? {
                op == .pop ? self : nil
            }
            func navigationController(_ nav: UINavigationController, interactionControllerFor animator: UIViewControllerAnimatedTransitioning) -> UIViewControllerInteractiveTransitioning? {
                interaction
            }
            func transitionDuration(using context: UIViewControllerContextTransitioning?) -> TimeInterval { 0.35 }
            func animateTransition(using context: UIViewControllerContextTransitioning) {
                guard let from = context.viewController(forKey: .from), let to = context.viewController(forKey: .to) else {
                    return context.completeTransition(false)
                }
                let container = context.containerView
                to.view.frame = context.finalFrame(for: to)
                container.insertSubview(to.view, belowSubview: from.view)
                let start = context.initialFrame(for: from)
                UIView.animate(withDuration: transitionDuration(using: context), animations: {
                    from.view.frame = start.offsetBy(dx: container.bounds.width, dy: 0)
                }, completion: { _ in
                    let finished = !context.transitionWasCancelled
                    if !finished { from.view.frame = start }
                    context.completeTransition(finished)
                })
            }
        }

        let pop = SlidePop()
        navigation.setAppDelegate(stack, pop)
        defer { navigation.setAppDelegate(stack, nil) }
        stack.popViewController(animated: true)
        until("interactive pop starts") { stack.transitionCoordinator != nil }
        pop.interaction.update(0.4)
        // Let UIKit lay out the translated view, fire viewSafeAreaInsetsDidChange(), and flush layout.
        for _ in 0..<15 {
            window?.layoutIfNeeded()
            navigation.reportCovers()
            session.presenter.settlePump()
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
        // Mid-swipe: `detail` keeps its resting band and content width even though translating `from.view` rightward
        // dropped its live safeAreaInsets.right to 0
        XCTAssertEqual(self.told(session, detail.id), restingBand, "departing route keeps its told band mid-swipe")
        XCTAssertEqual(fill.bounds.width, restingWidth, accuracy: 0.5, "departing route does not widen mid-swipe")
        // Also verify returning root does not transiently adopt detail's trailing strip on real Duo.
        if !simulatedStrip {
            XCTAssertEqual(
                self.told(session, rootNode.id),
                rootResting,
                "returning root keeps its resting band mid-swipe (rootSafeR=\(rootController.surface.safeAreaInsets.right) restR=\(rootRestingRight) detailR=\(expectedRight) push=\(pushSnapshots.prefix(3)))"
            )
        }

        // Cancel the swipe and verify covers resample cleanly once settled.
        pop.interaction.cancel()
        until("cancelled pop settles back on detail") { stack.transitionCoordinator == nil && stack.viewControllers.count == 2 }
        XCTAssertEqual(fill.bounds.width, restingWidth, accuracy: 0.5, "cancelled pop preserves resting width")
        XCTAssertEqual(self.told(session, detail.id), restingBand, "cancelled pop preserves the resting band")

        // Complete a second swipe and verify the stack settles cleanly on root.
        stack.popViewController(animated: true)
        until("second interactive pop starts") { stack.transitionCoordinator != nil }
        pop.interaction.update(0.4)
        window?.layoutIfNeeded()
        navigation.reportCovers()
        session.presenter.settlePump()
        XCTAssertEqual(fill.bounds.width, restingWidth, accuracy: 0.5, "second swipe keeps width")
        pop.interaction.finish()
        until("finished pop lands on root") { stack.transitionCoordinator == nil && stack.viewControllers.count == 1 }
    }
}
#endif
