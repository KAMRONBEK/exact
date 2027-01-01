func platformDetails(_ scene: Snapshot, _ id: UInt32, _ lines: Bool) -> String {
  stringBytes { exact_snapshot_detail_platform_paint(scene.raw, id, lines, $0) }
}

@MainActor func platformLines(
  _ host: SessionView, _ scene: Snapshot, _ id: UInt32
) -> [(UInt32, UInt32)?] {
  let names = platformDetails(scene, id, true)
  if names.isEmpty { return [] }
  return names.split(separator: "\0", omittingEmptySubsequences: false).map {
    $0.isEmpty ? nil : resolvedPaint(host, scene, id, String($0))
  }
}
