#if os(iOS)
@testable import ExactKit
import UIKit
import XCTest

/// A sheet on an iPhone Duo's unfolded display, whose window is regular in width as an iPad's is. UIKit still keeps a
/// form sheet at the window's bottom there. Hand-built on iOS 27.1 in the 951 by 669 point window, it is 653 points
/// wide and centred; at its large detent it runs from 8 points below the window's top to its bottom edge, and at 45% it
/// ends 8 points above that edge; at both its bottom safe area is 34 points.
extension ContentOwnersIOSTests {
    func testASheetsEdgeScrollerReachesTheSheetsBottomOnAnUnfoldedDisplay() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "a sheet is presented, with its safe area, only in a scene's window") }
        guard unfolded(scene) else { throw missing("hinge", "the scene must be the unfolded display's") }
        let session = try fixture("owner-sheet-edge-unfolded", scene.screen.bounds.size, plan: "EXACT_NAVIGATION_BARS_PLAN")
        try assertSheetScrollerReachesItsBottom(session, opener: "start-open-form", route: "route-form", scroller: "form-scroll")
    }

    func testASheetsEdgeScrollerReachesItsBottomUnderACoverDocumentOnAnUnfoldedDisplay() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "a sheet is presented, with its safe area, only in a scene's window") }
        guard unfolded(scene) else { throw missing("hinge", "the scene must be the unfolded display's") }
        let session = try fixture("owner-cover-sheet-unfolded", scene.screen.bounds.size, plan: "EXACT_COVER_SCROLL_PLAN")
        try assertSheetScrollerReachesItsBottom(session, opener: "open-picker", route: "route-picker", scroller: "picker-scroll")
    }
}
#endif
