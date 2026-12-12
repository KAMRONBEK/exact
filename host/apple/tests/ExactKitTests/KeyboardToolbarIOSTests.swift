#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// LLP 1008 §9.1, LLP 1123 D7: under `interactive-widget="overlays-content"` a keyboard toolbar rides the keyboard by a
/// transform, never a relayout, by how far the keys' top lies above its laid-out bottom less its own bottom padding. The
/// scroller ending on it takes the lift as the kernel's keyboard term, which D14's writer applies
/// (`KeyboardToolbarOwnerIOSTests`, the kernel's `a_keyboard_toolbar_rides_the_keys_and_the_scroller_on_it_takes_its_lift`).
final class KeyboardToolbarIOSTests: XCTestCase {
    private func fixture() -> (ExactSession, UIWindow) {
        let session = ExactApp.shared.makeSession(label: "keyboard-toolbar")
        let p = session.presenter
        p.viewport.frame = CGRect(x: 0, y: 0, width: 400, height: 800)
        let window = UIWindow(frame: p.viewport.frame)
        window.addSubview(p.viewport)
        window.isHidden = false
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "props", "id": 1, "set": ["interactiveWidget": "overlays-content"]],
            ["op": "create", "id": 2, "kind": "view", "style": ["overflow_y": "scroll"]],
            ["op": "create", "id": 3, "kind": "view", "style": ["padding_bottom": 34.0]],
            ["op": "props", "id": 3, "set": ["accessibilityRole": "toolbar", "toolbarPlacement": "keyboard"]],
            // Children of their own: an inert leaf box would be a flat layer.
            ["op": "create", "id": 4, "kind": "view"],
            ["op": "create", "id": 5, "kind": "view"],
            ["op": "children", "id": 2, "ids": [4]],
            ["op": "children", "id": 3, "ids": [5]],
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 0.0, "w": 400.0, "h": 710.0],
            ["op": "content", "id": 2, "w": 400.0, "h": 2000.0],
            ["op": "frame", "id": 3, "x": 0.0, "y": 710.0, "w": 400.0, "h": 90.0],
            contentOp(3, 400, 90, padding: [0, 0, 34, 0]),
            ["op": "frame", "id": 4, "x": 0.0, "y": 0.0, "w": 400.0, "h": 2000.0],
            ["op": "frame", "id": 5, "x": 16.0, "y": 8.0, "w": 368.0, "h": 40.0]
        ]))
        return (session, window)
    }

    func testChangingPolicyReleasesTheToolbarLift() throws {
        let (session, window) = fixture()
        defer { window.isHidden = true; session.destroy() }
        let p = session.presenter, bar = try XCTUnwrap(p.views[3])
        setKeyboard(p, top: 460)
        XCTAssertGreaterThan(bar.keyboardLift, 0)
        for policy in ["resizes-content", "resizes-visual"] {
            p.apply(wireBatch([["op": "props", "id": 1, "set": ["interactiveWidget": policy]]]))
            p.keyboardToolbars.ride(overlap: p.keyboardInset)
            XCTAssertEqual(bar.keyboardLift, 0, policy)
            XCTAssertEqual(bar.transform, .identity, policy)
        }
    }

    func testAKeyboardToolbarRidesTheKeyboardByATransformInsteadOfARelayout() throws {
        let (session, window) = fixture()
        defer { window.isHidden = true; session.destroy() }
        let p = session.presenter
        XCTAssertEqual(p.interactiveWidget, "overlays-content")
        let bar = try XCTUnwrap(p.views[3])
        let frames = (p.views[2]!.frame, bar.frame)
        // A keyboard whose top is 340 points above the window's bottom.
        setKeyboard(p, top: 460)
        XCTAssertEqual(p.keyboardInset, 340)
        XCTAssertEqual(bar.keyboardLift, 306, "the keyboard's overlap less the bar's own bottom padding")
        XCTAssertEqual(bar.transform.ty, -306, accuracy: 0.01, "a transform, not a frame")
        XCTAssertEqual(p.views[2]!.frame, frames.0, "nothing laid out again")
        XCTAssertEqual(bar.bounds.size, frames.1.size)
        setKeyboard(p, top: nil)
        XCTAssertEqual(bar.keyboardLift, 0)
        XCTAssertEqual(bar.transform, .identity)
    }

    func testAToolbarInAnotherMountUsesTheWindowKeyboardEvenWhenTheDocumentHasNoOverlap() throws {
        let (session, window) = fixture()
        defer { window.isHidden = true; session.destroy() }
        let p = session.presenter, bar = try XCTUnwrap(p.views[3])
        // A presentation can extend below the document that presented it.
        window.addSubview(p.root)
        p.viewport.frame.size.height = 400
        setKeyboard(p, top: 460)
        XCTAssertEqual(p.keyboardInset, 0)
        XCTAssertEqual(bar.keyboardLift, 306)
        setKeyboard(p, top: nil)
        XCTAssertEqual(bar.keyboardLift, 0)
    }
}
#endif
