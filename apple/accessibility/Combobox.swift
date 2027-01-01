import ObjectiveC
import UIKit

/// The field keeps its native editable value. Only the suggestion count goes in its label.
/// Moving between options posts one announcement without moving the accessibility cursor.
@MainActor private final class Comboboxes {
  static let key = unsafeBitCast(Comboboxes.self, to: UnsafeRawPointer.self)
  private var fields = Set<UInt32>()
  private var lists = Set<UInt32>()
  private struct Active: Equatable {
    let field: UInt32
    let option: UInt32
    let name: String
  }
  private var spoken: Active?

  func apply(_ host: SessionView, _ scene: Snapshot, _ revision: Revision) {
    if revision.header.whole != 0 {
      fields.removeAll()
      lists.removeAll()
    }
    for row in revision.removals
    where row.table == SceneTable.node.rawValue || row.table == SceneTable.authored.rawValue {
      let id = UInt32(truncatingIfNeeded: row.key)
      fields.remove(id)
      lists.remove(id)
    }
    for row in revision.roles {
      let id = row.node
      fields.remove(id)
      lists.remove(id)
      switch scene.role(id) {
      case .combobox where scene.node(id)?.kind == SceneKind.field.rawValue: fields.insert(id)
      case .listbox: lists.insert(id)
      default: break
      }
    }
    if let spoken, !fields.contains(spoken.field) { self.spoken = nil }
    refresh(host, scene)
  }

  func refresh(_ host: SessionView, _ scene: Snapshot) {
    for id in fields {
      if let field = host.views[id] as? UITextField {
        refresh(field, id, host, scene)
      }
    }
  }

  func blur(_ id: UInt32) {
    if spoken?.field == id { spoken = nil }
  }

  // A repeated component can mount more than one list with the same authored id.
  private func nearest(_ matches: [UInt32], to field: UInt32, in scene: Snapshot) -> UInt32? {
    guard matches.count > 1 else { return matches.first }
    let ids = Set(matches)
    var parent = scene.parent(field)
    while let root = UInt32(exactly: parent) {
      if let list = scene.subtree([root]).first(where: ids.contains) { return list }
      parent = scene.parent(root)
    }
    return matches.min()
  }

  func refresh(_ field: UITextField, _ id: UInt32, _ host: SessionView, _ scene: Snapshot) {
    let expanded = host.accessState(id) & SceneState.expanded != 0
    var label = scene.name(id)
    if !label.isEmpty { label += ", " }
    label += "suggestions"
    if #unavailable(iOS 18) { label += expanded ? ", expanded" : ", collapsed" }
    var active: Active?
    if expanded {
      let names = comboReference(scene, id).split(separator: "\0", omittingEmptySubsequences: false)
      let covered = coveredControllerRoots(host)
      #if ALERTS
        let dialog = enclosingDialog(host, scene, id)
        let visible = host.dialogues.hearsShortcuts(dialog)
      #else
        let dialog: UInt32? = nil
        let visible = true
      #endif
      func exposed(_ node: UInt32) -> Bool {
        visible && host.views[node]?.isHidden != true
          && host.accessReachable(node, in: scene, covered: covered, within: dialog)
      }
      var count = 0
      if names.count == 2, exposed(id),
        let list = names[0].split(whereSeparator: \.isWhitespace).lazy.compactMap({ name in
          let matches = self.lists.filter { list in
            guard exposed(list), comboReference(scene, list) == name else { return false }
            #if ALERTS
              return enclosingDialog(host, scene, list) == dialog
            #else
              return true
            #endif
          }
          return self.nearest(Array(matches), to: id, in: scene)
        }).first
      {
        for option in scene.subtree([list]) where scene.role(option) == .option && exposed(option) {
          count += 1
          if field.isFirstResponder, !names[1].isEmpty, comboReference(scene, option) == names[1] {
            let name = scene.name(option)
            if !name.isEmpty { active = Active(field: id, option: option, name: name) }
          }
        }
      }
      label += count == 1 ? ", 1 result" : ", \(count) results"
    }
    if field.accessibilityTraits.contains(.button) { field.accessibilityTraits.remove(.button) }
    if field.accessibilityLabel != label {
      if let marked = spokenLabel(scene, id, label) {
        field.accessibilityAttributedLabel = marked
      } else {
        field.accessibilityLabel = label
      }
    }
    if let active, spoken != active {
      spoken = active
      UIAccessibility.post(notification: .announcement, argument: observeCombo(field, active.name))
    } else {
      if active == nil && spoken?.field == id { spoken = nil }
      _ = observeCombo(field, nil)
    }
  }
}

@MainActor func refreshComboboxes(_ host: SessionView, _ revision: Revision) {
  guard let scene = host.snapshot else { return }
  let held = host.comboReader
  // A conditional field can appear after its list has mounted.
  if held == nil
    && !revision.roles.contains(where: {
      let role = scene.role($0.node)
      return role == .combobox || role == .listbox
    })
  {
    return
  }
  let reader = held ?? Comboboxes()
  if held == nil {
    objc_setAssociatedObject(host, Comboboxes.key, reader, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  reader.apply(host, scene, revision)
}

@MainActor func refreshComboboxes(_ host: SessionView) {
  guard let scene = host.snapshot else { return }
  host.comboReader?.refresh(host, scene)
}

@MainActor func stopComboboxes(_ host: SessionView) {
  objc_setAssociatedObject(host, Comboboxes.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

// Input gates can reapply a control's name and traits between revisions.
@MainActor func restoreCombobox(_ host: SessionView, _ view: UIView, _ id: UInt32) {
  guard !host.applyingRevision, let field = view as? UITextField,
    let scene = host.snapshot, scene.role(id) == .combobox
  else { return }
  host.comboReader?.refresh(field, id, host, scene)
}

#if ALERTS
  @MainActor private func enclosingDialog(_ host: SessionView, _ scene: Snapshot, _ id: UInt32)
    -> UInt32?
  {
    sequence(first: id) { UInt32(exactly: scene.parent($0)) }.first {
      host.dialogues.row($0) != nil
    }
  }

  extension LineTextField {
    private var comboDialog: (DialogHost, UInt32)? {
      guard isFirstResponder, isEnabled, markedTextRange == nil,
        let host = textInputHost, let id = UInt32(exactly: tag), host.views[id] === self,
        let scene = host.snapshot, scene.role(id) == .combobox, !scene.fieldInert(id),
        host.accessState(id) & SceneState.expanded == 0,
        let dialog = host.dialogues.frontDialog, enclosingDialog(host, scene, id) == dialog,
        host.dialogues.row(dialog)?.closedby != 0
      else { return nil }
      return (host.dialogues, dialog)
    }

    override var keyCommands: [UIKeyCommand]? {
      guard comboDialog != nil else { return super.keyCommands }
      let escape = UIKeyCommand(
        input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(closeComboDialog))
      escape.wantsPriorityOverSystemBehavior = true
      return (super.keyCommands ?? []) + [escape]
    }

    @objc private func closeComboDialog(_ command: UIKeyCommand) {
      if let (dialogs, id) = comboDialog { dialogs.requestClose(id) }
    }
  }
#endif

// Editing events are available even when the app has no field delegate callbacks.
@MainActor func watchCombobox(_ host: SessionView, _ field: UITextField) {
  field.addTarget(host, action: #selector(SessionView.beginCombo), for: .editingDidBegin)
  field.addTarget(host, action: #selector(SessionView.endCombo), for: .editingDidEnd)
}

extension SessionView {
  fileprivate var comboReader: Comboboxes? {
    objc_getAssociatedObject(self, Comboboxes.key) as? Comboboxes
  }

  @objc fileprivate func beginCombo(_ field: UITextField) {
    guard let id = UInt32(exactly: field.tag), views[id] === field,
      let scene = snapshot, scene.role(id) == .combobox
    else { return }
    comboReader?.refresh(field, id, self, scene)
  }

  @objc fileprivate func endCombo(_ field: UITextField) {
    guard let id = UInt32(exactly: field.tag), views[id] === field else { return }
    comboReader?.blur(id)
  }
}

@inline(__always) private func observeCombo(_: some UIView, _ option: String?) -> String? { option }

@inline(__always) private func spokenLabel(_: some Any, _: UInt32, _: String) -> NSAttributedString?
{ nil }
