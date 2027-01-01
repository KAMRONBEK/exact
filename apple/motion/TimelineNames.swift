import Foundation

struct TimelineBinding {
  let timeline: MotionTimeline
  let specs: [MotionAnimSpec]
}

@MainActor func timelineResolver(
  _ rows: [UInt32: TimelineBinding], _ snapshot: Snapshot, _ session: SessionView
)
  -> (UInt32, UInt32) -> (source: UInt32, view: ViewTimeline?)?
{
  func scopes(_ id: UInt32, _ name: UInt32) -> Bool {
    guard let scope = rows[id]?.timeline.scope else { return false }
    return scope.first == 0 || scope.contains(name)
  }
  // A name exported by two descendants is inactive. A nested scope
  // shields its own sources from an outer scope with the same name.
  var exported: [UInt32: [UInt32: [UInt32]]] = [:]
  func export(_ id: UInt32, _ name: UInt32) {
    guard name != 0 else { return }
    var parent = snapshot.parent(id)
    while let node = UInt32(exactly: parent) {
      if scopes(node, name) {
        exported[node, default: [:]][name, default: []].append(id)
        break
      }
      parent = snapshot.parent(node)
    }
  }
  for (id, row) in rows {
    export(id, row.timeline.source)
    if let view = row.timeline.view, view.name != row.timeline.source {
      export(id, view.name)
    }
  }
  func resolve(_ id: UInt32, _ name: UInt32) -> UInt32? {
    var cursor = Int64(id)
    while let node = UInt32(exactly: cursor) {
      if rows[node]?.timeline.source == name || rows[node]?.timeline.view?.name == name {
        return node
      }
      if scopes(node, name) {
        guard let ids = exported[node]?[name], ids.count == 1 else { return nil }
        return ids[0]
      }
      cursor = snapshot.parent(node)
    }
    return nil
  }
  return { id, name in
    let resolved = resolve(id, name)
    let subject = resolved ?? id
    let timeline = rows[subject]?.timeline
    let named = timeline?.view?.name == name && timeline?.source != name
    let view: ViewTimeline? = .init(name, subject, named ? timeline?.view : nil, session, snapshot)
    guard let source = view?.source ?? (named ? nil : resolved) else { return nil }
    return (source, view)
  }
}

extension MotionTimeline {
  func dragProgress(_ points: Double, knee: @autoclosure () -> Double) -> Double? {
    guard percentMask == 0 || percentMask == Self.kneeMask else { return nil }
    let at = percentMask == Self.kneeMask ? knee() : points
    let (a, b) = (Double(start), Double(end))
    // A descending range runs forwards as the drag moves left or up.
    return a == b ? (at < a ? -1 : 1) : (at - a) / (b - a)
  }
}

/// A named scroller has one offset but each animation selects its own interval.
struct ScrollProgress {
  private let at, extent: Double

  init(_ visible: CGRect, _ content: CGSize, _ source: MotionTimeline?, _ leftward: Bool) {
    let horizontal = source?.horizontal == true
    extent = horizontal ? content.width - visible.width : content.height - visible.height
    let offset = horizontal ? (leftward ? extent - visible.minX : visible.minX) : visible.minY
    at = min(max(0, offset), extent)
  }

  func progress(_ timeline: MotionTimeline) -> Double? {
    guard extent > 0 else { return nil }
    let a = Double(timeline.start) * (timeline.percentMask & 1 == 0 ? 1 : extent / 100)
    let b = Double(timeline.end) * (timeline.percentMask & 2 == 0 ? 1 : extent / 100)
    return b > a ? (at - a) / (b - a) : (at < a ? -1 : 1)
  }
}
