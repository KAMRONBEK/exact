extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func find(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func verify(_ zoom: CGFloat) {
      let scale = window.backingScaleFactor * zoom
      // SwiftUI's texts are 16 and 13 points high, whatever the display.
      let distances: CGFloat =
        switch scale {
        case 1: 4.742 + 2 + 6.731
        case 2: 4.742 + 1.5 + 6.231
        case 4: 4.492 + 1.25 + 5.981
        default: fatalError("no distances at scale \(scale)")
        }
      let deadline = Date().addingTimeInterval(5)
      while true {
        let apart = host.snapshot.map {
          $0.node(find("button"))!.frame.minY - $0.node(find("image"))!.frame.maxY
        }
        if host.textScale == scale, let apart, abs(apart - (distances + 16 + 13)) < 0.1 { return }
        if Date() > deadline {
          let frames = ["image", "title", "caption", "button"].map {
            host.snapshot?.node(find($0))?.frame
          }
          fatalError("scale \(host.textScale) of \(scale): \(frames)")
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    verify(1)
    precondition(host.performAccessiblePress(find("button")))
    verify(2)
  }
}
