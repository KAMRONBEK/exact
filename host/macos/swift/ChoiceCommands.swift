import AppKit

func macChoiceChanged(_ revision: Revision, _ before: Snapshot) -> Bool {
  choiceReferencesChanged(revision)
    || revision.roles.contains {
      let old: ExactSceneAuthored? = before.row($0.node, .authored)
      return old?.role != $0.role || ((old?.state ?? 0) ^ $0.state) & choiceUnavailable != 0
    }
    || revision.removals.contains { $0.table == SceneTable.authored.rawValue }
}

extension MacKeyGroups {
  static func choiceInput(_ event: NSEvent) -> String? {
    guard event.modifierFlags.isDisjoint(with: [.control, .option, .command]) else { return nil }
    if let name = macKeyCodeToW3C(event.keyCode).0 {
      guard !event.modifierFlags.contains(.shift) else { return nil }
      switch name {
      case " ": return "Space"
      case "PageUp", "PageDown": return windowChoices ? name : nil
      case "Enter", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End": return name
      default: return nil
      }
    }
    guard let chars = event.characters, choiceLetter(chars) else { return nil }
    return chars
  }

  static func choiceCommand(
    _ event: NSEvent, _ host: SessionView, _ scene: Snapshot, _ group: FocusGroup, _ stop: FocusStop
  ) -> Bool {
    guard let input = choiceInput(event) else { return false }
    if input == "PageUp" || input == "PageDown", !choiceList(scene, group.id, stop) {
      return false
    }
    guard
      choiceMove(
        host, scene, group, stop, input, event.timestamp, repeating: event.isARepeat,
        focus: { focus($0, host) }, press: { _ = host.performAccessiblePress(stop.id) })
    else { return false }
    if macOrderedKeys && windowChoices && choiceList(scene, group.id, stop),
      host.shortcutInput.holdListener(host, { _ = $0.dispatchMacKeyEvent(event, toWorld: false) })
    {
      return true
    }
    _ = host.dispatchMacKeyEvent(event, toWorld: false)
    return true
  }
}

@MainActor func seekChoice(
  _ host: SessionView, _ scene: Snapshot, _ stop: FocusStop, _ value: String
) -> Bool {
  guard let session = host.session else { return false }
  host.flushPendingFocusOut()
  let target = ExactSceneTarget(
    revision: scene.header.revision, node: stop.id, generation: stop.generation)
  let kind = SceneNativeEvent.controlchange.rawValue
  if macOrderedKeys {
    return host.shortcutInput.postFocus(session, target, scene, kind, value)
  }
  if postAppNativeEvent(session, target, kind, value, scene) || !macCoreOffMain {
    host.take()
  }
  return true
}

@MainActor func focusMacChoice(_ host: SessionView, _ id: UInt32) {
  guard windowChoices, let node = host.snapshot?.node(id) else { return }
  let stop = FocusStop(id: id, generation: node.generation)
  if MacKeyGroups.focus(stop, host, reveal: false) { followChoice(host, stop) }
}
