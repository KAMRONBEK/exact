#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

final class InlineFrameIOSTests: XCTestCase {
    func testEmptyRunHasAnEncodableFrameAtItsInsertionPoint() throws { try checkEdgeCase("empty") }
    func testSmallRunUsesItsOwnFontMetrics() throws { try checkEdgeCase("small") }
    func testHangingSpaceDoesNotAddAClientRect() throws { try checkEdgeCase("wrap") }
    func testPaddedRunAnswersItsBorderBox() throws { try checkEdgeCase("padded") }
    func testBoxAroundBoxesAnswersItsBorderBox() throws { try checkEdgeCase("nested") }
    func testEmptyPaddedRunAnswersItsBorderBox() throws { try checkEdgeCase("padded-empty") }
    func testRightToLeftWrappedRunAnswersItsBorderBox() throws { try checkEdgeCase("rtl-wrap") }

    private func checkEdgeCase(_ name: String) throws {
        let session = ExactApp.shared.makeSession(label: "inline-edge")
        defer { session.destroy() }
        XCTAssertNil(session.boot(plan: try InlineFrameFixture.plan(), size: CGSize(width: 600, height: 400)).error)
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 600, height: 400))
        let view = ExactView(session: session)
        view.frame = window.bounds
        window.addSubview(view)
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        window.layoutIfNeeded()
        try InlineFrameFixture.check(name, session: session)
    }

    func testAgentInlineContextRequestIgnoresDisabledOnTheParagraph() throws {
        let session = ExactApp.shared.makeSession(label: "inline-context"), p = session.presenter
        defer { session.destroy() }
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
        p.viewport.frame = window.bounds
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "text", "props": ["disabled": "true"], "handlers": ["contextmenu"], "style": ["font_size": 18.0]],
            ["op": "children", "id": 1, "ids": [2]], ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 400, "h": 800],
            ["op": "frame", "id": 2, "x": 20, "y": 100, "w": 300, "h": 28],
        ]))
        var style = InlineStyle()
        try style.set("font_size", .number(18))
        p.applyParagraph(2, [InlineText(id: 3, parent: 2, props: ["text": "Help", "href": "#help"], style: style, handlers: ["press"], paints: true)])
        window.layoutIfNeeded()
        let agent = Agent(session: session), id = NSNumber(value: 3)
        var contexts: [UInt32] = [], presses: [UInt32] = []
        p.onClipboard = { id, kind, _ in if kind == 10 { contexts.append(id) } }
        p.onPress = { presses.append($0) }
        let reply = agent.tap(["id": id, "contextmenu": true])
        XCTAssertNil(reply["error"], "\(reply)")
        XCTAssertEqual(contexts, [2])
        XCTAssertNotNil(agent.tap(["id": id])["error"], "an ordinary press retains the raw disabled check")
        XCTAssertEqual(presses, [])
        p.views[2]?.props["inert"] = "true"
        XCTAssertNotNil(agent.tap(["id": id, "contextmenu": true])["error"])
        XCTAssertEqual(contexts, [2])
    }

    func testLayoutListsTheWrappedRunUnionAfterScroll() throws {
        let session = ExactApp.shared.makeSession(label: "inline-frame-ios")
        defer { session.destroy() }
        let p = session.presenter
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 600, height: 400))
        p.viewport.frame = window.bounds
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "text", "style": ["font_size": 16.0, "line_height": "20px"]],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 600, "h": 1000],
            ["op": "frame", "id": 2, "x": 24, "y": 24, "w": 260, "h": 60],
        ]))
        var style = InlineStyle()
        try style.set("font_size", .number(16))
        try style.set("line_height", .string("20px"))
        p.applyParagraph(2, [
            InlineText(id: 3, parent: 2, props: ["text": "Before this, please read "], style: style, handlers: [], paints: true),
            InlineText(id: 4, parent: 2, props: ["text": "see the earlier fix in pull request twelve", "id": "link"], style: style, handlers: [], paints: true),
            InlineText(id: 5, parent: 2, props: ["text": " after it."], style: style, handlers: [], paints: true),
        ])
        window.layoutIfNeeded()
        p.viewport.contentSize = CGSize(width: 600, height: 1000)
        let paragraph = try XCTUnwrap(p.views[2]), run = try XCTUnwrap(p.inlineText(4))
        let agent = Agent(session: session)
        for top in [CGFloat(0), 25] {
            p.viewport.setContentOffset(CGPoint(x: 0, y: top), animated: false)
            let fragments = paragraph.inlineRects(run)
            XCTAssertEqual(fragments.count, 2)
            let expected = fragments.map { agent.box(paragraph, region: $0) }.reduce(CGRect.null) { $0.union($1) }
            let rows = try XCTUnwrap(agent.layout()["nodes"] as? [[String: Any]])
            let row = try XCTUnwrap(rows.first { ($0["id"] as? Int) == 4 }, "layout lists inline runs")
            for (key, want) in zip(["x", "y", "w", "h"], [expected.minX, expected.minY, expected.width, expected.height]) {
                XCTAssertEqual(try XCTUnwrap(row[key] as? Double), Double(want), accuracy: 0.01)
            }
        }
    }

    /// Bulk `layout` (`inlineLayout()`) applies `PresentedScrolls.shift` to
    /// inline runs during an animated scroll, matching targeted `layout`.
    func testBulkLayoutAppliesPresentedScrollShiftToInlineRuns() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "a running scroll's presentation layer requires a window in a scene")
        }
        let session = ExactApp.shared.makeSession(label: "inline-presented-scroll-ios")
        defer { session.destroy() }
        let view = ExactView(session: session), hostVC = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = hostVC
        window.makeKeyAndVisible()
        hostVC.view.addSubview(view)
        defer { window.isHidden = true }
        XCTAssertNil(session.boot(plan: try InlineFrameFixture.plan(), size: CGSize(width: 600, height: 120)).error)
        view.frame = CGRect(x: 0, y: 0, width: 600, height: 120)
        view.layoutIfNeeded()

        let p = session.presenter
        let run = try XCTUnwrap(p.inlineOwners.keys.compactMap { p.inlineText($0) }.first { $0.props["testId"] == "padded" })
        let owner = try XCTUnwrap(p.textHost(run.id))
        let scroller = p.viewport
        scroller.contentInsetAdjustmentBehavior = .never
        func until(_ why: String, _ ready: () -> Bool) {
            let limit = Date(timeIntervalSinceNow: 5)
            while !ready(), Date() < limit { RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.01)) }
            XCTAssertTrue(ready(), why)
        }
        until("fixture content exceeds the 120 pt viewport") {
            scroller.contentSize.height > scroller.bounds.height + 100
        }
        let travel = min(CGFloat(120), scroller.contentSize.height - scroller.bounds.height - 10)
        XCTAssertGreaterThan(travel, 80, "enough vertical scroll range for an animated shift")
        scroller.setContentOffset(.zero, animated: false)

        let agent = Agent(session: session)
        func bulkY(_ id: Int) throws -> Double {
            let rows = try XCTUnwrap(agent.layout()["nodes"] as? [[String: Any]])
            let row = try XCTUnwrap(rows.first { ($0["id"] as? Int) == id })
            return try XCTUnwrap(row["y"] as? Double)
        }
        func targetedY(_ id: Int) throws -> Double {
            let reply = agent.layout(["id": id])
            let node = try XCTUnwrap(reply["node"] as? [String: Any], "\(reply)")
            let space = try XCTUnwrap(node["space"] as? [String: Any], "\(node)")
            let viewport = try XCTUnwrap(space["viewport"] as? [String: Any], "\(space)")
            return try XCTUnwrap(viewport["y"] as? Double, "\(viewport)")
        }
        let id = Int(run.id)
        let startY = try bulkY(id)
        XCTAssertEqual(startY, try targetedY(id), accuracy: 0.01)

        // Hold an in-flight bounds animation at startBounds while the model sits at +travel.
        let startBounds = scroller.bounds
        scroller.contentOffset.y = startBounds.minY + travel
        let motion = CABasicAnimation(keyPath: "bounds")
        motion.fromValue = NSValue(cgRect: startBounds)
        motion.toValue = NSValue(cgRect: scroller.bounds)
        motion.duration = 10
        motion.speed = 0
        motion.timeOffset = 0
        motion.fillMode = .both
        motion.isRemovedOnCompletion = false
        scroller.layer.add(motion, forKey: "inline-test-scroll")
        defer { scroller.layer.removeAllAnimations() }
        until("presentation layer holds start offset") {
            abs((scroller.layer.presentation()?.bounds.minY ?? .nan) - startBounds.minY) < 0.5
        }

        let shift = PresentedScrolls(p.viewport).shift(of: owner)
        XCTAssertEqual(shift.y, travel, accuracy: 0.5, "presentation layer trails model offset by \(travel) pt")
        let animatedTargetedY = try targetedY(id)
        let animatedBulkY = try bulkY(id)
        XCTAssertEqual(animatedTargetedY, startY, accuracy: 0.5, "shown inline run stays near start position while animating")
        XCTAssertEqual(animatedBulkY, animatedTargetedY, accuracy: 0.01, "bulk inlineLayout matches targeted layout during an animated scroll")

        scroller.layer.removeAllAnimations()
        until("presentation layer lands on model offset") { scroller.layer.presentation()?.bounds == scroller.bounds }
        let landedBulkY = try bulkY(id)
        XCTAssertEqual(landedBulkY, startY - Double(travel), accuracy: 0.5)
        XCTAssertEqual(landedBulkY, try targetedY(id), accuracy: 0.01)
    }
}
#endif
