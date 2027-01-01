func withPlatformPaint(_ nodes: [UInt32], _ revision: Revision) -> [UInt32] {
  var ids = nodes
  withUnsafeMutablePointer(to: &ids) { list in
    exact_revision_platform_paint(revision.raw, list) { context, id in
      context!.assumingMemoryBound(to: [UInt32].self).pointee.append(id)
    }
  }
  return ids
}

@MainActor func platformPair(
  _ host: SessionView, _ snapshot: Snapshot, _ node: UInt32, _ ink: Bool
) -> (UInt32, UInt32)? {
  let name = platformPaintName(snapshot, node, ink)
  guard !name.isEmpty else { return nil }
  return resolvedPaint(host, snapshot, node, name)
}

func platformPaintName(_ snapshot: Snapshot, _ node: UInt32, _ ink: Bool) -> String {
  stringBytes { exact_snapshot_platform_paint(snapshot.raw, node, ink, $0) }
}

// A shaped run has the bytes of a leaf. Its background can belong to a wrapper.
@MainActor func platformWordBackground(
  _ host: SessionView, _ snapshot: Snapshot, _ child: UInt32, in paragraph: UInt32
) -> (UInt32, UInt32)? {
  var node = child
  while node != paragraph {
    if let paint: ExactScenePaint = snapshot.row(node, .paint) {
      let name = platformPaintName(snapshot, node, false)
      if !name.isEmpty {
        return resolvedPaint(host, snapshot, node, name)
          ?? (paint.background_light, paint.background_dark)
      }
      if (paint.background_light | paint.background_dark) & 255 != 0 { return nil }
    }
    guard let parent = UInt32(exactly: snapshot.parent(node)) else { break }
    node = parent
  }
  return nil
}

private func paintRGBA(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat) -> UInt32 {
  func byte(_ c: CGFloat) -> UInt32 { UInt32((min(max(c, 0), 1) * 255).rounded()) }
  return byte(r) << 24 | byte(g) << 16 | byte(b) << 8 | byte(a)
}

// Resolve before comparing the title and subtitle or looking up a cached face.
@MainActor func platformCaption(
  _ host: SessionView, _ snapshot: Snapshot, _ ink: ExactSceneTextColour?
) -> ExactSceneTextColour? {
  guard var ink, let pair = platformPair(host, snapshot, ink.node, true) else { return ink }
  (ink.light, ink.dark) = pair
  return ink
}
