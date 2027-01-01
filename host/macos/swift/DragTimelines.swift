struct MacDragTargets {
  var targets: [UInt32: [UInt32]] = [:]

  mutating func reset() { targets.removeAll(keepingCapacity: true) }
  mutating func remove(_ id: UInt32) { targets[id] = nil }
  mutating func bind(_ id: UInt32, _ source: UInt32) -> Bool {
    targets[source, default: []].append(id)
    return true
  }
}

extension MacTimelines {
  func refresh(_ host: SessionView) {
    guard let scene = host.snapshot else { return }
    for source in drags.targets.keys {
      let gesture: ExactSceneGesture? = scene.row(source, .gesture)
      let x = gesture.map { CGFloat($0.tx) + host.swiped(.zero, source, scene).origin.x }
      follow(source, x ?? 0, host)
    }
  }

  func follow(_ source: UInt32, _ x: CGFloat, _ host: SessionView) {
    guard let consumers = drags.targets[source] else { return }
    for id in consumers {
      let progress = rows[id]?.timeline.dragProgress(
        Double(x),
        knee: exact_gesture_swipe_percent(host.pointerInput.raw, UInt64(source), Double(x)))
      host.fades.seek(id, progress, host, byFinger: true)
    }
  }
}

@MainActor func refreshMacSwipes(_ host: SessionView) {
  host.fades.timelines.refresh(host)
}

@MainActor func followMacSwipe(_ host: SessionView, _ id: UInt32, _ x: CGFloat) {
  host.fades.timelines.follow(id, x, host)
}
