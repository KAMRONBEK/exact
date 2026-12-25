import ObjectiveC
import UIKit

typealias ListPlacementRow = ExactSceneScrollPlacement

/// Keep UIKit's content range and mounted rows stable until the request settles.
private final class UIKitPlacement: AppliedPlacement {
  var pendingHeight: CGFloat?
  var translation: CGFloat = 0
  var incoming: UInt32 = 0
  var origin: CGFloat?
  var visible: [(id: UInt32, generation: UInt32, top: Float)] = []
  var resolved: (sequence: UInt32, shift: Double)?
  /// Core's outstanding shift before the edit, for a reader shown at the start.
  var start: Double?

  // A publication can cross several touch steps. Resolve it against the
  // displayed wrappers, retaining Core's total for the acknowledgement.
  func resolve(_ snapshot: Snapshot, _ row: ListPlacementRow?) {
    guard incoming != 0 else { return }
    defer {
      visible.removeAll(keepingCapacity: true)
      incoming = 0
      start = nil
    }
    guard let row, row.sequence == incoming else { return }
    // Core keeps a reader at the start there. Without a shift from Core
    // the rows on screen at the start are the ones it knows about.
    if let start, start == remainder(row) {
      resolved = (row.sequence, Double(translation))
      return
    }
    guard !visible.isEmpty else { return }
    var votes = [Float: Int]()
    var first: Float?
    var count = 0
    for old in visible {
      guard let node = snapshot.node(old.id), node.generation == old.generation else { continue }
      let shift = ((node.y - old.top) * 64).rounded() / 64
      first = first ?? shift
      votes[shift, default: 0] += 1
      count += 1
    }
    let shift = votes.first { $0.value > count / 2 }?.key ?? first ?? 0
    resolved = (row.sequence, Double(translation) + Double(shift))
  }

  func shift(_ row: ListPlacementRow) -> Double {
    if let resolved, resolved.sequence == row.sequence { return resolved.shift }
    return remainder(row)
  }

  var lastY: CGFloat = 0
  var moved = false
  var revealingStart = false
  var coast: (revision: UInt64, range: ClosedRange<Double>?)?
  private var shifted: [(layer: CALayer, y: CGFloat)] = []

  // Move only the mounted content. UIKit positions the scroll indicator separately.
  func shiftRows(_ scroll: UIScrollView, _ host: SessionView, by shift: CGFloat) {
    guard shift != 0, shifted.isEmpty else { return }
    #if APPEARANCE
      guard let layers = (scroll as? SceneScroll)?.sceneContentLayers() else { return }
    #else
      let layers = scroll.subviews.compactMap { view in
        host.views[UInt32(clamping: view.tag)] === view ? view.layer : nil
      }
    #endif
    translation = -shift
    // UIKit owns deceleration and bounce. Give it the end expressed in
    // gesture coordinates so the translated end has the same rubber band.
    if gesture {
      let height = pendingHeight ?? scroll.contentSize.height
      pendingHeight = height
      let limit = max(0, height - translation)
      if scroll.contentSize.height != limit { scroll.contentSize.height = limit }
    }
    for layer in layers {
      shifted.append((layer, layer.position.y))
      layer.position.y += shift
    }
  }

  /// A removal can leave the native start above the first translated row.
  func holdStart(_ scroll: UIScrollView) {
    let start = -scroll.adjustedContentInset.top - translation
    if translation < 0 && scroll.contentOffset.y < start { scroll.contentOffset.y = start }
  }

  func restoreRows() {
    translation = 0
    guard !shifted.isEmpty else { return }
    for (layer, y) in shifted { layer.position.y = y }
    shifted.removeAll(keepingCapacity: true)
  }

  func settle(_ scroll: UIScrollView) {
    restoreRows()
    guard let height = pendingHeight else { return }
    pendingHeight = nil
    scroll.contentSize.height = height
  }
}

/// The UIKit consumer of windowed lists' placement requests (LLP 1172.002.001 D2, D3),
/// session-scoped on `Snapshot` (P12). It applies a request after layout, at most
/// once per sequence of a node generation, and answers it with the offset it observed.
/// A live gesture owns the offset. It cancels earlier end requests and defers
/// anchor corrections until rest.
@MainActor private final class ListPlacementHost {
  // Kept sorted by node id so per-frame application iterates without allocating or sorting keys.
  var entries: [(id: UInt32, state: UIKitPlacement)] = []
  var resting = Set<UInt32>()

  // Both a newer revision and a successful empty take have seen the last
  // scroll report. An older revision's delayed acknowledgement has not.
  func releaseRest() -> Bool {
    guard !resting.isEmpty else { return false }
    for id in resting {
      guard let state = existingState(id) else { continue }
      state.gesture = false
      state.revealingStart = false
    }
    resting.removeAll(keepingCapacity: true)
    return true
  }

  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  private func index(_ id: UInt32) -> Int {
    var (lo, hi) = (0, entries.count)
    while lo < hi {
      let mid = (lo + hi) >> 1
      if entries[mid].id < id { lo = mid + 1 } else { hi = mid }
    }
    return lo
  }
  func existingState(_ id: UInt32) -> UIKitPlacement? {
    let i = index(id)
    return i < entries.count && entries[i].id == id ? entries[i].state : nil
  }
  func state(_ id: UInt32, _ generation: UInt32) -> UIKitPlacement {
    let i = index(id)
    let found = i < entries.count && entries[i].id == id
    if found && entries[i].state.generation == generation { return entries[i].state }
    let fresh = UIKitPlacement(generation)
    if found { entries[i].state = fresh } else { entries.insert((id, fresh), at: i) }
    return fresh
  }
  static func existing(on snapshot: Snapshot) -> ListPlacementHost? {
    objc_getAssociatedObject(snapshot, key) as? ListPlacementHost
  }
  static func on(_ snapshot: Snapshot) -> ListPlacementHost {
    if let host = existing(on: snapshot) { return host }
    let host = ListPlacementHost()
    objc_setAssociatedObject(snapshot, key, host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return host
  }
}

extension SessionView {
  func captureListRows(_ row: ListPlacementRow) {
    let id = row.node
    guard let snapshot, let scroll = views[id] as? UIScrollView,
      let node = snapshot.node(id)
    else { return }
    let state = ListPlacementHost.on(snapshot).state(id, node.generation)
    let earlier: ListPlacementRow? = snapshot.row(id, .scrollplacement)
    guard row.sequence > state.sequence, row.sequence != earlier?.sequence,
      !state.placesEnd(row)
    else { return }
    state.incoming = row.sequence
    state.origin = scroll.contentOffset.y
    state.visible.removeAll(keepingCapacity: true)
    let inset = scroll.adjustedContentInset
    let start = Float(scroll.contentOffset.y + inset.top + state.translation)
    // An answered request and a trip to the end hold no shift on screen.
    let held = earlier.flatMap {
      $0.sequence > state.sequence && !state.placesEnd($0) ? state.remainder($0) : nil
    }
    state.start = start <= 0 ? held ?? 0 : nil
    let end = start + Float(scroll.bounds.height - inset.top - inset.bottom)
    for child in snapshot.children(id) {
      guard let node = snapshot.node(child), node.height > 0,
        node.y < end, node.y + node.height > start, !snapshot.children(child).isEmpty
      else { continue }
      state.visible.append((child, node.generation, node.y))
    }
  }

  /// Track the lists whose placement rows a revision upserted or removed.
  func noteListPlacements(_ nodes: [UInt32]) {
    guard let snapshot else { return }
    var host = ListPlacementHost.existing(on: snapshot)
    _ = host?.releaseRest()
    // Acknowledging a request removes its row, but the list keeps its input epoch.
    host?.entries.removeAll { id, state in
      if state.incoming != 0 { state.resolve(snapshot, snapshot.row(id, .scrollplacement)) }
      state.restoreRows()
      return snapshot.node(id)?.generation != state.generation
    }
    for id in nodes {
      guard let _: ExactSceneScrollPlacement = snapshot.row(id, .scrollplacement),
        let node = snapshot.node(id)
      else { continue }
      let active = host ?? ListPlacementHost.on(snapshot)
      _ = active.state(id, node.generation)
      host = active
    }
  }

  // Shrinking contentSize can clamp UIKit's offset before the anchor moves.
  // Keep the native range until placement can use the reader's full travel.
  func listSize(_ scroll: UIScrollView, _ id: UInt32, _ size: CGSize) -> CGSize {
    guard let snapshot, let state = ListPlacementHost.existing(on: snapshot)?.existingState(id)
    else { return size }
    state.pendingHeight = nil
    guard size.height < scroll.contentSize.height,
      let row: ExactSceneScrollPlacement = snapshot.row(id, .scrollplacement),
      row.sequence > state.sequence, !state.placesEnd(row), state.shift(row) != 0
    else { return size }
    state.pendingHeight = size.height
    return CGSize(width: size.width, height: scroll.contentSize.height)
  }

  /// A final native tick can arrive after UIKit clears isDragging and before
  /// the gesture ends. Its report must still measure the reader's travel.
  func hasListGesture(_ id: UInt32, _ generation: UInt32) -> Bool {
    guard let snapshot, let state = ListPlacementHost.existing(on: snapshot)?.existingState(id)
    else { return false }
    return state.gesture && state.generation == generation
  }

  // Velocity projections use the full quiet interval. A slow sample may
  // request one earlier refill even if it produces no scene revision.
  func refillCoastingList(
    _ id: UInt32, _ generation: UInt32, _ offset: Double, _ lead: Double,
    query: (UnsafeMutableRawPointer, UInt32, inout Double, inout Double) -> Bool
  ) -> Bool {
    guard lead == 0, let snapshot, let session,
      let state = ListPlacementHost.existing(on: snapshot)?.existingState(id),
      state.gesture, state.generation == generation
    else { return false }
    let revision = snapshot.header.revision
    if state.coast?.revision != revision {
      var (lo, hi) = (0.0, 0.0)
      state.coast = (revision, query(session, id, &lo, &hi) ? lo...hi : nil)
    }
    guard let range = state.coast?.range, !range.contains(offset) else { return false }
    state.coast = (revision, nil)
    return true
  }

  /// A gesture begins a new input epoch for its list, which core stamps on later requests.
  func beginListGesture(_ scroll: UIScrollView) {
    let id = UInt32(clamping: scroll.tag)
    guard views[id] === scroll, let session, let snapshot, let node = snapshot.node(id) else {
      return
    }
    let host = ListPlacementHost.on(snapshot)
    host.resting.remove(id)
    let state = host.state(id, node.generation)
    state.beginGesture()
    state.lastY = scroll.contentOffset.y
    state.moved = false
    state.revealingStart = false
    answer(session, snapshot, scroll, state.gestureAnswer)
  }

  /// A status bar tap names a destination even if it interrupts deceleration.
  /// Refuse it when translated rows already show the start.
  func revealListStart(_ scroll: UIScrollView) -> Bool {
    let id = UInt32(clamping: scroll.tag)
    guard let snapshot else { return true }
    let host = ListPlacementHost.existing(on: snapshot)
    let translation = host?.existingState(id)?.translation ?? 0
    let shown = scroll.contentOffset.y + translation
    guard shown + scroll.adjustedContentInset.top > 0 else { return translation == 0 }
    beginListGesture(scroll)
    guard let state = ListPlacementHost.existing(on: snapshot)?.existingState(id) else {
      return true
    }
    // Start UIKit's animation at the displayed position. Passive requests
    // arriving during the animation cannot redirect it.
    applyListPlacements(revealing: id)
    state.revealingStart = true
    return true
  }

  // A resize can call the delegate during a drag. Only a physical step or
  // its coalesced final report can change follow intent.
  func listMovement(_ scroll: UIScrollView, _ active: Bool, _ ending: Bool) -> Bool {
    let id = UInt32(clamping: scroll.tag)
    guard let snapshot, let state = ListPlacementHost.existing(on: snapshot)?.existingState(id),
      state.gesture
    else { return active }
    let y = scroll.contentOffset.y
    let moved = (active || ending) && !reports.applying && y != state.lastY
    state.lastY = y
    state.moved = state.moved || moved
    return moved || (ending && state.moved) || reports.pending[id]?.interactive == true
  }

  func boundListDrag(_ scroll: UIScrollView) {
    let id = UInt32(clamping: scroll.tag)
    guard !reports.applying, let snapshot,
      let state = ListPlacementHost.existing(on: snapshot)?.existingState(id)
    else { return }
    // Setting the offset can reenter the delegate synchronously. The outer
    // callback owns this movement sample.
    let previous = state.lastY
    reports.applying = true
    state.holdStart(scroll)
    reports.applying = false
    state.lastY = previous
  }

  /// Deliver rest after the last report. The same scroll view can start another drag
  /// or be recycled before the queued callback runs.
  func resumeListPlacements(_ scroll: UIScrollView) {
    let id = UInt32(clamping: scroll.tag)
    guard let snapshot, let host = ListPlacementHost.existing(on: snapshot),
      let state = host.existingState(id)
    else { return }
    let epoch = state.epoch
    DispatchQueue.main.async { [weak self, weak scroll, weak snapshot] in
      guard let self, let scroll, let snapshot else { return }
      @MainActor func atRest() -> Bool {
        self.snapshot === snapshot && self.views[id] === scroll && host.existingState(id) === state
          && state.epoch == epoch && snapshot.node(id)?.generation == state.generation
          && !scroll.isDragging && !scroll.isDecelerating
      }
      // The last report can retire a correction or replace the scroll view.
      if let report = self.reports.pending[id], atRest() {
        self.flushReports(finishedOnly: !report.interactive)
      }
      guard atRest(), let session = self.session, host.resting.insert(id).inserted else { return }
      if state.gesture { self.answer(session, snapshot, scroll, state.gestureAnswer) }
      self.take()
    }
  }

  /// An empty take only has work if a gesture was waiting for its last report.
  func applyListPlacements(
    staging: Bool = false, afterEmptyTake: Bool = false, revealing: UInt32? = nil
  ) {
    guard let session, let snapshot, let host = ListPlacementHost.existing(on: snapshot),
      !host.entries.isEmpty
    else { return }
    if afterEmptyTake && !host.releaseRest() { return }
    var answered = false
    for (id, state) in host.entries {
      guard let scroll = views[id] as? UIScrollView,
        let node = snapshot.node(id), state.generation == node.generation
      else { continue }
      let row: ListPlacementRow? = snapshot.row(id, .scrollplacement)
      if let revealing, revealing != id { continue }
      if staging, let row {
        // Layout may already have paid part of the shift through document padding.
        if let origin = state.origin, state.resolved?.sequence == row.sequence {
          state.resolved?.shift -= Double(scroll.contentOffset.y - origin)
        }
        state.origin = nil
        if state.revealingStart { continue }
        if row.sequence > state.sequence && !state.placesEnd(row) {
          state.shiftRows(scroll, self, by: -CGFloat(state.shift(row)))
          // A still finger reports no step that could bound the drag.
          if state.gesture {
            let step = scroll.contentOffset.y - state.lastY
            state.holdStart(scroll)
            state.lastY = scroll.contentOffset.y - step
          }
        }
        continue
      }
      // A resting touch has no drag-end callback to retry a deferred request.
      guard
        let placed = state.take(
          row,
          live: revealing == nil && !state.revealingStart
            && (state.gesture || scroll.isDragging
              || scroll.isDecelerating || host.resting.contains(id)),
          leavingEnd: revealing != nil, superseded: state.revealingStart)
      else {
        if row == nil { state.settle(scroll) }
        continue
      }
      let shift = state.resolved.flatMap { $0.sequence == placed.answer.sequence ? $0.shift : nil }
      let requested = scroll.contentOffset.y + CGFloat(shift ?? placed.shift)
      // UIKit can call the delegate synchronously while resizing or moving the port.
      let applying = reports.applying
      reports.applying = true
      defer { reports.applying = applying }
      state.settle(scroll)
      if !placed.answer.cancelled {
        let inset = scroll.adjustedContentInset
        let end = max(-inset.top, scroll.contentSize.height - scroll.bounds.height + inset.bottom)
        let y = placed.end ? end : min(end, max(-inset.top, requested))
        if y != scroll.contentOffset.y {
          scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: y), animated: false)
        }
      }
      answer(session, snapshot, scroll, placed.answer)
      answered = true
    }
    if answered {
      DispatchQueue.main.async { [weak self, weak snapshot] in
        guard let self, let snapshot, self.snapshot === snapshot else { return }
        self.take()
      }
    }
  }

  private func answer(
    _ session: UnsafeMutableRawPointer, _ snapshot: Snapshot, _ scroll: UIScrollView,
    _ reply: AppliedPlacement.Answer
  ) {
    let h = snapshot.header
    var target = ExactSceneTarget(
      revision: h.revision, node: UInt32(clamping: scroll.tag), generation: reply.generation)
    // The offset a report of this position carries, so its echo is recognised.
    let axis = mainAxis(scroll)
    let offset = max(0, min(axis.maximum, axis.offset))
    if !exact_session_placed(
      session, h.session, h.generation, &target, reply.sequence, reply.epoch, reply.run,
      reply.applied, offset, reply.cancelled)
    {
      refuse(sessionError())
    }
  }
}
