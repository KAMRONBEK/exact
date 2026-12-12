#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

extension ContentOwnersIOSTests {
    /// A route whose `navigationScroll` names an arranged pane registers no scroller of its own: the pane is an
    /// owner, and its holder registers its scroller (LLP 1123, the insets model's rule 4). UIKit then does for the
    /// panes what it does in a hand-built arrangement however the scroller is registered
    /// (`UIKitArrangementFactsIOSTests`): each pane's scroller takes the route's band as its inset, the scroll edge
    /// effect shows over the pane that scrolled alone, and the bar keeps its height.
    func testAnArrangedPanesScrollerHasItsOwnEdgeEffectUnderTheRoutesBar() throws {
        guard #available(iOS 27.1, *) else { throw XCTSkip("arrangements require iOS 27.1") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "native arrangements need a window scene") }
        guard let (_, _, first, second, route, _) = try arrangedPeers(in: scene) else { throw missing("hinge", "the scene must show both panes side by side") }
        let navigation = try XCTUnwrap(route.navigationController)
        let settle = { for _ in 0..<4 { self.window?.layoutIfNeeded(); RunLoop.current.run(until: Date().addingTimeInterval(0.1)) } }
        settle()
        XCTAssertNil(route.contentScrollView(for: .top), "the route registers no scroller of a nested owner")
        let scrolls = [try XCTUnwrap(first.scrollView), try XCTUnwrap(second.scrollView)]
        let bar = navigation.navigationBar.frame.height, band = route.view.safeAreaInsets.top
        XCTAssertGreaterThan(band, 0)
        for (scroll, other) in [(scrolls[0], scrolls[1]), (scrolls[1], scrolls[0])] {
            XCTAssertEqual(scroll.adjustedContentInset.top, band, accuracy: 0.5, "a pane's scroller is inset by the route's band")
            XCTAssertEqual(scrollEdgeEffectAlpha(of: scroll) ?? 0, 0, "a pane at its start has no edge effect")
            scroll.setContentOffset(CGPoint(x: 0, y: 300 - band), animated: false)
            settle()
            XCTAssertEqual(scrollEdgeEffectAlpha(of: scroll), 1, "UIKit draws the edge effect over the pane that scrolled")
            XCTAssertEqual(scrollEdgeEffectAlpha(of: other) ?? 0, 0, "and over no other pane")
            XCTAssertEqual(navigation.navigationBar.frame.height, bar, accuracy: 0.5, "the bar keeps its height as a pane scrolls")
            scroll.setContentOffset(CGPoint(x: 0, y: -band), animated: false)
            settle()
            XCTAssertEqual(scrollEdgeEffectAlpha(of: scroll) ?? 0, 0, "the edge effect goes as the pane returns to its start")
        }
    }

    /// A scroller inside an arranged pane is written in the owner view its pane is in (LLP 1123 D14): D14's writer
    /// finds the owner afresh when it writes the scroller again, so the pane's move from its holder back to its
    /// route's view leaves the scroller written there, its terms unchanged.
    func testAScrollerInsideAnArrangedPaneIsWrittenInTheOwnerItsPaneMovesTo() throws {
        guard #available(iOS 27.1, *) else { throw XCTSkip("arrangements require iOS 27.1") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "D14's writer writes in a scene window's controller") }
        let presenter = Presenter()
        let host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.coordinateSpace.bounds
        window.rootViewController = host
        host.view.addSubview(presenter.viewport)
        presenter.viewport.frame = window.bounds
        window.makeKeyAndVisible()
        self.window = window
        let terms = { (keyboard: Double) -> [String: Any] in
            ["reach": [0, 0, 0, 0], "reserved": [NSNull(), NSNull(), NSNull(), NSNull()], "keyboard": [0, 0, keyboard, 0],
             "bandReaches": [true, true, true, true], "container": [true, true, true, true]]
        }
        presenter.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["hatch": "arrangement-test"]],
            ["op": "create", "id": 2, "kind": "view"],
            ["op": "create", "id": 3, "kind": "view"],
            ["op": "create", "id": 4, "kind": "view", "style": ["overflow_y": "auto"]],
            ["op": "children", "id": 2, "ids": [4]],
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 400, "h": 600],
            ["op": "frame", "id": 2, "x": 0, "y": 0, "w": 200, "h": 600],
            ["op": "frame", "id": 4, "x": 0, "y": 0, "w": 200, "h": 600],
            ["op": "scrollTerms", "id": 4, "scrollTerms": terms(0)],
        ]))
        let pane = try XCTUnwrap(presenter.views[2])
        let scroll = try XCTUnwrap(presenter.views[4]?.scrollView as? ScrollView)
        XCTAssertEqual(scroll.rewriteApplied?(), true, "the writer holds the scroller in its first owner")
        let controller = UIArrangementViewController()
        controller.updateArrangement(.split.axes(.horizontal))
        XCTAssertTrue(presenter.arrangements.set(1, controller: controller))
        let holder = try XCTUnwrap(controller.viewController(for: .primary))
        XCTAssertTrue(pane.superview === holder.view)
        // New terms while the pane is in its holder: the writer measures the scroller in the holder's view
        presenter.apply(wireBatch([["op": "scrollTerms", "id": 4, "scrollTerms": terms(10)]]))
        XCTAssertEqual(scroll.rewriteApplied?(), true, "the scroller is written in its pane's holder")
        XCTAssertTrue(presenter.arrangements.set(1, controller: nil))
        XCTAssertFalse(pane.isDescendant(of: holder.view))
        XCTAssertEqual(scroll.rewriteApplied?(), true, "and in the view its pane returned to, its terms unchanged")
    }

    /// An arranged pane that is a virtualized list keeps its place while UIKit hides it: scrolled, hidden by a split
    /// that shows one pane at a phone's width, and shown again, it comes back where it was scrolled.
    func testAHiddenArrangedListComesBackWhereItWasScrolled() throws {
        guard #available(iOS 27.1, *) else { throw XCTSkip("arrangements require iOS 27.1") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "native arrangements need a window scene") }
        guard scene.coordinateSpace.bounds.width < 700 else { throw XCTSkip("a split hides a pane only at a phone's width") }
        let session = try fixture("arranged-list", scene.coordinateSpace.bounds.size, plan: "EXACT_ARRANGED_LIST_PLAN")
        let p = session.presenter
        let root = try node(session, "arrangement"), list = try node(session, "pane-list")
        let controller = UIArrangementViewController()
        controller.updateArrangement(.overlay, animated: false)
        XCTAssertTrue(p.arrangements.set(root.id, controller: controller))
        let entry = try XCTUnwrap(p.arrangements.entries[root.id])
        let holder = try XCTUnwrap(entry.holders.first { $0.node === list })
        let scrollTop = { () -> CGFloat? in list.scrollView.map { $0.contentOffset.y + $0.adjustedContentInset.top } }
        let shown = { () -> Bool in
            self.window?.layoutIfNeeded()
            p.arrangements.sync()
            guard let scroll = list.scrollView else { return false }
            return !entry.isHidden(holder) && scroll.window != nil && scroll.bounds.height > 100 && scroll.contentSize.height > scroll.bounds.height + 700
        }
        until("the list is shown in its holder") { shown() && !Agent(session: session).nativeInFlight() }
        let scroll = try XCTUnwrap(list.scrollView)
        scroll.setContentOffset(CGPoint(x: 0, y: 600 - scroll.adjustedContentInset.top), animated: false)
        until("the list rests scrolled: \(String(describing: scrollTop()))") { shown() && abs((scrollTop() ?? 0) - 600) < 1 && !Agent(session: session).nativeInFlight() }
        controller.updateArrangement(.split.axes(.horizontal), animated: false)
        until("UIKit hides the list and its block goes") {
            self.window?.layoutIfNeeded()
            p.arrangements.sync()
            return entry.isHidden(holder) && p.arrangements.blocks[holder.node.id]?.block == .size(.zero) && p.navigationHost.delivered[holder.node.id] == .whole
        }
        controller.updateArrangement(.overlay, animated: false)
        until("the list is shown again where it was scrolled: \(String(describing: scrollTop()))") { shown() && abs((scrollTop() ?? 0) - 600) < 1 }
    }
}
#endif
