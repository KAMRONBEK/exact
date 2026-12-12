// @ref LLP 1115.002 D4 — the list column's width beside its detail on the Mac:
// `host.macos.window.minWidth` is the window's minimum and not the detail's;
// a list squeezed by a narrow window takes its wanted width again as soon as
// the window has room; only a person's press on the list's divider writes its
// saved width; and a double-click on that divider forgets it.
#if os(macOS)
import AppKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

private final class RetinaSplitWindow: NSWindow {
    override var backingScaleFactor: CGFloat { 2 }
}

private enum SyntheticMouseGesture {
    // AppKit truncates `NSEvent.eventNumber` to a signed 16-bit integer.
    nonisolated(unsafe) private static var nextEventNumber = 1_000
    static func next() -> Int {
        assert(Thread.isMainThread)
        nextEventNumber = nextEventNumber < Int(Int16.max) ? nextEventNumber + 1 : 1_001
        return nextEventNumber
    }
}

extension SplitMacTests {
    /// Composes the split view controller as `ExactMac` does: `ExactDocuments.windowSizes`, `contentMinSize`, then the controller.
    private func composeAsExactMac(_ view: ExactView, width: CGFloat? = nil, sidebar: Bool,
                                   minWidth: CGFloat? = nil, autosave: String? = nil,
                                   shown: Bool = false, retina: Bool = false,
                                   direction: NSUserInterfaceLayoutDirection = .leftToRight) -> ExactSidebarController {
        var windowConfig: [String: Any] = ["height": 500]
        if let width { windowConfig["width"] = Double(width) }
        if let minWidth { windowConfig["minWidth"] = Double(minWidth) }
        let sizing = ExactDocuments.windowSizes(metadata: ["ExactWindow": windowConfig], environment: [:], scripted: false)
        let windowType: NSWindow.Type = retina ? RetinaSplitWindow.self : NSWindow.self
        let window = windowType.init(contentRect: NSRect(origin: .zero, size: sizing.size),
                                     styleMask: [.titled, .closable, .miniaturizable, .resizable],
                                     backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentMinSize = sizing.minimum
        window.setContentSize(sizing.size)
        window.contentView = NSView(frame: NSRect(origin: .zero, size: window.contentView?.frame.size ?? sizing.size))
        self.window = window
        let was = window.frame, under = window.contentLayoutRect.height
        let split = ExactSidebarController(view: view, autosaveName: autosave, minimumPageWidth: sizing.pageMinimumWidth, sidebar: sidebar)
        if direction == .rightToLeft { split.splitView.userInterfaceLayoutDirection = .rightToLeft }
        split.install(in: window)
        XCTAssertTrue(view.attachWindowToolbar(to: window))
        let height = window.frame.height + under - window.contentLayoutRect.height
        window.setFrame(NSRect(x: was.minX, y: was.maxY - height, width: was.width, height: height), display: false)
        if shown {
            window.setFrameOrigin(NSPoint(x: -20000, y: -20000))
            window.orderFrontRegardless()
        }
        window.layoutIfNeeded()
        return split
    }

    private func dividerWindowPoint(_ columns: ExactSidebarController, at index: Int) throws -> NSPoint {
        let splitView = columns.splitView
        let before = try XCTUnwrap(splitView.arrangedSubviews.dropFirst(index).first)
        let frame = splitView.convert(before.bounds, from: before)
        let dividerX = splitView.userInterfaceLayoutDirection == .rightToLeft
            ? frame.minX - splitView.dividerThickness / 2
            : frame.maxX + splitView.dividerThickness / 2
        let local = NSPoint(x: dividerX, y: splitView.bounds.midY)
        return splitView.convert(local, to: nil)
    }

    private func mouseEvent(_ type: NSEvent.EventType, at point: NSPoint, in window: NSWindow,
                            clicks: Int = 1, timestamp: TimeInterval, eventNumber: Int) throws -> NSEvent {
        let event = try XCTUnwrap(NSEvent.mouseEvent(with: type, location: point, modifierFlags: [],
                                                     timestamp: timestamp, windowNumber: window.windowNumber,
                                                     context: nil, eventNumber: eventNumber, clickCount: clicks,
                                                     pressure: type == .leftMouseUp ? 0 : 1))
        precondition(event.eventNumber == eventNumber, "AppKit truncated synthetic eventNumber \(eventNumber)")
        return event
    }

    /// Peeks the first matching queued event and dequeues it only if `matches` holds, leaving unrelated events untouched.
    private func takeMatchingEvent(matching mask: NSEvent.EventTypeMask, matches: (NSEvent?) -> Bool) -> NSEvent? {
        let head = NSApp.nextEvent(matching: mask, until: nil, inMode: .default, dequeue: false)
        guard matches(head) else { return head }
        let taken = NSApp.nextEvent(matching: mask, until: nil, inMode: .default, dequeue: true)
        precondition(matches(taken), "the queued event changed between a peek and a dequeue")
        return taken
    }

    /// Removes the leftover events of one synthetic gesture, which are posted at the head of the queue, and stops at
    /// the first other event, so every queued event keeps its place and order.
    private func drainSyntheticMouseEvents(eventNumber: Int, windowNumber: Int) {
        let ours = { (event: NSEvent?) -> Bool in
            guard let event, [.leftMouseDown, .leftMouseDragged, .leftMouseUp].contains(event.type) else { return false }
            return event.eventNumber == eventNumber && event.windowNumber == windowNumber
        }
        for _ in 0..<8 {
            guard ours(takeMatchingEvent(matching: .any, matches: ours)) else { return }
        }
    }

    /// Posts an application-defined event followed by a mouse-up for `window` at the front of `NSApp`'s queue
    /// (in reverse order), runs `body`, and checks both stay at the front in order, peeking and verifying window
    /// and gesture identity before dequeuing so unrelated queued events remain untouched.
    private func preservingBystanderEvents(for window: NSWindow, file: StaticString = #filePath, line: UInt = #line,
                                           during body: () throws -> Void) throws {
        let mask: NSEvent.EventTypeMask = [.applicationDefined, .leftMouseDown, .leftMouseDragged, .leftMouseUp]
        let windowNumber = window.windowNumber
        let sentinel = SyntheticMouseGesture.next()
        let isApp = { (event: NSEvent?) -> Bool in
            event?.type == .applicationDefined && event?.windowNumber == windowNumber && event?.data1 == sentinel
        }
        let isRelease = { (event: NSEvent?) -> Bool in
            event?.type == .leftMouseUp && event?.windowNumber == windowNumber && event?.eventNumber == sentinel
        }
        defer {
            let ours = { (event: NSEvent?) -> Bool in isApp(event) || isRelease(event) }
            for _ in 0..<2 {
                guard ours(takeMatchingEvent(matching: mask, matches: ours)) else { break }
            }
        }
        let now = ProcessInfo.processInfo.systemUptime
        let appEvent = try XCTUnwrap(NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [],
                                                        timestamp: now, windowNumber: windowNumber, context: nil,
                                                        subtype: 0, data1: sentinel, data2: 0))
        precondition(appEvent.windowNumber == windowNumber && appEvent.data1 == sentinel,
                     "AppKit did not preserve synthetic bystander event identity")
        let releaseEvent = try mouseEvent(.leftMouseUp, at: NSPoint(x: 10, y: 10), in: window,
                                          timestamp: now, eventNumber: sentinel)
        NSApp.postEvent(releaseEvent, atStart: true)
        NSApp.postEvent(appEvent, atStart: true)

        try body()

        let first = takeMatchingEvent(matching: mask, matches: isApp)
        XCTAssertEqual(first?.type, .applicationDefined, file: file, line: line)
        XCTAssertEqual(first?.windowNumber, windowNumber, file: file, line: line)
        if first?.type == .applicationDefined { XCTAssertEqual(first?.data1, sentinel, file: file, line: line) }
        let second = takeMatchingEvent(matching: mask, matches: isRelease)
        XCTAssertEqual(second?.type, .leftMouseUp, file: file, line: line)
        XCTAssertEqual(second?.windowNumber, windowNumber, file: file, line: line)
        if second?.type == .leftMouseUp { XCTAssertEqual(second?.eventNumber, sentinel, file: file, line: line) }
    }

    /// Presses divider `index`, drags it `delta` points as an event (nil: holds it), runs `during` inside AppKit's
    /// tracking once the drag has moved the divider, and releases. A release is also posted two seconds into the
    /// press, so a regression fails the caller's assertions instead of holding the process in the tracking loop.
    /// Returns whether `during` ran.
    @discardableResult
    private func pressDivider(_ columns: ExactSidebarController, at index: Int, dragBy delta: CGFloat? = nil,
                              during: @escaping () -> Void) throws -> Bool {
        let window = try XCTUnwrap(columns.view.window), splitView = columns.splitView
        let width = { splitView.arrangedSubviews.dropFirst(index).first?.frame.width ?? 0 }
        var ran = false
        for _ in 0..<2 where !ran {
            let gesture = SyntheticMouseGesture.next(), now = ProcessInfo.processInfo.systemUptime
            let start = try dividerWindowPoint(columns, at: index), before = width()
            let end = NSPoint(x: start.x + (delta ?? 0), y: start.y)
            var up: NSEvent? = try mouseEvent(.leftMouseUp, at: end, in: window, timestamp: now + 0.02, eventNumber: gesture)
            var timers: [Timer] = []
            let schedule = { (seconds: TimeInterval, body: @escaping () -> Void) in
                let timer = Timer(timeInterval: seconds, repeats: false) { _ in body() }
                RunLoop.main.add(timer, forMode: .eventTracking)
                timers.append(timer)
            }
            let release = { if let event = up { up = nil; NSApp.postEvent(event, atStart: true) } }
            let enter = { schedule(0) { ran = true; during(); release() } }
            var moved = false
            let observer = NotificationCenter.default.addObserver(
                forName: NSSplitView.didResizeSubviewsNotification, object: splitView, queue: nil
            ) { _ in
                guard delta != nil, !moved, abs(width() - before) > 0.5 else { return }
                moved = true
                enter()
            }
            if delta != nil {
                NSApp.postEvent(try mouseEvent(.leftMouseDragged, at: end, in: window, timestamp: now + 0.01, eventNumber: gesture), atStart: true)
            } else {
                enter()
            }
            schedule(2, release)
            window.sendEvent(try mouseEvent(.leftMouseDown, at: start, in: window, timestamp: now, eventNumber: gesture))
            timers.forEach { $0.invalidate() }
            NotificationCenter.default.removeObserver(observer)
            drainSyntheticMouseEvents(eventNumber: gesture, windowNumber: window.windowNumber)
            window.layoutIfNeeded()
        }
        return ran
    }

    /// Sends a press, drag and release on divider `index` through `window.sendEvent` and `NSApp.postEvent`.
    func dragDivider(_ columns: ExactSidebarController, at index: Int, by delta: CGFloat) throws {
        let window = try XCTUnwrap(columns.view.window)
        window.setFrameOrigin(NSPoint(x: -20000, y: -20000))
        window.orderFrontRegardless()
        window.layoutIfNeeded()
        let start = try dividerWindowPoint(columns, at: index)
        let end = NSPoint(x: start.x + delta, y: start.y)
        let before = try XCTUnwrap(columns.splitView.arrangedSubviews.dropFirst(index).first).frame.width
        // In an off-screen non-active test window, the first press can be absorbed before the next takes the drag.
        for attempt in 0..<2 {
            RunLoop.main.run(mode: .default, before: Date())
            let gesture = SyntheticMouseGesture.next()
            let now = ProcessInfo.processInfo.systemUptime
            NSApp.postEvent(try mouseEvent(.leftMouseUp, at: end, in: window, timestamp: now + 0.02, eventNumber: gesture), atStart: true)
            NSApp.postEvent(try mouseEvent(.leftMouseDragged, at: end, in: window, timestamp: now + 0.01, eventNumber: gesture), atStart: true)
            window.sendEvent(try mouseEvent(.leftMouseDown, at: start, in: window, timestamp: now, eventNumber: gesture))
            drainSyntheticMouseEvents(eventNumber: gesture, windowNumber: window.windowNumber)
            window.layoutIfNeeded()
            let after = try XCTUnwrap(columns.splitView.arrangedSubviews.dropFirst(index).first).frame.width
            if abs(after - before) > 0.5 || attempt == 1 { break }
        }
    }

    /// Sends a double-click on divider `index` through `window.sendEvent` and `NSApp.postEvent`.
    func doubleClickDivider(_ columns: ExactSidebarController, at index: Int, offsetX: CGFloat = 0) throws {
        let window = try XCTUnwrap(columns.view.window)
        window.setFrameOrigin(NSPoint(x: -20000, y: -20000))
        window.orderFrontRegardless()
        window.layoutIfNeeded()
        let base = try dividerWindowPoint(columns, at: index)
        let point = NSPoint(x: base.x + offsetX, y: base.y)
        let gesture = SyntheticMouseGesture.next()
        let now = ProcessInfo.processInfo.systemUptime
        NSApp.postEvent(try mouseEvent(.leftMouseUp, at: point, in: window, clicks: 2, timestamp: now + 0.01, eventNumber: gesture), atStart: true)
        window.sendEvent(try mouseEvent(.leftMouseDown, at: point, in: window, clicks: 2, timestamp: now, eventNumber: gesture))
        drainSyntheticMouseEvents(eventNumber: gesture, windowNumber: window.windowNumber)
        window.layoutIfNeeded()
    }

    private func closeSplitWindow(_ controller: inout ExactSidebarController?) {
        controller?.splitView.autosaveName = nil
        controller?.release(); controller = nil
        window?.contentViewController = nil
        window?.close(); window = nil
    }

    private func closeAndClearSplitDefaults(_ name: String, controller: inout ExactSidebarController?) {
        closeSplitWindow(&controller)
        waitForMainQueue("flush AppKit autosave before clearing split defaults")
        RunLoop.main.run(mode: .default, before: Date())
        for prefix in ["Exact Split List Width ", "Exact Inspector Width ", "Exact Inspector Hidden ", "NSSplitView Subview Frames "] {
            UserDefaults.standard.removeObject(forKey: prefix + name)
        }
    }

    /// 1: `host.macos.window.minWidth` is the window's minimum content width, not the detail pane's.
    func testWindowMinWidthDoesNotClampTheListColumnOrInflateTheWindow() throws {
        let session = try boot(tabs: false, size: CGSize(width: 921, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), width: 921, sidebar: false, minWidth: 720)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 600, accuracy: 1)
        window.setContentSize(NSSize(width: 900, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 900, accuracy: 1)
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 900 - 320 - columns.splitView.dividerThickness, accuracy: 1)
        // Narrowing stops at the manifest's 720, not the columns' 521.
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 720, accuracy: 1)
    }

    /// 2: A list column clamped at a narrow opening width takes its wanted width as soon as the window has room,
    /// including stepwise widening and re-widening after a narrow squeeze.
    func testAClampedListColumnTakesItsWantedWidthWhenTheWindowWidens() throws {
        let session = try boot(tabs: false, size: CGSize(width: 521, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), width: 521, sidebar: false)
        let window = try XCTUnwrap(self.window)
        let divider = columns.splitView.dividerThickness
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 1)
        // Partial widening gives the column every point above the detail's 320 minimum.
        window.setContentSize(NSSize(width: 600, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 600 - 320 - divider, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 1)
        // Full room restores 320 and gives the rest to the detail.
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 1000 - 320 - divider, accuracy: 1)
        // Narrowing from 1000 to 521 and re-widening to 800 (below the earlier 1000) also restores 320.
        window.setContentSize(NSSize(width: 521, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        window.setContentSize(NSSize(width: 800, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
    }

    /// 3: Narrowing and widening a window never saves a list width as the person's.
    func testWindowResizeDoesNotSaveTheListWidth() throws {
        let name = "exact.test.split.resize." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 1300, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1300, sidebar: false, autosave: name, shown: true)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(columns?.listColumnWidth ?? 0, 320, accuracy: 1)
        window.setContentSize(NSSize(width: 521, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns?.listColumnWidth ?? 0, 200, accuracy: 1)
        window.setContentSize(NSSize(width: 1300, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns?.listColumnWidth ?? 0, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // A second controller with the same autosave name opens at the default 320 (nothing persisted).
        closeSplitWindow(&columns)
        let reopened = composeAsExactMac(view, width: 1300, sidebar: false, autosave: name, shown: true)
        columns = reopened
        XCTAssertEqual(reopened.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    /// Holding the list divider while the window resizes (no drag event) never saves the clamped width,
    /// and widening afterwards still restores the wanted width.
    func testWindowResizeDuringDividerHoldWithoutDragDoesNotSaveListWidth() throws {
        let name = "exact.test.split.hold." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 1000, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        let split = try XCTUnwrap(columns)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)

        let resizedDuringTrack = try pressDivider(split, at: split.listDivider) {
            window.setContentSize(NSSize(width: 521, height: 500))
            window.layoutIfNeeded()
        }
        XCTAssertTrue(resizedDuringTrack, "resize must run inside NSSplitView divider tracking")
        XCTAssertEqual(split.listColumnWidth, 200, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        closeSplitWindow(&columns)
        let reopened = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        columns = reopened
        XCTAssertEqual(reopened.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    /// Narrowing and re-widening (or releasing while narrowed and widening after) during a divider drag
    /// places the list against the final geometry and restores the dragged width.
    func testWindowNarrowAndWidenDuringDividerDragRestoresDraggedWidthOnRelease() throws {
        let name = "exact.test.split.drag-resize." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 1000, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        let split = try XCTUnwrap(columns)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)

        // 1. Drag to 420, narrow to 521 and widen to 1000 before mouse-up: list finishes at 420 and saves 420.
        var draggedWidth: CGFloat = 0, clampedWidth: CGFloat = 0
        try pressDivider(split, at: split.listDivider, dragBy: 100) {
            draggedWidth = split.listColumnWidth
            window.setContentSize(NSSize(width: 521, height: 500))
            window.layoutIfNeeded()
            clampedWidth = split.listColumnWidth
            window.setContentSize(NSSize(width: 1000, height: 500))
            window.layoutIfNeeded()
        }
        XCTAssertEqual(draggedWidth, 420, accuracy: 1, "drag must reach 420 before resize inside tracking")
        XCTAssertEqual(clampedWidth, 200, accuracy: 1, "narrowing inside tracking must clamp the list to 200")
        XCTAssertEqual(split.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)
        split.view.needsLayout = true
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 420, accuracy: 1)

        // 2. Drag to 480, narrow to 521 and release while clamped, then widen to 1000: restores 480.
        var draggedTo480: CGFloat = 0, clampedAtRelease: CGFloat = 0
        try pressDivider(split, at: split.listDivider, dragBy: 60) {
            draggedTo480 = split.listColumnWidth
            window.setContentSize(NSSize(width: 521, height: 500))
            window.layoutIfNeeded()
            clampedAtRelease = split.listColumnWidth
        }
        XCTAssertEqual(draggedTo480, 480, accuracy: 1)
        XCTAssertEqual(clampedAtRelease, 200, accuracy: 1)
        XCTAssertEqual(split.listColumnWidth, 200, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 480, accuracy: 1)
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 480, accuracy: 1)
    }

    /// A move of the list's divider by something other than the pointer during a drag (a layout, an assistive
    /// client) is not the person's: AppKit holds the divider under the pointer until the release, which saves that.
    func testANonPointerMoveDuringADividerDragLeavesThePointersWidth() throws {
        let name = "exact.test.split.drag-move." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 1000, height: 500))
        columns = composeAsExactMac(ExactView(session: session), width: 1000, sidebar: false, autosave: name, shown: true)
        let split = try XCTUnwrap(columns)
        var draggedWidth: CGFloat = 0, movedWidth: CGFloat = 0
        try pressDivider(split, at: split.listDivider, dragBy: 100) {
            draggedWidth = split.listColumnWidth
            split.splitView.setPosition(260, ofDividerAt: split.listDivider)
            movedWidth = split.listColumnWidth
        }
        XCTAssertEqual(draggedWidth, 420, accuracy: 1)
        XCTAssertLessThan(movedWidth, 400, "the move must land inside the press")
        XCTAssertEqual(split.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)
    }

    /// 4 & 5: Dragging the list's divider saves the person's width; double-clicking it forgets it
    /// and restores the rule's width (or the author's `navigationSplit` width).
    func testDividerDragSavesAndDoubleClickRestoresTheListWidth() throws {
        let name = "exact.test.split.drag." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 1000, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        let first = try XCTUnwrap(columns)
        XCTAssertEqual(first.listColumnWidth, 320, accuracy: 1)

        // A pre-existing queued release for another window stays behind our front-posted test events and survives untouched.
        let other = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 100, height: 100),
                             styleMask: [.titled], backing: .buffered, defer: false)
        other.isReleasedWhenClosed = false
        defer { other.close() }
        let otherWindow = other.windowNumber, preexisting = SyntheticMouseGesture.next()
        let isPreexisting = { (event: NSEvent?) -> Bool in
            event?.type == .leftMouseUp && event?.windowNumber == otherWindow && event?.eventNumber == preexisting
        }
        defer { _ = takeMatchingEvent(matching: .leftMouseUp, matches: isPreexisting) }
        NSApp.postEvent(try mouseEvent(.leftMouseUp, at: NSPoint(x: 10, y: 10), in: other,
                                       timestamp: ProcessInfo.processInfo.systemUptime, eventNumber: preexisting), atStart: true)

        // Events queued for another window, an application's and then a mouse release, must survive `dragDivider`
        // and `doubleClickDivider` in their order without touching `other`'s queued release behind them.
        let bystander = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 100, height: 100),
                                 styleMask: [.titled], backing: .buffered, defer: false)
        bystander.isReleasedWhenClosed = false
        defer { bystander.close() }

        try preservingBystanderEvents(for: bystander) {
            try dragDivider(first, at: first.listDivider, by: 100)
        }
        XCTAssertEqual(first.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)

        // A second controller with the same autosave name opens at the saved 420.
        closeSplitWindow(&columns)
        let second = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        columns = second
        XCTAssertEqual(second.listColumnWidth, 420, accuracy: 1)

        // Double-clicking inside the list or detail pane near the divider (outside AppKit's 5 pt effective rect)
        // must leave the saved width and list column unchanged.
        try doubleClickDivider(second, at: second.listDivider, offsetX: 3.5)
        XCTAssertEqual(second.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)
        try doubleClickDivider(second, at: second.listDivider, offsetX: -3.5)
        XCTAssertEqual(second.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)

        // A double-click inside the list divider's effective rect clears the saved width and returns to 320,
        // still leaving unrelated queued events for other windows untouched and in order.
        try preservingBystanderEvents(for: bystander) {
            try doubleClickDivider(second, at: second.listDivider, offsetX: 2)
        }
        XCTAssertEqual(second.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        let surviving = takeMatchingEvent(matching: .leftMouseUp, matches: isPreexisting)
        XCTAssertEqual(surviving?.type, .leftMouseUp)
        XCTAssertEqual(surviving?.windowNumber, otherWindow)
        if surviving?.type == .leftMouseUp { XCTAssertEqual(surviving?.eventNumber, preexisting) }

        closeSplitWindow(&columns)
        let third = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        columns = third
        XCTAssertEqual(third.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    func testDoubleClickOnListDividerRestoresAuthoredWidth() throws {
        let name = "exact.test.split.authored." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let source = app(tabs: false).replacingOccurrences(
            of: #"testId="route-library""#,
            with: #"navigationSplit="380" testId="route-library""#
        )
        let session = try boot(tabs: false, size: CGSize(width: 1100, height: 500), source: source)
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1100, sidebar: false, autosave: name, shown: true)
        let first = try XCTUnwrap(columns)
        XCTAssertEqual(first.listColumnWidth, 380, accuracy: 1)

        try dragDivider(first, at: first.listDivider, by: 80)
        XCTAssertEqual(first.listColumnWidth, 460, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 460, accuracy: 1)

        try doubleClickDivider(first, at: first.listDivider)
        XCTAssertEqual(first.listColumnWidth, 380, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    func testDoubleClickOnSidebarDividerLeavesTheListsWidthAndKeyAlone() throws {
        let name = "exact.test.split.sidebar." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: true, size: CGSize(width: 1100, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1100, sidebar: true, autosave: name, shown: true)
        let first = try XCTUnwrap(columns)
        XCTAssertEqual(first.listColumnWidth, 320, accuracy: 1)

        try dragDivider(first, at: first.listDivider, by: 100)
        XCTAssertEqual(first.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)

        // Dragging the sidebar divider and double-clicking it must leave the list's width and saved key untouched.
        try dragDivider(first, at: 0, by: 56)
        try doubleClickDivider(first, at: 0)
        XCTAssertEqual(first.listColumnWidth, 420, accuracy: 1)
        XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)
    }

    /// A programmatic move of the list divider (the same path an assistive technology takes without a mouse press)
    /// stays for the window without saving a defaults key or being snapped back on widening — both when started
    /// squeezed (600 pt) and when started with full room (1000 pt).
    func testNonPointerMoveStaysForTheWindowWithoutSaving() throws {
        let name = "exact.test.split.ax." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let session = try boot(tabs: false, size: CGSize(width: 600, height: 500))
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 600, sidebar: false, autosave: name, shown: true)
        let first = try XCTUnwrap(columns)
        let window = try XCTUnwrap(self.window)
        let divider = first.splitView.dividerThickness
        XCTAssertEqual(first.listColumnWidth, 600 - 320 - divider, accuracy: 1)

        // Move the squeezed list to 240 without a pointer: widening must preserve 240 with no defaults key.
        first.splitView.setPosition(240, ofDividerAt: first.listDivider)
        window.layoutIfNeeded()
        XCTAssertEqual(first.listColumnWidth, 240, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(first.listColumnWidth, 240, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // Narrowing below 240 and widening again still preserves the window-local 240 without persisting it.
        window.setContentSize(NSSize(width: 521, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(first.listColumnWidth, 200, accuracy: 1)
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(first.listColumnWidth, 240, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // A second controller with the same autosave name opens at the default 320 (nothing persisted).
        closeSplitWindow(&columns)
        let second = composeAsExactMac(view, width: 1000, sidebar: false, autosave: name, shown: true)
        columns = second
        let secondWindow = try XCTUnwrap(self.window)
        XCTAssertEqual(second.listColumnWidth, 320, accuracy: 1)

        let splitter = try XCTUnwrap(second.splitView.accessibilityChildren()?
            .compactMap { $0 as? NSAccessibilityElement }
            .first { $0.accessibilityRole() == .splitter })
        splitter.setAccessibilityValue(NSNumber(value: 260))
        secondWindow.layoutIfNeeded()
        XCTAssertEqual(second.listColumnWidth, 260, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        secondWindow.setContentSize(NSSize(width: 1200, height: 500))
        secondWindow.layoutIfNeeded()
        XCTAssertEqual(second.listColumnWidth, 260, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    /// A declared `minWidth` larger than the 900 pt default opening width is never capped and raises the opening width.
    func testDeclaredWindowMinWidthAboveDefaultOpeningWidthIsNotCapped() throws {
        let wideMin = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["minWidth": 1000]], environment: [:], scripted: false)
        XCTAssertEqual(wideMin.minimum.width, 1000)
        XCTAssertEqual(wideMin.size.width, 1000)
        XCTAssertEqual(wideMin.pageMinimumWidth, 900)
        let smallerDeclared = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["width": 800, "minWidth": 1000]], environment: [:], scripted: false)
        XCTAssertEqual(smallerDeclared.minimum.width, 1000)
        XCTAssertEqual(smallerDeclared.size.width, 1000)
        XCTAssertEqual(smallerDeclared.pageMinimumWidth, 800)
        let narrowUtility = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["width": 240]], environment: [:], scripted: false)
        XCTAssertEqual(narrowUtility.minimum.width, 240)
        XCTAssertEqual(narrowUtility.size.width, 240)
        XCTAssertEqual(narrowUtility.pageMinimumWidth, 240)
        let scriptedOverride = ExactDocuments.windowSizes(metadata: [:], environment: ["EXACT_WINDOW_MINWIDTH": "1000"], scripted: true)
        XCTAssertEqual(scriptedOverride.minimum.width, 1000)
        XCTAssertEqual(scriptedOverride.size.width, 1000)
        XCTAssertEqual(scriptedOverride.pageMinimumWidth, 420)
        // Height keeps the existing cap: a manifest `minHeight` never raises an explicit or default opening height.
        let shortOverride = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["minHeight": 560]],
                                                       environment: ["EXACT_WINDOW_HEIGHT": "400"], scripted: false)
        XCTAssertEqual(shortOverride.size.height, 400)
        XCTAssertEqual(shortOverride.minimum.height, 400)
        let tallMinHeight = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["minHeight": 700]],
                                                       environment: [:], scripted: false)
        XCTAssertEqual(tallMinHeight.size.height, 640)
        XCTAssertEqual(tallMinHeight.minimum.height, 640)

        let session = try boot(tabs: false, size: CGSize(width: 900, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), sidebar: false, minWidth: 1000)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 1000, accuracy: 1)
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        window.setContentSize(NSSize(width: 800, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 1000, accuracy: 1)
    }

    /// In a mirrored (RTL) split view, initial placement, drag, and double-click restore
    /// measure from the list's leading (right) edge in both 2-column and 3-column layouts.
    func testDoubleClickOnListDividerRestoresWidthInMirroredRTLSplit() throws {
        for hasSidebar in [false, true] {
            let name = "exact.test.split.rtl." + UUID().uuidString
            let widthKey = "Exact Split List Width " + name
            var columns: ExactSidebarController?
            defer { closeAndClearSplitDefaults(name, controller: &columns) }

            let width: CGFloat = hasSidebar ? 1100 : 1000
            let session = try boot(tabs: hasSidebar, size: CGSize(width: width, height: 500))
            let view = ExactView(session: session)
            columns = composeAsExactMac(view, width: width, sidebar: hasSidebar, autosave: name, shown: true, direction: .rightToLeft)
            let split = try XCTUnwrap(columns)
            let divider = split.splitView.dividerThickness
            let sidebarW = hasSidebar ? split.sidebarWidth : 0
            XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1, "RTL initial list width (sidebar=\(hasSidebar))")
            XCTAssertEqual(split.detailWidth, width - sidebarW - 320 - divider, accuracy: 1)

            // Dragging left in RTL widens the list column (on the right) by 100 pt to 420.
            try dragDivider(split, at: split.listDivider, by: -100)
            XCTAssertEqual(split.listColumnWidth, 420, accuracy: 1, "RTL dragged list width (sidebar=\(hasSidebar))")
            XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)

            // Double-clicking inside either pane near the divider in RTL leaves the saved width untouched.
            for offset in [CGFloat(-3.5), 3.5] {
                try doubleClickDivider(split, at: split.listDivider, offsetX: offset)
                XCTAssertEqual(split.listColumnWidth, 420, accuracy: 1, "RTL pane double-click \(offset)")
                XCTAssertEqual(UserDefaults.standard.object(forKey: widthKey) as? Double ?? -1, 420, accuracy: 1)
            }

            // Double-clicking the list divider forgets the saved width and restores 320.
            try doubleClickDivider(split, at: split.listDivider)
            XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1, "RTL reset list width (sidebar=\(hasSidebar))")
            XCTAssertEqual(split.detailWidth, width - sidebarW - 320 - divider, accuracy: 1)
            XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
            if hasSidebar { XCTAssertEqual(split.sidebarWidth, sidebarW, accuracy: 1) }
        }
    }

    /// In a 3-column window with a widened sidebar, narrowing to 665 and widening back to 1000
    /// (both directly and stepwise) restores both the sidebar's width and the list's 320 pt width.
    func testWidenedSidebarAndListBothRestoreAfterNarrowing() throws {
        let session = try boot(tabs: true, size: CGSize(width: 1000, height: 500))
        let view = ExactView(session: session)
        let columns = composeAsExactMac(view, width: 1000, sidebar: true, shown: true)
        let window = try XCTUnwrap(self.window)
        let divider = columns.splitView.dividerThickness

        for targetSidebar in [CGFloat(250), 300] {
            try dragDivider(columns, at: 0, by: targetSidebar - columns.sidebarWidth)
            let savedSidebar = columns.sidebarWidth
            XCTAssertEqual(savedSidebar, targetSidebar, accuracy: 2)
            XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)

            // Direct narrow -> widen.
            window.setContentSize(NSSize(width: 665, height: 500))
            window.layoutIfNeeded()
            XCTAssertEqual(columns.sidebarWidth, 144, accuracy: 1)
            XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
            XCTAssertEqual(columns.detailWidth, 320, accuracy: 1)

            window.setContentSize(NSSize(width: 1000, height: 500))
            window.layoutIfNeeded()
            XCTAssertEqual(columns.sidebarWidth, savedSidebar, accuracy: 1, "direct restore sidebar=\(targetSidebar)")
            XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1, "direct restore list for sidebar=\(targetSidebar)")
            XCTAssertEqual(columns.detailWidth, 1000 - savedSidebar - 320 - divider, accuracy: 1)

            // Stepwise narrow -> 750 -> 900 -> 1000.
            window.setContentSize(NSSize(width: 665, height: 500))
            window.layoutIfNeeded()
            for step in [CGFloat(750), 900, 1000] {
                window.setContentSize(NSSize(width: step, height: 500))
                window.layoutIfNeeded()
            }
            XCTAssertEqual(columns.sidebarWidth, savedSidebar, accuracy: 1, "stepwise restore sidebar=\(targetSidebar)")
            XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1, "stepwise restore list for sidebar=\(targetSidebar)")
            XCTAssertEqual(columns.detailWidth, 1000 - savedSidebar - 320 - divider, accuracy: 1)
        }
    }

    /// An open trailing inspector adds no divider thickness on macOS, so a 901 pt window with
    /// a 260 pt inspector gives the list and detail their full 640 pt span (320 + 320, not 319 + 321).
    func testListColumnUsesFullSpanBesideAnOpenInspector() throws {
        let source = """
        routes nav
          library "/"
            book "/book/:id"
        component App
          action follow(url: string)
            nav = go(nav, url)
          action back
            nav = back(nav)
          view
            main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%" display="flex" flex-direction="column"
              for e in stack(nav) key=e.id
                if e.name == "library"
                  row navigationKey=`${e.id}` position="absolute" inset=0 display="flex" testId="route-library"
                    column flex=1 min-width=0
                      list testId="books" flex=1 min-height=0
                        for id in ["a", "b"] key=id
                          link href=path("book", id) testId=`row-${id}`
                            text `Book ${id}`
                    aside width=260 min-width=260 max-width=260 testId="inline-inspector"
                      text "Inspector"
                if e.name == "book"
                  column navigationKey=`${e.id}` position="absolute" inset=0 testId=`route-book-${e.params.id}`
                    text `About ${e.params.id}`
        """
        let session = try boot(tabs: false, size: CGSize(width: 901, height: 500), source: source)
        let columns = composeAsExactMac(ExactView(session: session), width: 901, sidebar: false)
        settle("inspector opens beside split") { columns.inspectorItem?.isCollapsed == false }
        let window = try XCTUnwrap(self.window)
        window.layoutIfNeeded()
        XCTAssertEqual(columns.inspectorItem?.viewController.view.frame.width ?? 0, 260, accuracy: 1)
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 0.5)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 0.5)
    }

    /// Hiding or collapsing a sidebar in a squeezed window restores the list column without a window resize,
    /// and expanding a sidebar updates the tracked span so later widening and non-pointer moves both work.
    func testSidebarCollapseAndExpandUpdateListColumnWithoutWindowResize() throws {
        let source = app(tabs: true)
            .replacingOccurrences(of: "  state query = \"\"", with: "  state hideTabs = false\n  state query = \"\"")
            .replacingOccurrences(of: "  action count\n", with: "  action toggleTabs\n    hideTabs = not hideTabs\n  action count\n")
            .replacingOccurrences(of: "row role=\"tablist\" testId=\"tabs\"", with: "row role=\"tablist\" testId=\"tabs\" display=(hideTabs ? \"none\" : \"flex\")")
            .replacingOccurrences(of: "list testId=\"books\" flex=1 min-height=0",
                                  with: "button press=toggleTabs testId=\"toggle-tabs\"\n                    text \"Toggle Tabs\"\n                  list testId=\"books\" flex=1 min-height=0")
        let session = try boot(tabs: true, size: CGSize(width: 665, height: 500), source: source)
        let columns = composeAsExactMac(ExactView(session: session), width: 665, sidebar: true, shown: true)
        let window = try XCTUnwrap(self.window)
        let divider = columns.splitView.dividerThickness
        XCTAssertEqual(columns.sidebarWidth, 144, accuracy: 1)
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 1)

        // App-hidden tablist (`show(_:)`) collapses the sidebar at an unchanged 665 pt window width: list grows to 320.
        session.presenter.press(try node("toggle-tabs").id)
        settle("sidebar hides for app") { columns.sidebarItem?.isCollapsed == true }
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 665 - 320 - divider, accuracy: 1)

        // Showing the tablist again squeezes back to 200, and widening to 750 (still below 664 + 144) restores room.
        session.presenter.press(try node("toggle-tabs").id)
        settle("sidebar returns for app") { columns.sidebarItem?.isCollapsed == false }
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        window.setContentSize(NSSize(width: 750, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 750 - 144 - 320 - divider, accuracy: 1)

        // Collapsing the sidebar directly without resizing the window restores 320 from a squeezed 665 pt window.
        window.setContentSize(NSSize(width: 665, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        columns.sidebarItem?.isCollapsed = true
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 665 - 320 - divider, accuracy: 1)

        // Re-expanding the sidebar in a 740 pt window updates the span so a non-pointer move survives later widening.
        window.setContentSize(NSSize(width: 740, height: 500))
        window.layoutIfNeeded()
        columns.sidebarItem?.isCollapsed = false
        window.layoutIfNeeded()
        let sidebarW = columns.sidebarWidth
        XCTAssertEqual(columns.listColumnWidth, 740 - sidebarW - 320 - divider, accuracy: 1)
        columns.splitView.setPosition(sidebarW + 240, ofDividerAt: columns.listDivider)
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 240, accuracy: 1)
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(columns.listColumnWidth, 240, accuracy: 1)
    }

    /// Opening an inspector at an unchanged window width updates the tracked span so widening, closing the inspector,
    /// and non-pointer list-divider moves all follow the current available list/detail width.
    func testInspectorOpenAndCloseUpdateListColumnAndSpan() throws {
        let name = "exact.test.split.inspector." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let source = """
        routes nav
          library "/"
            book "/book/:id"
        component App
          state showAside = false
          action follow(url: string)
            nav = go(nav, url)
          action back
            nav = back(nav)
          action toggleAside
            showAside = not showAside
          view
            main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%" display="flex" flex-direction="column"
              for e in stack(nav) key=e.id
                if e.name == "library"
                  row navigationKey=`${e.id}` position="absolute" inset=0 display="flex" testId="route-library"
                    column flex=1 min-width=0
                      button press=toggleAside testId="toggle-aside"
                        text "Inspector"
                      list testId="books" flex=1 min-height=0
                        for id in ["a", "b"] key=id
                          link href=path("book", id) testId=`row-${id}`
                            text `Book ${id}`
                    if showAside
                      aside width=260 min-width=260 max-width=260 testId="inline-inspector"
                        text "Inspector"
                if e.name == "book"
                  column navigationKey=`${e.id}` position="absolute" inset=0 testId=`route-book-${e.params.id}`
                    text `About ${e.params.id}`
        """
        let session = try boot(tabs: false, size: CGSize(width: 800, height: 500), source: source)
        columns = composeAsExactMac(ExactView(session: session), width: 800, sidebar: false, autosave: name, shown: true)
        let split = try XCTUnwrap(columns)
        let window = try XCTUnwrap(self.window)
        let divider = split.splitView.dividerThickness
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)

        // Open 260 pt inspector at 800 pt: squeezes list to ~219.
        session.presenter.press(try node("toggle-aside").id)
        settle("inspector opens") { split.inspectorItem?.isCollapsed == false }
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 800 - 260 - 320 - divider, accuracy: 1)

        // Widening to 1000 pt (span 739, still below pre-inspector 799) must restore list to 320.
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)

        // Narrow back to 800 pt (list squeezed to ~219), then close inspector without resizing: list restores to 320.
        window.setContentSize(NSSize(width: 800, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 800 - 260 - 320 - divider, accuracy: 1)
        session.presenter.press(try node("toggle-aside").id)
        settle("inspector closes") { split.inspectorItem == nil }
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(split.detailWidth, 800 - 320 - divider, accuracy: 1)

        // At 860 pt, open inspector (span 599, list 279), move AXSplitter to 240, then widen to 1200: keeps 240 unsaved.
        window.setContentSize(NSSize(width: 860, height: 500))
        window.layoutIfNeeded()
        session.presenter.press(try node("toggle-aside").id)
        settle("inspector reopens") { split.inspectorItem?.isCollapsed == false }
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 860 - 260 - 320 - divider, accuracy: 1)
        let splitter = try XCTUnwrap(split.splitView.accessibilityChildren()?
            .compactMap { $0 as? NSAccessibilityElement }
            .first { $0.accessibilityRole() == .splitter })
        splitter.setAccessibilityValue(NSNumber(value: 240))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 240, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
        window.setContentSize(NSSize(width: 1200, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(split.listColumnWidth, 240, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    /// A non-pointer (VoiceOver) list-divider move survives replacing the split controller in the same window
    /// (for example when the root tablist toggles `appearance="none"`) and expires when that window closes.
    func testNonPointerMoveSurvivesControllerReplacementInSameWindowAndExpiresOnClose() throws {
        let name = "exact.test.split.replace." + UUID().uuidString
        let widthKey = "Exact Split List Width " + name
        var columns: ExactSidebarController?
        defer { closeAndClearSplitDefaults(name, controller: &columns) }

        let source = app(tabs: true)
            .replacingOccurrences(of: "  state query = \"\"", with: "  state plainTabs = false\n  state query = \"\"")
            .replacingOccurrences(of: "  action count\n", with: "  action togglePlainTabs\n    plainTabs = not plainTabs\n  action count\n")
            .replacingOccurrences(of: "row role=\"tablist\" testId=\"tabs\"", with: "row role=\"tablist\" testId=\"tabs\" appearance=(plainTabs ? \"none\" : \"auto\")")
            .replacingOccurrences(of: "list testId=\"books\" flex=1 min-height=0",
                                  with: "button press=togglePlainTabs testId=\"toggle-plain-tabs\"\n                    text \"Toggle Rail\"\n                  list testId=\"books\" flex=1 min-height=0")
        let session = try boot(tabs: true, size: CGSize(width: 1000, height: 500), source: source)
        let view = ExactView(session: session)
        columns = composeAsExactMac(view, width: 1000, sidebar: true, autosave: name, shown: true)
        let first = try XCTUnwrap(columns)
        let window = try XCTUnwrap(self.window)
        XCTAssertEqual(first.listColumnWidth, 320, accuracy: 1)

        // Move the list splitter via VoiceOver (`AXSplitter`) to 260 pt with no saved defaults key.
        let splitters = (first.splitView.accessibilityChildren() ?? [])
            .compactMap { $0 as? NSAccessibilityElement }
            .filter { $0.accessibilityRole() == .splitter }
        XCTAssertEqual(splitters.count, 2)
        try XCTUnwrap(splitters.dropFirst().first).setAccessibilityValue(NSNumber(value: 260))
        window.layoutIfNeeded()
        XCTAssertEqual(first.listColumnWidth, 260, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // Switch root tablist to `appearance="none"` and replace the controller in the same window as `ExactMac` does.
        session.presenter.press(try node("toggle-plain-tabs").id)
        settle("root tablist drops sidebar") { !view.wantsWindowSidebar && view.wantsWindowSplit }
        first.splitView.autosaveName = nil
        first.release()
        columns = nil
        window.contentViewController = nil
        window.contentView = NSView(frame: NSRect(origin: .zero, size: window.contentLayoutRect.size))
        let replacement = ExactSidebarController(view: view, autosaveName: name, minimumPageWidth: 320, sidebar: false)
        columns = replacement
        replacement.install(in: window)
        window.layoutIfNeeded()
        XCTAssertEqual(replacement.listColumnWidth, 260, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // Widening the replacement still keeps the carried 260 pt choice without persisting it.
        window.setContentSize(NSSize(width: 1200, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(replacement.listColumnWidth, 260, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))

        // Closing the window expires the in-memory choice; reusing the retained controller in a new window opens at 320.
        XCTAssertEqual(session.presenter.navigationHost.split.windowListWidth(in: window) ?? -1, 260, accuracy: 1)
        replacement.splitView.autosaveName = nil
        window.contentViewController = nil
        window.close()
        XCTAssertNil(session.presenter.navigationHost.split.windowListWidth(in: window))

        let nextWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1000, height: 500),
                                  styleMask: [.titled, .closable, .miniaturizable, .resizable],
                                  backing: .buffered, defer: false)
        nextWindow.isReleasedWhenClosed = false
        nextWindow.contentMinSize = NSSize(width: 320, height: 240)
        nextWindow.setContentSize(NSSize(width: 1000, height: 500))
        nextWindow.contentView = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 500))
        self.window = nextWindow
        replacement.install(in: nextWindow)
        nextWindow.layoutIfNeeded()
        XCTAssertEqual(replacement.listColumnWidth, 320, accuracy: 1)
        XCTAssertNil(UserDefaults.standard.object(forKey: widthKey))
    }

    /// While split, the window's own `contentMinSize` bounds the split view and `minimumPageWidth` is reserved for the unsplit page.
    func testSplitAppliesWindowMinimumAndReservesMinimumPageWidthForUnsplitPage() throws {
        let scriptedDefault = ExactDocuments.windowSizes(metadata: ["ExactWindow": ["minWidth": 720]], environment: [:], scripted: true)
        XCTAssertEqual(scriptedDefault.minimum, .zero)
        XCTAssertEqual(scriptedDefault.pageMinimumWidth, 0)
        XCTAssertEqual(scriptedDefault.size, NSSize(width: 420, height: 860))
        // An invalid `EXACT_WINDOW_MINWIDTH` override falls back to 320 (capped at width), distinct from an absent one.
        let scriptedZeroMinWidth = ExactDocuments.windowSizes(metadata: [:], environment: ["EXACT_WINDOW_MINWIDTH": "0"], scripted: true)
        XCTAssertEqual(scriptedZeroMinWidth.minimum, NSSize(width: 320, height: 0))
        XCTAssertEqual(scriptedZeroMinWidth.pageMinimumWidth, 320)
        XCTAssertEqual(scriptedZeroMinWidth.size, NSSize(width: 420, height: 860))
        let scriptedBadMinWidth = ExactDocuments.windowSizes(metadata: [:],
                                                             environment: ["EXACT_WINDOW_WIDTH": "240", "EXACT_WINDOW_MINWIDTH": "abc"],
                                                             scripted: true)
        XCTAssertEqual(scriptedBadMinWidth.minimum, NSSize(width: 240, height: 0))
        XCTAssertEqual(scriptedBadMinWidth.pageMinimumWidth, 240)
        let scriptedMinHeight = ExactDocuments.windowSizes(metadata: [:], environment: ["EXACT_WINDOW_MINHEIGHT": "560"], scripted: true)
        XCTAssertEqual(scriptedMinHeight.minimum, .zero)
        XCTAssertEqual(scriptedMinHeight.pageMinimumWidth, 0)
        let scriptedMin = ExactDocuments.windowSizes(metadata: [:],
                                                     environment: ["EXACT_WINDOW_MINWIDTH": "1000", "EXACT_WINDOW_MINHEIGHT": "560"],
                                                     scripted: true)
        XCTAssertEqual(scriptedMin.minimum, NSSize(width: 1000, height: 0))
        XCTAssertEqual(scriptedMin.size, NSSize(width: 1000, height: 860))

        let session = try boot(tabs: false, size: CGSize(width: 1000, height: 500))
        let view = ExactView(session: session)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1000, height: 500),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 320, height: 240)
        window.setContentSize(NSSize(width: 1000, height: 500))
        window.contentView = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 500))
        self.window = window
        let columns = ExactSidebarController(view: view, autosaveName: nil, minimumPageWidth: 800, sidebar: false)
        columns.install(in: window)
        window.layoutIfNeeded()
        XCTAssertTrue(columns.splits)

        // Split two-column window stops at its columns' 521 pt, not `minimumPageWidth` (800 pt).
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 200 + 320 + columns.splitView.dividerThickness, accuracy: 1)
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 1)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 1)

        // When unsplit, `minimumPageWidth` (800 pt) bounds the page again.
        session.presenter.navigationHost.split.painted = true
        settle("split turns off") { !columns.splits }
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 800, accuracy: 1)

        // A scripted `EXACT_WINDOW_MINWIDTH` applied to `window.contentMinSize` bounds the split window directly.
        session.presenter.navigationHost.split.painted = false
        var scriptedController: ExactSidebarController? = columns
        closeSplitWindow(&scriptedController)
        let scriptedWindow = NSWindow(contentRect: NSRect(origin: .zero, size: scriptedMin.size),
                                      styleMask: [.titled, .closable, .miniaturizable, .resizable],
                                      backing: .buffered, defer: false)
        scriptedWindow.isReleasedWhenClosed = false
        scriptedWindow.contentMinSize = scriptedMin.minimum
        scriptedWindow.setContentSize(scriptedMin.size)
        scriptedWindow.contentView = NSView(frame: NSRect(origin: .zero, size: scriptedMin.size))
        self.window = scriptedWindow
        let scriptedColumns = ExactSidebarController(view: view, autosaveName: nil, minimumPageWidth: scriptedMin.pageMinimumWidth, sidebar: false)
        scriptedColumns.install(in: scriptedWindow)
        scriptedWindow.layoutIfNeeded()
        scriptedWindow.setContentSize(NSSize(width: 700, height: 500))
        scriptedWindow.layoutIfNeeded()
        XCTAssertEqual(scriptedWindow.contentView?.frame.width ?? 0, 1000, accuracy: 1)
        XCTAssertEqual(scriptedColumns.listColumnWidth, 320, accuracy: 1)
    }

    /// On a 2x display, shrinking a widened sidebar in 0.5 pt increments from a squeezed split restores the list column.
    func testHalfPointSpanStepsOnRetinaDisplayRestoreASqueezedListColumn() throws {
        let session = try boot(tabs: true, size: CGSize(width: 765, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), width: 765, sidebar: true, retina: true)
        let window = try XCTUnwrap(self.window)
        let divider = columns.splitView.dividerThickness
        columns.splitView.setPosition(244, ofDividerAt: 0)
        window.layoutIfNeeded()
        XCTAssertEqual(columns.sidebarWidth, 244, accuracy: 0.5)
        XCTAssertEqual(columns.listColumnWidth, 200, accuracy: 0.5)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 0.5)

        // Step the sidebar down by 0.5 pt per layout pass from 244 to 144 (span 520 -> 620, room for 300 pt list).
        var position: CGFloat = 244
        for _ in 0..<200 {
            position -= 0.5
            columns.splitView.setPosition(position, ofDividerAt: 0)
            columns.view.needsLayout = true
            window.layoutIfNeeded()
        }
        XCTAssertEqual(columns.sidebarWidth, 144, accuracy: 0.5)
        XCTAssertEqual(columns.listColumnWidth, 765 - 144 - 320 - divider, accuracy: 0.5)
        XCTAssertEqual(columns.detailWidth, 320, accuracy: 0.5)
    }

    /// An uncapped `minWidth` above the default opening width bounds the whole window without inflating
    /// the unsplit page minimum beside a visible sidebar.
    func testUncappedMinWidthPreservesUnsplitPageMinimumBesideSidebar() throws {
        let session = try boot(tabs: true, size: CGSize(width: 1000, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), sidebar: true, minWidth: 1000)
        let window = try XCTUnwrap(self.window)
        XCTAssertTrue(columns.splits)
        window.setContentSize(NSSize(width: 600, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 1000, accuracy: 1)

        // Switching to the unsplit tab keeps the 900 pt page minimum beside the 144 pt sidebar (1044, not 1144).
        session.presenter.press(try node("tab-stats").id)
        settle("tab switches to stats") { !columns.splits }
        window.setContentSize(NSSize(width: 600, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 1044, accuracy: 1)

        // With the sidebar collapsed, the unsplit window still honors the manifest's 1000 pt minimum.
        columns.sidebarItem?.isCollapsed = true
        window.layoutIfNeeded()
        window.setContentSize(NSSize(width: 600, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 1000, accuracy: 1)
    }

    /// Lowering or raising `window.contentMinSize` (or `minSize`) while a split stays visible updates its constraint immediately.
    func testChangingWindowContentMinSizeWhileSplitUpdatesTheWidthConstraint() throws {
        let session = try boot(tabs: false, size: CGSize(width: 921, height: 500))
        let columns = composeAsExactMac(ExactView(session: session), width: 921, sidebar: false, minWidth: 720)
        let window = try XCTUnwrap(self.window)
        let columnsMin = ExactSidebarController.listMinimum + ExactSidebarController.detailMinimum + columns.splitView.dividerThickness
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 720, accuracy: 1)

        // Lowering `contentMinSize` from 720 to 320 lets the window narrow to the columns' 521 pt minimum.
        window.contentMinSize = NSSize(width: 320, height: 240)
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, columnsMin, accuracy: 1)

        // Raising `contentMinSize` back to 800 enforces 800 again, and clearing it to zero returns to 521.
        window.contentMinSize = NSSize(width: 800, height: 240)
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 800, accuracy: 1)

        window.contentMinSize = .zero
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, columnsMin, accuracy: 1)

        // Updating `window.minSize` also updates the split minimum width.
        window.minSize = NSSize(width: 750, height: 300)
        window.setContentSize(NSSize(width: 500, height: 500))
        window.layoutIfNeeded()
        XCTAssertEqual(window.contentView?.frame.width ?? 0, 750, accuracy: 1)
    }
}
#endif
