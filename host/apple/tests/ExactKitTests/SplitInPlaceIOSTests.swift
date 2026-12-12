#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1123, the amendment of 2026-11-27, "A route in place of another", on UIKit: a detail an expanded split shows in
/// place of another waits for the block UIKit's placement gives it, so the tap's commit leaves it out of its layout and
/// the block lays it out once, with the band UIKit gave it.
extension SplitIOSTests {
    /// The side band stands for the open iPhone Duo's beside the detail, which UIKit gives a controller as it places it.
    /// Book c, shown alone, is a route of its own in place of book a, with a header the bar takes.
    func testADetailInPlaceIsLaidOutOnceWithItsBand() throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets.right = 84
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        try tap(session, "row-a")
        until("book a beside the list") { has(session, "book-a") && split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        let root = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        XCTAssertEqual(navigation.stacksInPlace, [root.node.id], "the expanded split shows its detail in place")
        waitForMainQueue("book a's reports told")
        let bookA = try XCTUnwrap(split.detailRoutes.first), before = try kernelLayouts(session)
        try tap(session, "row-show")
        // The tap's turn runs the commit, UIKit's placement and the block, so the count after it is the tap's alone
        XCTAssertEqual(try kernelLayouts(session) - before, 2, "the tap's commit, with book c waiting, and book c's block")
        until("book c in place of book a") { has(session, "book-c") && split.detailRoutes.count == 1 && split.detailRoutes.first !== bookA && !agent.nativeInFlight() }
        let notes = try node(session, "notes-c"), window = try XCTUnwrap(self.window)
        XCTAssertGreaterThan(notes.bounds.width, 0)
        XCTAssertLessThanOrEqual(notes.convert(notes.bounds, to: window).maxX, window.bounds.width - 84 + 0.5, "book c clears the side band")
    }

    /// A commit that makes the detail and its notes above it shows the notes without a transition, UIKit placing only
    /// their controller: the notes wait for their block, and the book under them waits until a pop shows it.
    func testADetailAndItsNotesMadeInOneCommitWait() throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets.right = 84
        let agent = Agent(session: session), split = try split(session)
        try tap(session, "row-a")
        until("book a beside the list") { has(session, "book-a") && split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        waitForMainQueue("book a's reports told")
        let bookA = try XCTUnwrap(split.detailRoutes.first), before = try kernelLayouts(session)
        try tap(session, "row-show-notes")
        let layouts = try kernelLayouts(session) - before
        until("book c's notes in place of book a") {
            has(session, "notes-page") && split.detailRoutes.count == 2 && !split.detailRoutes.contains { $0 === bookA } && !agent.nativeInFlight()
        }
        let book = split.detailRoutes[0], notes = split.detailRoutes[1]
        XCTAssertTrue(split.detail.topViewController === notes)
        XCTAssertNil(book.viewIfLoaded?.window, "UIKit places only the top")
        XCTAssertEqual(layouts, 2, "the tap's commit, with the book and its notes waiting, and the notes' block")
        let home = try node(session, "home-c"), window = try XCTUnwrap(self.window)
        XCTAssertGreaterThan(home.bounds.width, 0)
        XCTAssertLessThanOrEqual(home.convert(home.bounds, to: window).maxX, window.bounds.width - 84 + 0.5, "the notes clear the side band")
    }

    /// Book c, made under its notes in one commit, waits through the app's pop that shows it: UIKit places it as the pop
    /// begins, and its block lays it out, with the band, though the pop's commit changed its stack.
    func testABookUnderItsNotesWaitsThroughThePop() throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets.right = 84
        let agent = Agent(session: session), split = try split(session)
        try tap(session, "row-show-notes")
        until("book c's notes beside the list") { has(session, "notes-page") && split.detailRoutes.count == 2 && !agent.nativeInFlight() }
        let book = split.detailRoutes[0]
        XCTAssertNil(book.viewIfLoaded?.window, "UIKit places only the top")
        waitForMainQueue("the notes' reports told")
        let before = try kernelLayouts(session)
        try tap(session, "back-notes-c")
        let layouts = try kernelLayouts(session) - before
        until("book c shown") { split.detailRoutes.count == 1 && split.detail.topViewController === book && !agent.nativeInFlight() }
        XCTAssertEqual(layouts, 2, "the pop's commit, with book c waiting, and book c's block")
        let notes = try node(session, "notes-c"), window = try XCTUnwrap(self.window)
        XCTAssertGreaterThan(notes.bounds.width, 0, "book c is laid out")
        XCTAssertLessThanOrEqual(notes.convert(notes.bounds, to: window).maxX, window.bounds.width - 84 + 0.5, "book c clears the side band")
    }

    /// A collapsed split pushes the detail, which arrives with UIKit's transition: no stack shows it in place, and the
    /// commit lays it out as it lays out any pushed route.
    func testACollapsedSplitPushesTheDetailWithNothingWaiting() throws {
        let session = try boot()
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        XCTAssertTrue(split.controller.isCollapsed)
        XCTAssertEqual(navigation.stacksInPlace, [], "a collapsed split pushes its detail")
        let before = try kernelLayouts(session)
        try tap(session, "row-a")
        until("book a pushed") { has(session, "book-a") && split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        XCTAssertGreaterThan(try kernelLayouts(session) - before, 0)
        XCTAssertGreaterThan(try node(session, "notes-a").bounds.width, 0, "book a is laid out")
    }

    /// The kernel layouts the session has run, which a development build counts from boot (`perf`).
    private func kernelLayouts(_ session: ExactSession) throws -> Int {
        let reply = session.agent("{\"op\":\"perf\"}")
        let object = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any], reply)
        let counts = (object["work"] as? [String: Any])?["counts"] as? [String: Any]
        return try XCTUnwrap(counts?["kernelLayouts"] as? Int, reply)
    }
}
#endif

