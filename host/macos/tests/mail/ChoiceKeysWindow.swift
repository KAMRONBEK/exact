extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func wait(_ reason: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(5)
      while !ready() {
        if Date() >= limit { fatalError(reason) }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    var failures: [String] = []
    var timestamp = ProcessInfo.processInfo.systemUptime
    func event(_ chars: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) -> NSEvent {
      timestamp += 0.01
      return NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: code > 110 ? flags.union(.function) : flags,
        timestamp: timestamp, windowNumber: window.windowNumber,
        context: nil, characters: chars, charactersIgnoringModifiers: chars,
        isARepeat: false, keyCode: code)!
    }
    func key(_ chars: String, _ code: UInt16, _ expected: String, line: UInt = #line) {
      window.sendEvent(event(chars, code))
      if code == 36 { wait("remove Code") { id("Code") == nil } }
      wait("line \(line) expected \(expected)") {
        host.activeFocusedMacNodeId().flatMap { host.testIds[$0] } == expected
      }
    }
    func arrow(_ input: NSEvent.SpecialKey, _ code: UInt16, _ expected: String, line: UInt = #line)
    {
      key(String(input.unicodeScalar), code, expected, line: line)
    }
    wait("load") { id("after") != nil }
    _ = NSApp.nextEvent(matching: .any, until: nil, inMode: .default, dequeue: false)
    window.layoutIfNeeded()
    window.becomeKey()
    guard host.focusMacNodeById(id("before")!, notifyEngine: true) else { fatalError("before") }
    key("\t", 48, "Code")
    for input in [event("\u{f702}", 123), event("\u{f703}", 124)] {
      if MacKeyGroups.move(input, host, in: window) { failures.append("Took horizontal arrow") }
    }
    arrow(.home, 115, "Bold")
    arrow(.downArrow, 125, "Code")
    arrow(.end, 119, "Color")
    arrow(.downArrow, 125, "Color")
    key("c", 8, "Code")
    for (chars, code) in [
      ("\u{1b}", 53), ("\u{7f}", 51), ("\u{f728}", 117),
      ("\u{f72c}", 116), ("\u{f72d}", 121),
    ] {
      let input = event(chars, UInt16(code))
      if code != 116 && code != 121 && MacKeyGroups.choiceInput(input) != nil {
        failures.append("Accepted control key \(code)")
      }
      if MacKeyGroups.move(input, host, in: window) { failures.append("Took key \(code)") }
    }
    for input in [event(" ", 49, .shift), event("\r", 36, .shift)] {
      if MacKeyGroups.move(input, host, in: window) { failures.append("Took a modified key") }
    }
    key("o", 31, "Code")
    key("l", 37, "Color")
    if host.snapshot?.text(id("selected")!) != "Code" { fatalError("focus changed selection") }
    key(" ", 49, "Color")
    wait("press") { host.snapshot?.text(id("selected")!) == "Color" }
    arrow(.upArrow, 126, "Code")
    key("\r", 36, "Color")
    key("\t", 48, "Folder")
    arrow(.rightArrow, 124, "Folder")
    wait("open") { id("Notes") != nil }
    arrow(.rightArrow, 124, "Notes")
    arrow(.leftArrow, 123, "Folder")
    arrow(.leftArrow, 123, "Folder")
    wait("close") { id("Notes") == nil }
    key("r", 15, "Readme")
    key("\t", 48, "after")
    for name in ["apple", "Child", "Other"] {
      if host.keyGroups.rank(id(name)!, host.snapshot!) != nil {
        failures.append("Grouped \(name)")
      }
    }
    func focus(_ name: String) {
      if !host.focusMacNodeById(id(name)!, notifyEngine: true) { fatalError(name) }
    }
    if host.keyGroups.rank(id("Nested")!, host.snapshot!) != -1
      || host.keyGroups.rank(id("Peer")!, host.snapshot!) != 0
    {
      failures.append("Nested item inherited selection")
    }
    focus("One")
    for input in [event("\u{f700}", 126), event("\u{f701}", 125)] {
      if MacKeyGroups.move(input, host, in: window) { failures.append("Took vertical arrow") }
    }
    arrow(.leftArrow, 123, "Two")
    arrow(.rightArrow, 124, "One")
    focus("Last")
    for input in [event("\u{f701}", 125), event("\u{f702}", 123), event("z", 6)] {
      if !MacKeyGroups.move(input, host, in: window) {
        failures.append("Unhandled boundary or unmatched input \(input.keyCode)")
      }
    }
    for (index, pair) in [("Leaf", "Branch"), ("Branch", "Hide"), ("Hide", "Last")].enumerated() {
      focus(pair.0)
      window.sendEvent(event(" ", 49))
      wait("advance") { host.snapshot?.text(id("stage")!) == String(index + 1) }
      let actual = host.activeFocusedMacNodeId().flatMap { host.testIds[$0] } ?? "none"
      if actual != pair.1 { failures.append("After \(pair.0) expected \(pair.1), got \(actual)") }
    }
    focus("Red")
    arrow(.end, 119, "Blue")
    focus("row0")
    arrow(.downArrow, 125, "row1")
    wait("heard") { host.snapshot?.text(id("heard")!) == "ArrowDownrow1" }
    focus("row0")
    let selection = host.snapshot!.text(id("selected")!)
    if id("row998") != nil || id("row401") != nil { fatalError("mounted distant options") }
    for (chars, code, expected) in [
      ("\u{f72d}", 121, "row2"), ("\u{f72c}", 116, "row0"),
      ("\u{f72b}", 119, "row998"), ("\u{f700}", 126, "row403"),
      ("\u{f701}", 125, "row998"), ("\u{f729}", 115, "row0"), ("z", 6, "row401"),
      ("e", 14, "row402"),
    ] {
      window.sendEvent(event(chars, UInt16(code)))
      wait("Expected \(expected)") {
        host.activeFocusedMacNodeId().flatMap { host.testIds[$0] } == expected
      }
      wait("listener after \(expected)") {
        host.snapshot?.text(id("heard")!).hasSuffix(expected) == true
      }
      if !hasKeyboardLook(host.views[id(expected)!]) {
        failures.append("Missing keyboard look on \(expected)")
      }
    }
    if host.snapshot!.text(id("selected")!) != selection { fatalError("focus selected an option") }
    window.sendEvent(event(" ", 49))
    wait("activate Zebra") { host.snapshot?.text(id("selected")!) == "Entry 402" }
    focus("row401")
    window.sendEvent(event("e", 14))
    wait("Fresh prefix after changing focus") {
      host.activeFocusedMacNodeId().flatMap { host.testIds[$0] } == "row403"
    }
    window.sendEvent(event("\u{f729}", 115))
    window.sendEvent(event("z", 6))
    window.sendEvent(event("e", 14))
    wait("rapid prefix after Home") { host.snapshot?.text(id("heard")!) == "erow402" }
    if !failures.isEmpty { fatalError(failures.joined(separator: ", ")) }
  }
}
