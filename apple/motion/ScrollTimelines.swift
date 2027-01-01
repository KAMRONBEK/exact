import UIKit

// Resolve names when the mounted tree changes. A scroll callback visits only
// the consumers of that scroller, including siblings reached through a scope.
@MainActor final class ScrollTimelines: NSObject {
  private var rows: [UInt32: TimelineBinding] = [:]
  private var targets: [UInt32: [(node: UInt32, view: ViewTimeline?)]] = [:]
  private weak var session: SessionView?
  private let delegated = NSHashTable<UIScrollView>.weakObjects()

  func update(_ id: UInt32, _ timeline: MotionTimeline?, _ enter: [MotionAnimSpec]) -> Bool {
    rows[id] = timeline.map { TimelineBinding(timeline: $0, specs: enter) }
    return (timeline?.consumer ?? 0) != 0
  }

  func drives(_ id: UInt32) -> Bool { (rows[id]?.timeline.consumer ?? 0) != 0 }

  func remove(_ id: UInt32) {
    rows.removeValue(forKey: id)
    targets.removeValue(forKey: id)
  }

  func detach() {
    NotificationCenter.default.removeObserver(self)
    rows.removeAll()
    targets.removeAll()
    releaseDelegates()
    session = nil
  }

  private func releaseDelegates() {
    for scroll in delegated.allObjects {
      let id = UInt32(clamping: scroll.tag)
      if targets[id] != nil && session?.views[id] === scroll { continue }
      if scroll.delegate === session && !endRevealActive(scroll) { scroll.delegate = nil }
      delegated.remove(scroll)
    }
  }

  @objc private func preferenceChanged(_ note: Notification) {
    session?.refreshMotionAppearance()
  }

  func sync(_ host: MotionHost, _ session: SessionView) {
    guard !rows.isEmpty else {
      if self.session != nil { detach() }
      return
    }
    guard let snapshot = session.snapshot else { return }
    if self.session == nil {
      self.session = session
      NotificationCenter.default.addObserver(
        self, selector: #selector(preferenceChanged(_:)),
        name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
    }
    let resolve = timelineResolver(rows, snapshot, session)
    targets.removeAll(keepingCapacity: true)
    withoutMotionActions {
      for (id, row) in rows where row.timeline.consumer != 0 {
        guard let (source, view) = resolve(id, row.timeline.consumer) else {
          host.seek(id, specs: row.specs, progress: nil, on: session)
          continue
        }
        if view == nil && rows[source]?.timeline.drag == true {
          targets[source, default: []].append((id, view))
          continue
        }
        guard let scroll = session.views[source] as? UIScrollView else {
          host.seek(id, specs: row.specs, progress: nil, on: session)
          continue
        }
        if scroll.delegate == nil {
          scroll.delegate = session
          delegated.add(scroll)
        }
        targets[source, default: []].append((id, view))
      }
      releaseDelegates()
      for id in targets.keys {
        if rows[id]?.timeline.drag == true {
          follow(id, gestureDragOffset(session, id), host, session)
        }
        if let scroll = session.views[id] as? UIScrollView {
          seek(id, scroll, host, session)
        }
      }
    }
  }

  /// `offset` is the translation on screen, during the drag and as the release settles.
  func follow(_ id: UInt32, _ offset: CGPoint, _ host: MotionHost, _ session: SessionView) {
    guard let source = rows[id]?.timeline, source.drag, let consumers = targets[id] else { return }
    let at = Double(source.horizontal ? offset.x : offset.y)
    for (node, view) in consumers where view == nil {
      guard let row = rows[node] else { continue }
      host.seek(
        node, specs: row.specs,
        progress: row.timeline.dragProgress(at, knee: swipePercent(session, id, at)),
        byFinger: true,
        on: session)
    }
  }

  func seek(_ id: UInt32, _ scroll: UIScrollView, _ host: MotionHost, _ session: SessionView) {
    guard session.views[id] === scroll, let consumers = targets[id] else { return }
    let visible = scroll.bounds.inset(by: scroll.adjustedContentInset)
    let content = scroll.contentSize
    let named = ScrollProgress(visible, content, rows[id]?.timeline, scrollsLeft(session, id))
    for (node, view) in consumers {
      guard let row = rows[node] else { continue }
      let t = row.timeline
      if let view {
        host.seek(node, specs: row.specs, progress: view.progress(visible, content, t), on: session)
        continue
      }
      guard rows[id]?.timeline.drag != true else { continue }
      host.seek(node, specs: row.specs, progress: named.progress(t), on: session)
    }
  }
}

private func endRevealActive(_: some UIScrollView) -> Bool { false }

@MainActor func scrollTimelineMotionHook(
  _ session: SessionView, _ id: UInt32, _ scroll: UIScrollView
) {
  guard let host = MotionHost.attached(to: session) else { return }
  withoutMotionActions { host.timelines.seek(id, scroll, host, session) }
}
