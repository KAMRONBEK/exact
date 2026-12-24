extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    defer { window.orderOut(nil) }
    func view(_ name: String) -> NSView {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        let view = host.views[id]
      else { fatalError("missing \(name)") }
      return view
    }
    func places(_ title: String) -> [CGFloat] {
      window.layoutIfNeeded()
      return ["plain", "computed", "measured"].flatMap { id in
        precondition(view(id).accessibilityLabel() == title, "\(id) is not \(title)")
        return [view(id).frame.width, view("after-\(id)").frame.minX]
      }
    }
    func press(_ name: String) { precondition(view(name).accessibilityPerformPress()) }
    let reveal = places("Reveal character")
    press("plain")
    let hide = places("Hide")
    print("SizingTitles \(reveal) \(hide)")
    precondition(hide[0] < reveal[0] - 20 && hide[1] < reveal[1] - 20)
    precondition(hide[2...] == reveal[2...] && reveal[2] == reveal[0])
    press("translate")
    let masquer = places("Masquer")
    press("plain")
    let afficher = places("Afficher le caractère")
    precondition(masquer[2...3] == afficher[2...3] && afficher[2] > reveal[2])
  }
}
