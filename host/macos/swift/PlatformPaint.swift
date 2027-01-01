@MainActor func resolvedPaint(
  _ host: SessionView, _ snapshot: Snapshot, _ node: UInt32, _ name: String
) -> (UInt32, UInt32)? {
  guard let colour = backdropColour(name) else { return nil }
  let drawing = macViewAppearance(host.views[node] ?? host)
  let raised =
    drawing.name == .accessibilityHighContrastAqua
    || drawing.name == .accessibilityHighContrastDarkAqua
  func rgba(_ dark: Bool) -> UInt32? {
    let family: NSAppearance.Name =
      raised
      ? (dark ? .accessibilityHighContrastDarkAqua : .accessibilityHighContrastAqua)
      : (dark ? .darkAqua : .aqua)
    let appearance = macAppearanceIsDark(drawing) == dark ? drawing : NSAppearance(named: family)!
    var result: UInt32?
    appearance.performAsCurrentDrawingAppearance {
      if let c = colour.usingColorSpace(.sRGB) {
        result = paintRGBA(c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent)
      }
    }
    return result
  }
  guard let light = rgba(false), let dark = rgba(true) else { return nil }
  return (light, dark)
}

@MainActor func platformFill(
  _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ paint: ExactScenePaint?
) -> ExactScenePaint? {
  guard var paint, let pair = platformPair(host, scene, id, false) else { return paint }
  (paint.background_light, paint.background_dark) = pair
  return paint
}

@MainActor func refreshPlatformFill(
  _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ box: SceneBoxView
) {
  if NativeGradient.current(box) != nil { configureGradient(host, box, scene, id) }
  guard var paint = box.paint, let pair = platformPair(host, scene, id, false) else { return }
  (paint.background_light, paint.background_dark) = pair
  box.paint = paint
}

@MainActor func observePlatformPaint(_ host: SessionView) {
  NotificationCenter.default.addObserver(
    host, selector: #selector(SessionView.systemPaintChanged),
    name: NSColor.systemColorsDidChangeNotification, object: nil)
}

extension SessionView {
  @objc fileprivate func systemPaintChanged() {
    if !retired { refreshAllAppearances() }
  }
}

// A button keeps its title in the cell. Invalidating just the box leaves that title in place.
@MainActor func needsCaptionRefresh(_ box: SceneBoxView, _ snapshot: Snapshot) -> Bool {
  guard let face = (box as? SceneControlView)?.face else { return false }
  if let title = face.titleInk, !platformPaintName(snapshot, title.node, true).isEmpty {
    return true
  }
  // In a column the subtitle can be the only line with a named colour.
  guard face.faceSpec.imagePlacement == 3 || face.faceSpec.imagePlacement == 4 else { return false }
  return snapshot.subtree(snapshot.children(box.nodeId)).contains {
    !platformPaintName(snapshot, $0, true).isEmpty
  }
}
