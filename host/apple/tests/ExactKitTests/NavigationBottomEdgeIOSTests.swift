#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// Fresh-build differential tests of a tab route's bottom edge: after any commit that
/// changes the route's bottom-edge scroller, the mounted route's frame and its
/// scroller's insets match a fresh build of the same tree (LLP 1123 D13, D14, rule 4).
final class NavigationBottomEdgeIOSTests: XCTestCase {
    private var window: UIWindow?
    private var session: ExactSession?
    private var plan = Data()

    override func tearDown() {
        session?.destroy()
        session = nil
        window?.isHidden = true
        window = nil
        UIView.setAnimationsEnabled(true)
        super.tearDown()
    }

    private func fixture(_ scene: UIWindowScene) throws -> (ExactSession, UITabBarController) {
        let path = try XCTUnwrap(
            ProcessInfo.processInfo.environment["EXACT_BOTTOM_EDGE_SWAP_PLAN"],
            "build.mjs --test --ios compiles bottom-edge-swap.contract"
        )
        let bytes = try Data(contentsOf: URL(fileURLWithPath: path))
        plan = bytes
        let session = ExactApp.shared.makeSession(label: "bottom-edge-swap")
        self.session = session
        let view = ExactView(session: session)
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        XCTAssertNil(session.boot(plan: bytes, size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        let tabs = try XCTUnwrap(session.presenter.navigationHost.tabController)
        try settle(route: "home")
        return (session, tabs)
    }

    private func shown(_ testId: String) -> NodeView? {
        session?.presenter.views.values.first { $0.props["testId"] == testId && $0.window != nil }
    }

    private func node(_ testId: String) throws -> NodeView {
        try XCTUnwrap(
            shown(testId) ?? session?.presenter.views.values.first { $0.props["testId"] == testId },
            "missing \(testId)"
        )
    }

    private func box(_ view: UIView) -> CGRect { view.convert(view.bounds, to: nil) }
    private func laidBox(_ view: NodeView) -> CGRect { view.convert(view.laidOutBox, to: nil) }

    /// Whether the tab bar shows at the window's foot, where a route's bottom-edge scroller runs under it
    private func tabBarAtFoot() -> Bool {
        guard let tabs = session?.presenter.navigationHost.tabController, !tabs.tabBar.isHidden, tabs.tabBar.window != nil,
              let window else { return false }
        return abs(box(tabs.tabBar).maxY - window.bounds.maxY) < 0.5
    }

    private func settle(route name: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let session = try XCTUnwrap(session, file: file, line: line)
        let agent = Agent(session: session)
        waitFor("route \(name) settled") {
            self.window?.layoutIfNeeded()
            let nav = session.presenter.navigationHost
            let owners = session.presenter.owners
            guard let active = nav.activeRoute,
                  active.node.props["testId"] == "route-\(name)",
                  active.viewIfLoaded?.window != nil else { return false }
            active.viewIfLoaded?.layoutIfNeeded()
            guard active.navigationController?.transitionCoordinator == nil,
                  !nav.transitioning,
                  !nav.syncing,
                  !nav.syncOwed,
                  !nav.coversAnswerOwed,
                  !active.safeAreaNeedsLayout,
                  !active.scrollEdgesOwed,
                  !session.ownerInFlight,
                  !session.presenter.applying,
                  session.isIdle,
                  !agent.nativeInFlight(),
                  owners.told[active.node.id] != nil else { return false }
            if active.surface.ordinaryBand == nil,
               let toldBand = owners.toldUpdates[active.node.id]?.band,
               toldBand != active.surface.safeAreaInsets { return false }
            let reg = owners.edgeScrollers[active.node.id]
            if !active.nativeContentScrollEdges.contains(.top),
               active.collapseScroll?.id != reg?.top { return false }
            if !active.nativeContentScrollEdges.contains(.bottom),
               active.edgeScroll?.id != reg?.bottom { return false }
            for sid in session.presenter.scrollers {
                guard let node = session.presenter.views[sid],
                      let sv = node.scrollView,
                      sv.window != nil,
                      node.isDescendant(of: active.node),
                      !node.isHidden,
                      node.bounds.width > 0, node.bounds.height > 0 else { continue }
                sv.layoutIfNeeded()
                guard !owners.owes(sid),
                      node.extras?.scrollTerms != nil,
                      (sv as? any SafeIndicators)?.writtenWhole == true,
                      !sv.layer.needsLayout() else { return false }
            }
            return true
        }
        window?.layoutIfNeeded()
    }

    private func press(_ testId: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let session = try XCTUnwrap(session, file: file, line: line)
        session.presenter.press(try node(testId).id)
    }

    private func pressAndSettle(_ testId: String, route name: String = "home", file: StaticString = #filePath, line: UInt = #line) throws {
        try press(testId, file: file, line: line)
        try settle(route: name, file: file, line: line)
    }

    /// Reads the currently mounted runner's journal before any rebuild and fails if
    /// navigation covers or scroller term writes exhausted their 8-pass bound.
    private func assertCoversSettled(_ context: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let session = try XCTUnwrap(session, file: file, line: line)
        let logs = session.agent(#"{"op":"logs","since":0}"#)
        XCTAssertFalse(
            logs.contains("did not settle in 8 passes") || logs.contains("still asked for after 8 passes"),
            "\(context): mounted runner logged unsettled passes: \(logs)",
            file: file, line: line
        )
    }

    private func rebuild(route name: String, file: StaticString = #filePath, line: UInt = #line) throws {
        try assertCoversSettled("mounted runner before rebuild (\(name))", file: file, line: line)
        let session = try XCTUnwrap(session, file: file, line: line)
        let applied: Bool = session.apply(plan, label: "rebuild")
        XCTAssertTrue(applied, "fresh rebuild succeeded", file: file, line: line)
        try settle(route: name, file: file, line: line)
    }

    private struct Snapshot {
        let routeBox: CGRect
        let nodeBox: CGRect
        let scrollInsets: UIEdgeInsets?
        let scrollBox: CGRect?
        let endLineMaxY: CGFloat?
        let absFooterMaxY: CGFloat?
        let edgeOwned: Bool
    }

    private func capture(_ testId: String, route name: String = "home", file: StaticString = #filePath, line: UInt = #line) throws -> Snapshot {
        let session = try XCTUnwrap(session, file: file, line: line)
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute, file: file, line: line)
        let target = try node(testId)
        return Snapshot(
            routeBox: laidBox(route.node),
            nodeBox: laidBox(target),
            scrollInsets: target.scrollView?.adjustedContentInset,
            scrollBox: target.scrollView.map(box),
            endLineMaxY: shown("end-line").map { box($0).maxY },
            absFooterMaxY: shown("abs-footer").map { box($0).maxY },
            edgeOwned: route.edgeScroll === target
        )
    }

    /// Asserts that `testId`'s route frame, scroller frame, scroll insets, registration, and any
    /// inner end-line or absolute footer match a fresh build of the exact same state.
    private func assertMatchesFreshBuild(
        _ testId: String,
        route name: String = "home",
        underBar: Bool? = nil,
        reachesFoot: Bool? = nil,
        file: StaticString = #filePath,
        line: UInt = #line
    ) throws {
        try assertCoversSettled("\(name)/\(testId) before rebuild", file: file, line: line)
        let session = try XCTUnwrap(session, file: file, line: line)
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute, file: file, line: line)
        let before = try capture(testId, route: name, file: file, line: line)
        // A scroller meeting the bottom band reaches the route's bottom edge past its laid-out box unless an
        // ancestor stops reach; a scroller clear of the bottom band still holds the bottom registration via
        // rule 4's fallback while keeping zero bottom reach and zero bottom inset (LLP 1123 D13, rule 4).
        if let underBar {
            let isScroller = before.scrollBox != nil
            XCTAssertEqual(before.edgeOwned, isScroller, "\(testId) holds the route's bottom edge: \(isScroller)", file: file, line: line)
            let reaches = reachesFoot ?? underBar
            if underBar, reaches, let scroll = before.scrollBox {
                XCTAssertEqual(scroll.maxY, max(box(route.surface).maxY, before.nodeBox.maxY), accuracy: 0.5, "\(testId) runs to the route's bottom edge", file: file, line: line)
            } else if let scroll = before.scrollBox {
                XCTAssertEqual(scroll.maxY, before.nodeBox.maxY, accuracy: 0.5, "\(testId) stops at its laid-out box", file: file, line: line)
                if !underBar {
                    XCTAssertEqual(before.scrollInsets?.bottom ?? 0, 0, accuracy: 0.5, "\(testId) takes no bottom inset clear of the band", file: file, line: line)
                }
            }
        }

        try rebuild(route: name, file: file, line: line)

        let fresh = try capture(testId, route: name, file: file, line: line)
        XCTAssertEqual(before.edgeOwned, fresh.edgeOwned,
                       "\(testId) bottom-edge registration after swap (\(before.edgeOwned)) must match fresh build (\(fresh.edgeOwned))", file: file, line: line)
        XCTAssertEqual(before.routeBox.height, fresh.routeBox.height, accuracy: 0.5,
                       "route height after swap (\(before.routeBox.height)) must match fresh build (\(fresh.routeBox.height))", file: file, line: line)
        XCTAssertEqual(before.routeBox.maxY, fresh.routeBox.maxY, accuracy: 0.5,
                       "route bottom after swap (\(before.routeBox.maxY)) must match fresh build (\(fresh.routeBox.maxY))", file: file, line: line)
        XCTAssertEqual(before.nodeBox.height, fresh.nodeBox.height, accuracy: 0.5,
                       "\(testId) height after swap (\(before.nodeBox.height)) must match fresh build (\(fresh.nodeBox.height))", file: file, line: line)
        XCTAssertEqual(before.nodeBox.maxY, fresh.nodeBox.maxY, accuracy: 0.5,
                       "\(testId) bottom after swap (\(before.nodeBox.maxY)) must match fresh build (\(fresh.nodeBox.maxY))", file: file, line: line)
        if let beforeScroll = before.scrollBox, let freshScroll = fresh.scrollBox {
            XCTAssertEqual(beforeScroll.height, freshScroll.height, accuracy: 0.5,
                           "\(testId) scroll view height after swap (\(beforeScroll.height)) must match fresh build (\(freshScroll.height))", file: file, line: line)
            XCTAssertEqual(beforeScroll.maxY, freshScroll.maxY, accuracy: 0.5,
                           "\(testId) scroll view bottom after swap (\(beforeScroll.maxY)) must match fresh build (\(freshScroll.maxY))", file: file, line: line)
        }
        if let beforeInsets = before.scrollInsets, let freshInsets = fresh.scrollInsets {
            XCTAssertEqual(beforeInsets.top, freshInsets.top, accuracy: 0.5,
                           "\(testId) top inset after swap (\(beforeInsets.top)) must match fresh build (\(freshInsets.top))", file: file, line: line)
            XCTAssertEqual(beforeInsets.bottom, freshInsets.bottom, accuracy: 0.5,
                           "\(testId) bottom inset after swap (\(beforeInsets.bottom)) must match fresh build (\(freshInsets.bottom))", file: file, line: line)
            XCTAssertEqual(beforeInsets.left, freshInsets.left, accuracy: 0.5,
                           "\(testId) left inset after swap (\(beforeInsets.left)) must match fresh build (\(freshInsets.left))", file: file, line: line)
            XCTAssertEqual(beforeInsets.right, freshInsets.right, accuracy: 0.5,
                           "\(testId) right inset after swap (\(beforeInsets.right)) must match fresh build (\(freshInsets.right))", file: file, line: line)
        }
        if let beforeEnd = before.endLineMaxY, let freshEnd = fresh.endLineMaxY {
            XCTAssertEqual(beforeEnd, freshEnd, accuracy: 0.5,
                           "end-line maxY after swap (\(beforeEnd)) must match fresh build (\(freshEnd))", file: file, line: line)
        }
        if let beforeAbs = before.absFooterMaxY, let freshAbs = fresh.absFooterMaxY {
            XCTAssertEqual(beforeAbs, freshAbs, accuracy: 0.5,
                           "abs-footer maxY after swap (\(beforeAbs)) must match fresh build (\(freshAbs))", file: file, line: line)
        }
    }

    func testReplacingAScrollerWithAnotherOrVirtualizedListKeepsTheBottomEdge() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        _ = try fixture(scene)
        let initial = try node("content")
        try pressAndSettle("load")
        let replaced = try node("content")
        XCTAssertNotEqual(initial.id, replaced.id, "loading scroll was replaced by a new scroll")
        try assertMatchesFreshBuild("content", underBar: true)

        // Same id ("content") -> virtualized list.
        try pressAndSettle("home-loading")
        try pressAndSettle("home-list-same")
        try assertMatchesFreshBuild("content", underBar: true)

        // Different id ("feed") -> virtualized list.
        try pressAndSettle("home-loading")
        try pressAndSettle("home-list-diff")
        XCTAssertEqual(try node("content").props["id"], "feed")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    func testReplacingAScrollerBelowAButtonKeepsTheBottomEdgeAcrossNavigation() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, tabs) = try fixture(scene)
        try pressAndSettle("toggle-button")
        let initial = try node("content")
        try pressAndSettle("above-button")
        let replaced = try node("content")
        XCTAssertNotEqual(initial.id, replaced.id)

        let immediate = try capture("content")
        let immediateRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        XCTAssertTrue(immediate.edgeOwned, "replacement owns the bottom edge immediately after swap")
        XCTAssertNil(immediateRoute.collapseScroll, "the button above keeps the scroller off the top collapse edge")
        XCTAssertEqual(try XCTUnwrap(immediate.scrollBox).maxY, box(immediateRoute.surface).maxY, accuracy: 0.5, "replacement reaches the route's bottom immediately")

        // Push and Back, then tab round trip: the replaced scroller stays at full height throughout.
        try pressAndSettle("open-detail", route: "detail")
        try pressAndSettle("detail-back", route: "home")
        try pressAndSettle("tab-other", route: "other")
        try pressAndSettle("tab-home", route: "home")
        XCTAssertFalse(tabs.tabBar.isHidden)
        try assertMatchesFreshBuild("content", underBar: true)

        let fresh = try capture("content")
        XCTAssertEqual(immediate.nodeBox.height, fresh.nodeBox.height, accuracy: 0.5, "immediate height matches fresh build")
        XCTAssertEqual(immediate.nodeBox.maxY, fresh.nodeBox.maxY, accuracy: 0.5, "immediate bottom matches fresh build")
    }

    /// Swapped scrollers in varied tree shapes lay out as a fresh build does: a wrapping flex
    /// column, `calc(200% - 100vh)`, two equal flex items, a `content-box` route with a `100vh`
    /// scroller and an absolute footer, a growing minimum, a fixed height and a binding maximum
    /// that end partway into the bottom safe area, a fixed height at the bar, and a `max-height`
    /// that binds and stops binding.
    func testFreshBuildDifferentialAcrossLayoutShapes() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)

        // 1. Wrapping flex column: 32 pt row + min-height calc(100vh - 60px).
        try pressAndSettle("toggle-wrap-column")
        try pressAndSettle("home-wrap-column")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("home-loading")
        try pressAndSettle("toggle-wrap-column")

        // 2. height="calc(200% - 100vh)" flex-shrink=0: under D3, 100% is the content root height, so
        // 200% - 100vh stops short of the bottom safe edge by the bottom band.
        try pressAndSettle("home-calc-200")
        let calcRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        try assertMatchesFreshBuild("content", underBar: calcRoute.surface.safeAreaInsets.bottom <= 1)

        // 3. Two equal flex items in the tabpanel column: under D2, the route owns its controller's
        // allocation, so max-height="50vh" stops above the bottom band.
        try pressAndSettle("home-loading")
        try pressAndSettle("toggle-split-flex")
        try pressAndSettle("home-split-half")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("home-loading")
        try pressAndSettle("toggle-split-flex")

        // 4. height="100%" box-sizing="content-box" route + 100vh scroller + absolute bottom=0 footer.
        try pressAndSettle("toggle-content-box")
        try pressAndSettle("toggle-abs-footer")
        try pressAndSettle("home-plain")
        try pressAndSettle("home-overflow-footer")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        if tabBarAtFoot() {
            XCTAssertEqual(box(try node("abs-footer")).maxY, box(route.surface).maxY - route.surface.safeAreaInsets.bottom, accuracy: 0.5,
                           "absolute bottom=0 footer sits above the tab bar")
        }
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-abs-footer")
        try pressAndSettle("toggle-content-box")

        // 5. Partway gaps: growing min-height (reaches), fixed height (short), and min+binding max (short).
        try pressAndSettle("home-loading")
        try pressAndSettle("home-min-partway")
        try assertMatchesFreshBuild("content", underBar: true)

        try pressAndSettle("home-loading")
        try pressAndSettle("home-fixed-partway")
        let partwayRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let partwayBottom = partwayRoute.surface.safeAreaInsets.bottom
        let partwaySafeEdge = box(partwayRoute.surface).maxY - partwayBottom
        let partwayContent = try node("content")
        let partwaySv = try XCTUnwrap(partwayContent.scrollView)
        let partwayOverlap = max(0, laidBox(partwayContent).maxY - partwaySafeEdge)
        if partwayBottom > 20 {
            XCTAssertGreaterThan(partwayOverlap, 10, "partway fixed-height scroller overlaps the bottom safe area")
            XCTAssertEqual(partwaySv.adjustedContentInset.bottom, partwayBottom, accuracy: 0.5,
                           "partway scroller reaches the outer edge and takes the full bottom band (LLP 1123 D13, D14)")
            let endRest = box(try node("end-line")).maxY
            XCTAssertEqual(endRest, laidBox(partwayContent).maxY - 12, accuracy: 0.5,
                           "at rest, end-line lies 12 pt inside the laid-out scroller box")
            let maxOffset = max(-partwaySv.adjustedContentInset.top,
                                partwaySv.contentSize.height + partwaySv.adjustedContentInset.bottom - partwaySv.bounds.height)
            XCTAssertEqual(endRest - (maxOffset - partwaySv.contentOffset.y), partwaySafeEdge - 12, accuracy: 0.5,
                           "scrolled to the end, bottom-aligned content clears the bottom safe area by 12 pt")
        }
        try assertMatchesFreshBuild("content", underBar: true)
        if partwayBottom > 20 {
            let freshRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
            let freshSafeEdge = box(freshRoute.surface).maxY - freshRoute.surface.safeAreaInsets.bottom
            let freshSv = try XCTUnwrap(try node("content").scrollView)
            let freshMaxOffset = max(-freshSv.adjustedContentInset.top,
                                     freshSv.contentSize.height + freshSv.adjustedContentInset.bottom - freshSv.bounds.height)
            XCTAssertEqual(box(try node("end-line")).maxY - (freshMaxOffset - freshSv.contentOffset.y), freshSafeEdge - 12, accuracy: 0.5,
                           "fresh build of partway fixed-height scroller clears the bottom safe area at its end")
        }

        try pressAndSettle("home-loading")
        try pressAndSettle("home-min-max-partway")
        let minMaxRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let minMaxBottom = minMaxRoute.surface.safeAreaInsets.bottom
        let minMaxSafeEdge = box(minMaxRoute.surface).maxY - minMaxBottom
        let minMaxContent = try node("content")
        let minMaxOverlap = max(0, laidBox(minMaxContent).maxY - minMaxSafeEdge)
        if minMaxBottom > 45 {
            XCTAssertGreaterThan(minMaxOverlap, 30, "min-max partway scroller grows into the bottom safe area")
            XCTAssertEqual(try XCTUnwrap(minMaxContent.scrollView).adjustedContentInset.bottom, minMaxBottom, accuracy: 0.5,
                           "min-max partway scroller reaches the outer edge and takes the full bottom band")
        }
        try assertMatchesFreshBuild("content", underBar: true)

        // 6. Fixed height with safe-area calc (settles inside the bottom band under D9) and max-height > content root.
        try pressAndSettle("home-loading")
        try pressAndSettle("home-fixed-at-bar")
        let fixedBox = laidBox(try node("content"))
        let fixedEnd = box(try node("end-line"))
        XCTAssertEqual(fixedEnd.maxY, fixedBox.maxY - 12, accuracy: 0.5, "fixed-height scroller keeps 12 pt inner padding without extra gutter")
        try assertMatchesFreshBuild("content", underBar: true)

        try pressAndSettle("home-scroll")
        try pressAndSettle("toggle-button")
        try pressAndSettle("home-max-binding")
        try assertCoversSettled("max-height after swap")
        try pressAndSettle("open-detail", route: "detail")
        try pressAndSettle("detail-back", route: "home")
        try pressAndSettle("tab-other", route: "other")
        try pressAndSettle("tab-home", route: "home")
        try assertMatchesFreshBuild("content", underBar: true)

        try pressAndSettle("home-scroll")
        try pressAndSettle("home-wrapped-max-binding")
        try assertMatchesFreshBuild("content", underBar: true)

        try pressAndSettle("home-max-unbinding")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    func testRemovingAddingMovingAndCreditedPaddingMatchFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)

        // Scroller removed -> ends above bar; scroller added later -> runs under bar.
        try pressAndSettle("home-plain")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("home-scroll")
        try assertMatchesFreshBuild("content", underBar: true)

        // Footer added under scroller -> ends above bar; footer removed -> runs under bar.
        try pressAndSettle("toggle-footer")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("toggle-footer")
        try assertMatchesFreshBuild("content", underBar: true)

        // Scroller moved out of last place (trailing sibling), then back to last place.
        try pressAndSettle("home-reordered")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("home-scroll")
        try assertMatchesFreshBuild("content", underBar: true)

        // Wrapped scroller with 20 pt wrapper bottom padding inside the content root stays 20 pt clear of
        // the bottom safe area (LLP 1123 D3) and yields the bottom edge until the padding is removed.
        try pressAndSettle("home-wrapped")
        try pressAndSettle("toggle-pad-wrap")
        let wrappedRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        if wrappedRoute.surface.safeAreaInsets.bottom > 25 {
            let wrappedSafeEdge = box(wrappedRoute.surface).maxY - wrappedRoute.surface.safeAreaInsets.bottom
            XCTAssertEqual(box(try node("end-line")).maxY, wrappedSafeEdge - 20 - 12, accuracy: 0.5,
                           "wrapper bottom padding adds inside the content root above the bottom safe area")
        }
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("home-loading")
        try pressAndSettle("home-wrapped")
        try assertMatchesFreshBuild("content")
        try pressAndSettle("toggle-pad-wrap")
        try assertMatchesFreshBuild("content", underBar: true)

        // Wrapper bottom padding added and removed below a button.
        try pressAndSettle("toggle-button")
        try pressAndSettle("home-wrapped")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-pad-wrap")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("toggle-pad-wrap")
        try assertMatchesFreshBuild("content", underBar: true)

        // Credited authored bottom padding clears the safe area once, and removing it restores full height.
        try pressAndSettle("toggle-pad-bottom-safe")
        try pressAndSettle("home-filled")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let expectedEndMaxY = box(route.surface).maxY - route.surface.safeAreaInsets.bottom - 12
        XCTAssertEqual(box(try node("end-line")).maxY, expectedEndMaxY, accuracy: 0.5, "credited padding clears safe area once")
        try assertMatchesFreshBuild("content")
        try pressAndSettle("toggle-pad-bottom-safe")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-button")

        // Overflowing title scroller with footer keeps UIKit's real bottom inset and scrollTop 0 across swap and rebuild.
        try pressAndSettle("toggle-header")
        try pressAndSettle("toggle-footer")
        try pressAndSettle("home-overflow-footer")
        try assertMatchesFreshBuild("content")
    }

    func testSwappingOnAnUnselectedTabAndDuringPushKeepsTheBottomEdge() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)

        // Visit the other tab once so its route holds settled covers, then return to home.
        try pressAndSettle("tab-other", route: "other")
        try pressAndSettle("tab-home", route: "home")

        // Swap the unselected tab's scroller, then select it.
        try pressAndSettle("other-scroll", route: "home")
        try pressAndSettle("tab-other", route: "other")
        try assertMatchesFreshBuild("other-content", route: "other", underBar: true)

        // Repeat with a button above the unselected tab's scroller, swapped to a virtualized list.
        try pressAndSettle("tab-home", route: "home")
        try pressAndSettle("toggle-other-button", route: "home")
        try pressAndSettle("other-list", route: "home")
        try pressAndSettle("tab-other", route: "other")
        try assertMatchesFreshBuild("other-content", route: "other", underBar: true)

        // Mid-push swap on home -> detail while the push transition coordinator is active.
        try pressAndSettle("tab-home", route: "home")
        let currentTabs = try XCTUnwrap(session.presenter.navigationHost.tabController)
        let nav = try XCTUnwrap(currentTabs.selectedViewController as? UINavigationController)
        let navigation = session.presenter.navigationHost
        var originalDetailId: UInt32?
        var pressSent = false
        var swappedDuringPush = false
        let ticker = SwapFrameTicker { [weak self] in
            guard let self, !swappedDuringPush,
                  let top = nav.topViewController as? RouteController,
                  top.node.props["testId"] == "route-detail",
                  nav.transitionCoordinator != nil,
                  top.view.window != nil else { return }
            if originalDetailId == nil {
                originalDetailId = self.shown("detail-content")?.id
            }
            if !pressSent, originalDetailId != nil, !session.ownerInFlight,
               let button = try? self.node("detail-scroll") {
                pressSent = true
                session.presenter.press(button.id)
                return
            }
            if pressSent, let orig = originalDetailId,
               let current = self.shown("detail-content"),
               current.id != orig,
               top.edgeScroll === current {
                swappedDuringPush = true
            }
        }
        let link = CADisplayLink(target: ticker, selector: #selector(SwapFrameTicker.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }

        try press("open-detail")
        waitFor("detail push started") { nav.viewControllers.count == 2 }
        XCTAssertNotNil(nav.transitionCoordinator, "push is animated")
        XCTAssertTrue(navigation.changing, "navigation reports transition in progress")

        try settle(route: "detail")
        link.invalidate()

        let orig = try XCTUnwrap(originalDetailId, "captured original detail scroller during push")
        XCTAssertTrue(swappedDuringPush, "replacement detail scroller mounted and owned the bottom edge during push")
        XCTAssertNotEqual(try node("detail-content").id, orig)
        try assertMatchesFreshBuild("detail-content", route: "detail", underBar: true)
    }

    /// A `flex-grow` or content-size change on a scroller below a row, with binding and
    /// nonbinding limits derived from the route's available height, lays the route out as a
    /// fresh build does.
    func testConstraintAndContentGrowthMatchFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let bottomInset = route.surface.safeAreaInsets.bottom
        let unpaddedAvail = route.surface.bounds.height - route.surface.safeAreaInsets.top - 32
        let paddedAvail = unpaddedAvail - bottomInset
        // Under D3 the content root clears the bottom band (`paddedAvail`), so a binding cap shorter than
        // `paddedAvail` keeps the scroller clear of the bottom edge until it grows to fill the content root.
        let bindingCap = Int(floor(paddedAvail - 40))
        let nonbindingCap = Int(ceil(unpaddedAvail + 200))
        let shortUnderBar: Bool? = bottomInset > 4 ? false : nil
        session.presenter.onInput?(try node("short-cap").id, "\(bindingCap)")
        session.presenter.onInput?(try node("tall-cap").id, "\(nonbindingCap)")
        try settle(route: "home")

        // 1. Scroller with derived binding height and flex-grow 0 -> 1 -> 0 below a 32 pt row.
        try pressAndSettle("home-masked-flex-grow")
        try assertMatchesFreshBuild("content", underBar: shortUnderBar)
        try pressAndSettle("toggle-raise-max")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-raise-max")
        try assertMatchesFreshBuild("content", underBar: shortUnderBar)

        // 2. Growing and shrinking child inside a max-height="100%" scroller.
        try pressAndSettle("home-loading")
        try pressAndSettle("home-masked-child-growth")
        try assertMatchesFreshBuild("content", underBar: shortUnderBar)
        try pressAndSettle("toggle-tall-child")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-tall-child")
        try assertMatchesFreshBuild("content", underBar: shortUnderBar)
    }

    /// A replacement `scroll` and a virtualized `list` inside 64 nested flex columns keep the
    /// bottom edge.
    func testDeeplyNestedReplacementScrollerAndListKeepTheBottomEdge() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        _ = try fixture(scene)

        try pressAndSettle("home-deep-scroll")
        try assertMatchesFreshBuild("content", underBar: true)

        try pressAndSettle("home-loading")
        try pressAndSettle("home-deep-list")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    /// Paint-only style updates and colour transitions on a fixed-height scroller that ends
    /// above the bottom edge leave that edge without a scroller.
    func testPaintOnlyUpdatesAndColorTransitionsLeaveTheBottomEdgeAlone() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)

        try pressAndSettle("home-fixed-paint")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let content = try node("content")
        let contentScroll = try XCTUnwrap(content.scrollView)
        XCTAssertTrue(route.edgeScroll === content)
        XCTAssertEqual(content.reach.bottom, 0, accuracy: 0.5)
        XCTAssertEqual(contentScroll.adjustedContentInset.bottom, 0, accuracy: 0.5)

        try pressAndSettle("toggle-tint")
        XCTAssertTrue(route.edgeScroll === content)
        XCTAssertEqual(content.reach.bottom, 0, accuracy: 0.5, "a paint-only update leaves bottom reach alone")
        XCTAssertEqual(contentScroll.adjustedContentInset.bottom, 0, accuracy: 0.5, "a paint-only update leaves bottom inset alone")

        // Moving or toggling flow on an absolutely positioned sibling settles at the fresh-build layout.
        let absBeforeX = box(try node("abs-nudge")).minX
        try pressAndSettle("nudge-abs")
        XCTAssertEqual(box(try node("abs-nudge")).minX, absBeforeX + 1, accuracy: 0.5,
                       "absolutely positioned sibling moved 1 pt horizontally")
        try assertMatchesFreshBuild("content", underBar: false)

        // Transitioning that sibling into and out of flow still matches a fresh build.
        try pressAndSettle("toggle-abs-in-flow")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("toggle-abs-in-flow")
        try assertMatchesFreshBuild("content", underBar: false)

        // A colour transition delivers intermediate style frames; none gives the scroller bottom reach or inset.
        try pressAndSettle("home-loading")
        try pressAndSettle("home-fixed-paint-transition")
        let transRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let transContent = try node("content")
        let transScroll = try XCTUnwrap(transContent.scrollView)
        XCTAssertTrue(transRoute.edgeScroll === transContent)
        XCTAssertEqual(transContent.reach.bottom, 0, accuracy: 0.5)
        XCTAssertEqual(transScroll.adjustedContentInset.bottom, 0, accuracy: 0.5)
        let startColor = transContent.style["background_color"]
        let t0 = session.now()
        session.clock = t0
        defer { session.clock = nil }
        try press("toggle-animated-tint")

        session.clock = t0 + 40
        session.apply(session.runtime.tick(now: t0 + 40))
        let midColor = transContent.style["background_color"]
        XCTAssertNotEqual(midColor, startColor, "mid-transition tick delivered an intermediate background color")
        XCTAssertEqual(transContent.reach.bottom, 0, accuracy: 0.5, "a mid-transition style frame leaves bottom reach alone")
        XCTAssertEqual(transScroll.adjustedContentInset.bottom, 0, accuracy: 0.5, "a mid-transition style frame leaves bottom inset alone")

        session.clock = t0 + 80
        session.apply(session.runtime.tick(now: t0 + 80))
        let lateColor = transContent.style["background_color"]
        XCTAssertNotEqual(lateColor, midColor, "later transition tick delivered another style frame")
        XCTAssertEqual(transContent.reach.bottom, 0, accuracy: 0.5, "a later style frame leaves bottom reach alone")
        XCTAssertEqual(transScroll.adjustedContentInset.bottom, 0, accuracy: 0.5, "a later style frame leaves bottom inset alone")

        session.clock = t0 + 160
        session.apply(session.runtime.tick(now: t0 + 160))
        session.clock = nil
        try settle(route: "home")
        XCTAssertNotEqual(transContent.style["background_color"], lateColor, "transition settled at target color")
        XCTAssertEqual(transContent.reach.bottom, 0, accuracy: 0.5, "a completed colour transition leaves bottom reach alone")
        XCTAssertEqual(transScroll.adjustedContentInset.bottom, 0, accuracy: 0.5, "a completed colour transition leaves bottom inset alone")
        try assertMatchesFreshBuild("content", underBar: false)
    }

    /// A cover page with a large title and a riding filter row keeps its banded scroller's
    /// height and native bottom across a scroller replacement and a fresh rebuild.
    func testCoverPageWithLargeTitleAndRidingBarMatchesFreshBuildOnRebuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        guard #available(iOS 26.0, *) else {
            throw XCTSkip("riding control bars require iOS 26")
        }
        let coverPlan = try fixturePlan("COVER_TABS")
        plan = coverPlan
        let session = ExactApp.shared.makeSession(label: "cover-tabs-riding-rebuild")
        self.session = session
        let view = ExactView(session: session)
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        XCTAssertNil(session.boot(plan: coverPlan, size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        try settle(route: "home")

        // Replace the cover route's scroller (`list` -> `riding` scroll under large title + filter row).
        try pressAndSettle("use-list")
        try pressAndSettle("use-riding")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        guard tabBarAtFoot() else {
            throw XCTSkip("bottom tab bar is not at the route's foot on this idiom")
        }
        waitFor("the list's bottom band settled") {
            let list = self.shown("list")
            return (list?.scrollView?.adjustedContentInset.bottom ?? 0) > 0.5
                && !Agent(session: session).nativeInFlight()
                && !session.presenter.navigationHost.coversAnswerOwed
        }
        try assertCoversSettled("cover-tabs riding before rebuild")
        let beforeList = try node("list")
        let beforeSv = try XCTUnwrap(beforeList.scrollView)
        let beforeBox = box(beforeList)
        let beforeSvBox = box(beforeSv)
        XCTAssertEqual(beforeSvBox.maxY, box(route.surface).maxY, accuracy: 0.5,
                       "native scroll view extends under tab bar before rebuild")

        // Fresh rebuild of the riding cover page must preserve both layout height and native scroll-view bottom.
        try rebuild(route: "home")
        try assertCoversSettled("cover-tabs riding after rebuild")
        let freshRoute = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let freshList = try node("list")
        let freshSv = try XCTUnwrap(freshList.scrollView)
        let freshBox = box(freshList)
        let freshSvBox = box(freshSv)
        XCTAssertGreaterThan(freshSv.adjustedContentInset.bottom, 0.5, "the list's bottom band remains after rebuild")
        XCTAssertEqual(beforeBox.height, freshBox.height, accuracy: 0.5,
                       "riding scroller layout height after swap (\(beforeBox.height)) must match rebuild (\(freshBox.height))")
        XCTAssertEqual(freshSvBox.maxY, box(freshRoute.surface).maxY, accuracy: 0.5,
                       "native scroll view bottom (\(freshSvBox.maxY)) must reach route foot after rebuild")
        XCTAssertEqual(beforeSv.adjustedContentInset.bottom, freshSv.adjustedContentInset.bottom, accuracy: 0.5,
                       "bottom inset must match rebuild")
    }

    /// An in-flow sibling beside a scroller stays clear of the bottom band inside the content root
    /// while the scroller owns and reaches the bottom edge across paint, shrink, and visibility
    /// changes, matching a fresh build (LLP 1123 D3, D13, rule 4).
    func testFlatLeafSiblingShrinkAndVisibilityMatchFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)

        // 1. Without `testId`: the painted box beside the scroller is a `FlatLeaf`.
        try pressAndSettle("home-flat-beside")
        let row = try node("beside-row")
        let leafIDs = try XCTUnwrap(session.presenter.flats.children(of: row.id), "beside-row holds a flat leaf")
        XCTAssertTrue(leafIDs.contains { session.presenter.flats.leaves[$0] != nil }, "painted box without testId is drawn as a FlatLeaf")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let content = try node("content")
        XCTAssertTrue(route.edgeScroll === content, "scroller beside a 20 pt flat box holds the bottom edge")
        try assertMatchesFreshBuild("content", underBar: true)

        // A paint-only colour change on the flat leaf leaves the bottom edge intact.
        try pressAndSettle("toggle-flat-tint")
        XCTAssertTrue(try XCTUnwrap(session.presenter.navigationHost.activeRoute).edgeScroll === (try node("content")))

        // Shrink and regrow the flat leaf 20 -> 0 -> 20 pt; the scroller stays under the bar and matches fresh build.
        try pressAndSettle("toggle-flat-shrink")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-flat-shrink")
        try assertMatchesFreshBuild("content", underBar: true)

        // Hide and restore a zero-width flat leaf via `display: none`.
        try pressAndSettle("home-flat-beside-zero-w")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-flat-hide")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-flat-hide")
        try assertMatchesFreshBuild("content", underBar: true)

        // 2. With `testId`: the same painted box is a `NodeView`.
        try pressAndSettle("home-view-beside")
        XCTAssertNotNil(shown("beside-box"), "painted box with testId is a NodeView")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-flat-shrink")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-flat-shrink")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    /// Translate transitions on a replacement scroller or its wrapper keep rule 4 registration on
    /// laid-out contact, stop reach at a transformed wrapper (D13), and update D14 scroll insets
    /// across `applyPresentOnly` and live runtime ticks to match a fresh build.
    func testTranslateTransitionOnScrollerAndWrapperMatchesFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost

        // 1. Replacement flex scroller below a button translated -40 pt off its foot -> transitions to 0.
        try pressAndSettle("toggle-button")
        try pressAndSettle("home-translate-scroller")
        let route = try XCTUnwrap(navigation.activeRoute)
        let content = try node("content")
        let bottomBand = route.surface.safeAreaInsets.bottom
        XCTAssertNil(route.collapseScroll)
        XCTAssertTrue(route.edgeScroll === content, "laid-out contact keeps bottom-edge registration under a vertical translate (rule 4)")
        XCTAssertEqual(box(try XCTUnwrap(content.scrollView)).maxY, box(route.surface).maxY - 40, accuracy: 0.5,
                       "reached scroller is translated 40 pt above the route foot")
        XCTAssertEqual(try XCTUnwrap(content.scrollView).adjustedContentInset.bottom, max(0, bottomBand - 40), accuracy: 0.5,
                       "D14 inset reflects visual overlap at -40 pt translate")
        try assertMatchesFreshBuild("content")

        // Direct `applyPresentOnly` path: moving translateY updates D14 insets without triggering navigation sync.
        let fastRoute = try XCTUnwrap(navigation.activeRoute)
        let fastContent = try node("content")
        let fastSv = try XCTUnwrap(fastContent.scrollView)
        let syncsBeforeFast = navigation.syncCalls
        session.presenter.apply(wireBatch([["op": "present", "id": fastContent.id, "property": "translate", "x": 0.0, "y": -20.0]]))
        XCTAssertEqual(navigation.syncCalls, syncsBeforeFast, "pure .present batch takes applyPresentOnly fast path")
        XCTAssertEqual(fastSv.adjustedContentInset.bottom, max(0, bottomBand - 20), accuracy: 0.5,
                       "applyPresentOnly updates D14 bottom inset at -20 pt")
        session.presenter.apply(wireBatch([["op": "present", "id": fastContent.id, "property": "translate", "x": 0.0, "y": 0.0]]))
        try settle(route: "home")
        XCTAssertTrue(fastRoute.edgeScroll === fastContent)
        XCTAssertEqual(box(fastSv).maxY, box(fastRoute.surface).maxY, accuracy: 0.5, "zero translate aligns reached scroller with route foot")
        XCTAssertEqual(fastSv.adjustedContentInset.bottom, bottomBand, accuracy: 0.5, "applyPresentOnly restores full D14 bottom inset at 0")
        session.presenter.apply(wireBatch([["op": "present", "id": fastContent.id, "property": "translate", "x": 0.0, "y": -40.0]]))
        try settle(route: "home")
        XCTAssertEqual(fastSv.adjustedContentInset.bottom, max(0, bottomBand - 40), accuracy: 0.5,
                       "applyPresentOnly reduces D14 bottom inset again at -40 pt")

        // Live runtime transition ticks (`-40 -> 0`, then reverse `0 -> -40`).
        let t0 = session.now()
        session.clock = t0
        defer { session.clock = nil }
        try press("toggle-shift-scroller")
        try settle(route: "home")

        session.clock = t0 + 40
        session.apply(session.runtime.tick(now: t0 + 40))
        XCTAssertLessThan(fastContent.translatePx.y, -1, "mid-transition tick keeps vertical translate")

        session.clock = t0 + 80
        session.apply(session.runtime.tick(now: t0 + 80))
        XCTAssertLessThan(fastContent.translatePx.y, -1)

        // Final tick reaches zero translate: D14 bottom inset matches fresh build.
        session.clock = t0 + 160
        session.apply(session.runtime.tick(now: t0 + 160))
        session.clock = nil
        try settle(route: "home")
        XCTAssertEqual(fastContent.translatePx.y, 0, accuracy: 0.01)
        XCTAssertEqual(fastSv.adjustedContentInset.bottom, bottomBand, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true)

        // Reverse transition (`0 -> -40 pt`) updates D14 bottom inset and matches fresh build.
        let t1 = session.now()
        session.clock = t1
        try press("toggle-shift-scroller")
        try settle(route: "home")
        session.clock = t1 + 40
        session.apply(session.runtime.tick(now: t1 + 40))
        try settle(route: "home")
        session.clock = t1 + 80
        session.apply(session.runtime.tick(now: t1 + 80))
        session.clock = t1 + 160
        session.apply(session.runtime.tick(now: t1 + 160))
        session.clock = nil
        try settle(route: "home")
        XCTAssertEqual(try XCTUnwrap(try node("content").scrollView).adjustedContentInset.bottom, max(0, bottomBand - 40), accuracy: 0.5)
        try assertMatchesFreshBuild("content")

        // 2. Wrapper column around a replacement flex scroller transitioning translate `-40 -> 0`:
        // D13 stops reach at the translated wrapper's padding edge while rule 4 keeps bottom registration.
        try pressAndSettle("home-translate-wrapper")
        let wrapRoute = try XCTUnwrap(navigation.activeRoute)
        let wrapNode = try node("translate-wrap")
        let wrapContent = try node("content")
        XCTAssertTrue(wrapRoute.edgeScroll === wrapContent)
        let wrapSyncs = navigation.syncCalls
        session.presenter.apply(wireBatch([["op": "present", "id": wrapNode.id, "property": "translate", "x": 0.0, "y": -20.0]]))
        XCTAssertEqual(navigation.syncCalls, wrapSyncs, "wrapper pure .present batch takes applyPresentOnly fast path")
        session.presenter.apply(wireBatch([["op": "present", "id": wrapNode.id, "property": "translate", "x": 0.0, "y": 0.0]]))
        try settle(route: "home")
        XCTAssertEqual(try XCTUnwrap(wrapContent.scrollView).adjustedContentInset.bottom, 0, accuracy: 0.5)
        session.presenter.apply(wireBatch([["op": "present", "id": wrapNode.id, "property": "translate", "x": 0.0, "y": -40.0]]))
        try settle(route: "home")

        let t2 = session.now()
        session.clock = t2
        try press("toggle-shift-wrap")
        try settle(route: "home")
        session.clock = t2 + 60
        session.apply(session.runtime.tick(now: t2 + 60))
        session.clock = t2 + 160
        session.apply(session.runtime.tick(now: t2 + 160))
        session.clock = nil
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 3. Unpadded collapseScroll (no button above) returning translate `-40 -> 0` restores bottom inset.
        try pressAndSettle("toggle-button")
        try pressAndSettle("home-translate-scroller")
        let topRoute = try XCTUnwrap(navigation.activeRoute)
        let topContent = try node("content")
        XCTAssertTrue(topRoute.edgeScroll === topContent)
        let tTop = session.now()
        session.clock = tTop
        try press("toggle-shift-scroller")
        try settle(route: "home")
        session.clock = tTop + 160
        session.apply(session.runtime.tick(now: tTop + 160))
        session.clock = nil
        try settle(route: "home")
        XCTAssertEqual(try XCTUnwrap(topContent.scrollView).adjustedContentInset.bottom, bottomBand, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true)

        // 4. A horizontal-only translateX on a fixed-height scroller off the bottom edge leaves it alone
        // on either live ticks or `applyPresentOnly`.
        try pressAndSettle("home-fixed-slide-x")
        let fixedRoute = try XCTUnwrap(navigation.activeRoute)
        let fixedContent = try node("content")
        let fixedScroll = try XCTUnwrap(fixedContent.scrollView)
        XCTAssertTrue(fixedRoute.edgeScroll === fixedContent)
        XCTAssertEqual(fixedContent.reach.bottom, 0, accuracy: 0.5)
        XCTAssertEqual(fixedScroll.adjustedContentInset.bottom, 0, accuracy: 0.5)
        let fixedSyncs = navigation.syncCalls
        session.presenter.apply(wireBatch([["op": "present", "id": fixedContent.id, "property": "translate", "x": 20.0, "y": 0.0]]))
        XCTAssertEqual(navigation.syncCalls, fixedSyncs)
        let t3 = session.now()
        session.clock = t3
        try press("toggle-slide-fixed-x")
        try settle(route: "home")
        session.clock = t3 + 40
        session.apply(session.runtime.tick(now: t3 + 40))
        session.clock = t3 + 80
        session.apply(session.runtime.tick(now: t3 + 80))
        session.clock = t3 + 160
        session.apply(session.runtime.tick(now: t3 + 160))
        session.clock = nil
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: false)
    }

    /// Shrinking the 20 pt flat-leaf sibling to zero during a reentrant navigation sync settles
    /// at the fresh-build geometry under the tab bar.
    func testAReentrantSyncKeepsAFlatLeafSiblingsShrink() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost
        let nav = try XCTUnwrap(navigation.primaryNavigation)

        try pressAndSettle("home-flat-beside")
        let row = try node("beside-row")
        let leafIDs = try XCTUnwrap(session.presenter.flats.children(of: row.id))
        XCTAssertTrue(leafIDs.contains { session.presenter.flats.leaves[$0] != nil }, "20 pt sibling is a FlatLeaf")
        let route = try XCTUnwrap(navigation.activeRoute)
        let content = try node("content")
        XCTAssertTrue(route.edgeScroll === content)

        let shrinkID = try node("toggle-flat-shrink").id
        let probe = NavigationLayoutProbe(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        nav.view.addSubview(probe)
        defer { probe.removeFromSuperview() }
        var ranReentrant = false
        probe.run = {
            XCTAssertTrue(navigation.syncing, "layout callback runs reentrantly inside navigation sync")
            ranReentrant = true
            session.presenter.press(shrinkID)
        }
        probe.setNeedsLayout()
        nav.view.setNeedsLayout()

        navigation.resync()
        XCTAssertTrue(ranReentrant, "reentrant layout callback executed during sync")
        try settle(route: "home")
        XCTAssertTrue(route.edgeScroll === content, "a flat-leaf shrink in a reentrant sync keeps the scroller on the bottom edge")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    /// Authored mutations committed inside a resize response (`Host::resize_rounds`), removing
    /// or shrinking a 20 pt sibling, settle at the fresh-build geometry, and a resize handler that
    /// updates prose on every height change beside a permanent sibling settles.
    func testResizeHandlerMutationsMatchFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost

        // 1. Row `resize` handler removes the 20 pt sibling when height shrinks.
        try pressAndSettle("reset-resize")
        try pressAndSettle("home-resize-remove-beside")
        let removeRoute = try XCTUnwrap(navigation.activeRoute)
        let removeContent = try node("content")
        XCTAssertTrue(removeRoute.edgeScroll === removeContent)
        try assertMatchesFreshBuild("content", underBar: true)

        // 2. Row `resize` handler shrinks the 20 pt sibling's height 20 -> 0.
        try pressAndSettle("home-loading")
        try pressAndSettle("reset-resize")
        try pressAndSettle("home-resize-shrink-beside")
        let shrinkRoute = try XCTUnwrap(navigation.activeRoute)
        let shrinkContent = try node("content")
        XCTAssertTrue(shrinkRoute.edgeScroll === shrinkContent)
        try assertMatchesFreshBuild("content", underBar: true)

        // 3. Row `resize` handler updates text on every height change beside a permanent 20 pt sibling:
        // must settle within the 8-pass bound and match a fresh build.
        try pressAndSettle("home-loading")
        try pressAndSettle("reset-resize")
        try pressAndSettle("home-resize-observe-beside")
        let observeRoute = try XCTUnwrap(navigation.activeRoute)
        XCTAssertTrue(observeRoute.edgeScroll === (try node("content")))
        try assertMatchesFreshBuild("content", underBar: true)

        // 4. Increasing `additionalSafeAreaInsets.top` fires the row's `resize` handler to shrink the
        // 20 pt sibling to zero; the mounted scroller keeps its bottom reach and matches fresh build.
        try pressAndSettle("home-loading")
        try pressAndSettle("reset-resize")
        try pressAndSettle("home-resize-settled-shrink-beside")
        let settledRoute = try XCTUnwrap(navigation.activeRoute)
        let settledContent = try node("content")
        XCTAssertTrue(settledRoute.edgeScroll === settledContent)
        settledRoute.additionalSafeAreaInsets.top += 50
        settledRoute.view.setNeedsLayout()
        settledRoute.view.layoutIfNeeded()
        try settle(route: "home")
        try assertCoversSettled("settled additionalSafeAreaInsets.top resize shrink")
        let mountedAfterTop = try capture("content")
        XCTAssertTrue(mountedAfterTop.edgeOwned)
        XCTAssertEqual(try XCTUnwrap(mountedAfterTop.scrollBox).maxY, box(settledRoute.surface).maxY, accuracy: 0.5)
        try rebuild(route: "home")
        let freshAfterTopRoute = try XCTUnwrap(navigation.activeRoute)
        freshAfterTopRoute.additionalSafeAreaInsets.top += 50
        freshAfterTopRoute.view.setNeedsLayout()
        freshAfterTopRoute.view.layoutIfNeeded()
        try settle(route: "home")
        let freshAfterTop = try capture("content")
        XCTAssertEqual(mountedAfterTop.nodeBox.height, freshAfterTop.nodeBox.height, accuracy: 0.5)
        XCTAssertEqual(try XCTUnwrap(mountedAfterTop.scrollBox).maxY, try XCTUnwrap(freshAfterTop.scrollBox).maxY, accuracy: 0.5)
        XCTAssertEqual(mountedAfterTop.scrollInsets?.bottom ?? 0, freshAfterTop.scrollInsets?.bottom ?? 0, accuracy: 0.5)
        freshAfterTopRoute.additionalSafeAreaInsets.top = 0
        freshAfterTopRoute.view.setNeedsLayout()
        freshAfterTopRoute.view.layoutIfNeeded()
        try settle(route: "home")

        // 5. Two 20 pt siblings removed one per resize round by the row's `resize` handler settle cleanly.
        try pressAndSettle("home-loading")
        try pressAndSettle("reset-resize")
        try pressAndSettle("home-resize-remove-two-beside")
        let twoRoute = try XCTUnwrap(navigation.activeRoute)
        let twoContent = try node("content")
        XCTAssertTrue(twoRoute.edgeScroll === twoContent)
        try assertMatchesFreshBuild("content", underBar: true)
    }

    /// Height-dependent vertical transforms (`scale`, `translate`, `rotate`, nested wrappers, and
    /// 200 tiny scale ticks) stop reach at the transformed wrapper (LLP 1123 D13), keep laid-out
    /// registration (rule 4), and update D14 insets through `applyPresentOnly` and live runtime
    /// ticks so every settled state matches a fresh build.
    func testHeightDependentVerticalTransformsMatchFreshBuild() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost

        // 1. Flex wrapper with `scale="1 0.5"` and `translateY` animating 300 -> 0.25 * contentH.
        try pressAndSettle("home-scale-translate-wrapper")
        let route = try XCTUnwrap(navigation.activeRoute)
        let wrap = try node("scale-wrap")
        let content = try node("content")
        let sv = try XCTUnwrap(content.scrollView)
        let bottomBand = route.surface.safeAreaInsets.bottom
        let laidWrapMinY = route.node.convert(ControlBars.laid(wrap), from: wrap.superview).minY
        let contentWrapH = route.node.bounds.maxY - laidWrapMinY
        let targetQuarter = Int(round(contentWrapH))
        let targetY = CGFloat(targetQuarter) / 4.0
        session.presenter.onInput?(try node("scale-target").id, "\(targetQuarter)")
        try settle(route: "home")
        XCTAssertTrue(route.edgeScroll === content)
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand / 0.5, accuracy: 0.5,
                       "at translateY=300 and scaleY=0.5, overlap with the bottom band scales into scroller coordinates")

        // A horizontal-only translateX on the scaled wrapper leaves the bottom inset alone in applyPresentOnly.
        let syncsBeforeX = navigation.syncCalls
        session.presenter.apply(wireBatch([["op": "present", "id": wrap.id, "property": "translate", "x": 20.0, "y": 300.0]]))
        XCTAssertEqual(navigation.syncCalls, syncsBeforeX, "pure .present takes applyPresentOnly fast path")
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand / 0.5, accuracy: 0.5)
        session.presenter.apply(wireBatch([["op": "present", "id": wrap.id, "property": "translate", "x": 0.0, "y": 300.0]]))

        // Direct `applyPresentOnly`: moving translateY to `targetY` clears the bottom band (`0`); back to 300 restores `bottomBand / 0.5`.
        session.presenter.apply(wireBatch([["op": "present", "id": wrap.id, "property": "translate", "x": 0.0, "y": Double(targetY)]]))
        try settle(route: "home")
        XCTAssertEqual(sv.adjustedContentInset.bottom, 0, accuracy: 0.5, "applyPresentOnly moving scaled wrapper clear of band drops bottom inset")
        session.presenter.apply(wireBatch([["op": "present", "id": wrap.id, "property": "translate", "x": 0.0, "y": 300.0]]))
        try settle(route: "home")
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand / 0.5, accuracy: 0.5, "applyPresentOnly moving scaled wrapper back into band restores bottom inset")

        // A horizontal-only runtime transition on the scaled wrapper leaves the bottom inset alone.
        var clock = session.now()
        session.clock = clock
        defer { session.clock = nil }
        try press("toggle-scale-slide-x")
        try settle(route: "home")
        clock += 60
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        clock += 100
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand / 0.5, accuracy: 0.5)

        // Live runtime transition `300 -> targetY` clears the bottom band and matches fresh build.
        clock += 10
        session.clock = clock
        try press("toggle-scale-shift")
        try settle(route: "home")
        clock += 60
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        clock += 100
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        XCTAssertEqual(sv.adjustedContentInset.bottom, 0, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // Reverse transition `targetY -> 300` re-enters the bottom band and matches fresh build.
        clock = max(clock + 10, session.now())
        session.clock = clock
        try press("toggle-scale-shift")
        try settle(route: "home")
        clock += 160
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        XCTAssertEqual(try XCTUnwrap(try node("content").scrollView).adjustedContentInset.bottom, bottomBand / 0.5, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 2. `scale` animating `0.8 -> 0.5` with `translateY = targetY` updates D14 bottom inset `bottomBand/0.8 -> 0`.
        try pressAndSettle("home-scale-animate-wrapper")
        let scaleContent = try node("content")
        let scaleSv = try XCTUnwrap(scaleContent.scrollView)
        XCTAssertEqual(scaleSv.adjustedContentInset.bottom, bottomBand / 0.8, accuracy: 0.5)
        clock = max(clock + 10, session.now())
        session.clock = clock
        try press("toggle-scale-y-wide")
        try settle(route: "home")
        clock += 160
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        XCTAssertEqual(scaleSv.adjustedContentInset.bottom, 0, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 3. `rotate` animating `45deg -> 0deg` on `scale="1 0.5"` wrapper with `translateY = targetY`.
        try pressAndSettle("home-scale-rotate-wrapper")
        try assertMatchesFreshBuild("content")
        let rotSv = try XCTUnwrap(try node("content").scrollView)
        clock = max(clock + 10, session.now())
        session.clock = clock
        try press("toggle-scale-rotate")
        try settle(route: "home")
        clock += 60
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        clock += 100
        session.clock = clock
        session.apply(session.runtime.tick(now: clock))
        try settle(route: "home")
        XCTAssertEqual(rotSv.adjustedContentInset.bottom, 0, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 4. Nested spine: outer wrapper has fixed `scale="1 0.5"` + `translateY = targetY`,
        // inner wrapper animates `translateY: -40 -> 0` through `applyPresentOnly` and live ticks.
        session.clock = nil
        try pressAndSettle("home-scale-nested-wrapper")
        let nestRoute = try XCTUnwrap(navigation.activeRoute)
        let nestInner = try node("scale-inner")
        let nestContent = try node("content")
        let nestSafeEdge = box(nestRoute.surface).maxY - nestRoute.surface.safeAreaInsets.bottom
        session.presenter.apply(wireBatch([["op": "present", "id": nestInner.id, "property": "translate", "x": 0.0, "y": -20.0]]))
        session.presenter.apply(wireBatch([["op": "present", "id": nestInner.id, "property": "translate", "x": 0.0, "y": 0.0]]))
        try settle(route: "home")
        XCTAssertEqual(box(nestContent).maxY, nestSafeEdge, accuracy: 0.5)
        XCTAssertEqual(try XCTUnwrap(nestContent.scrollView).adjustedContentInset.bottom, 0, accuracy: 0.5)
        session.presenter.apply(wireBatch([["op": "present", "id": nestInner.id, "property": "translate", "x": 0.0, "y": -40.0]]))
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 5. 200 tiny scaleY ticks in `applyPresentOnly` (`0.600 -> 0.500` across the safe edge, and
        // `0.499 -> 0.500`) plus 200 live 1 ms runtime ticks keep D14 insets exact and match fresh build.
        try pressAndSettle("toggle-scale-y-wide") // reset `scaleYWide` back to true (`0.499`)
        try pressAndSettle("home-scale-tiny-wrapper")
        let tinyWrap = try node("scale-wrap")
        let tinySv = try XCTUnwrap(try node("content").scrollView)
        XCTAssertEqual(tinyWrap.scale.y, 0.499, accuracy: 0.0001)

        // A horizontal-only scaleX change on the scaled wrapper leaves the bottom inset alone.
        let exactScaleY = Double(tinyWrap.scale.y)
        session.presenter.apply(wireBatch([["op": "present", "id": tinyWrap.id, "property": "scale", "x": 0.9, "y": exactScaleY]]))
        session.presenter.apply(wireBatch([["op": "present", "id": tinyWrap.id, "property": "scale", "x": 1.0, "y": exactScaleY]]))

        // 200 tiny steps from 0.600 down to 0.500 cross out of the bottom band and clear the inset to 0.
        session.presenter.apply(wireBatch([["op": "present", "id": tinyWrap.id, "property": "scale", "x": 1.0, "y": 0.600]]))
        if bottomBand > 1 {
            XCTAssertGreaterThan(tinySv.adjustedContentInset.bottom, 0.5, "scaleY=0.600 overlaps the bottom band")
        }
        for step in 1...200 {
            let sy = 0.600 - Double(step) * (0.100 / 200.0)
            session.presenter.apply(wireBatch([["op": "present", "id": tinyWrap.id, "property": "scale", "x": 1.0, "y": sy]]))
        }
        try settle(route: "home")
        XCTAssertEqual(tinySv.adjustedContentInset.bottom, 0, accuracy: 0.5, "200 tiny scaleY ticks clear D14 bottom inset at 0.500")

        // Reset via `applyPresentOnly` to 0.499, then run 200 live 1 ms runtime ticks (`0.499 -> 0.500`).
        session.presenter.apply(wireBatch([["op": "present", "id": tinyWrap.id, "property": "scale", "x": 1.0, "y": 0.499]]))
        try settle(route: "home")
        clock = max(clock + 10, session.now())
        session.clock = clock
        try press("toggle-scale-y-wide")
        try settle(route: "home")
        for _ in 1...200 {
            clock += 1
            session.clock = clock
            session.apply(session.runtime.tick(now: clock))
        }
        session.clock = nil
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)
    }

    /// Releasing or cancelling a press (`-exact-press-scale < 1`) restores the transform through
    /// `applyTransform`, with no `.present` op, updating D14 insets on immediate and deferred
    /// releases and matching a fresh build across a scroller swap while pressed.
    func testReleasingAPressedWrapperGivesItsScrollerTheBottomEdge() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a floating tab bar and safe area require a hosted window scene")
        }
        let (session, _) = try fixture(scene)
        let navigation = session.presenter.navigationHost

        // 1. Pressable wrapper (`-exact-press-scale=0.95`): D13 stops reach at the wrapper, while
        // rule 4 keeps bottom registration across a swap while held and immediate/deferred release.
        try pressAndSettle("home-press-wrap-swap")
        let route = try XCTUnwrap(navigation.activeRoute)
        let pressWrap = try node("press-wrap")
        let loading = try node("content")
        XCTAssertTrue(route.edgeScroll === loading)

        pressWrap.pressed = true
        XCTAssertEqual(pressWrap.transform.d, 0.95, accuracy: 0.001, "held press scales wrapper below 1")
        try pressAndSettle("toggle-press-swap")
        let loaded = try node("content")
        XCTAssertFalse(loaded === loading, "loading scroller replaced by loaded scroller")
        XCTAssertTrue(route.edgeScroll === loaded, "rule 4 keeps bottom registration while wrapper is pressed")

        pressWrap.pressed = false
        waitFor("press release settled") { pressWrap.press.to == 1 && pressWrap.transform == .identity }
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // Deferred quick-tap release (`releaseWhenSeen` when released within `PressFeedback.unseen`).
        let pressWrap2 = try node("press-wrap")
        pressWrap2.pressed = true
        try pressAndSettle("toggle-press-swap")
        pressWrap2.press.start = CACurrentMediaTime()
        pressWrap2.pressed = false
        waitFor("deferred press release settled") { pressWrap2.press.to == 1 && pressWrap2.transform == .identity }
        try settle(route: "home")
        try assertMatchesFreshBuild("content", underBar: true, reachesFoot: false)

        // 2. Pressable scroller (`-exact-press-scale=0.95` on the scroller itself): reaches the foot,
        // press reduces visual overlap and D14 bottom inset, and immediate + deferred release restore it.
        try pressAndSettle("home-press-scroller")
        let pressRoute = try XCTUnwrap(navigation.activeRoute)
        let bottomBand = pressRoute.surface.safeAreaInsets.bottom
        let scroller = try node("content")
        let sv = try XCTUnwrap(scroller.scrollView)
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand, accuracy: 0.5)

        scroller.pressed = true
        XCTAssertEqual(scroller.transform.d, 0.95, accuracy: 0.001)
        if bottomBand > 10 {
            XCTAssertLessThan(sv.adjustedContentInset.bottom, bottomBand - 5,
                              "pressing a reaching scroller updates D14 bottom inset for reduced band overlap")
        }
        scroller.pressed = false
        waitFor("scroller press release settled") { scroller.press.to == 1 && scroller.transform == .identity }
        try settle(route: "home")
        XCTAssertEqual(sv.adjustedContentInset.bottom, bottomBand, accuracy: 0.5,
                       "cancelling press restores D14 bottom inset without a .present op")
        try assertMatchesFreshBuild("content", underBar: true)

        let scroller2 = try node("content")
        let sv2 = try XCTUnwrap(scroller2.scrollView)
        scroller2.pressed = true
        if bottomBand > 10 {
            XCTAssertLessThan(sv2.adjustedContentInset.bottom, bottomBand - 5)
        }
        scroller2.press.start = CACurrentMediaTime()
        scroller2.pressed = false
        waitFor("scroller deferred press release settled") { scroller2.press.to == 1 && scroller2.transform == .identity }
        try settle(route: "home")
        XCTAssertEqual(sv2.adjustedContentInset.bottom, bottomBand, accuracy: 0.5,
                       "deferred quick-tap release restores D14 bottom inset")
        try assertMatchesFreshBuild("content", underBar: true)
    }

    /// On an iPhone Duo's unfolded display (regular width), swapped scrollers, overflowing title
    /// scrollers, partway fixed heights, and transformed scrollers match a fresh build.
    func testSwappedScrollersMatchFreshBuildOnUnfoldedDisplay() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "a tab bar and safe area require a hosted window scene")
        }
        let traits = scene.traitCollection
        guard UIDevice.current.userInterfaceIdiom == .phone,
              traits.horizontalSizeClass == .regular,
              traits.verticalSizeClass == .regular else {
            throw missing("hinge", "the scene must be the unfolded display's")
        }
        let (session, _) = try fixture(scene)

        // Replacement scroll and virtualized list.
        try pressAndSettle("load")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("home-loading")
        try pressAndSettle("home-list-diff")
        try assertMatchesFreshBuild("content", underBar: true)

        // Footer add/remove and button above.
        try pressAndSettle("home-scroll")
        try pressAndSettle("toggle-footer")
        try assertMatchesFreshBuild("content", underBar: false)
        try pressAndSettle("toggle-footer")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-button")
        try pressAndSettle("above-button")
        try assertMatchesFreshBuild("content", underBar: true)
        try pressAndSettle("toggle-button")

        // Overflowing title scroller with footer (scrollTop 0 preserved across rebuild).
        try pressAndSettle("toggle-header")
        try pressAndSettle("toggle-footer")
        try pressAndSettle("home-overflow-footer")
        try assertMatchesFreshBuild("content")
        try pressAndSettle("toggle-footer")
        try pressAndSettle("toggle-header")

        // Partway fixed height clears safe area at end.
        try pressAndSettle("home-fixed-partway")
        try assertMatchesFreshBuild("content", underBar: true)

        // Translate transition on scroller updates D14 bottom inset on unfolded display.
        try pressAndSettle("home-translate-scroller")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let bottomBand = route.surface.safeAreaInsets.bottom
        let t0 = session.now()
        session.clock = t0
        defer { session.clock = nil }
        try press("toggle-shift-scroller")
        try settle(route: "home")
        session.clock = t0 + 160
        session.apply(session.runtime.tick(now: t0 + 160))
        session.clock = nil
        try settle(route: "home")
        XCTAssertEqual(try XCTUnwrap(try node("content").scrollView).adjustedContentInset.bottom, bottomBand, accuracy: 0.5)
        try assertMatchesFreshBuild("content", underBar: true)
    }
}

private final class SwapFrameTicker: NSObject {
    private let body: () -> Void
    init(_ body: @escaping () -> Void) { self.body = body }
    @objc func tick() { body() }
}
#endif
