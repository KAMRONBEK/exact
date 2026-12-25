class MacGrowingArea: MacGrowingBase {
  // Two scene heights can snap to the same clip. Recheck the document even
  // if AppKit leaves both the clip and the proposed document size alone.
  var growingHeight: CGFloat? {
    didSet {
      if growingHeight != oldValue { refit() }
    }
  }

  override var minSize: NSSize {
    didSet { refit() }
  }

  private func refit() {
    let size = fitted(frame.size)
    if size != frame.size { super.setFrameSize(size) }
  }

  override func setFrameSize(_ size: NSSize) {
    super.setFrameSize(fitted(size))
  }

  private func fitted(_ size: NSSize) -> NSSize {
    let visible = minSize.height
    guard let growingHeight, visible > 0, size.height >= visible,
      let clip = enclosingScrollView?.contentView
    else { return size }
    // Snapping both edges can cost a backing pixel. TextKit rounds the document up.
    let pixel = clip.convertFromBacking(NSSize(width: 1, height: 1)).height
    guard size.height < visible + pixel + 1,
      let used = textLayoutManager?.usageBoundsForTextContainer.height, used > 0
    else { return size }
    // Match the engine's 1/64-point grid before comparing against an authored cap.
    let content = CGFloat((Float(used) * 64).rounded()) / 64 + 2 * textContainerInset.height
    guard content <= visible + pixel else { return size }
    let insets = clip.contentInsets
    let limit = growingHeight - insets.top - insets.bottom
    let height = content <= max(visible, limit) ? visible : max(size.height, ceil(content))
    return NSSize(width: size.width, height: height)
  }

  // Layout already owns the frame. TextKit owns the document and scrolls
  // inside it when the author limits the available height. An editor of a fixed height takes
  // only its letter spacing here.
  func applyGrowingEditor(_ style: ExactSceneTextStyle?, grows: Bool = true) {
    guard !hasMarkedText() else { return }
    defer { selectionWatch.refresh() }
    let height = style.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) } ?? 0
    let paragraph = NSMutableParagraphStyle()
    paragraph.minimumLineHeight = height
    // A Markdown heading can be taller than a body line.
    if formatting == nil { paragraph.maximumLineHeight = height }
    paragraph.alignment = alignment
    if grows, defaultParagraphStyle != paragraph {
      defaultParagraphStyle = paragraph
    }
    // A zero kern disables the font's own kerning, which layout counts.
    let kern = style.flatMap { $0.spacing == 0 ? nil : CGFloat($0.spacing) as NSNumber }
    let attributes: [(NSAttributedString.Key, NSObject?)] =
      (grows ? [(.paragraphStyle, paragraph)] : []) + [(.kern, kern)]
    func apply(
      _ key: NSAttributedString.Key, _ value: NSObject?, to text: NSMutableAttributedString
    ) {
      guard text.length > 0,
        text.attribute(key, at: 0, effectiveRange: nil) as? NSObject != value
      else { return }
      let whole = NSRange(location: 0, length: text.length)
      if let value {
        text.addAttribute(key, value: value, range: whole)
      } else {
        text.removeAttribute(key, range: whole)
      }
    }
    for (key, value) in attributes {
      if let storage = textStorage { apply(key, value, to: storage) }
      if typingAttributes[key] as? NSObject != value { typingAttributes[key] = value }
    }
    if let prompt = placeholderField, prompt.superview != nil, !prompt.isHidden {
      let label = NSMutableAttributedString(attributedString: prompt.attributedStringValue)
      for (key, value) in attributes { apply(key, value, to: label) }
      if prompt.attributedStringValue != label { prompt.attributedStringValue = label }
    }
  }
}
