import UIKit
import UIKit.UIGestureRecognizerSubclass

// Measure travel from the adjusted leading edge, even when a parent obscures it.
@MainActor
private func reorderViewport(
  _ v: UIView, in root: UIView, _ out: UnsafeMutablePointer<Double>, credit: UIEdgeInsets = .zero,
  across: Bool = false, leftward: Bool = false
)
  -> Bool
{
  let r = v.convert(v.bounds, to: root)
  let scroll = v as? UIScrollView
  let inset = scroll?.adjustedContentInset ?? .zero
  let offset = scroll?.contentOffset ?? .zero
  let height = r.height - inset.top - inset.bottom
  let extent = scroll?.contentSize.height ?? r.height
  guard height.isFinite, extent.isFinite else { return false }
  // Only the visible part can receive a drop or drive edge scrolling.
  // Parent scroll offsets are already included in the conversion to root.
  let top = r.minY + inset.top
  // Padding scrolls away. Restore its credit only at the visible edges.
  var left = r.minX + max(0, inset.left + credit.left)
  var right = r.maxX - max(0, inset.right + credit.right)
  var upper = max(r.minY, top + credit.top)
  var lower = r.maxY - max(0, inset.bottom + credit.bottom)
  guard inset.left.isFinite, inset.right.isFinite, !v.isHidden else { return false }
  var ancestor = v.superview
  while let parent = ancestor {
    if parent.isHidden { return false }
    if parent.clipsToBounds {
      let clip = parent.convert(parent.bounds, to: root)
      left = max(left, clip.minX)
      right = min(right, clip.maxX)
      upper = max(upper, clip.minY)
      lower = min(lower, clip.maxY)
    }
    if parent === root { break }
    ancestor = parent.superview
  }
  out[0] = Double(left)
  out[1] = Double(upper)
  out[2] = Double(max(0, right - left))
  out[3] = Double(max(0, lower - upper))
  if across {
    let width = r.width - inset.left - inset.right
    let extent = scroll?.contentSize.width ?? r.width
    guard width.isFinite, extent.isFinite else { return false }
    let maximum = max(0, extent - width)
    let x = offset.x + inset.left
    out[4] = leftward ? maximum - x : x
    out[5] = maximum
    out[6] = max(extent, r.width)
    out[7] = r.minY - offset.y
    out[8] = leftward ? r.maxX - inset.right - right : left - r.minX - inset.left
    return true
  }
  out[4] = Double(offset.y + inset.top)
  out[5] = Double(max(0, extent - height))
  out[6] = Double(max(extent, r.height))
  out[7] = Double(r.minX - offset.x)
  out[8] = Double(upper - top)
  return true
}

@MainActor
class ReorderGrip: UIGestureRecognizer {
  fileprivate var hold: Timer?
  fileprivate var activeTouch: UITouch? {
    didSet {
      if activeTouch == nil { cancelHold() }
    }
  }

  fileprivate func cancelHold() {
    hold?.invalidate()
    hold = nil
  }

  func interruptReorder() {
    activeTouch = nil
    switch state {
    case .possible: state = .failed
    case .began, .changed: state = .cancelled
    default: break
    }
  }
}

// Each list has its own recognizer, but a reorder session owns one contact.
@MainActor
struct ReorderContact {
  private weak var owner: ReorderGrip?
  private var id: UInt32 = 0
  var allowsAction: Bool { owner == nil }

  // Release before changing UIKit state, which can call reset.
  mutating func retireIfLost(_ live: Bool) -> ReorderGrip? {
    guard !live else { return nil }
    defer { owner = nil }
    return owner
  }

  mutating func pointer(for grip: ReorderGrip, begin: Bool) -> UInt32? {
    if begin {
      guard owner == nil else { return nil }
      owner = grip
      id &+= 1
    }
    return owner === grip ? id : nil
  }

  @discardableResult
  mutating func release(_ grip: ReorderGrip) -> Bool {
    guard owner === grip else { return false }
    owner = nil
    return true
  }
}

private func finishedReorderScroll(_ current: inout UInt32?, next: UInt32?) -> UInt32? {
  defer { current = next }
  return current == next ? nil : current
}

@MainActor @inline(__always)
private func tileScroller(_: some UIView, _: UInt32) -> UIScrollView? { nil }

extension SessionView {
  func measureReorder(_ id: UInt32, _ out: UnsafeMutablePointer<Double>) -> Bool {
    guard let list = views[id] else { return false }
    let root = reorderView(list.layer)
    guard let page = tileScroller(self, id), page !== list else {
      let axis = reorderAxis(id)
      return reorderViewport(
        list, in: root, out, credit: reorderCredit(self, id), across: axis.across,
        leftward: axis == .left)
    }
    let credit = reorderCredit(self, UInt32(clamping: page.tag))
    guard reorderViewport(page, in: root, out, credit: credit) else { return false }
    // Keep slots relative to the grid even when a resize changes which page scrolls.
    let origin = list.convert(CGPoint.zero, to: root)
    out[7] = origin.x
    out[8] = out[1] - origin.y - out[4]
    return true
  }

  func reorderRoot(forList list: UInt32) -> CALayer? { reorderView(views[list]?.layer).layer }

  func measureReorderRow(_ id: UInt32, _ out: UnsafeMutablePointer<Double>) -> Bool {
    guard let layer = views[id]?.layer ?? reorderPaintLayer(id) else { return false }
    let rect = layer.convert(layer.bounds, to: reorderView(layer).layer)
    out.update(from: [rect.minX, rect.minY, rect.width, rect.height], count: 4)
    return true
  }
}

@MainActor @inline(__always)
private func tileAction(_: some UIView, _: UInt32?, _: UInt32) -> (String, String)? { nil }

@MainActor
func isSpokenGrip(_: SessionView, _ view: UIView) -> Bool {
  view.isAccessibilityElement
    && view.gestureRecognizers?.contains { $0 is ExactReorderRecognizer } == true
}

@MainActor
struct ReorderState {
  var contact = ReorderContact()
  var recognizers: [UInt64: ExactReorderRecognizer] = [:]
  var touches: [UInt32: ReorderTouches] = [:]
  let preview = ReorderPreview()
  var grips: [UInt32: GestureSessionHost.Grip] = [:]
  var initialScrollReported: Set<UInt32> = []
  var isEmpty: Bool { recognizers.isEmpty }
}

extension GestureSessionHost {
  var preview: ReorderPreview { reorder.preview }

  func tickReorder(_ now: Double) -> Bool { preview.tick(self, now) }

  func closeReorder() {
    preview.cancel(self)
    for grip in reorder.recognizers.values { grip.view?.removeGestureRecognizer(grip) }
    reorder.recognizers.removeAll()
    for touches in reorder.touches.values { touches.view?.removeGestureRecognizer(touches) }
    reorder.touches.removeAll()
  }

  func resetGrip(on view: UIView) {
    view.layer.removeAnimation(forKey: "exact.reorder")
    for case let g as ExactReorderRecognizer in view.gestureRecognizers ?? [] {
      if reorder.recognizers[g.handleNode] === g {
        reorder.recognizers.removeValue(forKey: g.handleNode)
      }
      view.removeGestureRecognizer(g)
    }
  }

  func rejectReorderHold() {
    guard let raw else { return }
    let now = CACurrentMediaTime()
    exact_gesture_reorder_reject_hold(raw, now)
    if preview.start(self, now) { setDisplayLink(true) }
  }

  func syncGrips(in sv: SessionView) {
    guard raw != nil, let snap = sv.snapshot else { return }
    let now = CACurrentMediaTime()
    let (ctx, live) = syncReorder(sv, snap, now)
    reorder.contact.retireIfLost(live)?.interruptReorder()
    for id in ctx.lists.subtracting(reorder.initialScrollReported) {
      if let scroll = sv.views[id] as? UIScrollView {
        sv.reorderEnqueueScroll(scroll, interactive: false)
      }
    }
    reorder.initialScrollReported = ctx.lists
    reorder.grips = ctx.enabled
    let seen = Set(ctx.handles.map { UInt64($0.0) })
    for (h64, rec) in reorder.recognizers where !seen.contains(h64) {
      if let view = rec.view {
        setElementActions(.reorder, [], on: view)
        if snap.role(UInt32(h64)) == .none { view.isAccessibilityElement = false }
      }
      rec.view?.removeGestureRecognizer(rec)
      reorder.recognizers.removeValue(forKey: h64)
    }
    for (id, touches) in reorder.touches where !ctx.lists.contains(id) {
      touches.view?.removeGestureRecognizer(touches)
      reorder.touches.removeValue(forKey: id)
    }
    for id in ctx.lists {
      let touches = reorder.touches[id] ?? ReorderTouches(list: id, host: self)
      if touches.view !== sv.views[id] { sv.views[id]?.addGestureRecognizer(touches) }
      reorder.touches[id] = touches
      // Disabling the held grip ends its drag.
      touches.isEnabled = !ctx.handles.contains { $0 == (touches.handleNode, true) }
      touches.isEnabled = true
    }
    for (hid, _) in ctx.handles {
      guard let view = sv.views[hid] else { continue }
      let h64 = UInt64(hid)
      let rec = reorder.recognizers[h64] ?? ExactReorderRecognizer()
      (rec.handleNode, rec.isEnabled) = (h64, false)
      if rec.view !== view {
        rec.view?.removeGestureRecognizer(rec)
        view.addGestureRecognizer(rec)
      }
      reorder.recognizers[h64] = rec
      let grip = reorder.grips[hid]
      if snap.role(hid) == .none {
        view.isAccessibilityElement = grip != nil
        let label = snap.name(hid)
        view.accessibilityLabel = label.isEmpty ? grip.map { "Reorder \($0.key)" } : label
      }
      let actions: [ElementAction] =
        grip == nil
        ? []
        : reorderActions(h64, grip?.axis ?? .vertical) { title, kind, lid, msg in
          let (name, announcement) = tileAction(sv, grip?.list, kind) ?? (title, msg)
          return ElementAction(name: name) { [weak self] _ in
            guard let self, self.reorder.contact.allowsAction, self.reorder.grips[hid] == grip,
              self.moveGrip(hid, kind, lid)
            else { return false }
            self.drainCommits()
            UIAccessibility.post(notification: .announcement, argument: announcement)
            return true
          }
        }
      setElementActions(.reorder, actions, on: view)
    }
    if !ctx.handles.isEmpty || live || preview.overlay != nil || !preview.displaced.isEmpty {
      drainHaptics()
      finishReorder(now, active: live)
    }
  }

  fileprivate func finishReorder(_ now: Double, active: Bool) {
    drainCommits()
    if preview.start(self, now) || active { setDisplayLink(true) }
    scheduleDeadline(now: now)
  }

  func lostGrip() { reorder.contact.retireIfLost(false)?.interruptReorder() }

  func scrollReorder(
    _ sv: SessionView, _ id: UInt32?, _ delta: CGFloat, _ now: Double, across: Bool = false
  ) {
    var scrolling: UInt32?
    if let id, let s = tileScroller(sv, id) ?? sv.views[id] as? UIScrollView {
      let inset = s.adjustedContentInset
      let start = across ? -inset.left : -inset.top
      let end =
        across
        ? s.contentSize.width + inset.right - s.bounds.width
        : s.contentSize.height + inset.bottom - s.bounds.height
      let at = across ? s.contentOffset.x : s.contentOffset.y
      let next = max(start, min(end, at + delta))
      if abs(next - at) > 0.05 {
        if across { s.contentOffset.x = next } else { s.contentOffset.y = next }
        // UIKit may adjust the requested position as the bar collapses.
        refreshReorder(now: now)
        drainHaptics()
        sv.reorderEnqueueScroll(s, interactive: true)
      }
      scrolling = id
    }
    if let prev = finishedReorderScroll(&preview.scrolling, next: scrolling) {
      if let s = tileScroller(sv, prev) ?? sv.views[prev] as? UIScrollView {
        sv.reorderEnqueueScroll(s, interactive: false)
      }
    }
  }

  func reorderImage(_ originRow: UInt32, _ size: CGSize, in sv: SessionView) -> CALayer? {
    guard size.width > 0, size.height > 0 else { return nil }
    let img = UIGraphicsImageRenderer(size: size).image { ctx in
      #if UNIFORM
        let scale = sv.traitCollection.displayScale
        uniformStill(sv, originRow, size, scale, whole: true)?.draw(at: .zero)
      #endif
      for case let layer? in [sv.reorderPaintLayer(originRow), sv.views[originRow]?.layer] {
        let saved = layer.opacity
        layer.opacity = 1
        layer.render(in: ctx.cgContext)
        layer.opacity = saved
      }
    }
    let layer = CALayer()
    layer.bounds.size = size
    layer.backgroundColor = liftBackground(originRow, in: sv)
    layer.contents = img.cgImage
    layer.contentsScale = img.scale
    return layer
  }

  private func liftBackground(_ row: UInt32, in sv: SessionView) -> CGColor {
    func opaqueFill(_ layer: CALayer?) -> CGColor? {
      guard let layer, !layer.isHidden, layer.opacity == 1,
        let fill = layer.backgroundColor, fill.alpha == 1
      else { return nil }
      return fill
    }

    // A list can paint its background on a separate layer outside the view hierarchy.
    var node = row
    while let snapshot = sv.snapshot, let parent = UInt32(exactly: snapshot.parent(node)) {
      if let fill = opaqueFill(sv.views[parent]?.layer) { return fill }
      if let fill = opaqueFill(sv.reorderPaintLayer(parent)) { return fill }
      node = parent
    }
    return opaqueFill(sv.layer)
      ?? UIColor.systemBackground.resolvedColor(with: sv.traitCollection).cgColor
  }

}

/// Marks the view of a grip and reads no touches.
@MainActor
final class ExactReorderRecognizer: UIGestureRecognizer {
  var handleNode: UInt64 = 0
}

/// Reads the touches of every grip in one list. UIKit cancels a recognizer whose view leaves the
/// window, and a drag can scroll its own row out of the list, so the list's view has it.
@MainActor
final class ReorderTouches: ReorderGrip, UIGestureRecognizerDelegate {
  private let list: UInt32
  private var start = CGPoint.zero
  fileprivate var handleNode: UInt32 = 0
  private unowned let hostSession: GestureSessionHost

  init(list: UInt32, host: GestureSessionHost) {
    (self.list, self.hostSession) = (list, host)
    super.init(target: nil, action: nil)
    (delegate, cancelsTouchesInView) = (self, true)
  }

  private func grip(under touch: UITouch) -> UInt32? {
    guard let start = touch.view else { return nil }
    let ids = sequence(first: start, next: \.superview).lazy.map { UInt32(clamping: $0.tag) }
    let id = ids.first { self.hostSession.reorder.grips[$0] != nil }
    return id.flatMap { hostSession.reorder.grips[$0]?.list == list ? $0 : nil }
  }

  private func allowsScroll(_ touch: UITouch, in host: SessionView) -> Bool {
    let point = touch.location(in: nil)
    let delta = CGPoint(x: point.x - start.x, y: point.y - start.y)
    let axis: UInt32 = abs(delta.x) > abs(delta.y) ? 1 : 2
    var hit = touch.view
    while let view = hit {
      let id = UInt32(clamping: view.tag)
      if host.views[id] === view, let row: ExactSceneTransform = host.snapshot?.row(id, .transform),
        row.touch_action.blocksScroll(delta)
      {
        return false
      }
      if let scroll = view as? UIScrollView, gestureScrollAxes(scroll) & axis != 0 { break }
      hit = view.superview
    }
    return true
  }

  private func waitForHold(_ pointer: UInt32) {
    let timer = Timer(timeInterval: 0.5, repeats: false) { [weak self, weak hostSession] _ in
      MainActor.assumeIsolated {
        guard let self, let hostSession, self.state == .possible, let touch = self.activeTouch,
          hostSession.reorder.contact.pointer(for: self, begin: false) == pointer
        else { return }
        self.feed([touch], phase: 1, held: true)
      }
    }
    hold = timer
    RunLoop.main.add(timer, forMode: .common)
  }

  private func feed(_ touches: Set<UITouch>, phase: UInt32, held: Bool = false) {
    guard hostSession.raw != nil, let sv = hostSession.sessionView else { return }
    guard let touch = phase == 0 ? (activeTouch == nil ? touches.first : nil) : activeTouch,
      touches.contains(touch)
    else { return }
    guard let grip = phase == 0 ? grip(under: touch) : handleNode,
      let pointerId = hostSession.reorder.contact.pointer(for: self, begin: phase == 0)
    else {
      state = .failed
      return
    }
    if phase == 0 {
      (handleNode, activeTouch) = (grip, touch)
      start = touch.location(in: nil)
    }
    let now = held ? CACurrentMediaTime() : touch.timestamp
    let input: UInt32
    if held {
      input = 7
    } else if phase == 1 && state == .possible && touch.type != .indirectPointer
      && allowsScroll(touch, in: sv)
    {
      input = 6
    } else {
      input = phase
    }
    let bits = hostSession.feedReorder(
      UInt64(handleNode), input, touch.location(in: sv.reorderView(view?.layer)), now,
      pointer: pointerId)
    if phase >= 2 {
      activeTouch = nil
      hostSession.reorder.contact.release(self)
    }
    let (active, dragging) = ((bits & 2) != 0, (bits & 4) != 0)
    if dragging {
      if state == .possible { cancelHold() }
      state =
        state == .possible ? .began : (state == .began || state == .changed ? .changed : state)
    } else if phase >= 2 {
      state = (state == .began || state == .changed) ? (phase == 2 ? .ended : .cancelled) : .failed
    } else if !active {
      hostSession.reorder.contact.release(self)
      interruptReorder()
    } else if phase == 0 && touch.type != .indirectPointer {
      waitForHold(pointerId)
    }
    hostSession.finishReorder(now, active: active)
  }

  override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent) { feed(t, phase: 0) }
  override func touchesMoved(_ t: Set<UITouch>, with e: UIEvent) { feed(t, phase: 1) }
  override func touchesEnded(_ t: Set<UITouch>, with e: UIEvent) { feed(t, phase: 2) }
  override func touchesCancelled(_ t: Set<UITouch>, with e: UIEvent) { feed(t, phase: 3) }

  override func reset() {
    defer { super.reset() }
    guard activeTouch != nil else { return }
    activeTouch = nil
    guard hostSession.reorder.contact.release(self), let raw = hostSession.raw else { return }
    let now = CACurrentMediaTime()
    if hostSession.refreshReorder(now: now, inputHandle: UInt64(handleNode)) {
      exact_gesture_reorder_cancel(raw, now)
    }
  }

  func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    activeTouch == nil && grip(under: touch) != nil
  }

  // Like `pointerdown` beside `touch-action="none"`, an observer can recognize at once.
  func gestureRecognizer(
    _ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool { !other.delaysTouchesEnded }

  func gestureRecognizer(
    _ g: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool { (other.view as? UIScrollView)?.panGestureRecognizer === other }
}
