import AppKit

@MainActor final class MacParagraph: MacParagraphBase {
  // Switching off editing after creation can start text input services on the main thread.
  override var isEditable: Bool {
    get { false }
    set {}
  }
  override var inputContext: NSTextInputContext? { nil }

  private var acceptsPointer = true
  let selectionWatch = MacDocumentSelection()
  private var links: ParagraphLinks?

  override func hitTest(_ point: NSPoint) -> NSView? {
    acceptsPointer ? super.hitTest(point) : nil
  }

  static func display(_ reader: MacParagraph, _ source: NSAttributedString) {
    guard let storage = reader.textStorage else { return }
    let text = placeAtoms(reader.links?.applying(.link, to: source) ?? source, reader)
    // Editing the empty buffer makes AppKit discover keyboard input sources.
    if storage.length == 0, text.length > 0, let content = reader.textContentStorage {
      content.textStorage = NSTextStorage(attributedString: text)
    } else if let range = replaceParagraph(
      text, in: storage, keeping: reader.selectedRange(), keepOnAppend: true)
    {
      reader.setSelectedRange(range)
    }
  }
  // Only a paragraph with runs has other subviews.
  @inline(__always) static func isReader(_ view: NSView) -> Bool {
    MacInlineRuns.enabled && view is MacParagraph
  }
  static func reader(_ view: SceneTextView) -> MacParagraph? {
    view.subviews.first as? MacParagraph
  }

  static func configure(
    _ host: SessionView, _ view: SceneTextView, _ snapshot: Snapshot, _ id: UInt32, _ enabled: Bool,
    _ pointerNone: Bool
  ) {
    let old = reader(view)
    guard let row: ExactSceneText = snapshot.row(id, .text), row.selectable != 0 else {
      guard let old else { return }
      old.removeFromSuperview()
      view.needsDisplay = true
      return
    }
    let rect = view.label?.contentRect(view.bounds) ?? view.bounds
    let text = old ?? MacParagraph(frame: rect)
    if text.frame != rect { text.frame = rect }
    if old == nil {
      text.enabledTextCheckingTypes = 0
      text.drawsBackground = false
      text.isVerticallyResizable = false
      // The enclosing view has no constraints of its own. In a window that uses any, AppKit would
      // shrink it to nothing to satisfy those of the reader. layout() sets the reader's frame.
      text.translatesAutoresizingMaskIntoConstraints = false
      text.autoresizingMask = [.width, .height]
      text.textContainer?.lineFragmentPadding = 0
      text.textContainer?.heightTracksTextView = true
      // The links among the runs are views too. The reader stays behind them.
      view.addSubview(text, positioned: .below, relativeTo: nil)
      view.needsDisplay = true
    }
    text.acceptsPointer = !pointerNone
    if let label = view.label, let container = text.textContainer {
      let links = ParagraphLinks(snapshot, id, matching: label.text)
      if links != text.links || !text.string.utf8.elementsEqual(label.text.utf8) {
        text.links = links
        display(text, view.readerText(label))
      }
      let clamp = label.clamp
      let mode: NSLineBreakMode =
        label.ellipsis && clamp > 0
        ? .byTruncatingTail : (label.clips ? .byClipping : .byWordWrapping)
      if container.maximumNumberOfLines != clamp { container.maximumNumberOfLines = clamp }
      if container.lineBreakMode != mode { container.lineBreakMode = mode }
    }
    if text.isSelectable != enabled { text.isSelectable = enabled }
    text.setAccessibilityHidden(view.axHidden)
    text.setAccessibilityIdentifier(view.axIdentifier)
    text.bindOwner(host, id)
    text.selectionWatch.bind(host, id, view, text)
  }
}

// A text with inline atoms links the concrete overload.
@inline(__always) private func placeAtoms<T>(_ text: T, _: some NSView) -> T { text }
