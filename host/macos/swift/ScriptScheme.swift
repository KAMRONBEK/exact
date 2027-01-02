import AppKit

/// The `scheme` step of a script stands for the system's setting, which the page can read.
@MainActor func scriptScheme(_ view: SessionView, _ scheme: UInt32) -> UInt32 {
  guard readsColorScheme else { return scheme }
  let system = macSchemeAppearance(scheme) ?? macLaunchAppearance ?? NSApp.effectiveAppearance
  view.viewport.source?.scheme.reading.dark =
    system.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
  view.needsLayout = true
  return scheme
}
