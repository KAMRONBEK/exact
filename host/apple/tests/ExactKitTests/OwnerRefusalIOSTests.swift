#if os(iOS)
@testable import ExactCore
@testable import ExactKit
@testable import ExactNavigation
import UIKit
import XCTest

/// A refused runtime call costs one telling (`changesNothing` skips full presentation while logging the error),
/// rolls back view geometry, owner updates and native target records, and never re-enters `owners.publish()`.
@MainActor
final class OwnerRefusalIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sessions: [ExactSession] = []
    private var sessionView: ExactView?

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        sessionView = nil
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func fixture() throws -> ExactSession {
        let env = ProcessInfo.processInfo.environment
        let path = try XCTUnwrap(env["EXACT_FIXTURE_PLAN"], "build.mjs --test --ios compiles EXACT_FIXTURE_PLAN")
        let plan = try Data(contentsOf: URL(fileURLWithPath: path))
        let session = ExactApp.shared.makeSession(label: "owner-refusal")
        sessions.append(session)
        let view = ExactView(session: session)
        sessionView = view
        let host = UIViewController()
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        let size = window.bounds.size
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        XCTAssertNil(session.boot(plan: plan, size: size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        let deadline = Date().addingTimeInterval(5)
        while session.presenter.navigation.primaryOwner == nil, Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
        return session
    }

    func testARefusedOwnerCallDoesNotReenterApplyOrSpin() throws {
        let session = try fixture()
        let owners = session.presenter.owners
        let deadline = Date().addingTimeInterval(5)
        while (owners.told.isEmpty || Agent(session: session).nativeInFlight()) && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
        XCTAssertFalse(owners.told.isEmpty)
        // Pause the fixture's wall clock so periodic timer/progress ticks cannot mask or confound
        // whether a refused owner call re-enters presentation or owner publication.
        session.clock = session.now()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))

        // A real runtime refusal carries `refused == true` and an error string; `changesNothing` must skip
        // full presentation so `applyUnlessEmpty` logs it without re-publishing owners in a tight loop.
        let refused = session.runtime.blocks(Data([0xFF]))
        XCTAssertTrue(refused.refused)
        XCTAssertNotNil(refused.error)
        XCTAssertTrue(session.changesNothing(refused), "an empty refused error batch must not trigger a presentation pass")

        var skippedLogs = 0
        session.onSkippedLogForTests = { _, _ in skippedLogs += 1 }
        defer { session.onSkippedLogForTests = nil }
        let appliedBefore = session.appliedBatches
        let takesBefore = owners.testTakeCount
        owners.applyFromOwners(resizedOwners: []) { session.applyUnlessEmpty(refused, scrolled: true) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        XCTAssertEqual(skippedLogs, 1, "the refused batch still passes through logSkipped")
        XCTAssertEqual(session.appliedBatches, appliedBefore, "no presentation pass runs for a refused empty batch")
        XCTAssertEqual(owners.testTakeCount, takesBefore, "a refused call must not re-publish and retry at once")
    }

    func testARefusedCallRollsBackNativeTargetRecordsAndViewGeometry() throws {
        let session = try fixture()
        let view = try XCTUnwrap(sessionView)
        let owners = session.presenter.owners
        let targetView = UIView(frame: CGRect(x: 10, y: 20, width: 80, height: 40))
        view.addSubview(targetView)
        let registration = try ExactNativeTarget.register(name: "panel", view: targetView, in: session)
        defer { withExtendedLifetime(registration) {} }

        let deadline = Date().addingTimeInterval(5)
        while Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
            if ExactNativeTarget.changed(in: session).isEmpty { break }
        }

        // Moving the registered view yields a pending native target record; a refused owner take must restore `told`.
        targetView.frame = CGRect(x: 30, y: 40, width: 120, height: 60)
        let records = owners.takeChanges()
        XCTAssertFalse(records.isEmpty)
        XCTAssertTrue(ExactNativeTarget.changed(in: session).isEmpty, "takeChanges advanced target told")
        var bad = Runtime.ViewChange()
        bad.size = .zero
        bad.blocks = records
        let appliedBefore = session.appliedBatches
        XCTAssertTrue(session.view(bad), "empty viewport size refuses the change whole")
        owners.callRefused()
        XCTAssertEqual(session.appliedBatches, appliedBefore, "refused view change skips presentation")
        XCTAssertFalse(ExactNativeTarget.changed(in: session).isEmpty, "callRefused restores target told so the next telling sends it")

        // A refused `ExactView.fitSession` (busy during re-entrant owner callback) must roll back `lastSize`
        // so the subsequent layout at the new width actually reports the new viewport width.
        let fullWidth = view.bounds.width
        let halfFrame = CGRect(x: 0, y: 0, width: floor(fullWidth / 2), height: view.bounds.height)
        Owner.shared.sync {
            Owner.shared.callMain {
                MainActor.assumeIsolated {
                    view.frame = halfFrame
                    view.layoutIfNeeded()
                }
            }
        }
        XCTAssertEqual(try XCTUnwrap(session.committedViewportSize).width, fullWidth, accuracy: 0.5,
                       "busy fitSession did not commit the half width")
        // Triggering layout again at the same halfFrame must now commit it because `lastSize` was rolled back.
        view.setNeedsLayout()
        view.layoutIfNeeded()
        XCTAssertEqual(try XCTUnwrap(session.committedViewportSize).width, halfFrame.width, accuracy: 0.5,
                       "rolled-back lastSize allows the next layout pass to report the half width")
    }
}
#endif
