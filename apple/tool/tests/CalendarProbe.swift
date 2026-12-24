import UIKit

func report(_ message: String) -> Never {
  print(message)
  fflush(stdout)
  exit(0)
}

enum Table { case formcontrol }
enum SceneFlag { static let disabled: UInt32 = 1 }
struct ExactSceneFormControl {
  var flags: UInt32
  var min: Float
  var max: Float
}
struct NativeTarget {
  struct Target {
    let node: UInt32
    let generation: UInt32
    var revision: UInt64
  }
  var target: Target
  let authority: NSObject
}
final class Snapshot {
  struct Header { var revision: UInt64 = 1 }
  var header = Header()
  var authority = NSObject()
  var generation: UInt32 = 1
  var day = ""
  var blocked = false
  var limits: ExactSceneFormControl?
  func node(_ id: UInt32) -> Snapshot? { (7...10).contains(id) ? self : nil }
  var flags: UInt32 = 0
  func row(_ id: UInt32, _ table: Table) -> ExactSceneFormControl? { limits }
  func inert(_ id: UInt32) -> Bool { blocked }
  func text(_ id: UInt32) -> String { day }
  func name(_ id: UInt32) -> String { "Sample date" }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    NativeTarget(
      target: .init(node: id, generation: generation, revision: header.revision),
      authority: authority)
  }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    node(id) != nil && generation == self.generation && !inert(id)
      && flags & SceneFlag.disabled == 0
  }
}
enum SceneNativeEvent { case controlinput, controlchange, filecancel }
func linksFileCancel() -> Bool { true }
func registerPickedFiles(_ picker: SceneFilePicker, _ files: PickedFiles, _ count: Int) {}
final class SessionView {
  var snapshot: Snapshot?
  var views = [UInt32: UIView]()
  var events = [String]()
  var turns = 0
  weak var timeAuthority: NSObject?
  weak var fileAuthority: NSObject?
  var fileRevisions = [UInt64]()
  var acceptedEvents = 2
  func postNativeInput(_ target: NativeTarget, _ kind: SceneNativeEvent, value: String) -> Bool {
    precondition(target.target.generation == snapshot?.generation)
    if target.target.node == 9 || target.target.node == 10 {
      precondition(target.target.revision == snapshot?.header.revision)
      precondition(target.authority === timeAuthority)
    }
    if target.target.node == 7, target.target.revision != snapshot?.header.revision {
      report("Stale date revision")
    }
    if target.target.node == 8 {
      precondition(target.authority === fileAuthority)
      fileRevisions.append(target.target.revision)
    }
    events.append(value.isEmpty ? "\(kind)" : "\(kind) \(value)")
    return events.count <= acceptedEvents
  }
  func runPosted(shown: Bool) {
    turns += 1
    precondition(shown && (events == ["filecancel"] || events.count == 2))
  }
}

@MainActor final class Delegate: UIResponder, UIApplicationDelegate {
  func application(
    _ app: UIApplication, configurationForConnecting session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let config = UISceneConfiguration(name: nil, sessionRole: session.role)
    config.delegateClass = WindowDelegate.self
    return config
  }
}

@MainActor final class WindowDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  final class Presenter: UIViewController {
    var refuse = false
    override func present(
      _ panel: UIViewController, animated: Bool, completion: (() -> Void)? = nil
    ) {
      if !refuse { super.present(panel, animated: animated, completion: completion) }
    }
  }
  let owner = Presenter()
  let host = SessionView()
  let scene = Snapshot()
  let picker = SceneDatePicker()
  func scene(
    _ windowScene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    UIView.setAnimationsEnabled(false)
    let win = UIWindow(windowScene: windowScene as! UIWindowScene)
    window = win
    win.rootViewController = owner
    owner.view.backgroundColor = .white
    win.makeKeyAndVisible()
    host.snapshot = scene
    picker.tag = 7
    host.views[7] = picker
    owner.view.addSubview(picker)
    picker.frame = CGRect(x: 24, y: 90, width: 192, height: 44)
    Task { await run() }
  }
  func wait(_ condition: () -> Bool) async {
    let deadline = Date().addingTimeInterval(10)
    while !condition() && Date() < deadline { try? await Task.sleep(nanoseconds: 50_000_000) }
    precondition(condition())
  }
  func open() async -> UICalendarSelectionSingleDate {
    await wait { self.owner.presentedViewController == nil }
    picker.sendActions(for: .primaryActionTriggered)
    await wait {
      self.owner.presentedViewController?.view.window != nil
        && self.owner.presentedViewController?.isBeingPresented == false
    }
    let top = owner.presentedViewController as! UINavigationController
    let calendar = top.topViewController!.view as! UICalendarView
    precondition(calendar.calendar.identifier == .gregorian && calendar.timeZone == .current)
    return calendar.selectionBehavior as! UICalendarSelectionSingleDate
  }
  func cancel() async {
    let panel = owner.presentedViewController as! UINavigationController
    let item = panel.topViewController!.navigationItem.rightBarButtonItem!
    UIApplication.shared.sendAction(item.action!, to: item.target, from: item, for: nil)
    await wait { self.owner.presentedViewController == nil }
  }
  func update(_ day: String) {
    scene.day = day
    picker.apply(host, 7)
  }
  func checkTime() async {
    let time = SceneTimePicker()
    time.frame = picker.frame
    time.tag = 9
    host.views[9] = time
    owner.view.addSubview(time)
    host.events.removeAll()
    scene.limits = nil
    func update(_ text: String) {
      scene.day = text
      time.apply(host, UInt32(time.tag))
      time.layoutIfNeeded()
    }
    func empty() {
      precondition(time.window != nil && !time.isHidden && time.configuration?.image != nil)
      precondition(time.configuration?.title == nil && time.titleLabel?.window == nil)
      precondition(time.accessibilityLabel == "Sample date" && time.accessibilityValue == nil)
    }
    func openTime() async -> (UIDatePicker, UIBarButtonItem, UIBarButtonItem) {
      await wait { self.owner.presentedViewController == nil }
      host.timeAuthority = scene.authority
      time.sendActions(for: .primaryActionTriggered)
      await wait {
        self.owner.presentedViewController?.view.window != nil
          && self.owner.presentedViewController?.isBeingPresented == false
      }
      let panel = owner.presentedViewController as! UINavigationController
      let page = panel.topViewController!
      let wheel = page.view as! UIDatePicker
      precondition(wheel.datePickerMode == .time && wheel.preferredDatePickerStyle == .wheels)
      precondition(wheel.calendar.identifier == .gregorian && wheel.timeZone == .gmt)
      return (
        wheel, page.navigationItem.leftBarButtonItem!, page.navigationItem.rightBarButtonItem!
      )
    }
    func tap(_ item: UIBarButtonItem) {
      UIApplication.shared.sendAction(item.action!, to: item.target, from: item, for: nil)
    }
    update("")
    empty()
    owner.refuse = true
    host.timeAuthority = scene.authority
    time.sendActions(for: .primaryActionTriggered)
    scene.authority = NSObject()
    precondition(host.timeAuthority == nil)
    owner.refuse = false
    let (_, _, dismissed) = await openTime()
    let panel = owner.presentedViewController!
    let presentation = panel.presentationController!
    panel.dismiss(animated: false)
    await wait { self.owner.presentedViewController == nil }
    // Programmatic dismissal does not send the interactive dismissal callback.
    presentation.delegate?.presentationControllerDidDismiss?(presentation)
    scene.authority = NSObject()
    if host.timeAuthority != nil { report("Dismissed time still owns input") }
    empty()
    let (draft, cancel, cancelled) = await openTime()
    tap(dismissed)
    precondition(draft.minimumDate == nil && draft.maximumDate == nil)
    draft.setDate(Date(timeIntervalSince1970: 3660), animated: false)
    draft.sendActions(for: .valueChanged)
    update("")
    tap(cancel)
    await wait { self.owner.presentedViewController == nil }
    empty()
    let (suggestion, _, done) = await openTime()
    let minute = PickerValue.display(suggestion.date, isTime: true)!
    scene.header.revision += 3
    scene.authority = NSObject()
    update("")
    tap(cancelled)
    precondition(host.events.isEmpty)
    tap(done)
    tap(done)
    precondition(host.events == ["controlinput " + minute, "controlchange " + minute])
    empty()
    host.events.removeAll()
    update(minute)
    precondition(time.configuration?.image == nil && time.titleLabel?.window != nil)
    precondition(time.titleLabel?.text == time.configuration?.title)
    precondition(time.accessibilityValue == time.titleLabel?.text)
    update("13:30")
    precondition(time.titleLabel?.text != nil && time.accessibilityValue == time.titleLabel?.text)
    let (_, _, saved) = await openTime()
    update("")
    await wait { self.owner.presentedViewController == nil }
    empty()
    let (_, _, stale) = await openTime()
    scene.generation += 1
    update("")
    let (_, _, reused) = await openTime()
    host.views[9] = nil
    host.views[10] = time
    time.tag = 10
    update("")
    let (_, _, unbounded) = await openTime()
    scene.limits = .init(flags: 24, min: 60, max: 90)
    update("")
    let (limited, cancelLimit, _) = await openTime()
    precondition((3600...5400).contains(limited.date.timeIntervalSince1970))
    tap(cancelLimit)
    update("09:30")
    let (wheel, _, accept) = await openTime()
    precondition(wheel.minimumDate?.timeIntervalSince1970 == 3600)
    precondition(wheel.maximumDate?.timeIntervalSince1970 == 5400)
    precondition(
      wheel.date.timeIntervalSince1970 == 5400 && time.accessibilityValue == time.titleLabel?.text)
    for old in [saved, stale, reused, unbounded] { tap(old) }
    wheel.setDate(Date(timeIntervalSince1970: 3660), animated: false)
    wheel.sendActions(for: .valueChanged)
    precondition(host.events.isEmpty)
    tap(accept)
    precondition(host.events == ["controlinput 01:01", "controlchange 01:01"])
    host.events.removeAll()
    let (_, _, disabled) = await openTime()
    time.isEnabled = false
    tap(disabled)
    time.isEnabled = true
    let (_, _, blocked) = await openTime()
    scene.blocked = true
    tap(blocked)
    scene.blocked = false
    let (_, _, detached) = await openTime()
    time.removeFromSuperview()
    tap(detached)
    precondition(host.events.isEmpty)
  }
  func checkFiles() async throws {
    scene.day = ".zip"
    let file = SceneFilePicker()
    file.tag = 8
    host.views[8] = file
    owner.view.addSubview(file)
    file.frame = picker.frame
    host.events.removeAll()
    func openFile(from presenter: UIViewController) async -> UIDocumentPickerViewController {
      await wait { presenter.presentedViewController == nil }
      file.apply(host, 8)
      if #available(iOS 17.4, *) {
        file.performPrimaryAction()
      } else {
        file.sendActions(for: .primaryActionTriggered)
      }
      host.fileAuthority = scene.authority
      await wait { presenter.presentedViewController?.isBeingPresented == false }
      return presenter.presentedViewController as! UIDocumentPickerViewController
    }
    let before = host.turns
    scene.limits = .init(flags: 32, min: 0, max: 0)
    let plain = await openFile(from: owner)
    plain.dismiss(animated: false)
    file.documentPickerWasCancelled(plain)
    precondition(
      host.events.isEmpty && host.turns == before,
      "Engine turns without a cancel handler = \(host.turns - before)")
    scene.generation += 1
    scene.limits = .init(flags: 64, min: 0, max: 0)
    let old = await openFile(from: owner)
    scene.generation += 1
    file.apply(host, 8)
    let current = await openFile(from: owner)
    file.documentPickerWasCancelled(old)
    precondition(host.events.isEmpty)
    scene.header.revision += 1
    current.dismiss(animated: false)
    file.documentPickerWasCancelled(current)
    file.documentPickerWasCancelled(current)
    precondition(host.events == ["filecancel"] && host.turns == before + 1)
    if host.fileRevisions != [scene.header.revision] { report("Stale cancel revision") }
    let stale = await openFile(from: owner)
    scene.generation += 1
    file.documentPickerWasCancelled(stale)
    stale.dismiss(animated: false)
    precondition(host.events == ["filecancel"])

    await wait { self.owner.presentedViewController == nil }
    let sheet = UIViewController()
    sheet.modalPresentationStyle = .pageSheet
    owner.present(sheet, animated: false)
    await wait { sheet.view.window != nil && !sheet.isBeingPresented }
    sheet.view.addSubview(file)
    func reuseBeforeApply() {
      host.views.removeValue(forKey: 8)
      file.removeFromSuperview()
      // Reattach before a new generation can mask a retained request.
      host.views[8] = file
      sheet.view.addSubview(file)
    }
    let removed = await openFile(from: sheet)
    host.events.removeAll()
    reuseBeforeApply()
    file.documentPickerWasCancelled(removed)
    if !host.events.isEmpty { report("Removed input received cancel") }
    await wait { sheet.presentedViewController == nil }
    scene.generation += 1

    let manager = FileManager.default
    let root = manager.temporaryDirectory
    let source = root.appendingPathComponent("fixture.txt")
    let bytes = Data("document".utf8)
    try bytes.write(to: source)
    let directory = root.appendingPathComponent("picked")
    enum Outcome: CaseIterable {
      case delivered, replaced, disabled, inert, refused, inputOnly, failed, removedDuringFailure
    }
    for outcome in Outcome.allCases {
      let turns = host.turns
      host.events.removeAll()
      host.fileRevisions.removeAll()
      switch outcome {
      case .refused: host.acceptedEvents = 0
      case .inputOnly: host.acceptedEvents = 1
      default: host.acceptedEvents = 2
      }
      let active = await openFile(from: sheet)
      if outcome == .delivered {
        file.removeFromSuperview()
        sheet.view.addSubview(file)
      }
      file.documentPicker(removed, didPickDocumentsAt: [source])
      file.documentPickerWasCancelled(removed)
      precondition(sheet.presentedViewController === active && host.events.isEmpty)
      let title = file.currentTitle
      let fails = outcome == .failed || outcome == .removedDuringFailure
      let url = fails ? root.appendingPathComponent("missing.txt") : source
      file.documentPicker(active, didPickDocumentsAt: [url])
      active.dismiss(animated: false)
      file.documentPicker(active, didPickDocumentsAt: [source])
      file.documentPickerWasCancelled(active)
      // Advance the scene before the copy can return to the main actor.
      scene.header.revision += 3
      scene.authority = NSObject()
      if outcome == .replaced { scene.generation += 1 }
      if outcome == .removedDuringFailure { reuseBeforeApply() }
      scene.blocked = outcome == .inert
      scene.flags = outcome == .disabled ? SceneFlag.disabled : 0
      // The request holds the opening authority until the copy finishes.
      precondition(host.fileAuthority != nil)
      await wait { self.host.fileAuthority == nil }
      if fails {
        precondition(host.events.isEmpty && host.turns == turns)
        precondition((file.currentTitle != title) == (outcome == .failed))
      } else if outcome == .replaced || outcome == .disabled || outcome == .inert {
        precondition(host.events.isEmpty && host.turns == turns)
        scene.blocked = false
        scene.flags = 0
      } else {
        precondition(host.turns == turns + host.acceptedEvents)
        let payload = String(host.events[0].dropFirst("controlinput ".count))
        precondition(host.events == ["controlinput " + payload, "controlchange " + payload])
        let revision = scene.header.revision
        if host.fileRevisions != [revision, revision] { report("Stale import revision") }
        let parts = payload.components(separatedBy: "\0")
        precondition(parts.count == 4 && parts[0].hasPrefix("app:/tmp/picked/"))
        precondition(parts[1] == source.lastPathComponent && parts[3] == String(bytes.count))
        if host.acceptedEvents > 0 {
          let copy = root.appendingPathComponent(String(parts[0].dropFirst("app:/tmp/".count)))
          let saved = try Data(contentsOf: copy)
          precondition(saved == bytes)
          try manager.removeItem(at: copy.deletingLastPathComponent())
        }
      }
      await wait { (try? manager.contentsOfDirectory(atPath: directory.path)) == [] }
    }

    // An open picker keeps the count it was opened with. The next one asks for one file.
    host.acceptedEvents = 2
    host.events.removeAll()
    scene.limits = .init(flags: 32, min: 0, max: 0)
    let several = await openFile(from: sheet)
    precondition(several.allowsMultipleSelection)
    scene.limits = .init(flags: 0, min: 0, max: 0)
    file.apply(host, 8)
    file.documentPicker(several, didPickDocumentsAt: [source, source])
    several.dismiss(animated: false)
    scene.authority = NSObject()
    await wait { self.host.fileAuthority == nil }
    let names = host.events.map { $0.components(separatedBy: "\0").filter { $0 == "fixture.txt" } }
    if names.map(\.count) != [2, 2] { report("Lost files picked before the input turned single") }
    let one = await openFile(from: sheet)
    precondition(!one.allowsMultipleSelection)
    host.events.removeAll()
    scene.limits = .init(flags: 32, min: 0, max: 0)
    file.apply(host, 8)
    file.documentPicker(one, didPickDocumentsAt: [source, source])
    one.dismiss(animated: false)
    scene.authority = NSObject()
    await wait { self.host.fileAuthority == nil }
    if !host.events.isEmpty { report("Took two files from a picker for one") }
    sheet.dismiss(animated: false)
  }
  func run() async {
    await wait { self.picker.window != nil }
    if !CommandLine.arguments.contains("--files-only") {
      await checkCalendar()
      await checkTime()
    }
    try! await checkFiles()
    report("Calendar checks passed")
  }
  func checkCalendar() async {
    let cal = Calendar(identifier: .gregorian)
    let now = Date()
    let today = cal.dateComponents([.year, .month, .day], from: now)
    let label = PickerValue.display(now, isTime: false)!
    update("")
    precondition(picker.configuration?.title == nil && picker.accessibilityValue == nil)
    let first = await open()
    precondition(picker.accessibilityLabel == "Sample date" && picker.configuration?.image != nil)
    if first.selectedDate != nil { report("Unexpected selected day") }
    await cancel()
    picker.dateSelection(first, didSelectDate: today)
    precondition(host.events.isEmpty)
    update("2024-02-29")
    precondition(picker.configuration?.image == nil && picker.configuration?.title != nil)
    precondition(picker.accessibilityValue == picker.configuration?.title)
    let prior = await open()
    precondition(prior.selectedDate?.day == 29)
    update("")
    await wait { self.owner.presentedViewController == nil }
    let detached = await open()
    precondition(detached.selectedDate == nil && picker.configuration?.title == nil)
    precondition(picker.accessibilityValue == nil && picker.configuration?.image != nil)
    picker.removeFromSuperview()
    await wait { self.owner.presentedViewController == nil }
    owner.view.addSubview(picker)
    picker.dateSelection(detached, didSelectDate: today)
    let second = await open()
    precondition(second.selectedDate == nil)
    picker.dateSelection(prior, didSelectDate: today)
    precondition(host.events.isEmpty)
    scene.header.revision += 1
    picker.dateSelection(second, didSelectDate: today)
    picker.dateSelection(second, didSelectDate: today)
    precondition(host.events == ["controlinput " + label, "controlchange " + label])
    host.events.removeAll()
    let stale = await open()
    scene.generation += 1
    picker.dateSelection(stale, didSelectDate: today)
    precondition(host.events.isEmpty)
    let blocked = await open()
    scene.blocked = true
    picker.dateSelection(blocked, didSelectDate: today)
    scene.blocked = false
    let disabled = await open()
    picker.isEnabled = false
    picker.dateSelection(disabled, didSelectDate: today)
    picker.isEnabled = true
    let locked = await open()
    scene.flags = SceneFlag.disabled
    picker.apply(host, 7)
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(locked, didSelectDate: today)
    precondition(host.events.isEmpty)
    scene.flags = 0
    let replaced = await open()
    host.views.removeAll()
    picker.dateSelection(replaced, didSelectDate: today)
    host.views[7] = picker
    precondition(host.events.isEmpty)
    let earlier = await open()
    scene.limits = .init(flags: 24, min: 19723, max: 19723)
    update("")
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(earlier, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    let limited = await open()
    precondition(limited.selectedDate == nil)
    picker.dateSelection(limited, didSelectDate: DateComponents(year: 2024, month: 1, day: 2))
    precondition(host.events.isEmpty)
    let exact = await open()
    picker.dateSelection(exact, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    precondition(host.events == ["controlinput 2024-01-01", "controlchange 2024-01-01"])
    host.events.removeAll()
    await wait { self.owner.presentedViewController == nil }
    scene.limits = .init(flags: 24, min: -141437, max: -141428)
    update("1582-10-10")
    picker.sendActions(for: .primaryActionTriggered)
    precondition(owner.presentedViewController == nil && host.events.isEmpty)
    scene.limits = nil
    update("1582-10-10")
    let cutover = await open()
    precondition(cutover.selectedDate == nil)
    picker.dateSelection(cutover, didSelectDate: DateComponents(year: 1582, month: 10, day: 15))
    precondition(host.events == ["controlinput 1582-10-15", "controlchange 1582-10-15"])
    scene.limits = .init(flags: 8, min: 1_100_000, max: 0)
    update("9999-12-31")
    let far = await open()
    precondition(far.selectedDate?.year == 9999)
    await cancel()
  }
}
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(Delegate.self))
