#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

extension NavigationTabsIOSTests {
    /// `tabBarMinimizeBehavior` (iOS 26) for both a route whose scroller lies away from its top and bottom edges and
    /// one whose scroller fills the route: the middle scroller registers on the bottom edge alone (leaving `.top` nil
    /// so a large title does not collapse, with no vertical reach or content inset), and the filling scroller registers
    /// on both edges (LLP 1123, the insets model's rule 4). A finger's scroll down minimizes the bottom tab bar on
    /// both routes, and the bar's frame and the route's bottom safe area stay.
    func testAMinimizeBehaviorFollowsAFingersScrollOnMiddleAndFillingRoutes() throws {
        guard #available(iOS 26.0, *) else { throw XCTSkip("tabBarMinimizeBehavior is iOS 26") }
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit minimizes a tab bar in a scene's window") }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "UIKit minimizes a tab bar under a finger's scroll")
        }
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        let session = try fixture("tabs-middle-scroll", wholeScreen: true, plan: "EXACT_TABS_MIDDLE_SCROLL_PLAN")
        let host = session.presenter.navigationHost
        let tabs = try XCTUnwrap(host.tabController)
        tabs.tabBarMinimizeBehavior = .onScrollDown
        let window = try XCTUnwrap(session.view?.window)
        let route = try XCTUnwrap((tabs.selectedViewController as? UINavigationController)?.topViewController)
        let middle = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "middle" })
        let scroll = try XCTUnwrap(middle.scrollView)
        waitFor("the route settles with its scroller away from its edges") {
            window.layoutIfNeeded()
            let box = scroll.convert(scroll.bounds, to: route.view)
            return box.height > 200 && box.minY > route.view.safeAreaInsets.top + 50
                && box.maxY < route.view.bounds.maxY - route.view.safeAreaInsets.bottom - 50
        }
        XCTAssertNil(route.contentScrollView(for: .top), "the middle scroller does not register on the top edge")
        XCTAssertTrue(route.contentScrollView(for: .bottom) === scroll, "the bottom edge falls back to the route's vertical scroller so UIKit's tab bar observes it")
        XCTAssertEqual(middle.reach.top, 0, accuracy: 0.5, "no top reach")
        XCTAssertEqual(middle.reach.bottom, 0, accuracy: 0.5, "no bottom reach")
        XCTAssertEqual(scroll.adjustedContentInset.top, 0, accuracy: 0.5, "no top inset")
        XCTAssertEqual(scroll.adjustedContentInset.bottom, 0, accuracy: 0.5, "no bottom inset")
        if !tabs.traitCollection.placesVerticalBar {
            touch.waitForWindow(window)
            let bar = tabs.tabBar.frame, bottom = route.view.safeAreaInsets.bottom
            XCTAssertEqual(tabBarMinimized(tabs.tabBar), false)
            let box = scroll.convert(scroll.bounds, to: window)
            try touch.drag(in: window, fromY: box.maxY - 30, toY: box.minY + 30)
            waitFor("a finger's scroll down minimizes the bar on the middle route", cap: 5) { tabBarMinimized(tabs.tabBar) == true }
            XCTAssertGreaterThan(scroll.contentOffset.y + scroll.adjustedContentInset.top, 100, "the middle scroller scrolled")
            XCTAssertEqual(tabs.tabBar.frame, bar, "the bar's frame stays")
            XCTAssertEqual(route.view.safeAreaInsets.bottom, bottom, "the route's bottom safe area stays")
        }

        // Switch to tab two, whose scroller fills the route and registers on both edges.
        let tabTwo = try node(session, "tab-two")
        XCTAssertNil(Agent(session: session).tap(["id": Int(tabTwo.id)])["error"])
        waitFor("tab two settles with its filling scroller registered on both edges") {
            window.layoutIfNeeded()
            guard tabs.selectedIndex == 1,
                  let r = (tabs.selectedViewController as? UINavigationController)?.topViewController,
                  let fillNode = session.presenter.views.values.first(where: { $0.props["testId"] == "filling" }),
                  let fillScroll = fillNode.scrollView else { return false }
            return r.contentScrollView(for: .top) === fillScroll && r.contentScrollView(for: .bottom) === fillScroll
                && fillScroll.bounds.height > 200 && fillScroll.contentSize.height > 1000
                && !Agent(session: session).nativeInFlight()
        }
        guard !tabs.traitCollection.placesVerticalBar else {
            throw XCTSkip("the bottom tab bar minimization check runs where tabs sit along the bottom; the iPhone Duo places its tabs in a vertical bar")
        }
        let routeTwo = try XCTUnwrap((tabs.selectedViewController as? UINavigationController)?.topViewController)
        let fillScroll = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "filling" }?.scrollView)
        // Reset minimization cleanly before testing tab two's own drag.
        tabs.tabBarMinimizeBehavior = .never
        waitFor("the bar expands before testing the filling route", cap: 5) { tabBarMinimized(tabs.tabBar) == false }
        tabs.tabBarMinimizeBehavior = .onScrollDown
        let barTwo = tabs.tabBar.frame, bottomTwo = routeTwo.view.safeAreaInsets.bottom
        let fillBox = fillScroll.convert(fillScroll.bounds, to: window)
        try touch.drag(in: window, fromY: min(fillBox.maxY - 30, window.bounds.height - 150), toY: max(fillBox.minY + 30, 150))
        waitFor("a finger's scroll down minimizes the bar on the filling route", cap: 5) { tabBarMinimized(tabs.tabBar) == true }
        XCTAssertGreaterThan(fillScroll.contentOffset.y + fillScroll.adjustedContentInset.top, 100, "the filling scroller scrolled")
        XCTAssertEqual(tabs.tabBar.frame, barTwo, "the bar's frame stays")
        XCTAssertEqual(routeTwo.view.safeAreaInsets.bottom, bottomTwo, "the route's bottom safe area stays")
    }
}
#endif
