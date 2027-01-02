@discardableResult @MainActor private func spin(
  _ time: TimeInterval = 0.8, until done: () -> Bool = { false }
) -> Bool {
  let end = Date().addingTimeInterval(time)
  while Date() < end {
    if done() { return true }
    _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
  }
  return false
}

/// Waits for the engine, which answers from its worker. A release build stops without a
/// word, so the report names the check.
@MainActor private func expect(
  _ holds: @autoclosure () -> Bool, _ what: @autoclosure () -> String = "", line: Int = #line
) {
  func report(_ text: String) {
    try! "line \(line) \(text)".write(toFile: "report.json", atomically: true, encoding: .utf8)
  }
  report("")
  if !spin(5, until: holds) {
    report(what())
    preconditionFailure()
  }
}

#if canImport(AppKit, _version: 2700)
  @available(macOS 27, *)
  @MainActor private func checkRefresh(
    _ rows: SceneScrollView, _ reloads: () -> String, _ press: (String) -> Void
  ) {
    let clip = rows.contentView
    expect(rows.refreshController != nil, "missing refresh controller")
    let control = rows.refreshController!
    func wheel(_ phase: CGScrollPhase, _ y: Int32 = 0) {
      let raw = CGEvent(
        scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: y, wheel2: 0, wheel3: 0)!
      raw.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase.rawValue))
      rows.scrollWheel(with: NSEvent(cgEvent: raw)!)
    }
    func pull(_ steps: Int, _ distance: Int32) {
      wheel(.began, distance)
      for _ in 0..<steps {
        wheel(.changed, distance)
        spin(0.016)
      }
    }
    func state(_ count: Int, refreshing: Bool, _ what: String) {
      expect(
        reloads() == "reloads \(count)" && control.isRefreshing == refreshing,
        "\(what): \(reloads()), refreshing \(control.isRefreshing), \(clip.bounds)")
    }
    pull(3, 10)
    wheel(.ended)
    spin()
    state(0, refreshing: false, "a short pull")
    expect(clip.bounds.minY == 0)
    pull(40, 30)
    state(1, refreshing: true, "a pull")
    wheel(.changed, 30)
    wheel(.ended)
    spin()
    state(1, refreshing: true, "a released pull")
    expect(clip.bounds.minY < 0 && clip.scrollPosition.y == 0)
    press("Finish")
    spin()
    state(1, refreshing: false, "a finished reload")
    expect(clip.bounds.minY == 0, "a finished reload left the rows at \(clip.bounds.minY)")
    press("Hush")
    spin()
    pull(40, 30)
    wheel(.ended)
    spin()
    state(2, refreshing: false, "an action that never set refreshing")
    let page = rows.superview!
    let ways: [(String, () -> Void, () -> Void)] = [
      ("hides", { rows.isHidden = true }, { rows.isHidden = false }),
      ("leaves its window", { rows.removeFromSuperview() }, { page.addSubview(rows) }),
    ]
    for (count, (way, leave, back)) in zip(3..., ways) {
      pull(40, 30)
      state(count, refreshing: true, "a pull in a list that \(way)")
      leave()
      state(count, refreshing: false, "a list that \(way)")
      back()
      wheel(.ended)
      spin()
      state(count, refreshing: false, "a list that came back")
    }
    press("Start")
    state(4, refreshing: true, "a refresh that the app started")
    expect(clip.bounds.minY < 0, "the indicator stayed above the rows")
    clip.scrollToPosition(CGPoint(x: 0, y: 300))
    rows.reflectScrolledClipView(clip)
    spin(0.3)
    let reading = clip.bounds.minY
    press("Finish")
    spin()
    expect(
      clip.bounds.minY == reading,
      "the end of a refresh moved the rows from \(reading) to \(clip.bounds.minY)")
    press("Start")
    expect(control.isRefreshing)
    spin()
    expect(clip.bounds.minY == reading, "the start of a refresh moved the rows")
    press("Leave")
    expect(rows.window == nil)
    rows.resetForRecycle(oldId: rows.nodeId, newId: 0, host: nil)
    expect(rows.refreshController == nil && !control.isRefreshing && clip.contentInsets.top == 0)
    expect(reloads() == "reloads 4")
  }
#endif

/// Rows that change direction keep their control, whose keys and clicks follow the eye.
@MainActor private func checkDirections(
  _ window: NSWindow, _ host: SessionView, _ press: (String) -> Void
) {
  func strip(_ name: String) -> NSSegmentedControl? {
    let id = host.snapshot!.order.first { host.snapshot!.name($0) == name }!
    return host.views[id]!.subviews.compactMap { $0 as? NSSegmentedControl }.first
  }
  func arrow(_ control: NSSegmentedControl, left: Bool) {
    let key = left ? "\u{f702}" : "\u{f703}"
    control.keyDown(
      with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [.numericPad, .function],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false,
        keyCode: left ? 123 : 124)!)
  }
  func click(_ control: NSSegmentedControl, right: Bool) {
    let x = right ? control.bounds.maxX - 20 : 20
    let point = control.convert(NSPoint(x: x, y: control.bounds.midY), to: nil)
    func event(_ type: NSEvent.EventType) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: point, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
    }
    NSApp.postEvent(event(.leftMouseUp), atStart: false)
    window.sendEvent(event(.leftMouseDown))
    while let next = NSApp.nextEvent(
      matching: .any, until: Date().addingTimeInterval(0.05), inMode: .default, dequeue: true)
    {
      NSApp.sendEvent(next)
    }
  }
  // AppKit tracks a click only in a window that is ordered in.
  let origin = window.frame.origin
  window.setFrameOrigin(NSPoint(x: -3000, y: -3000))
  window.orderFrontRegardless()
  defer {
    window.orderOut(nil)
    window.setFrameOrigin(origin)
  }
  let names = ["Mode", "Modes", "Wide"]
  let controls = names.map { strip($0)! }
  for mirrored in [false, true, false] {
    for (name, control) in zip(names, controls) {
      func places() -> [CGFloat] {
        let items = strip(name)?.cell?.accessibilityChildren() as? [NSAccessibilityProtocol]
        return items?.map { $0.accessibilityFrame().minX } ?? []
      }
      expect(
        places().count == 3
          && places() == places().sorted(by: mirrored ? { $0 > $1 } : { $0 < $1 }),
        "\(name) mirrored \(mirrored): \(places())")
      expect(strip(name) === control, "\(name) lost its control, mirrored \(mirrored)")
      expect(control.selectedSegment == 1, "\(name) starts at \(control.selectedSegment)")
      let group = control.superview!
      expect(
        control.frame.minX >= -1 && control.frame.maxX <= group.bounds.maxX + 1,
        "\(name) at \(control.frame) leaves \(group.bounds)")
      let (left, right) = mirrored ? (2, 0) : (0, 2)
      arrow(control, left: true)
      expect(control.selectedSegment == left, "Left in \(name), mirrored \(mirrored)")
      arrow(control, left: false)
      expect(control.selectedSegment == 1, "Right in \(name), mirrored \(mirrored)")
      click(control, right: true)
      expect(control.selectedSegment == right, "a click in \(name), mirrored \(mirrored)")
      arrow(control, left: true)
      expect(control.selectedSegment == 1, "Left from the end of \(name)")
    }
    if mirrored { _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: "mirrored.png")) }
    press("Mirror")
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    // AppKit's concurrent tracking reads the trackpad and ignores the events of a test.
    let responsive = class_getClassMethod(
      SceneScrollView.self, #selector(getter: NSView.isCompatibleWithResponsiveScrolling))!
    let never: @convention(block) (AnyObject) -> Bool = { _ in false }
    method_setImplementation(responsive, imp_implementationWithBlock(never))
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    expect(host.snapshot != nil, "no scene")
    var scene: Snapshot { host.snapshot! }
    func press(_ name: String) {
      expect(scene.order.contains { scene.name($0) == name }, name)
      let id = scene.order.first { scene.name($0) == name && host.views[$0] is SceneControlView }!
      let pressed = host.performAccessiblePress(id)
      expect(pressed, name)
    }
    let group = scene.order.first { scene.role($0) == .radiogroup }!
    let ids = scene.children(group)
    func choose(_ segment: Int, in strip: NSSegmentedControl) {
      strip.selectedSegment = segment
      let sent = strip.sendAction(strip.action, to: strip.target)
      expect(sent)
    }
    var strip: NSSegmentedControl? {
      host.views[group]!.subviews.compactMap { $0 as? NSSegmentedControl }.first
    }
    func names() -> [String?] {
      let items = strip?.cell?.accessibilityChildren() as? [NSAccessibilityProtocol]
      return items?.map { $0.accessibilityLabel() } ?? []
    }
    expect(strip?.segmentCount == 2, "symbols fell back to single buttons")
    let first = strip!
    func images() -> [NSImage?] { (0..<2).map { first.image(forSegment: $0) } }
    let bullets = images()
    expect(bullets.allSatisfy { $0 != nil && $0!.size.width > 0 })
    expect(names() == ["List", "Grid"] && first.selectedSegment == 0)
    expect(ids.allSatisfy { host.views[$0]!.isHidden })
    host.rebuildKeyViewLoopIfNeeded()
    expect(host.nextKeyView === first && first.nextKeyView === find("until"))
    _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: "choices.png"))

    spin()
    let widths = ids.map { host.views[$0]!.frame.width }
    expect(widths.allSatisfy { $0 > 30 }, "a chosen symbol has no room around it: \(widths)")
    choose(1, in: first)
    expect(first.selectedSegment == 1)
    expect(scene.order.contains { scene.text($0) == "grid 1" })
    spin()
    let chosen = ids.map { host.views[$0]!.frame.width }
    expect(chosen == widths, "a choice moved the segments from \(widths) to \(chosen)")
    press("Rename")
    expect(strip === first && scene.children(group) == ids)
    expect(names() == ["Rows", "Grid"], "\(names())")
    expect(images()[0] !== bullets[0] && images()[0] != nil)
    press("Word")
    expect(strip === first && images()[0] == nil && images()[1] != nil)
    expect(first.label(forSegment: 0) == "Rows" && names() == ["Rows", "Grid"])
    press("Word")
    expect(images()[0] != nil && first.label(forSegment: 0) == "")
    press("Rename")
    choose(0, in: first)
    press("Lock")
    expect(!first.isEnabled(forSegment: 1) && first.isEnabled(forSegment: 0))
    choose(1, in: first)
    spin()
    expect(first.selectedSegment == 0)
    expect(scene.order.contains { scene.text($0) == "list 2" })
    let segments = first.cell!.accessibilityChildren() as! [NSAccessibilityProtocol]
    _ = segments[0].accessibilityPerformPress()
    expect(first.selectedSegment == 0 && scene.order.contains { scene.text($0) == "list 3" })
    expect(window.makeFirstResponder(first))
    func key(_ code: UInt16, _ text: String, repeatKey: Bool = false) {
      first.keyDown(
        with: NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
          windowNumber: window.windowNumber, context: nil, characters: text,
          charactersIgnoringModifiers: text, isARepeat: repeatKey, keyCode: code)!)
    }
    key(124, "\u{f703}")
    key(49, " ")
    key(49, " ", repeatKey: true)
    expect(first.selectedSegment == 0)
    // Once the worker answers Lose it has handled both key events.
    press("Lose")
    expect(strip == nil && ids.allSatisfy { !host.views[$0]!.isHidden })
    expect(
      scene.order.contains { scene.text($0) == "list 4" }, "Space presses the selected radio once")
    press("Lose")
    expect(strip != nil && names() == ["List", "Grid"])
    let mode = scene.order.first { scene.name($0) == "Mode" }!
    func picker() -> NSSegmentedControl {
      let strips = host.views[mode]!.subviews.compactMap { $0 as? NSSegmentedControl }
      expect(strips.count == 1, "expected one Mode picker")
      return strips[0]
    }
    let original = picker()
    let modes = scene.order.first { scene.name($0) == "Modes" }!
    expect(
      find("until").nextKeyView === original
        && original.nextKeyView === host.views[modes]!.subviews.first { $0 is NSSegmentedControl },
      "Mode must be one Tab stop between the date and the tabs")
    let tookFocus = window.makeFirstResponder(original)
    expect(tookFocus)
    let regular = original.frame.height
    for size in [NSControl.ControlSize.small, .large, .regular] {
      press("Resize")
      expect(
        original.controlSize == size,
        "expected \(size), got \(original.controlSize), frame \(original.frame), intrinsic \(original.intrinsicContentSize)"
      )
      expect(picker() === original && window.firstResponder === original)
      expect(original.selectedSegment == 1)
      expect(
        original.font?.pointSize == NSFont.systemFontSize(for: size),
        "wrong caption font for \(size)")
      if size == .regular {
        expect(original.frame.height == regular)
      } else {
        expect(size == .large ? original.frame.height > regular : original.frame.height < regular)
      }
    }
    let flags = scene.order.last { scene.role($0) == .radiogroup }!
    let flagged = scene.children(flags).compactMap { host.views[$0] as? SceneControlView }
    expect(flagged.count == 2 && flagged.allSatisfy { $0.symbol != nil && !$0.isHidden })
    expect(!host.views[flags]!.subviews.contains { $0 is NSSegmentedControl })
    for (name, segments) in [("Mixed", 0), ("Speed", 0), ("Range", 2), ("Own range", 0)] {
      let id = scene.order.first { scene.name($0) == name }!
      let strips = host.views[id]!.subviews.compactMap { $0 as? NSSegmentedControl }
      expect((strips.first?.segmentCount ?? 0) == segments, "\(name): \(strips)")
      let shown = scene.children(id).filter { !host.views[$0]!.isHidden }
      expect(shown.count == 2 - segments, "\(name) shows \(shown.count) buttons")
    }

    checkDirections(window, host, press)

    func find(_ testId: String) -> NSView {
      host.views[host.testIds.first { $0.value == testId }!.key]!
    }
    expect(find("until") is MacDayButton, "an empty date shows a day")
    let empty = find("until") as! MacDayButton
    expect(empty.image != nil && empty.title.isEmpty)
    // The row above takes the measured size of its symbols a moment later.
    spin()
    let place = empty.frame
    expect(empty.cell?.accessibilityLabel() == "Read by")
    window.becomeKey()
    expect(host.isWindowKey)
    let focused = window.makeFirstResponder(empty)
    expect(focused)
    press("Set")
    expect(find("until") is MacDatePicker, "missing date field")
    let dated = find("until") as! MacDatePicker
    expect(
      empty.superview == nil && dated.frame == place && dated.stringValue.contains("26"),
      "\(empty.superview as Any) \(dated.frame) \(place) \(dated.stringValue)")
    expect(window.firstResponder === dated, "the focus went to \(window.firstResponder as Any)")
    _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: "dated.png"))
    press("Clear")
    expect(dated.superview == nil)
    expect(
      window.firstResponder === find("until") && find("until") is MacDayButton,
      "the focus went to \(window.firstResponder as Any)")
    #if canImport(AppKit, _version: 2700)
      if #available(macOS 27, *) {
        checkRefresh(
          find("rows") as! SceneScrollView,
          { scene.order.map { scene.text($0) }.first { $0.hasPrefix("reloads") }! }, press)
      }
    #endif
  }
}
