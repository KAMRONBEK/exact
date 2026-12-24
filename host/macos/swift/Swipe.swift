@MainActor final class MacSwipe {
  struct Presentation {
    fileprivate weak var click: SwipeClick?
  }
  private var targets: [NSAccessibilityProtocol] = [] {
    willSet { for element in targets { element.setAccessibilityCustomActions(nil) } }
  }
  private var row: SwipeRow?
  private var drag: (start: CGFloat, distance: CGFloat)?

  func reset(_ scroll: SceneScrollView) {
    guard row != nil else { return }
    detach(scroll)
    scroll.flippedDoc.bounds.origin.x = 0
    targets = []
    scroll.flippedDoc.setAccessibilityChildren(nil)
    row = nil
    drag = nil
  }

  static func needsPlacement(_ view: NSView) -> Bool {
    (view as? SceneScrollView)?.swipe.row != nil
  }

  func place(_ scroll: SceneScrollView) {
    guard let scene = scroll.host?.snapshot, let next = SwipeRow(scene, scroll.nodeId) else {
      reset(scroll)
      return
    }
    let doc = scroll.flippedDoc
    let width = scroll.contentView.bounds.width + next.right - next.left
    if doc.frame.width != width { doc.frame.size.width = width }
    if doc.bounds.minX != next.left { doc.bounds.origin.x = next.left }
    let previous = row
    row = next
    if (drag != nil && previous != next)
      || previous?.generation != next.generation || previous?.content != next.content
      || previous?.closed != next.closed || previous?.left != next.left
    {
      drag = nil
      close(scroll)
    }
  }

  // The content can be a layout-only row. Read its mounted children after placement.
  static func applyAccessibility(_ host: SessionView, _ scene: Snapshot, _ ids: [UInt32]) {
    for id in ids {
      guard let scroll = host.views[id] as? SceneScrollView, let row = scroll.swipe.row else {
        continue
      }
      let buttons = row.leading + row.trailing
      let doc = scroll.flippedDoc
      let content =
        host.views[row.content].map { [$0] }
        ?? doc.subviews.filter { child in
          !buttons.contains { host.views[$0.id] === child }
        }
      let elements = NSAccessibility.unignoredChildren(from: content)
      let actions = buttons.compactMap { button -> NSAccessibilityCustomAction? in
        guard button.enabled else { return nil }
        return NSAccessibilityCustomAction(name: scene.name(button.id)) { [weak scroll] in
          guard let scroll, scroll.swipe.row != nil, let host = scroll.host,
            host.views[id] === scroll,
            let current = host.snapshot, row.accepts(button, in: current)
          else { return false }
          scroll.swipe.close(scroll)
          return host.performAccessiblePress(button.id)
        }
      }
      doc.setAccessibilityChildren(elements)
      var targets: [NSAccessibilityProtocol] = []
      func collect(_ children: [Any]) {
        for case let child as NSAccessibilityProtocol in children {
          targets.append(child)
          if let box = child as? SceneBoxView, let nested = box.accessibilityChildren() {
            collect(nested)
          }
        }
      }
      collect(elements)
      scroll.swipe.targets = targets
      for target in targets { target.setAccessibilityCustomActions(actions) }
    }
  }

  func wheel(_ scroll: SceneScrollView, _ event: NSEvent) -> Bool {
    guard let row, let host = scroll.host else { return false }
    let x = event.scrollingDeltaX
    if !event.momentumPhase.isEmpty { return abs(x) > abs(event.scrollingDeltaY) }
    let phase = event.phase
    if phase == .began { drag = nil }
    if drag == nil {
      guard phase == .began || phase == .changed || phase.isEmpty,
        abs(x) > abs(event.scrollingDeltaY)
      else { return false }
      drag = (scroll.contentView.scrollPosition.x + row.left, 0)
    }
    guard var current = drag else { return false }
    current.distance -= x
    if phase == .changed || phase == .began {
      drag = current
      let point = min(row.right, max(row.left, current.start + current.distance))
      scroll.moveClip(to: CGPoint(x: point - row.left, y: 0))
      return true
    }
    drag = nil
    guard phase == .ended || phase.isEmpty, scroll.window != nil, host.views[row.id] === scroll,
      let scene = host.snapshot, SwipeRow(scene, row.id) == row, !scene.inert(row.id)
    else {
      close(scroll)
      return true
    }
    let result = row.release(
      from: current.start, travel: current.distance, width: scroll.bounds.width)
    if let previous = host.swipePresentation.click?.opened, previous !== scroll {
      previous.swipe.close(previous)
    }
    if result.x == row.closed {
      close(scroll)
      if let id = result.press, phase == .ended { _ = host.performAccessiblePress(id) }
    } else {
      scroll.moveClip(to: CGPoint(x: result.x - row.left, y: 0))
      let click = host.swipePresentation.click ?? SwipeClick(target: nil, action: nil)
      if click.view == nil {
        click.delaysPrimaryMouseButtonEvents = false
        click.target = click
        click.action = #selector(click.clicked)
        host.pointerRoot.addGestureRecognizer(click)
      }
      click.opened = scroll
      host.swipePresentation.click = click
    }
    return true
  }

  private func detach(_ scroll: SceneScrollView) {
    guard let click = scroll.host?.swipePresentation.click, click.opened === scroll else { return }
    scroll.host?.swipePresentation.click = nil
    click.opened = nil
    click.view?.removeGestureRecognizer(click)
  }

  func close(_ scroll: SceneScrollView) {
    detach(scroll)
    if let row { scroll.moveClip(to: CGPoint(x: row.closed - row.left, y: 0)) }
  }
}

private final class SwipeClick: NSClickGestureRecognizer {
  weak var opened: SceneScrollView?

  @objc func clicked() {
    // AppKit recognizes the click before the button checks its mouse-up location.
    DispatchQueue.main.async { [weak self, weak opened] in
      if let opened, self?.opened === opened { opened.swipe.close(opened) }
    }
  }
}
