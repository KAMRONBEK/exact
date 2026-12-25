import AppKit

class MacDividers: NSSplitView {
  static let reach: CGFloat = 3

  override func hitTest(_ point: NSPoint) -> NSView? {
    guard !isHidden, frame.contains(point), let superview else { return nil }
    if arrangedSubviews.isEmpty { return self }
    let local = convert(point, from: superview)
    return arrangedSubviews.dropLast().contains {
      abs($0.frame.maxX - local.x) <= Self.reach
    } ? self : nil
  }
}
