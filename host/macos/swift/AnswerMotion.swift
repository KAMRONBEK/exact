@MainActor func motionCommand(_ host: SessionView, _ kind: UInt32, _ id: UInt32) {
  let results = MotionResults.of(host)
  if kind == 112 {
    results.ticket = id
    return
  }
  let owner = host.snapshot?.header.session
  let generation = host.snapshot?.node(id)?.generation
  host.views[id]?.layer?.displayIfNeeded()
  results.follow(id) { [weak host] ticket, finished in
    guard let host, !host.retired, let session = host.session else { return true }
    guard let scene = host.snapshot, let root = scene.order.first, let node = scene.node(root)
    else { return false }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: root, generation: node.generation)
    guard scene.header.session == owner else { return true }
    let current = finished && scene.node(id)?.generation == generation
    guard
      postAppNativeEventWithRequest(
        session, target, SceneNativeEvent.revealend.rawValue, UInt64(ticket),
        current ? "finished" : "cancelled", scene)
    else { return false }
    host.take()
    return true
  }
}

@MainActor func watchEntry(
  _ host: SessionView, _ id: UInt32, _ animation: CAAnimation?, _ track: String,
  _ reattaching: Bool
) {
  watchMotion(host, id, animation, track, reattaching)
}

@MainActor func macExitResult(_ host: SessionView, _ id: UInt32) -> (Bool) -> Void {
  let finish = MotionResults.of(host).group(id).start()
  return { completed in DispatchQueue.main.async { finish(completed) } }
}
