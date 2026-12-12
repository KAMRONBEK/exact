#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// What UIKit's own tab bar does under `tabBarMinimizeBehavior = .onScrollDown`, with no Exact in it: a tab bar
/// controller, a navigation controller and a route holding a scroll view. UIKit observes `contentScrollView(for: .bottom)`
/// or, when nil, walks `subviews.first` recursively: so a finger's scroll down minimizes the bar when the scroll view
/// fills the route and is registered on both edges, when it lies away from both edges as the sole subview (`subviews[0]`),
/// and when a sibling precedes it in `subviews` and the route registers it on `.bottom` (which keeps `adjustedContentInset`
/// zero and a large title uncollapsed); when a sibling precedes it with nothing registered, UIKit's heuristic misses it
/// and the bar stays whole. The bar's frame and the route's bottom safe area stay as they were; a scroll written in code
/// minimizes nothing.
final class UIKitTabMinimizeFactsIOSTests: XCTestCase {
    private var window: UIWindow?

    @available(iOS 26.0, *)
    func testAFingersScrollMinimizesTheTabBarWhetherOrNotItsScrollViewIsRegistered() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit minimizes a tab bar in a scene's window") }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "UIKit minimizes a tab bar under a finger's scroll")
        }
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        enum Case {
            case registeredFilling
            case soleSubviewMiddle
            case afterSiblingUnregistered
            case afterSiblingRegisteredBottom
        }
        for shape in [Case.registeredFilling, .soleSubviewMiddle, .afterSiblingUnregistered, .afterSiblingRegisteredBottom] {
            let route = UIViewController()
            route.title = "Route"
            route.view.backgroundColor = .systemBackground
            let nav = UINavigationController(rootViewController: route)
            let tabs = UITabBarController()
            tabs.tabs = [UITab(title: "One", image: UIImage(systemName: "bookmark"), identifier: "one") { _ in nav },
                         UITab(title: "Two", image: UIImage(systemName: "bookmark"), identifier: "two") { _ in UIViewController() }]
            tabs.tabBarMinimizeBehavior = .onScrollDown
            let window = UIWindow(windowScene: scene)
            window.frame = scene.coordinateSpace.bounds
            window.rootViewController = tabs
            window.makeKeyAndVisible()
            self.window = window
            window.layoutIfNeeded()
            if tabs.traitCollection.placesVerticalBar {
                window.isHidden = true
                throw XCTSkip("the fact is a bottom tab bar's; the iPhone Duo places its tabs in a vertical bar")
            }
            let scroll = UIScrollView()
            scroll.contentSize = CGSize(width: 100, height: 4000)
            let bounds = route.view.bounds
            scroll.frame = shape == .registeredFilling ? bounds : CGRect(x: 0, y: 250, width: bounds.width, height: 300)
            if shape == .afterSiblingUnregistered || shape == .afterSiblingRegisteredBottom {
                route.view.addSubview(UIView(frame: CGRect(x: 0, y: 120, width: bounds.width, height: 120)))
            }
            route.view.addSubview(scroll)
            if shape == .registeredFilling { route.setContentScrollView(scroll, for: [.top, .bottom]) }
            if shape == .afterSiblingRegisteredBottom { route.setContentScrollView(scroll, for: .bottom) }
            let what = switch shape {
            case .registeredFilling: "registered on both edges"
            case .soleSubviewMiddle: "away from the edges as sole subview, none registered"
            case .afterSiblingUnregistered: "away from the edges after a sibling, none registered"
            case .afterSiblingRegisteredBottom: "away from the edges after a sibling, registered on bottom"
            }
            touch.waitForWindow(window)
            let bar = tabs.tabBar.frame, bottom = route.view.safeAreaInsets.bottom
            XCTAssertEqual(tabBarMinimized(tabs.tabBar), false, what)
            // A scroll written in code minimizes nothing
            let start = scroll.contentOffset
            scroll.setContentOffset(CGPoint(x: start.x, y: start.y + 600), animated: false)
            RunLoop.main.run(until: Date().addingTimeInterval(0.8))
            XCTAssertEqual(tabBarMinimized(tabs.tabBar), false, "\(what): a scroll written in code")
            scroll.setContentOffset(start, animated: false)
            try touch.drag(in: window, fromY: 520, toY: 280)
            if shape == .afterSiblingUnregistered {
                RunLoop.main.run(until: Date().addingTimeInterval(1.0))
                XCTAssertGreaterThan(scroll.contentOffset.y + scroll.adjustedContentInset.top, 100, what)
                XCTAssertEqual(tabBarMinimized(tabs.tabBar), false, "\(what): UIKit's heuristic misses a scroll view after a sibling")
            } else {
                waitFor("\(what): a finger's scroll down minimizes the bar", cap: 5) { tabBarMinimized(tabs.tabBar) == true }
                if shape == .afterSiblingRegisteredBottom {
                    XCTAssertEqual(scroll.adjustedContentInset, .zero, "\(what): bottom registration adds no inset away from the bar")
                }
            }
            XCTAssertEqual(tabs.tabBar.frame, bar, "\(what): the bar's frame stays")
            XCTAssertEqual(route.view.safeAreaInsets.bottom, bottom, "\(what): the route's bottom safe area stays")
            window.isHidden = true
            window.rootViewController = nil
            window.windowScene = nil
        }
    }
}

/// Whether `bar` is minimized, as UIKit shows it on iOS 26 and later: it hides the platter that holds its items. Nil
/// where the bar has no such platter.
func tabBarMinimized(_ bar: UITabBar) -> Bool? {
    bar.subviews.first { String(describing: type(of: $0)) == "_UITabBarItemPlatterView" }?.isHidden
}

extension TouchRunner {
    /// A finger's drag along the middle of `window` from `fromY` to `toY`, at 600 points a second.
    func drag(in window: UIWindow, fromY: CGFloat, toY: CGFloat) throws {
        var request = try TouchRunner.aim(CGPoint(x: window.bounds.midX, y: fromY), in: window)
        let end = try TouchRunner.aim(CGPoint(x: window.bounds.midX, y: toY), in: window)
        request.merge(["op": "drag", "to": end["point"]!, "screenTo": end["screen"]!, "velocity": 600, "press": 0.05, "hold": 0.1]) { _, new in new }
        XCTAssertEqual(try ask(request)["done"] as? Bool, true)
    }
}
#endif
