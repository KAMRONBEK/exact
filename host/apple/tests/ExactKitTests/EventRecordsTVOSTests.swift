// LLP 1021 D2 (#2778): tvOS's agent tap and remote Select both report
// detail 0 and pointerType "", even when Agent.tap delivers a point.
#if os(tvOS)
import UIKit
import XCTest
@testable import ExactKit

final class EventRecordsTVOSTests: XCTestCase {
    private final class SelectPress: UIPress {
        override var type: UIPress.PressType { .select }
    }

    private var session: ExactSession?
    private var window: UIWindow?

    override func tearDown() {
        session?.presenter.reset()
        session?.destroy()
        session = nil
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func boot() throws -> ExactSession {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_EVENT_RECORDS_PLAN"],
                                 "EXACT_EVENT_RECORDS_PLAN points at compiled tests/fixtures/event-records.contract")
        let s = ExactApp.shared.makeSession(label: "event-records-tvos")
        session = s
        let w = UIWindow(frame: CGRect(x: 0, y: 0, width: 1920, height: 1080))
        let host = UIViewController()
        w.rootViewController = host
        let view = ExactView(session: s)
        view.frame = w.bounds
        host.view.addSubview(view)
        w.makeKeyAndVisible()
        window = w
        XCTAssertNil(s.boot(plan: try Data(contentsOf: URL(fileURLWithPath: path)), size: w.bounds.size).error)
        view.layoutIfNeeded()
        waitForMainQueue()
        return s
    }

    private func node(_ s: ExactSession, _ testId: String) throws -> NodeView {
        try XCTUnwrap(s.presenter.views.values.first { $0.props["testId"] == testId }, testId)
    }

    private func log(_ s: ExactSession, _ testId: String) -> String {
        s.presenter.views.values.first { $0.props["testId"] == testId }?.props["text"] ?? ""
    }

    func testAgentTapAndRemoteSelectReportZeroDetailAndEmptyPointerType() throws {
        let s = try boot()
        let custom = try node(s, "custom")
        let alertOpener = try node(s, "alert-opener")
        let inlineID = try XCTUnwrap(s.presenter.inlineOwners.keys.first { s.presenter.inlineText($0)?.props["testId"] == "inline-span" })

        let customReply = Agent(session: s).tap(["id": Int(custom.id)])
        XCTAssertEqual(customReply["tapped"] as? Int, Int(custom.id), "\(customReply)")
        XCTAssertNotNil(customReply["at"], "a point tap carries coordinates while reporting detail 0 on tvOS")

        let inlineReply = Agent(session: s).tap(["id": NSNumber(value: inlineID)])
        XCTAssertEqual(inlineReply["tapped"] as? Int, Int(inlineID), "\(inlineReply)")

        let openerReply = Agent(session: s).tap(["id": Int(alertOpener.id)])
        XCTAssertEqual(openerReply["tapped"] as? Int, Int(alertOpener.id), "\(openerReply)")

        custom.pressesBegan([SelectPress()], with: nil)
        waitForMainQueue()

        XCTAssertEqual(log(s, "press-log"), [
            "custom:0:",
            "inline:0:",
            "alert-opener:0:",
            "custom:0:",
        ].joined(separator: ";") + ";")
    }
}
#endif
