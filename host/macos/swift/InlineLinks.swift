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
        view.shortenedRuns(text, lines, i, label, MacInlineRuns.linkKey) { x, attrs, _ in
          guard let id = attrs[MacInlineRuns.linkKey] as? UInt32, let font = attrs[.font] as? NSFont
          else { return }
          add(
            CGRect(
              x: x.lowerBound, y: origin.y - font.ascender, width: x.upperBound - x.lowerBound,
              height: font.ascender - font.descender), id)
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
