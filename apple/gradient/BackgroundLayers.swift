import QuartzCore

// A radial bottom layer, and the layers above it as its sublayers (LLP 1066).
@MainActor func paintLayers(
  _ bottom: CAGradientLayer, _ row: ExactSceneLinearGradient, dark: Bool
) {
  bottom.type = row.radial & 1 == 0 ? .axial : .radial
  let room = MemoryLayout.size(ofValue: row.above) / MemoryLayout<ExactSceneGradientLayer>.stride
  let count = min(Int(row.above_count), room)
  while let layers = bottom.sublayers, layers.count > count {
    layers[count].removeFromSuperlayer()
  }
  while bottom.sublayers?.count ?? 0 < count { bottom.addSublayer(CAGradientLayer()) }
  eachLayer(above: bottom, row) { index, layer, source in
    layer.type = row.radial >> (index + 1) & 1 == 0 ? .axial : .radial
    layer.paint(dark ? source.dark : source.light)
  }
}

/// Every layer fills the box and clips to its corners. A mask on the bottom one clips the rest.
@MainActor func placeLayers(_ bottom: CAGradientLayer, _ row: ExactSceneLinearGradient) {
  eachLayer(above: bottom, row) { _, layer, source in
    layer.frame = bottom.bounds
    layer.aim(source.start_x, source.start_y, source.end_x, source.end_y)
    layer.contentsScale = bottom.contentsScale
    layer.cornerRadius = bottom.cornerRadius
    layer.maskedCorners = bottom.maskedCorners
    layer.cornerCurve = bottom.cornerCurve
  }
}

private func eachLayer(
  above bottom: CAGradientLayer, _ row: ExactSceneLinearGradient,
  _ body: (Int, CAGradientLayer, ExactSceneGradientLayer) -> Void
) {
  withUnsafeBytes(of: row.above) { bytes in
    let above = bytes.bindMemory(to: ExactSceneGradientLayer.self)
    for case (let index, let layer as CAGradientLayer) in (bottom.sublayers ?? []).enumerated()
    where index < above.count {
      body(index, layer, above[index])
    }
  }
}
