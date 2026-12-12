#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// Hosted bar readouts under rows-only batches and modal sheet detent changes (`BarHostedIOS.swift`).
extension BarHostedIOSTests {
    /// A batch of a list's rows reaches no readout, a scroller in one being the header's, and names none
    /// again unless an `aria-labelledby` reads words from elsewhere.
    func testARowsBatchNamesTheReadoutsOnlyWhenALabelReadsElsewhere() throws {
        let p = route([status(4), text(5, "Ready"), ["op": "create", "id": 6, "kind": "scroll", "style": ["overflow_x": "scroll"]], text(7, "12 kcal")],
                      kids: [4], more: [["op": "children", "id": 6, "ids": [7]], ["op": "children", "id": 4, "ids": [5, 6]]])
        p.apply(wireBatch([
            ["op": "collections", "items": [["view": 20, "revision": 1, "scrollSequence": 0, "count": 50, "totalExtent": 2000,
                                             "rows": [["view": 200, "root": 200, "epoch": 1]]]]],
            ["op": "create", "id": 20, "kind": "list", "style": ["overflow_y": "scroll"]],
            ["op": "create", "id": 200, "kind": "view"], text(201, "Lunch", ["id": "meal"]),
            ["op": "children", "id": 200, "ids": [201]], ["op": "children", "id": 20, "ids": [200]], ["op": "children", "id": 1, "ids": [2, 20]],
        ]))
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView as? HostedItemView)
        let element = try XCTUnwrap(stops(in: view).first)
        XCTAssertEqual(element.accessibilityLabel, "Ready 12 kcal")
        XCTAssertFalse(p.onlyListRows(wireBatch([["op": "props", "id": 7, "set": ["text": "40 kcal"]]])), "the readout's scroller holds no rows")
        let row: [[String: Any]] = [["op": "props", "id": 201, "set": ["text": "Supper"]]]
        XCTAssertTrue(p.onlyListRows(wireBatch(row)))
        element.accessibilityLabel = "Stale"
        p.apply(wireBatch(row))
        XCTAssertTrue(p.views[4]?.superview === view.stand, "still hosted")
        XCTAssertEqual(element.accessibilityLabel, "Stale", "no readout was named again")
        p.apply(wireBatch([["op": "props", "id": 4, "set": ["accessibilityLabelledBy": "meal"]]]))
        XCTAssertEqual(element.accessibilityLabel, "Supper")
        p.apply(wireBatch([["op": "props", "id": 201, "set": ["text": "Dinner"]]]))
        XCTAssertEqual(element.accessibilityLabel, "Dinner", "a label read from the rows follows them")
    }

    /// A fade in a readout the bar hosts is the readout's: whether a button there shows decides whether it is a
    /// stop of its own or part of the readout's words, so a batch of a list's rows that carries one names it again.
    func testAFadeInAHostedReadoutNamesItAgain() throws {
        let p = route([status(4), text(5, "Offline"), ["op": "create", "id": 6, "kind": "button", "handlers": ["press"]], text(7, "Retry")],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6]], ["op": "children", "id": 6, "ids": [7]]])
        p.apply(wireBatch([
            ["op": "collections", "items": [["view": 20, "revision": 1, "scrollSequence": 0, "count": 50, "totalExtent": 2000,
                                             "rows": [["view": 200, "root": 200, "epoch": 1]]]]],
            ["op": "create", "id": 20, "kind": "list", "style": ["overflow_y": "scroll"]],
            ["op": "create", "id": 200, "kind": "view"], text(201, "Lunch"),
            ["op": "children", "id": 200, "ids": [201]], ["op": "children", "id": 20, "ids": [200]], ["op": "children", "id": 1, "ids": [2, 20]],
        ]))
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView as? HostedItemView)
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Offline", "Retry"])
        for (opacity, said) in [(0.0, ["Offline Retry"]), (1.0, ["Offline", "Retry"])] {
            let fade: [[String: Any]] = [["op": "props", "id": 201, "set": ["text": "Supper"]], ["op": "present", "id": 6, "property": "opacity", "x": opacity]]
            XCTAssertTrue(p.onlyListRows(wireBatch(fade)))
            p.apply(wireBatch(fade))
            XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), said, "at opacity \(opacity)")
        }
    }

    /// When a presented sheet crosses its undimmed detent (`.large` to `.medium` and back), the background's
    /// hosted bar readout refreshes its VoiceOver stop and overflow entry, both immediately on the detent
    /// change and across subsequent rows-only batches.
    func testASheetCrossingItsUndimmedDetentRefreshesBackgroundReadout() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "a sheet presentation needs a scene window") }
        let p = route([status(4), text(5, "Ready")], kids: [4], more: [
            ["op": "children", "id": 4, "ids": [5]],
            ["op": "frame", "id": 4, "x": 0, "y": 0, "w": 60, "h": 24],
            ["op": "collections", "items": [["view": 20, "revision": 1, "scrollSequence": 0, "count": 50, "totalExtent": 2000,
                                             "rows": [["view": 200, "root": 200, "epoch": 1]]]]],
            ["op": "create", "id": 20, "kind": "list", "style": ["overflow_y": "scroll"]],
            ["op": "create", "id": 200, "kind": "view"], text(201, "Lunch"),
            ["op": "children", "id": 200, "ids": [201]], ["op": "children", "id": 20, "ids": [200]],
            ["op": "children", "id": 1, "ids": [2, 20]],
            ["op": "create", "id": 30, "kind": "view", "props": [
                "navigationKey": "sheet", "navigationPresentation": "modal",
                "navigationDetent": "medium large", "navigationUndimmedDetent": "medium",
                "navigationInitialDetent": "large",
            ]],
            text(31, "Sheet"), ["op": "children", "id": 30, "ids": [31]],
        ])
        let (controller, nav) = try shownRoute(p, in: scene)
        let item = try XCTUnwrap(controller.navigationItem.rightBarButtonItems?.first { $0.customView is HostedItemView })
        let view = try XCTUnwrap(item.customView as? HostedItemView)
        let readout = try XCTUnwrap(p.views[4])
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Ready"])
        XCTAssertEqual((item.menuRepresentation as? UIAction)?.title, "Ready")

        let sheetRoute = try XCTUnwrap(p.views[30])
        let sheetNav = UIViewController()
        sheetNav.view.addSubview(sheetRoute)
        XCTAssertTrue(p.modalHost.present(sheetRoute, navigation: sheetNav, from: nav, preceding: p.views[1], owner: nav))
        until("the sheet is presented at large") {
            p.modalHost.layers.first?.controller.sheetPresentationController != nil && !p.modalHost.inTransition
        }
        let sheet = try XCTUnwrap(p.modalHost.layers.first?.controller.sheetPresentationController)
        // A full batch establishes the modal `.large` state on the background readout
        p.apply(wireBatch([["op": "props", "id": 3, "set": ["text": "Inbox"]]]))
        XCTAssertEqual(sheet.selectedDetentIdentifier, .large)
        XCTAssertEqual(sheet.largestUndimmedDetentIdentifier, .medium)
        XCTAssertTrue(readout.inert, "sheet at .large makes the background inert")
        XCTAssertTrue(view.accessibilityElementsHidden)
        XCTAssertEqual(stops(in: view).count, 0, "no VoiceOver stop while inert behind .large")
        XCTAssertNil(item.menuRepresentation, "no overflow entry while inert behind .large")

        // Moving to the undimmed `.medium` detent restores VoiceOver stop and overflow entry
        sheet.selectedDetentIdentifier = .medium
        p.modalHost.sheetPresentationControllerDidChangeSelectedDetentIdentifier(sheet)
        XCTAssertFalse(readout.inert, "sheet at undimmed .medium leaves the background live")
        XCTAssertFalse(view.accessibilityElementsHidden)
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Ready"], "VoiceOver stop returns at undimmed .medium")
        XCTAssertEqual((item.menuRepresentation as? UIAction)?.title, "Ready", "overflow entry returns at undimmed .medium")

        let rowBatch1: [[String: Any]] = [["op": "props", "id": 201, "set": ["text": "Supper"]]]
        XCTAssertTrue(p.onlyListRows(wireBatch(rowBatch1)))
        p.apply(wireBatch(rowBatch1))
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Ready"], "VoiceOver stop stays after a rows-only batch")
        XCTAssertEqual((item.menuRepresentation as? UIAction)?.title, "Ready", "overflow entry stays after a rows-only batch")

        // Dragging back to `.large` removes them again
        sheet.selectedDetentIdentifier = .large
        p.modalHost.sheetPresentationControllerDidChangeSelectedDetentIdentifier(sheet)
        XCTAssertTrue(view.accessibilityElementsHidden)
        XCTAssertEqual(stops(in: view).count, 0, "VoiceOver stop leaves again at .large")
        XCTAssertNil(item.menuRepresentation, "overflow entry leaves again at .large")

        // A programmatic detent change (no delegate callback) followed by a rows-only batch also refreshes them
        sheet.selectedDetentIdentifier = .medium
        let rowBatch2: [[String: Any]] = [["op": "props", "id": 201, "set": ["text": "Dinner"]]]
        XCTAssertTrue(p.onlyListRows(wireBatch(rowBatch2)))
        p.apply(wireBatch(rowBatch2))
        XCTAssertFalse(view.accessibilityElementsHidden)
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Ready"], "rows-only batch restores VoiceOver stop after programmatic detent change")
        XCTAssertEqual((item.menuRepresentation as? UIAction)?.title, "Ready", "rows-only batch restores overflow entry after programmatic detent change")
    }
}
#endif
