// @ref LLP 1094.002 D5, D6 — AppKit spring loading where views overlap and sessions end, and the agent's drags from
// outside the window: over an editor that is not editable, over a native switch, and held across a changed value.
#if os(macOS)
import AppKit
import XCTest
@testable import ExactKit

final class SpringLoadMacTests: XCTestCase {
    private var fixtures: [TableFixture] = []

    override func tearDown() {
        fixtures.forEach { $0.close() }
        fixtures = []
        SpringLoadMac.reset()
        super.tearDown()
    }

    private func fixture(_ source: String) throws -> TableFixture {
        let made = try TableFixture(count: 1, size: CGSize(width: 480, height: 320), table: true, source: source)
        fixtures.append(made)
        return made
    }

    private func slot(_ session: ExactSession, _ name: String) throws -> Any? {
        let state = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(session.agent(#"{"op":"state"}"#).utf8)) as? [String: Any])
        return (state["slots"] as? [String: Any])?[name]
    }

    private func node(_ presenter: Presenter, _ testId: String) throws -> NodeView {
        try XCTUnwrap(presenter.views.values.first { $0.props["testId"] == testId }, "missing \(testId)")
    }

    private func words(at point: NSPoint, in window: NSWindow, sequence: Int) -> MockDraggingInfo {
        let board = NSPasteboard(name: .init("exact-spring-\(UUID().uuidString)"))
        board.clearContents()
        let item = NSPasteboardItem()
        item.setString("words", forType: .string)
        board.writeObjects([item])
        return MockDraggingInfo(board: board, location: point, window: window, sequence: sequence)
    }

    private static let springRow = """
    component App
      state opened = 0
      action open
        opened = opened + 1
      view
        column width="100%" height="100%"
          list virtualized=true estimated-item-height=56 flex=1 width="100%" testId="rows"
            for r in [0] key=`k${r}`
              button press=open springload=true testId="row-0" height=56 width="100%"
                text "Row"
          box testId="cover" position="absolute" top=0 left=0 width=240 height=56 background-color="-exact-fill"

    """

    func testARowAViewCoversDoesNotSpringWhereItIsCovered() throws {
        let rows = try fixture(Self.springRow)
        let clip = try XCTUnwrap(rows.clip as? DropClipView)
        let cover = try node(rows.presenter, "cover")
        let row = rows.table.convert(rows.table.rect(ofRow: 0), to: nil)
        let covered = cover.convert(NSPoint(x: cover.bounds.midX, y: cover.bounds.midY), to: nil)
        XCTAssertTrue(row.contains(covered), "the cover lies over the row")
        XCTAssertEqual(clip.springLoadingEntered(words(at: covered, in: rows.window, sequence: 70)), [], "the covered half finds no row")
        let exposed = words(at: NSPoint(x: row.maxX - 40, y: row.midY), in: rows.window, sequence: 71)
        XCTAssertEqual(clip.springLoadingEntered(exposed), .enabled)
        clip.springLoadingActivated(true, draggingInfo: exposed)
        rows.settle()
        XCTAssertEqual(try slot(rows.session, "opened") as? Int, 1, "the exposed half presses the row once")
    }

    func testASessionThatEndsLeavesAnotherWindowsSpringArmed() throws {
        let a = try fixture(Self.springRow), b = try fixture(Self.springRow)
        let clip = try XCTUnwrap(a.clip as? DropClipView)
        let row = a.table.convert(a.table.rect(ofRow: 0), to: nil)
        let held = words(at: NSPoint(x: row.maxX - 40, y: row.midY), in: a.window, sequence: 72)
        XCTAssertEqual(clip.springLoadingEntered(held), .enabled)
        b.close()
        fixtures.removeAll { $0 === b }
        clip.springLoadingActivated(true, draggingInfo: held)
        a.settle()
        XCTAssertEqual(try slot(a.session, "opened") as? Int, 1, "the other window's end left this spring armed")
        let again = words(at: NSPoint(x: row.maxX - 40, y: row.midY), in: a.window, sequence: 73)
        XCTAssertEqual(clip.springLoadingEntered(again), .enabled)
        SpringLoadMac.reset(of: a.presenter)
        clip.springLoadingActivated(true, draggingInfo: again)
        a.settle()
        XCTAssertEqual(try slot(a.session, "opened") as? Int, 1, "its own session's reset ends it")
    }

    /// A spring-loadable node that hears `dragenter` or `dragover` paints its own hover, so AppKit's spring-loading
    /// highlight draws nothing over it, whether or not it takes drops; a node that hears neither still shows it, `drop`
    /// or not (LLP 1094.002 D5).
    func testASpringLoadableNodeThatPaintsItsHoverDrawsNoSpringHighlight() throws {
        let page = try fixture("""
        component App
          state drops = 0
          state hovers = 0
          action took(e: DragEvent)
            drops = drops + 1
          action hovered(e: DragEvent)
            hovers = hovers + 1
          view
            column width="100%" height="100%"
              list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
                for r in [0] key=`k${r}`
                  text "Row" height=56
              button testId="zone" drop=took dropAccept="text/plain" dragenter=hovered springload=true width=300 height=56
                text "Zone"
              button testId="hover" dragover=hovered springload=true width=300 height=56
                text "Hover"
              button testId="plain-zone" drop=took dropAccept="text/plain" springload=true width=300 height=56
                text "Plain zone"
              button testId="spring" springload=true width=300 height=56
                text "Spring"

        """)
        let clip = try XCTUnwrap(page.presenter.viewport.contentView as? DropClipView)
        var sequence = 97
        func highlight(over testId: String) throws -> NSSpringLoadingHighlight {
            let view = try node(page.presenter, testId)
            sequence += 1
            let info = words(at: view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil), in: page.window, sequence: sequence)
            info.mockSpringHighlight = .standard
            XCTAssertEqual(clip.springLoadingEntered(info), .enabled, testId)
            clip.springLoadingHighlightChanged(info)
            defer {
                clip.springLoadingExited(info)
                XCTAssertEqual(view.springLoadingHighlight, NSSpringLoadingHighlight.none, testId)
            }
            return view.springLoadingHighlight
        }
        XCTAssertEqual(try highlight(over: "zone"), NSSpringLoadingHighlight.none, "a drop target that paints its hover draws no highlight")
        XCTAssertEqual(try highlight(over: "hover"), NSSpringLoadingHighlight.none, "nor does a node that paints its hover and takes no drops")
        XCTAssertEqual(try highlight(over: "plain-zone"), NSSpringLoadingHighlight.standard, "a drop target that paints no hover shows AppKit's")
        XCTAssertEqual(try highlight(over: "spring"), NSSpringLoadingHighlight.standard, "as does a node that only springs")
    }

    func testTheAgentDropsTextOverAnEditorThatIsNotEditableOnItsContainer() throws {
        let page = try fixture("""
        component App
          state drops = 0
          state locked = true
          action took(e: DragEvent)
            drops = drops + 1
          view
            column width="100%" height="100%"
              list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
                for r in [0] key=`k${r}`
                  text "Row" height=56
              box testId="zone" drop=took dropAccept="text/plain" width=300 height=120
                textarea testId="ta" value="keep" readonly=locked width=200 height=60
              textarea testId="owned" value="keep" drop=took dropAccept="none" width=200 height=60

        """)
        let agent = Agent(session: page.session)
        let editor = try node(page.presenter, "ta")
        let readOnly = agent.tap(["id": Int(editor.id), "drop": [] as [String], "text": "words"])
        XCTAssertNil(readOnly["error"], "\(readOnly)")
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 1, "the container takes text over an editor that is not editable")
        try XCTUnwrap(editor.textArea).isEditable = true
        let editable = agent.tap(["id": Int(editor.id), "drop": [] as [String], "text": "words"])
        XCTAssertNotNil(editable["error"], "an editable editor inserts the text itself: \(editable)")
        XCTAssertNil(editable["refused"], "the editor's handoff is no refusal: \(editable)")
        // A field that keeps the drag is the platform's cancel, never a refusal, whatever the drag carries (LLP 1094.002 D3)
        let custom = agent.tap(["id": Int(editor.id), "drop": [] as [String], "items": [["type": "x-exact/landmark", "data": "7"]]])
        XCTAssertNotNil(custom["error"], "\(custom)")
        XCTAssertNil(custom["refused"], "the editor keeps the drag: \(custom)")
        let owned = agent.tap(["id": Int(try node(page.presenter, "owned").id), "drop": [] as [String], "text": "words"])
        XCTAssertEqual(owned["refused"] as? Bool, true, "a field whose own node refuses the drag refuses it: \(owned)")
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 1)
    }

    private static let dropZone = """
    component App
      state enters = 0
      state leaves = 0
      state on = false
      state drops = 0
      action enter(e: DragEvent)
        enters = enters + 1
      action leave(e: DragEvent)
        leaves = leaves + 1
      action took(e: DragEvent)
        drops = drops + 1
      action flip(v: bool)
        on = v
      view
        column width="100%" height="100%"
          list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
            for r in [0] key=`k${r}`
              text "Row" height=56
          box testId="zone" drop=took dropAccept="x-exact/landmark" dragenter=enter dragleave=leave width=300 height=120
            input type="checkbox" role="switch" checked=on change=flip aria-label="On" testId="sw"

    """

    func testTheAgentsDragOverANativeSwitchReachesItsZoneAndLeavesTheSwitch() throws {
        let page = try fixture(Self.dropZone)
        let agent = Agent(session: page.session)
        let reply = agent.tap(["id": Int(try node(page.presenter, "sw").id), "dragenter": [] as [String], "items": [["type": "x-exact/landmark", "data": "7"]]])
        XCTAssertNil(reply["error"], "\(reply)")
        XCTAssertNotEqual(reply["delivery"] as? String, "host-activation", "a drag activates no control: \(reply)")
        XCTAssertEqual(try slot(page.session, "enters") as? Int, 1)
        XCTAssertEqual(try slot(page.session, "on") as? Bool, false, "the switch keeps its value")
        let dropped = agent.tap(["id": Int(try node(page.presenter, "sw").id), "drop": [] as [String], "items": [["type": "x-exact/landmark", "data": "7"]]])
        XCTAssertNil(dropped["error"], "\(dropped)")
        XCTAssertNotEqual(dropped["delivery"] as? String, "host-activation", "a drop activates no control: \(dropped)")
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 1, "the zone takes the drop released over its switch")
        XCTAssertEqual(try slot(page.session, "on") as? Bool, false, "the switch keeps its value")
    }

    func testTheAgentsDragAimedAtACoveredNodeIsRefusedAsCoveredNotByTheCover() throws {
        let page = try fixture("""
        component App
          state drops = 0
          action took(e: DragEvent)
            drops = drops + 1
          view
            column width="100%" height="100%"
              list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
                for r in [0] key=`k${r}`
                  text "Row" height=56
              box width=300 height=120
                box testId="under" drop=took dropAccept="x-exact/landmark" width=300 height=120
                box testId="over" drop=took dropAccept="none" position="absolute" inset=0

        """)
        let agent = Agent(session: page.session), under = Int(try node(page.presenter, "under").id)
        let reply = agent.tap(["id": under, "drop": [] as [String], "items": [["type": "x-exact/landmark", "data": "7"]]])
        XCTAssertEqual(reply["error"] as? String, "view \(under) is covered at that point: a drag there reaches what is over it")
        XCTAssertNil(reply["refused"], "the cover's refusal is not the aimed node's: \(reply)")
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 0)
    }

    func testTheAgentsDropAimsAgainAfterTheHeldDragsLeaveCoversItsTarget() throws {
        let page = try fixture("""
        component App
          state drops = 0
          state leaves = 0
          state covered = false
          action took(e: DragEvent)
            drops = drops + 1
          action left(e: DragEvent)
            leaves = leaves + 1
            covered = true
          view
            column width="100%" height="100%"
              list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
                for r in [0] key=`k${r}`
                  text "Row" height=56
              box width=300 height=120
                box testId="under" drop=took dropAccept="x-exact/landmark" dragleave=left width=300 height=120
                if covered
                  box testId="over" drop=took dropAccept="none" position="absolute" inset=0

        """)
        let agent = Agent(session: page.session), under = Int(try node(page.presenter, "under").id)
        let held = agent.tap(["id": under, "dragenter": [] as [String], "items": [["type": "x-exact/landmark", "data": "old"]]])
        XCTAssertNil(held["error"], "\(held)")
        let reply = agent.tap(["id": under, "drop": [] as [String], "items": [["type": "x-exact/landmark", "data": "new"]]])
        XCTAssertEqual(reply["error"] as? String, "view \(under) is covered at that point: a drag there reaches what is over it")
        XCTAssertNil(reply["refused"], "\(reply)")
        XCTAssertEqual(try slot(page.session, "leaves") as? Int, 1, "the held drag left before the new one aimed")
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 0)
    }

    func testTheAgentsRefusalStaysMarkedWhenACrossingLeaveDisablesTheTarget() throws {
        let page = try fixture("""
        component App
          state drops = 0
          state leaves = 0
          state off = false
          state enters = 0
          action took(e: DragEvent)
            drops = drops + 1
          action entered(e: DragEvent)
            enters = enters + 1
          action left(e: DragEvent)
            leaves = leaves + 1
            off = true
          view
            column width="100%" height="100%"
              list virtualized=true estimated-item-height=56 height=56 width="100%" testId="rows"
                for r in [0] key=`k${r}`
                  text "Row" height=56
              row width=400 height=120
                box testId="side" dragenter=entered dragleave=left width=150 height=120
                box testId="refuser" drop=took dropAccept="none" disabled=off width=150 height=120

        """)
        let agent = Agent(session: page.session), item = [["type": "x-exact/landmark", "data": "7"]]
        let held = agent.tap(["id": Int(try node(page.presenter, "side").id), "dragenter": [] as [String], "items": item])
        XCTAssertNil(held["error"], "\(held)")
        let reply = agent.tap(["id": Int(try node(page.presenter, "refuser").id), "drop": [] as [String], "items": item])
        XCTAssertEqual(reply["refused"] as? Bool, true, "the refusal found before the side's leave disabled the target: \(reply)")
        XCTAssertEqual(try slot(page.session, "leaves") as? Int, 1)
        XCTAssertEqual(try slot(page.session, "drops") as? Int, 0)
    }

    func testTheAgentsHeldDragEndsWhenAValueChangesByteForByte() throws {
        let page = try fixture(Self.dropZone)
        let agent = Agent(session: page.session), zone = Int(try node(page.presenter, "zone").id)
        for value in ["Caf\u{00E9}", "Caf\u{00E9}", "Cafe\u{0301}"] {
            let reply = agent.tap(["id": zone, "dragenter": [] as [String], "items": [["type": "x-exact/landmark", "data": value]]])
            XCTAssertNil(reply["error"], "\(reply)")
        }
        XCTAssertEqual(try slot(page.session, "enters") as? Int, 2, "the same bytes move the held drag; another spelling of them starts a new one")
        XCTAssertEqual(try slot(page.session, "leaves") as? Int, 1)
        _ = agent.tap(["id": zone, "dragleave": true])
    }
}
#endif
