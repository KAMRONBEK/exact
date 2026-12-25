class EditorWindow: NSWindow {
  weak var forwardedEditor: NSTextView?
  override var firstResponder: NSResponder? { forwardedEditor ?? super.firstResponder }
}

private final class KeyPopoverWindow: NSWindow {
  override var isKeyWindow: Bool { true }
}

@MainActor private final class ShortcutProbe: NSObject {
  var presses = 0
  @objc func press() { presses += 1 }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(5)
      while !ready() {
        if Date() > limit { fatalError("waiting for \(label), keys \(text("keys") ?? "nil")") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until("editor") { find("edit") != nil }
    let scroll = host.views[find("edit")!] as! SceneTextAreaScroll
    let area = scroll.textArea
    precondition(window.makeFirstResponder(area))
    func stroke(
      _ value: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = [], repeating: Bool = false,
      recipient: NSWindow? = nil
    ) -> NSEvent {
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: (recipient ?? macInputWindow(host)!).windowNumber,
        context: nil, characters: value, charactersIgnoringModifiers: value, isARepeat: repeating,
        keyCode: code)!
    }
    func route(_ value: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) -> Bool {
      let owned = routeAppEditorKey(host, macInputWindow(host)!, stroke(value, code, flags))
      if macInputWindow(host) === window {
        until("delivery") { !host.shortcutInput.hasPendingKey }
      }
      return owned
    }
    func check(_ ok: Bool, _ name: String) {
      if !ok { fatalError("editor key: \(name)") }
    }
    check(route("\t", 48) == !expectsWorker, "collapsed Tab")
    until("Tab") { text("keys") == "Tab" }
    for flags: NSEvent.ModifierFlags in [.option, .shift, .command, .control] {
      check(!route("\r", 36, flags), "Return with modifier \(flags.rawValue)")
    }
    check(route("\r", 36), "send inserted a newline")
    until("expanded") { text("keys") == "TabEnterEnterEnterEnterEnter" }
    check(route("\t", 48), "suggestion Tab")
    check(route("\u{f701}", 125, [.numericPad, .function]), "suggestion Down")
    check(route("\u{f700}", 126), "suggestion Up")
    check(!route("\u{f700}", 126, .shift), "selection")
    check(route("\u{1b}", 53), "Escape")
    until("dismissed") { text("keys")?.hasSuffix("Escape") == true }
    check(route("\u{3}", 76), "keypad Enter")
    area.setMarkedText(
      "한", selectedRange: NSRange(location: 1, length: 0),
      replacementRange: NSRange(location: 0, length: 0))
    check(!route("\r", 36) && area.hasMarkedText(), "composition")
    check(!route("\u{f700}", 126) && area.hasMarkedText(), "marked Up")
    area.insertText("ㅎ", replacementRange: area.markedRange())
    // An input method can replace the previous character without moving the caret.
    func compose(_ editor: NSTextView) {
      until("first caret") { text("last") == "1:1:ㅎ" }
      for letter in ["하", "한"] {
        editor.insertText(letter, replacementRange: NSRange(location: 0, length: 1))
        until("caret after \(letter)") { text("last") == "1:1:\(letter)" }
      }
    }
    compose(area)
    if !window.isKeyWindow { window.becomeKey() }
    let drafted = area.string
    window.sendEvent(stroke("\u{f72d}", 121, .function))
    check(window.performKeyEquivalent(with: stroke("z", 6, .command)), "Undo shortcut")
    check((area.string == drafted) == expectsWorker, "Undo timing after Page Down")
    until("Undo") { area.string != drafted }
    let line = host.views[find("line")!] as! SceneTextField
    precondition(window.makeFirstResponder(line))
    line.activeEditor!.insertText("ㅎ", replacementRange: NSRange(location: 0, length: 0))
    compose(line.activeEditor!)

    let editor = line.activeEditor!
    editor.setSelectedRange(NSRange(location: 1, length: 0))
    let arrows: NSEvent.ModifierFlags = [.numericPad, .function]
    check(window.firstResponder === editor && host.isWindowKey, "field must own focus")
    window.sendEvent(stroke("\u{f700}", 126, arrows))
    until("field handler") {
      text("keys")?.hasSuffix("ArrowUp") == true && !host.shortcutInput.hasPendingKey
    }
    check(editor.selectedRange().location == 1, "prevented Up moved the field caret")

    check(route("\u{f729}", 115), "Home without a frame")
    check(route("\u{f72b}", 119) == expectsWorker, "End")
    check(route("\u{f72c}", 116) == expectsWorker, "Page Up")
    check(route("\u{f72d}", 121) == expectsWorker, "Page Down")
    check(route("\t", 48, .shift), "backward Tab")
    check(window.firstResponder === editor, "prevented backward Tab changed focus")
    let before = text("keys")!
    window.sendEvent(stroke("\u{f700}", 126, arrows, repeating: true))
    window.sendEvent(stroke("\u{f700}", 126, arrows, repeating: true))
    window.sendEvent(stroke("\t", 48))
    window.sendEvent(stroke("x", 7))
    until("repeated keys") { text("keys") == before + "ArrowUpArrowUpTabx" }
    check(editor.string == "한x" && window.firstResponder === editor, "prevented Tab or repeat")

    editor.setSelectedRange(NSRange(location: 0, length: 0))
    window.sendEvent(stroke("\u{f701}", 125, arrows))
    window.sendEvent(stroke("y", 16))
    if expectsWorker {
      check(editor.string == "한x" && editor.selectedRange().location == 0, "input overtook Down")
    }
    until("allowed movement before insertion") { text("keys")?.hasSuffix("xArrowDowny") == true }
    check(editor.string == "한xy", "Down must precede the next letter")

    let plain = host.views[find("plain")!] as! SceneTextField
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    window.sendEvent(stroke("\u{f701}", 125, arrows))
    precondition(window.makeFirstResponder(plain))
    let next = plain.activeEditor!
    next.setSelectedRange(NSRange(location: 0, length: 0))
    until("changed field") {
      text("keys")?.hasSuffix("yArrowDown") == true && !host.shortcutInput.hasPendingKey
    }
    check(next.selectedRange().location == 0, "a shared editor replayed another field's key")
    window.sendEvent(stroke("\u{f701}", 125, arrows))
    check(next.selectedRange().location == 3, "a field without a listener waited")

    precondition(window.makeFirstResponder(line))
    let original = line.activeEditor!
    original.setSelectedRange(NSRange(location: 0, length: 0))
    window.sendEvent(stroke("\u{f701}", 125, arrows))
    window.resignKey()
    until("resigned window") { text("keys")?.hasSuffix("ArrowDownArrowDown") == true }
    if expectsWorker {
      check(original.selectedRange().location == 0, "a resigned window moved its caret")
    }

    // Escape closes the suggestions of an editor before the dialog around it.
    precondition(window.makeFirstResponder(area))
    _ = route("o", 31)
    until("dialog") { appOpenDialogsCount(host) == 1 && find("answer") != nil }
    let answer = (host.views[find("answer")!] as! SceneTextAreaScroll).textArea
    precondition(answer.window!.makeFirstResponder(answer))
    check(route("\u{1b}", 53), "Escape in a dialog")
    until("closed") { appOpenDialogsCount(host) == 0 }
    let dialogs = MacDialogHost(background: false)
    dialogs.host = host
    host.dialogHostStorage = dialogs
    window.makeKeyAndOrderFront(nil)
    precondition(window.makeFirstResponder(area))
    window.sendEvent(stroke("p", 35))
    until("popover") { dialogs.inputWindow != nil && dialogs.inputWindow !== window }
    // An offscreen popover cannot become key. Give its content the key window
    // and shared first responder AppKit supplies when the parent receives keys.
    let popover = dialogs.nativePopovers.popovers.first!
    let content = popover.contentViewController!.view
    let panel = KeyPopoverWindow(
      contentRect: content.bounds, styleMask: .borderless, backing: .buffered, defer: false)
    content.removeFromSuperview()
    panel.contentView = content
    window.addChildWindow(panel, ordered: .above)
    let query = (host.views[find("query")!] as! SceneTextAreaScroll).textArea
    precondition(panel.makeFirstResponder(query))
    let down = stroke("\u{f701}", 125, arrows, recipient: window)
    check(!routeAppEditorKey(host, window, down), "unshared editor accepted parent key")
    window.forwardedEditor = query
    check(
      macInputWindow(host) === panel && query.window === panel && panel.isKeyWindow
        && panel.firstResponder === query && window.firstResponder === query, "shared popover focus"
    )
    NSApp.sendEvent(down)
    NSApp.sendEvent(stroke("\r", 36, recipient: window))
    until("popover keys") { text("keys")?.hasSuffix("pArrowDownEnter") == true }
    check(query.string.isEmpty, "suggestion inserted newline")
    window.forwardedEditor = nil
    window.removeChildWindow(panel)
    panel.orderOut(nil)
    popover.performClose(nil)
    until("popover closed") { dialogs.openDialogCount == 0 }
    window.orderOut(nil)

    precondition(window.makeFirstResponder(area))
    window.sendEvent(stroke("o", 31))
    until("dialog again") { appOpenDialogsCount(host) == 1 && find("answer") != nil }
    let again = (host.views[find("answer")!] as! SceneTextAreaScroll).textArea
    until("native sheet") { again.window?.sheetParent === window }
    precondition(again.window!.makeFirstResponder(again))
    check(route("\u{f700}", 126, arrows), "prevented Up in a sheet")
    until("sheet key") { text("keys")?.hasSuffix("ArrowUp") == true }
    if expectsWorker {
      NSApp.sendEvent(stroke("\u{f700}", 126, arrows))
      NSApp.sendEvent(stroke("z", 6))
      until("typing in a sheet") { text("keys")?.hasSuffix("ArrowUpArrowUpz") == true }
      check(again.string == "z", "sheet input order")
      // The menu bar gets a shortcut that waited behind Up.
      let probe = ShortcutProbe()
      let menu = NSMenu()
      menu.addItem(withTitle: "Probe", action: #selector(ShortcutProbe.press), keyEquivalent: "9")
        .target = probe
      let holder = NSApp.mainMenu!.addItem(withTitle: "Probe", action: nil, keyEquivalent: "")
      holder.submenu = menu
      NSApp.sendEvent(stroke("\u{f700}", 126, arrows))
      NSApp.sendEvent(stroke("9", 25, .command))
      check(probe.presses == 0, "a shortcut overtook Up in a sheet")
      until("shortcut in a sheet") { probe.presses == 1 }
      until("shortcut key") { text("keys")?.hasSuffix("ArrowUp9") == true }
      NSApp.mainMenu!.removeItem(holder)
    } else {
      let letter = stroke("z", 6)
      check(!routeAppEditorKey(host, again.window!, letter), "ordinary letter in a sheet")
      again.window!.sendEvent(letter)
      check(again.string == "z", "direct sheet input")
    }
    check(!route("\r", 36), "a plain editor's newline")
    until("dialog suggestions") { text("open") == "true" }
    check(route("\r", 36), "suggestion Return")
    until("second Return") { text("keys")?.hasSuffix("EnterEnter") == true }
    check(route("\u{1b}", 53), "Escape from suggestions")
    until("suggestions closed") { text("open") == "false" }
    check(appOpenDialogsCount(host) == 1, "the dialog closed with its suggestions")
  }
}
