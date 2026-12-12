#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactCollections

/// A virtualized list that opens at its end (`scroll-start="end"`, LLP 1010 §6.5) shows its end in every frame Core
/// Animation commits, its first included: its newest row ends where its port does, whatever the rows' estimate.
final class ListOpensAtEndIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    /// `scripts/fixtures/control-bars.contract`'s transcript, pushed: its thirty messages are 44 points tall, its rows
    /// estimated at 32, and its newest row ends at its composer's 6-point margin. Each committed frame from the first
    /// with the transcript in the window is checked, after Core Animation's commit (its observer's order is 2,000,000).
    func testAPushedTranscriptShowsItsNewestRowAtItsComposerInEveryCommittedFrame() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "the bars and the safe area are a scene window's") }
        guard #available(iOS 26.0, *) else { throw XCTSkip("control bars are iOS 26's, where UIKit draws the edge effect over them") }
        let session = try fixture("CONTROL_BARS")
        var frames = 0, worst: (gap: CGFloat, at: String) = (0, ""), trace: [String] = []
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_000_001) { _, _ in
            guard let list = view(session, "transcript"), list.window != nil, let sv = list.scroll,
                  let last = view(session, "message-30"), let composer = view(session, "thread-composer") else { return }
            frames += 1
            let gap = last.convert(last.bounds, to: nil).maxY - (composer.convert(composer.bounds, to: nil).minY - 6)
            let snapshot = session.presenter.listHost.entries[list.id]?.snapshot
            let measured = snapshot.map { "\($0.rows.filter(\.measured).count)/\($0.rows.count)" } ?? "-"
            trace.append("\(frames): gap \(Int(gap.rounded())) offset \(Int(sv.contentOffset.y)) content \(Int(sv.contentSize.height)) kernel \(Int(list.content.height)) extent \(Int(snapshot?.extent ?? -1)) measured \(measured) rev \(snapshot?.revision ?? 0)")
            if abs(gap) > abs(worst.gap) { worst = (gap, "frame \(frames): newest row \(gap) points past the composer's margin") }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        defer { CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, .commonModes) }
        session.presenter.press(try XCTUnwrap(view(session, "pick-thread")).id)
        // The transcript reaches under the bar and ends at its composer, which is content (LLP 1123 D13)
        until("the push lands, the transcript under the bar and its composer") {
            guard let list = view(session, "transcript"), list.window != nil else { return false }
            return list.reach.top > 0 && list.reach.bottom == 0
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        XCTAssertGreaterThan(frames, 0, "frames were committed with the transcript in the window")
        XCTAssertLessThanOrEqual(abs(worst.gap), 1, "every committed frame shows the newest row at the composer: \(worst.at); \(trace.prefix(8).joined(separator: ", "))")
    }

    /// #2286: 31 mixed 60-400 pt rows (well above the 32 pt estimate) mounted directly at launch
    /// and pushed on a route keep row 30 at the port's bottom in every committed Core Animation frame
    /// and never fire a premature `reachstart` while opening.
    func testTallMixedRowsOpenAtEndWithoutFlashingOrPrematureReachstart() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "Core Animation commits frames only in a scene window") }
        let plan = try fixturePlan("LIST_OPENS_AT_END")
        let session = ExactApp.shared.makeSession(label: "list-opens-at-end-tall")
        sessions.append(session)
        let exactView = ExactView(session: session)
        let host = UIViewController()
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(exactView)
        self.window = window

        var directFrames = 0, directWorst: (gap: CGFloat, at: String) = (0, ""), directTrace: [String] = []
        var pushedFrames = 0, pushedWorst: (gap: CGFloat, at: String) = (0, ""), pushedTrace: [String] = []
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_000_001) { _, _ in
            func sample(_ listId: String, _ lastId: String, frames: inout Int, worst: inout (gap: CGFloat, at: String), trace: inout [String]) {
                guard let list = view(session, listId), list.window != nil, let sv = list.scroll, !sv.bounds.isEmpty else { return }
                frames += 1
                // The port is the scroll view's frame, which reach draws past the list's box, less its insets (LLP 1123 D13)
                let portBottom = list.convert(sv.frame, to: nil).maxY - sv.adjustedContentInset.bottom
                guard let last = view(session, lastId) else {
                    if abs(worst.gap) < 9999 { worst = (9999, "frame \(frames): newest row \(lastId) not mounted") }
                    trace.append("\(frames): missing \(lastId)")
                    return
                }
                let gap = last.convert(last.bounds, to: nil).maxY - portBottom
                let snapshot = session.presenter.listHost.entries[list.id]?.snapshot
                trace.append("\(frames): gap \(Int(gap.rounded())) off \(Int(sv.contentOffset.y)) cs \(Int(sv.contentSize.height)) ext \(Int(snapshot?.extent ?? -1)) atEnd \(snapshot?.atEnd ?? false) rev \(snapshot?.revision ?? 0)")
                if abs(gap) > abs(worst.gap) { worst = (gap, "frame \(frames): \(lastId) \(gap) pt past port bottom") }
            }
            sample("direct-list", "direct-row-30", frames: &directFrames, worst: &directWorst, trace: &directTrace)
            sample("pushed-list", "pushed-row-30", frames: &pushedFrames, worst: &pushedWorst, trace: &pushedTrace)
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        defer { CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, .commonModes) }

        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        exactView.frame = host.view.bounds
        exactView.layoutIfNeeded()
        exactView.fit()
        until("direct list settled at end") {
            guard let list = view(session, "direct-list"),
                  let snap = session.presenter.listHost.entries[list.id]?.snapshot else { return false }
            return !snap.atEnd && !snap.pending && snap.live
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.25))
        XCTAssertGreaterThan(directFrames, 0)
        XCTAssertLessThanOrEqual(abs(directWorst.gap), 1, "direct mount kept row 30 at bottom: \(directWorst.at); \(directTrace.prefix(10).joined(separator: ", "))")
        XCTAssertEqual(view(session, "direct-starts")?.props["text"], "direct-starts:0", "no premature reachstart on direct mount")

        session.presenter.press(try XCTUnwrap(view(session, "open-pushed")).id)
        until("pushed list settled at end") {
            guard let list = view(session, "pushed-list"), list.window != nil,
                  let snap = session.presenter.listHost.entries[list.id]?.snapshot else { return false }
            return !snap.atEnd && !snap.pending && snap.live
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.25))
        XCTAssertGreaterThan(pushedFrames, 0)
        XCTAssertLessThanOrEqual(abs(pushedWorst.gap), 1, "pushed route kept row 30 at bottom: \(pushedWorst.at); \(pushedTrace.prefix(10).joined(separator: ", "))")
        XCTAssertEqual(view(session, "pushed-starts")?.props["text"], "pushed-starts:0", "no premature reachstart on pushed route")
    }

    /// The fixture `key` in a window of the test host's scene, the screen's size.
    private func fixture(_ key: String) throws -> ExactSession {
        let plan = try fixturePlan(key)
        let session = ExactApp.shared.makeSession(label: "list-opens-at-end")
        sessions.append(session)
        let view = ExactView(session: session)
        let host = UIViewController()
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        until("the page is laid out") { view.window != nil && !session.presenter.views.isEmpty }
        view.fit()
        return session
    }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }
}

/// The node whose `testId` is `testId`, or nil while it is not there.
private func view(_ session: ExactSession, _ testId: String) -> NodeView? {
    session.presenter.views.values.first { $0.props["testId"] == testId }
}
#endif
