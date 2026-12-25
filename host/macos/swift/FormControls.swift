import AppKit

@discardableResult func postMacControlValue(
  host: SessionView?, nodeId: UInt32, value: String, emitChange: Bool = true
) -> Bool {
  guard let host, let session = host.session, let snapshot = host.snapshot,
    let node = snapshot.node(nodeId)
  else { return false }
  let target = ExactSceneTarget(
    revision: snapshot.header.revision, node: nodeId, generation: node.generation)
  let input = postAppNativeEvent(
    session, target, SceneNativeEvent.controlinput.rawValue, value, snapshot)
  let change =
    !emitChange
    || postAppNativeEventWithRequest(
      session, target, SceneNativeEvent.controlchange.rawValue,
      macTracksSelectPicks ? UInt64(node.kind) : 0, value, snapshot)
  host.take()
  return input && change
}

extension Snapshot {
  func formChecked(_ id: UInt32, flags: UInt32) -> Bool {
    let authored: ExactSceneAuthored? = row(id, .authored)
    return flags & 1 != 0 || (authored?.state ?? 0) & macFormCheckedMask != 0
  }
}

@MainActor protocol MacFormControl: NSView {
  var nodeId: UInt32 { get }
  func resetForRecycle(newId: UInt32)
  func configure(
    _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ disabled: Bool, _ label: String,
    _ testId: String?
  )
}

class MacFormView: NSView, MacFormControl {
  private(set) var nodeId: UInt32
  private(set) weak var host: SessionView?
  let control: NSControl
  private var syncing = false
  private var lastAx: (String, String)?

  init(nodeId: UInt32, frame: NSRect, control: NSControl, action: Selector) {
    self.nodeId = nodeId
    self.control = control
    super.init(frame: frame)
    wantsLayer = true
    control.target = self
    control.action = action
    addSubview(control)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { preconditionFailure("create form controls programmatically") }

  override var isFlipped: Bool { true }

  override func layout() {
    super.layout()
    let frame = controlFrame
    if control.frame != frame { control.frame = frame }
  }

  var controlFrame: NSRect { bounds }

  func resetForRecycle(newId: UInt32) {
    nodeId = newId
    lastAx = nil
  }

  func configure(
    _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ disabled: Bool, _ label: String,
    _ testId: String?
  ) {
    self.host = host
    syncing = true
    defer { syncing = false }
    applyValue(snapshot, id)
    if control.isEnabled == disabled { control.isEnabled = !disabled }
    let alpha: CGFloat = disabled ? 0.45 : 1.0
    if alphaValue != alpha { alphaValue = alpha }
    let tid = testId ?? ""
    guard lastAx?.0 != label || lastAx?.1 != tid else { return }
    if lastAx?.0 != label { control.setAccessibilityLabel(label) }
    if lastAx?.1 != tid {
      setAccessibilityIdentifier(tid)
      control.setAccessibilityIdentifier(tid)
    }
    lastAx = (label, tid)
  }

  private func applyValue(_ snapshot: Snapshot, _ id: UInt32) {
    if let select = self as? SceneSelectView {
      if host?.selectPicks.contains(id) == false { select.updateChoices(snapshot) }
      return
    }
    let row: ExactSceneFormControl? = snapshot.row(id, .formcontrol)
    let flags = row?.flags ?? 0
    if let range = self as? SceneRangeView {
      return range.updateBounds(flags & 4 != 0 ? row : nil)
    }
    let checked = snapshot.formChecked(id, flags: flags)
    if let box = self as? SceneCheckboxView {
      box.updateState(checked, mixed: flags & 2 != 0)
    } else if let view = self as? SceneSwitchView {
      let state: NSControl.StateValue = checked ? .on : .off
      if view.toggle.state != state { view.toggle.state = state }
    }
  }

  func send(_ value: String, commit: Bool = true) {
    guard !syncing else { return }
    postMacControlValue(host: host, nodeId: nodeId, value: value, emitChange: commit)
  }
}

class SceneSelectView: MacFormView {
  let popup = MacSelectButton(frame: .zero, pullsDown: false)
  private var opening: UInt64 = 0
  struct Choice: Equatable {
    let title: String, value: String
    let enabled: Bool

    func hasValue(_ key: String) -> Bool { value.utf8.elementsEqual(key.utf8) }

    static func == (lhs: Choice, rhs: Choice) -> Bool {
      lhs.enabled == rhs.enabled && lhs.title == rhs.title && lhs.hasValue(rhs.value)
    }
  }

  private var choices: [Choice] = []

  init(nodeId: UInt32, frame: NSRect = .zero) {
    popup.autoenablesItems = false
    super.init(nodeId: nodeId, frame: frame, control: popup, action: #selector(selectionChanged))
  }

  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    choices.removeAll(keepingCapacity: true)
    popup.removeAllItems()
  }

  func option(_ id: UInt32, _ snapshot: Snapshot) -> Choice? {
    guard let node = snapshot.node(id) else { return nil }
    let title = snapshot.text(id)
    // An explicit value, including the empty string, occupies the option's label row.
    let explicit: ExactSceneLabel? = snapshot.row(id, .label)
    return Choice(
      title: title, value: explicit == nil ? title : snapshot.name(id),
      enabled: node.flags & SceneFlag.disabled == 0 && !snapshot.inert(id))
  }

  func updateChoices(_ snapshot: Snapshot) {
    let ids = snapshot.children(nodeId)
    let unchanged =
      ids.count == choices.count
      && ids.indices.allSatisfy { option(ids[$0], snapshot) == choices[$0] }
    if !unchanged {
      choices = ids.compactMap { option($0, snapshot) }
      popup.removeAllItems()
      for choice in choices {
        // NSPopUpButton.addItem(withTitle:) merges equal titles, shifting later indices.
        let item = NSMenuItem(title: choice.title, action: nil, keyEquivalent: "")
        item.isEnabled = choice.enabled
        popup.menu?.addItem(item)
      }
    }
    let value = snapshot.text(nodeId)
    // An empty value is bound when the select has a text row.
    let row: ExactSceneText? = value.isEmpty ? snapshot.row(nodeId, .text) : nil
    let unbound = value.isEmpty && row == nil
    let index = choices.firstIndex { unbound ? $0.enabled : $0.hasValue(value) } ?? -1
    if popup.indexOfSelectedItem != index { popup.selectItem(at: index) }
  }

  func accepts(_: Choice) -> Bool { true }

  func present() -> Bool {
    guard let host, host.isWindowKey, popup.isEnabled, let menu = popup.menu,
      let generation = host.snapshot?.node(nodeId)?.generation, !choices.isEmpty
    else { return false }
    let id = nodeId
    opening &+= 1
    let ticket = opening
    return presentMacMenu(
      host, menu, in: self, at: NSPoint(x: 0, y: bounds.maxY), selected: popup.selectedItem,
      style: { _ in (false, true) }
    ) { [weak self, weak host] item in
      guard let self, ticket == self.opening, let item, item.isEnabled, let host, host.isWindowKey,
        !host.retired, host.views[id] === self, let snapshot = host.snapshot,
        snapshot.node(id)?.generation == generation, !snapshot.inert(id), self.popup.isEnabled,
        let index = self.popup.itemArray.firstIndex(where: { $0 === item }),
        self.choices.indices.contains(index), self.choices[index].enabled
      else { return }
      self.popup.selectItem(at: index)
      self.selectionChanged()
    }
  }

  func selectValueFromScript(_ value: String) -> Bool {
    guard popup.isEnabled,
      let index = choices.firstIndex(where: { $0.enabled && $0.hasValue(value) })
    else { return false }
    popup.selectItem(at: index)
    selectionChanged()
    return true
  }

  @objc private func selectionChanged() {
    let index = popup.indexOfSelectedItem
    guard popup.isEnabled, choices.indices.contains(index), choices[index].enabled,
      accepts(choices[index])
    else { return }
    host?.selectPicks.insert(nodeId)
    send(choices[index].value)
  }
}

private final class MacCheckbox: NSButton {
  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }
}

private final class MacSwitch: NSSwitch {
  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }
}

private final class MacSlider: NSSlider {
  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }
}

final class SceneCheckboxView: MacFormView {
  let button: NSButton = MacCheckbox(checkboxWithTitle: "", target: nil, action: nil)

  init(nodeId: UInt32, frame: NSRect = .zero) {
    super.init(nodeId: nodeId, frame: frame, control: button, action: #selector(toggled))
  }

  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    button.state = .off
  }

  func updateState(_ checked: Bool, mixed: Bool) {
    // AppKit otherwise cycles from off to mixed on the first click.
    if button.allowsMixedState != mixed { button.allowsMixedState = mixed }
    let next: NSControl.StateValue = mixed ? .mixed : (checked ? .on : .off)
    if button.state != next { button.state = next }
  }

  @objc func toggled() { send(String(button.state == .on)) }
}

final class SceneSwitchView: MacFormView {
  let toggle: NSSwitch = MacSwitch(frame: .zero)

  init(nodeId: UInt32, frame: NSRect = .zero) {
    super.init(nodeId: nodeId, frame: frame, control: toggle, action: #selector(toggled))
  }

  override var controlFrame: NSRect {
    let size = toggle.intrinsicContentSize
    return NSRect(
      x: max(0, (bounds.width - size.width) * 0.5),
      y: max(0, (bounds.height - size.height) * 0.5),
      width: size.width, height: size.height)
  }

  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    toggle.state = .off
  }

  @objc func toggled() { send(String(toggle.state == .on)) }
}

final class SceneRangeView: MacFormView {
  let slider: NSSlider = MacSlider(frame: .zero)

  init(nodeId: UInt32, frame: NSRect = .zero) {
    slider.isContinuous = true
    super.init(nodeId: nodeId, frame: frame, control: slider, action: #selector(sliderChanged))
  }

  // Ignoring the cell alone promotes its value indicator into the parent.
  override func accessibilityChildren() -> [Any]? {
    slider.cell?.isAccessibilityElement() == false ? [] : super.accessibilityChildren()
  }

  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    updateBounds(nil)
  }

  fileprivate func updateBounds(_ row: ExactSceneFormControl?) {
    let lower = Double(row?.min ?? 0)
    let upper = max(lower, Double(row?.max ?? 100))
    if slider.minValue != lower { slider.minValue = lower }
    if slider.maxValue != upper { slider.maxValue = upper }
    // AppKit uses this increment for accessibility and arrow keys. Zero selects its default.
    let step = Double(row?.step ?? 0)
    let inc = step.isFinite && step > 0 ? step : 0
    if slider.altIncrementValue != inc { slider.altIncrementValue = inc }
    let val = min(upper, max(lower, Double(row?.value ?? 50)))
    if slider.doubleValue != val { slider.doubleValue = val }
  }

  // Let the engine snap the original value to the authored step before narrowing to Float.
  func setValueFromScript(_ value: String) -> Bool {
    guard let parsed = Double(value.trimmingCharacters(in: .whitespaces)), parsed.isFinite
    else { return false }
    send(String(parsed))
    return true
  }

  @objc private func sliderChanged() {
    let event = NSApp.currentEvent?.type
    let commit = event == .leftMouseUp || event == .keyDown || event == nil
    send(String(slider.doubleValue), commit: commit)
  }
}

@MainActor func macFormControlNodeId(_ view: NSView) -> UInt32? {
  (view as? MacFormControl)?.nodeId
}

@MainActor func macFocusTargetView(_ view: NSView) -> NSView {
  (view as? MacFormView)?.control ?? (view as? NSScrollView)?.documentView ?? view
}

@MainActor func resetRecycledMacFormControl(_ view: NSView, newId: UInt32) {
  (view as? MacFormControl)?.resetForRecycle(newId: newId)
}

@MainActor func scriptMacSelectControl(_ view: NSView, _ value: String) -> Bool {
  (view as? SceneSelectView)?.selectValueFromScript(value) ?? false
}

@MainActor func scriptMacToggleControl(_ view: NSView) -> Bool {
  if let box = view as? SceneCheckboxView {
    box.button.state = box.button.state == .on ? .off : .on
    box.toggled()
  } else if let view = view as? SceneSwitchView {
    view.toggle.state = view.toggle.state == .on ? .off : .on
    view.toggled()
  } else {
    return false
  }
  return true
}

@MainActor func scriptMacRangeControl(_ view: NSView, _ value: String) -> Bool {
  (view as? SceneRangeView)?.setValueFromScript(value) ?? false
}

@MainActor func configureMacFormControlView(
  _ view: NSView, _ id: UInt32, _ node: ExactSceneNode, _ snapshot: Snapshot, _ host: SessionView,
  _ disabled: Bool, _ inert: Bool, _ testId: String?
) -> Bool {
  guard isFormControlSceneKind(node.kind), let form = view as? MacFormControl else { return false }
  let off = disabled || inert
  if let control = macFocusTargetView(view) as? NSControl, control.isEnabled == off {
    host.keyViewLoopDirty = true
  }
  form.configure(host, id, snapshot, off, snapshot.name(id), testId)
  return true
}
