import AppKit

struct SchemeReading: Equatable {
  var dark: Bool?
  /// Whether VoiceOver runs, in an app that asks for it.
  var reader: Bool?
}

struct SchemeObservation {
  var observation: NSKeyValueObservation?
  var readerObservation: NSKeyValueObservation?
  var reading = SchemeReading()
}

extension WindowSample {
  @MainActor func send(
    _ session: UnsafeMutableRawPointer, _ width: Float, _ height: Float, _ font: Float,
    _ insets: ExactSafeAreaInsets, _ frames: UnsafePointer<ExactWindowFrames>?
  ) -> Int32 {
    reportWindowInsets(
      session, width, height, font, insets, content != nil, edges(content), screen != nil,
      edges(screen), frames, scheme.dark != nil, scheme.dark ?? false,
      scheme.reader != nil, scheme.reader ?? false)
  }
}

extension WindowSource {
  // An application override hides the system value until it is cleared.
  // Exact's own overrides apply only to windows and their descendants.
  func followSystem(_ view: SessionView) {
    if readsScreenReader { followReader(view) }
    if let macLaunchAppearance {
      scheme.reading.dark = macLaunchAppearance.name == .darkAqua
      return
    }
    scheme.observation = NSApp.observe(\.effectiveAppearance, options: .initial) {
      [weak self, weak view] app, _ in
      MainActor.assumeIsolated {
        guard app.appearance == nil, let self else { return }
        let next = app.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        guard self.scheme.reading.dark != next else { return }
        self.scheme.reading.dark = next
        view?.needsLayout = true
      }
    }
  }

  private func followReader(_ view: SessionView) {
    scheme.reading.reader = NSWorkspace.shared.isVoiceOverEnabled
    // AppKit does not say which thread delivers this change.
    scheme.readerObservation = NSWorkspace.shared.observe(\.isVoiceOverEnabled) {
      [weak self, weak view] _, _ in
      Task { @MainActor in
        let next = NSWorkspace.shared.isVoiceOverEnabled
        guard let self, self.scheme.reading.reader != next else { return }
        self.scheme.reading.reader = next
        view?.needsLayout = true
      }
    }
  }
}
