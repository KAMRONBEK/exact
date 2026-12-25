// A shaped paragraph that starts above the clip keeps its first visible line
// at the same height when the list rewraps it (LLP 1252).
extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let host = sessionView else { fatalError("missing window") }
    precondition(macCoreOffMain == expectsWorker, "wrong delivery path")
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func wait(_ message: @autoclosure () -> String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while true {
        window.layoutIfNeeded()
        if ready() { return }
        if Date() >= deadline { fatalError(message()) }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    // The step appears after Core has processed the preceding scroll reports.
    var step = 0
    func settle() {
      host.flushMacScrollReports()
      step += 1
      precondition(host.performAccessiblePress(find("advance")!))
      wait("no step") { find("step").flatMap { host.snapshot?.text($0) } == "Step \(step)" }
    }
    wait("missing list") { find("list").flatMap { host.views[$0] } != nil }
    guard let id = find("list"), let list = host.views[id] as? SceneScrollView else {
      fatalError("missing list")
    }
    // The paragraph has its full height only once it is mounted.
    for offset: CGFloat in [430, 550] {
      wait("no range") { list.mainAxis().maximum >= offset }
      guard scriptAppScroll(host, id, Double(offset)), scriptAppScrollSettle(host, id) else {
        fatalError("cannot scroll the list")
      }
      wait("missing paragraph") { find("shaped") != nil && list.mainAxis().offset == offset }
      wait("list settlement") { !list.isLiveScrolling }
      settle()
    }
    let label = host.views[find("shaped")!] as! MacGlyphTextView
    func lines() -> [(top: CGFloat, source: Range<Int>)] {
      label.decodedLines.map { line in
        let start = line.runs.flatMap(\.sourceStarts).min()!
        let end = line.runs.flatMap(\.sourceEnds).max()!
        return (label.convert(CGPoint(x: 0, y: line.originY), to: list).y, start..<end)
      }
    }
    // Seven lines are above the clip. The label ends left of the centre, so the reader
    // takes the end of the first visible line.
    for width: CGFloat in [180, 320] {
      let before = lines()
      let first = before.first { $0.top + 20 > 0 }!
      precondition(host.performAccessiblePress(find("side")!))
      wait("resized list") { list.frame.width == width }
      settle()
      let after = lines()
      guard after.count != before.count,
        after.contains(where: {
          abs($0.top - first.top) <= 1 && $0.source.overlaps(first.source)
        })
      else { fatalError("line \(first) moved: \(after)") }
    }
  }
}
