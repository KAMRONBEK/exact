import Accessibility
import UIKit

// The product screen's accessibility acceptance (apple/tool/tests/accessibility.rs): after
// the first revision and after each press, the tree UIKit exposes for exact3's screen equals
// the tree of the hand-built screen (Reference.swift) in the same window, and no element that
// shows a node is replaced by a state change. Writes Documents/accessibility.json.

@MainActor func postReadingPage(
  _ host: SessionView, _ source: UIView, _ notification: UIAccessibility.Notification
) {
  guard CommandLine.arguments.contains(where: { $0.hasPrefix("--page-turn") }) else {
    return UIAccessibility.post(notification: notification, argument: nil)
  }
  let first = source.accessibilityElements?.first as? UITextView
  host.announcements.append([
    "first": first?.text ?? "", "scrolled": notification == .pageScrolled,
    "settled": host.acknowledgement == nil && !host.applyingRevision,
  ])
}

final class AccessibilityChecks {
  weak var host: SessionView?
  var reference: ReferenceScreen?
  var heldDelete: UIAccessibilityCustomAction?
  weak var removedControl: UIControl?
  var readerBeforePress: AnyObject?
  var failures: [String] = [], records: [[String: Any]] = []
  var step = 0, attempts = 0, waitingFor: UInt64 = 0
  private let visibilityWork = CommandLine.arguments.contains("--visibility-work")
  private let visibilityResize = CommandLine.arguments.contains("--visibility-resize")
  private var visibilityStarted = 0.0
  /// Each press, by the name of the control pressed: tab, check, press, busy off and on, a
  /// progress value, hide and show, open and dismiss the dialog.
  let presses = [
    "Reviews", "Open", "Sort by price", "Reload", "Reload", "Upload more", "Hide promo",
    "Hide promo", "Delete item", "Cancel",
  ]
  init(_ host: SessionView) {
    self.host = host
    // UIKit's own accessibility (a button's title as its label, a progress view's value) is
    // answered by the runtime an automation client loads.
    if let library = dlopen("/usr/lib/libAccessibility.dylib", RTLD_NOW) {
      for name in [
        "_AXSSetAccessibilityEnabled", "_AXSSetAutomationEnabled",
        "_AXSApplicationAccessibilitySetEnabled",
      ] {
        if let symbol = dlsym(library, name) {
          unsafeBitCast(symbol, to: (@convention(c) (Bool) -> Void).self)(true)
        }
      }
    }
    if let process = dlopen(nil, RTLD_NOW),
      let initialize = dlsym(process, "_UIAccessibilityInitialize")
    {
      unsafeBitCast(initialize, to: (@convention(c) () -> Void).self)()
    } else {
      failures.append("the accessibility runtime did not load")
    }
    poll()
  }
  func poll() {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in self?.tick() }
  }
  private func enclosingControl(_ view: UIView?) -> UIControl? {
    var cur = view
    while let v = cur {
      if let control = v as? UIControl { return control }
      cur = v.superview
    }
    return nil
  }
  private func hitControl(_ control: UIControl) -> UIControl? {
    guard control.isEnabled, let window = control.window else { return nil }
    window.layoutIfNeeded()
    let frame = control.convert(control.bounds, to: window)
    let hit = window.hitTest(CGPoint(x: frame.midX, y: frame.midY), with: nil)
    return enclosingControl(hit)
  }
  private func checkKeyboardFocus(_: some UIView, _: Snapshot) {}
  func tick() {
    guard let host = host, let snapshot = host.snapshot else { return }
    attempts += 1
    if attempts > 400 {
      failures.append("timeout at step \(step): \(host.failure?.text ?? "")")
      return finish()
    }
    guard snapshot.header.revision > waitingFor, host.acknowledgement == nil, host.failure == nil
    else { return poll() }
    if CommandLine.arguments.contains("--scroll-status") {
      let ports = host.views.values.compactMap { $0 as? UIScrollView }
      guard let scroll = ports.first(where: { $0.contentSize.width >= 960 }),
        let list = ports.first(where: { $0.contentSize.height == 270 })
      else { return poll() }
      let delegate = scroll.delegate as? UIScrollViewAccessibilityDelegate
      let statuses = [0, 2, 1, 3].map { page in
        scroll.contentOffset = CGPoint(x: page * 240, y: 0)
        return delegate?.accessibilityScrollStatus?(for: scroll) ?? ""
      }
      list.contentOffset = CGPoint(x: 0, y: 180)
      let reader = list.delegate as? UIScrollViewAccessibilityDelegate
      let row = reader?.accessibilityScrollStatus?(for: list) ?? ""
      records.append(["statuses": statuses, "row": row])
      return finish()
    }
    if CommandLine.arguments.contains("--list-menu") {
      return MainActor.assumeIsolated { checkListActions(self, host, snapshot) }
    }
    if CommandLine.arguments.contains("--keyboard-focus") {
      return checkKeyboardFocus(host, snapshot)
    }
    if CommandLine.arguments.contains("--radio-size") { return checkRadioSize(host, snapshot) }
    if CommandLine.arguments.contains("--collection-items") { return checkItems(host, snapshot) }
    if visibilityWork { return measureVisibility(host, snapshot) }
    if CommandLine.arguments.contains("--inline-controls") { return checkInline(host, snapshot) }
    if CommandLine.arguments.contains("--editor-hints") { return checkEditors(host, snapshot) }
    if CommandLine.arguments.contains("--page-turn-delay") { return checkDelay(host, snapshot) }
    if CommandLine.arguments.contains("--page-turn-routes") {
      return checkReadingRoutes(host, snapshot)
    }
    if CommandLine.arguments.contains("--page-turn-manual") { return checkManual(host, snapshot) }
    if CommandLine.arguments.contains("--page-turn") { return checkPageTurn(host, snapshot) }
    if CommandLine.arguments.contains("--system-actions") {
      return checkActionsInPage(host, snapshot)
    }
    if CommandLine.arguments.contains("--a-rotor-quiet") { return checkQuietRotor(host) }
    if CommandLine.arguments.contains("--a-rotor-window") { return checkRotorWindow(host) }
    if CommandLine.arguments.contains("--a-rotor-pages") { return checkRotorPages(host) }
    if CommandLine.arguments.contains("--a-rotor") { return checkRotor(host, snapshot) }
    if CommandLine.arguments.contains("--input-labels") { return checkNames(host, snapshot) }
    if CommandLine.arguments.contains("--access-focus") { return checkFocus(host, snapshot) }
    if CommandLine.arguments.contains("--button-value") { return checkValues(host, snapshot) }
    if CommandLine.arguments.contains("--activation-point") { return checkPoints(host, snapshot) }
    if CommandLine.arguments.contains("--tab-hints") { return checkTabHints(host, snapshot) }
    if CommandLine.arguments.contains("--sidebar-disclosure") {
      return checkSidebar(host, snapshot)
    }
    if CommandLine.arguments.contains("--disclosure") { return checkDisclosure(host, snapshot) }
    if reference == nil, let parent = host.superview {
      let screen = ReferenceScreen(frame: host.frame)
      parent.insertSubview(screen, belowSubview: host)
      reference = screen
    }
    guard let reference = reference else { return poll() }
    host.layoutIfNeeded()
    reference.layoutIfNeeded()
    let name = step == 0 ? "first revision" : "after \(presses[step - 1])"
    let actual = accessTree(host)
    let expected = accessTree(reference)
    if NSArray(array: actual) != NSArray(array: expected) {
      failures.append("tree \(name): \(difference(actual, expected))")
    }
    let held = identities(host)
    if let before = records.last?["identities"] as? [UInt32: ObjectIdentifier] {
      for (node, object) in held where before[node].map({ $0 != object }) ?? false {
        failures.append("identity \(name): node \(node) was replaced")
      }
    }
    if step <= 2 {
      let radios = ["All", "Open"].compactMap { title in
        host.views.values.first { $0 is UIButton && $0.accessibilityLabel == title } as? UIButton
      }
      guard radios.count == 2, let segments = hitControl(radios[0]) as? UISegmentedControl,
        hitControl(radios[1]) === segments, segments.numberOfSegments == 2,
        segments.titleForSegment(at: 0) == "All", segments.titleForSegment(at: 1) == "Open",
        segments.selectedSegmentIndex == (step == 2 ? 1 : 0),
        segments.accessibilityElementsHidden, radios.allSatisfy({ $0.layer.mask != nil })
      else {
        failures.append("Filter needs one native track with the displayed choice \(name)")
        return finish()
      }
    }
    records.append(["step": name, "actual": actual, "expected": expected, "identities": held])
    guard step < presses.count else { return finish() }
    let press = presses[step]
    step += 1
    guard
      let id = snapshot.order.first(where: {
        snapshot.name($0) == press && host.views[$0] is UIControl
      }), let control = host.views[id] as? UIControl
    else {
      failures.append("no control named \(press)")
      return finish()
    }
    waitingFor = snapshot.header.revision
    if press == "Open", let segments = hitControl(control) as? UISegmentedControl {
      segments.selectedSegmentIndex = 1
      segments.sendActions(for: .valueChanged)
    } else if hitControl(control) === control {
      control.sendActions(for: .touchUpInside)
    } else {
      failures.append("control \(press) is not hittable")
      return finish()
    }
    reference.press(press)
    poll()
  }
  private func checkEditors(_ host: SessionView, _ snapshot: Snapshot) {
    func record(_ field: UITextField) {
      records.append(["text": field.text ?? "", "hint": field.accessibilityHint ?? ""])
    }
    if step == 0 {
      guard let search = host.views.values.compactMap({ $0 as? UISearchTextField }).first,
        let id = snapshot.order.first(where: { snapshot.name($0) == "Choose" }),
        let open = host.views[id] as? UIControl, open.window != nil
      else { return poll() }
      record(search)
      waitingFor = snapshot.header.revision
      step += 1
      open.sendActions(for: .touchUpInside)
      return poll()
    }
    guard
      let alert = host.window?.rootViewController?.presentedViewController as? UIAlertController,
      let field = alert.textFields?.first, field.window != nil
    else { return poll() }
    record(field)
    finish()
  }
  private weak var lastPage: UITextView?
  private func checkPageTurn(_ host: SessionView, _ scene: Snapshot) {
    guard let window = host.window, window.isKeyWindow else { return poll() }
    window.layoutIfNeeded()
    let paragraphs = inlineElements(host).compactMap { $0 as? UITextView }
    let mounted = scene.order.compactMap { host.views[$0] as? UITextView }
    if step == 0 { lastPage = mounted.first { $0.text == "Page 3" } }
    guard let lastPage, mounted.count == 4, let last = paragraphs.last else {
      failures.append("missing mounted paragraphs")
      return finish()
    }
    if (paragraphs.first === lastPage) != (step == 2) {
      failures.append("wrong first paragraph at step \(step)")
    }
    if mounted.contains(where: { $0 !== last && $0.accessibilityTraits.contains(.causesPageTurn) })
    {
      failures.append("a second paragraph could turn the page")
    }
    func scroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
      sequence(first: last as UIResponder, next: \.next).contains {
        $0.accessibilityScroll(direction)
      }
    }
    var presses = 0
    host.pressSink = { _ in presses += 1 }
    defer { host.pressSink = nil }
    if scroll(.previous) { failures.append("turned backwards") }
    let traits = paragraphs.map { $0.accessibilityTraits.contains(.causesPageTurn) }
    let hidden = mounted.map(\.accessibilityElementsHidden)
    let before = scene.header.revision
    let accepted = scroll(.next)
    if host.accessibilityScroll(.next) { failures.append("turned twice at step \(step)") }
    records.append([
      "resumed": host.announcements,
      "paragraphs": paragraphs.map { $0.text ?? "" }, "turns": traits, "hidden": hidden,
      "accepted": accepted, "presses": presses,
    ])
    host.announcements.removeAll()
    guard accepted, step < 2 else { return finish() }
    waitingFor = before
    step += 1
    poll()
  }
  private var editAction: UIAccessibilityCustomAction?
  private var savedAction: UIAccessibilityCustomAction?
  private func checkActionsInPage(_ host: SessionView, _ scene: Snapshot) {
    func button(_ name: String) -> UIControl? {
      host.views.values.first { $0.accessibilityIdentifier == name } as? UIControl
    }
    func shows(_ text: String) -> Bool { scene.all.contains { scene.text($0) == text } }
    let anchor = step == 13 ? "fullExit" : (step == 0 || step >= 10 ? "open" : "play")
    guard let control = button(anchor), let window = control.window, window.isKeyWindow,
      let root = window.rootViewController,
      let page = sequence(first: control as UIResponder, next: \.next)
        .compactMap({ $0 as? UIViewController }).first,
      let nav = page.navigationController, nav.topViewController === page,
      nav.transitionCoordinator == nil, !nav.isBeingPresented
    else { return poll() }
    func gesture(_ magic: Bool, from start: UIView? = nil) {
      var posts = 0
      host.pressSink = { target in
        posts += 1
        if !scene.acceptsTarget(target.node, generation: target.generation)
          || scene.acceptsTarget(target.node, generation: target.generation &+ 1)
        {
          self.failures.append("wrong generation at step \(self.step)")
        }
      }
      let focus = UIAccessibility.focusedElement(using: .notificationVoiceOver) as AnyObject?
      let handled: Bool
      if let start {
        handled = sequence(first: start as UIResponder, next: \.next).contains {
          magic ? $0.accessibilityPerformMagicTap() : $0.accessibilityPerformEscape()
        }
      } else {
        handled =
          magic ? page.view.accessibilityPerformMagicTap() : page.view.accessibilityPerformEscape()
      }
      host.pressSink = nil
      if posts != (handled ? 1 : 0) { failures.append("step \(step) posted \(posts) times") }
      if focus !== UIAccessibility.focusedElement(using: .notificationVoiceOver) as AnyObject? {
        failures.append("focus moved at step \(step)")
      }
      records.append([magic ? "magic" : "escape": handled])
    }
    let other = page.toolbarItems?.first { $0.title == "Other" }
    let cancel = page.navigationItem.rightBarButtonItems?.first { $0.title == "Cancel" }
    func barButton(_ id: String, in view: UIView, outside body: UIView) -> UIView? {
      if view.isHidden || view.isDescendant(of: body) { return nil }
      if view.accessibilityIdentifier == id && !view.bounds.isEmpty { return view }
      for child in view.subviews {
        if let item = barButton(id, in: child, outside: body) { return item }
      }
      return nil
    }
    func expect(_ owner: NSObject?, _ names: [String]) {
      let offered = owner?.accessibilityCustomActions?.map(\.name) ?? []
      if offered != names { failures.append("Expected \(names) at step \(step), got \(offered)") }
    }
    func tap(_ id: String) { button(id)?.sendActions(for: .touchUpInside) }
    func refuseEdit(_ reason: String) {
      host.pressSink = { _ in self.failures.append("Posted Edit on \(reason)") }
      defer { host.pressSink = nil }
      if let action = editAction, action.actionHandler?(action) != false {
        failures.append("Edit ran on \(reason)")
      }
    }
    switch step {
    case 0:
      _ = page.view.accessibilityElements
      if editAction == nil {
        guard let action = control.accessibilityCustomActions?.first, action.name == "Edit home",
          action.actionHandler?(action) == true
        else {
          failures.append("No Edit action")
          return finish()
        }
        editAction = action
        return poll()
      }
      guard shows("Edits 1") else { return poll() }
      nav.setNavigationBarHidden(true, animated: false)
      refuseEdit("hidden bar")
      _ = page.view.accessibilityElements
      expect(control, [])
      nav.setNavigationBarHidden(false, animated: false)
      gesture(true)
      tap("open")
    case 1:
      refuseEdit("previous page")
      _ = page.view.accessibilityElements
      expect(barButton("cancel", in: nav.view, outside: page.view), ["Play"])
      expect(button("sheet"), ["Cancel"])
      guard
        let scroll = sequence(first: control as UIView, next: \.superview)
          .compactMap({ $0 as? UIScrollView }).first
      else { return poll() }
      let offset = scroll.contentOffset
      scroll.contentOffset.y += 120
      gesture(true)
      scroll.contentOffset = offset
      gesture(true)
    case 2:
      guard shows("Press count 1") else { return poll() }
      tap("compete")
    case 3:
      guard other?.isEnabled == true else { return poll() }
      gesture(true)
      tap("compete")
    case 4:
      guard other?.isEnabled == false else { return poll() }
      tap("sheet")
    case 5:
      guard let sheet = root.presentedViewController, !sheet.isBeingPresented,
        sheet.transitionCoordinator == nil, button("done")?.window === window
      else { return poll() }
      _ = sheet.view.accessibilityElements
      expect(button("done"), ["Save"])
      if savedAction == nil, let action = button("done")?.accessibilityCustomActions?.first,
        action.name == "Save"
      {
        savedAction = action
        if action.actionHandler?(action) != true { failures.append("Save refused") }
        return poll()
      }
      if savedAction != nil && !shows("Saved 1") { return poll() }
      gesture(true)
      tap("done")
    case 6:
      guard root.presentedViewController == nil else { return poll() }
      if let action = savedAction, action.actionHandler?(action) != false {
        failures.append("Save ran in a closed dialog")
      }
      tap("confirm")
    case 7:
      guard let alert = root.presentedViewController as? UIAlertController,
        !alert.isBeingPresented, alert.transitionCoordinator == nil
      else { return poll() }
      gesture(true)
      gesture(false)
      if !alert.view.accessibilityPerformEscape() { failures.append("alert refused Escape") }
    case 8:
      guard root.presentedViewController == nil else { return poll() }
      if cancel == nil {
        failures.append("missing Cancel in navigation bar")
      }
      host.acknowledgement = CFRunLoopObserverCreateWithHandler(nil, 0, false, 0) { _, _ in }
      gesture(false)
      host.acknowledgement = nil
      gesture(true, from: nav.navigationBar)
      gesture(false, from: nav.navigationBar)
    case 9:
      guard shows("Press count 2"), cancel == nil else { return poll() }
      gesture(false)
      if !nav.navigationBar.accessibilityPerformEscape() {
        failures.append("navigation refused Escape")
      }
      if nav.transitionCoordinator == nil || control.window == nil {
        failures.append("missing animated pop")
      }
      gesture(true)
    case 10:
      gesture(true)
      tap("player")
    case 11:
      guard let modal = root.presentedViewController as? UINavigationController,
        modal.transitionCoordinator == nil, !modal.isBeingPresented,
        let body = modal.topViewController?.viewIfLoaded
      else { return poll() }
      guard let info = barButton("playerInfo", in: modal.view, outside: body) else { return poll() }
      guard page.navigationItem.rightBarButtonItems?.first?.title == "Edit home" else {
        failures.append("Player did not cover Home")
        return finish()
      }
      _ = page.view.accessibilityElements
      expect(control, [])
      refuseEdit("covered page")
      gesture(true, from: info)
    case 12:
      guard root.presentedViewController == nil else { return poll() }
      tap("expand")
    case 13:
      guard nav.modalPresentationStyle == .fullScreen, host.window == nil else {
        failures.append("Fullscreen route kept its presenter attached")
        return finish()
      }
      _ = page.view.accessibilityElements
      expect(page.navigationItem.rightBarButtonItems?.first, ["Exit"])
      guard let action = control.accessibilityCustomActions?.first, action.name == "Close",
        action.actionHandler?(action) == true
      else {
        failures.append("Fullscreen bar action unavailable")
        return finish()
      }
    case 14:
      guard root.presentedViewController == nil else { return poll() }
      tap("saveNotice")
    case 15:
      guard let saved = button("saved"), saved.window === window else {
        return poll()
      }
      // With a display:none ancestor, layout reports the document coordinates directly.
      let position = saved.convert(saved.bounds, to: host).origin
      let expected = CGPoint(x: 15, y: 105)
      if position != expected { failures.append("Saved at \(position), expected \(expected)") }
      tap("saved")
      tap("options")
    case 16:
      guard let panel = root.presentedViewController, !panel.isBeingPresented,
        panel.transitionCoordinator == nil, button("back")?.window === window
      else { return poll() }
      _ = panel.view.accessibilityElements
      expect(button("back"), ["Replay"])
      tap("back")
    case 17:
      guard root.presentedViewController == nil else { return poll() }
      tap("present")
    case 18:
      guard let sheet = root.presentedViewController, !sheet.isBeingPresented,
        sheet.transitionCoordinator == nil, button("show")?.window === window
      else { return poll() }
      tap("show")
    case 19:
      guard let listen = button("listen"), listen.window === window else { return poll() }
      let tree = root.presentedViewController?.view.accessibilityElements ?? []
      let modal = tree.first as? NSObject
      let controls = (modal?.accessibilityElements ?? []).compactMap { $0 as? UIControl }
      if tree.count != 1 || modal?.accessibilityViewIsModal != true
        || controls != [button("show"), listen, button("hide")].compactMap({ $0 })
      {
        failures.append("Inline dialog offers \(controls.compactMap(\.accessibilityIdentifier))")
      }
      expect(button("show"), [])
      expect(button("hide"), ["Listen"])
      if button("outside")?.window == nil { failures.append("Outer banner absent") }
      gesture(true, from: listen)
    default:
      guard shows("Heard 1") else { return poll() }
      return finish()
    }
    step += 1
    poll()
  }
  var retainedRotor: UIAccessibilityCustomRotor?
  var rotorPage: UIView?
  var rotorSheet: UIView?

  /// The names that Voice Control and VoiceOver get, before and after a press and a removal.
  private func checkNames(_ host: SessionView, _ snapshot: Snapshot) {
    func view(_ name: String) -> UIView? {
      host.views.values.first { $0.accessibilityIdentifier == name }
    }
    guard let play = view("play") as? UIControl, let clear = view("clear") as? UIControl,
      let next = view("next"),
      let presses = snapshot.order.first(where: { snapshot.text($0).hasSuffix(" presses") })
    else {
      failures.append("missing a control")
      return finish()
    }
    records.append([
      "names": [play, clear, next].map { $0.accessibilityUserInputLabels ?? [] },
      "voice": play.accessibilityLabel ?? "", "hint": play.accessibilityHint ?? "",
      "bare": clear.accessibilityHint == nil, "text": snapshot.text(presses),
    ])
    guard step < 2 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    (step == 1 ? play : clear).sendActions(for: .touchUpInside)
    poll()
  }
  /// What the groups heard as VoiceOver went from one element to the next. A simulator has no
  /// VoiceOver, so the check posts the notification that UIKit sends for it.
  private func checkFocus(_ host: SessionView, _ snapshot: Snapshot) {
    func node(_ name: String) -> UInt32? {
      snapshot.order.first { host.testIdentifier($0) == name }
    }
    guard let field = node("note").flatMap({ host.views[$0] }) as? UITextField,
      let log = node("log")
    else {
      failures.append("missing a control")
      return finish()
    }
    if step == 0 {
      field.becomeFirstResponder()
      field.selectAll(nil)
    }
    let range = field.selectedTextRange.map { field.offset(from: $0.start, to: $0.end) }
    records.append([
      "heard": snapshot.text(log), "editing": field.isFirstResponder, "selected": range ?? -1,
    ])
    // A move inside the group sends nothing, so it comes with the move after it.
    let moves = [["previous", "next", "page"], ["article"], ["next"], ["note"], ["page"], []]
    guard step < moves.count else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    if step == 2 {
      // Notifications between disposal and the next session must not leave the reader.
      disposeAccess(host)
      NotificationCenter.default.post(
        name: UIAccessibility.elementFocusedNotification, object: nil,
        userInfo: [UIAccessibility.focusedElementUserInfoKey: field])
      MainActor.assumeIsolated { watchAccessFocus(host) }
    }
    for name in moves[step - 1] {
      guard let id = node(name), let element = host.views[id] ?? host.accessObject(id) else {
        failures.append("no element for \(name)")
        return finish()
      }
      NotificationCenter.default.post(
        name: UIAccessibility.elementFocusedNotification, object: nil,
        userInfo: [UIAccessibility.focusedElementUserInfoKey: element])
    }
    if moves[step - 1].isEmpty {
      NotificationCenter.default.post(
        name: UIAccessibility.voiceOverStatusDidChangeNotification, object: nil)
    }
    poll()
  }
  /// The name, the value and the button trait of each button, as they change and while one saves.
  private func checkValues(_ host: SessionView, _ snapshot: Snapshot) {
    // Read the group’s children in the order UIKit exposes them.
    let elements = host.accessibleTree(nil).flatMap {
      ($0 as? NSObject)?.accessibilityElements ?? [$0]
    }
    .compactMap { $0 as? NSObject }
    let buttons = elements.filter { $0.accessibilityTraits.contains(.button) }
    guard buttons.count == 5, buttons.last is UIAccessibilityElement else {
      failures.append("only \(elements.map { $0.accessibilityLabel ?? "" })")
      return finish()
    }
    records.append([
      "values": buttons.map { $0.accessibilityValue ?? "none" },
      "names": buttons.map { $0.accessibilityLabel ?? "" },
    ])
    guard step < 4 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    (buttons[step < 3 ? 0 : 2] as? UIControl)?.sendActions(for: .touchUpInside)
    poll()
  }
  /// Where a touch of VoiceOver starts: a percentage of the width, and points from the top.
  private func checkPoints(_ host: SessionView, _ snapshot: Snapshot) {
    func view(_ name: String) -> UIView? {
      host.views.values.first { $0.accessibilityIdentifier == name }
    }
    guard let page = view("page") as? UIScrollView, let wave = view("wave"),
      let marker = view("marker"), let take = view("take"), let back = view("back"),
      let narrow = view("narrow"), let route = view("route"),
      let screen = host.window?.screen,
      let presses = snapshot.order.first(where: { snapshot.text($0).contains(" presses") })
    else {
      failures.append("missing a control")
      return finish()
    }
    host.layoutIfNeeded()
    func points() -> [[Double]] {
      [wave, marker, take, back].map { view in
        let point = view.accessibilityActivationPoint
        let frame = view.convert(view.bounds, to: screen.coordinateSpace)
        let share = (point.x - frame.minX) / frame.width * 100
        return [share, point.y - frame.minY].map { Double(($0 * 10).rounded() / 10) }
      }
    }
    let before = points()
    guard host.accessibleTree(nil).contains(where: { $0 as? UIView === page }),
      let group = page.accessibilityElements?.first as? NSObject,
      let clip = group.accessibilityElements?.first as? UIAccessibilityElement,
      clip.accessibilityLabel == "Clip",
      let id = snapshot.order.first(where: { snapshot.name($0) == "Clip" }),
      let flat = host.baseAccessibility(id, forAutomation: true, inside: false).first
        as? UIAccessibilityElement
    else {
      failures.append("missing viewless clip")
      return finish()
    }
    func checkLocations(
      _ element: NSObject, _ frame: CGRect, _ sources: [String], _ targets: [String]
    ) {
      let drags = element.accessibilityDragSourceDescriptors ?? []
      let drops = element.accessibilityDropPointDescriptors ?? []
      let expected =
        [
          CGPoint(x: frame.midX, y: frame.midY), CGPoint(x: frame.midX, y: frame.minY),
        ].prefix(sources.count)
        + [0.05, 0.95].prefix(targets.count).map {
          CGPoint(x: frame.minX + frame.width * $0, y: frame.midY)
        }
      let actual = (drags + drops).compactMap {
        $0.view?.convert($0.point, to: screen.coordinateSpace)
      }
      if drags.map(\.name) != sources || drops.map(\.name) != targets
        || (element === wave && !(drags + drops).allSatisfy { $0.view === wave })
        || !actual.elementsEqual(
          expected,
          by: {
            abs($0.x - $1.x) < 0.1 && abs($0.y - $1.y) < 0.1
          })
      {
        failures.append(
          "wrong locations for \(element.accessibilityLabel ?? "") at step \(step): \(actual), expected \(expected)"
        )
      }
    }
    let recording = wave.accessibilityFrame
    let strip = clip.accessibilityFrame
    func checkBoth(_ offset: CGFloat) {
      checkLocations(
        wave, recording.offsetBy(dx: 0, dy: -offset), step < 2 ? ["Clip", "Handle"] : [],
        ["Insert before", "Insert after"])
      for element in [clip, flat] {
        checkLocations(
          element, strip.offsetBy(dx: 0, dy: -offset), step < 2 ? ["Lift"] : [],
          step < 2 ? ["Before", "After"] : [])
      }
    }
    checkBoth(0)
    let top = wave.accessibilityActivationPoint.y
    page.contentOffset.y += 20
    checkBoth(20)
    if points() != before || abs(wave.accessibilityActivationPoint.y - top + 20) > 0.1 {
      failures.append("a scroll at step \(step) leaves the point behind")
    }
    if step == 0 {
      // Keep the same descriptors through a bounds change without a scene revision.
      let drags = wave.accessibilityDragSourceDescriptors ?? []
      let drops = wave.accessibilityDropPointDescriptors ?? []
      let saved = wave.bounds
      wave.bounds.size.width = 120
      if drags.map(\.point) != [CGPoint(x: 60, y: 30), CGPoint(x: 60, y: 0)]
        || drops.map(\.point) != [CGPoint(x: 6, y: 30), CGPoint(x: 114, y: 30)]
      {
        failures.append("retained drag or drop locations did not resize")
      }
      wave.bounds = saved
      let frame = clip.accessibilityFrameInContainerSpace
      let ends = clip.accessibilityDropPointDescriptors ?? []
      clip.accessibilityFrameInContainerSpace.size.width = 120
      if ends.map(\.point) != [6, 114].map({ CGPoint(x: frame.minX + $0, y: frame.midY) }) {
        failures.append("retained viewless destinations did not resize")
      }
      clip.accessibilityFrameInContainerSpace = frame
      let listing = clip.accessibilityContainer as? UIView
      // While the tree is built, UIKit sees the nearest parent but the frame is in the list.
      clip.accessibilityContainer = wave
      if ends.first?.view !== listing {
        failures.append("used the parent instead of the listing view")
      }
      clip.accessibilityContainer = nil
      if ends.first?.view != nil { failures.append("retained a detached destination") }
      clip.accessibilityContainer = listing
    }
    // The control starts after a word, and its second line at the edge of the paragraph.
    let start = route.accessibilityActivationPoint
    let link = route.convert(route.bounds, to: screen.coordinateSpace)
    records.append([
      "points": before, "width": Double(wave.bounds.width), "text": snapshot.text(presses),
      "route": [start.x - link.minX > 20, abs(start.y - link.minY - 4) < 1],
    ])
    guard step < 3 else { return finish() }
    let control = [wave, back, narrow][step]
    waitingFor = snapshot.header.revision
    step += 1
    if !control.accessibilityActivate() { failures.append("no press at step \(step)") }
    poll()
  }
  private func checkRadioSize(_ host: SessionView, _ snapshot: Snapshot) {
    func button(_ title: String) -> UIButton? {
      host.views.values.first { $0 is UIButton && $0.accessibilityLabel == title } as? UIButton
    }
    guard let write = button("Write"), let picker = hitControl(write) as? UISegmentedControl,
      picker.numberOfSegments == 3, picker.selectedSegmentIndex == (step == 2 ? 2 : 1),
      let resize = button("Resize")
    else {
      failures.append("unexpected picker or selection at step \(step)")
      return finish()
    }
    guard let one = button("One"), let two = button("Two"),
      let group = UInt32(exactly: snapshot.parent(UInt32(one.tag)))
    else {
      failures.append("missing requirement on the Default group")
      return finish()
    }
    if step == 0 {
      // Reapply the same dirty group twice while its buttons cannot join.
      let pipe = Pipe()
      let saved = dup(STDERR_FILENO)
      precondition(saved >= 0 && dup2(pipe.fileHandleForWriting.fileDescriptor, STDERR_FILENO) >= 0)
      MainActor.assumeIsolated {
        for alpha: CGFloat in [0.5, 0.5, 1, 0.5, 1] {
          one.alpha = alpha
          applyRadioGroups(host, snapshot, false, [], [group])
        }
      }
      precondition(dup2(saved, STDERR_FILENO) >= 0)
      close(saved)
      pipe.fileHandleForWriting.closeFile()
      let log = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
      let warnings = log.split(separator: "\n").filter {
        $0.contains("Default requires segmented-control")
      }
      if warnings.count != 2 { failures.append("expected two distinct fallbacks, got \(log)") }
    }
    if (1...3).contains(step) {
      if hitControl(one) !== one || hitControl(two) !== two {
        failures.append("different bound sizes should split the picker")
      }
    } else if let defaults = hitControl(one) as? UISegmentedControl {
      if hitControl(two) !== defaults || defaults.numberOfSegments != 2 {
        failures.append("omitted and regular sizes should share a picker")
      }
    } else {
      failures.append("missing default picker")
    }
    guard let short = button("Short"), hitControl(short) === short,
      let mixed = UInt32(exactly: snapshot.parent(UInt32(short.tag))),
      snapshot.segmentFallback(mixed) == nil
    else {
      failures.append("mixed sizes need separate buttons")
      return finish()
    }
    guard let up = button("Up"), let clipped = hitControl(up) as? UISegmentedControl,
      let left = button("Left"), let compact = hitControl(left) as? UISegmentedControl
    else {
      failures.append("missing short or compact picker")
      return finish()
    }
    if clipped.bounds.height != 36 || clipped.frame.midY != up.frame.midY {
      failures.append("short picker \(clipped.frame), button \(up.frame)")
    }
    if compact.bounds.height != min(left.bounds.height, compact.intrinsicContentSize.height) {
      failures.append("compact picker \(compact.frame), button \(left.frame)")
    }
    guard let day = button("Day"), let tall = hitControl(day) as? UISegmentedControl,
      tall.bounds.height == 48, day.bounds.height >= 48
    else {
      failures.append("expected a 48-point picker for a size from state")
      return finish()
    }
    let regular = picker.intrinsicContentSize.height
    if let first = records.first?["identities"] as? UISegmentedControl, first !== picker {
      failures.append("replaced the picker")
    }
    records.append([
      "height": picker.bounds.height, "row": write.bounds.height, "identities": picker,
    ])
    guard picker.bounds.height == ((1...3).contains(step) ? 48 : regular),
      picker.frame.midY == write.frame.midY, picker.bounds.height <= write.bounds.height
    else {
      failures.append(
        "wrong picker geometry at step \(step): \(picker.frame), button \(write.frame)")
      return finish()
    }
    guard step < 4 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    if step == 2 || step == 3 {
      picker.selectedSegmentIndex = step == 2 ? 2 : 1
      picker.sendActions(for: .valueChanged)
    } else {
      resize.sendActions(for: .touchUpInside)
    }
    poll()
  }

  private func checkItems(_ host: SessionView, _ snapshot: Snapshot) {
    let groups = host.accessibilityElements as? [NSObject] ?? []
    guard groups.map({ $0.accessibilityLabel }) == ["Fruits", "Folders", "Seats"],
      groups.map({ $0.accessibilityContainerType }) == [.list, .list, .semanticGroup],
      let list = groups.first,
      let items = list.accessibilityElements as? [NSObject],
      items.map({ $0.accessibilityLabel }) == ["Apple", "Banana", "Cherry"],
      items.allSatisfy({ $0.isAccessibilityElement && !$0.accessibilityTraits.contains(.button) })
    else {
      failures.append("expected Fruits, Folders and Seats with three options in Fruits")
      return finish()
    }
    let selected = items.filter { $0.accessibilityTraits.contains(.selected) }
    records.append(["selected": selected.compactMap { $0.accessibilityLabel }])
    guard items.map({ $0.accessibilityTraits.contains(.notEnabled) }) == [true, false, false] else {
      failures.append("expected only Apple to be disabled")
      return finish()
    }
    for (group, name) in zip(groups.dropFirst(), ["Projects", "A1"]) {
      guard let members = group.accessibilityElements as? [NSObject], members.count == 1,
        members[0].accessibilityLabel == name, members[0].isAccessibilityElement,
        members[0].accessibilityTraits.contains(.selected)
      else {
        failures.append("expected one selected item named \(name)")
        return finish()
      }
    }
    guard step == 0 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    guard items[2].accessibilityActivate() else {
      failures.append("Cherry refused activation")
      return finish()
    }
    poll()
  }

  private func checkSidebar(_ host: SessionView, _ snapshot: Snapshot) {
    guard #available(iOS 18.0, *) else {
      failures.append("expanded status requires iOS 18")
      return finish()
    }
    func arrow(_ view: UIView) -> UIImageView? {
      guard !view.isHidden, view.alpha > 0 else { return nil }
      if let image = view as? UIImageView, image.image != nil { return image }
      return view.subviews.compactMap(arrow).first
    }
    host.layoutIfNeeded()
    var next: UIControl?
    for name in ["favorites", "recent"] {
      let rtl = name == "recent"
      let open = step == 0 || (rtl && step == 1)
      guard
        let button = host.views.values.first(where: { $0.accessibilityIdentifier == name })
          as? UIControl,
        button.accessibilityExpandedStatus == (open ? .expanded : .collapsed),
        let cell = button.subviews.first(where: { $0 is UICollectionViewListCell })
          as? UICollectionViewListCell, cell.window != nil, !cell.isHidden, cell.alpha > 0,
        cell.accessibilityElementsHidden, !cell.isUserInteractionEnabled,
        !cell.bounds.isEmpty, button.bounds.contains(cell.frame),
        cell.configurationState.isExpanded == open, cell.accessories.count == 1,
        let image = arrow(cell), !image.bounds.isEmpty,
        (abs(image.transform.b) > 0.99) == open,
        button.bounds.contains(image.convert(image.bounds, to: button)),
        (image.convert(image.bounds, to: button).midX < button.bounds.midX) == rtl
      else {
        failures.append("missing or incorrect \(name) disclosure at step \(step)")
        return finish()
      }
      if step == (rtl ? 1 : 0) { next = button }
      if step == 2 {
        MainActor.assumeIsolated {
          syncSectionAccessory(button as UIView, snapshot, UInt32(button.tag), 0)
        }
        if cell.superview != nil { failures.append("stale indicator") }
      }
    }
    guard let next else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    next.sendActions(for: .touchUpInside)
    poll()
  }

  /// The state that VoiceOver reads, the side of the chevron, and the lines in the card.
  private func checkDisclosure(_ host: SessionView, _ snapshot: Snapshot) {
    func view(_ name: String) -> UIView? {
      host.views.values.first { $0.accessibilityIdentifier == name }
    }
    guard #available(iOS 18.0, *), let label = view("label") as? UIControl,
      let terms = view("terms"), let plain = view("plain"), let flip = view("flip"),
      let note = UInt32(exactly: snapshot.parent(UInt32(label.tag))),
      let card = UInt32(exactly: snapshot.parent(note)),
      let title = snapshot.node(snapshot.children(UInt32(label.tag))[0])
    else {
      failures.append("missing a control")
      return finish()
    }
    host.layoutIfNeeded()
    let status = { (view: UIView) in view.accessibilityExpandedStatus.rawValue }
    func chevron(_ view: UIView) -> UIView {
      host.views[snapshot.children(UInt32(view.tag)).last!]!
    }
    let mirrored = [label, terms].map {
      chevron($0).effectiveUserInterfaceLayoutDirection == .rightToLeft
    }
    let layer = host.layers[card] ?? host.views[card]?.layer
    let lines = layer?.sublayers?.compactMap { ($0 as? CAShapeLayer)?.path?.boundingBoxOfPath }
    let inset = lines?.first?.minX == title.frame.minX
    records.append([
      "states": [label, terms, plain, flip].map(status),
      "traits": label.accessibilityTraits.contains(.button),
      "trails": [
        chevron(label).frame.midX > label.bounds.midX,
        chevron(terms).frame.midX < terms.bounds.midX,
      ],
      "mirrored": mirrored,
      "inset": inset,
    ])
    guard step == 0 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    label.sendActions(for: .touchUpInside)
    poll()
  }
  private func checkTabHints(_ host: SessionView, _ snapshot: Snapshot) {
    guard
      let controller = host.window?.rootViewController?.children.compactMap({
        $0 as? UITabBarController
      }).first,
      let items = controller.tabBar.items, items.count == 3
    else {
      failures.append("missing native tab bar")
      return finish()
    }
    let item = items[0]
    let initial = "Resumes your last session"
    let hint: String? = [initial, initial, "Starts a new session", nil][step]
    if items[1].title != (step == 0 ? "Saved" : "Bookmarks") {
      failures.append("wrong sibling title at step \(step)")
    }
    var matches = item.accessibilityHint == hint
    if #available(iOS 18.0, *) {
      let tab = controller.tabs[0]
      matches = matches && tab.accessibilityHint == hint
      if tab.title != "Review" || tab.accessibilityLabel != "Review" || tab.badgeValue != "12"
        || controller.selectedTab !== tab || controller.tabs[1].accessibilityHint != nil
      {
        failures.append("wrong selected tab, name, badge or sibling hint")
      }
    }
    if !matches { failures.append("wrong tab hint at step \(step)") }
    if item.title != "Review" || item.accessibilityLabel != "Review" || item.badgeValue != "12"
      || controller.tabBar.selectedItem !== item || items[1].accessibilityHint != nil
    {
      failures.append("wrong selected item, name, badge or sibling hint")
    }
    let identity = ObjectIdentifier(item)
    if let first = records.first?["identities"] as? ObjectIdentifier, first != identity {
      failures.append("hint change replaced the selected item")
    }
    records.append([
      "step": step, "hint": item.accessibilityHint ?? "", "badge": item.badgeValue ?? "",
      "title": item.title ?? "", "sibling": items[1].title ?? "", "identities": identity,
    ])
    guard step < 3 else { return finish() }
    let id = "filter-\(step + 1)"
    guard
      let button = host.views.values.first(where: { $0.accessibilityIdentifier == id })
        as? UIControl
    else {
      failures.append("missing \(id)")
      return finish()
    }
    waitingFor = snapshot.header.revision
    step += 1
    button.sendActions(for: .touchUpInside)
    poll()
  }
  private var plot: UIAccessibilityElement?
  private var groups: [NSObject] = []
  /// A group whose texts are its name is one item. A control inside makes it a container.
  private func checkGroups(_ objects: [NSObject]) {
    let found = ["Today, \(step + 2) tasks", "Errands"].compactMap { name in
      objects.first { $0.accessibilityLabel?.hasPrefix(name) == true }
    }
    guard found.count == 2, found[0] is UIAccessibilityElement, found[1] is UIView else {
      return failures.append("missing merged group at step \(step)")
    }
    if step == 0 { groups = found }
    for (group, holdsButton) in zip(found, [false, step == 1]) {
      let name = "\(group.accessibilityLabel!) at step \(step)"
      let inside = (group.accessibilityElements ?? []).compactMap {
        ($0 as? NSObject)?.accessibilityLabel
      }
      if group.isAccessibilityElement == holdsButton
        || group.accessibilityTraits.contains(.staticText) == holdsButton
        || (group.accessibilityContainerType == .semanticGroup) != holdsButton
        || inside != (holdsButton ? ["Open"] : [])
      {
        failures.append("\(name): element \(group.isAccessibilityElement), holds \(inside)")
      }
      if !groups.contains(where: { $0 === group }) { failures.append("replaced \(name)") }
    }
  }
  /// UIKit looks inside a listed view that is no element, so nothing in it may be listed too.
  private func checkOnce(_ objects: [NSObject]) {
    for case let view as UIView in objects where !view.isAccessibilityElement {
      let inside = objects.compactMap { $0 as? UIView }
        .filter { $0 !== view && $0.isDescendant(of: view) }
      if let first = inside.first {
        let name = first.accessibilityLabel ?? "row"
        failures.append("\(type(of: view)) and its \(name) are listed at step \(step)")
      }
    }
  }
  private func inlineElements(_ container: NSObject) -> [NSObject] {
    let items = (container.accessibilityElements ?? []).compactMap { $0 as? NSObject }
    checkOnce(items)
    return items.flatMap { item in
      item is UIScrollView && !item.isAccessibilityElement ? inlineElements(item) : [item]
    }
  }
  private var listen: UIAccessibilityCustomAction?
  /// The sentence and the viewless link offer the button's press until it is disabled, and
  /// again from the button that replaces it. Returns whether the press has been published.
  private func checkActions(_ host: SessionView, _ snapshot: Snapshot) -> Bool {
    let objects = inlineElements(host)
    let owners = ["Example sentence", "Speed"].compactMap { name in
      objects.first { $0.accessibilityLabel == name }
    }
    let player = objects.compactMap(\.accessibilityLabel).first {
      ["Playing", "Paused"].contains($0)
    }
    let expected = [["Listen"], [], ["Listen again"]][step]
    func names(_ element: NSObject) -> [String] {
      (element.accessibilityCustomActions ?? []).map(\.name)
    }
    // A swipe row and a reorder handle keep their own actions after the named ones.
    for (label, own) in [("Message", step == 0 ? "Pin" : "Unpin"), ("Move a", "Move down")] {
      let found = objects.first { $0.accessibilityLabel == label }.map(names)
      if found != expected + [own] {
        failures.append("\(label) offers \(found ?? []) at step \(step)")
      }
    }
    let offered = owners.map(names)
    if offered != [expected, expected] || owners.last is UIView {
      failures.append("actions \(offered) at step \(step)")
    }
    if step == 0, listen == nil, let action = owners.first?.accessibilityCustomActions?.first {
      checkSpinbutton(objects, offering: expected)
      listen = action
      waitingFor = host.snapshot?.header.revision ?? snapshot.header.revision
      if player != "Paused" || action.actionHandler?(action) != true {
        failures.append("Listen refused while \(player ?? "-")")
      }
      return false
    }
    if player != "Playing" { failures.append("\(player ?? "-") at step \(step)") }
    if step > 0, let listen, listen.actionHandler?(listen) != false {
      failures.append("a stale action pressed at step \(step)")
    }
    return true
  }
  /// VoiceOver reads the value again as soon as an adjustment returns.
  private func checkSpinbutton(_ objects: [NSObject], offering actions: [String]) {
    guard let boxes = objects.first(where: { $0.accessibilityLabel == "Boxes" }),
      boxes.isAccessibilityElement, boxes.accessibilityTraits.contains(.adjustable)
    else { return failures.append("Boxes is not adjustable") }
    var values = [boxes.accessibilityValue]
    boxes.accessibilityIncrement()
    values.append(boxes.accessibilityValue)
    let named = (boxes.accessibilityCustomActions ?? []).map(\.name)
    if values != ["2 boxes", "3"] || named != actions
      || objects.contains(where: { $0.accessibilityLabel == "Quantity" })
    {
      failures.append("Boxes reads \(values) and offers \(named)")
    }
  }
  /// A name with `<>` around the letters that VoiceOver spells and `{}` around the punctuation
  /// that it says.
  private func speech(_ element: NSObject) -> String {
    guard let label = element.accessibilityAttributedLabel else { return "" }
    var said = ""
    let all = NSRange(location: 0, length: label.length)
    label.enumerateAttributes(in: all) { attributes, range, _ in
      let words = (label.string as NSString).substring(with: range)
      if attributes[.accessibilitySpeechSpellOut] != nil {
        said += "<\(words)>"
      } else if attributes[.accessibilitySpeechPunctuation] != nil {
        said += "{\(words)}"
      } else {
        said += words
      }
    }
    return said
  }
  /// The list reuses the view of the spelled word for the sentence of the next step. The card
  /// loses its history in the last step.
  private func checkSpeech(_ objects: [NSObject]) {
    let said = objects.map(speech)
    let word = step == 1 ? "A cat sat" : "<cat>"
    for name in [word, "Let’s eat, {Grandma!}"] where !said.contains(name) {
      failures.append("\(name) is not said at step \(step)")
    }
    let card = objects.first { $0.accessibilityLabel == "猫, Cat" }
    let content = (card as? AXCustomContentProvider)?.accessibilityCustomContent ?? []
    let details = content.map { "\($0.label): \($0.value)" }
    if card.map(speech) != (step == 1 ? "猫, Cat" : "猫, <Cat>")
      || details != [["Seen: 12 times"], ["Seen: 13 times"], []][step]
      || objects.contains(where: { $0.accessibilityLabel == "Seen" })
    {
      failures.append("the card reads \(card.map(speech) ?? "-") with \(details) at step \(step)")
    }
    // Only the speech of this box changes. It stays in its place, so its name is not written again.
    let box = objects.first { $0.accessibilityLabel == "Say cat" }.map(speech)
    if box != (step == 1 ? "Say cat" : "<Say cat>") {
      failures.append("the box reads \(box ?? "-") at step \(step)")
    }
  }
  private func checkInline(_ host: SessionView, _ snapshot: Snapshot) {
    guard let window = host.window else { return poll() }
    window.layoutIfNeeded()
    guard checkActions(host, snapshot) else { return poll() }
    let description: String? = ["Uses the default time", "Uses your chosen time", nil][step]
    let first = records.first?["identities"] as? [NSObject] ?? []
    for case let element as UIAccessibilityElement in first
    where element.accessibilityHint != (element.accessibilityLabel == "Report" ? nil : description)
    {
      failures.append("stale hint on \(element.accessibilityLabel ?? "-") at step \(step)")
    }
    if step == 2 && plot?.accessibilityHint != nil { failures.append("held plot has stale hint") }
    let objects = inlineElements(host)
    checkSpeech(objects)
    let charts = objects.filter { $0.accessibilityLabel == "Chart" }
    if charts.count != 1 || !charts[0].isAccessibilityElement
      || !charts[0].accessibilityTraits.contains(.image)
      || objects.contains(where: { $0.accessibilityLabel == "Example" })
    {
      failures.append("Chart must be a single image with no separate text stop")
    }
    let elements = objects.compactMap { $0 as? UIView }
    func element(_ id: String) -> UIView? {
      let matches = elements.filter {
        $0.accessibilityIdentifier == id && $0.isAccessibilityElement
      }
      return matches.count == 1 ? matches.first : nil
    }
    guard let line = element("line"), let guide = element("guide"),
      let filter = element("standalone"), let advance = element("advance"),
      let button = element("inline"), let counter = element("counter") as? UILabel,
      let wrapped = element("wrapped"), let link = element("map"),
      let actions = element("actions"), let more = element("more"),
      let plain = element("plain"), let clamped = element("clamped"),
      let partial = element("partial"), let route = element("route"),
      let hidden = clamped.subviews.first(where: { $0 is UIControl }),
      let scroll = host.views.values.first(where: { $0.accessibilityIdentifier == "reader" })
        as? UIScrollView
    else {
      failures.append("missing or duplicate inline element")
      return finish()
    }
    if #available(iOS 18, *) {
      let middle = element("middle")
      if let middle, let passage = middle.superview {
        for key in [\UIView.isHidden, \UIView.accessibilityElementsHidden] {
          passage[keyPath: key] = true
          if wrapped.accessibilityNextTextNavigationElement as? UIView !== actions
            || actions.accessibilityPreviousTextNavigationElement as? UIView !== wrapped
          {
            failures.append("hidden paragraph in reading order")
          }
          passage[keyPath: key] = false
        }
      }
      let order = [wrapped, middle, actions].compactMap { $0 }
      if order.count != (step == 0 ? 3 : 2) {
        failures.append("wrong paragraph count at step \(step)")
      }
      for (index, paragraph) in order.enumerated() {
        let previous = index == 0 ? nil : order[index - 1]
        let next = index + 1 == order.count ? nil : order[index + 1]
        if paragraph.accessibilityNextTextNavigationElement as? UIView !== next
          || paragraph.accessibilityPreviousTextNavigationElement as? UIView !== previous
        {
          failures.append("wrong neighbours for paragraph \(index) at step \(step)")
        }
      }
    }
    let hint = step == 0 ? "Shows only favorites" : "Shows all items"
    if filter.accessibilityLabel != "Favorites" || filter.accessibilityHint != hint {
      failures.append("Expected Favorites with hint ‘\(hint)’ at step \(step)")
    }
    if advance.accessibilityHint != (step == 0 ? "Adds one" : nil) {
      failures.append("Wrong Advance hint at step \(step)")
    }
    guard let toggle = element("reminder") as? UISwitch,
      let field = element("name") as? UITextField,
      let star = element("star") as? UIImageView,
      let chart = charts.first as? UIAccessibilityElement,
      let details = objects.first(where: { $0.accessibilityLabel == "Details" })
        as? UIAccessibilityElement,
      let metric = element("metric"), let forecast = element("forecast"),
      let group = objects.first(where: { $0.accessibilityLabel == "Report" })
        as? UIAccessibilityElement,
      let graph = objects.first(where: { $0.accessibilityLabel == "Plot" })
    else {
      failures.append("missing switch, field, image, viewless element or list label")
      return finish()
    }
    for (control, label) in [
      (guide, "guide"), (toggle, "Daily reminder"), (field, "Name"), (star, "Star"),
      (chart, "Chart"), (details, "Details"),
    ] {
      if control.accessibilityLabel != label || control.accessibilityHint != description {
        failures.append(
          "\(label) at step \(step): label \(control.accessibilityLabel ?? "-"), hint \(control.accessibilityHint ?? "-")"
        )
      }
    }
    if metric.accessibilityHint != (step == 0 ? description : nil) {
      failures.append("wrong hint on recycled label at step \(step)")
    }
    if !toggle.isOn || field.text != "Draft" { failures.append("switch or editor value changed") }
    checkGroups(objects)
    if step == 0 { plot = graph as? UIAccessibilityElement }
    if forecast.accessibilityHint != (step == 0 ? "Details" : nil) {
      failures.append("wrong hint on retained forecast at step \(step)")
    }
    if !group.isAccessibilityElement
      || group.accessibilityHint != (step == 0 ? "Read" : nil)
    {
      failures.append("wrong retained container at step \(step)")
    }
    if graph.accessibilityHint != description || (step == 1 ? !(graph is UIView) : graph !== plot) {
      failures.append(
        "wrong plot at step \(step), \(type(of: graph)), hint \(graph.accessibilityHint ?? "-")")
    }
    let held: [NSObject] = [guide, toggle, field, star, chart, details, metric, forecast, group]
    for (original, current) in zip(first, held) where original !== current {
      failures.append("replaced \(current.accessibilityLabel ?? "-") at step \(step)")
    }
    func checkHit(_ point: CGPoint, _ expected: UIView, _ name: String) {
      let selector = NSSelectorFromString("_accessibilityHitTest:withEvent:")
      guard window.responds(to: selector) else {
        failures.append("accessibility hit testing unavailable")
        return
      }
      typealias Hit =
        @convention(c) (UIWindow, Selector, CGPoint, UIEvent?) -> Unmanaged<AnyObject>?
      let hit = unsafeBitCast(window.method(for: selector), to: Hit.self)(
        window, selector, point, nil)?.takeUnretainedValue()
      if hit !== expected {
        failures.append(
          "accessibility missed \(name): \((hit as? UIView)?.accessibilityIdentifier ?? "nil")")
      }
    }
    for paragraph in [line, plain, wrapped, actions] {
      let point = paragraph.convert(CGPoint(x: 4, y: 9), to: window)
      checkHit(point, paragraph, paragraph.accessibilityIdentifier!)
      if window.hitTest(point, with: nil) === paragraph {
        failures.append("paragraph captured a plain word")
      }
    }
    for control in [guide, button] {
      if !control.isDescendant(of: scroll) || !scroll.touchesShouldCancel(in: control) {
        failures.append("scroll cannot cancel \(control.accessibilityIdentifier!)")
      }
    }
    let ellipsis = clamped.convert(CGPoint(x: 106, y: 10), to: window)
    if step == 0 {
      checkHit(ellipsis, clamped, "ellipsis")
      if !hidden.frame.isEmpty || hidden.isAccessibilityElement || elements.contains(hidden)
        || window.hitTest(ellipsis, with: nil) === hidden || hidden.accessibilityActivate()
      {
        failures.append("truncated link remains live at \(hidden.frame)")
      }
    } else if element("hidden") !== hidden || hidden.frame.width <= 10 {
      failures.append("link did not return after widening")
    }
    let tail = partial.convert(CGPoint(x: 106, y: 10), to: window)
    checkHit(tail, partial, "partial ellipsis")
    if route.frame.width <= 10 || window.hitTest(tail, with: nil) === route {
      failures.append("partial link includes the ellipsis at \(route.frame)")
    }
    let before = link.frame
    host.frameView(link, .zero)
    window.layoutIfNeeded()
    if link.frame != before { failures.append("retained span lost its inline frame") }
    for (control, owner, name) in [
      (guide, line, "guide"), (button, line, "add one"), (link, wrapped, "park directions"),
      (more, actions, "adding another one"),
    ] {
      let frame = control.accessibilityFrame
      if control.accessibilityLabel != name || frame.width <= 10 || frame.height <= 10
        || !owner.accessibilityFrame.insetBy(dx: -1, dy: -1).contains(frame)
      {
        failures.append("\(name) frame \(frame), label \(control.accessibilityLabel ?? "")")
      }
      let point = window.convert(
        control.accessibilityActivationPoint, from: window.screen.coordinateSpace)
      checkHit(point, control, name)
      if window.hitTest(point, with: nil) !== control { failures.append("missed \(name)") }
    }
    if !guide.accessibilityTraits.contains(.link) || !button.accessibilityTraits.contains(.button)
      || guide.accessibilityFrame.minX <= line.accessibilityFrame.minX
      || button.accessibilityFrame.minX <= guide.accessibilityFrame.maxX
    {
      failures.append("incorrect inline roles or order")
    }
    if (link.accessibilityFrame.height > line.accessibilityFrame.height * 1.5) != (step == 0)
      || more.accessibilityFrame.height < line.accessibilityFrame.height * 1.5
    {
      failures.append("wrapped bounds did not follow the paragraph width")
    }
    if step == 0 {
      let prefix = wrapped.convert(CGPoint(x: 4, y: 9), to: window)
      if window.hitTest(prefix, with: nil) === link { failures.append("link stole the prefix") }
      let path = link.accessibilityPath ?? UIBezierPath(rect: link.accessibilityFrame)
      let screen = window.screen.coordinateSpace
      let second = wrapped.convert(CGPoint(x: 4, y: 30), to: window)
      checkHit(second, link, "directions")
      if #available(iOS 18.0, *) {
        for (point, target) in [(prefix, wrapped), (second, link)] {
          let local = wrapped.convert(point, from: window)
          if wrapped.accessibilityHitTest(local, event: nil) as? UIView !== target {
            failures.append("paragraph missed \(target.accessibilityIdentifier!)")
          }
        }
      }
      if path.contains(window.convert(prefix, to: screen))
        || !path.contains(link.accessibilityActivationPoint)
        || !path.contains(window.convert(second, to: screen))
      {
        failures.append("wrapped link must include both words and exclude See")
      }
    }
    if counter.text != "Count: \(step)" { failures.append("wrong count after activation") }
    var frames: [String: String] = [:]
    frames["hidden"] = NSCoder.string(for: hidden.accessibilityFrame)
    for view in [line, guide, button, wrapped, link, actions, more, route] {
      frames[view.accessibilityIdentifier!] = NSCoder.string(for: view.accessibilityFrame)
    }
    records.append(["step": step, "frames": frames, "identities": held])
    guard failures.isEmpty, step < 2 else { return finish() }
    waitingFor = snapshot.header.revision
    step += 1
    let target = step == 1 ? button : element("text-button")
    guard target?.accessibilityActivate() == true else {
      failures.append("activation refused at step \(step)")
      return finish()
    }
    poll()
  }
  private func measureVisibility(_ host: SessionView, _ snapshot: Snapshot) {
    if step == 1 || step == 4 {
      let count = step == 1 ? 8 : 64
      let expected = Set((0..<count).map { "Retained \($0)" })
      let retained = Set(host.views.values.compactMap { ($0 as? UILabel)?.text }).intersection(
        expected)
      let reads = host.revisionWork["hidden-read"]?.count ?? 0
      let publications = snapshot.header.revision - waitingFor
      let leaves = Set(
        host.views.compactMap { id, view in
          ((view as? UILabel)?.text).map(expected.contains) == true ? id : nil
        })
      let visits = (host.revisionWork["hidden-visit"] ?? []).filter(leaves.contains).count
      // The affected controls and their ancestor paths fit under 42 reads.
      if visibilityResize && (visits != count || publications != 1 || retained.count != count) {
        failures.append(
          "combined resize and hide with \(count) leaves: \(visits) visits, \(publications) publications"
        )
      } else if !visibilityResize
        && (retained.count != count || !(1...42).contains(reads) || publications != 1)
      {
        failures.append(
          "hidden work with \(count) retained: \(reads) reads, \(publications) publications, \(retained.count) retained"
        )
      }
      records.append([
        "retained": retained.count, "reads": reads, "publications": publications, "visits": visits,
        "milliseconds": (CACurrentMediaTime() - visibilityStarted) * 1000,
      ])
    }
    if step == 4 { return finish() }
    let resize = "Resize and hide retained rows"
    let name =
      (visibilityResize
      ? [resize, "Restore retained rows", "Retain more", resize]
      : ["Hide rows", "Show rows", "Retain more", "Hide rows"])[step]
    guard
      let control = host.views.first(where: {
        snapshot.name($0.key) == name && $0.value is UIControl
      })?.value as? UIControl
    else {
      failures.append("visibility work needs the control \(name)")
      return finish()
    }
    guard hitControl(control) === control else {
      failures.append("visibility control \(name) is not hittable")
      return finish()
    }
    step += 1
    waitingFor = snapshot.header.revision
    visibilityStarted = CACurrentMediaTime()
    control.sendActions(for: .touchUpInside)
    poll()
  }

  /// Each node's element: its view, or the element answering for it.
  func identities(_ host: SessionView) -> [UInt32: ObjectIdentifier] {
    var out: [UInt32: ObjectIdentifier] = [:]
    for (id, view) in host.views { out[id] = ObjectIdentifier(view) }
    for (id, held) in host.accessObjects { out[id] = ObjectIdentifier(held.1) }
    return out
  }
  func difference(_ a: [[String: Any]], _ b: [[String: Any]]) -> String {
    func lines(_ rows: [[String: Any]], _ depth: Int) -> [String] {
      rows.flatMap { r -> [String] in
        var r = r
        let kids = r.removeValue(forKey: "children") as? [[String: Any]] ?? []
        let text = r.keys.sorted().map { "\($0)=\(r[$0]!)" }.joined(separator: " ")
        return [String(repeating: "  ", count: depth) + text] + lines(kids, depth + 1)
      }
    }
    let (x, y) = (lines(a, 0), lines(b, 0))
    let at = (0..<min(x.count, y.count)).first { x[$0] != y[$0] } ?? min(x.count, y.count)
    return
      "exact3 \(at < x.count ? x[at] : "(nothing)") | hand-built \(at < y.count ? y[at] : "(nothing)")"
  }
  func finish() {
    guard let host = host else { return }
    if NSArray(array: host.announcements) != NSArray(array: reference?.announcements ?? []) {
      failures.append(
        "announcements: exact3 \(host.announcements) | hand-built \(reference?.announcements ?? [])"
      )
    }
    let report: [String: Any] = [
      "failures": failures, "seed": host.seed, "system": UIDevice.current.systemVersion,
      "steps": records.map { $0.filter { $0.key != "identities" } },
      "announcements": host.announcements,
    ]
    do {
      let data = try JSONSerialization.data(
        withJSONObject: report, options: [.sortedKeys, .prettyPrinted])
      try data.write(
        to: FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
          .appendingPathComponent("accessibility.json"), options: .atomic)
    } catch { NSLog("accessibility report refused: %@", String(describing: error)) }
  }
}

private func checkListActions(_: AccessibilityChecks, _: some UIView, _: Snapshot) {
  preconditionFailure("The list menu fixture must link its checks")
}

private func watchAccessFocus(_: some UIView) {}

private func syncSectionAccessory(_: some UIView, _: Snapshot, _: UInt32, _: UInt32) {}
