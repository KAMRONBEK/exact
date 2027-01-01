extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    startIfNeeded()
    let host = sessionView!
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func wait(_ message: @autoclosure () -> String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() || !macEditsSettled(host) {
        if Date() >= deadline { fatalError("\(message()) \(host.sessionError())") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String) {
      wait(name) { id(name) != nil }
      precondition(host.performAccessiblePress(id(name)!))
    }
    func check(_ offset: CGFloat, _ key: Int) {
      var got = "no card"
      wait("card \(key) at \(offset), got \(got), ids \(host.testIds)") {
        guard let list = id("shelf").flatMap({ host.views[$0] }) as? SceneScrollView,
          let card = id("card-\(key)").flatMap({ host.views[$0] })
        else { return false }
        let clip = list.contentView
        let x = clip.bounds.maxX - clip.documentRect.maxX
        let frame = card.convert(card.bounds, to: clip)
        got = "\(x), clip \(clip.bounds), card \(frame), visible \(card.visibleRect)"
        return x == offset && frame.maxX == clip.bounds.maxX
          && !card.visibleRect.isEmpty
      }
      precondition(host.testIds.values.filter { $0.hasPrefix("card-") }.count < 20)
    }
    check(0, 0)
    press("jump")
    check(-79800, 700)
    press("insert")
    check(-79914, 700)
    press("wider")
    check(-114964, 700)
    press("step")
    check(-115128, 701)
    press("open")
    press("return")
    check(-115128, 701)
  }
}
