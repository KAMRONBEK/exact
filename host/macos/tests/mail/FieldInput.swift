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
  var ends: [String] = []
  func compositionGeneration(_ field: any MacTextDraft) -> UInt32? { 1 }
  func mounts(_ field: any MacTextDraft) -> Bool { true }
  func flushPendingFocusOut() {}
  @MainActor func deliverComposition(
    _ field: any MacTextDraft, _ generation: UInt32, _ text: String, _ data: String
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
precondition(host.changes.isEmpty && host.ends.isEmpty)
editor.unmarkText()
precondition(host.changes == ["前かな後"] && host.ends == ["前かな後|かな"])
mark(3)
editor.insertText("仮名", replacementRange: current)
precondition(host.changes == ["前かな後", "前かな仮名後"])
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
precondition(host.changes.count == 2 && window.firstResponder === editor)

editor.setSelectedRange(NSRange(location: 1, length: 2))
let caret = NSRange(location: 2, length: 0)
editor.setMarkedText("かな", selectedRange: caret, replacementRange: current)
editor.unmarkText()
precondition(host.ends.count == 4 && host.ends.last == "前かな仮名後|かな")
precondition(host.changes.count == 2, "repeat input")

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
  precondition(host.changes.count == 2)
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
