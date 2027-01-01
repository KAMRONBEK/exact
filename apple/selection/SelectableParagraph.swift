import UIKit

@MainActor private func paragraphType(_: some UIView, _: UInt32, _: UIView.Type) -> UIView.Type {
  SelectableParagraph.self
}

// UIKit resizes the container with the view. A rounded height can discard the last line.
private final class ParagraphContainer: NSTextContainer {
  override var size: CGSize {
    get { super.size }
    set { super.size = CGSize(width: newValue.width, height: .greatestFiniteMagnitude) }
  }
}

#if TYPOGRAPHY
  private final class PrewrapBreaks: NSObject, NSTextLayoutManagerDelegate {
    let text: NSString
    weak var original: NSTextLayoutManagerDelegate?

    init(_ text: NSString, _ original: NSTextLayoutManagerDelegate?) {
      self.text = text
      self.original = original
    }

    // UITextView owns the delegate we forward to for the lifetime of the view.
    override func responds(to selector: Selector!) -> Bool {
      super.responds(to: selector) || original?.responds(to: selector) == true
    }

    override func forwardingTarget(for selector: Selector!) -> Any? { original }

    func textLayoutManager(
      _ manager: NSTextLayoutManager, shouldBreakLineBefore location: NSTextLocation,
      hyphenating: Bool
    ) -> Bool {
      let i = manager.offset(from: manager.documentRange.location, to: location)
      guard i > 0, i < text.length else { return true }
      if prewrapJoins(text.character(at: i - 1), text.character(at: i)) { return false }
      return original?.textLayoutManager?(
        manager, shouldBreakLineBefore: location, hyphenating: hyphenating) ?? true
    }
  }
#endif

@MainActor class SelectableParagraph: UITextView {
  weak var readingHost: SessionView?

  #if TYPOGRAPHY
    private var breaks: PrewrapBreaks?

    override func layoutSubviews() {
      super.layoutSubviews()
      resizeReader(textLayoutManager)
    }

    fileprivate func setPrewrap(_ enabled: Bool) {
      guard enabled || breaks != nil, let manager = textLayoutManager else { return }
      if manager.delegate !== breaks { breaks = nil }
      // The glyph presenter supplies its own measured line starts.
      guard manager.delegate !== self, enabled != (breaks != nil) else { return }
      if enabled {
        breaks = PrewrapBreaks(textStorage.mutableString, manager.delegate)
        manager.delegate = breaks
      } else {
        manager.delegate = breaks?.original
        breaks = nil
      }
      manager.invalidateLayout(for: manager.documentRange)
    }
  #endif

  func resetForReuse() {
    #if TYPOGRAPHY
      setPrewrap(false)
      setReaderLayout(self, false)
    #endif
    observeParagraph(self, nil, 0)
    readingHost = nil
    if isFirstResponder { resignFirstResponder() }
    isAccessibilityElement = true
    accessibilityTraits = .staticText
    selectedRange = NSRange()
  }

  func formatted(_ source: NSAttributedString, _ host: SessionView, _ id: UInt32, _ white: UInt32)
    -> NSAttributedString
  {
    #if TYPOGRAPHY
      let painted = labelHighlights(host, id)?(source) ?? source
      let text = paragraphText(level(painted), white)
      return readerLines(text, self, host.platformFont(id), white)
    #else
      return source
    #endif
  }

  /// A label centres its text in a fixed line height with a raised baseline, which makes the
  /// wrapped lines of TextKit 2 shorter. Here the whole text moves up instead. A text view ignores
  /// a negative `textContainerInset`.
  private func level(_ source: NSAttributedString) -> NSAttributedString {
    let all = NSRange(location: 0, length: source.length)
    var lift: CGFloat = 0
    source.enumerateAttribute(.baselineOffset, in: all) { value, _, _ in
      lift = value as? CGFloat ?? lift
    }
    if contentInset.top != -lift {
      contentInset.top = -lift
      contentOffset.y = lift
    }
    if lift == 0 { return source }
    let level = NSMutableAttributedString(attributedString: source)
    level.removeAttribute(.baselineOffset, range: all)
    return level
  }

  override init(frame: CGRect, textContainer: NSTextContainer?) {
    if let textContainer {
      super.init(frame: frame, textContainer: textContainer)
    } else {
      let storage = NSTextContentStorage()
      let layout = NSTextLayoutManager()
      storage.addTextLayoutManager(layout)
      layout.textContainer = ParagraphContainer(size: frame.size)
      super.init(frame: frame, textContainer: layout.textContainer)
      withExtendedLifetime(storage) {}
    }
    isAccessibilityElement = true
    accessibilityTraits = .staticText
    isEditable = false
    isSelectable = true
    isScrollEnabled = false
    backgroundColor = .clear
    contentInsetAdjustmentBehavior = .never
    textContainerInset = .zero
    self.textContainer.lineFragmentPadding = 0
  }

  required init?(coder: NSCoder) { preconditionFailure("create the paragraph from scene text") }

  func display(_ content: NSAttributedString) {
    if let range = replaceParagraph(content, in: textStorage, keeping: selectedRange) {
      selectedRange = range
      redrawUnderline(self)
    }
  }
}

@MainActor func selectableParagraphType(_ host: SessionView, _ id: UInt32, _ type: UIView.Type)
  -> UIView.Type
{
  let text: ExactSceneText? = host.snapshot?.row(id, .text)
  guard (text?.selectable ?? 0) != 0 else { return type }
  return columnReader(host, paragraphType(host, id, type))
}

@MainActor func isParagraph(_ view: UIView) -> Bool { view is SelectableParagraph }

@MainActor func applySelectableParagraph(_ host: SessionView, _ id: UInt32, _ view: UIView) {
  guard let paragraph = view as? SelectableParagraph, let snapshot = host.snapshot else { return }
  defer { observeParagraph(paragraph, host, id) }
  paragraph.readingHost = host
  let row = host.textStyle(id)
  let font = host.platformFont(id)
  let white = row?.whitespace ?? 0
  let a = row?.alignment ?? 0
  let alignment: NSTextAlignment = a == 0 ? .natural : textAlignment(a - 1)
  let text = snapshot.text(id)
  let links = ParagraphLinks(snapshot, id)
  func display(_ attributes: [NSAttributedString.Key: Any]) {
    let styled =
      selectableMarkdown(host, id, text, attributes)
      ?? NSAttributedString(string: text, attributes: attributes)
    let source = links.applying(.link, to: styled)
    let content = paragraph.formatted(atomText(host, id, source, paragraph), host, id, white)
    paragraph.display(content)
    #if TYPOGRAPHY
      paragraph.setPrewrap(
        white == SceneKernelWhiteSpace.prewrap.rawValue
          && needsPrewrapHints(content.string, includeHyphens: false))
    #endif
  }
  let ink: ExactSceneTextColour? = snapshot.row(id, .textcolour)
  #if TYPOGRAPHY
    let height = row.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) }
    let (lines, mode) = paragraphSettings(row?.clamp ?? 0, row?.overflow ?? 0, white)
    let container = paragraph.textContainer
    if container.maximumNumberOfLines != lines {
      container.maximumNumberOfLines = lines
      // TextKit can reuse the old breaks when only the clamp changes.
      let storage = paragraph.textStorage
      if storage.length > 0 {
        storage.edited(.editedAttributes, range: NSRange(0..<storage.length), changeInLength: 0)
      }
    }
    if container.lineBreakMode != mode { container.lineBreakMode = mode }
    // TextKit truncates the first line if the paragraph also requests a tail ellipsis.
    let wrap =
      lines > 1 && mode == .byTruncatingTail && white != SceneKernelWhiteSpace.pre.rawValue
    var attributes = lineAttributes(
      font, height, alignment, wrap ? .byWordWrapping : mode, CGFloat(row?.spacing ?? 0),
      host.writingDirection(id), hyphenate: row?.hyphens == SceneKernelHyphens.auto.rawValue,
      tightening: tightens(row?.numeric ?? 0) ?? false)
    attributes.merge(textDecoration((row?.decoration ?? 0) & 3)) { _, new in new }
    attributes[.foregroundColor] = host.labelInk(ink)
    markLineInk(&attributes, host, id)
    markLanguage(&attributes, snapshot, id)
    display(attributes)
  #else
    let style = NSMutableParagraphStyle()
    style.alignment = alignment
    style.lineBreakStrategy = []
    display([.font: font, .paragraphStyle: style, .foregroundColor: host.labelInk(ink)])
  #endif
}

@MainActor func clearParagraphSelections(_ host: SessionView) {
  for case let reader as SelectableParagraph in host.views.values
  where reader.selectedRange.length > 0 {
    reader.selectedRange = NSRange()
    if reader.isFirstResponder { reader.resignFirstResponder() }
    reader.delegate?.textViewDidChangeSelection?(reader)
  }
}

@MainActor func resetRecycledParagraph(_ host: SessionView, _ view: UIView) {
  guard let paragraph = view as? SelectableParagraph else { return }
  paragraph.resetForReuse()
}

@inline(__always) private func redrawUnderline(_: some UIView) {}
@inline(__always) private func observeParagraph(_: some UIView, _: SessionView?, _: UInt32) {}

@inline(__always) private func selectableMarkdown<T>(
  _: some UIView, _: UInt32, _: String, _: T
) -> NSAttributedString? { nil }

// A text with inline atoms links the concrete overload.
@inline(__always) private func atomText<T>(_: some UIView, _: UInt32, _ source: T, _: UIView) -> T {
  source
}

// An app with `lang` links the concrete overload.
@inline(__always) private func markLanguage<T>(_: inout T, _: Snapshot, _: UInt32) {}

@inline(__always) private func markLineInk<T, U>(_: inout T, _: U, _: UInt32) {}

@inline(__always) private func columnReader(_: some UIView, _ type: UIView.Type) -> UIView.Type {
  type
}

// A reader in an app with custom fonts links the concrete overloads.
@inline(__always) private func readerLines<T>(
  _ text: T, _: UITextView, _: @autoclosure () -> UIFont, _: UInt32
) -> T { text }
@inline(__always) func setReaderLayout(_: some UIView, _: Bool) {}
@inline(__always) private func resizeReader<T>(_: @autoclosure () -> T) {}
