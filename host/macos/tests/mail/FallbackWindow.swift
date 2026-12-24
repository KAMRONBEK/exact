extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    window.layoutIfNeeded()
    func frame(_ name: String) -> NSRect {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        let label = host.views[id] as? MacGlyphTextView
      else { fatalError("missing \(name)") }
      return label.convert(label.bounds, to: host)
    }
    let latin = frame("latin")
    let mixed = frame("mixed")
    let fallback = frame("fallback")
    precondition(
      latin.height == 18 && mixed.height == 18 && fallback.height == 18,
      "line boxes \(latin), \(mixed), \(fallback)")
    precondition(frame("latin-end").minY == frame("fallback-end").minY)
  }
}
