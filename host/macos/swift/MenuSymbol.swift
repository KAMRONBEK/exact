func macMenuSymbol(_ name: String) -> NSImage? {
  macTemplateIcon(name, 18)
    ?? symbolNamed(name) { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }?
    .copy() as? NSImage
}

func macRowSymbol(_ snapshot: Snapshot, _ id: UInt32) -> (NSImage?, String) {
  for child in snapshot.children(id) where !snapshot.displayNone(child) {
    guard let source: ExactSceneImageSource = snapshot.row(child, .imagesource) else { continue }
    let name = snapshot.sideText(child, .imagesource)
    let image: NSImage?
    if source.kind == 2 {
      image = macMenuSymbol(name)
      image?.isTemplate = true
    } else if source.kind == 1, let cg = menuPicture(snapshot, name, pixels: 36) {
      let scale = 18 / CGFloat(max(cg.width, cg.height))
      image = NSImage(
        cgImage: cg,
        size: NSSize(width: CGFloat(cg.width) * scale, height: CGFloat(cg.height) * scale))
    } else {
      continue
    }
    let label: ExactSceneLabel? = snapshot.row(child, .label)
    let alt = label == nil || snapshot.hiddenByAuthor(child) ? "" : snapshot.name(child)
    return (image, alt.trimmingCharacters(in: .whitespacesAndNewlines))
  }
  return (nil, "")
}
