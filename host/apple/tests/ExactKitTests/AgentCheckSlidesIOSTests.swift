#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// `check` on UIKit treats controls clipped past a horizontal scroller's edge
/// as uncovered when scrolling that scroller can bring their middle into view,
/// matching `slides` in `host/web-js/check.js`. Dormant swipe rows, adjusted
/// insets, non-scrolling horizontal clips, and nested scrollers are exercised
/// here.
final class AgentCheckSlidesIOSTests: XCTestCase {
    private var window: UIWindow?
    private var session: ExactSession?

    override func tearDown() {
        session?.destroy(); session = nil
        window?.isHidden = true; window = nil
        super.tearDown()
    }

    private func mount() -> (ExactSession, Presenter) {
        let session = ExactApp.shared.makeSession(label: "agent-check-slides")
        self.session = session
        let p = session.presenter
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 800)
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        self.window = window
        p.viewport.frame = window.bounds
        window.rootViewController?.view.addSubview(p.viewport)
        return (session, p)
    }

    private func control(_ id: Int, in items: [[String: Any]]) -> [String: Any]? {
        items.first { $0["id"] as? Int == id && $0["control"] != nil }
    }

    private func coverBy(_ item: [String: Any]?) -> Int? {
        (item?["cover"] as? [String: Any])?["by"] as? Int
    }

    private func beneathBy(_ item: [String: Any]?) -> Int? {
        (item?["beneath"] as? [String: Any])?["by"] as? Int
    }

    func testAClippedHorizontalScrollerControlBesideAPaneIsNotReportedCovered() throws {
        let (session, p) = mount()
        let scrollX: [String: Any] = ["overflow_x": "scroll", "overflow_y": "hidden"]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "view", "style": scrollX],
            ["op": "create", "id": 3, "kind": "view", "handlers": ["press"], "props": ["testId": "visible-covered"]],
            ["op": "create", "id": 4, "kind": "view", "handlers": ["press"], "props": ["testId": "off-right-reachable"]],
            ["op": "create", "id": 5, "kind": "view", "handlers": ["press"], "props": ["testId": "off-right-beyond"]],
            ["op": "create", "id": 6, "kind": "view", "handlers": ["press"], "props": ["testId": "detail-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "create", "id": 7, "kind": "view", "handlers": ["press"], "props": ["testId": "visible-cover"],
             "style": ["background_color": [240, 240, 240, 255]]],
            ["op": "create", "id": 10, "kind": "view", "style": scrollX, "props": ["scrollLeft": "100"]],
            ["op": "create", "id": 8, "kind": "view", "handlers": ["press"], "props": ["testId": "off-left-reachable"]],
            ["op": "create", "id": 11, "kind": "view", "style": scrollX, "props": ["scrollLeft": "40"]],
            ["op": "create", "id": 12, "kind": "view", "handlers": ["press"], "props": ["testId": "off-left-beyond"]],
            ["op": "create", "id": 9, "kind": "view", "handlers": ["press"], "props": ["testId": "left-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "children", "id": 2, "ids": [3, 4, 5]],
            ["op": "children", "id": 10, "ids": [8]],
            ["op": "children", "id": 11, "ids": [12]],
            ["op": "children", "id": 1, "ids": [2, 6, 7, 10, 11, 9]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 100.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 2, "x": 0.0, "y": 0.0, "w": 320.0, "h": 60.0],
            ["op": "frame", "id": 3, "x": 30.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 4, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 5, "x": 340.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 6, "x": 200.0, "y": 0.0, "w": 200.0, "h": 800.0],
            ["op": "frame", "id": 7, "x": 0.0, "y": 100.0, "w": 100.0, "h": 60.0],
            ["op": "frame", "id": 10, "x": 120.0, "y": 220.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 10, "x": 0.0, "y": 0.0, "w": 420.0, "h": 60.0],
            ["op": "frame", "id": 8, "x": 20.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 11, "x": 120.0, "y": 320.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 11, "x": 0.0, "y": 0.0, "w": 420.0, "h": 60.0],
            ["op": "frame", "id": 12, "x": -30.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 9, "x": 0.0, "y": 200.0, "w": 120.0, "h": 200.0],
        ]))
        p.viewport.layoutIfNeeded()
        p.views[10]?.scroll?.contentOffset = CGPoint(x: 100, y: 0)
        p.views[11]?.scroll?.contentOffset = CGPoint(x: 40, y: 0)
        let items = try XCTUnwrap(Agent(session: session).check([:])["items"] as? [[String: Any]])
        XCTAssertEqual(coverBy(control(3, in: items)), 7, "a visible control inside the scroller covered by an overlay stays covered")
        XCTAssertEqual(beneathBy(control(4, in: items)), 6, "the off-right control's middle hits the adjacent detail pane")
        XCTAssertNil(control(4, in: items)?["cover"], "an off-right control reachable by scrolling horizontally is not reported covered")
        XCTAssertEqual(coverBy(control(5, in: items)), 6, "an off-right control past the scroller's travel remains covered")
        XCTAssertEqual(beneathBy(control(8, in: items)), 9, "the off-left control's middle hits the adjacent left pane")
        XCTAssertNil(control(8, in: items)?["cover"], "an off-left control reachable by scrolling horizontally is not reported covered")
        XCTAssertEqual(coverBy(control(12, in: items)), 9, "an off-left control past the scroller's left travel remains covered")
    }

    func testADormantSwipeScrollerControlBesideAPaneIsNotReportedCovered() throws {
        let (session, p) = mount()
        let scrollX: [String: Any] = ["overflow_x": "scroll", "overflow_y": "hidden"]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "view", "style": scrollX,
             "props": ["swipeContent": "row-content", "swipeTrailing": "dormant-right-reachable"]],
            ["op": "create", "id": 3, "kind": "view", "props": ["id": "row-content"]],
            ["op": "create", "id": 4, "kind": "view", "handlers": ["press"],
             "props": ["id": "dormant-right-reachable", "accessibilityLabel": "Delete"]],
            ["op": "create", "id": 5, "kind": "view", "handlers": ["press"],
             "props": ["testId": "dormant-right-beyond"]],
            ["op": "create", "id": 6, "kind": "view", "handlers": ["press"], "props": ["testId": "detail-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "create", "id": 10, "kind": "view", "style": scrollX,
             "props": ["swipeContent": "rtl-content", "swipeLeading": "dormant-left-reachable", "appearance": "none"]],
            ["op": "create", "id": 11, "kind": "view", "props": ["id": "rtl-content"]],
            ["op": "create", "id": 8, "kind": "view", "handlers": ["press"],
             "props": ["id": "dormant-left-reachable", "accessibilityLabel": "Unread"]],
            ["op": "create", "id": 9, "kind": "view", "handlers": ["press"], "props": ["testId": "left-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "children", "id": 2, "ids": [3, 4, 5]],
            ["op": "children", "id": 10, "ids": [11, 8]],
            ["op": "children", "id": 1, "ids": [2, 6, 10, 9]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 100.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 2, "x": 0.0, "y": 0.0, "w": 320.0, "h": 60.0],
            ["op": "frame", "id": 3, "x": 0.0, "y": 0.0, "w": 200.0, "h": 60.0],
            ["op": "frame", "id": 4, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 5, "x": 340.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 6, "x": 200.0, "y": 0.0, "w": 200.0, "h": 800.0],
            ["op": "frame", "id": 10, "x": 120.0, "y": 220.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 10, "x": -80.0, "y": 0.0, "w": 320.0, "h": 60.0],
            ["op": "frame", "id": 11, "x": 0.0, "y": 0.0, "w": 200.0, "h": 60.0],
            ["op": "frame", "id": 8, "x": -60.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 9, "x": 0.0, "y": 200.0, "w": 120.0, "h": 120.0],
        ]))
        p.viewport.layoutIfNeeded()
        let row = try XCTUnwrap(p.views[2]), rtlRow = try XCTUnwrap(p.views[10])
        XCTAssertTrue(row.scrollDormant, "swipeContent rows defer creating UIScrollView until touch")
        XCTAssertNil(row.scrollView)
        XCTAssertTrue(rtlRow.scrollDormant)
        let items = try XCTUnwrap(Agent(session: session).check([:])["items"] as? [[String: Any]])
        XCTAssertEqual(beneathBy(control(4, in: items)), 6)
        XCTAssertNil(control(4, in: items)?["cover"], "a dormant swipe row's off-right action reachable by scrolling is not reported covered")
        XCTAssertEqual(coverBy(control(5, in: items)), 6, "a dormant swipe row's control beyond its content width remains covered")
        XCTAssertEqual(beneathBy(control(8, in: items)), 9)
        XCTAssertNil(control(8, in: items)?["cover"], "a dormant swipe row with negative contentOrigin reaches its off-left action")
    }

    func testHorizontalScrollerAdjustedContentInsetIsIncludedInSlideRoom() throws {
        let (session, p) = mount()
        let scrollX: [String: Any] = ["overflow_x": "scroll", "overflow_y": "hidden"]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "view", "style": scrollX],
            ["op": "create", "id": 4, "kind": "view", "handlers": ["press"], "props": ["testId": "inset-reachable"]],
            ["op": "create", "id": 6, "kind": "view", "handlers": ["press"], "props": ["testId": "detail-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "children", "id": 2, "ids": [4]],
            ["op": "children", "id": 1, "ids": [2, 6]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 100.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 2, "x": 0.0, "y": 0.0, "w": 240.0, "h": 60.0],
            ["op": "frame", "id": 4, "x": 240.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 6, "x": 200.0, "y": 0.0, "w": 200.0, "h": 800.0],
        ]))
        p.viewport.layoutIfNeeded()
        let sv = try XCTUnwrap(p.views[2]?.scroll)
        sv.contentInset = UIEdgeInsets(top: 0, left: 0, bottom: 0, right: 80)
        let items = try XCTUnwrap(Agent(session: session).check([:])["items"] as? [[String: Any]])
        XCTAssertEqual(beneathBy(control(4, in: items)), 6)
        XCTAssertNil(control(4, in: items)?["cover"], "adjustedContentInset extends the scroller's travel so the off-right control is reachable")
    }

    func testNonScrollingHorizontalClipAndNestedScrollersStillReportCovered() throws {
        let (session, p) = mount()
        let scrollX: [String: Any] = ["overflow_x": "scroll", "overflow_y": "hidden"]
        let clipX: [String: Any] = ["overflow_x": "hidden", "overflow_y": "hidden"]
        let shadow: [Any] = [["o": [0.0, 2.0], "b": 4.0, "s": 0.0, "c": [0, 0, 0, 128]]]
        let dormantClipXWithShadow: [String: Any] = [
            "overflow_x": "hidden", "overflow_y": "scroll", "box_shadow": shadow, "written": ["box_shadow"],
        ]
        let dormantScrollXWithShadow: [String: Any] = [
            "overflow_x": "scroll", "overflow_y": "hidden", "box_shadow": shadow, "written": ["box_shadow"],
        ]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            // Standalone non-scrolling clip beside pane 6.
            ["op": "create", "id": 2, "kind": "view", "style": clipX],
            ["op": "create", "id": 3, "kind": "view", "handlers": ["press"], "props": ["testId": "clipped-only"]],
            // Non-scrolling clip inside an outer horizontal scroller: scrolling outer moves clip and child together.
            ["op": "create", "id": 10, "kind": "view", "style": scrollX],
            ["op": "create", "id": 11, "kind": "view", "style": clipX],
            ["op": "create", "id": 4, "kind": "view", "handlers": ["press"], "props": ["testId": "clipped-in-scroller"]],
            // Nested horizontal scrollers: inner is completely past outer's right edge while outer is at its scroll end.
            ["op": "create", "id": 20, "kind": "view", "style": scrollX, "props": ["scrollLeft": "160"]],
            ["op": "create", "id": 21, "kind": "view", "style": scrollX],
            ["op": "create", "id": 5, "kind": "view", "handlers": ["press"], "props": ["testId": "nested-outer-at-end"]],
            // Positive disjoint nested scroller: inner starts completely past outer's right edge, outer has room.
            ["op": "create", "id": 30, "kind": "view", "style": scrollX],
            ["op": "create", "id": 31, "kind": "view", "style": scrollX],
            ["op": "create", "id": 32, "kind": "view", "handlers": ["press"], "props": ["testId": "nested-disjoint-reachable"]],
            // Dormant vertical-only scroller with box-shadow (clipBox != nil, clipsToBounds == false) inside outer horizontal scroller.
            ["op": "create", "id": 40, "kind": "view", "style": scrollX],
            ["op": "create", "id": 41, "kind": "view", "style": dormantClipXWithShadow,
             "props": ["swipeContent": "vert-content", "swipeTrailing": "vert-action"]],
            ["op": "create", "id": 42, "kind": "view", "props": ["id": "vert-content"]],
            ["op": "create", "id": 43, "kind": "view", "handlers": ["press"],
             "props": ["id": "vert-action", "accessibilityLabel": "Action"]],
            // Dormant horizontal swipe row with box-shadow (clipBox != nil): still slides into view.
            ["op": "create", "id": 50, "kind": "view", "style": dormantScrollXWithShadow,
             "props": ["swipeContent": "shadow-content", "swipeTrailing": "shadow-action"]],
            ["op": "create", "id": 51, "kind": "view", "props": ["id": "shadow-content"]],
            ["op": "create", "id": 52, "kind": "view", "handlers": ["press"],
             "props": ["id": "shadow-action", "accessibilityLabel": "Delete"]],
            ["op": "create", "id": 6, "kind": "view", "handlers": ["press"], "props": ["testId": "detail-pane"],
             "style": ["background_color": [255, 255, 255, 255]]],
            ["op": "children", "id": 2, "ids": [3]],
            ["op": "children", "id": 11, "ids": [4]],
            ["op": "children", "id": 10, "ids": [11]],
            ["op": "children", "id": 21, "ids": [5]],
            ["op": "children", "id": 20, "ids": [21]],
            ["op": "children", "id": 31, "ids": [32]],
            ["op": "children", "id": 30, "ids": [31]],
            ["op": "children", "id": 41, "ids": [42, 43]],
            ["op": "children", "id": 40, "ids": [41]],
            ["op": "children", "id": 50, "ids": [51, 52]],
            ["op": "children", "id": 1, "ids": [2, 10, 20, 30, 40, 50, 6]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 40.0, "w": 200.0, "h": 60.0],
            ["op": "frame", "id": 3, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 10, "x": 0.0, "y": 120.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 10, "x": 0.0, "y": 0.0, "w": 360.0, "h": 60.0],
            ["op": "frame", "id": 11, "x": 0.0, "y": 0.0, "w": 180.0, "h": 60.0],
            ["op": "frame", "id": 4, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 20, "x": 0.0, "y": 200.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 20, "x": 0.0, "y": 0.0, "w": 360.0, "h": 60.0],
            ["op": "frame", "id": 21, "x": 370.0, "y": 0.0, "w": 100.0, "h": 60.0],
            ["op": "content", "id": 21, "x": 0.0, "y": 0.0, "w": 180.0, "h": 60.0],
            ["op": "frame", "id": 5, "x": 110.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 30, "x": 0.0, "y": 280.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 30, "x": 0.0, "y": 0.0, "w": 480.0, "h": 60.0],
            ["op": "frame", "id": 31, "x": 220.0, "y": 0.0, "w": 100.0, "h": 60.0],
            ["op": "content", "id": 31, "x": 0.0, "y": 0.0, "w": 100.0, "h": 60.0],
            ["op": "frame", "id": 32, "x": 20.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 40, "x": 0.0, "y": 360.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 40, "x": 0.0, "y": 0.0, "w": 360.0, "h": 60.0],
            ["op": "frame", "id": 41, "x": 0.0, "y": 0.0, "w": 180.0, "h": 60.0],
            ["op": "content", "id": 41, "x": 0.0, "y": 0.0, "w": 180.0, "h": 180.0],
            ["op": "frame", "id": 42, "x": 0.0, "y": 0.0, "w": 180.0, "h": 60.0],
            ["op": "frame", "id": 43, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 50, "x": 0.0, "y": 440.0, "w": 200.0, "h": 60.0],
            ["op": "content", "id": 50, "x": 0.0, "y": 0.0, "w": 320.0, "h": 60.0],
            ["op": "frame", "id": 51, "x": 0.0, "y": 0.0, "w": 200.0, "h": 60.0],
            ["op": "frame", "id": 52, "x": 220.0, "y": 10.0, "w": 40.0, "h": 40.0],
            ["op": "frame", "id": 6, "x": 200.0, "y": 0.0, "w": 200.0, "h": 800.0],
        ]))
        p.viewport.layoutIfNeeded()
        p.views[20]?.scroll?.contentOffset = CGPoint(x: 160, y: 0)
        let dormantVert = try XCTUnwrap(p.views[41]), dormantShadow = try XCTUnwrap(p.views[50])
        XCTAssertTrue(dormantVert.scrollDormant && dormantVert.clipBox != nil, "dormant vertical scroller with shadow uses clipBox")
        XCTAssertTrue(dormantShadow.scrollDormant && dormantShadow.clipBox != nil, "dormant horizontal swipe row with shadow uses clipBox")
        let items = try XCTUnwrap(Agent(session: session).check([:])["items"] as? [[String: Any]])
        XCTAssertEqual(coverBy(control(3, in: items)), 6, "a non-scrolling clip never slides a clipped control into view")
        XCTAssertEqual(coverBy(control(4, in: items)), 6, "an inner non-scrolling clip prevents an outer horizontal scroller from revealing its child")
        XCTAssertEqual(coverBy(control(5, in: items)), 6, "a disjoint nested scroller whose outer horizontal scroller is at its scroll end stays covered by the pane")
        XCTAssertEqual(beneathBy(control(32, in: items)), 6, "a disjoint nested scroller's control hits the adjacent pane")
        XCTAssertNil(control(32, in: items)?["cover"], "a disjoint nested scroller past an outer horizontal scroller's edge is uncovered when the outer scroller can bring it in")
        XCTAssertEqual(coverBy(control(43, in: items)), 6, "a dormant vertical-only scroller with a shadow clipBox still blocks horizontal slide through an outer scroller")
        XCTAssertEqual(beneathBy(control(52, in: items)), 6)
        XCTAssertNil(control(52, in: items)?["cover"], "a dormant horizontal swipe row with a shadow clipBox still slides its trailing action into view")
    }
}
#endif
