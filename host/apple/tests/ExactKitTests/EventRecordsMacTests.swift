// LLP 1021 D2, LLP 1005 §3 (#2778): macOS reports MouseEvent.detail and
// MouseEvent.pointerType on presses that carry an NSEvent, a checkbox's
// and switch's included (and 0, "" on keys, toolbar items and VoiceOver),
// and PointerEvent.isPrimary (true for mouse, false for contextmenu).
#if os(macOS)
import AppKit
import XCTest
@testable import ExactKit

final class EventRecordsMacTests: XCTestCase {
    private var session: ExactSession?
    private var window: NSWindow?

    override func tearDown() {
        session?.presenter.reset()
        session?.destroy()
        session = nil
        window?.close()
        window = nil
        super.tearDown()
    }

    private func boot() throws -> (ExactSession, NSWindow) {
        _ = NSApplication.shared
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_EVENT_RECORDS_PLAN"],
                                 "build.mjs --test compiles tests/fixtures/event-records.contract")
        let size = CGSize(width: 480, height: 420)
        let s = ExactApp.shared.makeSession(label: "event-records-mac")
        session = s
        XCTAssertNil(s.boot(plan: try Data(contentsOf: URL(fileURLWithPath: path)), size: size).error)
        let w = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        w.isReleasedWhenClosed = false
        let view = ExactView(session: s)
        view.frame = NSRect(origin: .zero, size: size)
        w.contentView = view
        window = w
        _ = view.attachWindowToolbar(to: w)
        w.layoutIfNeeded()
        w.orderFrontRegardless()
        waitForMainQueue()
        return (s, w)
    }

    private func node(_ s: ExactSession, _ testId: String) throws -> NodeView {
        try XCTUnwrap(s.presenter.views.values.first { $0.props["testId"] == testId }, testId)
    }

    private func log(_ s: ExactSession, _ testId: String) -> String {
        s.presenter.views.values.first { $0.props["testId"] == testId }?.props["text"] ?? ""
    }

    private func click(_ view: NSView, in window: NSWindow, count: Int = 1) throws {
        let at = view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
        let t = ProcessInfo.processInfo.systemUptime
        let down = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseDown, location: at, modifierFlags: [], timestamp: t,
                                                    windowNumber: window.windowNumber, context: nil, eventNumber: count, clickCount: count, pressure: 1))
        let up = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseUp, location: at, modifierFlags: [], timestamp: t,
                                                  windowNumber: window.windowNumber, context: nil, eventNumber: count, clickCount: count, pressure: 0))
        NSApp.postEvent(up, atStart: true)
        NSApp.sendEvent(down)
        if NSApp.nextEvent(matching: [.leftMouseUp], until: nil, inMode: .default, dequeue: true) != nil { NSApp.sendEvent(up) }
        waitForMainQueue()
    }

    func testMouseClickDoubleClickKeyNativeToolbarAndVoiceOverPressRecords() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let custom = try node(s, "custom")
        let nativeNode = try node(s, "native")
        let nativeButton = try XCTUnwrap(s.presenter.controls.controls[nativeNode.id] as? NativeButtonMac)

        // Single click and second click of a double click on a custom button, and a click
        // AppKit counts as 0, which passes through.
        try click(custom, in: w, count: 1)
        try click(custom, in: w, count: 2)
        try click(custom, in: w, count: 0)

        // Return on a focused custom button (opted in via -exact-return-presses="descendants").
        XCTAssertTrue(w.makeFirstResponder(custom))
        let enter = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                   windowNumber: w.windowNumber, context: nil, characters: "\r",
                                                   charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36))
        if !s.presenter.routeKey(enter, focused: true) { custom.keyDown(with: enter) }
        waitForMainQueue()

        // Native NSButton click, second of double click, Return, and VoiceOver press.
        try click(nativeButton, in: w, count: 1)
        try click(nativeButton, in: w, count: 2)
        XCTAssertTrue(w.makeFirstResponder(nativeButton))
        if !s.presenter.routeKey(enter, focused: true) { nativeButton.keyDown(with: enter) }
        XCTAssertTrue(nativeButton.accessibilityPerformPress())
        waitForMainQueue()

        // Toolbar item (no NSEvent handed by AppKit target/action -> 0, "").
        let item = try XCTUnwrap(s.presenter.toolbar.items[try node(s, "toolbar-btn").id])
        let action = try XCTUnwrap(item.action)
        XCTAssertTrue(NSApp.sendAction(action, to: item.target, from: item))
        waitForMainQueue()

        // VoiceOver press on custom button.
        XCTAssertTrue(custom.accessibilityPerformPress())
        waitForMainQueue()

        // Agent inline tap reports detail 1 and mouse.
        let inlineID = try XCTUnwrap(s.presenter.inlineOwners.keys.first { s.presenter.inlineText($0)?.props["testId"] == "inline-span" })
        let agentReply = Agent(session: s).tap(["id": NSNumber(value: inlineID)])
        XCTAssertEqual(agentReply["tapped"] as? Int, Int(inlineID), "\(agentReply)")
        waitForMainQueue()

        XCTAssertEqual(log(s, "press-log"), [
            "custom:1:mouse",
            "custom:2:mouse",
            "custom:0:mouse",
            "custom:0:",
            "native:1:mouse",
            "native:2:mouse",
            "native:0:",
            "native:0:",
            "toolbar:0:",
            "custom:0:",
            "inline:1:mouse",
        ].joined(separator: ";") + ";")

        // Pointer events on Mac report mouse isPrimary=true; contextmenu reports isPrimary=false.
        let at = custom.convert(NSPoint(x: custom.bounds.midX, y: custom.bounds.midY), to: nil)
        let rightDown = try XCTUnwrap(NSEvent.mouseEvent(with: .rightMouseDown, location: at, modifierFlags: [],
                                                         timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber,
                                                         context: nil, eventNumber: 9, clickCount: 1, pressure: 1))
        let rightUp = try XCTUnwrap(NSEvent.mouseEvent(with: .rightMouseUp, location: at, modifierFlags: [],
                                                       timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber,
                                                       context: nil, eventNumber: 9, clickCount: 1, pressure: 0))
        NSApp.sendEvent(rightDown)
        NSApp.sendEvent(rightUp)
        waitForMainQueue()

        let pointerEntries = log(s, "pointer-log").split(separator: ";").map(String.init)
        XCTAssertTrue(pointerEntries.contains("down:mouse:true"), "\(pointerEntries)")
        XCTAssertTrue(pointerEntries.contains("up:mouse:true"), "\(pointerEntries)")
        XCTAssertTrue(pointerEntries.contains("ctx:mouse:false"), "\(pointerEntries)")
    }

    func testCheckboxClickKeyVoiceOverAndAgentPressRecords() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let checkboxNode = try node(s, "checkbox")
        let checkbox = try XCTUnwrap(s.presenter.controls.controls[checkboxNode.id] as? NSButton)

        // A click and a double click's second through AppKit's tracking loop; Space's and
        // VoiceOver's press, which hand no click; the agent's tap. Every press stays at 0, 0.
        try click(checkbox, in: w, count: 1)
        try click(checkbox, in: w, count: 2)
        checkbox.performClick(nil)
        XCTAssertTrue(checkbox.accessibilityPerformPress())
        waitForMainQueue()
        let reply = Agent(session: s).tap(["id": Int(checkboxNode.id)])
        XCTAssertNotNil(reply["tapped"], "\(reply)")
        waitForMainQueue()

        XCTAssertEqual(log(s, "press-log"), ["checkbox:1:mouse", "checkbox:2:mouse", "checkbox:0:", "checkbox:0:", "checkbox:1:mouse"]
            .joined(separator: ";") + ";")
        XCTAssertEqual(log(s, "checkbox-coords"), "0,0;0,0;0,0;0,0;0,0;")
    }

    func testSwitchClickEventlessAndAgentPressRecords() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let switchNode = try node(s, "switch")
        let toggle = try XCTUnwrap(s.presenter.controls.controls[switchNode.id] as? NSSwitch)

        // A click and a double click's second through AppKit's tracking loop; an eventless
        // programmatic/VoiceOver press; the agent's tap. Every press stays at 0, 0.
        try click(toggle, in: w, count: 1)
        try click(toggle, in: w, count: 2)
        toggle.performClick(nil)
        XCTAssertTrue(toggle.accessibilityPerformPress())
        waitForMainQueue()
        let reply = Agent(session: s).tap(["id": Int(switchNode.id)])
        XCTAssertNotNil(reply["tapped"], "\(reply)")
        waitForMainQueue()

        XCTAssertEqual(log(s, "press-log"), ["switch:1:mouse", "switch:2:mouse", "switch:0:", "switch:0:", "switch:1:mouse"]
            .joined(separator: ";") + ";")
        XCTAssertEqual(log(s, "switch-coords"), "0,0;0,0;0,0;0,0;0,0;")
    }

    func testNestedToolbarPressDuringButtonClickStartsNeutral() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let custom = try node(s, "custom")
        let nativeNode = try node(s, "native")
        let nativeButton = try XCTUnwrap(s.presenter.controls.controls[nativeNode.id] as? NativeButtonMac)
        let item = try XCTUnwrap(s.presenter.toolbar.items[try node(s, "toolbar-btn").id])
        let action = try XCTUnwrap(item.action)

        let original = s.presenter.onPress
        defer { s.presenter.onPress = original }
        var nestedFor: Set<UInt32> = []
        s.presenter.onPress = { id in
            if (id == custom.id || id == nativeNode.id), nestedFor.insert(id).inserted {
                XCTAssertTrue(NSApp.sendAction(action, to: item.target, from: item))
            }
            original?(id)
        }

        try click(custom, in: w, count: 1)
        try click(nativeButton, in: w, count: 1)

        XCTAssertEqual(log(s, "press-log"), [
            "toolbar:0:",
            "custom:1:mouse",
            "toolbar:0:",
            "native:1:mouse",
        ].joined(separator: ";") + ";")
    }

    func testReentrantEventlessActionDuringNativeControlClickReportsNeutral() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let checkboxNode = try node(s, "checkbox")
        let checkbox = try XCTUnwrap(s.presenter.controls.controls[checkboxNode.id] as? NSButton)
        let switchNode = try node(s, "switch")
        let toggle = try XCTUnwrap(s.presenter.controls.controls[switchNode.id] as? NSSwitch)
        let nativeNode = try node(s, "native")
        let nativeButton = try XCTUnwrap(s.presenter.controls.controls[nativeNode.id] as? NativeButtonMac)

        let original = s.presenter.onPress
        defer { s.presenter.onPress = original }
        var reentered: Set<UInt32> = []
        s.presenter.onPress = { id in
            original?(id)
            guard reentered.insert(id).inserted else { return }
            switch id {
            case checkboxNode.id:
                XCTAssertTrue(NSApp.sendAction(checkbox.action!, to: checkbox.target, from: checkbox))
            case switchNode.id:
                XCTAssertTrue(NSApp.sendAction(toggle.action!, to: toggle.target, from: toggle))
            case nativeNode.id:
                XCTAssertTrue(NSApp.sendAction(nativeButton.action!, to: nativeButton.target, from: nativeButton))
                nativeButton.performClick(nil)
            default:
                break
            }
        }

        try click(checkbox, in: w, count: 1)
        try click(toggle, in: w, count: 1)
        try click(nativeButton, in: w, count: 1)

        XCTAssertEqual(log(s, "press-log"), [
            "checkbox:1:mouse",
            "checkbox:0:",
            "switch:1:mouse",
            "switch:0:",
            "native:1:mouse",
            "native:0:",
            "native:0:",
        ].joined(separator: ";") + ";")
    }

    func testEventlessActionDuringMouseTrackingBeforeMouseUpReportsNeutral() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, w) = try boot()
        let checkboxNode = try node(s, "checkbox")
        let checkbox = try XCTUnwrap(s.presenter.controls.controls[checkboxNode.id] as? NSButton)
        let switchNode = try node(s, "switch")
        let toggle = try XCTUnwrap(s.presenter.controls.controls[switchNode.id] as? NSSwitch)
        let nativeNode = try node(s, "native")
        let nativeButton = try XCTUnwrap(s.presenter.controls.controls[nativeNode.id] as? NativeButtonMac)

        func clickWithTrackingCallback(_ control: NSControl) throws {
            let at = control.convert(NSPoint(x: control.bounds.midX, y: control.bounds.midY), to: nil)
            let t = ProcessInfo.processInfo.systemUptime
            let down = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseDown, location: at, modifierFlags: [], timestamp: t,
                                                        windowNumber: w.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1))
            let up = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseUp, location: at, modifierFlags: [], timestamp: t + 0.01,
                                                      windowNumber: w.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 0))
            // Another click's release in the same window, which a nested callback dequeues.
            let foreign = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseUp, location: at, modifierFlags: [], timestamp: t + 0.005,
                                                           windowNumber: w.windowNumber, context: nil, eventNumber: 2, clickCount: 1, pressure: 0))
            var ranInTracking = false
            // Runs only in AppKit's tracking loop, which waits for the release this posts: the
            // three actions are sent while the control tracks its mouse-down.
            RunLoop.main.perform(inModes: [.eventTracking]) {
                ranInTracking = true
                XCTAssertTrue(NSApp.sendAction(control.action!, to: control.target, from: control))
                XCTAssertTrue(control.sendAction(control.action, to: control.target))
                NSApp.postEvent(foreign, atStart: true)
                let dequeued = NSApp.nextEvent(matching: [.leftMouseUp], until: nil, inMode: .eventTracking, dequeue: true)
                XCTAssertEqual(dequeued?.eventNumber, 2, "dequeued \(String(describing: dequeued)); current \(String(describing: NSApp.currentEvent))")
                XCTAssertEqual(NSApp.currentEvent?.eventNumber, 2)
                XCTAssertTrue(control.sendAction(control.action, to: control.target))
                NSApp.postEvent(up, atStart: true)
            }
            NSApp.sendEvent(down)
            if NSApp.nextEvent(matching: [.leftMouseUp], until: nil, inMode: .default, dequeue: true) != nil { NSApp.sendEvent(up) }
            waitForMainQueue()
            XCTAssertTrue(ranInTracking, "\(type(of: control)) tracked its click in AppKit's event-tracking mode")
        }

        try clickWithTrackingCallback(checkbox)
        try clickWithTrackingCallback(toggle)
        try clickWithTrackingCallback(nativeButton)

        XCTAssertEqual(log(s, "press-log"), ["checkbox", "switch", "native"].flatMap { ["\($0):0:", "\($0):0:", "\($0):0:", "\($0):1:mouse"] }
            .joined(separator: ";") + ";")
    }

    func testAgentTapOnSubstitutedMenuRowReportsZeroDetailAndEmptyPointerType() throws {
        clicksArriveAsInTheKeyWindow()
        let (s, _) = try boot()
        s.presenter.menus.paintsMenus = true
        let opener = try node(s, "opener")
        let menu = try node(s, "row-menu")
        let menuRow = try node(s, "menu-row")
        let menuCustom = try node(s, "menu-custom")

        // Clicking an in-page menu opener on macOS carries the mouse click (unlike iOS pull-downs),
        // and under the Mac agent paints the menu in place of NSMenu.
        let openerReply = Agent(session: s).tap(["id": Int(opener.id)])
        XCTAssertEqual(openerReply["tapped"] as? Int, Int(opener.id), "\(openerReply)")
        waitFor("painted menu opens", cap: 5) { s.presenter.menus.isOpen(menu) && !menu.isHidden }
        XCTAssertEqual(s.presenter.menus.entries.last?.substitutesMenu, true)

        // Tapping native and custom rows inside that substituted menu reports (0, "") while keeping coordinates.
        let rowReply = Agent(session: s).tap(["id": Int(menuRow.id)])
        XCTAssertEqual(rowReply["tapped"] as? Int, Int(menuRow.id), "\(rowReply)")
        let rowAt = try XCTUnwrap(rowReply["at"] as? [Double])
        let customReply = Agent(session: s).tap(["id": Int(menuCustom.id)])
        XCTAssertEqual(customReply["tapped"] as? Int, Int(menuCustom.id), "\(customReply)")
        let customAt = try XCTUnwrap(customReply["at"] as? [Double])
        waitForMainQueue()

        // Control: script-opened showPopover without a source is painted in production too (not NSMenu),
        // so tapping its row still reports (1, "mouse").
        s.presenter.menus.close(menu)
        s.presenter.menus.action("showPopover", ["row-menu"])
        waitFor("script-opened menu opens", cap: 5) { s.presenter.menus.isOpen(menu) && !menu.isHidden }
        XCTAssertEqual(s.presenter.menus.entries.last?.substitutesMenu, false)
        let paintedReply = Agent(session: s).tap(["id": Int(menuRow.id)])
        XCTAssertEqual(paintedReply["tapped"] as? Int, Int(menuRow.id), "\(paintedReply)")
        waitForMainQueue()

        XCTAssertEqual(log(s, "press-log"), [
            "opener:1:mouse",
            "menu:0:",
            "menu-custom:0:",
            "menu:1:mouse",
        ].joined(separator: ";") + ";")
        let coords = log(s, "menu-coords").split(separator: ";").map(String.init)
        XCTAssertEqual(coords.count, 4, "\(coords)")
        let rowCoord = coords[1].split(separator: ",").compactMap { Double($0) }
        XCTAssertEqual(rowCoord.count, 2)
        XCTAssertEqual(rowCoord[0], rowAt[0], accuracy: 1.0)
        XCTAssertEqual(rowCoord[1], rowAt[1], accuracy: 1.0)
        let customCoord = coords[2].split(separator: ",").compactMap { Double($0) }
        XCTAssertEqual(customCoord.count, 2)
        XCTAssertEqual(customCoord[0], customAt[0], accuracy: 1.0)
        XCTAssertEqual(customCoord[1], customAt[1], accuracy: 1.0)
    }
}
#endif
