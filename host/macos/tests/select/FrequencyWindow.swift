extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, !window.isVisible, let host = sessionView, host.bounds.width == 900
    else { fatalError("expected a 900 point settings window") }
    func control(_ name: String) -> SceneSelectView {
      guard let id = host.nodeByTestId(name), let view = host.views[id] as? SceneSelectView
      else { fatalError("missing pop-up \(name)") }
      return view
    }
    let grouped = control("grouped")
    let check = host.views[host.nodeByTestId("reminders")!] as! SceneCheckboxView
    let mirror = host.views[host.nodeByTestId("mirror")!] as! SceneSwitchView
    precondition(check.button.accessibilityLabel() == "Reminders")
    precondition(grouped.popup.accessibilityLabel() == "Frequency")
    let label = check.superview as! MacControlLabel
    func click(_ label: MacControlLabel, _ x: CGFloat, down: Bool = true) {
      let point = NSPoint(x: x, y: label.bounds.midY)
      precondition(label.hitTest(label.convert(point, to: label.superview)) === label)
      func event(_ type: NSEvent.EventType) -> NSEvent {
        NSEvent.mouseEvent(
          with: type, location: label.convert(point, to: nil), modifierFlags: [],
          timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 1,
          clickCount: 1, pressure: 0)!
      }
      if down { label.mouseDown(with: event(.leftMouseDown)) }
      label.mouseUp(with: event(.leftMouseUp))
    }
    var failures: [String] = []
    if host.snapshot?.hiddenByAuthor(host.nodeByTestId("title")!) != true {
      failures.append("duplicate title")
    }
    click(label, 40, down: false)
    if mirror.toggle.state != .off { failures.append("release without press") }
    for id in ["day", "notes"] {
      let field = host.views[host.nodeByTestId(id)!]!
      let row = field.superview as! MacControlLabel
      _ = window.makeFirstResponder(nil)
      click(row, row.bounds.midX)
      let editor = (field as? SceneTextAreaScroll)?.textArea ?? field
      if window.firstResponder !== editor { failures.append(id) }
    }
    final class Presses: NSObject {
      var count = 0
      @objc func add() { count += 1 }
    }
    let presses = Presses()
    let time = host.views[host.nodeByTestId("time")!] as! MacTimePicker
    let timeLabel = time.superview as! MacControlLabel
    time.target = presses
    time.action = #selector(Presses.add)
    click(timeLabel, timeLabel.bounds.midX)
    if presses.count != 1 { failures.append("time") }
    let example = host.views[host.nodeByTestId("example")!] as! SceneTextAreaScroll
    let exampleLabel = example.superview as! MacControlLabel
    let previous = window.firstResponder
    click(exampleLabel, exampleLabel.bounds.midX)
    if window.firstResponder !== previous { failures.append("read-only placeholder") }
    let volume = host.views[host.nodeByTestId("volume")!] as! SceneRangeView
    let volumeLabel = volume.superview as! MacControlLabel
    click(volumeLabel, volumeLabel.bounds.midX)
    if window.firstResponder !== volume.slider { failures.append("slider") }
    if !failures.isEmpty {
      FileHandle.standardError.write(Data("Label failures \(failures)".utf8))
      exit(1)
    }
    for x in [40.0, label.bounds.midX] {
      click(label, x)
      precondition(mirror.toggle.state == (x == 40 ? .on : .off))
    }
    let center = NSPoint(x: check.bounds.midX, y: check.bounds.midY)
    precondition(label.hitTest(check.convert(center, to: label.superview)) === check.button)
    check.button.performClick(nil)
    precondition(mirror.toggle.state == .on)
    let plain = control("plain")
    let long = control("long")
    func fits(_ view: SceneSelectView) -> Bool {
      let popup = view.popup
      let title = popup.cell!.titleRect(forBounds: popup.bounds)
      return title.width >= popup.attributedTitle.size().width
    }
    for title in ["Daily", "Weekly", "Monthly"] {
      if title != "Daily" { precondition(grouped.selectValueFromScript(title)) }
      window.layoutIfNeeded()
      for view in [grouped, plain] {
        let popup = view.popup
        guard popup.title == title, popup.bounds.width >= popup.intrinsicContentSize.width,
          fits(view)
        else {
          let message = "\(title) needs \(popup.intrinsicContentSize) in \(popup.bounds)"
          FileHandle.standardError.write(Data(message.utf8))
          exit(1)
        }
      }
    }
    let pairs = ["largeFont", "besideLargeFont", "unmatched", "besideUnmatched"].map(control)
    let widths = pairs.map { $0.popup.bounds.width }
    guard widths == [97, 97, 97, 97],
      pairs.map(\.popup.title) == ["Monthly", "Monthly", "", "Monthly"], pairs.allSatisfy(fits)
    else {
      let message = "Expected whole titles in two 194-point rows, got widths \(widths)"
      FileHandle.standardError.write(Data(message.utf8))
      exit(1)
    }
    precondition(fits(long) && long.popup.bounds.width >= long.popup.intrinsicContentSize.width)
    window.setContentSize(NSSize(width: 320, height: host.bounds.height))
    window.layoutIfNeeded()
    let row = long.superview!.bounds
    precondition(row.width < long.popup.intrinsicContentSize.width)
    precondition(row.contains(long.frame) && !fits(long) && fits(grouped))
  }
}
