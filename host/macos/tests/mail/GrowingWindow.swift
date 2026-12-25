// Exercise the responder action without touching the shared pasteboard.
private final class PasteArea: SceneTextAreaView {
  var pastes = 0

  override func pasteAsPlainText(_ sender: Any?) {
    pastes += 1
    insertText("plain 🌊", replacementRange: selectedRange())
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong owner")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while true {
        window.layoutIfNeeded()
        if ready() { return }
        if Date() > deadline { fatalError("waiting for \(label)") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    until("mount") { find("fixed") != nil }
    guard let id = find("draft"), let scroll = host.views[id] as? SceneTextAreaScroll,
      let count = find("count"), let label = host.views[count],
      let fixed = host.views[find("fixed")!] as? SceneTextAreaScroll
    else { fatalError("missing field") }
    let area = scroll.textArea
    precondition(
      area.accessibilityIdentifier() == "draft" && scroll.accessibilityIdentifier() != "draft",
      "the text area carries its testId, not the scroll view around it")
    func press(_ name: String) {
      precondition(host.performAccessiblePress(find(name)!))
    }
    var edits = 0
    func check(_ height: CGFloat, width: CGFloat = 240) {
      window.layoutIfNeeded()
      guard scroll.frame.height == height, scroll.frame.width == width,
        label.frame.minY == scroll.frame.maxY, fixed.frame.height == 44,
        fixed.borderType == .bezelBorder, area.textContainerOrigin == NSPoint(x: 15, y: 3),
        area.textContainer?.size.width == scroll.contentSize.width - 20,
        host.snapshot?.text(count) == "Edits \(edits)"
      else {
        fatalError(
          "expected \(width) × \(height) at \(edits), got \(scroll.frame), label \(label.frame), content \(scroll.contentSize), text \(area.textContainerOrigin) \(String(describing: area.textContainer?.size)) fixed \(fixed.frame)"
        )
      }
    }
    func replace(_ text: String) {
      precondition(window.makeFirstResponder(area))
      area.insertText(text, replacementRange: NSRange(location: 0, length: area.string.utf16.count))
      edits += 1
      until("edit \(edits)") { host.snapshot?.text(count) == "Edits \(edits)" }
      precondition(host.snapshot?.text(id) == text && area.string == text)
      precondition(area.selectedRange() == NSRange(location: text.utf16.count, length: 0))
    }
    func caretVisible() -> Bool {
      let rect = area.firstRect(forCharacterRange: area.selectedRange(), actualRange: nil)
      let local = area.convert(window.convertFromScreen(rect), from: nil)
      let clip = scroll.documentVisibleRect
      return local.height > 0 && local.minY >= clip.minY && local.maxY <= clip.maxY
    }
    until("fixed editor can scroll") {
      fixed.textArea.bounds.height > fixed.contentView.bounds.height
    }
    checkFixedEditor(fixed, in: window)
    press("open")
    until("open") { find("message") != nil }
    guard let message = host.views[find("message")!] as? SceneTextAreaScroll,
      message.frame.height == 32, message.textArea.string == "A\nB",
      message.textArea.textContainerOrigin == .zero, message.borderType == .noBorder
    else {
      fatalError(
        "opening a saved draft: \(String(describing: host.views[find("message")!]?.frame))")
    }
    guard let richID = find("rich"),
      let richScroll = host.views[richID] as? SceneTextAreaScroll,
      let storage = richScroll.textArea.textStorage, richScroll.textArea.formatting != nil
    else { fatalError("missing Markdown draft") }
    let rich = richScroll.textArea
    until("strong emphasis") {
      let face = storage.attribute(.font, at: 2, effectiveRange: nil) as? NSFont
      return face?.fontDescriptor.symbolicTraits.contains(.bold) == true
    }
    let style = storage.attribute(.paragraphStyle, at: 2, effectiveRange: nil) as? NSParagraphStyle
    precondition(style?.minimumLineHeight == 22.75 && style?.maximumLineHeight == 0)
    precondition(rich.typingAttributes[.paragraphStyle] as? NSParagraphStyle == style)
    precondition(host.snapshot?.node(richID)?.height == 68.25)
    precondition(storage.attribute(.kern, at: 2, effectiveRange: nil) as? Double == 1)
    guard let decimalID = find("decimal"),
      let decimal = host.views[decimalID] as? SceneTextAreaScroll,
      let scene = host.snapshot?.node(decimalID)
    else { fatalError("missing plain draft") }
    guard scene.height == 65.09375, decimal.textArea.frame.height == decimal.contentSize.height
    else {
      fatalError(
        "Plain draft scene \(scene.height), document \(decimal.textArea.frame.height) in \(decimal.contentSize.height)"
      )
    }
    checkZoomedDraft(in: window)
    // Layout measures the letter-spacing, so the editor must draw it to fit its box.
    guard let spacedID = find("spaced"),
      let spaced = (host.views[spacedID] as? SceneTextAreaScroll)?.textArea,
      let spacedLayout = spaced.textLayoutManager
    else { fatalError("missing spaced draft") }
    func checkSpaced(_ height: CGFloat) {
      until("spaced draft of \(height)") {
        spacedLayout.ensureLayout(for: spacedLayout.documentRange)
        return host.snapshot?.node(spacedID)?.height == Float(height)
          && spacedLayout.usageBoundsForTextContainer.height == height
      }
    }
    func kern(_ text: NSAttributedString?, at index: Int = 0) -> CGFloat? {
      guard let text, index < text.length else { return nil }
      return text.attribute(.kern, at: index, effectiveRange: nil) as? CGFloat
    }
    guard let codeID = find("code"), let code = host.views[codeID] as? NSTextField,
      let plainLine = host.views[find("plain")!] as? NSTextField,
      let note = (host.views[find("note")!] as? SceneTextAreaScroll)?.textArea
    else { fatalError("missing spaced fields") }
    func checkCode(_ spacing: CGFloat?) {
      until("still text with spacing \(String(describing: spacing))") {
        code.currentEditor() == nil && kern(code.attributedStringValue) == spacing
          && kern(code.placeholderAttributedString) == spacing
      }
      for text in [code.attributedStringValue, code.placeholderAttributedString] {
        guard let text, text.length > 0 else { continue }
        let line = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        precondition(line?.alignment == .center, "the letter-spacing lost the alignment")
      }
      precondition(code.accessibilityValue() as? String == code.stringValue)
      precondition(kern(plainLine.attributedStringValue) == nil)
    }
    checkCode(8)
    precondition(kern(note.textStorage) == 8 && note.typingAttributes[.kern] as? CGFloat == 8)
    precondition(note.defaultParagraphStyle?.minimumLineHeight ?? 0 == 0)
    precondition(window.makeFirstResponder(code))
    guard let line = code.currentEditor() as? NSTextView else { fatalError("missing code editor") }
    precondition(kern(line.textStorage) == 8, "the editor missed the letter-spacing")
    line.insertText("7", replacementRange: NSRange(location: 6, length: 0))
    until("typed digit") { host.snapshot?.text(codeID) == "1234567" }
    precondition(kern(line.textStorage, at: 6) == 8)
    line.insertText("", replacementRange: NSRange(location: 0, length: 7))
    until("empty code") { host.snapshot?.text(codeID) == "" }
    line.insertText("5", replacementRange: NSRange(location: 0, length: 0))
    until("first digit") { host.snapshot?.text(codeID) == "5" }
    precondition(kern(line.textStorage) == 8, "a cleared field lost its letter-spacing")
    precondition(window.makeFirstResponder(plainLine))
    guard let next = plainLine.currentEditor() as? NSTextView else { fatalError("missing editor") }
    next.insertText("7", replacementRange: NSRange(location: 6, length: 0))
    precondition(
      kern(next.textStorage) == nil && kern(next.textStorage, at: 6) == nil,
      "the next field kept the letter-spacing")
    checkSpaced(20)
    precondition(window.makeFirstResponder(spaced))
    spaced.insertText(" text", replacementRange: NSRange(location: 11, length: 0))
    checkSpaced(40)
    press("width")
    checkSpaced(20)
    checkCode(nil)
    press("width")
    checkSpaced(40)
    checkCode(8)
    let fullSize = richScroll.frame.size
    precondition(rich.frame.height == richScroll.contentSize.height)
    richScroll.setFrameSize(NSSize(width: fullSize.width, height: 44))
    window.layoutIfNeeded()
    precondition(rich.frame.height > richScroll.contentSize.height)
    richScroll.setFrameSize(fullSize)
    window.layoutIfNeeded()
    guard rich.frame.height == richScroll.contentSize.height else {
      fatalError("restored draft height \(rich.frame.height) in \(richScroll.contentSize.height)")
    }
    precondition(window.makeFirstResponder(rich))
    let end = NSRange(location: storage.length, length: 0)
    rich.insertText("!", replacementRange: end)
    until("typing after emphasis") { host.snapshot?.text(richID) == "**One**\nTwo\nThree!" }
    precondition(
      storage.attribute(.paragraphStyle, at: end.location, effectiveRange: nil) as? NSParagraphStyle
        == style)
    precondition(storage.attribute(.kern, at: end.location, effectiveRange: nil) as? Double == 1)
    check(50)
    guard let prompt = area.subviews.compactMap({ $0 as? NSTextField }).first,
      !prompt.isHidden,
      prompt.alignmentRect(forFrame: prompt.frame)
        == NSRect(origin: area.textContainerOrigin, size: NSSize(width: 220, height: 40))
    else { fatalError("placeholder rectangle") }
    replace("One")
    check(30)
    scroll.additionalSafeAreaInsets.top = 6
    window.layoutIfNeeded()
    let clip = scroll.contentView
    let top = -clip.contentInsets.top
    precondition(top == -6 && area.minSize.height == clip.bounds.height + top)
    clip.scroll(to: NSPoint(x: 0, y: top))
    area.applyGrowingEditor(host.snapshot?.row(id, .textstyle))
    window.layoutIfNeeded()
    precondition(clip.bounds.minY == top, "restyling hid the start of the draft")
    scroll.additionalSafeAreaInsets.top = 0
    window.layoutIfNeeded()
    replace("One\n")
    check(50)
    replace("One\nTwo\nThree\nFour")
    check(90)
    guard let plain = area.textStorage,
      let line = plain.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
        as? NSParagraphStyle,
      line.minimumLineHeight == 20, line.maximumLineHeight == 20
    else { fatalError("line height") }
    until("fourth line") { caretVisible() }
    press("height")
    until("fourth line after shrinking") { scroll.frame.height == 50 && caretVisible() }
    check(50)
    message.textArea.scroll(NSPoint(x: 0, y: message.textArea.bounds.height))
    rich.scroll(NSPoint(x: 0, y: rich.bounds.height))
    guard message.frame.height == 31, message.documentVisibleRect.maxY >= 32,
      host.snapshot?.node(richID)?.height == 68, richScroll.documentVisibleRect.maxY >= 68.25
    else {
      fatalError(
        "Capped editors show \(message.documentVisibleRect) and \(richScroll.documentVisibleRect)")
    }
    press("height")
    until("restore height") { scroll.frame.height == 90 && caretVisible() }
    check(90)
    precondition(
      rich.frame.height == richScroll.contentSize.height && richScroll.documentVisibleRect.minY == 0
    )
    // A command commits composition. Resize the native view directly
    // to exercise a geometry change while the input method is active.
    area.setMarkedText(
      "かな", selectedRange: NSRange(location: 2, length: 0),
      replacementRange: area.selectedRange())
    let mark = area.markedRange()
    let composing = area.selectedRange()
    precondition(area.hasMarkedText() && caretVisible())
    for height: CGFloat in [50, 90] {
      scroll.setFrameSize(NSSize(width: 240, height: height))
      window.layoutIfNeeded()
      precondition(scroll.frame.height == height && caretVisible())
      precondition(window.firstResponder === area && area.markedRange() == mark)
      precondition(area.selectedRange() == composing)
    }
    check(90)
    area.insertText("仮名", replacementRange: mark)
    edits += 1
    until("converted text") { host.snapshot?.text(id) == "One\nTwo\nThree\nFour仮名" }
    replace("One\nTwo\nThree\nFour\nFive\nSix")
    check(90)
    until("scroll at cap") {
      area.frame.height >= 130 && scroll.contentView.bounds.maxY >= 123
    }
    // Narrowing wraps the same draft below the height limit.
    let phrase = "One two three four five six seven eight nine ten eleven twelve"
    replace(phrase)
    until("wide caret") { caretVisible() }
    let selection = area.selectedRange()
    press("width")
    until("narrow reflow") { scroll.frame.width == 88 && scroll.frame.height == 90 }
    until("visible last line after reflow") { caretVisible() }
    precondition(window.firstResponder === area && area.selectedRange() == selection)
    press("width")
    until("wide again") { scroll.frame.width == 240 && caretVisible() }
    precondition(area.string == phrase && host.snapshot?.text(count) == "Edits \(edits)")
    // Scrolling away from the insertion point opts out of following it.
    replace(String(repeating: phrase + " ", count: 4))
    until("long draft") { scroll.frame.height == 90 && caretVisible() }
    scroll.contentView.scroll(to: .zero)
    scroll.reflectScrolledClipView(scroll.contentView)
    precondition(!caretVisible())
    press("width")
    until("reading earlier lines") { scroll.frame.width == 88 }
    guard scroll.documentVisibleRect.minY == 0, !caretVisible() else {
      fatalError("narrowing pulled the reader back to the caret")
    }
    press("width")
    until("restore earlier lines") { scroll.frame.width == 240 }
    precondition(scroll.documentVisibleRect.minY == 0)
    replace("One two three four")
    check(30)
    until("reset scroll") { scroll.contentView.bounds.minY == 0 }
    press("width")
    until("narrow") { scroll.frame.width == 88 }
    check(50, width: 88)
    press("width")
    until("wide") { scroll.frame.width == 240 }
    check(30)
    precondition(window.makeFirstResponder(area))
    area.setMarkedText(
      "あ", selectedRange: NSRange(location: 1, length: 0),
      replacementRange: NSRange(location: 0, length: area.string.utf16.count))
    precondition(area.hasMarkedText())
    check(30)
    area.insertText("愛", replacementRange: area.markedRange())
    edits += 1
    until("commit") { host.snapshot?.text(id) == "愛" }
    check(30)
    press("clear")
    until("clear") { area.string.isEmpty }
    check(50)

    precondition(window.makeFirstResponder(rich))
    rich.insertText("# Heading", replacementRange: NSRange(location: 0, length: storage.length))
    until("heading") {
      let face = storage.attribute(.font, at: 2, effectiveRange: nil) as? NSFont
      return host.snapshot?.text(richID) == "# Heading" && (face?.pointSize ?? 0) > 15
    }
    guard let layout = rich.textLayoutManager else { fatalError("missing TextKit layout") }
    layout.ensureLayout(for: layout.documentRange)
    let heading = layout.textLayoutFragment(for: layout.documentRange.location)
    precondition((heading?.layoutFragmentFrame.height ?? 0) > 22.75)

    let probe = PasteArea(nodeId: id, frame: NSRect(x: 0, y: 0, width: 200, height: 80))
    host.addSubview(probe)
    defer { probe.removeFromSuperview() }
    probe.string = "a draft"
    func pasteKey(_ flags: NSEvent.ModifierFlags) -> NSEvent {
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: "V", charactersIgnoringModifiers: "V", isARepeat: false,
        keyCode: 9)!
    }
    let shortcut = pasteKey([.command, .shift])
    precondition(window.makeFirstResponder(area))
    precondition(!probe.performKeyEquivalent(with: shortcut))
    precondition(window.makeFirstResponder(probe))
    probe.setSelectedRange(NSRange(location: 2, length: 5))
    probe.isEditable = false
    _ = probe.performKeyEquivalent(with: shortcut)
    probe.isEditable = true
    _ = probe.performKeyEquivalent(with: pasteKey([.command, .control, .shift]))
    precondition(probe.pastes == 0)
    probe.setSelectedRange(NSRange(location: 2, length: 5))
    guard probe.performKeyEquivalent(with: shortcut), probe.pastes == 1,
      probe.string == "a plain 🌊", probe.selectedRange().location == probe.string.utf16.count
    else { fatalError("plain paste did not replace the selection") }
    until("paste undo") { probe.editorUndo.canUndo }
    probe.undo(nil)
    precondition(probe.string == "a draft")
    probe.setSelectedRange(NSRange(location: 2, length: 5))
    probe.keyDown(with: shortcut)
    precondition(probe.pastes == 2 && probe.string == "a plain 🌊")
  }
}

@MainActor private func checkZoomedDraft(in window: NSWindow) {
  let page = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 200))
  window.contentView!.addSubview(page)
  defer { page.removeFromSuperview() }
  let scale = 0.5 / window.backingScaleFactor
  page.scaleUnitSquare(to: NSSize(width: scale, height: scale))
  let frame = NSRect(x: 0, y: 101, width: 240, height: 67.5)
  let snapped = PixelGrid(scale: 0.5).snapRect(frame, origin: frame.origin)
  let scroll = SceneTextAreaScroll(frame: snapped)
  page.addSubview(scroll)
  scroll.borderType = .noBorder
  let editor = MacAreaView(nodeId: 0, frame: .zero)
  scroll.documentView = editor
  editor.growingHeight = frame.height
  editor.applyContentBox(NSEdgeInsets(), in: scroll)
  editor.applyPlainStyle(.systemFont(ofSize: 14), .labelColor)
  editor.applyControlledValue("One\nTwo\nThree")
  var style = ExactSceneTextStyle()
  style.line_height_set = 1
  style.line_height = 22.5
  editor.applyGrowingEditor(style)
  window.layoutIfNeeded()
  guard let layout = editor.textLayoutManager else { fatalError("missing draft layout") }
  layout.ensureLayout(for: layout.documentRange)
  precondition(layout.usageBoundsForTextContainer.height == frame.height)
  precondition(scroll.contentSize.height == 66 && editor.frame.height == 66)
  // During reflow the usage bounds can be empty even though the last line still overflows.
  editor.growingHeight = frame.height - 1.0 / 64
  layout.invalidateLayout(for: layout.documentRange)
  editor.setFrameSize(editor.frame.size)
  editor.scroll(NSPoint(x: 0, y: editor.bounds.height))
  precondition(scroll.documentVisibleRect.maxY >= frame.height)
}

@MainActor private func checkFixedEditor(_ scroll: SceneTextAreaScroll, in window: NSWindow) {
  let editor = scroll.textArea
  let end = NSRange(location: editor.string.utf16.count, length: 0)
  let frame = scroll.frame
  let selection = editor.selectedRange()
  editor.scrollToEndOfDocument(nil)
  for extra: CGFloat in [0, 10.5, 14, 0] {
    scroll.additionalSafeAreaInsets.bottom = extra
    window.layoutIfNeeded()
    let clip = scroll.contentView
    let rect = editor.firstRect(forCharacterRange: end, actualRange: nil)
    let local = editor.convert(window.convertFromScreen(rect), from: nil)
    let last = clip.bounds.maxY - clip.contentInsets.bottom
    guard local.height > 0, local.minY >= clip.bounds.minY,
      abs(last - local.maxY - editor.textContainerInset.height) <= 1,
      clip.bounds.minY > 0, clip.contentInsets.bottom >= extra - 1,
      scroll.frame == frame, editor.selectedRange() == selection
    else {
      fatalError("Fixed editor at \(extra) cannot reach its last line \(local) in \(clip.bounds)")
    }
  }
  let clip = scroll.contentView
  editor.scroll(NSPoint(x: 0, y: clip.bounds.minY / 2))
  let middle = clip.bounds.minY
  precondition(middle > 0 && clip.bounds.maxY < editor.bounds.maxY)
  for extra: CGFloat in [10, 0] {
    scroll.additionalSafeAreaInsets.bottom = extra
    window.layoutIfNeeded()
    precondition(clip.bounds.minY == middle && editor.selectedRange() == selection)
  }
}
