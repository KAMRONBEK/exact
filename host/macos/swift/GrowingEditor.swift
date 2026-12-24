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
  // inside it when the author limits the available height.
  func applyGrowingEditor(_ style: ExactSceneTextStyle?) {
    guard !hasMarkedText() else { return }
    defer { selectionWatch.refresh() }
    let height = style.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) } ?? 0
    let paragraph = NSMutableParagraphStyle()
    paragraph.minimumLineHeight = height
    // A Markdown heading can be taller than a body line.
    if formatting == nil { paragraph.maximumLineHeight = height }
    paragraph.alignment = alignment
    if defaultParagraphStyle != paragraph {
      defaultParagraphStyle = paragraph
    }
    if let storage = textStorage, storage.length > 0,
      storage.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        != paragraph
    {
      storage.addAttribute(
        .paragraphStyle, value: paragraph, range: NSRange(location: 0, length: storage.length))
    }
    if typingAttributes[.paragraphStyle] as? NSParagraphStyle != paragraph {
      typingAttributes[.paragraphStyle] = paragraph
    }
    if let prompt = placeholderField, prompt.superview != nil, !prompt.isHidden {
      let label = NSMutableAttributedString(attributedString: prompt.attributedStringValue)
      label.addAttribute(
        .paragraphStyle, value: paragraph, range: NSRange(location: 0, length: label.length))
      if prompt.attributedStringValue != label { prompt.attributedStringValue = label }
    }
  }
}
