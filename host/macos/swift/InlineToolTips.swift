import AppKit

// AppKit shows a tooltip over its view's frame, and an inline link has none. The paragraph
// registers the glyphs of each titled link and reads the title when AppKit asks for it.
struct MacInlineToolTips {
  private var tags: [NSView.ToolTipTag] = []

  @MainActor mutating func sync(_ view: SceneTextView) {
    tags.forEach(view.removeToolTip)
    tags.removeAll()
    guard view.label?.runs.hasLinks == true else { return }
    var (titled, stack) = (Set<UInt32>(), view.subviews)
    while let child = stack.popLast() {
      if let link = child as? SceneLinkTextView, link.toolTip != nil { titled.insert(link.nodeId) }
      stack.append(contentsOf: child.subviews)
    }
    guard !titled.isEmpty else { return }
    for (rect, id) in view.inlineHits.layout(view) where titled.contains(id) {
      tags.append(view.addToolTip(rect, owner: view, userData: nil))
    }
  }

  // The glyphs can move, and the last link can go, in a paragraph that keeps its size.
  @MainActor func textChanged(_ view: SceneTextView) {
    if !tags.isEmpty || view.label?.runs.hasLinks == true { view.needsLayout = true }
  }

  @MainActor static func changed(_ link: NSView) {
    var parent = link.superview
    while let view = parent as? SceneTextView {
      view.needsLayout = true
      parent = view.superview
    }
  }
}

extension SceneTextView: NSViewToolTipOwner {
  func view(
    _ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint,
    userData: UnsafeMutableRawPointer?
  ) -> String {
    inlineHits.link(in: self, at: convert(point, to: superview))?.toolTip ?? ""
  }
}
