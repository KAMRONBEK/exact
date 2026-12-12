#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// LLP 1005 §Events (#3002): multi-touch `pointerdown`/`pointermove`/`pointerup`/`pointercancel`
/// across sibling nodes and on a single node with unique presenter-scoped `pointerId >= 2`,
/// while keeping `press` strictly single-pointer.
final class MultiTouchPointerIOSTests: XCTestCase {
    private final class MockTouch: UITouch {
        let target: UIView
        var point: CGPoint
        var mockPhase: UITouch.Phase = .began
        var mockType: UITouch.TouchType
        init(_ target: UIView, at point: CGPoint, type: UITouch.TouchType = .direct) {
            self.target = target
            self.point = point
            self.mockType = type
            super.init()
        }
        override var view: UIView? { target }
        override var phase: UITouch.Phase { mockPhase }
        override var type: UITouch.TouchType { mockType }
        override func location(in view: UIView?) -> CGPoint {
            target.convert(point, to: view)
        }
    }

    private final class MockEvent: UIEvent {
        var active: Set<UITouch>
        init(_ active: Set<UITouch>) { self.active = active; super.init() }
        override var allTouches: Set<UITouch>? { active }
    }

    private var window: UIWindow?

    override func tearDown() {
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func fixture() -> (Presenter, NodeView, NodeView, NodeView) {
        let p = Presenter()
        let win = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 300))
        win.rootViewController = UIViewController()
        win.rootViewController?.view.addSubview(p.viewport)
        p.viewport.frame = win.bounds
        win.isHidden = false
        window = win
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "view", "handlers": ["pointerdown", "pointermove", "pointerup", "pointercancel", "press"]],
            ["op": "create", "id": 3, "kind": "view", "handlers": ["pointerdown", "pointermove", "pointerup", "pointercancel"]],
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 400, "h": 300],
            ["op": "frame", "id": 2, "x": 0, "y": 0, "w": 150, "h": 100],
            ["op": "frame", "id": 3, "x": 160, "y": 0, "w": 150, "h": 100],
        ]))
        let root = p.views[1]!
        let a = p.views[2]!
        let b = p.views[3]!
        return (p, root, a, b)
    }

    private func hostedList(_ scene: UIWindowScene) -> (UIWindow, Presenter) {
        let p = Presenter()
        let window = UIWindow(windowScene: scene), host = UIViewController()
        window.rootViewController = host
        window.makeKeyAndVisible()
        let size = host.view.bounds.size
        p.viewport.frame = host.view.bounds
        host.view.addSubview(p.viewport)
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "list", "style": ["overflow_y": "scroll"],
             "handlers": ["pointerdown", "pointermove", "pointerup", "pointercancel"]],
            ["op": "create", "id": 3, "kind": "view"],
            ["op": "create", "id": 4, "kind": "view"],
            ["op": "children", "id": 2, "ids": [3, 4]],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0, "y": 0, "w": size.width, "h": size.height],
            ["op": "frame", "id": 2, "x": 0, "y": 0, "w": size.width, "h": size.height],
            ["op": "content", "id": 2, "w": size.width, "h": 4000],
            ["op": "frame", "id": 3, "x": 0, "y": 200, "w": size.width / 2, "h": 200],
            ["op": "frame", "id": 4, "x": size.width / 2, "y": 200, "w": size.width / 2, "h": 200],
        ]))
        return (window, p)
    }

    /// Real fingers on two cells of a scrolling list. A listener on the list alone hears each finger's down, moves
    /// and up under its own id, the second still moving after the first lifts; with a listener on each cell too,
    /// each cell hears its own finger's down and up, and the list both, after the cell.
    func testHostedListReportsBothFingersAndBubblesCellEvents() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "real touches reach UIKit") }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "injected fingers reach the list and its cells")
        }
        let touch = try TouchRunner(self)
        let (window, p) = hostedList(scene)
        defer { withExtendedLifetime(p) {} }
        let width = p.viewport.bounds.width
        let left = CGPoint(x: width / 4, y: 300), right = CGPoint(x: 3 * width / 4, y: 300)
        func finger(from start: CGPoint, legs: [(offset: CGFloat, hold: Double)]) throws -> [String: Any] {
            let at = try TouchRunner.aim(start, in: window)
            let path: [[String: Any]] = try legs.map { leg in
                let end = try TouchRunner.aim(CGPoint(x: start.x + leg.offset, y: start.y), in: window)
                return ["to": end["screen"]!, "over": 0.2, "hold": leg.hold]
            }
            return ["screen": at["screen"]!, "press": 0.2, "path": path]
        }
        // XCTest keeps the two touches on their paths when the first listed finger lifts last.
        let gesture: [String: Any] = [
            "op": "fingers",
            "fingers": [try finger(from: right, legs: [(30, 0.3), (60, 0.1)]), try finger(from: left, legs: [(30, 0.1)])],
            "display": [window.screen.bounds.width, window.screen.bounds.height],
        ]
        var events: [(node: UInt32, kind: PointerKind, id: Int, x: Double)] = []
        p.onPointer = { node, kind, sample in events.append((node, kind, sample.id, sample.clientX)) }
        touch.waitForWindow(window)
        func playGesture() throws {
            let reply = try touch.ask(gesture)
            waitFor("the list reports both lifts", facts: { "\(events)" }) {
                events.filter { $0.node == 2 && $0.kind == .up }.count >= 2
            }
            waitForMainQueue()
            XCTAssertEqual(reply["done"] as? Bool, true, "\(reply), \(events)")
        }
        try playGesture()

        XCTAssertTrue(events.allSatisfy { $0.node == 2 }, "\(events)")
        XCTAssertFalse(events.contains { $0.kind == .cancel }, "\(events)")
        let downs = events.enumerated().filter { $0.element.kind == .down }
        let ups = events.enumerated().filter { $0.element.kind == .up }
        XCTAssertEqual(downs.count, 2, "\(events)")
        XCTAssertEqual(ups.count, 2, "\(events)")
        XCTAssertEqual(Set(downs.map { $0.element.id }).count, 2, "\(events)")
        XCTAssertTrue(downs.allSatisfy { $0.element.id >= 2 }, "\(events)")
        for (x, start) in zip(downs.map { $0.element.x }.sorted(), [left.x, right.x]) {
            XCTAssertEqual(x, Double(start), accuracy: 1, "\(events)")
        }
        let firstUp = try XCTUnwrap(ups.first, "\(events)")
        for (downIndex, down) in downs {
            XCTAssertLessThan(downIndex, firstUp.offset, "\(events)")
            let firstLeg = (down.x - 1)...(down.x + 31)
            XCTAssertTrue(events.prefix(firstUp.offset).filter { $0.id == down.id }.allSatisfy { firstLeg.contains($0.x) }, "\(events)")
            let lifts = ups.filter { $0.element.id == down.id }
            XCTAssertEqual(lifts.count, 1, "\(events)")
            let lift = try XCTUnwrap(lifts.first, "\(events)")
            XCTAssertTrue(events.indices.contains { index in
                downIndex < index && index < lift.offset && events[index].kind == .move && events[index].id == down.id
            }, "\(events)")
        }
        let last = try XCTUnwrap(events.last, "\(events)")
        XCTAssertEqual(last.kind, .up, "\(events)")
        XCTAssertNotEqual(last.id, firstUp.element.id, "\(events)")
        let survivorDown = try XCTUnwrap(downs.first { $0.element.id == last.id }?.element, "\(events)")
        XCTAssertTrue(events.dropFirst(firstUp.offset + 1).contains {
            $0.kind == .move && $0.id == last.id && $0.x > survivorDown.x + 31
        }, "\(events)")

        let cells: [UInt32] = [3, 4]
        for cell in cells { p.views[cell]?.handlers = ["pointerdown", "pointerup"] }
        events.removeAll()
        try playGesture()

        XCTAssertFalse(events.contains { $0.kind == .cancel }, "\(events)")
        let listEdges = events.filter { $0.node == 2 && ($0.kind == .down || $0.kind == .up) }
        XCTAssertEqual(listEdges.count, 4, "\(events)")
        let eventsBeforeFirstUp = events.prefix { $0.kind != .up }
        var cellIds: [Int] = []
        for cell in cells {
            XCTAssertTrue(eventsBeforeFirstUp.contains { $0.node == cell && $0.kind == .down }, "\(events)")
            let cellEvents = events.filter { $0.node == cell }
            XCTAssertEqual(cellEvents.map { $0.kind }, [.down, .up], "\(events)")
            let id = try XCTUnwrap(cellEvents.first?.id, "\(events)")
            XCTAssertGreaterThanOrEqual(id, 2, "\(events)")
            XCTAssertTrue(cellEvents.allSatisfy { $0.id == id }, "\(events)")
            cellIds.append(id)
            for kind in [PointerKind.down, .up] {
                XCTAssertEqual(events.filter { $0.kind == kind && $0.id == id }.map { $0.node }, [cell, 2], "\(events)")
            }
        }
        XCTAssertEqual(Set(cellIds).count, 2, "\(events)")
    }

    /// A listener above two cells hears a cancelled finger's `pointercancel` under that finger's id, and the other
    /// finger through to its up. Mock touches: UIKit cancels a touch only for the system.
    func testAncestorKeepsTrackingTheSecondFingerAfterTheFirstIsCancelled() throws {
        let (p, root, a, b) = fixture()
        root.handlers = ["pointerdown", "pointermove", "pointerup", "pointercancel"]
        a.handlers = []
        b.handlers = []
        var events: [(UInt32, PointerKind, Int)] = []
        p.onPointer = { id, kind, sample in events.append((id, kind, sample.id)) }
        let recognizer = try XCTUnwrap(root.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)

        let first = MockTouch(a, at: CGPoint(x: 20, y: 20))
        let second = MockTouch(b, at: CGPoint(x: 20, y: 20))
        let both = MockEvent([first, second])
        recognizer.touchesBegan([first], with: MockEvent([first]))
        recognizer.touchesBegan([second], with: both)
        first.mockPhase = .moved
        first.point.x += 10
        recognizer.touchesMoved([first], with: both)
        second.mockPhase = .moved
        second.point.x += 10
        recognizer.touchesMoved([second], with: both)
        first.mockPhase = .cancelled
        recognizer.touchesCancelled([first], with: both)
        XCTAssertNotEqual(recognizer.state, .failed, "\(events)")
        XCTAssertFalse(recognizer.idle, "\(events)")

        let remaining = MockEvent([second])
        second.point.x += 10
        recognizer.touchesMoved([second], with: remaining)
        second.mockPhase = .ended
        recognizer.touchesEnded([second], with: remaining)
        XCTAssertTrue(recognizer.idle, "\(events)")
        XCTAssertEqual(events.map { "\($0.0):\($0.1):\($0.2)" }, [
            "1:down:2",
            "1:down:3",
            "1:move:2",
            "1:move:3",
            "1:cancel:2",
            "1:move:3",
            "1:up:3",
        ])
    }

    func testSiblingBoxesGetDistinctPresenterScopedPointerIdsAndIndependentLifecycles() throws {
        let (p, _, a, b) = fixture()
        XCTAssertTrue(a.isMultipleTouchEnabled)
        XCTAssertTrue(b.isMultipleTouchEnabled)
        var events: [(UInt32, PointerKind, Int)] = []
        p.onPointer = { id, kind, sample in events.append((id, kind, sample.id)) }
        let recA = try XCTUnwrap(a.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)
        let recB = try XCTUnwrap(b.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)

        let t1 = MockTouch(a, at: CGPoint(x: 20, y: 20))
        let t2 = MockTouch(b, at: CGPoint(x: 20, y: 20))
        recA.touchesBegan([t1], with: MockEvent([t1]))
        recB.touchesBegan([t2], with: MockEvent([t1, t2]))

        t2.mockPhase = .moved
        t2.point = CGPoint(x: 40, y: 30)
        recB.touchesMoved([t2], with: MockEvent([t1, t2]))

        // Lifting t1 on A must not affect t2 on B.
        t1.mockPhase = .ended
        recA.touchesEnded([t1], with: MockEvent([t1, t2]))
        XCTAssertTrue(recA.idle)
        XCTAssertFalse(recB.idle)

        t2.mockPhase = .moved
        t2.point = CGPoint(x: 55, y: 35)
        recB.touchesMoved([t2], with: MockEvent([t2]))
        t2.mockPhase = .ended
        recB.touchesEnded([t2], with: MockEvent([t2]))
        XCTAssertTrue(recB.idle)

        XCTAssertEqual(events.map { "\($0.0):\($0.1):\($0.2)" }, [
            "2:down:2",
            "3:down:3",
            "3:move:3",
            "2:up:2",
            "3:move:3",
            "3:up:3",
        ])
    }

    func testTwoFingersOnSameNodeStayIndependentAndKeepPressSinglePointer() throws {
        let (p, _, a, _) = fixture()
        var events: [(UInt32, PointerKind, Int)] = []
        var presses: [UInt32] = []
        p.onPointer = { id, kind, sample in events.append((id, kind, sample.id)) }
        p.onPress = { id in presses.append(id) }
        let recA = try XCTUnwrap(a.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)

        let t1 = MockTouch(a, at: CGPoint(x: 20, y: 20))
        let t2 = MockTouch(a, at: CGPoint(x: 80, y: 20))
        recA.touchesBegan([t1], with: MockEvent([t1]))
        a.touchesBegan([t1], with: MockEvent([t1]))

        // Second finger lands on the same node: gets pointerId 3 and must not clobber t1's pressContact.
        recA.touchesBegan([t2], with: MockEvent([t1, t2]))
        a.touchesBegan([t2], with: MockEvent([t1, t2]))
        XCTAssertTrue(a.hasPressContact)

        // Lifting t2 fires pointerup for 3, keeps recognizer ready (not failed), and does not fire press.
        t2.mockPhase = .ended
        recA.touchesEnded([t2], with: MockEvent([t1, t2]))
        a.touchesEnded([t2], with: MockEvent([t1, t2]))
        XCTAssertEqual(presses, [])
        XCTAssertNotEqual(recA.state, .failed)
        XCTAssertFalse(recA.idle)

        // Lifting t1 fires pointerup for 2 and completes the single-pointer press once.
        t1.mockPhase = .ended
        recA.touchesEnded([t1], with: MockEvent([t1]))
        a.touchesEnded([t1], with: MockEvent([t1]))
        XCTAssertTrue(recA.idle)
        XCTAssertEqual(presses, [2])
        XCTAssertEqual(events.map { "\($0.0):\($0.1):\($0.2)" }, [
            "2:down:2",
            "2:down:3",
            "2:up:3",
            "2:up:2",
        ])
    }

    func testPrimaryStatusAcrossSiblingTouchesThirdTouchAndContextMenu() throws {
        let (p, _, a, b) = fixture()
        a.handlers.insert("contextmenu")
        var events: [String] = []
        p.onPointer = { id, kind, sample in events.append("\(id):\(kind):\(sample.type):\(sample.isPrimary)") }
        p.onClipboard = { id, kind, line in
            if kind == 10 { events.append("\(id):contextmenu:\(line.split(separator: ",").last ?? "")") }
        }
        let recA = try XCTUnwrap(a.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)
        let recB = try XCTUnwrap(b.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)

        // Two touches on sibling nodes: first is primary, second is secondary.
        // UIKit's event lists every touch down, a held one as stationary.
        let t1 = MockTouch(a, at: CGPoint(x: 20, y: 20))
        let t2 = MockTouch(b, at: CGPoint(x: 20, y: 20))
        recA.touchesBegan([t1], with: MockEvent([t1]))
        t1.mockPhase = .stationary
        recB.touchesBegan([t2], with: MockEvent([t1, t2]))
        t2.mockPhase = .stationary

        // Lifting the primary leaves the second non-primary; a third touch down is also non-primary.
        t1.mockPhase = .ended
        recA.touchesEnded([t1], with: MockEvent([t1, t2]))
        let t3 = MockTouch(a, at: CGPoint(x: 30, y: 20))
        recA.touchesBegan([t3], with: MockEvent([t2, t3]))
        t3.mockPhase = .stationary

        // A pencil is primary of its own type even while touches are held; a second pencil is not; indirect pointer is always primary.
        let pen1 = MockTouch(a, at: CGPoint(x: 40, y: 20), type: .pencil)
        let pen2 = MockTouch(b, at: CGPoint(x: 40, y: 20), type: .pencil)
        let mouse = MockTouch(a, at: CGPoint(x: 50, y: 20), type: .indirectPointer)
        recA.touchesBegan([pen1], with: MockEvent([t2, t3, pen1]))
        pen1.mockPhase = .stationary
        recB.touchesBegan([pen2], with: MockEvent([t2, t3, pen1, pen2]))
        pen2.mockPhase = .stationary
        recA.touchesBegan([mouse], with: MockEvent([t2, t3, pen1, pen2, mouse]))

        // Lift all held contacts, then a new touch becomes primary again.
        for (touch, rec) in [(t2, recB), (t3, recA), (pen1, recA), (pen2, recB), (mouse, recA)] {
            touch.mockPhase = .ended
            rec.touchesEnded([touch], with: MockEvent([touch]))
        }
        let t4 = MockTouch(b, at: CGPoint(x: 25, y: 25))
        recB.touchesBegan([t4], with: MockEvent([t4]))
        t4.mockPhase = .ended
        recB.touchesEnded([t4], with: MockEvent([t4]))

        // Context menu always reports isPrimary=false.
        a.deliverContext(at: CGPoint(x: 20, y: 20))

        XCTAssertEqual(events, [
            "2:down:touch:true",
            "3:down:touch:false",
            "2:up:touch:true",
            "2:down:touch:false",
            "2:down:pen:true",
            "3:down:pen:false",
            "2:down:mouse:true",
            "3:up:touch:false",
            "2:up:touch:false",
            "2:up:pen:true",
            "3:up:pen:false",
            "2:up:mouse:true",
            "3:down:touch:true",
            "3:up:touch:true",
            "2:contextmenu:false",
        ])
    }

    func testOneOfTwoTouchesLandingInOneEventIsPrimary() throws {
        let (p, _, a, b) = fixture()
        var downs: [UInt32: Bool] = [:]
        p.onPointer = { id, kind, sample in if kind == .down { downs[id] = sample.isPrimary } }
        let recA = try XCTUnwrap(a.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)
        let recB = try XCTUnwrap(b.gestureRecognizers?.first { $0 is PointerRecognizer } as? PointerRecognizer)
        let t1 = MockTouch(a, at: CGPoint(x: 20, y: 20)), t2 = MockTouch(b, at: CGPoint(x: 20, y: 20))
        let both = MockEvent([t1, t2])
        recB.touchesBegan([t2], with: both)
        recA.touchesBegan([t1], with: both)
        XCTAssertEqual(downs.count, 2)
        XCTAssertEqual(downs.values.filter { $0 }.count, 1, "\(downs)")
        // Each delivery of a touch decides alike, whichever recognizer hears it first.
        XCTAssertEqual(t1.isPrimary(in: both), downs[2])
        XCTAssertEqual(t2.isPrimary(in: both), downs[3])
    }
}
#endif
