import AppKit

// Recycled labels can share a bitmap. Keep link geometry with the receiving view.
struct MacInlineHits {
  private var size = CGSize.zero
  private var fragments: [(CGRect, UInt32)] = []

  @MainActor mutating func layout(_ view: SceneTextView) -> [(CGRect, UInt32)] {
    guard size != view.bounds.size else { return fragments }
    size = view.bounds.size
    fragments.removeAll(keepingCapacity: true)
    guard let label = view.label, label.runs.hasLinks else { return [] }
    let content = label.contentRect(view.bounds)
    let text = view.readerText(label)
    let (lines, origins) = view.textLines(label, text)
    let shortened = view.truncates(label, lines, origins.count) ? origins.indices.last : nil
    func add(_ rect: CGRect, _ id: UInt32) {
      let visible = rect.intersection(content)
      if !visible.isEmpty { fragments.append((visible, id)) }
    }
    for (i, origin) in origins.enumerated() {
      if i == shortened {
        let start = CTLineGetStringRange(lines[i]).location
        guard start < text.length, content.width > 0 else { break }
        let end = macTruncationEnd(
          lines, from: i, width: content.width, text: text.string as NSString)
        Self.shortenedLinks(
          view.shortenedLine(text, from: start, to: end, label).text, content.width
        ) {
          x, font, id in
          add(
            CGRect(
              x: content.minX + x.lowerBound, y: origin.y - font.ascender,
              width: x.upperBound - x.lowerBound, height: font.ascender - font.descender), id)
        }
        continue
      }
      for run in CTLineGetGlyphRuns(lines[i]) as! [CTRun] where CTRunGetGlyphCount(run) > 0 {
        let attrs = CTRunGetAttributes(run) as NSDictionary
        guard let id = attrs[MacInlineRuns.linkKey] as? UInt32 else { continue }
        var start = CGPoint.zero
        CTRunGetPositions(run, CFRange(location: 0, length: 1), &start)
        var ascent: CGFloat = 0
        var descent: CGFloat = 0
        let width = CTRunGetTypographicBounds(run, CFRange(), &ascent, &descent, nil)
        add(
          CGRect(
            x: origin.x + start.x, y: origin.y - ascent, width: width, height: ascent + descent), id
        )
      }
    }
    return fragments
  }

  // AppKit tightens a line before it shortens it. Its layout manager places the same glyphs.
  private static func shortenedLinks(
    _ text: NSAttributedString, _ width: CGFloat,
    _ add: (ClosedRange<CGFloat>, NSFont, UInt32) -> Void
  ) {
    let (storage, manager) = (NSTextStorage(attributedString: text), NSLayoutManager())
    let line = NSTextContainer(size: CGSize(width: width, height: .greatestFiniteMagnitude))
    (line.lineFragmentPadding, line.maximumNumberOfLines, line.lineBreakMode) = (
      0, 1, .byTruncatingTail
    )
    manager.addTextContainer(line)
    storage.addLayoutManager(manager)
    var shown = manager.glyphRange(for: line)
    let hidden = shown.length > 0 ? manager.truncatedGlyphRange(inLineFragmentForGlyphAt: 0) : shown
    if hidden.location != NSNotFound { shown.length = hidden.location - shown.location }
    // The glyph of a hard break reaches to the end of the container.
    let used =
      shown.length > 0 ? manager.lineFragmentUsedRect(forGlyphAt: 0, effectiveRange: nil) : .zero
    storage.enumerateAttributes(in: NSRange(location: 0, length: storage.length)) {
      attrs, range, _ in
      guard let id = attrs[MacInlineRuns.linkKey] as? UInt32, let font = attrs[.font] as? NSFont
      else { return }
      let glyphs = NSIntersectionRange(
        manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil), shown)
      guard glyphs.length > 0 else { return }
      // Text in the other direction can stand between two parts of a link.
      var places: [CGRect] = []
      manager.enumerateEnclosingRects(
        forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
        in: line
      ) { place, _ in places.append(place.intersection(used)) }
      for place in places where !place.isEmpty { add(place.minX...place.maxX, font, id) }
    }
  }

  @MainActor mutating func link(in view: SceneTextView, at point: NSPoint) -> SceneLinkTextView? {
    guard view.label?.runs.joined != nil, !view.isHidden, view.frame.contains(point)
    else { return nil }
    let local = view.convert(point, from: view.superview)
    guard let (_, id) = layout(view).first(where: { $0.0.contains(local) }) else { return nil }
    var stack = view.subviews
    while let child = stack.popLast() {
      if let link = child as? SceneLinkTextView, link.nodeId == id {
        return link.isDisabled || link.pointerEventsNone || link.isHiddenOrHasHiddenAncestor
          ? nil : link
      }
      stack.append(contentsOf: child.subviews)
    }
    return nil
  }
}

extension SceneLinkTextView {
  var inlineBox: (NSView, NSRect)? {
    guard bounds.isEmpty, !isHiddenOrHasHiddenAncestor else { return nil }
    var parent = superview
    while let view = parent as? SceneTextView {
      let rect = view.inlineHits.layout(view).reduce(CGRect.null) { frame, run in
        run.1 == nodeId ? frame.union(run.0) : frame
      }
      if !rect.isNull { return (view, rect) }
      parent = view.superview
    }
    return nil
  }

  override func accessibilityFrame() -> NSRect {
    guard let window, let (view, rect) = inlineBox else { return super.accessibilityFrame() }
    return window.convertToScreen(view.convert(rect, to: nil))
  }
}

extension SceneTextView {
  override func accessibilityChildrenInNavigationOrder() -> [NSAccessibilityElementProtocol]? {
    // Sorting by frame moves zero-size text siblings ahead of their link.
    guard label?.runs.hasLinks == true else {
      return super.accessibilityChildrenInNavigationOrder()
    }
    return accessibilityChildren() as? [NSAccessibilityElementProtocol]
  }
}
