import UIKit

extension SceneRole {
  var pageToolbar: Bool { self == .toolbar }
}

@MainActor private func opensButtonMenu<T>(_: T) -> Bool { false }

extension UIControl {
  var canActivateToolbarItem: Bool {
    showsMenuAsPrimaryAction
      || !allControlEvents.isDisjoint(with: [
        .touchUpInside, self is UISwitch ? .valueChanged : .primaryActionTriggered,
      ])
  }

  func activateToolbarItem() {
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

extension FocusGroup {
  func toolbarArrow(_ scene: Snapshot, _ key: String?, _ at: Around, _ runsLeft: () -> Bool)
    -> FocusStop?
  {
    let authored: ExactSceneAuthored? = scene.row(id, .authored)
    let vertical = (authored?.state ?? 0) & SceneState.vertical != 0
    let forward: Bool
    switch key {
    case UIKeyCommand.inputUpArrow where vertical: forward = false
    case UIKeyCommand.inputDownArrow where vertical: forward = true
    case UIKeyCommand.inputLeftArrow where !vertical: forward = runsLeft()
    case UIKeyCommand.inputRightArrow where !vertical: forward = !runsLeft()
    default: return nil
    }
    return forward ? at.after.first ?? at.before.last : at.before.first ?? at.after.last
  }
}
