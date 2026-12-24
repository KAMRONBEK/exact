func macPopoverEdge(
  _ snapshot: Snapshot, _ id: UInt32, _ invoker: UInt32?, _ view: NSView
) -> NSRectEdge? {
  // A side needs a button. An unanchored panel keeps the default.
  guard invoker != nil else { return nil }
  let dialog: ExactSceneDialog? = snapshot.row(id, .dialog)
  switch dialog?.side {
  case 1: return view.isFlipped ? .minY : .maxY
  case 2: return view.isFlipped ? .maxY : .minY
  case 3: return .minX
  case 4: return .maxX
  default: return nil
  }
}

func macPopoverOrigin(
  _ snapshot: Snapshot, _ id: UInt32, _ invoker: UInt32?, _ surface: NSView, rect: NSRect,
  _ w: CGFloat, _ h: CGFloat
) -> NSPoint {
  let fallback = NSPoint(x: rect.minX, y: rect.maxY + 6)
  guard let edge = macPopoverEdge(snapshot, id, invoker, surface) else { return fallback }
  let bounds = surface.bounds.insetBy(dx: 8, dy: 8)
  let x = rect.midX - w / 2
  let y = rect.midY - h / 2
  let left = rect.minX - w - 6
  let right = rect.maxX + 6
  let low = rect.minY - h - 6
  let high = rect.maxY + 6
  let before = left >= bounds.minX ? NSPoint(x: left, y: y) : nil
  let after = right + w <= bounds.maxX ? NSPoint(x: right, y: y) : nil
  let lower = low >= bounds.minY ? NSPoint(x: x, y: low) : nil
  let higher = high + h <= bounds.maxY ? NSPoint(x: x, y: high) : nil
  switch edge {
  case .minX: return before ?? after ?? higher ?? lower ?? fallback
  case .maxX: return after ?? before ?? higher ?? lower ?? fallback
  case .minY: return lower ?? higher ?? after ?? before ?? fallback
  default: return higher ?? lower ?? after ?? before ?? fallback
  }
}
