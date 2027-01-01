@MainActor final class MacTimelines {
  fileprivate var rows: [UInt32: TimelineBinding] = [:]
  fileprivate var drags = MacDragTargets()
  fileprivate var scrolls = MacScrollTargets()

  func remove(_ id: UInt32) {
    rows[id] = nil
    drags.remove(id)
    scrolls.remove(id)
  }

  func update(_ id: UInt32, _ timeline: MotionTimeline?, _ specs: [MotionAnimSpec]) -> Bool {
    rows[id] = timeline.map { TimelineBinding(timeline: $0, specs: specs) }
    return (timeline?.consumer ?? 0) != 0
  }

  func drives(_ id: UInt32) -> Bool { (rows[id]?.timeline.consumer ?? 0) != 0 }

  func sync(_ host: SessionView, _ scene: Snapshot) {
    drags.reset()
    scrolls.reset()
    guard !rows.isEmpty else { return }
    let resolve = timelineResolver(rows, scene, host)
    for (id, row) in rows where row.timeline.consumer != 0 {
      if let (source, view) = resolve(id, row.timeline.consumer) {
        if view == nil, rows[source]?.timeline.drag == true, drags.bind(id, source) { continue }
        if scrolls.bind(id, source, view, host) { continue }
      }
      host.fades.seek(id, nil, host)
    }
    scrolls.sample(host)
  }
}

extension MacFades {
  fileprivate func seek(
    _ id: UInt32, _ progress: Double?, _ host: SessionView, byFinger: Bool = false
  ) {
    guard var state = states[id], let layer = state.layer else { return }
    defer { move(id, host) }
    guard let progress else {
      if state.clocks.isEmpty { return }
      state.clear(keepingReturn: true)
      states[id]?.clocks = []
      return
    }
    if state.basis.reduced && !byFinger {
      if !state.clocks.isEmpty { return }
      state.clocks = state.enter.map { _ in (0, nil) }
    } else {
      if state.clocks.count == state.enter.count,
        state.enter.indices.allSatisfy({
          state.clocks[$0].pause == state.enter[$0].timelineTime(progress)
        })
      {
        return
      }
      // Held tracks leave the layer's placement and opacity available as
      // the resting values for implicit stops and for the next revision.
      state.clocks = state.enter.map { (0, $0.timelineTime(progress)) }
    }
    state.clear(keepingReturn: true)
    states[id] = state
    play(
      state.enter, layer, state.basis, 0, fill: state.fill, clocks: state.clocks,
      channels: state.channels)
  }
}
