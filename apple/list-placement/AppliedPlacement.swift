/// One list generation owns its input epoch and the total it has already
/// applied in each displacement run (LLP 1172.002.001 D2, D3).
@MainActor class AppliedPlacement {
  let generation: UInt32
  private(set) var epoch: UInt32 = 0
  private(set) var sequence: UInt32 = 0
  private var run: UInt32 = 0
  private var total = 0.0
  var gesture = false

  init(_ generation: UInt32) { self.generation = generation }

  /// A placement or a gesture can be queued behind a newer edit. Freeze its
  /// identity and cumulative total now. Sample the clip at delivery.
  struct Answer {
    let generation, epoch, sequence, run: UInt32
    let applied: Double
    let cancelled: Bool
  }

  var gestureAnswer: Answer {
    Answer(generation: generation, epoch: epoch, sequence: 0, run: 0, applied: 0, cancelled: false)
  }

  /// Whether the request goes to the end. A gesture begun since keeps the
  /// rows on screen if the request says how far they moved.
  func placesEnd(_ row: ListPlacementRow) -> Bool {
    row.kind == 0 && (row.run == 0 || row.input_epoch >= epoch)
  }

  func asksRows(_ row: ListPlacementRow) -> Bool {
    !placesEnd(row) && (row.kind != 2 || gesture)
  }

  func remainder(_ row: ListPlacementRow) -> Double {
    Double(row.total) - (run == row.run ? total : 0)
  }

  func beginGesture(live: Bool = true) {
    epoch &+= 1
    gesture = live
  }

  /// Wait for core to process the final position before applying a live
  /// displacement. The edit can predate delivery by several scroll samples.
  func take(
    _ row: ListPlacementRow?, live: @autoclosure () -> Bool, leavingEnd: Bool = false,
    superseded: Bool = false
  ) -> (shift: Double, end: Bool, answer: Answer)? {
    guard let row, row.sequence > sequence else { return nil }
    let toEnd = placesEnd(row)
    let stale = toEnd && row.input_epoch < epoch
    if !stale && live() { return nil }
    let cancelled = superseded || stale || (toEnd && leavingEnd)
    sequence = row.sequence
    var shift = 0.0
    if !cancelled && row.run != 0 {
      if !toEnd { shift = remainder(row) }
      (run, total) = (row.run, Double(row.total))
    }
    let answer = Answer(
      generation: generation, epoch: epoch, sequence: sequence, run: run,
      applied: total, cancelled: cancelled)
    return (shift, !cancelled && toEnd, answer)
  }
}

/// The rows on screen before a revision. A publication can cross several steps of
/// the reader's movement, so the rows shown at delivery decide how far to move.
struct ShownRows {
  private var rows: [(id: UInt32, generation: UInt32, top: Float, visible: Bool)] = []

  mutating func clear() { rows.removeAll(keepingCapacity: true) }

  private var depth = 0
  private enum Axis { case down, right, left }
  private var axis = Axis.down

  /// Grouped lists add three levels above the row wrappers (slot, section, card).
  /// Only wrappers with children count. Spacers are empty and nested content moves with its row.
  /// The rows within a viewport of the visible ones show whether one of those left its place.
  mutating func capture(
    _ snapshot: Snapshot, _ list: UInt32, from start: Float, to end: Float, origin: Float = 0,
    inside: Bool = false, across: Bool = false, leftward: Bool = false
  ) {
    clear()
    axis = across ? (leftward ? .left : .right) : .down
    depth = inside ? 3 : 0
    let port = end - start
    func visit(_ parent: UInt32, _ y: Float, _ levels: Int) {
      for child in snapshot.children(parent) {
        guard let node = snapshot.node(child) else { continue }
        let startOfRow = y + (across ? node.x : node.y)
        let size = across ? node.width : node.height
        guard size > 0, startOfRow < end + port, startOfRow + size > start - port,
          !snapshot.children(child).isEmpty
        else { continue }
        if levels > 0 {
          visit(child, startOfRow, levels - 1)
        } else {
          let visible = startOfRow < end && startOfRow + size > start
          let edge = leftward ? startOfRow + size : startOfRow
          rows.append((child, node.generation, edge - origin, visible))
        }
      }
    }
    visit(list, 0, depth)
  }

  /// How far the reader's row moved: the first visible one that still stands between its old
  /// neighbours, so a row that a reorder takes away does not carry the reader along. Without
  /// one, the first visible row. If Core `moved` the reader, a first row that stands is a
  /// "Loading…" row with a page behind it.
  func movement(_ snapshot: Snapshot, origin: Float = 0, moved: Bool) -> Double? {
    guard rows.contains(where: \.visible) else { return nil }
    var kept = rows.compactMap { old -> (top: Float, shift: Float, visible: Bool)? in
      guard let node = snapshot.node(old.id), node.generation == old.generation else { return nil }
      let across = axis != .down
      var (top, id) = (across ? node.x : node.y, old.id)
      if axis == .left { top += node.width }
      for _ in 0..<depth {
        guard let parent = UInt32(exactly: snapshot.parent(id)), let box = snapshot.node(parent)
        else { return nil }
        top += across ? box.x : box.y
        id = parent
      }
      // Compare neighbours in key order, but move the native clip in screen coordinates.
      let shift = ((top - origin - old.top) * 64).rounded() / 64
      return (axis == .left ? -top : top, shift, old.visible)
    }
    if moved, kept.first?.shift == 0 { kept.removeFirst() }
    let shown = kept.indices.filter { kept[$0].visible }
    let settled = shown.first { i in
      (i == 0 || kept[i - 1].top < kept[i].top)
        && (i == kept.count - 1 || kept[i].top < kept[i + 1].top)
    }
    return Double((settled ?? shown.first).map { kept[$0].shift } ?? 0)
  }
}

/// Whether the row of `list` that holds a picture starts above the offset `top`.
func rowStartsAbove(
  _ snapshot: Snapshot, _ picture: UInt32, in list: UInt32, top: Float, across: Bool = false
) -> Bool {
  var id = picture
  while let node = snapshot.node(id), let parent = UInt32(exactly: snapshot.parent(id)) {
    if parent == list { return (across ? node.x : node.y) < top }
    id = parent
  }
  return false
}
