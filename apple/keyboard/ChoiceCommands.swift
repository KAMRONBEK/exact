import UIKit

let choiceUnavailable = SceneState.ariaDisabled | SceneState.hidden

@MainActor func choiceCommand(
  _ host: SessionView, _ scene: Snapshot, _ group: FocusGroup, _ stop: FocusStop,
  _ key: UIKeyCommand
) -> Bool {
  let input: String
  switch key.input {
  case UIKeyCommand.inputLeftArrow: input = "ArrowLeft"
  case UIKeyCommand.inputRightArrow: input = "ArrowRight"
  case UIKeyCommand.inputUpArrow: input = "ArrowUp"
  case UIKeyCommand.inputDownArrow: input = "ArrowDown"
  case UIKeyCommand.inputHome: input = "Home"
  case UIKeyCommand.inputEnd: input = "End"
  case UIKeyCommand.inputPageUp: input = "PageUp"
  case UIKeyCommand.inputPageDown: input = "PageDown"
  case " ": input = "Space"
  case "\r": input = "Enter"
  default: return false
  }
  return choiceMove(
    host, scene, group, stop, input, ProcessInfo.processInfo.systemUptime,
    repeating: false, focus: host.focusControl,
    press: { host.dispatchPress(stop.id, generation: stop.generation, snapshot: scene) })
}

extension SessionView {
  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    let rest = choicePresses(presses)
    if !rest.isEmpty { super.pressesBegan(rest, with: event) }
  }

  func choicePresses(_ presses: Set<UIPress>) -> Set<UIPress> {
    presses.filter { press in
      guard let key = press.key,
        key.modifierFlags.isDisjoint(with: [.command, .control, .alternate]),
        choiceLetter(key.characters), let scene = snapshot, let stop = focusedControl(scene),
        let group = focusGrid(self, scene, stop.id), scene.role(group.id).choiceGroup
      else { return true }
      if choiceMove(
        self, scene, group, stop, key.characters, ProcessInfo.processInfo.systemUptime,
        repeating: false, focus: focusControl, press: {})
      {
        showKeyboardLook(self)
      }
      return false
    }
  }
}

@MainActor private func showKeyboardLook<T>(_: T) {}

@MainActor func seekChoice(
  _ host: SessionView, _ scene: Snapshot, _ stop: FocusStop, _ value: String
) -> Bool {
  guard let target = scene.nativeTarget(stop.id) else { return false }
  guard host.postNativeInput(target, .controlchange, value: value) else { return false }
  // Finish mounting before UIKit routes the key to a surrounding listener.
  host.runPosted(shown: true, activation: true, immediately: true)
  // The keyboard look belongs to the focus command in the posted revision.
  return false
}

@MainActor func focusChoiceCommand(_ host: SessionView, _ id: UInt32) -> Bool {
  guard windowChoices, let next = host.snapshot?.controlStop(id), host.focusControl(next)
  else { return false }
  followChoice(host, next)
  showKeyboardLook(host)
  return true
}
