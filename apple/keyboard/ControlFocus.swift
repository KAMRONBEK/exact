import UIKit

extension Snapshot {
  func controlStop(_ id: UInt32) -> FocusStop? {
    guard let node = node(id) else { return nil }
    switch SceneKind(rawValue: node.kind) {
    case .button, .checkbox, .switch, .pressable: break
    case .box, .text: if node.flags & SceneFlag.pressable == 0 { return nil }
    default: if role(id) != .link { return nil }
    }
    return FocusStop(id: id, generation: node.generation)
  }

  fileprivate func isPressLink(_ id: UInt32) -> Bool {
    guard role(id) == .link, let node = node(id) else { return false }
    return node.flags & SceneFlag.fieldInput != 0
  }

  func focusPath(_ id: UInt32) -> some Sequence<UInt32> {
    sequence(first: id) { UInt32(exactly: self.parent($0)) }
  }
}

@MainActor private final class ControlPreference {
  static let key = unsafeBitCast(ControlPreference.self, to: UnsafeRawPointer.self)
}

@MainActor protocol ControlEnvironment: UIView {}
extension ControlEnvironment {
  var preferredControl: [any UIFocusEnvironment]? {
    if let target = objc_getAssociatedObject(self, ControlPreference.key) as? UIView {
      return [target]
    }
    return nil
  }
}

@MainActor private func editorHasKeys<T>(_: T, _: UIControl) -> Bool { false }
@MainActor private func opensButtonMenu<T>(_: T) -> Bool { false }
@MainActor private func showKeyboardLook<T>(_: T) {}

@MainActor private func afterControlKey<T>(
  _: T, _: FocusStop, _: String?, _: UIEvent?, _ press: @escaping () -> Void
) {
  press()
}

extension UIControl {
  fileprivate func canActivate(_ scene: Snapshot, _ id: UInt32) -> Bool {
    if showsMenuAsPrimaryAction { return true }
    guard let node = scene.node(id),
      !allControlEvents.isDisjoint(with: [
        .touchUpInside, self is UISwitch ? .valueChanged : .primaryActionTriggered,
      ])
    else { return false }
    switch SceneKind(rawValue: node.kind) {
    case .button, .pressable:
      return node.flags & SceneFlag.fieldInput != 0 || scene.hasControlDestination(id)
    default: return true
    }
  }

  fileprivate func activateFromKeyboard() {
    if opensButtonMenu(self) { return }
    if showsMenuAsPrimaryAction {
      if #available(iOS 17.4, *) {
        performPrimaryAction()
      } else {
        _ = accessibilityActivate()
      }
    } else if let toggle = self as? UISwitch {
      toggle.setOn(!toggle.isOn, animated: true)
      toggle.sendActions(for: .valueChanged)
      toggle.sendActions(for: .touchUpInside)
    } else {
      sendActions(
        for: allControlEvents.contains(.primaryActionTriggered)
          ? .primaryActionTriggered : .touchUpInside)
    }
  }
}

extension SessionView: ControlEnvironment {
  override var keyCommands: [UIKeyCommand]? { controlCommands ?? super.keyCommands }

  var controlCommands: [UIKeyCommand]? {
    guard let scene = snapshot, let stop = focusedControl(scene) else { return nil }
    let keys = keysForControl(scene, stop)
    return keys.isEmpty ? nil : keys
  }

  func activationKeys(_ scene: Snapshot, _ stop: FocusStop) -> [UIKeyCommand] {
    guard let control = focusView(stop, scene), control.canActivate(scene, stop.id) else {
      return []
    }
    let inputs = scene.isPressLink(stop.id) ? ["\r"] : [" ", "\r"]
    return inputs.map { input in
      let key = UIKeyCommand(input: input, modifierFlags: [], action: #selector(activateControl))
      key.wantsPriorityOverSystemBehavior = true
      if #available(iOS 26, *) { key.repeatBehavior = .nonRepeatable }
      return key
    }
  }

  @objc func activateControl(_ key: UIKeyCommand, forEvent event: UIEvent?) {
    guard let scene = snapshot, let stop = focusedControl(scene) else { return }
    let input = key.input
    afterControlKey(self, stop, input, event) { [weak self] in
      guard let self, let scene = self.snapshot, self.focusedControl(scene) == stop,
        let control = self.focusView(stop, scene), control.canActivate(scene, stop.id),
        input == "\r" || !scene.isPressLink(stop.id)
      else { return }
      showKeyboardLook(self)
      control.activateFromKeyboard()
    }
  }

  override var preferredFocusEnvironments: [any UIFocusEnvironment] {
    preferredControl ?? super.preferredFocusEnvironments
  }

  func focusedControl(_ scene: Snapshot) -> FocusStop? {
    guard let window = controlWindow, window.isKeyWindow,
      let view = window.windowScene?.focusSystem?.focusedItem as? UIControl,
      let id = UInt32(exactly: view.tag), views[id] === view, !editorHasKeys(window, view)
    else { return nil }
    return scene.controlStop(id)
  }

  // A toolbar chooses its entry while the page may still be waiting for a key window.
  func focusCandidate(_ stop: FocusStop, _ scene: Snapshot) -> UIControl? {
    let id = stop.id
    guard scene.controlStop(id) == stop, !scene.inert(id), !unavailableChoice(scene, id),
      scene.acceptsTarget(id, generation: stop.generation), let view = views[id] as? UIControl,
      view.isEnabled, view.canBecomeFocused,
      !scene.focusPath(id).contains(where: scene.displayNone),
      sequence(first: view as UIView, next: \.superview).allSatisfy({
        !$0.isHidden && $0.alpha > 0.01 && $0.isUserInteractionEnabled
      })
    else { return nil }
    return view
  }

  func focusView(_ stop: FocusStop, _ scene: Snapshot) -> UIControl? {
    guard let view = focusCandidate(stop, scene), view.window?.isKeyWindow == true,
      scene.inCommandPresentation(self, stop.id)
    else { return nil }
    return view
  }

  @discardableResult func focusControl(_ stop: FocusStop) -> Bool {
    guard let scene = snapshot, let view = focusView(stop, scene),
      let system = UIFocusSystem.focusSystem(for: view)
    else { return false }
    // A presented controller can hold the content outside the session's own view.
    guard
      let root = sequence(first: view as UIView, next: \.superview)
        .first(where: { $0 is any ControlEnvironment })
    else { return false }
    objc_setAssociatedObject(root, ControlPreference.key, view, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    defer { objc_setAssociatedObject(root, ControlPreference.key, nil, .OBJC_ASSOCIATION_ASSIGN) }
    system.requestFocusUpdate(to: root)
    system.updateFocusIfNeeded()
    return system.focusedItem === view
  }
}

@MainActor func focusControlCommand(_ host: SessionView, _ id: UInt32) -> Bool {
  // Editors and key surfaces handle their own explicit focus.
  guard let stop = host.snapshot?.controlStop(id) else { return true }
  return host.focusControl(stop)
}

private func unavailableChoice<T>(_: T, _: UInt32) -> Bool { false }
private func choiceReferencesChanged<T>(_: T) -> Bool { false }
private func focusGrid(_: some UIView, _: Snapshot, _: UInt32, releasing: Bool) -> FocusGroup? {
  nil
}

@MainActor func holdControlFocus(_ host: SessionView, _ revision: Revision) -> ControlRecovery {
  ControlRecovery(host, revision)
}

/// Capture identities before UIKit detaches a control and the snapshot reuses its node.
@MainActor struct ControlRecovery {
  private var previous: (FocusStop, [FocusStop])?

  init(_ host: SessionView, _ revision: Revision) {
    guard let scene = host.snapshot, let stop = host.focusedControl(scene) else { return }
    // A separate controller can release a group without changing the focused item's path.
    let releasing =
      choiceReferencesChanged(revision) && [.option, .treeitem].contains(scene.role(stop.id))
    if !releasing && revision.header.whole == 0 && revision.removals.isEmpty {
      let path = Set(scene.focusPath(stop.id))
      guard
        revision.nodes.contains(where: { path.contains($0.node) })
          || revision.presented.contains(where: path.contains)
      else { return }
    }
    let group: FocusGroup
    if let grid = focusGrid(host, scene, stop.id, releasing: releasing) {
      group = grid
    } else {
      guard let parent = UInt32(exactly: scene.parent(stop.id)) else { return }
      func layout(_ id: UInt32) -> Bool {
        scene.role(id) == .none && scene.node(id)?.kind == SceneKind.box.rawValue
          && scene.controlStop(id) == nil
      }
      // A group can wrap each button in its own layout column.
      let boundary = scene.focusPath(parent).first { !layout($0) }
      let container = boundary.flatMap { scene.role($0) == .group ? $0 : nil }
      let root = container ?? parent
      var cells: [FocusGroupCell] = []
      func visit(_ id: UInt32) {
        if let item = scene.controlStop(id), host.focusView(item, scene) != nil {
          cells.append(FocusGroupCell(stops: [item]))
        } else if container != nil && layout(id) {
          for child in scene.children(id) { visit(child) }
        }
      }
      for child in scene.children(root) { visit(child) }
      group = FocusGroup(id: root, grid: false, rows: [cells])
    }
    previous = (stop, group.near(stop))
  }

  func restore(_ host: SessionView) -> Bool {
    guard let (stop, order) = previous, let scene = host.snapshot,
      host.focusView(stop, scene) == nil
    else { return false }
    _ = order.first { host.focusControl($0) }
    return true
  }
}
