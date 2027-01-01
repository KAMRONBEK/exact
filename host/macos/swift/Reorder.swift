extension SessionView {
  @inline(__always) func reorderStrips() -> Bool { macosHasListStrip }
  func reorderRoot(forList _: UInt32) -> CALayer? { pointerRoot.layer }
  func reorderPaintLayer(_ id: UInt32) -> CALayer? { nil }

  func measureReorderRow(_ id: UInt32, _ out: UnsafeMutablePointer<Double>) -> Bool {
    guard let row = views[id] else { return false }
    let rect = row.convert(row.bounds, to: pointerRoot)
    out.update(from: [rect.minX, rect.minY, rect.width, rect.height], count: 4)
    return true
  }

  func measureReorder(_ id: UInt32, _ out: UnsafeMutablePointer<Double>) -> Bool {
    guard let scroll = views[id] as? SceneScrollView, !scroll.isHiddenOrHasHiddenAncestor,
      scroll.window === pointerRoot.window
    else { return false }
    let clip = scroll.contentView
    let m = clip.scrollMetrics()
    let i = clip.contentInsets
    let port = CGRect(
      x: clip.bounds.minX + i.left, y: clip.bounds.minY + i.top,
      width: m.port.width - i.left - i.right, height: m.port.height - i.top - i.bottom)
    guard port.size.width > 0, port.size.height > 0 else { return false }
    let rect = clip.convert(clip.visibleRect.intersection(port), to: pointerRoot)
    let axis = reorderAxis(id)
    let visible = clip.convert(port, to: pointerRoot)
    let document = clip.convert(CGPoint.zero, to: pointerRoot)
    if axis.across {
      let x = axis == .left ? m.range.width - m.position.x : m.position.x
      let covered = axis == .left ? visible.maxX - rect.maxX : rect.minX - visible.minX
      out.update(
        from: [
          rect.minX, rect.minY, rect.width, rect.height,
          x, m.range.width, clip.documentRect.width, document.y, max(0, covered),
        ], count: 9)
      return !rect.isEmpty
    }
    let geometry: [Double] = [
      rect.minX, rect.minY, rect.width, rect.height,
      m.position.y, m.range.height, clip.documentRect.height,
      document.x,
      max(0, rect.minY - visible.minY),
    ]
    out.update(from: geometry, count: geometry.count)
    return !rect.isEmpty
  }
}

@MainActor /* $final */ class GestureSessionHost: MacGestureInput {
  let preview = ReorderPreview()
  private var grips: [UInt32: Grip] = [:]
  private var source: Grip?
  private var dragCursor: NSCursor?

  override func cursor(_ hit: NSView?) -> NSCursor? {
    dragCursor ?? super.cursor(hit)
  }

  private func showCursor(_ cursor: NSCursor) {
    guard dragCursor !== cursor, let host = sessionView else { return }
    dragCursor = cursor
    host.currentCursor = cursor
    host.currentCursor.set()
  }

  private func restoreCursor(_ event: NSEvent?) {
    guard dragCursor != nil, let event else { return }
    dragCursor = nil
    sessionView?.updatePointerTarget(windowPoint: event.locationInWindow, entry: event)
  }

  override func revalidate(_ host: SessionView) {
    guard let scene = host.snapshot else { return }
    sessionView = host
    let (next, live) = syncReorder(host, scene, CACurrentMediaTime(), groups: false)
    if grips.keys != next.enabled.keys { host.keyViewLoopDirty = true }
    for (id, old) in grips where old != next.enabled[id] {
      guard let box = old.view as? SceneBoxView else { continue }
      setElementActions(.reorder, [], on: box)
      if box.window?.firstResponder === box { box.window?.makeFirstResponder(host.pointerRoot) }
      guard let node = scene.node(id), node.generation == old.owner else { continue }
      applyMacPointerTarget(box, scene, id)
      box.isFocusableNode = box.isPressable || node.flags & SceneFlag.focusable != 0
      box.listensKey = node.flags & SceneFlag.fieldKey != 0
      if box.axRole == .handle { box.setAccessibilityRole(.group) }
      if box.axLabel == "Reorder \(old.key)" { box.setAccessibilityLabel(scene.name(id)) }
    }
    grips = next.enabled
    for (id, grip) in grips {
      guard let box = grip.view as? SceneBoxView else { continue }
      box.isFocusableNode = true
      box.listensKey = true
      if box.pointerTarget.cursor == nil { box.pointerTarget.cursor = .openHand }
      if box.axRole == .group { box.setAccessibilityRole(.handle) }
      if box.axLabel.isEmpty { box.setAccessibilityLabel("Reorder \(grip.key)") }
      setElementActions(
        .reorder,
        reorderActions(UInt64(id), grip.axis) { title, kind, _, message in
          ElementAction(name: title) { [weak self] in
            guard let self, let host = sessionView, held == nil, grips[id] == grip,
              let box = grip.view as? SceneBoxView, !box.axHidden,
              host.activePointerRoot(in: box.window) != nil, !box.visibleContentBounds.isEmpty,
              moveGrip(id, kind), dispatch(host, grip)
            else { return false }
            NSAccessibility.post(
              element: NSApp!, notification: .announcementRequested,
              userInfo: [.announcement: message])
            return true
          }
        }, on: box)
    }
    guard let source, let c = held else { return super.revalidate(host) }
    if !live || scene.node(source.list)?.generation != source.generation { return cancel() }
    guard scene.node(c.target.node)?.generation == source.owner else { return }
    if grips[c.target.node] != source { return cancel() }
    super.revalidate(host)
  }

  override fileprivate func grip(_ id: UInt32) -> Bool { grips[id] != nil }

  override fileprivate func track(_ c: Contact, _ phase: UInt32) -> Bool {
    guard let host = sessionView else { return false }
    if phase == 0 {
      source = grips[c.target.node]
    }
    guard let source else { return false }
    let point = host.pointerRoot.convert(c.last.locationInWindow, from: nil)
    let now = CACurrentMediaTime()
    let copy = source.allowsCopy && c.last.modifierFlags.contains(.option)
    let bits = feedReorder(UInt64(c.target.node), phase == 2 && copy ? 5 : phase, point, now)
    guard held === c else { return true }
    if c.dragged || phase == 2 { (c.button?.owner as? SceneControlView)?.setPressed(false) }
    if phase == 2 {
      held = nil
      restoreCursor(c.last)
      self.source = nil
      _ = dispatch(host, source)
      if copy {
        preview.cancel(self)
        return true
      }
    } else if bits & 2 == 0 {
      self.source = nil
      return false
    }
    if bits & 4 != 0 && source.allowsCopy { showCursor(copy ? .dragCopy : .closedHand) }
    if phase == 2 || bits & 4 != 0 || preview.overlay != nil, preview.start(self, now) {
      schedule(host)
    }
    return true
  }

  override fileprivate func key(_ event: NSEvent, _ active: () -> NSWindow?) -> Bool {
    guard let host = sessionView, let window = active() else { return false }
    if event.type == .flagsChanged {
      if dragCursor != nil {
        showCursor(event.modifierFlags.contains(.option) ? .dragCopy : .closedHand)
      }
      return false
    }
    if event.keyCode == 53, source != nil { return end(host) }
    guard held == nil, macMouseModifiers(event) == 12,
      let box = window.firstResponder as? SceneBoxView, let grip = grips[box.nodeId],
      grip.view === box, !box.visibleContentBounds.isEmpty
    else { return false }
    let earlier: UInt16 = grip.axis.across ? (grip.axis == .left ? 124 : 123) : 126
    let later: UInt16 = grip.axis.across ? (grip.axis == .left ? 123 : 124) : 125
    guard event.keyCode == earlier || event.keyCode == later else { return false }
    return event.isARepeat
      || (moveGrip(box.nodeId, event.keyCode == later ? 1 : 0) && dispatch(host, grip))
  }

  private func dispatch(_ host: SessionView, _ grip: Grip) -> Bool {
    guard let (id, _, value) = gestureCommits().first, id == grip.list else { return false }
    if send(host, (grip.list, grip.generation), .reorderdrop, value) { return true }
    exact_gesture_reorder_reject_hold(raw, CACurrentMediaTime())
    return false
  }

  func lostGrip() { if source != nil { cancel() } }

  override func cancel() {
    let last = held?.last
    super.cancel()
    restoreCursor(last)
    source = nil
    preview.cancel(self)
  }

  override fileprivate func animate() -> Bool { preview.tick(self, CACurrentMediaTime()) }

  func scrollReorder(
    _ host: SessionView, _ id: UInt32?, _ delta: CGFloat, _ now: Double, across: Bool = false
  ) {
    if let old = preview.scrolling, old != id {
      (host.views[old] as? SceneScrollView)?.finishScrollSettle(scripted: false)
    }
    guard let id, let list = host.views[id] as? SceneScrollView else { return }
    if preview.scrolling == nil { list.beginScrollGesture() }
    let clip = list.contentView
    let range = clip.scrollRange
    var point = clip.bounds.origin
    if across {
      point.x = min(range.maxX, max(range.minX, point.x + delta))
    } else {
      point.y = min(range.maxY, max(range.minY, point.y + delta))
    }
    list.moveClip(to: point)
    refreshReorder(now: now)
  }

  func reorderImage(_ id: UInt32, _ size: CGSize, in host: SessionView) -> CALayer? {
    guard let row = host.views[id], let pixels = row.bitmapImageRepForCachingDisplay(in: row.bounds)
    else { return nil }
    let restore = stillMacUniform(host, row, id)
    row.cacheDisplay(in: row.bounds, to: pixels)
    restore()
    let layer = CALayer()
    layer.contents = pixels.cgImage
    return layer
  }
}
