@MainActor func configureGradient(
  _ host: SessionView, _ view: AnyObject, _ scene: Snapshot, _ id: UInt32
) {
  NativeGradient.configure(view, scene, id) { row in
    resolveGradient(host, scene, id, &row)
  }
}

@MainActor func resolveGradient(
  _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ row: inout ExactSceneLinearGradient
) {
  let details = platformDetails(scene, id, false)
  guard !details.isEmpty else { return }
  let layers = details.split(separator: "\n", omittingEmptySubsequences: false)
  @MainActor func resolve(
    _ index: Int, _ light: inout ExactSceneGradientRamp, _ dark: inout ExactSceneGradientRamp
  ) {
    guard index < layers.count, !layers[index].isEmpty else { return }
    let fields = layers[index].split(separator: "\0", omittingEmptySubsequences: false)
    guard fields.count >= 4 else { return }
    let colours = fields.dropFirst(2).map {
      $0.isEmpty ? nil : resolvedPaint(host, scene, id, String($0))
    }
    func mix(_ ramp: inout ExactSceneGradientRamp, _ night: Bool) {
      let count = Int(ramp.count)
      guard count == 1 || count == colours.count else { return }
      withUnsafeMutableBytes(of: &ramp.stops) { bytes in
        let stops = bytes.bindMemory(to: ExactSceneGradientStop.self)
        for i in 0..<min(count, stops.count) {
          // A zero-area gradient collapses to its last colour.
          if let pair = colours[count == 1 ? colours.count - 1 : i] {
            stops[i].rgba = night ? pair.1 : pair.0
          }
        }
      }
      exact_apple_mix_gradient(&ramp, String(fields[night ? 1 : 0]))
    }
    mix(&light, false)
    mix(&dark, true)
  }
  resolve(0, &row.light, &row.dark)
  resolveAbove(&row, resolve)
}

@MainActor private func resolveAbove<T>(
  _: inout T,
  _: @MainActor (Int, inout ExactSceneGradientRamp, inout ExactSceneGradientRamp) -> Void
) {}
