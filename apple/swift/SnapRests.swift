import CoreGraphics

/// A scroller that rests at a stop stays there when its size or content changes (CSS Scroll
/// Snap 1, section 6.3).
@MainActor struct SnapRests {
  private var areas: [UInt32: (generation: UInt32?, x: Int?, y: Int?)] = [:]

  /// Reads the scrollers before `revision` applies.
  init(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {
    guard revision.header.whole == 0, !snapshot.snapAreas.owner.isEmpty else { return }
    func capture(_ id: UInt32) {
      guard areas[id] == nil, let port: ExactSceneSnapPort = snapshot.row(id, .snapport),
        let rest = snapRest(host, snapshot, id)
      else { return }
      func area(_ vertical: Bool) -> Int? {
        snapshot.snapAreas.resting(
          id, port, vertical, at: rest.at, range: rest.range, visible: rest.visible)
      }
      let placed = rest.placedVertical(snapshot, id)
      areas[id] = (
        snapshot.node(id)?.generation, placed == false ? nil : area(false),
        placed == true ? nil : area(true)
      )
    }
    for row in revision.nodes { capture(row.node) }
    for row in revision.snapports { capture(row.node) }
    // An unchanged stop at the end can come within reach as the document grows.
    for row in revision.scroll_extents { capture(row.node) }
    for row in revision.snapareas { capture(row.owner) }
    for removal in revision.removals
    where removal.table == SceneTable.snaparea.rawValue || removal.table == SceneTable.node.rawValue
    {
      if let id = snapshot.snapAreas.owner[UInt32(truncatingIfNeeded: removal.key)] { capture(id) }
    }
  }

  /// These views show another visit, which starts at its own start.
  mutating func restart(_ renewed: [UInt32]) {
    for id in renewed { areas[id] = nil }
  }

  func restore(_ host: SessionView, _ snapshot: Snapshot) {
    for (id, area) in areas {
      guard area.generation == snapshot.node(id)?.generation,
        let port: ExactSceneSnapPort = snapshot.row(id, .snapport),
        let rest = snapRest(host, snapshot, id)
      else { continue }
      // The first placement request can arrive in this revision.
      let placed = rest.placedVertical(snapshot, id)
      func place(_ vertical: Bool, _ node: Int?) -> CGFloat {
        guard let node, vertical != placed else { return vertical ? rest.at.y : rest.at.x }
        return snapshot.snapAreas.offset(
          id, port, vertical, resting: node, near: rest.at, range: rest.range,
          visible: rest.visible)
      }
      let offset = CGPoint(x: place(false, area.x), y: place(true, area.y))
      // A host rounds an offset to pixels.
      if max(abs(offset.x - rest.at.x), abs(offset.y - rest.at.y)) > 0.5 {
        moveSnap(host, id, to: offset)
      }
    }
  }
}

extension SnapRest {
  @MainActor fileprivate func placedVertical(_ snapshot: Snapshot, _ id: UInt32) -> Bool? {
    guard placesRows else { return nil }
    let extent: ExactSceneScrollExtent? = snapshot.row(id, .scrollextent)
    return extent?.report_axis != 1
  }
}

/// A relative scroll has a direction and a destination (CSS Scroll Snap 1, section 6.1).
@MainActor func snapRelativeScroll(
  _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ point: CGPoint
) -> CGPoint {
  guard let port: ExactSceneSnapPort = snapshot.row(id, .snapport),
    let rest = snapRest(host, snapshot, id, liveOffset: true)
  else { return point }
  func direction(_ delta: CGFloat) -> CGFloat { delta == 0 ? 0 : delta > 0 ? 1 : -1 }
  let way = CGPoint(x: direction(point.x - rest.at.x), y: direction(point.y - rest.at.y))
  let stop = snapshot.snapAreas.target(
    id, port, point, range: rest.range, visible: rest.visible, dragOrigin: rest.at, flick: way)
  return CGPoint(x: way.x == 0 ? point.x : stop.x, y: way.y == 0 ? point.y : stop.y)
}
