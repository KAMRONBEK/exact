import AppKit

extension NSPoint {
  func startsDrag(from origin: NSPoint) -> Bool {
    let dx = x - origin.x
    let dy = y - origin.y
    return dx * dx + dy * dy > 16
  }
}

extension NSEvent {
  // Offscreen windows can receive events with only a window number.
  func belongs(to receiver: NSWindow) -> Bool {
    window === receiver || (window == nil && windowNumber == receiver.windowNumber)
  }
}

extension NSView {
  // An unclipped view's visibleRect can extend past its bounds and behind the toolbar.
  var visibleContentBounds: NSRect {
    guard let window else { return .zero }
    let content = convert(window.contentLayoutRect, from: nil)
    return bounds.intersection(visibleRect).intersection(content)
  }

  fileprivate func windowHit(at point: NSPoint) -> NSView? {
    guard let window, var root = window.contentView else { return nil }
    // AppKit updates the layout rect before the newly attached toolbar can take hits.
    // An empty one in a transparent title bar leaves its strip to the content.
    if let bar = window.toolbar, bar.isVisible, !window.contentLayoutRect.contains(point),
      !window.titlebarAppearsTransparent || !bar.items.isEmpty
    {
      return nil
    }
    // hitTest takes a point in the receiver's parent, here the window.
    while let parent = root.superview { root = parent }
    return root.hitTest(point)
  }
}

/// Keeps the cursor as it is until a scroll under it ends or the pointer moves. AppKit would look for
/// it at each step, in all views of the window.
@MainActor final class MacRestingCursor {
  private weak var window: NSWindow?
  var rests: Bool { window != nil }

  func rest(in next: NSWindow) {
    guard !rests, next.areCursorRectsEnabled else { return }
    next.disableCursorRects()
    window = next
  }

  func wake() {
    window?.enableCursorRects()
    window = nil
  }
}

@inline(__always) private func sidebarHitRoot<T>(_: T, _: NSPoint) -> NSView? { nil }

extension SessionView {
  func contentHit(at point: NSPoint, in pane: NSView? = nil) -> NSView? {
    var root = pane ?? pointerRoot
    if !root.bounds.contains(root.convert(point, from: nil)) {
      guard pane == nil, root === self,
        let sidebar = sidebarHitRoot(self, point) ?? macCustomSidebarPane(self),
        sidebar.bounds.contains(sidebar.convert(point, from: nil))
      else {
        return nil
      }
      root = sidebar
    }
    guard let hit = root.windowHit(at: point), hit.isDescendant(of: root)
    else { return nil }
    return hit
  }
}

extension SceneBoxView {
  func acceptsPointerPress(at point: NSPoint) -> Bool {
    guard !isDisabled, !pointerEventsNone else { return false }
    var hit = windowHit(at: point)
    // An inline link owns the paragraph fragments that hit it, even with an empty frame.
    if hit === self && bounds.isEmpty { return true }
    guard let p = listWindowPoint(self as NSView, point), expandedHitBounds.contains(p) else {
      return false
    }
    while let child = hit, child !== self {
      if child is SceneControlView || child is NSControl { return false }
      hit = child.superview
    }
    return hit === self
  }
}

@MainActor func listWindowPoint<T: NSView>(_ v: T, _ p: CGPoint) -> CGPoint? {
  v.convert(p, from: nil)
}
