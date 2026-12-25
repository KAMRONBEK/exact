import AppKit

extension NSControl {
  var isMacTabStop: Bool { false }
}

struct ExactSceneFormControl {
  let flags: UInt32
  let min: Float
  let max: Float
}
enum SceneKind: UInt32 { case date, time }
enum Table { case formcontrol }
struct Snapshot {
  var kind = SceneKind.date.rawValue
  var value = "2024-02-29"
  var limits: ExactSceneFormControl?
  var generation: UInt32 = 1
  var blocked = false
  func node(_ id: UInt32) -> Snapshot? { self }
  func row(_ id: UInt32, _ table: Table) -> ExactSceneFormControl? { limits }
  func text(_ id: UInt32) -> String { value }
  func inert(_ id: UInt32) -> Bool { blocked }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { generation == self.generation }
}
final class SessionView {
  var snapshot: Snapshot?
  var views = [UInt32: NSView]()
  var events = [String]()
}
func postMacControlValue(
  host: SessionView?, nodeId: UInt32, value: String, emitChange: Bool = true
) {
  host?.events.append("input \(nodeId) \(value)")
  if emitChange { host?.events.append("change \(nodeId) \(value)") }
}

MainActor.assumeIsolated {
  let _ = NSApplication.shared
  let host = SessionView()
  let local = Calendar(identifier: .gregorian)
  func day(_ month: Int, _ day: Int) -> Date {
    local.date(from: DateComponents(year: 2024, month: month, day: day))!
  }
  let picker = MacDatePicker(frame: .zero)
  var scene = Snapshot()
  @MainActor func apply(_ id: UInt32, disabled: Bool = false) {
    host.views[id] = picker
    host.snapshot = scene
    picker.configure(host, id, scene, disabled, "Start", "start")
  }
  @MainActor func edit(_ seconds: Double) {
    picker.dateValue = Date(timeIntervalSince1970: seconds)
    precondition(picker.sendAction(picker.action, to: picker.target))
  }
  scene.value = "1582-10-10"
  scene.limits = ExactSceneFormControl(flags: 24, min: -141437, max: -141428)
  apply(2)
  precondition(!picker.isEnabled && picker.minDate == picker.maxDate)
  edit(picker.dateValue.timeIntervalSince1970)
  precondition(host.events.isEmpty)
  scene.value = "1499-12-31"
  scene.limits = ExactSceneFormControl(flags: 24, min: -171664, max: -171664)
  apply(2)
  precondition(
    picker.isEnabled && PickerValue.display(picker.dateValue, isTime: false) == "1500-01-01")
  precondition(picker.minDate == picker.dateValue && picker.maxDate == picker.dateValue)
  scene.limits = nil
  apply(2)
  if let julian = local.date(from: DateComponents(year: 1500, month: 2, day: 29)),
    local.component(.day, from: julian) == 29
  {
    edit(julian.timeIntervalSince1970)
    precondition(host.events.isEmpty)
  }
  scene.value = "2024-02-29"
  scene.limits = ExactSceneFormControl(flags: 24, min: 19723, max: 20088)
  apply(2)
  precondition(picker.datePickerElements == .yearMonthDay)
  precondition(picker.timeZone == .current && picker.dateValue == day(2, 29))
  precondition(picker.minDate == day(1, 1) && picker.maxDate == day(12, 31))
  precondition(host.events.isEmpty)
  edit(day(3, 10).timeIntervalSince1970)
  precondition(host.events == ["input 2 2024-03-10", "change 2 2024-03-10"])
  host.events.removeAll()
  apply(2, disabled: true)
  precondition(!picker.isEnabled)
  edit(day(3, 10).timeIntervalSince1970)
  host.views.removeAll()
  picker.resetForRecycle(newId: 3)
  edit(day(3, 10).timeIntervalSince1970)
  scene.kind = SceneKind.time.rawValue
  scene.limits = nil
  let window = NSWindow(
    contentRect: NSRect(x: 100, y: 300, width: 300, height: 130), styleMask: [.titled],
    backing: .buffered, defer: false)
  let time = MacTimePicker(frame: NSRect(x: 40, y: 40, width: 150, height: 32))
  window.contentView!.addSubview(time)
  window.makeKeyAndOrderFront(nil)
  defer { window.orderOut(nil) }
  @MainActor func update(_ value: String, disabled: Bool = false) {
    scene.value = value
    host.views[3] = time
    host.snapshot = scene
    time.configure(host, 3, scene, disabled, "Reminder", "reminder")
    window.displayIfNeeded()
  }
  @MainActor func empty() {
    precondition(time.title == "" && time.image != nil && time.imagePosition == .imageOnly)
    precondition(
      time.cell?.accessibilityLabel() == "Reminder" && time.cell?.accessibilityValue() == nil)
    precondition(host.events.isEmpty)
  }
  @MainActor func wait(line: UInt = #line, _ ready: () -> Bool) {
    let deadline = Date().addingTimeInterval(5)
    while !ready() && Date() < deadline {
      _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
    }
    precondition(ready(), line: line)
  }
  @MainActor final class Observer: NSObject {
    var panel: NSPopover?
    // An animated popover finishes neither opening nor closing while the display sleeps.
    @objc func opens(_ note: Notification) {
      panel = note.object as? NSPopover
      panel?.animates = false
    }
  }
  let shown = Observer()
  NotificationCenter.default.addObserver(
    shown, selector: #selector(Observer.opens),
    name: NSPopover.willShowNotification, object: nil)
  defer { NotificationCenter.default.removeObserver(shown) }
  @MainActor func open(button title: String = String(localized: "Done")) -> (NSDatePicker, NSButton)
  {
    shown.panel = nil
    tap(time)
    precondition(shown.panel?.isShown == true)
    func views(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(views) }
    let all = views(shown.panel!.contentViewController!.view)
    let field = all.compactMap { $0 as? NSDatePicker }.first!
    let button = all.compactMap { $0 as? NSButton }.first { $0.title == title }!
    precondition(field.datePickerElements == .hourMinute && field.timeZone == .gmt)
    return (field, button)
  }
  @MainActor func tap(_ button: NSButton) {
    button.sendAction(button.action, to: button.target)
  }
  update("")
  empty()
  let (edited, cancel) = open(button: String(localized: "Cancel"))
  let editor = edited.window!
  precondition(editor.firstResponder === edited)
  edited.dateValue = Date(timeIntervalSince1970: 3660)
  tap(cancel)
  wait { !editor.isVisible }
  empty()
  for anchor in [time as NSView, window.contentView!] {
    let (field, hidden) = open()
    let popover = field.window!
    anchor.isHidden = true
    tap(hidden)
    empty()
    wait { !popover.isVisible }
    anchor.isHidden = false
  }
  let (draft, cancelled) = open()
  let panel = draft.window!
  draft.dateValue = Date(timeIntervalSince1970: 3660)
  update("")
  precondition(draft.dateValue.timeIntervalSince1970 == 3660)
  let escape = NSEvent.keyEvent(
    with: .keyDown, location: .zero, modifierFlags: [],
    timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber,
    context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false,
    keyCode: 53)!
  NSApp.sendEvent(escape)
  wait { !panel.isVisible }
  empty()
  let (outside, _) = open()
  let popover = outside.window!
  // Transient popovers observe clicks as AppKit dequeues them.
  for kind in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
    NSApp.postEvent(
      NSEvent.mouseEvent(
        with: kind, location: NSPoint(x: 8, y: 8), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!,
      atStart: true)
    if let e = NSApp.nextEvent(
      matching: [.leftMouseDown, .leftMouseUp], until: .distantPast, inMode: .default, dequeue: true
    ) {
      NSApp.sendEvent(e)
    }
  }
  wait { !popover.isVisible }
  empty()
  let (suggested, done) = open()
  precondition(suggested.minDate == nil && suggested.maxDate == nil)
  let minute = PickerValue.display(suggested.dateValue, isTime: true)!
  tap(cancelled)
  empty()
  tap(done)
  tap(done)
  precondition(host.events == ["input 3 " + minute, "change 3 " + minute])
  host.events.removeAll()
  empty()
  update(minute)
  precondition(!time.title.isEmpty && time.cell?.accessibilityValue() as? String == time.title)
  update("13:30")
  let title = Date(timeIntervalSince1970: 48600).formatted(
    Date.FormatStyle(date: .omitted, time: .shortened, timeZone: .gmt))
  precondition(time.image == nil && time.title == title)
  precondition(time.cell?.accessibilityValue() as? String == title)
  let (_, saved) = open()
  update("")
  empty()
  let (_, stale) = open()
  scene.generation += 1
  update("")
  let (_, unbounded) = open()
  scene.limits = ExactSceneFormControl(flags: 24, min: 60, max: 90)
  update("")
  let (limited, accept) = open()
  precondition(limited.minDate?.timeIntervalSince1970 == 3600)
  precondition(limited.maxDate?.timeIntervalSince1970 == 5400)
  for old in [saved, stale, unbounded] { tap(old) }
  empty()
  limited.dateValue = Date(timeIntervalSince1970: 3660)
  tap(accept)
  precondition(host.events == ["input 3 01:01", "change 3 01:01"])
  host.events.removeAll()
  update("02:30")
  let (bounded, blocked) = open()
  precondition(bounded.dateValue.timeIntervalSince1970 == 5400)
  host.snapshot?.generation += 1
  tap(blocked)
  host.snapshot?.generation = scene.generation
  host.snapshot?.blocked = true
  tap(blocked)
  host.views.removeAll()
  host.snapshot?.blocked = false
  tap(blocked)
  update("", disabled: true)
  precondition(!time.isEnabled)
  update("")
  let (_, recycled) = open()
  time.resetForRecycle(newId: 4)
  tap(recycled)
  empty()
  // An overnight range is one span that ends on the next day.
  scene.limits = ExactSceneFormControl(flags: 24, min: 1380, max: 120)
  update("01:30")
  let (night, keep) = open()
  precondition(night.dateValue.timeIntervalSince1970 == 91800)
  tap(keep)
  precondition(host.events == ["input 3 01:30", "change 3 01:30"])
  let arrows: [Character: Int] = [
    "↑": NSUpArrowFunctionKey, "↓": NSDownArrowFunctionKey, "→": NSRightArrowFunctionKey,
  ]
  @MainActor func types(_ keys: String, at start: String, sends end: String, line: UInt = #line) {
    host.events.removeAll()
    update(start)
    let (field, done) = open()
    for key in keys {
      let text = arrows[key].map { String(UnicodeScalar($0)!) } ?? String(key)
      // The picker reads the event that AppKit dequeued last.
      NSApp.postEvent(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: field.window!.windowNumber,
          context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
          keyCode: 0)!, atStart: true)
      let event = NSApp.nextEvent(
        matching: .keyDown, until: .distantPast, inMode: .default, dequeue: true)
      field.window!.sendEvent(event!)
    }
    tap(done)
    let sent = host.events
    precondition(sent == ["input 3 " + end, "change 3 " + end], sent.joined(), line: line)
  }
  types("01→", at: "23:30", sends: "01:30")
  types("02→", at: "23:30", sends: "02:00")
  types("↑↑↑↑", at: "23:30", sends: "02:00")
  types("↓↓↓↓", at: "01:30", sends: "23:00")
  // The field shows AM and PM only with a 12-hour clock. "11" is then the evening hour.
  let halves = Locale.current.hourCycle == .oneToTwelve
  types("11→", at: "01:30", sends: halves ? "23:30" : "02:00")
  // The nearest allowed time is past the gap, but an arrow key stops at the end of the range.
  scene.limits = ExactSceneFormControl(flags: 24, min: 780, max: 720)
  types("↑", at: "11:45", sends: "12:00")
  // With a 12-hour clock, 7 is one hour before the evening's 8, like an arrow key.
  scene.limits = ExactSceneFormControl(flags: 24, min: 1200, max: 480)
  types("07→", at: "20:30", sends: "07:30")
  types("↓", at: "20:30", sends: "20:00")
}
