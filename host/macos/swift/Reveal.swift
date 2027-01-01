// Insets precede one aligned reveal in the same command batch. The target supplies
// its margin and each enclosing scroll view supplies its own padding.
struct MacReveal {
  private var relative: (id: UInt32, x: Float?)?
  private var owner: UInt32 = 0
  private var edges: [UInt32: NSEdgeInsets] = [:]
  private var ticket: UInt32?

  @MainActor mutating func apply(_ host: SessionView, _ arg: UInt32, _ kind: UInt32) {
    let previous = relative
    relative = nil
    let length = CGFloat(Int32(bitPattern: arg)) / 64
    switch kind {
    case 54: relative = (arg, nil)
    case 55:
      guard let previous, previous.x == nil else { return }
      relative = (previous.id, Float(bitPattern: arg))
    case 56:
      guard let previous, let x = previous.x else { return }
      scrollMacTarget(host, previous.id, x, Float(bitPattern: arg))
    case 48: owner = arg
    case 49: edges[owner, default: NSEdgeInsets()].top = length
    case 50: edges[owner, default: NSEdgeInsets()].right = length
    case 51: edges[owner, default: NSEdgeInsets()].bottom = length
    case 52: edges[owner, default: NSEdgeInsets()].left = length
    case 100: ticket = arg
    default:
      let reveal = { [edges] in revealMacTarget(host, arg, kind, edges, measure: $0) }
      if !followMacReveal(host, arg, kind, ticket, reveal) { reveal(nil) }
      edges.removeAll(keepingCapacity: true)
      ticket = nil
    }
  }
}

// Resolve each delta after the previous command has moved the native clip.
// Its range already includes the safe edges left to AppKit.
@MainActor private func scrollMacTarget(_ host: SessionView, _ id: UInt32, _ x: Float, _ y: Float) {
  guard x.isFinite, y.isFinite, let snapshot = host.snapshot, snapshot.node(id) != nil,
    !snapshot.inert(id), let scroll = host.views[id] as? SceneScrollView,
    !scroll.isHiddenOrHasHiddenAncestor, let window = scroll.window, window === macInputWindow(host)
  else { return }
  let clip = scroll.contentView
  let range = clip.scrollRange
  let current = clip.scrollPosition
  let proposed = CGPoint(
    x: min(range.width, max(0, current.x + CGFloat(x))),
    y: min(range.height, max(0, current.y + CGFloat(y))))
  let next = snapRelativeScroll(host, snapshot, id, proposed)
  if next != current { scroll.revealPosition(next) }
}

typealias MacRevealMeasure = (UInt32, CGPoint) -> Void

// Walk scene parents so a layout-only row can be revealed without giving it a view. With `measure`
// nothing moves. It hears where each scroll view would go, also behind a dialog or sheet that has
// opened since.
@MainActor private func revealMacTarget(
  _ host: SessionView, _ id: UInt32, _ kind: UInt32, _ edges: [UInt32: NSEdgeInsets],
  measure: MacRevealMeasure?
) {
  guard let snapshot = host.snapshot, let node = snapshot.node(id),
    measure != nil || !snapshot.inert(id)
  else { return }
  let intraRow = kind >= Float.leastNormalMagnitude.bitPattern
  let smooth = !intraRow && kind >= 32
  var rect = node.frame
  if let margin = edges[id] {
    rect.origin.x -= margin.left
    rect.origin.y -= margin.top
    rect.size.width = max(0, rect.width + margin.left + margin.right)
    rect.size.height = max(0, rect.height + margin.top + margin.bottom)
  }
  var parent = snapshot.parent(id)
  while parent >= 0 {
    let key = UInt32(parent)
    guard let ancestor = snapshot.node(key) else { return }
    if let scroll = host.views[key] as? SceneScrollView {
      guard !scroll.isHiddenOrHasHiddenAncestor,
        measure != nil || scroll.window === macInputWindow(host)
      else { return }
      let clip = scroll.contentView
      let range = clip.scrollRange
      let current = clip.scrollPosition
      // Logical zero includes the clip's leading inset. A negative margin
      // can remove part of that clearance even without document padding.
      let inset = clip.contentInsets
      let credit = scroll.documentCredit
      let port = CGSize(
        width: max(0, clip.bounds.width - inset.left - inset.right - credit.left - credit.right),
        height: max(0, clip.bounds.height - inset.top - inset.bottom - credit.top - credit.bottom))
      var next = current
      if intraRow {
        let offset = CGFloat(Float(bitPattern: kind ^ Float.infinity.bitPattern))
        guard offset.isFinite else { return }
        if scroll.mainAxis().across {
          next.x =
            macosHasListStrip && scrollsLeft(host, key)
            ? range.width - (clip.documentRect.width - rect.maxX) - offset
            : rect.minX + offset
        } else {
          next.y = rect.minY + offset
        }
      } else {
        let padding = edges[key] ?? NSEdgeInsets()
        let target = rect.offsetBy(dx: -credit.left, dy: -credit.top)
        next.x =
          revealOffset(
            current.x, port.width, padding.left, padding.right, target.minX, target.maxX,
            (kind >> 2) & 3) ?? current.x
        next.y =
          revealOffset(
            current.y, port.height, padding.top, padding.bottom, target.minY, target.maxY,
            kind & 3) ?? current.y
      }
      next.x = min(range.width, max(0, next.x))
      next.y = min(range.height, max(0, next.y))
      measure?(key, next)
      // A smooth request to follow the growing end yields to the gesture, even when
      // the distance or Reduce Motion would turn it into a jump. Leave the parent still.
      if smooth, kind & 3 == 2, scroll.isLiveScrolling, next.x == current.x,
        next.y > current.y, !scroll.leavesMeasuredEnd(at: next.y)
      {
        return
      }
      if measure == nil {
        scroll.discardDeferredPlacement(leavingEnd: scroll.leavesMeasuredEnd(at: next.y))
      }
      if measure == nil, next != current {
        // A distant virtual window has no intermediate rows to animate through.
        if smooth, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
          abs(current.y - next.y) < port.height, abs(current.x - next.x) < port.width,
          let clip = clip as? RangeClipView
        {
          let origin = CGPoint(x: range.minX + next.x, y: range.minY + next.y)
          clip.alignRevealStart(in: scroll, range: range)
          clip.animator().setBoundsOrigin(origin)
        } else {
          scroll.revealPosition(next)
        }
      }
      if intraRow { return }
      // The outer view sees the row at its physical position in this clip.
      rect = rect.offsetBy(dx: inset.left - next.x, dy: inset.top - next.y)
    }
    rect = rect.offsetBy(dx: CGFloat(ancestor.x), dy: CGFloat(ancestor.y))
    parent = snapshot.parent(key)
  }
}

/// Move a list's clip with its rows, by the height that others above them gained or lost. An
/// animation of the clip then goes on to where its target stands now.
@MainActor func carryMacReveal(_ scroll: SceneScrollView, by shift: CGFloat, _ move: () -> Void) {
  let clip = scroll.contentView
  // While an animation runs, the animator answers with its end.
  let end = clip.animator().bounds.origin
  let runs = end != clip.bounds.origin
  move()
  guard runs, let clip = clip as? RangeClipView else { return }
  let range = clip.scrollRange
  clip.alignRevealStart(in: scroll, range: range)
  let y = min(range.maxY, max(range.minY, end.y + shift))
  clip.animator().setBoundsOrigin(CGPoint(x: end.x, y: y))
}

extension RangeClipView {
  // AppKit cancels a bounds animation if the first display moves the clip onto a pixel.
  func alignRevealStart(in scroll: NSScrollView, range: CGRect) {
    let current = bounds
    var start = scroll.backingAlignedRect(current, options: .alignAllEdgesNearest).origin
    guard start != current.origin else { return }
    let inside = scroll.backingAlignedRect(range, options: .alignAllEdgesInward)
    // Keep a resting clip in range when a pixel fits. Leave elastic travel to AppKit.
    if current.minX >= range.minX, current.minX <= range.maxX, inside.minX <= range.maxX {
      start.x = min(inside.maxX, max(inside.minX, start.x))
    }
    if current.minY >= range.minY, current.minY <= range.maxY, inside.minY <= range.maxY {
      start.y = min(inside.maxY, max(inside.minY, start.y))
    }
    // If one axis contains no pixel, clamping it would cancel motion on both axes.
    super.scroll(to: start)
    // Aligning the moved clip can still change the last digit, which cancels the animation too.
    super.scroll(to: scroll.backingAlignedRect(bounds, options: .alignAllEdgesNearest).origin)
  }
}

private func snapRelativeScroll<T>(_: T, _: Snapshot, _: UInt32, _ point: CGPoint) -> CGPoint {
  point
}
