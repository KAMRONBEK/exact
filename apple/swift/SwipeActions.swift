import UIKit

class SwipeScroll: SwipeScrollBase {
  fileprivate var row: SwipeRow?
  fileprivate var drag: (row: SwipeRow, start: CGFloat, origin: CGFloat)?
  fileprivate weak var tap: SwipeTap?
  fileprivate var targets: [NSObject] = [] {
    willSet { for target in targets { target.accessibilityCustomActions = nil } }
  }
  fileprivate var seen: (revision: UInt64, tag: Int)?

  override func layoutSubviews() {
    super.layoutSubviews()
    updateRow()
  }

  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    if superview == nil { resetSwipe() }
  }

  fileprivate func resetSwipe() {
    seen = nil
    replace(with: nil)
  }

  fileprivate func updateRow() {
    guard let scene = (delegate as? SessionView)?.snapshot else { return }
    guard seen?.revision != scene.header.revision || seen?.tag != tag else { return }
    seen = (scene.header.revision, tag)
    replace(with: SwipeRow(scene, UInt32(clamping: tag)))
    if let row, !targets.isEmpty { applyActions(scene, row) }
  }

  fileprivate func replace(with next: SwipeRow?) {
    guard row != next else { return }
    let previous = row
    row = next
    let delta = (previous?.left ?? 0) - (next?.left ?? 0)
    if delta != 0 { contentInset.left += delta }
    if previous?.content != next?.content || previous?.generation != next?.generation
      || previous?.id != next?.id || previous?.closed != next?.closed
    {
      if tap?.opened === self { tap?.detach() }
      targets = []
      drag = nil
      contentOffset.x = next?.closed ?? 0
    }
  }

  fileprivate func applyActions(_ scene: Snapshot, _ row: SwipeRow) {
    let actions = (row.leading + row.trailing).compactMap {
      button -> UIAccessibilityCustomAction? in
      guard button.enabled else { return nil }
      return UIAccessibilityCustomAction(name: scene.name(button.id)) { [weak self] _ in
        guard let self, self.row != nil, let host = self.delegate as? SessionView,
          host.views[row.id] === self, let current = host.snapshot,
          row.accepts(button, in: current),
          let control = host.views[button.id] as? UIControl
        else { return false }
        self.close()
        host.press(control)
        return true
      }
    }
    for target in targets { target.accessibilityCustomActions = actions }
  }

  fileprivate func close() {
    if tap?.opened === self { tap?.detach() }
    guard let row else { return }
    setContentOffset(CGPoint(x: row.closed, y: contentOffset.y), animated: true)
  }

  override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
    guard super.gestureRecognizerShouldBegin(gesture) else { return false }
    if gesture === panGestureRecognizer {
      updateRow()
      guard let row else { return true }
      // UIScrollView can reset the translation mid-drag. Keep the pan origin in the window.
      let pan = panGestureRecognizer
      let origin = pan.location(in: nil).x - pan.translation(in: nil).x
      drag = (row, contentOffset.x, origin)
    }
    return true
  }
}

@MainActor func resetAuthoredSwipe(_ host: SessionView, _ scroll: UIScrollView) {
  (scroll as? SwipeScroll)?.resetSwipe()
}

@MainActor func finishAuthoredSwipe(
  _ host: SessionView, _ view: UIScrollView, _ target: inout CGFloat
) {
  guard let scroll = view as? SwipeScroll else { return }
  guard let (row, start, origin) = scroll.drag else { return }
  scroll.drag = nil
  target = row.closed
  let pan = scroll.panGestureRecognizer
  guard pan.state == .ended, scroll.window != nil, host.views[row.id] === scroll,
    let scene = host.snapshot, SwipeRow(scene, row.id) == row, !scene.inert(row.id)
  else { return }
  let result = row.release(
    from: start, travel: origin - pan.location(in: nil).x, width: scroll.bounds.width)
  target = result.x
  guard
    let root = sequence(first: scroll as UIView, next: \.superview).first(where: {
      $0 === host || $0.next is UIViewController
    })
  else { return }
  let tap = root.gestureRecognizers?.first { $0 is SwipeTap } as? SwipeTap
  if tap?.opened === scroll { tap?.detach() } else { tap?.opened?.close() }
  if let id = result.press, let control = host.views[id] as? UIControl {
    host.press(control)
  } else if target != row.closed {
    let dismiss = SwipeTap(target: nil, action: nil)
    dismiss.cancelsTouchesInView = false
    dismiss.addTarget(dismiss, action: #selector(dismiss.dismiss))
    root.addGestureRecognizer(dismiss)
    dismiss.opened = scroll
    scroll.tap = dismiss
  }
}

private final class SwipeTap: UITapGestureRecognizer {
  weak var opened: SwipeScroll?
  @objc func dismiss() {
    opened?.close()
  }

  func detach() {
    opened = nil
    view?.removeGestureRecognizer(self)
  }
}

@MainActor func swipeAccessibility(
  _ host: SessionView, _ id: UInt32, _ read: ([UInt32]) -> [Any]
) -> [Any]? {
  guard let scroll = host.views[id] as? SwipeScroll, let scene = host.snapshot else { return nil }
  scroll.targets = []
  scroll.updateRow()
  guard let row = scroll.row else { return nil }
  let elements = read([row.content])
  scroll.targets = elements.compactMap { $0 as? NSObject }
  scroll.applyActions(scene, row)
  return elements
}
