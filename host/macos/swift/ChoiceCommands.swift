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
    return choiceMove(
      host, scene, group, stop, input, event.timestamp, repeating: event.isARepeat,
      focus: { focus($0, host) }, press: { _ = host.performAccessiblePress(stop.id) })
  }
}
