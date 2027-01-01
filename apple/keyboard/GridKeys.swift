import UIKit

extension SceneRole {
  var choiceGroup: Bool { self == .listbox || self == .tree }
}

private func boundary(_ role: SceneRole) -> Bool {
  switch role {
  case .grid, .tree, .listbox, .toolbar, .tablist, .radiogroup, .menu, .dialog: return true
  default: return false
  }
}

extension Snapshot {
  fileprivate func keyGroupOwner(_ id: UInt32) -> UInt32? {
    guard let root = focusPath(id).first(where: { boundary(role($0)) }) else { return nil }
    let kind = role(root)
    return kind == .grid || kind.pageToolbar || kind.choiceGroup ? root : nil
  }
}

private struct Member {
  let stop: FocusStop
  let row, cell: UInt32
  let selected: Bool
}

/// A listener anywhere in the group takes over the keys and the Tab order.
private func members(_ scene: Snapshot, _ root: UInt32) -> (controls: [Member], supplied: Bool) {
  let toolbar = scene.role(root).pageToolbar
  var controls: [Member] = []
  let owner = scene.role(root)
  let choice = owner.choiceGroup
  var supplied = choice && choiceControlled(scene, root)
  func visit(_ id: UInt32, row: UInt32?, cell: UInt32?, selected: Bool) {
    guard let node = scene.node(id) else { return }
    let role = scene.role(id)
    if id != root && boundary(role) { return }
    if node.kind != SceneKind.field.rawValue,
      node.flags & (SceneFlag.fieldKey | SceneFlag.keyCapture) != 0
    {
      supplied = true
    }
    var (row, cell) = (row, cell)
    if choice {
      let matches = role == (owner == .tree ? .treeitem : .option)
      (row, cell) = matches ? (root, id) : (nil, nil)
    } else {
      switch role {
      case .row: (row, cell) = (id, nil)
      case .gridcell: if row != nil && cell == nil { cell = id }
      default: break
      }
    }
    let authored: ExactSceneAuthored? = scene.row(id, .authored)
    let chosen = (!choice && selected) || (authored?.state ?? 0) & SceneState.selected != 0
    if toolbar, let stop = scene.controlStop(id) {
      controls.append(Member(stop: stop, row: root, cell: id, selected: false))
    } else if let row, let cell, let stop = scene.controlStop(id) {
      controls.append(Member(stop: stop, row: row, cell: cell, selected: chosen))
    }
    for child in scene.children(id) { visit(child, row: row, cell: cell, selected: chosen) }
  }
  visit(root, row: nil, cell: nil, selected: false)
  return (controls, supplied)
}

struct GroupChanges {
  let retired: Set<UInt32>
  let entries: [UInt32]
}

/// A role or ancestor change need not publish the controls below it.
@MainActor func groupChanges(_ host: SessionView, _ revision: Revision) -> GroupChanges? {
  guard let scene = host.snapshot else { return nil }
  var roots = Set<UInt32>()
  // A controller can change its target without publishing either group again.
  if revision.header.whole == 0 && choiceReferencesChanged(revision) {
    for id in scene.all where scene.role(id).choiceGroup {
      roots.insert(id)
    }
  }
  func retire(_ id: UInt32, _ next: SceneRole?) {
    let old = scene.role(id)
    guard old != next,
      old.pageToolbar || old.choiceGroup
        || [.grid, .row, .gridcell, .option, .treeitem].contains(old),
      let root = scene.keyGroupOwner(id)
    else { return }
    roots.insert(root)
  }
  for row in revision.roles { retire(row.node, SceneRole(rawValue: row.role)) }
  for row in revision.removals where row.table == SceneTable.authored.rawValue {
    if let id = UInt32(exactly: row.key) { retire(id, nil) }
  }
  let entries = changedToolbarEntries(scene, revision)
  guard !roots.isEmpty || !entries.isEmpty else { return nil }
  let retired = roots.union(roots.flatMap { members(scene, $0).controls.map { $0.stop.id } })
  return GroupChanges(retired: retired, entries: entries)
}

@MainActor func bindGrids(
  _ host: SessionView, _ changed: Set<UInt32>, _ ancestors: Set<UInt32>, _ gates: Set<UInt32>,
  _ previous: GroupChanges?
) {
  guard let scene = host.snapshot else { return }
  let retired = previous?.retired
  // A nil identifier would make the control inherit its parent's Tab stop.
  func individualGroup(_ view: UIControl) -> String { String(describing: ObjectIdentifier(view)) }
  for id in retired.map(changed.union) ?? changed {
    if let view = host.views[id] as? UIControl,
      view.focusGroupIdentifier?.hasPrefix("exact.") == true,
      retired?.contains(id) == true || scene.keyGroupOwner(id) == nil
    {
      view.focusGroupIdentifier = individualGroup(view)
      view.focusGroupPriority = .ignored
    }
  }
  var roots = ancestors.union(changed)
  roots.formUnion(gates)
  if let previous {
    roots.formUnion(previous.entries)
    roots.formUnion(previous.retired)
  }
  for root in roots
  where scene.role(root) == .grid || scene.role(root).pageToolbar || scene.role(root).choiceGroup {
    let (controls, supplied) = members(scene, root)
    let identifier = supplied ? nil : "exact.\(ObjectIdentifier(host)).\(root)"
    var entering = !supplied && scene.role(root).pageToolbar
    for member in controls {
      guard let view = host.views[member.stop.id] as? UIControl else { continue }
      view.focusGroupIdentifier = identifier ?? individualGroup(view)
      if entering && host.focusCandidate(member.stop, scene) != nil {
        // Prefer the first authored button even when the row starts on the right.
        view.focusGroupPriority = UIFocusGroupPriority(
          rawValue: UIFocusGroupPriority.previouslyFocused.rawValue - 1)
        entering = false
      } else {
        view.focusGroupPriority =
          member.selected && !supplied
            && (!scene.role(root).choiceGroup || !choiceHidden(scene, member.stop.id, root))
          ? .prioritized : .ignored
      }
    }
  }
}

/// Use the window coordinates of cells, including layout rows with no view of their own.
@MainActor func focusGrid(
  _ host: SessionView, _ scene: Snapshot, _ id: UInt32, releasing: Bool = false
) -> FocusGroup? {
  guard let root = scene.keyGroupOwner(id) else { return nil }
  let (controls, supplied) = members(scene, root)
  guard !supplied || releasing && scene.role(root).choiceGroup && choiceControlled(scene, root),
    controls.contains(where: { $0.stop.id == id })
  else { return nil }
  if scene.role(root) != .grid {
    let row = controls.compactMap { member -> FocusGroupCell? in
      guard host.focusView(member.stop, scene) != nil else { return nil }
      return FocusGroupCell(stops: [member.stop])
    }
    return FocusGroup(id: root, grid: false, rows: [row])
  }
  var group = FocusGroup(id: root, grid: true)
  var row: UInt32?
  var cell: UInt32?
  for member in controls where host.focusView(member.stop, scene) != nil {
    if row != member.row {
      row = member.row
      group.rows.append([])
    }
    let line = group.rows.count - 1
    if cell != member.cell {
      guard let (parent, rect) = host.placement(member.cell) else { continue }
      let frame = parent.convert(rect, to: nil)
      group.rows[line].append(FocusGroupCell(sides: frame.minX...frame.maxX))
      cell = member.cell
    }
    let index = group.rows[line].count - 1
    group.rows[line][index].stops.append(member.stop)
  }
  return group
}

@MainActor func gridNavigationKey(_ key: UIKey, _ session: @autoclosure () -> SessionView?) -> Bool
{
  let flags = key.modifierFlags.intersection([.shift, .control, .alternate, .command])
  switch key.keyCode {
  case .keyboardHome, .keyboardEnd: guard flags.isEmpty || flags == .control else { return false }
  case .keyboardPageUp, .keyboardPageDown,
    .keyboardLeftArrow, .keyboardRightArrow, .keyboardUpArrow, .keyboardDownArrow:
    guard flags.isEmpty else { return false }
  default: return false
  }
  guard let host = session(), let scene = host.snapshot, let stop = host.focusedControl(scene)
  else { return false }
  if key.keyCode == .keyboardPageUp || key.keyCode == .keyboardPageDown {
    guard let root = scene.keyGroupOwner(stop.id), choiceList(scene, root, stop) else {
      return false
    }
  }
  return host.views[stop.id]?.focusGroupIdentifier?.hasPrefix("exact.") == true
}

extension SessionView {
  func keysForControl(_ scene: Snapshot, _ stop: FocusStop) -> [UIKeyCommand] {
    guard let root = scene.keyGroupOwner(stop.id) else { return activationKeys(scene, stop) }
    // A group with its own listener keeps both navigation and activation.
    guard views[stop.id]?.focusGroupIdentifier?.hasPrefix("exact.") == true else { return [] }
    let role = scene.role(root)
    let arrows = [
      UIKeyCommand.inputLeftArrow, UIKeyCommand.inputRightArrow,
      UIKeyCommand.inputUpArrow, UIKeyCommand.inputDownArrow,
    ]
    let ends = [UIKeyCommand.inputHome, UIKeyCommand.inputEnd]
    func command(_ input: String, _ modifiers: UIKeyModifierFlags) -> UIKeyCommand {
      let key = UIKeyCommand(input: input, modifierFlags: modifiers, action: #selector(moveGrid))
      key.wantsPriorityOverSystemBehavior = true
      key.allowsAutomaticMirroring = false
      if #available(iOS 26, *), role.choiceGroup, input == " " || input == "\r" {
        key.repeatBehavior = .nonRepeatable
      }
      return key
    }
    var keys = (arrows + ends).map { command($0, []) }
    if role.choiceGroup {
      if choiceList(scene, root, stop) {
        keys += [UIKeyCommand.inputPageUp, UIKeyCommand.inputPageDown].map { command($0, []) }
      }
      keys += [" ", "\r"].map { command($0, []) }
    } else {
      if role == .grid { keys += ends.map { command($0, .control) } }
      keys += activationKeys(scene, stop)
    }
    return keys
  }

  @objc func moveGrid(_ key: UIKeyCommand) {
    guard let scene = snapshot, let stop = focusedControl(scene),
      let group = focusGrid(self, scene, stop.id)
    else { return }
    if scene.role(group.id).choiceGroup {
      if choiceCommand(self, scene, group, stop, key) { showKeyboardLook(self) }
      return
    }
    guard let at = group.around(stop) else { return }
    // The group's layout flag can describe scrolling. Compare the ends of this row in the window.
    func runsLeft() -> Bool {
      guard let first = views[(at.before.last ?? stop).id],
        let last = views[(at.after.last ?? stop).id], first !== last
      else { return false }
      return first.convert(first.bounds, to: nil).midX > last.convert(last.bounds, to: nil).midX
    }
    let next: FocusStop?
    switch key.input {
    case UIKeyCommand.inputHome:
      next = key.modifierFlags == .control ? group.stops.first : at.before.last
    case UIKeyCommand.inputEnd:
      next = key.modifierFlags == .control ? group.stops.last : at.after.last
    case _ where scene.role(group.id).pageToolbar:
      next = group.toolbarArrow(scene, key.input, at, runsLeft)
    case UIKeyCommand.inputLeftArrow: next = (runsLeft() ? at.after : at.before).first
    case UIKeyCommand.inputRightArrow: next = (runsLeft() ? at.before : at.after).first
    case UIKeyCommand.inputUpArrow: next = at.up.first
    case UIKeyCommand.inputDownArrow: next = at.down.first
    default: return
    }
    if let next { focusControl(next) }
    showKeyboardLook(self)
  }
}

@MainActor private func showKeyboardLook<T>(_: T) {}

private func choiceList<T>(_: T, _: UInt32, _: FocusStop) -> Bool { false }
private func choiceHidden<T>(_: T, _: UInt32, _: UInt32) -> Bool { false }
private func choiceCommand<T>(_: T, _: Snapshot, _: FocusGroup, _: FocusStop, _: UIKeyCommand)
  -> Bool
{ false }

private func choiceControlled<T>(_: T, _: UInt32) -> Bool { false }
private func choiceReferencesChanged<T>(_: T) -> Bool { false }

func unavailableChoice(_ scene: Snapshot, _ id: UInt32) -> Bool {
  guard [.option, .treeitem].contains(scene.role(id)), let root = scene.keyGroupOwner(id),
    scene.role(root).choiceGroup
  else { return false }
  return choiceHidden(scene, id, root) && !choiceControlled(scene, root)
}
