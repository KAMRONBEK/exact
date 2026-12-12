#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation
@testable import ExactGroupedLists

/// LLP 1127 D12 on UIKit: what N0's pop of N1 is, decided once as the collapsed split first shows the list, and the
/// author's choice of the empty detail after it (`navigationSplitRestore`).
extension SplitIOSTests {
    /// LLP 1127 D4, D12: a fold UIKit answers with the list while a book is selected is no Back, though the book
    /// declares one: N0's pop of N1 is decided as the collapsed split first shows the list after nesting N1, and a
    /// collapse nests none, so the router keeps the book and the unfold shows it again.
    func testAFoldAnsweredWithTheListIsNoBack() throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        try tap(session, "row-a")
        until("a book beside the list") { split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        let book = try XCTUnwrap(split.detailRoutes.first)
        proposals?.collapse = .primary
        try resize(CGSize(width: 402, height: 874), .compact)
        until("folded to the list") { split.controller.isCollapsed && !split.nested && !agent.nativeInFlight() }
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, book.key, "the router keeps the book")
        XCTAssertTrue(split.kept.first === book, "UIKit holds it out of sight")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.first === book && split.shown.count == 2, "the book shows beside the list again")
    }

    /// LLP 1127 D12, §3: a Back the router refuses from an r1 that declares one leaves the router on r1, so UIKit's
    /// pop of N1 is undone and r1 shows again, nested in the list's stack; each later Back is r1's again, pressed once,
    /// and the one the router takes closes r1.
    func testABackTheRouterRefusesShowsTheDetailAgain() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-stuck")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let stuck = try XCTUnwrap(split.detailRoutes.first), back = try node(session, "back-stuck").id
        var presses: [UInt32] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { presses.append($0); press?($0) }
        defer { session.presenter.onPress = press }
        for refusal in 1...2 {
            split.list.popViewController(animated: true)
            until("UIKit's Back \(refusal) took the page off the list") { !split.nested }
            until("the page shows again") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
            XCTAssertEqual(presses, Array(repeating: back, count: refusal), "its Back, once for each")
            XCTAssertEqual(navigation.selectedKey, stuck.key, "the router keeps the page")
            XCTAssertNil(navigation.restDifference, "at rest")
        }
        split.list.popViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertEqual(presses, [back, back, back], "its Back, a third time")
        XCTAssertNotEqual(navigation.selectedKey, stuck.key, "the router leaves the page")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
    }

    /// LLP 1127 D12: with `navigationSplitRestore="none"` on the stack's first route, UIKit's Back button from the page
    /// to the folded list is the page's own Back.
    func testUIKitsBackToTheListUnderRestoreNoneClosesThePage() throws {
        try closesUnderRestoreNone { split, _ in split.list.popViewController(animated: true) }
    }

    /// LLP 1127 D12: so is the agent's `back`.
    func testTheAgentsBackToTheListUnderRestoreNoneClosesThePage() throws {
        try closesUnderRestoreNone { _, agent in XCTAssertNil(agent.back()["error"], "the agent's Back is the page's own Back") }
    }

    /// LLP 1127 D12: the root's choice is read as a Back to the list is decided, so turning it to `"none"` while UIKit
    /// keeps the page sends no Back: the router keeps the page, and the unfold shows it.
    func testARestoreThatTurnsNoneLeavesAKeptPage() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        split.list.popViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertTrue(split.kept.first === page, "UIKit keeps the page")
        try tap(session, "row-forget")
        untilRestoreNone(session)
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, page.key, "the router keeps the page")
        XCTAssertTrue(split.kept.first === page, "UIKit still keeps it")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.first === page && split.shown.count == 2, "the page shows beside the list")
    }

    /// LLP 1127 D11, D12: under `navigationSplitRestore="none"`, UIKit's history choice of the list from a book's notes
    /// is a history selection to the list, which presses no Back control: the router leaves both, and an unfold shows
    /// the empty detail.
    func testAHistoryChoiceOfTheListUnderRestoreNoneLeavesTheDetail() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-forget")
        untilRestoreNone(session)
        try tap(session, "row-a")
        until("the book is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        try tap(session, "notes-a")
        until("the notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let root = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        var presses: [UInt32] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { presses.append($0); press?($0) }
        defer { session.presenter.onPress = press }
        split.list.popToRootViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertEqual(navigation.selectedKey, root.key, "the router is at the list")
        XCTAssertEqual(presses, [], "no Back control is pressed")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.isEmpty && split.shown.count == 1, "the empty detail beside the list")
    }

    /// LLP 1127 D12: a Back to the list is decided as UIKit's drag begins, so a root that turns to `"none"` while the
    /// finger is down changes nothing: the router keeps the page, and UIKit keeps it out of sight.
    func testARestoreThatTurnsNoneDuringTheDragLeavesThePage() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first), forget = try node(session, "row-forget").id
        let pop = InteractivePop()
        navigation.setAppDelegate(split.list, pop)
        defer { navigation.setAppDelegate(split.list, nil) }
        pop.interactive = true
        let library = try XCTUnwrap(split.list.viewControllers.first)
        split.list.popViewController(animated: true)
        until("UIKit's drag shows the list beneath") { library.viewIfLoaded?.window != nil }
        pop.interaction.update(0.4)
        session.presenter.press(forget)
        untilRestoreNone(session)
        pop.interaction.finish()
        pop.interactive = false
        until("back at the list") { !split.nested && split.list.transitionCoordinator == nil && !agent.nativeInFlight() }
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, page.key, "the router keeps the page")
        XCTAssertTrue(split.kept.first === page, "UIKit keeps it")
        XCTAssertNil(navigation.restDifference, "at rest")
    }

    /// LLP 1127 D14: a row's press owes the detail a reveal even when its sync waits past the press's end, here behind
    /// UIKit's pop to the folded list: the row of the page UIKit keeps shows the page again.
    func testARowsPressWhoseSyncWaitsPastItsEndShowsTheKeptPage() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        let row = try node(session, "row-page").id, list = try XCTUnwrap(split.list.stackRoutes.first?.view)
        split.list.popViewController(animated: true)
        XCTAssertTrue(navigation.changing, "UIKit's pop to the list is under way")
        navigation.listPress(row, in: list) { session.presenter.press(row) }
        XCTAssertTrue(split.presses.isEmpty, "the press ended")
        XCTAssertTrue(navigation.pendingSync, "and its sync waits for the pop")
        until("the page shows again") { split.nested && split.detailRoutes.first === page && !agent.nativeInFlight() }
    }

    /// Expanded, popping the sole `RouteController` off `split.detail` empties `split.detailRoutes` and flips
    /// `split.front` (`navigation.navigation`) to `split.list` mid-swipe (as paired search does when popping back
    /// to `HeaderSearchResults`): `observation().transition.interactive` still reports the detail pop and clears
    /// once settled.
    func testObservationReportsInteractiveDuringAnExpandedDetailPop() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        try tap(session, "row-a")
        until("the book beside the list") { !split.controller.isCollapsed && split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        let book = try XCTUnwrap(split.detailRoutes.first)
        let under = UIViewController()
        split.detail.setViewControllers([under, book], animated: false)
        let pop = InteractivePop()
        navigation.setAppDelegate(split.detail, pop)
        defer { navigation.setAppDelegate(split.detail, nil) }
        pop.interactive = true
        split.detail.popViewController(animated: true)
        until("UIKit's drag shows the view beneath the sole detail route") { under.viewIfLoaded?.window != nil }
        pop.interaction.update(0.4)
        XCTAssertTrue(navigation.navigation === split.list, "emptying detailRoutes flips navigation to split.list mid-swipe")
        XCTAssertNil(navigation.navigation?.transitionCoordinator, "split.list itself has no coordinator during the detail pop")
        let held = navigation.observation()["transition"] as? [String: Any]
        XCTAssertEqual(held?["interactive"] as? Bool, true, "observation reports the detail's interactive pop: \(String(describing: held))")
        XCTAssertEqual(held?["phase"] as? String, "in-progress", "observation reports the pop in progress: \(String(describing: held))")
        pop.interaction.finish()
        pop.interactive = false
        until("the detail pop finishes") { split.detail.transitionCoordinator == nil && !agent.nativeInFlight() }
        let settled = navigation.observation()["transition"] as? [String: Any]
        XCTAssertEqual(settled?["interactive"] as? Bool, false, "observation clears interactive once settled: \(String(describing: settled))")
    }

    /// An interactive modal sheet presented over the split (`presentationStyle != .none`, while `modalNavigation == nil`)
    /// must not leak `transition.interactive == true` through `SplitIOS.interactiveTransition`.
    func testObservationIgnoresInteractiveModalOverSplit() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a presentation only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        try tap(session, "row-a")
        until("the book beside the list") { !split.controller.isCollapsed && split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        let delegate = InteractiveSheetModal()
        let sheet = UIViewController()
        sheet.modalPresentationStyle = .custom
        sheet.transitioningDelegate = delegate
        split.controller.present(sheet, animated: true)
        until("UIKit attaches an interactive modal coordinator to the split") {
            split.controller.transitionCoordinator?.isInteractive == true
        }
        delegate.interaction.update(0.4)
        XCTAssertNil(navigation.modalNavigation, "non-route modal presentation leaves modalNavigation nil")
        XCTAssertNotEqual(split.controller.transitionCoordinator?.presentationStyle, UIModalPresentationStyle.none)
        let held = navigation.observation()["transition"] as? [String: Any]
        XCTAssertEqual(held?["interactive"] as? Bool, false, "modal sheet coordinator does not leak into split interactive transition: \(String(describing: held))")
        delegate.interaction.cancel()
        until("the interactive presentation cancels") { split.controller.transitionCoordinator == nil && split.controller.presentedViewController == nil }
    }

    /// In a compact split with a non-zero left safe area (as in Split View on the left), pushing a detail route and
    /// swiping back keeps the root grouped list spanning the left safe-area inset edge-to-edge so its system grouped
    /// ground fills the inset with no white strip or extraneous view showing through.
    func testACompactSplitWithALeftSafeAreaKeepsItsListGroundAcrossTheLeftInsetAfterSwipeBack() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 466, height: 678), width: .compact)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets = UIEdgeInsets(top: 0, left: 84, bottom: 0, right: 0)
        host.view.layoutIfNeeded()
        let library = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        let books = try node(session, "books")
        let list = try XCTUnwrap((session.presenter.groupedLists as? GroupedListHost)?.lists[books.id])
        until("the root spans the left safe area") {
            library.view.safeAreaInsets.left >= 83.5
                && list.collection.convert(list.collection.bounds, to: library.view).minX <= 0.5
                && !agent.nativeInFlight()
        }
        try tap(session, "row-a")
        until("the book is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let pop = InteractivePop()
        navigation.setAppDelegate(split.list, pop)
        defer { navigation.setAppDelegate(split.list, nil) }
        pop.interactive = true
        split.list.popViewController(animated: true)
        until("UIKit's drag shows the list beneath") { library.viewIfLoaded?.window != nil }
        pop.interaction.update(0.4)
        waitForMainQueue("the mid-swipe layout settles")
        let midFrame = list.collection.convert(list.collection.bounds, to: library.view)
        XCTAssertEqual(midFrame.minX, 0, accuracy: 0.5, "the collection spans the left inset mid-swipe")
        XCTAssertEqual(midFrame.maxX, library.view.bounds.maxX, accuracy: 0.5, "the collection spans the right edge mid-swipe")
        pop.interaction.finish()
        pop.interactive = false
        until("back at the list") { !split.nested && split.list.transitionCoordinator == nil && !agent.nativeInFlight() }
        waitForMainQueue("the settled layout after pop")
        try assertListSpansLeftInset(library: library, list: list, minLeft: 84, expectedGround: .systemGroupedBackground)
        list.collection.layoutIfNeeded()
        let firstCell = try XCTUnwrap(list.collection.layoutAttributesForItem(at: IndexPath(item: 0, section: 0))).frame
        let cellInLibrary = list.collection.convert(firstCell, to: library.view)
        XCTAssertGreaterThan(cellInLibrary.minX, library.view.safeAreaInsets.left, "inset-grouped cards stay clear of the left safe area")
    }

    /// An authored sidebar list (`listStyle="sidebar"`, whose route controller backdrop falls back to system white)
    /// that starts on UIKit's clear sidebar material beside a detail, collapses into a compact split with a non-zero
    /// left safe area, and swipes back restores UIKit's gray sidebar ground across the left inset edge-to-edge.
    func testAnExpandedSidebarCollapsedWithALeftSafeAreaFillsTheLeftInsetAfterSwipeBack() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot("SPLIT_SIDEBAR", size: CGSize(width: 1100, height: 800), width: .regular)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        let library = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        let books = try node(session, "books")
        let list = try XCTUnwrap((session.presenter.groupedLists as? GroupedListHost)?.lists[books.id])
        try tap(session, "row-a")
        until("book a beside the sidebar") { split.detailRoutes.count == 1 && list.material && !agent.nativeInFlight() }
        try resize(CGSize(width: 466, height: 678), .compact)
        until("collapsed") { split.controller.isCollapsed && !split.adapting && !agent.nativeInFlight() }
        let host = try XCTUnwrap(window?.rootViewController)
        host.additionalSafeAreaInsets = UIEdgeInsets(top: 0, left: 84, bottom: 0, right: 0)
        host.view.layoutIfNeeded()
        if !split.nested {
            try tap(session, "row-a")
            until("book a pushed") { split.nested && !agent.nativeInFlight() }
        }
        let pop = InteractivePop()
        navigation.setAppDelegate(split.list, pop)
        defer { navigation.setAppDelegate(split.list, nil) }
        pop.interactive = true
        split.list.popViewController(animated: true)
        until("UIKit's drag shows the sidebar list beneath") { library.viewIfLoaded?.window != nil }
        pop.interaction.update(0.4)
        waitForMainQueue("the mid-swipe layout settles")
        pop.interaction.finish()
        pop.interactive = false
        until("back at the sidebar list") { !split.nested && split.list.transitionCoordinator == nil && !agent.nativeInFlight() }
        waitForMainQueue("the settled layout after pop")
        try assertListSpansLeftInset(library: library, list: list, minLeft: 84, expectedGround: .secondarySystemBackground)
    }

    private func assertListSpansLeftInset(library: RouteController, list: GroupedListView, minLeft: CGFloat, expectedGround: UIColor) throws {
        XCTAssertGreaterThanOrEqual(library.view.safeAreaInsets.left, minLeft - 0.5, "the left safe area is present")
        XCTAssertEqual(library.view.subviews.count, 1, "no extraneous view sits beside the route node")
        XCTAssertTrue(library.view.subviews.first === library.node, "the route node is the controller view's sole subview")
        let frame = list.collection.convert(list.collection.bounds, to: library.view)
        XCTAssertEqual(frame.minX, 0, accuracy: 0.5, "the collection reaches the left edge across the safe area")
        XCTAssertEqual(frame.maxX, library.view.bounds.maxX, accuracy: 0.5, "the collection reaches the right edge")
        let expected = rgb(expectedGround.resolvedColor(with: library.traitCollection))
        let ground = rgb(try XCTUnwrap(list.collection.backgroundColor).resolvedColor(with: library.traitCollection))
        XCTAssertEqual(ground.r, expected.r, accuracy: 0.02, "collection ground matches platform gray (r)")
        XCTAssertEqual(ground.g, expected.g, accuracy: 0.02, "collection ground matches platform gray (g)")
        XCTAssertEqual(ground.b, expected.b, accuracy: 0.02, "collection ground matches platform gray (b)")
        let rendered = renderedPixel(in: library.view, at: CGPoint(x: 10, y: library.view.bounds.midY))
        XCTAssertEqual(rendered.r, expected.r, accuracy: 0.02, "rendered left safe-area pixel matches platform gray (r)")
        XCTAssertEqual(rendered.g, expected.g, accuracy: 0.02, "rendered left safe-area pixel matches platform gray (g)")
        XCTAssertEqual(rendered.b, expected.b, accuracy: 0.02, "rendered left safe-area pixel matches platform gray (b)")
    }

    private func rgb(_ color: UIColor) -> (r: CGFloat, g: CGFloat, b: CGFloat) {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        color.getRed(&r, green: &g, blue: &b, alpha: &a)
        return (r, g, b)
    }

    private func renderedPixel(in view: UIView, at point: CGPoint) -> (r: CGFloat, g: CGFloat, b: CGFloat) {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let image = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1), format: format).image { ctx in
            ctx.cgContext.translateBy(x: -point.x, y: -point.y)
            view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
        }
        guard let cg = image.cgImage else { return (-1, -1, -1) }
        var px: [UInt8] = [0, 0, 0, 0]
        let ctx = CGContext(data: &px, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                            space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        ctx?.draw(cg, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return (CGFloat(px[0]) / 255, CGFloat(px[1]) / 255, CGFloat(px[2]) / 255)
    }

    /// Waits until the stack's first route says `navigationSplitRestore="none"`.
    private func untilRestoreNone(_ session: ExactSession) {
        until("the root says none") { session.presenter.views.values.contains { $0.props["navigationSplitRestore"] == "none" } }
    }

    /// Under `navigationSplitRestore="none"`, `back` from the page to the folded list takes the page out of the router
    /// and UIKit, and an unfold shows the empty detail.
    private func closesUnderRestoreNone(_ back: (SplitIOS, Agent) -> Void) throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-forget")
        untilRestoreNone(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        back(split, agent)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertNotEqual(navigation.selectedKey, page.key, "the router leaves the page")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.isEmpty && split.shown.count == 1, "the empty detail beside the list")
    }

    /// The window at `size` and the size class `width`, as an unfolding display sets them.
    func resize(_ size: CGSize, _ width: UIUserInterfaceSizeClass) throws {
        let window = try XCTUnwrap(self.window)
        window.frame = CGRect(origin: .zero, size: size)
        window.rootViewController?.view.subviews.first?.frame = window.bounds
        window.traitOverrides.horizontalSizeClass = width
    }
}

private final class InteractiveSheetModal: NSObject, UIViewControllerTransitioningDelegate, UIViewControllerAnimatedTransitioning {
    let interaction = UIPercentDrivenInteractiveTransition()
    func animationController(forPresented presented: UIViewController, presenting: UIViewController, source: UIViewController) -> UIViewControllerAnimatedTransitioning? { self }
    func interactionControllerForPresentation(using animator: UIViewControllerAnimatedTransitioning) -> UIViewControllerInteractiveTransitioning? { interaction }
    func transitionDuration(using context: UIViewControllerContextTransitioning?) -> TimeInterval { 0.2 }
    func animateTransition(using context: UIViewControllerContextTransitioning) {
        guard let to = context.viewController(forKey: .to), let view = context.view(forKey: .to) else { return context.completeTransition(false) }
        view.frame = context.finalFrame(for: to)
        view.alpha = 0
        context.containerView.addSubview(view)
        UIView.animate(withDuration: transitionDuration(using: context), animations: { view.alpha = 1 }) { _ in
            context.completeTransition(!context.transitionWasCancelled)
        }
    }
}
#endif
