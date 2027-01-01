private func scopedPaintTint(_ snapshot: Snapshot, _ id: UInt32) -> (UInt32, UInt32)? {
  var current: UInt32? = id
  while let node = current {
    if let scope: ExactSceneColourScope = snapshot.row(node, .colourscope) {
      if scope.accent == SceneScopeAccent.rgba.rawValue { return (scope.light, scope.dark) }
      if scope.accent == SceneScopeAccent.auto.rawValue { break }
    }
    current = UInt32(exactly: snapshot.parent(node))
  }
  return nil
}

@MainActor func refreshPlatformTint(
  _ host: SessionView, _ snapshot: Snapshot, _ scopes: Set<UInt32>
) {
  guard !scopes.isEmpty else { return }
  for node in snapshot.subtree(Array(scopes)) {
    let tinted = [true, false].contains { ink in
      stringBytes { exact_snapshot_platform_paint(snapshot.raw, node, ink, $0) } == "tintColor"
    }
    if tinted || platformDetails(snapshot, node, false).contains("tintColor")
      || platformDetails(snapshot, node, true).contains("tintColor")
    {
      host.style(node)
    }
    refreshPlatformText(host, node)
  }
}
