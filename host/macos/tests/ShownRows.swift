@MainActor func checkHeldExtent() {
  let host = SessionView()
  host.rowCount = 100
  let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
  list.setScrollerStyle(overlay: true, launch: nil)
  list.host = host
  host.views[8] = list
  list.updateExtent(CGSize(width: 320, height: 4000))
  list.beginScrollGesture()
  host.enqueueMacScroll(list, allowQuiet: false, interactive: true)
  precondition(host.scrollReports.pending[8]?.maximum == 3800)
  list.updateExtent(CGSize(width: 320, height: 4040))
  precondition(host.scrollReports.pending[8]?.maximum == 3840, "queued the old range")
  updateAppScrollExtent(list, .zero, extentDirty: false)
  precondition(host.scrollReports.pending[8]?.maximum == 3840, "lost the deferred resize")
  precondition(list.flippedDoc.frame.height == 4000)
  let maximum = list.mainAxis().maximum
  precondition(maximum == 3840, "reported the old maximum \(maximum) during a gesture")
  list.isLiveScrolling = false
  precondition(list.flippedDoc.frame.height == 4040 && list.mainAxis().maximum == maximum)
}

// One AppKit scroll view under the publications and gesture steps of a replay.
@MainActor func replay() {
  let id: UInt32 = 8
  var host = SessionView()
  var list = SceneScrollView(nodeId: id)
  var rows: [UInt32: NSView] = [:]
  let center = NotificationCenter.default
  while let line = readLine() {
    let parts = line.split(separator: "|", omittingEmptySubsequences: false)
    let word = parts[0].split(separator: " ")
    func number(_ i: Int) -> CGFloat { CGFloat(Double(word[i])!) }
    if word[0] == "open" {
      host = SessionView()
      host.replaying = true
      list = SceneScrollView(nodeId: id, frame: NSMakeRect(0, 0, 320, number(1)))
      // The rows fill the list. A legacy track would take part of its width.
      list.setScrollerStyle(overlay: true, launch: nil)
      list.host = host
      host.views[id] = list
      rows.removeAll()
    }
    let snapshot = host.snapshot!
    // Core's scene, then the list, then its rows, as a revision places them.
    func place(_ port: CGFloat, _ extent: CGFloat) {
      let fields = parts[1].split(separator: " ")
      host.rowCount = Int(fields[0])!
      host.endSlack = Double(fields[1])!
      for row in rows.keys { snapshot.generations[row] = 0 }
      // A spacer stands for the rows above the mounted ones.
      snapshot.childIds[id] = [9]
      snapshot.frames[9] = CGRect(x: 0, y: 0, width: 320, height: Double(fields[4]) ?? 0)
      for i in stride(from: 2, to: fields.count, by: 4) {
        let row = UInt32(fields[i])!
        snapshot.childIds[id]!.append(row)
        snapshot.childIds[row] = [row + 1_000_000]
        snapshot.generations[row] = UInt32(fields[i + 1])!
        snapshot.frames[row] = CGRect(
          x: 0, y: Double(fields[i + 2])!, width: 320, height: Double(fields[i + 3])!)
      }
      let pane = CGSize(width: 320, height: port)
      list.updateExtent(CGSize(width: 320, height: extent), paneSize: pane) {
        list.setFrameSize(pane)
      }
      let children = snapshot.children(id).dropFirst()
      for (row, view) in rows where !children.contains(row) {
        view.removeFromSuperview()
        rows[row] = nil
      }
      for row in children {
        let view = rows[row] ?? NSView()
        view.frame = snapshot.frames[row]!
        if rows[row] == nil { list.flippedDoc.addSubview(view) }
        rows[row] = view
      }
    }
    switch word[0] {
    case "open":
      place(number(1), number(2))
      list.contentView.scrollToPosition(CGPoint(x: 0, y: number(3)))
      host.enqueueMacScroll(list, allowQuiet: false, interactive: false)
    case "scene":
      snapshot.header.revision += 1
      let row =
        word.count == 3
        ? nil
        : ExactSceneScrollPlacement(
          node: id, sequence: UInt32(word[3])!, input_epoch: UInt32(word[5])!,
          kind: UInt32(word[4])!, run: UInt32(word[6])!, total: Float(word[7])!)
      if let row, row.run != 0 { list.captureRows(for: row) }
      snapshot.placements[id] = row.map { (snapshot.generation, $0) }
      place(number(1), number(2))
    case "begin":
      center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
    case "move":
      // AppKit stops a movement at the edges of the document.
      let step = list.contentView.bounds.offsetBy(dx: 0, dy: number(1))
      list.contentView.scroll(to: list.contentView.constrainBoundsRect(step).origin)
    case "flush", "range":
      host.enqueueMacScroll(list, allowQuiet: false, interactive: word[0] == "flush")
    case "lift":
      center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
    case "queue":
      _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
    case "empty": break
    default: fatalError(line)
    }
    // The run loop sends reports before the next event, unless movements coalesce.
    if word[0] != "move" { host.flushMacScrollReports() }
    let clip = list.contentView
    let shown = rows.map { row, view in
      snapshot.frames[row]!.minY - view.convert(view.bounds, to: clip).minY + clip.bounds.minY
    }
    precondition(shown.allSatisfy { abs($0 - shown[0]) < 0.001 }, "rows disagree on \(line)")
    print("frame", clip.bounds.minY, shown[0])
    fflush(nil)
  }
}
MainActor.assumeIsolated {
  checkHeldExtent()
  replay()
}
