@MainActor func resolvedPaint(
  _ host: SessionView, _ snapshot: Snapshot, _ node: UInt32, _ name: String
) -> (UInt32, UInt32)? {
  let owner = host.views[node] ?? host.placement(node)?.0 ?? host
  let colour: UIColor
  if name == "tintColor" {
    if let tint = scopedPaintTint(snapshot, node) { return tint }
    // UIKit can expose a clear window tint while its descendants use the system tint.
    colour = owner.tintColor ?? host.tintColor ?? .systemBlue
  } else if let system = backdropColour(name) {
    colour = system
  } else {
    return nil
  }
  func rgba(_ style: UIUserInterfaceStyle) -> UInt32? {
    let traits = UITraitCollection(traitsFrom: [
      owner.traitCollection, UITraitCollection(userInterfaceStyle: style),
    ])
    let resolved = colour.resolvedColor(with: traits)
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
      let c = resolved.cgColor.converted(to: space, intent: .defaultIntent, options: nil)?
        .components,
      c.count == 4
    else { return nil }
    return paintRGBA(c[0], c[1], c[2], c[3])
  }
  guard let light = rgba(.light), let dark = rgba(.dark) else { return nil }
  return (light, dark)
}

private func scopedPaintTint<T>(_: T, _: UInt32) -> (UInt32, UInt32)? { nil }

@MainActor func pillFill(_ color: UIColor, _ label: UILabel) -> CGColor {
  color.resolvedColor(with: label.traitCollection).cgColor
}

@MainActor func applyPlatformFill(
  _ host: SessionView, _ snapshot: Snapshot?, _ id: UInt32, _ paint: inout ExactScenePaint
) {
  if let snapshot, let pair = platformPair(host, snapshot, id, false) {
    (paint.background_light, paint.background_dark) = pair
  }
}

extension SessionView {
  override func tintColorDidChange() {
    super.tintColorDidChange()
    needsAppearanceRefresh = true
    setNeedsLayout()
  }
}

// Paragraphs store the ink of their runs in the attributed text or glyph ranges.
@MainActor func refreshPlatformText(_ host: SessionView, _ id: UInt32) {
  guard let view = host.views[id], let scene = host.snapshot else { return }
  func hasLines(_ node: UInt32) -> Bool {
    !platformDetails(scene, node, true).isEmpty
  }
  if let label = view as? UILabel ?? controlLabel(view) {
    if label !== view, let ink: ExactSceneTextColour = scene.row(id, .textcolour) {
      label.textColor = host.labelInk(ink)
    }
    if paragraphOwner(host, id) || (hasLines(id) && !unchangedLines(host, id, label)) {
      host.applyLabel(label, id)
    }
  } else if view is UIButton {
    // A button can take its title from a text child.
    if scene.subtree([id]).contains(where: {
      hasLines($0) || !platformPaintName(scene, $0, true).isEmpty
    }) {
      host.controlFace(id)
    }
  } else {
    host.glyphTextFace(id)
  }
}

@inline(__always) private func unchangedLines<T>(_: T, _: UInt32, _: UILabel) -> Bool { true }
@MainActor private func controlLabel(_: some UIView) -> UILabel? { nil }
@inline(__always) private func paragraphOwner<T>(_: T, _: UInt32) -> Bool { false }
