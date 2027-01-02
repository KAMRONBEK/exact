import AppKit

@MainActor func addMacPlainPaste(to menu: NSMenu) {
  let paste = menu.addItem(
    withTitle: macMenuTitle("Paste and Match Style"),
    action: #selector(NSTextView.pasteAsPlainText(_:)),
    keyEquivalent: "V")
  paste.keyEquivalentModifierMask = [.command, .option]
}

// A refresh owns only the settings the app changed. A newly attached shared
// editor takes all of them from its field, independent of its previous owner.
struct MacWritingSettings: Equatable {
  let quotes: Bool
  let dashes: Bool
  let replacements: Bool
  let spacing: Bool
  let correction: Bool
  let spelling: Bool
  let suggestions: MacWritingSuggestions

  init(_ hints: MacFieldHints?) {
    let enabled = (hints?.correctionOff ?? 0) == 0
    let disabled = hints?.substitutionsOff ?? 0
    quotes = enabled && disabled & 1 == 0
    dashes = enabled && disabled & 2 == 0
    replacements = enabled && disabled & 4 == 0
    spacing = disabled & 16 == 0
    spelling = (hints?.spellingOff ?? 0) == 0
    correction = enabled && spelling
    suggestions = MacWritingSuggestions(disabled)
  }

  @MainActor func apply(to editor: @autoclosure () -> NSTextView?, replacing old: Self? = nil) {
    guard self != old, let view = editor() else { return }
    func set(_ kp: ReferenceWritableKeyPath<NSTextView, Bool>, _ cur: Bool, _ prev: Bool?) {
      if prev != cur && view[keyPath: kp] != cur { view[keyPath: kp] = cur }
    }
    set(\.isAutomaticQuoteSubstitutionEnabled, quotes, old?.quotes)
    set(\.isAutomaticDashSubstitutionEnabled, dashes, old?.dashes)
    set(\.isAutomaticTextReplacementEnabled, replacements, old?.replacements)
    set(\.smartInsertDeleteEnabled, spacing, old?.spacing)
    set(\.isAutomaticSpellingCorrectionEnabled, correction, old?.correction)
    set(\.isContinuousSpellCheckingEnabled, spelling, old?.spelling)
    suggestions.apply(to: view, replacing: old?.suggestions)
  }
}

@MainActor func applyMacFieldBox(
  _ view: MacBorderSurface, _ node: ExactSceneNode, _ snapshot: Snapshot, _ dark: Bool,
  growing: Bool = false
) {
  let bare = growing || node.flags & SceneFlag.fieldBare != 0
  let edges = macFieldInsets(snapshot, node.node)
  let restoreNative: Bool
  if let field = view as? NSTextField {
    restoreNative = !bare && !field.isBezeled
    if field.isBezeled == bare {
      field.isBezeled = !bare
      if bare { field.isBordered = false }
      field.drawsBackground = !bare
    }
    if let cell = field.cell as? MacInsetCell, !NSEdgeInsetsEqual(cell.edges, edges) {
      cell.edges = edges
      field.needsDisplay = true
      field.needsLayout = true
    }
  } else if let scroll = view as? SceneTextAreaScroll {
    restoreNative = !bare && scroll.borderType == .noBorder
    let border: NSBorderType = bare ? .noBorder : .bezelBorder
    if scroll.borderType != border {
      scroll.borderType = border
      scroll.drawsBackground = !bare
    }
    scroll.textArea.applyContentBox(edges, in: scroll)
    scroll.box = bare ? snapshot.row(node.node, .paint).map { ($0, dark) } : nil
  } else {
    return
  }
  guard bare || restoreNative else { return }
  if bare { view.wantsLayer = true }
  let paint: ExactScenePaint? = bare ? snapshot.row(node.node, .paint) : nil
  view.applySurfacePaint(paint, dark: dark)
}

let macFieldSamples = MainActor.assumeIsolated {
  (UInt32(1)...5).map { raw in
    let field = NSTextField()
    field.controlSize = macControlSize(raw)
    let points = NSFont.systemFontSize(for: field.controlSize)
    field.font = .systemFont(ofSize: points)
    return MacControlSample(inset: 0, height: field.fittingSize.height, font: points)
  }
}

private let macAreaInset = NSSize(width: 6, height: 6)
private let macLinePadding: CGFloat = 5

/// What AppKit adds to the height of a field's line, and to the lines of a text area.
/// A session reads this before it starts, because Core can run where no view can be made.
let macFieldBorder: (line: Float, area: Float) = MainActor.assumeIsolated {
  let field = NSTextField()
  field.installLineCell(NSTextFieldCell(textCell: "0"))
  let bordered = field.intrinsicContentSize.height
  field.isBezeled = false
  field.isBordered = false
  let area = NSScrollView.frameSize(
    forContentSize: NSSize(width: 0, height: 2 * macAreaInset.height), horizontalScrollerClass: nil,
    verticalScrollerClass: nil, borderType: .bezelBorder, controlSize: .regular,
    scrollerStyle: .overlay)
  return (Float(bordered - field.intrinsicContentSize.height), Float(area.height))
}

/// The height that the system's own field asks for at this font, or an author's taller line.
/// Any thread may ask for the size of a string. Layout marks a field without the border with 3.
func withFieldBorder(
  _ metrics: ExactSceneMetrics, _ paragraph: ExactSceneMeasureParagraph,
  _ font: @autoclosure () -> NSFont
) -> ExactSceneMetrics {
  var height = metrics.height
  if paragraph.field == 1 {
    let line = NSAttributedString(string: "0", attributes: [.font: font()]).size().height
    height = max(height, Float(ceil(line)) + macFieldBorder.line)
  } else if paragraph.field == 2 {
    height += macFieldBorder.area
  }
  return ExactSceneMetrics(
    width: metrics.width, height: height,
    baseline: metrics.baseline + (height - metrics.height) / 2)
}

private let macBareLight = NSColor(srgbRed: 0.45, green: 0.47, blue: 0.52, alpha: 0.78)
private let macBareDark = NSColor(srgbRed: 0.62, green: 0.65, blue: 0.71, alpha: 0.78)
private let macAreaLight = NSColor(srgbRed: 0.45, green: 0.47, blue: 0.52, alpha: 0.85)
private let macAreaDark = NSColor(srgbRed: 0.62, green: 0.65, blue: 0.71, alpha: 0.85)

class MacPlaceholderLabel: NSTextField {
  override func hitTest(_ point: NSPoint) -> NSView? { nil }
  override func accessibilityChildren() -> [Any]? { [] }
  override func accessibilityHitTest(_ point: NSPoint) -> Any? { nil }
}

@inline(__always) private func alignHint<T>(
  _ attrs: inout [NSAttributedString.Key: Any], _ field: T, _ hint: NSFont?
) {}
@inline(__always) private func hintLineHeight<T>(_ cell: T) -> CGFloat? { nil }
@inline(__always) func alignSearchHint<T>(_ field: T) -> Bool { false }
@inline(__always) private func hintOverhang<T>(_ field: T) -> Bool { false }

struct MacPlaceholderCache: Equatable {
  let alignment: NSTextAlignment, lineBreakMode: NSLineBreakMode
  let color: NSColor, font: NSFont
  let text: MacLabelText
}

extension NSTextField {
  func installLineCell(_ cell: NSTextFieldCell) {
    self.cell = cell
    isEditable = true
    isSelectable = true
    isBezeled = true
    bezelStyle = .roundedBezel
    drawsBackground = true
    usesSingleLineMode = true
  }

  func applyMacFont(_ face: NSFont) {
    guard font != face else { return }
    (cell as? MacInsetCell)?.placeholderCache = nil
    font = face
    alignMacEditor()
  }

  func placeholderColour(_ colour: NSColor?, dark: Bool) -> NSColor? {
    // AppKit draws plain placeholders at nearly full contrast in a bare field.
    let bare = !isBezeled && !isBordered
    return colour ?? (bare ? (dark ? macBareDark : macBareLight) : nil)
  }

  func placeholderStyle(_ text: String, _ colour: NSColor, _ hint: NSFont?) -> MacPlaceholderCache {
    MacPlaceholderCache(
      alignment: currentEditor()?.alignment ?? alignment, lineBreakMode: lineBreakMode,
      color: colour,
      font: hint ?? font ?? NSFont.systemFont(ofSize: NSFont.systemFontSize),
      text: MacLabelText(value: text))
  }

  func placeholderAttributes(_ key: MacPlaceholderCache, _ hint: NSFont?) -> [NSAttributedString
    .Key: Any]
  {
    var attrs: [NSAttributedString.Key: Any] = [.foregroundColor: key.color, .font: key.font]
    if key.alignment != .natural {
      let paragraph = NSMutableParagraphStyle()
      paragraph.alignment = key.alignment
      paragraph.lineBreakMode = key.lineBreakMode
      attrs[.paragraphStyle] = paragraph
    }
    alignHint(&attrs, self, hint)
    return attrs
  }

  func applyPlaceholder(_ text: String, colour: NSColor?, dark: Bool = false, hint: NSFont? = nil) {
    let insetCell = cell as? MacInsetCell
    let resolved = placeholderColour(colour, dark: dark)
    guard !text.isEmpty, let resolved else {
      insetCell?.placeholderCache = nil
      guard placeholderAttributedString != nil || !macSameUTF8(placeholderString ?? "", text)
      else { return }
      if placeholderAttributedString != nil { placeholderAttributedString = nil }
      placeholderString = text
      alignMacEditor()
      return
    }
    let key = placeholderStyle(text, resolved, hint)
    if insetCell?.placeholderCache == key { return }
    let attrs = placeholderAttributes(key, hint)
    let next = NSAttributedString(string: text, attributes: attrs)
    insetCell?.placeholderCache = key
    if placeholderAttributedString != next {
      placeholderAttributedString = next
      alignMacEditor()
    }
  }

  func applyMacAlignment(_ align: NSTextAlignment) {
    // Setting alignment on a field or its cell ends the edit and can drop a draft.
    if let editor = currentEditor() {
      if editor.alignment != align { editor.alignment = align }
      (cell as? MacInsetCell)?.pendingAlignment = align
    } else if alignment != align {
      alignment = align
    }
  }

  /// An edit can add or remove a glyph that reaches past the line.
  fileprivate func fitTallGlyphs() {
    guard let editor = currentEditor() as? NSTextView,
      tallGlyphRoom(editor) != editor.textContainerInset.height
    else { return }
    alignMacEditor()
  }

  func alignMacEditor(fieldNarrowed: Bool = false) {
    // AppKit retains the clip installed at selection time across padding
    // changes. Resize it in place so marked text and selection stay intact.
    guard let cell = cell as? MacInsetCell else {
      _ = alignSearchHint(self)
      return
    }
    guard let clip = currentEditor()?.superview as? NSClipView, clip.superview === self
    else { return }
    let rect = cell.drawingRect(forBounds: bounds)
    let narrowed = fieldNarrowed || rect.width < clip.frame.width
    clearMacEditorInset(clip)
    if let editor = clip.documentView as? NSTextView { showTallGlyphs(editor, in: clip, rect) }
    guard !isBezeled, !isBordered, let editor = clip.documentView as? NSTextView,
      !editor.hasMarkedText(), editor.selectedRange().length == 0
    else { return }
    if editor.frame.width <= rect.width {
      if editor.frame.origin != clip.bounds.origin { clip.scroll(to: editor.frame.origin) }
    } else if narrowed && rect.width > 0 {
      editor.scrollRangeToVisible(editor.selectedRange())
    }
  }
}

/// The clip can be tall enough while TextKit's backing layer still cuts off stacked marks.
/// Extend only the drawing surface. The field's baseline and insertion point stay in place.
private final class FieldFragment: NSTextLayoutFragment {
  override var renderingSurfaceBounds: CGRect {
    let bounds = super.renderingSurfaceBounds
    guard let paragraph = textElement as? NSTextParagraph,
      !paragraph.attributedString.string.utf8.allSatisfy({ $0 < 128 }),
      let first = textLineFragments.first
    else {
      return bounds
    }
    let line = CTLineCreateWithAttributedString(paragraph.attributedString)
    let ink = CTLineGetImageBounds(line, nil)
    return bounds.union(
      CGRect(x: ink.minX, y: first.glyphOrigin.y - ink.maxY, width: ink.width, height: ink.height)
        .integral)
  }
}

extension SceneTextField: NSTextLayoutManagerDelegate {
  nonisolated func textLayoutManager(
    _ manager: NSTextLayoutManager, textLayoutFragmentFor location: NSTextLocation,
    in element: NSTextElement
  ) -> NSTextLayoutFragment {
    FieldFragment(textElement: element, range: element.elementRange)
  }
}

/// AppKit clips the editor of a field to the line of the field's font. Extend the clip where a glyph
/// of another font, such as a Thai or Arabic mark, reaches past that line. The line stays in place.
@MainActor func showTallGlyphs(_ editor: NSTextView, in clip: NSClipView, _ line: NSRect) {
  let room = tallGlyphRoom(editor)
  let rect = line.insetBy(dx: 0, dy: -room)
  if editor.textContainerInset.height != room {
    editor.textContainerInset.height = room
    editor.frame.size.height = rect.height
  }
  if clip.frame != rect { clip.frame = rect }
}

/// How far the shown text or placeholder reaches past its line, on the side where it reaches farther.
@MainActor private func tallGlyphRoom(_ editor: NSTextView) -> CGFloat {
  guard let field = editor.delegate as? NSTextField, let font = field.font else { return 0 }
  // The shared editor stores the password, but only its bullets are drawn.
  if field.cell is NSSecureTextFieldCell && editor.textStorage?.length != 0 { return 0 }
  var text = editor.textStorage as NSAttributedString?
  if text?.length == 0 {
    text =
      field.placeholderAttributedString
      ?? NSAttributedString(string: field.placeholderString ?? "", attributes: [.font: font])
  }
  guard let text, hintOverhang(field) || !text.string.utf8.allSatisfy({ $0 < 128 }) else {
    return 0
  }
  let ink = CTLineGetImageBounds(CTLineCreateWithAttributedString(text), nil)
  return ink.isEmpty
    ? 0 : max(0, ceil(ink.maxY - floor(font.ascender)), ceil(-ink.minY - floor(-font.descender)))
}

@MainActor protocol MacInsetCell: NSTextFieldCell {
  var edges: NSEdgeInsets { get set }
  var pendingAlignment: NSTextAlignment? { get set }
  var placeholderCache: MacPlaceholderCache? { get set }
  var linePadding: CGFloat? { get set }
}

extension MacInsetCell {
  func setAccessibleText(_ value: Any?, using write: (Any?) -> Void) {
    guard isEnabled, isEditable, let value = value as? String,
      let field = controlView as? MacSingleLine
    else { return }
    let draft = field.draftText
    let text = fittingText(field, value, draft, NSRange(0..<draft.utf16.count))
    guard !macSameUTF8(text, field.draftText) else { return }
    // AppKit notifies the delegate only when the shared field editor owns the edit.
    let editing = field.currentEditor() != nil
    if !editing { field.history.reset() }
    write(text)
    macTextChanged(field)
    if !editing, let host = field.host { _ = field.commitDraft(to: host, id: field.nodeId) }
  }

  // The next edit can start in the same turn. Apply the last request as soon
  // as AppKit detaches the editor, before another field can reuse it.
  func finishAlignment() {
    guard let pendingAlignment else { return }
    self.pendingAlignment = nil
    if alignment != pendingAlignment { alignment = pendingAlignment }
  }

  // AppKit sizes the editor of a bare field without this padding, so the end of a long line
  // and its caret would lie outside the editor.
  func removeLinePadding(of editor: NSText) {
    if let layout = (editor as? NSTextView)?.textLayoutManager, layout.delegate == nil {
      layout.delegate = controlView as? SceneTextField
    }
    guard !isBezeled, !isBordered, let container = (editor as? NSTextView)?.textContainer
    else { return }
    if linePadding == nil { linePadding = container.lineFragmentPadding }
    container.lineFragmentPadding = 0
  }

  func restoreLinePadding(of editor: NSText) {
    if let layout = (editor as? NSTextView)?.textLayoutManager, layout.delegate is SceneTextField {
      layout.delegate = nil
    }
    if let editor = editor as? NSTextView, editor.textContainerInset.height != 0 {
      editor.textContainerInset.height = 0
    }
    guard let linePadding else { return }
    (editor as? NSTextView)?.textContainer?.lineFragmentPadding = linePadding
    self.linePadding = nil
  }

  // The still text has the same padding. Let it start where the editor's text does.
  func stillFrame(_ rect: NSRect, in view: NSView) -> NSRect {
    guard !isBezeled, !isBordered else { return rect }
    let side = view.alignmentRectInsets
    return NSRect(
      x: rect.minX - side.left, y: rect.minY, width: rect.width + side.left + side.right,
      height: rect.height)
  }

  // Bordered cells ask for drawingRect when installing the shared editor.
  // A bare cell uses the supplied frame directly, including for the first click.
  func editorFrame(_ rect: NSRect) -> NSRect {
    isBezeled || isBordered ? rect : contentRect(rect)
  }

  /// AppKit leaves room for its border inside any box. A padding has that room already, and with
  /// both a line would not fit in the height that layout gives it.
  func lineFrame(
    _ inset: NSRect, of box: NSRect, within border: @autoclosure () -> NSRect
  ) -> NSRect {
    guard edges.top > 0 || edges.bottom > 0 else { return inset }
    let border = border()
    let top = max(box.minY, border.minY)
    return NSRect(
      x: inset.minX, y: top, width: inset.width,
      height: max(0, min(box.maxY, border.maxY) - top))
  }

  func contentRect(_ rect: NSRect) -> NSRect {
    let box = NSRect(
      x: rect.minX + edges.left, y: rect.minY + edges.top,
      width: max(0, rect.width - edges.left - edges.right),
      height: max(0, rect.height - edges.top - edges.bottom))
    if isBezeled || isBordered { return box }
    let scale = controlView.map { macRasterScale($0, $0.window?.backingScaleFactor ?? 2.0) } ?? 2.0
    let height = cellSize(forBounds: NSRect(x: 0, y: 0, width: max(1, box.width), height: 1000))
      .height
    let editorHeight = hintLineHeight(self as NSTextFieldCell) ?? height
    let y = ((box.midY - editorHeight / 2) * scale).rounded() / scale
    return NSRect(
      x: box.minX, y: max(box.minY, y), width: box.width,
      height: min(max(editorHeight, height), box.height))
  }
}

final class SceneTextField: NSTextField, NSTextFieldDelegate, MacBorderSurface, MacSingleLine {
  var edgeLayers: MacBorderLayers?

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
  }

  // AppKit can resize the clip and reset its scroll origin before layout.
  override func setFrameSize(_ size: NSSize) {
    let narrowed = !isBezeled && !isBordered && size.width < frame.width
    super.setFrameSize(size)
    if narrowed { alignMacEditor(fieldNarrowed: true) }
  }

  override func layout() {
    super.layout()
    edgeLayers?.layout(self)
    fitMacHints(self)
    alignMacEditor()
  }

  let nodeId: UInt32
  let selectionWatch = MacFieldSelection()
  let composition = MacComposition()
  weak var host: SessionView?
  var writingValue = false
  var leavingFocus = false
  var pendingValue: String?
  var lastAuthoredValue = ""
  var interruptedSelection: NSRange?
  var history = MacFieldHistory()

  override var isEnabled: Bool {
    willSet { if newValue != isEnabled { newValue ? resumeDraft() : saveInterruptedEdit() } }
  }

  var changeOnly = false
  var fieldHints: MacFieldHints? {
    didSet {
      MacWritingSettings(fieldHints).apply(
        to: activeEditor, replacing: MacWritingSettings(oldValue))
    }
  }

  init(nodeId: UInt32, frame: NSRect = .zero) {
    self.nodeId = nodeId
    super.init(frame: frame)
    installLineCell(MacLineCell(textCell: ""))
    lineBreakMode = .byTruncatingTail
    focusRingType = .default
    delegate = self
  }

  required init?(coder: NSCoder) { preconditionFailure("create SceneTextField programmatically") }

  func undoManager(for view: NSTextView) -> UndoManager? { history.forEditor(view, self) }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    pastePlainText(event) || super.performKeyEquivalent(with: event)
  }

  override func becomeFirstResponder() -> Bool {
    guard super.becomeFirstResponder() else { return false }
    lineFocused()
    return true
  }

  func controlTextDidBeginEditing(_ obj: Notification) {
    composition.focus(self, activeEditor)
    host?.deliverFieldFocus(nodeId: nodeId, focused: true)
  }
  func controlTextDidChange(_ obj: Notification) { lineChanged() }
  func controlTextDidEndEditing(_ obj: Notification) { lineEnded() }
  func control(_ control: NSControl, textView: NSTextView, doCommandBy sel: Selector) -> Bool {
    handleLineCommand(sel, in: textView)
  }
}

// AppKit changes the text on undo and redo without telling the field's delegate.
private final class MacFieldUndo: UndoManager {
  weak var field: MacSingleLine?

  override func undo() {
    super.undo()
    field?.lineChanged()
  }

  override func redo() {
    super.redo()
    field?.lineChanged()
  }
}

// The undo actions refer to ranges in one field and target the shared field editor.
// Either a different editor or a replacement of the draft makes them stale.
@MainActor struct MacFieldHistory {
  private weak var editor: NSTextView?
  private var manager: UndoManager?

  mutating func forEditor(_ view: NSTextView, _ field: MacSingleLine) -> UndoManager {
    if editor === view, let manager { return manager }
    reset()
    let next = MacFieldUndo()
    next.field = field
    editor = view
    manager = next
    return next
  }

  func reset() { manager?.removeAllActions() }
}

@MainActor protocol MacSingleLine: MacTextDraft, NSTextViewDelegate where Self: NSTextField {
  var history: MacFieldHistory { get }
  var leavingFocus: Bool { get set }
  var interruptedSelection: NSRange? { get set }
}

@inline(__always) private func watchMacChoices<T>(_: T) {}
@inline(__always) private func stopMacChoices<T>(_: T) {}
@inline(__always) private func handleMacChoice<T>(_: T, _: Selector) -> Bool { false }

extension MacSingleLine {
  func pastePlainText(_ event: NSEvent) -> Bool {
    let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
    guard modifiers == [.command, .shift],
      let key = event.charactersIgnoringModifiers, key == "v" || key == "V",
      isEnabled, isEditable, !writingValue, let editor = activeEditor, !editor.hasMarkedText(),
      let window, window.firstResponder === editor,
      event.window == nil || event.window?.firstResponder === editor,
      NSApp.keyWindow == nil || NSApp.keyWindow?.firstResponder === editor
    else { return false }
    // A field in a sheet hears the shortcut before the menu bar. An app's own item keeps it.
    if NSApp.mainMenu?.performKeyEquivalent(with: event) != true { editor.pasteAsPlainText(nil) }
    return true
  }

  // Disabling a field or hiding its page can detach the shared editor without a callback, and
  // its text is lost. End the edit as a blur does: confirm the marked text and fill the cell.
  func saveInterruptedEdit() {
    guard let editor = activeEditor else { return }
    confirmMarkedText(editor)
    composition.interrupt()
    // Another field can use the editor next. This one follows it again from its next focus.
    composition.stop()
    let range = editor.selectedRange()
    validateEditing()
    paintMacLine(self, clear: true)
    interruptedSelection = range
    forgetSecret()
  }

  // AppKit's own secure fields also drop their undo actions when the person leaves.
  private func forgetSecret() { if cell is NSSecureTextFieldCell { history.reset() } }

  func lineFocused() {
    if window?.keyViewSelectionDirection == .directSelection {
      activeEditor?.restoreSavedRange(interruptedSelection)
    }
    interruptedSelection = nil
    // Undo takes back what was typed in one visit, not in an earlier one.
    activeEditor?.breakUndoCoalescing()
    composition.focus(self, activeEditor)
    paintMacLine(self)
    selectionWatch.focus(host, nodeId, self, activeEditor)
    watchChoices()
    host?.deliverFieldFocus(nodeId: nodeId, focused: true)
  }

  var draftText: String { activeEditor?.string ?? stringValue }

  var activeEditor: NSTextView? {
    leavingFocus ? nil : (currentEditor() as? NSTextView)
  }

  var isComposing: Bool {
    activeEditor?.hasMarkedText() == true
  }

  func applyControlledValue(_ value: String) {
    guard acceptValue(value, isComposing: isComposing) else { return }
    interruptedSelection = nil
    guard !macSameUTF8(draftText, value) else { return }
    history.reset()
    selectionWatch.reset()
    writingValue = true
    if let editor = activeEditor {
      let (selection, old) = (editor.selectedRange(), NSString(string: editor.string))
      editor.string = value
      editor.restoreSelection(selection, in: old)
      fitTallGlyphs()
    } else {
      stringValue = value
    }
    writingValue = false
    macTextChanged(self)
  }

  func lineChanged() {
    watchChoices()
    fitTallGlyphs()
    guard !isComposing else { return }
    cutCommittedLine(self)
    guard !writingValue else { return }
    spaceMacEditor(self)
    publishDraftChange()
  }

  func watchChoices() { watchMacChoices(self) }
  func stopChoices() { stopMacChoices(self) }

  func lineEnded() {
    stopChoices()
    confirmMarkedText(currentEditor() as? NSTextView)
    paintMacLine(self, clear: true)
    leavingFocus = true
    finishDraft(stringValue)
    leavingFocus = false
    forgetSecret()
  }
}

@MainActor final class MacFieldViews {
  var scroll: SceneTextAreaScroll?
  var recipients: AnyObject?
  var focusEvent: TimeInterval?
}

extension SessionView {
  var fieldViews: MacFieldViews {
    if let views = fieldStorage as? MacFieldViews { return views }
    let views = MacFieldViews()
    fieldStorage = views
    return views
  }
}

/// Multiline `textarea` backed by `NSScrollView` + `NSTextView` on TextKit 2 (never overrides
/// `draw(_:)`) with its own per-editor `UndoManager` and explicit `undo:`/`redo:` (`Exact2 Trap 14`).
class SceneTextAreaView: NSTextView {
  func sourceForSelection(_ selection: inout NSRange) -> String { string }
  func editorRange(forSourceRange range: NSRange) -> NSRange? { range }

  func sourceForInsertion(at index: Int) -> (String, Int) {
    var caret = NSRange(location: index, length: 0)
    return (sourceForSelection(&caret), caret.location)
  }

  var editSource: String {
    get { string }
    set { string = newValue }
  }

  let nodeId: UInt32
  let selectionWatch = MacFieldSelection()
  let composition = MacComposition()
  weak var host: SessionView?
  let editorUndo = UndoManager()
  var formatting: (any SceneAreaFormatting)?
  // NSTextView can report the font and color of a hidden Markdown delimiter.
  var authoredStyle: (font: NSFont, color: NSColor)?
  var writingValue = false
  var pendingValue: String?
  var lastAuthoredValue: String = ""
  var changeOnly = false
  override var isEditable: Bool {
    willSet {
      if !newValue, confirmMarkedText(self) {
        composition.interrupt()
        restyle()
      }
    }
    didSet { if isEditable, !oldValue { resumeDraft() } }
  }
  var placeholderField: NSTextField?
  private var placeholderCache: MacPlaceholderCache?
  private var contentEdges: NSEdgeInsets?
  var growsWithText: Bool { false }

  func applyPlainStyle(_ face: NSFont, _ ink: NSColor) {
    if let authoredStyle, authoredStyle == (face, ink) { return }
    if authoredStyle?.font != face { font = face }
    if authoredStyle?.color != ink { textColor = ink }
    authoredStyle = (face, ink)
  }

  override var textContainerOrigin: NSPoint {
    guard let edges = contentEdges else { return super.textContainerOrigin }
    return NSPoint(x: edges.left, y: edges.top)
  }

  func applyContentBox(_ padding: NSEdgeInsets, in scroll: SceneTextAreaScroll) {
    let gutter = blockGutter(self)
    let bordered = scroll.borderType != .noBorder
    let native = bordered && NSEdgeInsetsEqual(padding, NSEdgeInsets())
    let custom = !native || gutter > 0
    var edges = padding
    // Layout counts the border's own room into a padding above or below, and keeps AppKit's inset
    // where there is none. Otherwise a full text area would scroll.
    if bordered, custom {
      // Custom edges replace TextKit’s symmetric padding on both sides.
      let side = macAreaInset.width + macLinePadding
      if padding.left == 0 { edges.left = side }
      if padding.right == 0 { edges.right = side }
      let border = CGFloat(macFieldBorder.area) / 2 - macAreaInset.height
      let inset = { $0 < 1 ? macAreaInset.height : max(0, $0 - border) }
      (edges.top, edges.bottom) = (inset(padding.top), inset(padding.bottom))
    }
    edges.left = max(edges.left, gutter)
    creditEditorPadding(self, scroll.contentView.contentInsets, &edges)
    if contentEdges.map({ custom && NSEdgeInsetsEqual($0, edges) }) ?? !custom { return }
    contentEdges = custom ? edges : nil
    // TextKit tracks the available size with two equal insets. Use the
    // real left and top in textContainerOrigin for asymmetric padding.
    textContainer?.lineFragmentPadding = custom ? 0 : macLinePadding
    textContainerInset =
      custom
      ? NSSize(width: (edges.left + edges.right) / 2, height: (edges.top + edges.bottom) / 2)
      : macAreaInset
    invalidateTextContainerOrigin()
    needsDisplay = true
    syncPlaceholderVisibility()
  }

  /// Construct on macOS 14+ TextKit 2 (`NSTextLayoutManager` + `NSTextContentStorage`, NEVER
  /// touching `.layoutManager` or overriding `draw(_:)`; `Exact2 Trap 12`).
  init(nodeId: UInt32, frame: NSRect) {
    self.nodeId = nodeId
    let textLayoutManager = NSTextLayoutManager()
    let textContentStorage = NSTextContentStorage()
    textContentStorage.addTextLayoutManager(textLayoutManager)
    let container = NSTextContainer(size: NSSize(width: max(1, frame.width), height: 10_000_000))
    container.widthTracksTextView = true
    textLayoutManager.textContainer = container
    super.init(frame: frame, textContainer: container)
    isRichText = false
    allowsUndo = true
    isEditable = true
    isSelectable = true
    drawsBackground = false
    textContainerInset = macAreaInset
    isVerticallyResizable = true
    // AppKit otherwise caps the document at the clip height, hiding later lines.
    maxSize.height = container.size.height
    isHorizontallyResizable = false
    autoresizingMask = [.width]
  }

  func applyPlaceholder(_ text: String, colour: NSColor?, dark: Bool, hint: NSFont? = nil) {
    guard !text.isEmpty else {
      if let placeholderField, placeholderCache != nil {
        placeholderCache = nil
        placeholderField.removeFromSuperview()
        placeholderField.stringValue = ""
      }
      return
    }
    let placeholderField = self.placeholderField ?? macPlaceholderLabel()
    if self.placeholderField == nil {
      placeholderField.setAccessibilityElement(false)
      placeholderField.cell?.setAccessibilityElement(false)
      placeholderField.lineBreakMode = .byWordWrapping
      placeholderField.maximumNumberOfLines = 0
      self.placeholderField = placeholderField
    }
    let resolved = colour ?? (dark ? macAreaDark : macAreaLight)
    let targetFont =
      hint ?? authoredStyle?.font ?? font ?? .systemFont(ofSize: NSFont.systemFontSize)
    let key = MacPlaceholderCache(
      alignment: alignment, lineBreakMode: .byWordWrapping, color: resolved, font: targetFont,
      text: MacLabelText(value: text))
    if placeholderCache != key {
      if !macSameUTF8(placeholderField.stringValue, text) {
        placeholderField.stringValue = text
      }
      if placeholderField.textColor != resolved { placeholderField.textColor = resolved }
      if placeholderField.alignment != alignment { placeholderField.alignment = alignment }
      if placeholderField.font != targetFont { placeholderField.font = targetFont }
      placeholderCache = key
    }
    syncPlaceholderVisibility()
  }

  func syncPlaceholderVisibility() {
    guard let placeholderField, placeholderCache != nil else { return }
    let show = utf16TextLength == 0
    if show && placeholderField.superview == nil {
      placeholderField.wantsLayer = true
      addSubview(placeholderField)
    }
    // Keep the view hierarchy stable on the first keystroke and clear the prompt immediately.
    let opacity: Float = show ? 1 : 0
    if let layer = placeholderField.layer, layer.opacity != opacity {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      layer.opacity = opacity
      CATransaction.commit()
    }
    guard show else { return }
    let padX = textContainerOrigin.x + (textContainer?.lineFragmentPadding ?? macLinePadding)
    let padY = textContainerOrigin.y
    // An empty text view can be narrower than its clip view until it has text.
    let hostSize = enclosingScrollView?.contentView.bounds.size ?? bounds.size
    let availW = max(0, max(bounds.width, hostSize.width) - padX - (contentEdges?.right ?? padX))
    let availH = max(
      0, max(bounds.height, hostSize.height) - padY - (contentEdges?.bottom ?? padY))
    // The label cell draws inside its frame. Align the text with the insertion point.
    let content = NSRect(x: padX, y: padY, width: availW, height: availH)
    let targetFrame = placeholderField.frame(forAlignmentRect: content)
    if placeholderField.frame != targetFrame { placeholderField.frame = targetFrame }
  }

  override func layout() {
    super.layout()
    syncPlaceholderVisibility()
  }

  required init?(coder: NSCoder) {
    preconditionFailure("create SceneTextAreaView programmatically")
  }

  override var undoManager: UndoManager? { editorUndo }

  private var acceptsHistory: Bool { isEditable && !hasMarkedText() && !writingValue }

  // Use the same responder action as Paste and Match Style. A window can
  // ask every child about an equivalent, including editors in other panes.
  private func ownsShortcut(_ event: NSEvent) -> Bool {
    guard let window, window.firstResponder === self else { return false }
    return (NSApp.keyWindow == nil || NSApp.keyWindow === window)
      && (event.window == nil || event.window === window) && acceptsHistory
  }

  private func plainPaste(_ event: NSEvent, _ modifiers: NSEvent.ModifierFlags) -> Bool {
    let paste = event.charactersIgnoringModifiers?.lowercased() == "v"
    guard paste, modifiers == [.command, .shift], ownsShortcut(event) else { return false }
    // A sheet can receive the equivalent while its document's menu is inactive.
    if let host, dispatchAppMenuKeyEquivalent(host, event) { return true }
    pasteAsPlainText(nil)
    return true
  }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
    guard modifiers == .command || modifiers == [.command, .shift] else {
      return super.performKeyEquivalent(with: event)
    }
    if plainPaste(event, modifiers) { return true }
    let history = event.charactersIgnoringModifiers?.lowercased() == "z"
    if !history && formatting == nil { return super.performKeyEquivalent(with: event) }
    guard ownsShortcut(event) else { return false }
    if history { return applyHistory(redo: modifiers.contains(.shift)) }
    return formatting?.handle(event) == true || super.performKeyEquivalent(with: event)
  }

  override func keyDown(with event: NSEvent) {
    let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
    if plainPaste(event, modifiers) { return }
    let plainTab = macKeyboardNavigation && (modifiers.isEmpty || modifiers == .shift)
    if event.keyCode == 48,
      modifiers == .control || modifiers == [.control, .shift] || (plainTab && !hasMarkedText())
    {
      window?.moveFocus(from: self, backward: modifiers.contains(.shift), host)
      return
    }
    super.keyDown(with: event)
  }

  @discardableResult
  private func applyHistory(redo: Bool) -> Bool {
    guard acceptsHistory, redo ? editorUndo.canRedo : editorUndo.canUndo else { return false }
    // TextKit can mutate the storage without calling didChangeText. Publish once either way.
    writingValue = true
    if redo { editorUndo.redo() } else { editorUndo.undo() }
    writingValue = false
    syncPlaceholderVisibility()
    publishEdit(redo ? "historyRedo" : "historyUndo")
    return true
  }

  @objc func undo(_ sender: Any?) { applyHistory(redo: false) }
  @objc func redo(_ sender: Any?) { applyHistory(redo: true) }

  override func validateUserInterfaceItem(_ item: any NSValidatedUserInterfaceItem) -> Bool {
    if item.action == #selector(undo(_:)) { return acceptsHistory && editorUndo.canUndo }
    if item.action == #selector(redo(_:)) { return acceptsHistory && editorUndo.canRedo }
    return super.validateUserInterfaceItem(item)
  }

  func applyControlledValue(_ value: String) {
    guard acceptValue(value, isComposing: hasMarkedText()) else { return }
    if macSameUTF8(editSource, value) { return syncPlaceholderVisibility() }
    let (prev, old) = (selectedRange(), NSString(string: string))
    // A reused editor can now represent a different note. A normal edit echo returned above.
    breakUndoCoalescing()
    editorUndo.removeAllActions()
    writingValue = true
    editSource = value
    selectionWatch.reset()
    restoreSelection(prev, in: old)
    writingValue = false
    macTextChanged(self)
    syncPlaceholderVisibility()
    restyle()
  }

  override func didChangeText() {
    super.didChangeText()
    syncPlaceholderVisibility()
    guard !writingValue, !hasMarkedText() else { return }
    publishEdit()
  }

  func publishEdit(_ kind: String? = nil, data: String? = nil) {
    restyle()
    publishDraftChange()
  }

  private func restyle() {
    if let formatting { formatting.refresh() } else { markAtoms(self) }
  }

  override func becomeFirstResponder() -> Bool {
    guard super.becomeFirstResponder() else { return false }
    formatting?.refresh()
    composition.focus(self, self)
    selectionWatch.focus(host, nodeId, enclosingScrollView ?? self, self)
    host?.deliverFieldFocus(nodeId: nodeId, focused: true)
    return true
  }

  override func resignFirstResponder() -> Bool {
    let composing = confirmMarkedText(self)
    guard super.resignFirstResponder() else { return false }
    restyle()
    finishDraft(changeOnly || composing ? editSource : nil)
    return true
  }
}

/// AtomTextArea.swift marks the atoms of a plain field.
@inline(__always) private func markAtoms<T>(_: T) {}

@MainActor protocol SceneAreaFormatting: NSTextViewDelegate {
  func refresh()
  func handle(_ event: NSEvent) -> Bool
}

extension NSTextView {
  fileprivate var utf16TextLength: Int {
    (textContentStorage?.textStorage ?? textStorage)?.length ?? string.utf16.count
  }

  func restoreSavedRange(_ range: NSRange?) {
    guard let range, !hasMarkedText(), NSMaxRange(range) <= utf16TextLength else { return }
    setSelectedRange(range)
  }

  /// Snapshot the old value before editing. AppKit can return a string backed by live storage.
  /// An edge keeps its distance from the end if the text after it stayed, and otherwise from the
  /// start. A caret at the end thus follows the text the app added.
  func restoreSelection(_ range: NSRange, in old: NSString) {
    let new = string as NSString
    func place(_ offset: Int) -> Int {
      let end = new.length - (old.length - offset)
      let stayed = end >= 0 && old.substring(from: offset) == new.substring(from: end)
      return stayed && (old.length > 0 || window?.firstResponder === self)
        ? end : min(offset, new.length)
    }
    let start = place(range.location)
    setSelectedRange(NSRange(start..<max(start, place(NSMaxRange(range)))))
  }

  func finishMacComposition() {
    // Release the input method's candidate before confirming the editor's
    // marked range. The input context can finish the edit itself.
    inputContext?.discardMarkedText()
    if hasMarkedText() { unmarkText() }
  }
}

private func creditEditorPadding(_: some NSTextView, _: NSEdgeInsets, _: inout NSEdgeInsets) {}

// BlockHandle.swift takes this over for a plan that shows handles.
@inline(__always) private func blockGutter(_: some NSTextView) -> CGFloat { 0 }

final class SceneTextAreaScroll: NSScrollView, MacBorderSurface {
  var edgeLayers: MacBorderLayers?

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
  }
  // Mounted scroll views always have a document. AppKit can still ask
  // about layout and accessibility while the empty shell is parked.
  var textArea: MacAreaView { documentView as! MacAreaView }
  private var sparePlaceholder: NSTextField?
  var box: (paint: ExactScenePaint, dark: Bool)?

  // A scroll view clears its layer's own background and border here.
  override func updateLayer() {
    super.updateLayer()
    if let box { applySurfacePaint(box.paint, dark: box.dark) }
  }

  override func isAccessibilityElement() -> Bool {
    documentView?.isAccessibilityElement() == true && super.isAccessibilityElement()
  }

  override func accessibilityChildren() -> [Any]? {
    documentView?.isAccessibilityElement() == true ? super.accessibilityChildren() : []
  }

  var writingSettings: MacWritingSettings? {
    didSet { writingSettings?.apply(to: textArea, replacing: oldValue) }
  }

  static func mount(_ id: UInt32, in host: SessionView) -> (NSView, Bool) {
    let views = host.fieldViews
    let parked = views.scroll
    views.scroll = nil
    parked?.prepareForReuse()
    let scroll = parked ?? SceneTextAreaScroll(frame: .zero)
    let editor = MacAreaView(nodeId: id, frame: .zero)
    editor.host = host
    editor.placeholderField = scroll.sparePlaceholder
    scroll.sparePlaceholder = nil
    scroll.documentView = editor
    if parked != nil { scroll.scrollerStyle = NSScroller.preferredScrollerStyle }
    scroll.contentView.scroll(to: .zero)
    scroll.needsLayout = true
    return (scroll, parked != nil)
  }

  override init(frame: NSRect) {
    super.init(frame: frame)
    wantsLayer = true
    drawsBackground = true
    backgroundColor = .textBackgroundColor
    borderType = .bezelBorder
    hasVerticalScroller = true
    autohidesScrollers = true
  }

  required init?(coder: NSCoder) {
    preconditionFailure("create SceneTextAreaScroll programmatically")
  }

  // A traditional scroller narrows the draft and can keep it wrapped after the text fits.
  // AppKit reapplies the system setting when the input device changes.
  override var scrollerStyle: NSScroller.Style {
    get { super.scrollerStyle }
    set {
      let growing = (documentView as? SceneTextAreaView)?.growsWithText == true
      super.scrollerStyle = growing ? .overlay : newValue
    }
  }

  // TextKit reflows the document on resize, but can leave the insertion
  // point outside the clip. Follow it only if the reader could see it.
  override func setFrameSize(_ newSize: NSSize) {
    guard newSize.width != frame.width || newSize.height < frame.height,
      let window, let editor = documentView as? SceneTextAreaView,
      window.firstResponder === editor, editor.selectedRange().length == 0
    else { return super.setFrameSize(newSize) }
    let caret = editor.selectedRange()
    let rect = editor.firstRect(forCharacterRange: caret, actualRange: nil)
    let local = editor.convert(window.convertFromScreen(rect), from: nil)
    let visible = documentVisibleRect
    super.setFrameSize(newSize)
    if rect.height > 0, local.minY >= visible.minY, local.maxY <= visible.maxY,
      editor.selectedRange() == caret
    {
      editor.scrollRangeToVisible(caret)
    }
  }

  // A pending spelling check can outlive the editor. A temporary
  // detachment during reparenting keeps the same mounted field.
  override func viewDidMoveToSuperview() {
    super.viewDidMoveToSuperview()
    guard superview == nil, let editor = documentView as? SceneTextAreaView,
      let host = editor.host, host.views[editor.nodeId] !== self
    else { return }
    if editor.isContinuousSpellCheckingEnabled { editor.isContinuousSpellCheckingEnabled = false }
    editor.host = nil
    macReleaseFindBar(self)
    sparePlaceholder = editor.placeholderField
    editor.placeholderField = nil
    sparePlaceholder?.removeFromSuperview()
    sparePlaceholder?.stringValue = ""
    documentView = nil
    writingSettings = nil
    nextKeyView = nil
    appearance = nil
    if host.session != nil { host.fieldViews.scroll = self }
  }

  override func layout() {
    // AppKit can grow the bottom inset without moving a reader already at the end.
    let clip = contentView
    let prior = clip.contentInsets
    let visible = clip.bounds
    super.layout()
    edgeLayers?.layout(self)
    guard let textArea = documentView as? SceneTextAreaView else { return }
    if !NSEdgeInsetsEqual(clip.contentInsets, prior), let snapshot = textArea.host?.snapshot {
      textArea.applyContentBox(macFieldInsets(snapshot, textArea.nodeId), in: self)
    }
    if clip.contentInsets.bottom > prior.bottom, visible.minY > -prior.top,
      abs(visible.maxY - prior.bottom - clip.documentRect.maxY)
        < clip.convertFromBacking(NSSize(width: 1, height: 1)).height
    {
      textArea.scroll(NSPoint(x: clip.bounds.minX, y: clip.documentRect.maxY))
    }
    var size = clip.bounds.size
    size.height -= clip.contentInsets.top + clip.contentInsets.bottom
    if size.width > 0 {
      let minimum = NSSize(width: 0, height: max(0, size.height))
      if textArea.minSize != minimum { textArea.minSize = minimum }
      let target = NSSize(width: size.width, height: max(size.height, textArea.frame.height))
      if textArea.frame.size != target { textArea.setFrameSize(target) }
    }
    textArea.syncPlaceholderVisibility()
  }
}

final class SceneSecureTextField: NSSecureTextField, NSTextFieldDelegate, MacBorderSurface,
  MacSingleLine
{
  var edgeLayers: MacBorderLayers?

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
  }

  override func layout() {
    super.layout()
    edgeLayers?.layout(self)
    fitMacHints(self)
    alignMacEditor()
  }

  let nodeId: UInt32
  let selectionWatch = MacFieldSelection()
  let composition = MacComposition()
  weak var host: SessionView?
  var writingValue = false
  var leavingFocus = false
  var pendingValue: String?
  var lastAuthoredValue: String = ""
  var interruptedSelection: NSRange?
  var history = MacFieldHistory()
  var changeOnly = false

  override var isEnabled: Bool {
    get { super.isEnabled }
    set {
      if newValue != isEnabled { newValue ? resumeDraft() : saveInterruptedEdit() }
      let editor = activeEditor
      super.isEnabled = newValue
      // AppKit empties the shared editor after a blur, but leaves the password in it here.
      if currentEditor() == nil { editor?.string = "" }
    }
  }

  init(nodeId: UInt32, frame: NSRect = .zero) {
    self.nodeId = nodeId
    super.init(frame: frame)
    installLineCell(SceneSecureTextFieldCell(textCell: ""))
    keepMacSecureLine(self)
    delegate = self
  }

  required init?(coder: NSCoder) {
    preconditionFailure("create SceneSecureTextField programmatically")
  }

  func undoManager(for view: NSTextView) -> UndoManager? { history.forEditor(view, self) }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    pastePlainText(event) || super.performKeyEquivalent(with: event)
  }

  override func becomeFirstResponder() -> Bool {
    guard super.becomeFirstResponder() else { return false }
    lineFocused()
    return true
  }

  func controlTextDidBeginEditing(_ obj: Notification) {
    composition.focus(self, activeEditor)
    host?.deliverFieldFocus(nodeId: nodeId, focused: true)
  }
  func controlTextDidChange(_ obj: Notification) { lineChanged() }
  func controlTextDidEndEditing(_ obj: Notification) { lineEnded() }
  func control(_ control: NSControl, textView: NSTextView, doCommandBy sel: Selector) -> Bool {
    handleLineCommand(sel, in: textView)
  }
}

@MainActor protocol MacDraftEditor: AnyObject {
  var nodeId: UInt32 { get }
  var host: SessionView? { get }
  var changeOnly: Bool { get set }
  func applyControlledValue(_ value: String)
  func commitDraft(to host: SessionView, id: UInt32) -> Bool
}

@MainActor protocol MacTextDraft: MacDraftEditor {
  var compositionOwner: SessionView? { get }
  var writingValue: Bool { get set }
  var isEditable: Bool { get }
  var pendingValue: String? { get set }
  var selectionWatch: MacFieldSelection { get }
  var composition: MacComposition { get }
  var lastAuthoredValue: String { get set }
  var draftText: String { get }
}

extension MacTextDraft {
  var compositionOwner: SessionView? {
    guard let host, host.mounts(self) else { return nil }
    return host
  }

  // Unmarking can report a change inside a responder transition or while a scene is applied.
  // Hold that report back. The caller delivers the final value once, afterwards.
  @discardableResult
  func confirmMarkedText(_ editor: NSTextView?) -> Bool {
    guard let editor, editor.hasMarkedText() else { return false }
    writingValue = true
    editor.finishMacComposition()
    writingValue = false
    return true
  }

  // The page takes no text from a disabled field, so it missed a composition that the interruption
  // confirmed. Send the draft after the scene that enables the field. A new composition in the
  // field sends the whole text when it ends. A field that comes back read-only keeps its draft for
  // the next edit or blur.
  func resumeDraft() where Self: NSView {
    DispatchQueue.main.async { [weak self] in
      guard let self, let host = self.host else { return }
      // The blur of another field can change this one's value.
      host.flushPendingFocusOut()
      guard host.mounts(self), self.isEditable, !self.changeOnly,
        !macSameUTF8(self.draftText, self.lastAuthoredValue)
      else { return }
      let editor = self.window?.firstResponder as? NSTextView
      let edits = editor === self || editor?.delegate === self
      if !edits || editor?.hasMarkedText() != true { self.publishDraftChange() }
    }
  }

  func acceptValue(_ value: String, isComposing: Bool) -> Bool {
    let isComposing = isComposing || composition.active
    let changed = !macSameUTF8(value, lastAuthoredValue)
    pendingValue = isComposing && changed ? value : nil
    if isComposing || !changed { return false }
    lastAuthoredValue = value
    return true
  }

  func finishDraft(_ text: @autoclosure () -> String?) {
    let complete = composition.take()
    composition.stop()
    if pendingValue == nil, !writingValue, let text = text(), let host {
      _ = commitDraft(text, to: host, id: nodeId)
    }
    if let complete {
      complete()
    } else if let pending = pendingValue {
      applyControlledValue(pending)
    }
    selectionWatch.refresh()
    host?.noteFieldBlur(nodeId)
  }

  func commitDraft(to host: SessionView, id: UInt32) -> Bool {
    commitDraft(draftText, to: host, id: id)
  }

  private func commitDraft(_ value: String, to host: SessionView, id: UInt32) -> Bool {
    let previous = lastAuthoredValue
    guard host.readsField(id), !macSameUTF8(value, previous) else { return true }
    lastAuthoredValue = value
    if macPostEdit(self, host, value) ?? host.deliverFieldText(nodeId: id, value: value) {
      return true
    }
    // A timer may have supplied a new controlled value during delivery.
    if macSameUTF8(lastAuthoredValue, value) { lastAuthoredValue = previous }
    return false
  }

  func handleLineCommand(_ sel: Selector, in editor: NSTextView) -> Bool {
    if editor.hasMarkedText() { return false }
    if handleMacChoice(self, sel) { return true }
    host?.prepareFieldTraversal(sel, editor: editor)
    if sel != #selector(NSResponder.insertNewline(_:)) { return false }
    if macPromptReturn(host, nodeId, editor) || confirmFromField(host, nodeId, editor) {
      return true
    }
    host?.deliverFieldSubmit(nodeId: nodeId)
    return true
  }

  func publishDraftChange() {
    let complete = composition.take()
    if complete == nil { pendingValue = nil }
    if !changeOnly, pendingValue == nil, let host { _ = commitDraft(to: host, id: nodeId) }
    complete?()
    macTextChanged(self)
    selectionWatch.edited()
  }
}

extension SceneTextAreaView: MacTextDraft {
  var draftText: String {
    let value = editSource
    // Share one UTF-8 buffer across comparison, delivery and the controlled echo.
    guard !value.isContiguousUTF8,
      let bytes = (value as NSString).data(using: String.Encoding.utf8.rawValue)
    else { return value }
    return String(decoding: bytes, as: UTF8.self)
  }
}

extension SessionView {
  // AppKit tests nextValidKeyView before it asks the window to move focus.
  func prepareFieldTraversal(_ command: Selector, editor: NSTextView) {
    guard
      command == #selector(NSResponder.insertTab(_:))
        || command == #selector(NSResponder.insertBacktab(_:)), !editor.hasMarkedText()
    else { return }
    rebuildKeyViewLoopIfNeeded()
  }

  func mounts(_ field: any MacTextDraft) -> Bool {
    let id = field.nodeId
    return !retired
      && ((appSearchField(self, id) ?? views[id]) === field
        || (views[id] as? NSScrollView)?.documentView === field)
  }

  func deliverFieldFocus(nodeId: UInt32, focused: Bool) {
    var left = ""
    if focused {
      fieldViews.focusEvent = NSApp.currentEvent?.timestamp
      syncAppCaret(self, field: nodeId)
      left = flushPendingFocusOut(to: nodeId)
    }
    deliverMacNodeFocus(nodeId, focused: focused, other: left)
  }

  // An edit no handler reads stays a native draft. Recording it as authored would let the
  // next style refresh write the scene's unchanged value over it.
  func readsField(_ id: UInt32) -> Bool {
    snapshot?.node(id).map { macFieldHasReader($0.flags) } ?? true
  }

  @discardableResult
  func deliverFieldText(nodeId: UInt32, value: String) -> Bool {
    flushPendingFocusOut()
    guard let snapshot, let node = snapshot.node(nodeId),
      acceptsMacEditor(node, snapshot)
    else { return false }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: nodeId, generation: node.generation)
    guard postAppText(self, target, value, snapshot) else { return false }
    activateNativeModules(self)
    take()
    return true
  }

  // AppKit can still own a draft when a command, submit or workspace close arrives.
  func commitActiveFieldDraft(for target: UInt32? = nil) -> Bool {
    guard !macWorkspaceComposing(self) else { return false }
    guard let id = activeFocusedMacNodeId(), target == nil || target == id,
      let view = appSearchField(self, id) ?? views[id],
      let editor = ((view as? SceneTextAreaScroll)?.textArea ?? view) as? MacDraftEditor,
      editor.changeOnly
    else { return true }
    return editor.commitDraft(to: self, id: id)
  }

  @discardableResult func deliverFieldSubmit(nodeId: UInt32) -> Bool {
    flushPendingFocusOut()
    // Committing can replace the field. Only submit to the original generation. An installed
    // receiver can accept a post to a target it later drops, so check what it reads first.
    guard let generation = snapshot?.node(nodeId)?.generation,
      commitActiveFieldDraft(for: nodeId),
      let session, let snapshot, let node = snapshot.node(nodeId), node.generation == generation,
      node.flags & SceneFlag.fieldSubmit != 0, acceptsMacEditor(node, snapshot),
      snapshot.acceptsTarget(nodeId, generation: generation)
    else { return false }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: nodeId, generation: node.generation)
    return finishActivation(postAppFieldSubmit(session, target, snapshot))
  }
}

extension SessionView {
  override func mouseDown(with event: NSEvent) {
    endMacFieldEdit(event)
    super.mouseDown(with: event)
  }
}

// AppKit offers a press to each view from the one under the pointer to the root.
// One that reaches the root landed on blank space, so it ends the edit as in a browser.
@MainActor func endMacFieldEdit(_ event: NSEvent) {
  guard let owner = event.window, let editor = owner.firstResponder as? NSTextView,
    let field = editor as? MacDraftEditor ?? editor.delegate as? MacDraftEditor,
    let host = field.host, let snapshot = host.snapshot, let content = owner.contentView,
    // AppKit focuses the box under a press first, and its focus handler can have started the edit.
    host.fieldViews.focusEvent != event.timestamp
  else { return }
  let point = event.locationInWindow
  lazy var hit = content.hitTest(content.superview?.convert(point, from: nil) ?? point)
  // The padding of a text area belongs to its editor.
  if editor === field, let area = editor.enclosingScrollView,
    hit?.isDescendant(of: area) == true
  {
    return
  }
  guard !macHoldsEdit(hit), !macRetainsEdit(snapshot, event) else { return }
  owner.makeFirstResponder(owner === host.window ? host : nil)
}

@MainActor func prepareAppFieldPress(
  _ host: SessionView, action: UInt32? = nil, _ valid: () -> Bool
) -> Bool {
  guard macInputWindow(host)?.firstResponder is NSTextView else { return true }
  if let action, ownsSearchEdit(host, action) { return true }
  if finishAppFieldComposition(host), !valid() { return false }
  return host.commitActiveFieldDraft() && valid()
}

@MainActor func finishAppFieldComposition(_ host: SessionView) -> Bool {
  guard let editor = macInputWindow(host)?.firstResponder as? NSTextView,
    editor.hasMarkedText(), let id = host.activeFocusedMacNodeId(),
    let view = appSearchField(host, id) ?? host.views[id], macFieldNodeId(view) == id
  else { return false }
  editor.finishMacComposition()
  return true
}

/// AppKit installs one shared NSTextView while editing single-line fields. The first
/// responder covers both that editor and a multiline field without scanning any views.
func macWorkspaceComposing(_ host: SessionView) -> Bool {
  (macInputWindow(host)?.firstResponder as? NSTextView)?.hasMarkedText() == true
}
