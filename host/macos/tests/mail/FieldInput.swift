struct MacFieldHints {
  let correctionOff, substitutionsOff, spellingOff: UInt32
}

protocol MacBorderSurface {}
struct MacBorderLayers {
  func layout(_ view: NSView) {}
}

func macMenuTitle(_ name: String) -> String { name }

final class SessionView {
  var changes: [String] = []
  var candidates: [String] = []
  func deliverMarked(_ field: any MacTextDraft, _ generation: UInt32, _ text: String) -> Bool {
    candidates.append(text)
    return true
  }
  var ends: [String] = []
  func compositionGeneration(_ field: any MacTextDraft) -> UInt32? { 1 }
  func mounts(_ field: any MacTextDraft) -> Bool { true }
  func flushPendingFocusOut() {}
  @MainActor func deliverComposition(
    _ field: any MacTextDraft, _ generation: UInt32, _ text: String, _ data: String,
    heard: Bool
  ) {
    precondition(field.draftText == text, "the deferred write preceded completion")
    ends.append(text + "|" + data)
  }
  var submissions: [UInt32] = []
  @discardableResult
  func deliverFieldText(nodeId: UInt32, value: String) -> Bool {
    precondition(nodeId == 7)
    changes.append(value)
    return true
  }
  func deliverFieldFocus(nodeId: UInt32, focused: Bool) {}
  func noteFieldBlur(_ node: UInt32) {}
  var reads = true
  func readsField(_ id: UInt32) -> Bool { reads }
  func prepareFieldTraversal(_ command: Selector, editor: NSTextView) {}
  func deliverFieldSubmit(nodeId: UInt32) { submissions.append(nodeId) }
}

NSApplication.shared.setActivationPolicy(.prohibited)
let frame = NSRect(x: 0, y: 0, width: 240, height: 28)
let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: true)
let other = NSTextField(frame: frame)
window.contentView!.addSubview(other)
let host = SessionView()
let plain = SceneTextField(nodeId: 7, frame: frame)
let secure = SceneSecureTextField(nodeId: 7, frame: frame)
plain.host = host
secure.host = host

for field in [plain, secure] as [NSTextField] {
  window.contentView!.addSubview(field)
  for spelling in ["é", "e\u{301}"] {
    field.applyPlaceholder(spelling, colour: .labelColor)
    precondition(field.placeholderAttributedString!.string.utf8.elementsEqual(spelling.utf8))
  }
  precondition(window.makeFirstResponder(other))
  let originalEditor = other.currentEditor()!
  let cell = field.cell!
  let setter = #selector(NSAccessibilityProtocol.setAccessibilityValue(_:))
  precondition(cell.isAccessibilitySelectorAllowed(setter))
  cell.setAccessibilityValue("contrast")
  precondition(field.currentEditor() == nil && field.stringValue == "contrast")
  precondition(window.firstResponder === originalEditor && other.currentEditor() === originalEditor)
  precondition((cell.accessibilityValue() as? String == "contrast") == (field === plain))
  precondition(host.changes == ["contrast"], "unfocused accessibility edit")
  cell.setAccessibilityValue("contrast")
  field.isEditable = false
  precondition(!cell.isAccessibilitySelectorAllowed(setter))
  cell.setAccessibilityValue("read-only")
  field.isEditable = true
  field.isEnabled = false
  precondition(!cell.isAccessibilitySelectorAllowed(setter))
  cell.setAccessibilityValue("disabled")
  field.isEnabled = true
  precondition(field.stringValue == "contrast" && host.changes == ["contrast"])

  precondition(window.makeFirstResponder(field))
  let editor = field.currentEditor() as! NSTextView
  cell.setAccessibilityValue("updated")
  cell.setAccessibilityValue("updated")
  precondition(editor.string == "updated" && host.changes == ["contrast", "updated"])
  editor.insertText("!", replacementRange: NSRange(location: 7, length: 0))
  editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
  precondition(host.submissions == [7] && host.ends.isEmpty)
  precondition(window.makeFirstResponder(nil))
  precondition(host.changes == ["contrast", "updated", "updated!"])
  host.submissions.removeAll()
  field.removeFromSuperview()
  host.changes.removeAll()
}

plain.changeOnly = true
secure.changeOnly = true
plain.applyControlledValue("start")
secure.applyControlledValue("start")
for field in [plain, secure] as [NSTextField & MacTextDraft] {
  window.contentView!.addSubview(field)
  let cell = field.cell!
  cell.setAccessibilityValue("é")
  cell.setAccessibilityValue("e\u{301}")
  precondition(host.changes.map { Array($0.utf8) } == [[195, 169], [101, 204, 129]])
  precondition(window.makeFirstResponder(field))
  cell.setAccessibilityValue("")
  precondition(field.draftText.isEmpty && host.changes.count == 2)
  precondition(window.makeFirstResponder(nil))
  precondition(host.changes.count == 3 && host.changes.last == "")
  field.removeFromSuperview()
  host.changes.removeAll()
}

// AppKit positions a bordered editor through drawingRect. A bare editor
// needs the same rectangle immediately, before the first layout pass.
let token = NSTokenField(frame: frame)
token.cell = SceneRecipientCell(textCell: "")
token.isEditable = true
token.isSelectable = true
token.usesSingleLineMode = true
token.lineBreakMode = .byClipping
func click(_ field: NSTextField, at point: NSPoint) {
  func mouse(_ type: NSEvent.EventType) -> NSEvent {
    NSEvent.mouseEvent(
      with: type, location: point, modifierFlags: [],
      timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
      context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
  }
  NSApp.postEvent(mouse(.leftMouseUp), atStart: true)
  field.cell!.edit(
    withFrame: field.bounds, in: field, editor: window.fieldEditor(true, for: field)!,
    delegate: field, event: mouse(.leftMouseDown))
}
for field in [plain, secure, token] as [NSTextField] {
  window.contentView!.addSubview(field)
  let cell = field.cell as! MacInsetCell
  for bezel in [true, false] {
    field.isBezeled = bezel
    if !bezel { field.isBordered = false }
    cell.edges = NSEdgeInsets(top: 2, left: 26, bottom: 4, right: 9)
    field.stringValue = "abcdefghijklmnopqrst"
    window.layoutIfNeeded()
    let expected = cell.drawingRect(forBounds: field.bounds)
    for clicks in [false, true] {
      if clicks {
        click(field, at: NSPoint(x: 64, y: 14))
      } else {
        precondition(window.makeFirstResponder(field))
      }
      let editor = field.currentEditor() as! NSTextView
      let clip = editor.superview as! NSClipView
      precondition(
        clip.frame == expected, "\(type(of: field)) expected \(expected), got \(clip.frame)")
      if clicks && field !== token { precondition(editor.selectedRange().length == 0) }
      window.layoutIfNeeded()
      precondition(clip.frame == expected)
      if field !== token {
        let selection = editor.selectedRange()
        for left: CGFloat in [10, 26] {
          cell.edges.left = left
          field.needsLayout = true
          window.layoutIfNeeded()
          let next = cell.drawingRect(forBounds: field.bounds)
          precondition(clip.frame == next, "live padding expected \(next), got \(clip.frame)")
          precondition(field.currentEditor() === editor && editor.selectedRange() == selection)
        }
      }
      precondition(window.makeFirstResponder(nil))
    }
  }
  field.removeFromSuperview()
}

// AppKit insets the editor of a bare field that has no focus ring. Its text stays where a field
// with a ring shows it. Long text stays on the one line that the field shows.
let padding = NSEdgeInsets(top: 2, left: 26, bottom: 4, right: 9)
for (field, edges) in [plain, secure, token].flatMap({ [($0, NSEdgeInsets()), ($0, padding)] }) {
  let cell = field.cell as! MacInsetCell
  cell.edges = edges
  field.frame = NSRect(x: 0, y: 0, width: 60, height: 14)
  (field.isBezeled, field.isBordered) = (false, false)
  window.contentView!.addSubview(field)
  let line = NSLayoutManager().defaultLineHeight(for: field.font!)
  var place: NSPoint?
  for (ring, clicks) in [(NSFocusRingType.default, false), (.none, false), (.none, true)] {
    field.focusRingType = ring
    field.stringValue = "a"
    if clicks {
      click(field, at: NSPoint(x: 40, y: 7))
    } else {
      precondition(window.makeFirstResponder(field))
    }
    let editor = field.currentEditor() as! NSTextView
    func rect(_ index: Int) -> NSRect {
      editor.firstRect(forCharacterRange: NSRange(location: index, length: 1), actualRange: nil)
    }
    func check(_ step: String, start: Bool = true) {
      let label = "\(step), \(type(of: field)), left \(edges.left), click \(clicks)"
      let beside = rect(max(0, editor.selectedRange().location - 1))
      let clip = editor.superview!
      let shown = window.convertToScreen(clip.convert(clip.bounds, to: nil))
      precondition(!beside.isEmpty && shown.contains(beside), "\(label): \(beside) in \(shown)")
      precondition(editor.frame.height < 2 * line, "\(label): the text wrapped")
      if start {
        place = place ?? rect(0).origin
        precondition(rect(0).origin == place, "\(label): \(rect(0)) left \(place!)")
      }
    }
    func layout() {
      field.needsLayout = true
      field.layoutSubtreeIfNeeded()
    }
    check("focus")
    layout()
    check("layout")
    // AppKit scrolls the editor before the field's next layout.
    editor.insertText("b", replacementRange: editor.selectedRange())
    check("edit")
    if field !== token {
      editor.insertText(
        String(repeating: " wide", count: 20), replacementRange: editor.selectedRange())
      layout()
      check("typing", start: false)
      editor.moveToBeginningOfDocument(nil)
      check("home")
    }
    precondition(window.makeFirstResponder(nil))
  }
  field.removeFromSuperview()
}
window.contentView!.addSubview(plain)
host.changes.removeAll()
plain.changeOnly = false
plain.applyControlledValue("前後")
precondition(window.makeFirstResponder(plain))
let editor = plain.currentEditor() as! NSTextView
let current = NSRange(location: NSNotFound, length: 0)
@MainActor func mark(_ start: Int) {
  editor.setSelectedRange(NSRange(location: start, length: 0))
  for candidate in ["か", "かな"] {
    editor.setMarkedText(
      candidate, selectedRange: NSRange(location: candidate.utf16.count, length: 0),
      replacementRange: current)
  }
}
mark(1)
precondition(host.candidates == ["前か後", "前かな後"], "provisional input \(host.candidates)")
precondition(host.changes.isEmpty && host.ends.isEmpty)
editor.unmarkText()
precondition(host.changes.isEmpty && host.ends == ["前かな後|かな"])
mark(3)
editor.insertText("仮名", replacementRange: current)
precondition(host.changes == ["前かな仮名後"])
mark(5)
editor.setMarkedText("", selectedRange: NSRange(), replacementRange: current)
@MainActor func waitForEnds(_ count: Int) {
  let deadline = Date().addingTimeInterval(3)
  while host.ends.count < count && Date() < deadline {
    RunLoop.main.run(mode: .default, before: deadline)
  }
}
waitForEnds(3)
precondition(host.ends == ["前かな後|かな", "前かな仮名後|仮名", "前かな仮名後|"])
precondition(host.changes == ["前かな仮名後", "前かな仮名後"] && window.firstResponder === editor)

editor.setSelectedRange(NSRange(location: 1, length: 2))
let caret = NSRange(location: 2, length: 0)
editor.setMarkedText("かな", selectedRange: caret, replacementRange: current)
editor.unmarkText()
precondition(host.ends.count == 4 && host.ends.last == "前かな仮名後|かな")
precondition(host.changes.count == 2, "repeat input")

for converted in [true, false] {
  host.changes.removeAll()
  editor.selectAll(nil)
  editor.setMarkedText(
    "x", selectedRange: NSRange(location: 1, length: 0), replacementRange: current)
  plain.applyControlledValue("X")
  editor.setMarkedText("xy", selectedRange: caret, replacementRange: current)
  precondition(host.candidates.suffix(2) == ["x", "xy"] && editor.string == "xy")
  if converted {
    plain.applyControlledValue("XY")
    editor.insertText("日本", replacementRange: current)
    precondition(host.changes == ["日本"] && editor.string == "日本")
  } else {
    // The input method can finish before the app answers the second candidate.
    editor.unmarkText()
    precondition(host.changes.isEmpty && editor.string == "xy", "stale rewrite: \(editor.string)")
    plain.applyControlledValue("XY")
    precondition(editor.string == "XY")
  }
}

host.changes.removeAll()
for commit in [true, false] {
  host.ends.removeAll()
  editor.selectAll(nil)
  editor.setMarkedText(
    "にほん", selectedRange: NSRange(location: 3, length: 0), replacementRange: current)
  precondition(editor.hasMarkedText() && host.candidates.last == "にほん")
  plain.applyControlledValue("")
  precondition(plain.pendingValue == "")
  if commit {
    editor.insertText("日本", replacementRange: current)
  } else {
    editor.setMarkedText("", selectedRange: NSRange(), replacementRange: current)
  }
  waitForEnds(1)
  precondition(host.ends.count == 1 && editor.string.isEmpty && host.changes.isEmpty)
}

host.reads = false
plain.changeOnly = true
for method in ["unmark", "cancel", "blur"] {
  host.ends.removeAll()
  editor.selectAll(nil)
  editor.setMarkedText("かな", selectedRange: caret, replacementRange: current)
  let saved = "server-" + method
  plain.applyControlledValue(saved)
  precondition(plain.pendingValue == saved && plain.draftText == "かな")
  if method == "unmark" {
    editor.unmarkText()
  } else if method == "cancel" {
    editor.setMarkedText("", selectedRange: NSRange(), replacementRange: current)
    plain.applyControlledValue(saved)
    waitForEnds(1)
  } else {
    precondition(window.makeFirstResponder(other))
  }
  precondition(host.ends == [method == "cancel" ? "|" : "かな|かな"])
  precondition(plain.draftText == saved && plain.pendingValue == nil, "held write on \(method)")
  precondition(host.changes.isEmpty)
}

// Bare text starts at the authored inset and stays there when an edit begins.
@MainActor func firstInk(_ field: NSTextField) -> CGFloat {
  let image = field.bitmapImageRepForCachingDisplay(in: field.bounds)!
  field.cacheDisplay(in: field.bounds, to: image)
  for x in 0..<image.pixelsWide {
    for y in 0..<image.pixelsHigh where image.colorAt(x: x, y: y)!.alphaComponent > 0.5 {
      return CGFloat(x) * field.bounds.width / CGFloat(image.pixelsWide)
    }
  }
  fatalError("no text")
}
for (field, side) in [
  (token, .left), (secure, .right), (secure, .left), (plain, .right), (plain, .center),
  (plain, .left),
] as [(NSTextField, NSTextAlignment)] {
  window.contentView!.addSubview(field)
  field.frame = frame
  precondition(window.makeFirstResponder(other))
  field.alignment = side
  field.isBezeled = false
  field.isBordered = false
  field.drawsBackground = false
  field.font = .systemFont(ofSize: 14)
  field.stringValue = "First"
  let cell = field.cell as! any MacInsetCell
  cell.edges = NSEdgeInsets(top: 4, left: 33, bottom: 4, right: 11)
  let still = firstInk(field)
  let native = (window.fieldEditor(true, for: field) as! NSTextView).textContainer!
  defer {
    precondition(window.makeFirstResponder(other) && native.lineFragmentPadding > 0, "kept padding")
  }
  precondition(window.makeFirstResponder(field))
  field.layoutSubtreeIfNeeded()
  let editor = field.currentEditor() as! NSTextView
  editor.setSelectedRange(NSRange(location: editor.string.utf16.count, length: 0))
  let origin = editor.convert(editor.textContainerOrigin, to: field)
  precondition(origin.y == cell.contentRect(field.bounds).minY)
  precondition(abs(firstInk(field) - still) < 1, "the text moved on focus")
  guard side == .left else { continue }
  precondition(origin.x + editor.textContainer!.lineFragmentPadding == 33 && still >= 33)
}

// An edit can reveal another control alongside the field.
precondition(window.makeFirstResponder(plain))
let bare = plain.activeEditor!
(plain.cell as! SceneTextFieldCell).edges = NSEdgeInsets()
plain.setFrameSize(NSSize(width: 140, height: 24))
let query = "Sidebar שלום 42 خطة?"
bare.insertText(query, replacementRange: NSRange(location: 0, length: bare.string.utf16.count))
let end = NSRange(location: query.utf16.count, length: 0)
bare.scrollRangeToVisible(end)
plain.setFrameSize(NSSize(width: 112, height: 24))
plain.layoutSubtreeIfNeeded()
let rect = bare.firstRect(forCharacterRange: end, actualRange: nil)
let visible = window.convertToScreen(bare.convert(bare.visibleRect, to: nil))
precondition(bare.string == query && bare.selectedRange() == end)
precondition(rect.height > 0 && rect.minX >= visible.minX - 0.5 && rect.minX <= visible.maxX + 0.5)

// A selection and marked text keep the place where the person left them.
let bareClip = bare.superview as! NSClipView
for marked in [false, true] {
  if marked {
    bare.setMarkedText("かな", selectedRange: caret, replacementRange: end)
  } else {
    bare.selectAll(nil)
  }
  let (draft, selection, mark) = (bare.string, bare.selectedRange(), bare.markedRange())
  plain.setFrameSize(NSSize(width: plain.frame.width - 8, height: 24))
  plain.layoutSubtreeIfNeeded()
  precondition(
    bare.string == draft && bare.selectedRange() == selection && bare.markedRange() == mark
      && bare.hasMarkedText() == marked, "a resize changed the edit")
  bareClip.scroll(to: NSPoint(x: 5, y: bareClip.bounds.minY))
  plain.alignMacEditor(fieldNarrowed: true)
  precondition(bareClip.bounds.minX == 5, "a resize scrolled away")
}

@MainActor func checkLineEdits() {
  let win = NSWindow(
    contentRect: NSMakeRect(0, 0, 280, 96), styleMask: .borderless, backing: .buffered, defer: false
  )
  let first = SceneTextField(nodeId: 7, frame: NSMakeRect(16, 54, 248, 26))
  let second = SceneTextField(nodeId: 7, frame: NSMakeRect(16, 16, 248, 26))
  for field in [first, second] {
    field.host = host
    win.contentView!.addSubview(field)
  }
  let read = host.reads
  host.reads = true
  defer { host.reads = read }
  first.applyControlledValue("North")
  precondition(win.makeFirstResponder(first))
  let shared = first.activeEditor!
  shared.insertText(" Park", replacementRange: NSRange(location: 5, length: 0))
  first.applyControlledValue("North Park")
  let original = shared.undoManager!
  precondition(original.canUndo)
  precondition(win.makeFirstResponder(second))
  let editor = second.activeEditor!
  precondition(editor === shared)
  editor.insertText("Lake", replacementRange: NSRange(location: 0, length: 0))
  editor.undoManager!.undo()
  precondition(editor.string.isEmpty && first.stringValue == "North Park")
  precondition(win.makeFirstResponder(first))
  first.activeEditor!.undoManager!.undo()
  precondition(first.draftText == "North", "the first field lost its undo history")
  precondition(host.changes.last == "North", "the app missed an undo")
  original.redo()
  precondition(first.draftText == "North Park" && host.changes.last == "North Park")
  for letter in ["s", "!"] {
    precondition(win.makeFirstResponder(second) && win.makeFirstResponder(first))
    shared.setSelectedRange(NSRange(location: shared.string.utf16.count, length: 0))
    shared.insertText(letter, replacementRange: shared.selectedRange())
    // Edits in one pass of the run loop share an undo step.
    _ = RunLoop.main.run(mode: .default, before: Date())
  }
  original.undo()
  precondition(first.draftText == "North Parks", "one undo covered two visits")
  precondition(win.makeFirstResponder(second))
  first.applyControlledValue("")
  precondition(!original.canUndo && !original.canRedo, "stale edit after an unfocused write")

  precondition(win.makeFirstResponder(first))
  shared.insertText("Harbor", replacementRange: NSRange(location: 0, length: 0))
  precondition(win.makeFirstResponder(second) && original.canUndo)
  first.cell!.setAccessibilityValue("Bay")
  precondition(!original.canUndo && !original.canRedo && first.stringValue == "Bay")

  second.applyControlledValue("")
  precondition(win.makeFirstResponder(second))
  editor.insertText("Cove", replacementRange: NSRange(location: 0, length: 0))
  let shore = editor.undoManager!
  precondition(shore.canUndo && second.undoManager(for: NSTextView()) !== shore)
  precondition(!shore.canUndo, "undo ranges of an editor the field no longer has")

  let password = SceneSecureTextField(nodeId: 7, frame: frame)
  win.contentView!.addSubview(password)
  for field in [first, password] as [NSTextField & MacSingleLine] {
    precondition(win.makeFirstResponder(field))
    let editor = field.activeEditor!
    editor.insertText("abcdef", replacementRange: NSRange(location: 0, length: 0))
    let history = editor.undoManager!
    precondition(history.canUndo)
    field.applyControlledValue("x")
    precondition(!history.canUndo && !history.canRedo, "the old ranges outlived the draft")
  }
  for leave in [{ _ = win.makeFirstResponder(first) }, { password.isEnabled = false }] {
    password.isEnabled = true
    precondition(win.makeFirstResponder(password))
    let secret = password.activeEditor!
    secret.insertText("secret", replacementRange: NSRange(location: 1, length: 0))
    let history = secret.undoManager!
    precondition(history.canUndo)
    leave()
    precondition(
      !history.canUndo && !history.canRedo, "a password can return after its field is left")
  }
}
checkLineEdits()

final class PasteProbe: NSTextView {
  var calls = 0
  override func pasteAsPlainText(_ sender: Any?) { calls += 1 }
}
@MainActor final class EditorOwner: NSObject, NSWindowDelegate {
  let editor = PasteProbe()
  func windowWillReturnFieldEditor(_ sender: NSWindow, to client: Any?) -> Any? {
    editor.isFieldEditor = true
    return editor
  }
}
@MainActor func plainPaste(_ field: NSTextField, _ flags: NSEvent.ModifierFlags) -> Bool {
  field.performKeyEquivalent(
    with: NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
      windowNumber: field.window!.windowNumber, context: nil, characters: "V",
      charactersIgnoringModifiers: "V", isARepeat: false, keyCode: 9)!)
}
@MainActor func checkPlainPaste() {
  let win = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
  let owner = EditorOwner()
  win.delegate = owner
  let field = SceneTextField(nodeId: 7, frame: frame)
  win.contentView!.addSubview(field)
  precondition(!plainPaste(field, [.command, .shift]))
  precondition(win.makeFirstResponder(field) && field.activeEditor === owner.editor)
  precondition(plainPaste(field, [.command, .shift]), "plain paste missed the active editor")
  precondition(owner.editor.calls == 1)
  precondition(!plainPaste(field, [.command]) && owner.editor.calls == 1)
  owner.editor.setMarkedText(
    "東", selectedRange: NSRange(location: 1, length: 0),
    replacementRange: NSRange(location: 0, length: 0))
  precondition(!plainPaste(field, [.command, .shift]) && owner.editor.calls == 1)
  owner.editor.unmarkText()
  field.isEditable = false
  precondition(!plainPaste(field, [.command, .shift]) && owner.editor.calls == 1)
}
checkPlainPaste()

@MainActor final class PasteItem: NSObject {
  var picks = 0
  @objc func pick(_ sender: Any?) { picks += 1 }
}
@MainActor func checkOwnPasteItem() {
  let own = PasteItem()
  let menu = NSMenu()
  menu.addItem(withTitle: "Paste Card", action: #selector(PasteItem.pick(_:)), keyEquivalent: "V")
    .target = own
  let bar = NSMenu()
  bar.addItem(withTitle: "Edit", action: nil, keyEquivalent: "").submenu = menu
  NSApp.mainMenu = bar
  defer { NSApp.mainMenu = nil }
  for (picks, field) in [(1, plain), (2, secure)] as [(Int, NSTextField & MacSingleLine)] {
    field.applyControlledValue("kept")
    precondition(window.makeFirstResponder(field) && plainPaste(field, [.command, .shift]))
    precondition(
      own.picks == picks && field.draftText == "kept", "the app's item lost its shortcut")
  }
}
checkOwnPasteItem()

if #available(macOS 15.0, *) {
  let plain = SceneTextField(nodeId: 7, frame: frame)
  let predict = SceneTextField(nodeId: 8, frame: frame)
  func hints(_ mask: UInt32) -> MacFieldHints {
    MacFieldHints(correctionOff: 0, substitutionsOff: mask, spellingOff: 0)
  }
  plain.fieldHints = hints(8)
  predict.fieldHints = hints(32)
  window.contentView!.addSubview(plain)
  window.contentView!.addSubview(predict)
  var shared: NSTextView?
  for field in [plain, predict, plain, predict] {
    precondition(window.makeFirstResponder(field))
    let editor = field.currentEditor() as! NSTextView
    if let shared { precondition(shared === editor) }
    shared = editor
    precondition(editor.inlinePredictionType == (field === plain ? .no : .default))
    // AppKit can choose a more specific behavior when it attaches the shared editor.
    precondition((editor.writingToolsBehavior == .none) == (field === predict))
    if field === plain {
      editor.inlinePredictionType = .default
      field.fieldHints = hints(40)
      precondition(editor.inlinePredictionType == .default)
      precondition(editor.writingToolsBehavior == .none)
      editor.writingToolsBehavior = .default
      field.fieldHints = hints(32)
      precondition(editor.writingToolsBehavior == .default)
      for mask: UInt32 in [8, 40, 8] {
        field.fieldHints = hints(mask)
        precondition(editor.inlinePredictionType == .no)
        precondition(editor.writingToolsBehavior == (mask == 40 ? .none : .default))
      }
    }
  }
}

do {
  let view = SceneTextAreaView(nodeId: 7, frame: frame)
  let host = SessionView()
  view.host = host
  let prefix = String(repeating: "Draft 📝\0", count: 512)
  for suffix in ["é", "e\u{301}"] {
    let text = prefix + suffix
    view.string = text
    precondition(view.commitDraft(to: host, id: 7))
    precondition(host.changes.count == 1)
    let sent = host.changes.removeFirst()
    precondition(sent.isContiguousUTF8 && sent.utf8.elementsEqual(text.utf8))
    precondition(view.lastAuthoredValue.isContiguousUTF8)
    precondition(view.commitDraft(to: host, id: 7) && host.changes.isEmpty)
  }
}
