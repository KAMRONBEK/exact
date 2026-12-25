import AppKit

// Two 40-point rows arrive during a drag. The rows on screen stay where they are, and
// the clip that AppKit is moving keeps its own origin until rest.
MainActor.assumeIsolated {
  for atEdit: CGFloat in [0, 100, 200, 201] {
    let host = SessionView()
    let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
    let clip = list.contentView
    list.host = host
    host.views[8] = list
    host.rowCount = 200
    list.updateExtent(CGSize(width: 320, height: 8000))
    clip.scroll(to: CGPoint(x: 0, y: 100))
    host.flushMacScrollReports()
    NotificationCenter.default.post(
      name: NSScrollView.willStartLiveScrollNotification, object: list)
    clip.scroll(to: CGPoint(x: 0, y: atEdit))
    host.flushMacScrollReports()
    host.placed.removeAll()
    host.reportModes.removeAll()
    host.anchorShift = 80
    host.rowCount += 2
    list.updateExtent(CGSize(width: 320, height: 8080))
    precondition(clip.bounds.minY == atEdit, "an edit moved a clip in a gesture")
    precondition(list.mainAxis().offset == atEdit + 80)
    host.flushMacScrollReports()
    precondition(
      host.placed.count == 1 && host.placed[0].sequence == host.sequence
        && host.placed[0].offset == atEdit + 80 && !host.placed[0].cancelled)
    // Core hears a step that no report carried before the answer that follows it.
    let first = atEdit == 100 ? ["placed", "report 8"] : ["report 8", "placed", "report 8"]
    precondition(
      host.wire.suffix(first.count).map { $0.hasPrefix("placed") ? "placed" : $0 } == first)
    precondition(host.reportModes == (atEdit == 100 ? [false] : [true, true]))
    precondition(host.changes.suffix(2).first == atEdit)
    host.reportModes.removeAll()
    // The drag goes on from the clip's origin, past the old start of the content.
    clip.scroll(to: CGPoint(x: 0, y: atEdit - 30))
    precondition(list.mainAxis().offset == atEdit + 50)
    NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
    host.flushMacScrollReports()
    precondition(list.mainAxis().offset == atEdit + 50, "rest moved the rows on screen")
    precondition(clip.bounds.minY == atEdit + 50 && list.flippedDoc.frame.minY == 0)
    precondition(host.changes.last == atEdit + 50 && host.reportModes == [true])
    precondition(host.placed.filter { $0.sequence != 0 }.count == 1)
  }
}

// The worker can take the reader's step and refuse the answer behind it. The next
// attempt sends the answer alone.
MainActor.assumeIsolated {
  let host = SessionView()
  let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
  list.host = host
  host.views[8] = list
  host.rowCount = 200
  list.updateExtent(CGSize(width: 320, height: 8000))
  NotificationCenter.default.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
  host.flushMacScrollReports()
  list.contentView.scroll(to: CGPoint(x: 0, y: 100))
  host.anchorShift = 80
  host.rowCount += 2
  list.updateExtent(CGSize(width: 320, height: 8080))
  host.wire.removeAll()
  host.placedFull = true
  flushAppScrollReports(host)
  precondition(host.wire == ["report 8"])
  host.placedFull = false
  flushAppScrollReports(host)
  precondition(host.wire == ["report 8", "placed \(host.sequence)", "report 8"])
}

// An end waits for rest while a drag holds the start of the list. The next edit puts 80
// points of rows above. The reader keeps the rows on screen if core moved them there,
// and the start if core kept the start.
MainActor.assumeIsolated {
  for (total, rest) in [(Float(80), CGFloat(80)), (0, 0)] {
    let host = SessionView()
    let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
    list.host = host
    host.views[8] = list
    host.rowCount = 200
    let snapshot = host.snapshot!
    func edit(_ kind: UInt32, _ total: Float, above: CGFloat) {
      let row = ExactSceneScrollPlacement(
        node: 8, sequence: host.sequence + 1, input_epoch: 1, kind: kind, run: 1, total: total)
      host.sequence += 1
      list.captureRows(for: row)
      snapshot.placements[8] = (snapshot.generation, row)
      if above > 0 { snapshot.childIds[8] = [12, 10] }
      snapshot.frames[12] = CGRect(x: 0, y: 0, width: 320, height: above)
      snapshot.frames[10] = CGRect(x: 0, y: above, width: 320, height: 40)
      list.updateExtent(CGSize(width: 320, height: 8000 + above))
    }
    (snapshot.childIds[8], snapshot.childIds[10]) = ([10], [11])
    snapshot.frames[10] = CGRect(x: 0, y: 0, width: 320, height: 40)
    list.updateExtent(CGSize(width: 320, height: 8000))
    NotificationCenter.default.post(
      name: NSScrollView.willStartLiveScrollNotification, object: list)
    edit(0, 80, above: 0)
    precondition(list.mainAxis().offset == 0, "an end moved a live clip")
    edit(1, total, above: 80)
    precondition(list.mainAxis().offset == rest, "the start rested at \(list.mainAxis().offset)")
    NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
    precondition(list.mainAxis().offset == rest)
  }
}

// The scene's placement requests are the only writer of a list's keyed displacement
// and of the end a list opens at or follows (LLP 1172.002.001). Each request is
// applied at most once per sequence of a node generation and answered with the
// offset a report of that position carries.
MainActor.assumeIsolated {
  let host = SessionView()
  let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
  list.host = host
  host.views[8] = list
  host.endSlack = 1
  let center = NotificationCenter.default
  var epoch: UInt32 = 0
  func update(_ rows: Int) {
    host.rowCount = rows
    list.updateExtent(CGSize(width: 320, height: CGFloat(rows * 20)))
  }
  func move(_ offset: CGFloat) { list.contentView.scrollToPosition(CGPoint(x: 0, y: offset)) }
  func offset() -> Double { list.mainAxis().offset }
  func answers() -> [MacPlaced] {
    host.flushMacScrollReports()
    defer { host.placed.removeAll() }
    return host.placed
  }
  func answer(_ sequence: UInt32, run: UInt32 = 0, applied: Double = 0, cancelled: Bool = false)
    -> MacPlaced
  {
    MacPlaced(
      node: 8, sequence: sequence, epoch: epoch, run: run, applied: applied, offset: offset(),
      cancelled: cancelled)
  }
  // A movement outside a gesture is the reader's. Its epoch begins before its report
  // and ends after it.
  func reported() -> Bool {
    host.wire.removeAll()
    epoch += 1
    return answers() == [answer(0), answer(0)]
      && host.wire == ["placed 0", "report 8", "placed 0"]
  }
  func moveAway(_ to: CGFloat) {
    move(to)
    precondition(reported(), "a movement sent \(host.wire)")
  }

  // A chat opens at its end once core has measured it, including its first fill.
  update(0)
  update(14)
  precondition(offset() == 0, "a following list moved to its end without a request")
  host.publish(8, kind: 0)
  update(14)
  precondition(offset() == 80, "the measured end was not applied")
  precondition(answers() == [answer(host.sequence)], "the end was not answered once")
  // An idle reveal that changes whether appends follow must reach Core
  // even when the destination is inside the quiet interval.
  for y: CGFloat in [40, 80] {
    list.revealPosition(CGPoint(x: 0, y: y))
    precondition(reported() && host.changes.last == y, "lost reveal at \(y)")
  }
  moveAway(40)
  update(14)
  precondition(offset() == 40, "an answered end was applied again")
  precondition(answers().isEmpty)
  // Several movements before their report share one epoch.
  move(30)
  move(20)
  precondition(reported(), "each movement sent its own notice")

  // An unrelated revision can land between a wheel step and its report.
  host.changes.removeAll()
  move(10)
  host.snapshot?.header.revision += 1
  precondition(reported())
  precondition(host.changes == [10], "a revision dropped the wheel report")
  moveAway(5)

  // At the end, a full worker can take the notice but refuse the report.
  host.full = true
  move(80)
  epoch += 1
  precondition(answers() == [answer(0)], "a movement ended before its report")
  host.full = false
  flushAppScrollReports(host)
  precondition(answers() == [answer(0)])
  precondition(host.changes == [10, 5, 80], "the worker lost the wheel step at the end")
  moveAway(20)

  // Appends follow only on request: the host keeps no second end writer.
  moveAway(80)
  update(16)
  precondition(offset() == 80, "an append followed the end without a request")
  host.publish(8, kind: 0, epoch: epoch)
  update(16)
  precondition(offset() == 120, "an append lost the requested end")
  _ = answers()

  // AppKit can move the clip at mouse-up without a drag. Only movement
  // along a held scrollbar cancels the end requested during an append.
  let window = NSWindow(
    contentRect: list.frame, styleMask: [.titled], backing: .buffered, defer: false)
  for drag in [false, true] {
    let saved = list.verticalScroller
    if drag { list.verticalScroller = HeldScroller(frame: NSMakeRect(0, 0, 12, 200)) }
    knobEvent(.leftMouseDown, in: window)
    center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
    epoch += 1
    _ = answers()
    knobEvent(.leftMouseDragged, in: window)
    host.publish(8, kind: 0, epoch: epoch)
    update(drag ? 18 : 17)
    precondition(offset() == (drag ? 140 : 120))
    knobEvent(.leftMouseUp, in: window, at: CGPoint(x: 0, y: drag ? 10 : 0))
    move(80)
    center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
    precondition(offset() == (drag ? 80 : 140), "wrong appended end on release, drag=\(drag)")
    precondition(answers().contains(answer(host.sequence, cancelled: drag)))
    if drag { list.verticalScroller = saved }
  }

  // A run's totals of 20 then 35 move the reader 35 points, whichever snapshots arrive.
  update(20)
  moveAway(100)
  host.anchorShift = 20
  host.anchorShift = 35
  update(20)
  precondition(offset() == 135, "a skipped snapshot lost part of the run")
  precondition(answers() == [answer(host.sequence, run: 1, applied: 35)])
  host.anchorShift = 50
  update(20)
  precondition(offset() == 150, "the applied total was not subtracted")
  _ = answers()

  // A gesture begins an input epoch. A displacement applies during it.
  center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
  epoch += 1
  precondition(answers() == [answer(0)], "the gesture did not report its epoch")
  host.anchorShift = 70
  update(20)
  precondition(offset() == 170, "a displacement waited for rest")
  precondition(answers() == [answer(host.sequence, run: 1, applied: 70)])
  move(140)
  center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
  precondition(offset() == 140, "rest applied the displacement again")
  precondition(answers() == [answer(0)], "rest must end the epoch")

  // An end published before the gesture began is cancelled, not deferred.
  center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
  _ = answers()
  host.publish(8, kind: 0, epoch: epoch)
  epoch += 1
  update(20)
  precondition(offset() == 140, "a stale end moved a live clip")
  precondition(answers() == [answer(host.sequence, run: 1, applied: 70, cancelled: true)])
  // One published during the gesture waits for rest.
  host.publish(8, kind: 0, epoch: epoch)
  update(20)
  precondition(offset() == 140, "an end moved a live clip")
  center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
  precondition(offset() == 200, "rest lost the requested end")
  _ = answers()

  // An aligned reveal supersedes a live end, including when its target is visible.
  var reveal = MacReveal()
  host.snapshot?.parents[11] = 8
  host.snapshot?.frames[11] = NSMakeRect(0, 220, 320, 40)
  for (align, expected) in [(UInt32(15), 160.0), (14, 60.0), (12, 200.0)] {
    moveAway(160)
    center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
    epoch += 1
    _ = answers()
    host.publish(8, kind: 0, epoch: epoch)
    update(20)
    reveal.apply(host, 11, align)
    precondition(offset() == expected)
    let reply = answer(host.sequence, run: 1, applied: 70, cancelled: expected != 200)
    precondition(answers() == [reply], "only a reveal away from the end cancels it")
    center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
    precondition(offset() == expected, "rest reclaimed a superseded end")
    _ = answers()
    if expected != 200 { moveAway(200) }
  }

  update(40)
  // A full worker queue keeps a gesture's notices. The list's reports wait behind
  // them, so its rest report cannot reach core before the epoch it belongs to.
  host.placedFull = true
  host.changes.removeAll()
  center.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
  move(200)
  move(300)
  center.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
  precondition(
    host.placed.isEmpty && host.changes.isEmpty,
    "a report overtook its epoch notice: \(host.changes)")
  host.placedFull = false
  host.wire.removeAll()
  // The worker's wake after a drain sends all three in the order they happened.
  flushAppScrollReports(host)
  precondition(
    host.wire == ["placed 0", "report 8", "placed 0"], "a drain sent \(host.wire)")
  precondition(host.changes == [300], "the deferred report carried \(host.changes)")
  host.placed.removeAll()

  // A replacement starts a new generation: an earlier run is not replayed.
  host.snapshot?.generation += 1
  update(40)
  precondition(offset() == 300, "a replacement inherited the old run")
  host.anchorShift = 90
  update(40)
  precondition(offset() == 320, "a new generation lost its first displacement")
  _ = answers()

  // Recycling the view retires answers it still owed.
  host.anchorShift = 120
  update(40)
  list.resetForRecycle(oldId: 8, newId: 9, host: host)
  host.views.removeValue(forKey: 8)
  host.views[9] = list
  precondition(answers().isEmpty, "a recycled view answered for its old node")
}

private final class PressedScroller: NSScroller {
  var part = NSScroller.Part.incrementPage
  override var hitPart: NSScroller.Part { part }
}

// AppKit moves the list in several ways besides a trackpad gesture. Each is the reader's,
// rows that arrive in the middle stay out of its way, and the list comes to rest. The
// cases post what AppKit posts, since its animations need an unlocked screen.
MainActor.assumeIsolated {
  enum Movement: CaseIterable { case page, pageAtEnd, trough, knob, wheel, accessibility }
  for movement in Movement.allCases {
    let host = SessionView()
    let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
    let clip = list.contentView
    list.host = host
    host.views[8] = list
    host.rowCount = 200
    list.updateExtent(CGSize(width: 320, height: 8000))
    clip.scroll(to: CGPoint(x: 0, y: 1000))
    host.flushMacScrollReports()
    host.placed.removeAll()
    host.reportModes.removeAll()
    func post(_ name: Notification.Name) {
      NotificationCenter.default.post(name: name, object: list)
    }
    func step(_ y: CGFloat) {
      clip.scroll(to: CGPoint(x: 0, y: y))
      if movement != .accessibility { post(NSScrollView.didLiveScrollNotification) }
    }
    // AppKit announces each of these, a press beside the knob while the button is down.
    let window = NSWindow(
      contentRect: list.frame, styleMask: [.titled], backing: .buffered, defer: false)
    let scroller = PressedScroller(frame: NSMakeRect(0, 0, 12, 200))
    if movement == .trough {
      list.verticalScroller = scroller
      knobEvent(.leftMouseDown, in: window)
    }
    if [.page, .pageAtEnd, .trough, .knob].contains(movement) {
      post(NSScrollView.willStartLiveScrollNotification)
    }
    scroller.part = .noPart
    let turn = MacLineWheel(list)
    if movement == .wheel {
      wheelLine(list, -2.5)
      precondition(clip.bounds.minY == 1100)
      list.lineWheel = turn
      _ = turn.retarget(CGPoint(x: 0, y: 90), at: 1, late: 0)
      turn.advance(to: 1.03)
    } else if movement != .pageAtEnd {
      step(1100)
    }
    let live = movement != .accessibility
    precondition(list.isLiveScrolling == live, "\(movement)")
    let shown = clip.scrollPosition.y
    host.anchorShift = 80
    host.rowCount += 2
    list.updateExtent(CGSize(width: 320, height: 8080))
    precondition(clip.scrollPosition.y == shown + 80, "\(movement) moved the rows")
    precondition(clip.bounds.minY == (live ? shown : shown + 80), "\(movement) lost its clip")
    if movement == .trough { knobEvent(.leftMouseUp, in: window) }
    if [.page, .trough, .knob].contains(movement) { step(1190) }
    turn.advance(to: 2)
    if movement == .knob { post(NSScrollView.didEndLiveScrollNotification) }
    let deadline = Date().addingTimeInterval(10)
    while list.isLiveScrolling && Date() < deadline {
      _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
    }
    let rest: CGFloat
    switch movement {
    case .page, .trough, .knob, .wheel: rest = 1270
    case .accessibility: rest = 1180
    case .pageAtEnd: rest = 1080
    }
    precondition(!list.isLiveScrolling, "\(movement) did not come to rest")
    precondition(list.flippedDoc.frame.minY == 0)
    precondition(clip.bounds.minY == rest, "\(movement) rested at \(clip.bounds.minY)")
    host.flushMacScrollReports()
    let moved = movement != .pageAtEnd
    precondition(host.reportModes.contains(true) == moved, "\(movement) lost its cause")
    precondition(!moved || host.changes.last == rest)
    precondition(host.placed.filter { $0.sequence != 0 }.count == 1)
    let last = host.placed.last { $0.sequence == 0 }
    precondition(last?.epoch == list.placement?.epoch, "\(movement) left its epoch open")
  }
}

// A label among rows that arrived during a drag waits outside the prepared area. It draws
// when the reader jumps back to it after rest.
MainActor.assumeIsolated {
  let host = SessionView()
  let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
  list.host = host
  host.views[8] = list
  host.rowCount = 200
  list.updateExtent(CGSize(width: 320, height: 8000))
  list.contentView.scroll(to: CGPoint(x: 0, y: 1000))
  host.flushMacScrollReports()
  NotificationCenter.default.post(name: NSScrollView.willStartLiveScrollNotification, object: list)
  host.anchorShift = 1600
  host.rowCount += 40
  list.updateExtent(CGSize(width: 320, height: 9600))
  let label = NSTextField(labelWithString: "Row 26")
  label.frame = NSMakeRect(0, 1040, 320, 20)
  list.flippedDoc.addSubview(label)
  label.needsDisplay = false
  precondition(deferMacScrollText(label))
  NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: list)
  precondition(list.contentView.bounds.minY == 2600 && list.deferredDisplays != nil)
  list.contentView.scroll(to: CGPoint(x: 0, y: 1000))
  precondition(list.deferredDisplays == nil, "a label stayed blank after a jump back")
}

// Rows measured again for a new width are not a movement of the reader.
MainActor.assumeIsolated {
  let host = SessionView()
  let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, 320, 200))
  list.host = host
  host.views[8] = list
  host.rowCount = 200
  list.updateExtent(CGSize(width: 320, height: 8000))
  list.contentView.scroll(to: CGPoint(x: 0, y: 4000))
  host.flushMacScrollReports()
  host.placed.removeAll()
  host.reportModes.removeAll()
  for (width, height): (CGFloat, CGFloat) in [(280, 8800), (240, 3000)] {
    let pane = CGSize(width: width, height: 200)
    list.updateExtent(CGSize(width: width, height: height), paneSize: pane) {
      list.setFrameSize(pane)
    }
    host.flushMacScrollReports()
  }
  precondition(list.mainAxis().offset == 2800 && host.changes.last == 2800)
  precondition(!host.reportModes.contains(true), "Core heard a resize as a movement")
  precondition(host.placed.isEmpty)
}

// A taller pane temporarily takes 220 points of the inspector's travel.
// An end replaces the held position. A prepend shifts it by the same amount as the rows.
MainActor.assumeIsolated {
  enum Change: CaseIterable { case prepend, end, endOnResize, wheel, pending, key, prependOnResize }
  for width: CGFloat in [240, 320] {
    var offsets: [Double] = []
    for change in Change.allCases {
      let host = SessionView()
      host.snapshot?.entries = [InspectorEntry()]
      let list = SceneScrollView(nodeId: 8, frame: NSMakeRect(0, 0, width, 200))
      list.host = host
      host.views[8] = list
      host.rowCount = 30
      func resize(_ width: CGFloat, _ height: CGFloat) {
        let pane = CGSize(width: width, height: height)
        let bottom: CGFloat = change == .prependOnResize && height == 500 ? 10 : 0
        let document = CGSize(width: width, height: CGFloat(host.rowCount * 20) + bottom)
        list.updateExtent(document, paneSize: pane) { list.setFrameSize(pane) }
        // A named inspector list gets its final range with the navigation insets.
        list.setNavigationInsets(
          primary: true, creditLimit: NSEdgeInsets(),
          padding: NSEdgeInsets(top: 0, left: 0, bottom: bottom, right: 0),
          readsInset: change == .prependOnResize)
      }
      resize(width, 200)
      list.contentView.scrollToPosition(CGPoint(x: 0, y: 320))
      if change != .pending { host.flushMacScrollReports() }
      if change == .prependOnResize {
        host.rowCount += 1
        host.anchorShift = 20
      }
      resize(240, 500)
      let limit: Double = change == .prependOnResize ? 130 : 100
      precondition(list.mainAxis().offset == limit, "inspector did not clamp \(list.mainAxis())")
      switch change {
      case .end, .endOnResize:
        host.publish(8, kind: 0)
        resize(240, change == .end ? 500 : 420)
        if change == .endOnResize {
          precondition(list.mainAxis().offset == 180, "the end did not follow the new range")
        }
      case .prependOnResize: break
      case .prepend:
        host.rowCount += 1
        host.anchorShift = 20
      case .wheel, .pending, .key:
        // Leave the clamp and return without live-scroll notifications.
        for y: CGFloat in [60, 100] {
          let point = CGPoint(x: 0, y: y)
          if change == .key {
            list.revealPosition(point)
          } else {
            list.contentView.scrollToPosition(point)
          }
          if change != .pending { host.flushMacScrollReports() }
          precondition(list.mainAxis().offset == y)
        }
      }
      resize(width, 200)
      host.flushMacScrollReports()
      offsets.append(list.mainAxis().offset)
      if [.prepend, .prependOnResize, .end, .endOnResize].contains(change) {
        precondition(host.placed.last?.sequence == host.sequence)
      }
    }
    precondition(
      offsets == [340, 100, 180, 100, 100, 100, 340],
      "inspector offsets from width \(width): \(offsets)"
    )
  }
}

// A worker can publish between a relative scroll and the run loop's flush.
MainActor.assumeIsolated {
  let host = SessionView()
  let strip = SceneScrollView(nodeId: 5, frame: NSMakeRect(0, 0, 240, 60))
  strip.host = host
  host.views[5] = strip
  strip.updateExtent(CGSize(width: 720, height: 60))
  strip.revealPosition(CGPoint(x: 368, y: 0))
  host.flushMacScrollReports()
  host.changes.removeAll()
  strip.revealPosition(CGPoint(x: 480, y: 0))
  strip.revealPosition(CGPoint(x: 432, y: 0))
  host.snapshot?.header.revision += 1
  host.flushMacScrollReports()
  precondition(host.changes == [432], "a revision dropped the current strip position")

  strip.revealPosition(CGPoint(x: 400, y: 0))
  let jump = host.scrollReports.pending[5]
  strip.revealPosition(CGPoint(x: 380, y: 0))
  host.scrollReports.pending[5] = jump
  host.snapshot?.header.revision += 1
  host.flushMacScrollReports()
  precondition(host.changes == [432], "a superseded jump sent a scroll event")

  strip.revealPosition(CGPoint(x: 320, y: 0))
  host.scrollReports.pending[5]?.completed = true
  host.snapshot?.header.revision += 1
  host.full = true
  host.flushMacScrollReports()
  host.full = false
  precondition(flushAppScrollReports(host))
  precondition(
    host.changes == [432, 320] && host.ends.isEmpty, "retry must send only the position")
}
