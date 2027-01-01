import AppKit

// Tab stops in the applied scene (LLP 1172.011 E6).

@MainActor struct MacKeyGroups {
  static let enabled = true

  private var groups: [UInt32: FocusGroup] = [:]
  private var owners: [FocusStop: UInt32] = [:]

  private static func role(_ scene: Snapshot, _ id: UInt32) -> SceneRole? {
    scene.hasTable(.dialog) && (scene.row(id, .dialog) as ExactSceneDialog?) != nil
      ? .dialog : scene.role(id)
  }

  /// Whether an element is in a group, before the groups are read.
  private static func grouped(_ scene: Snapshot, _ id: UInt32) -> Bool {
    var at: UInt32? = id
    while let next = at {
      switch role(scene, next) {
      case .toolbar, .grid, .listbox, .tree: return true
      case .tablist, .radiogroup, .menu, .dialog: return false
      default: at = UInt32(exactly: scene.parent(next))
      }
    }
    return false
  }

  private static func stop(_ scene: Snapshot, _ id: UInt32) -> FocusStop? {
    scene.node(id).map { FocusStop(id: id, generation: $0.generation) }
  }

  /// The control that shows as selected, where Tab enters a group.
  private static func selected(_ group: FocusGroup, _ scene: Snapshot) -> FocusStop? {
    guard group.grid || [.listbox, .tree].contains(scene.role(group.id)) else { return nil }
    return group.stops.first { stop in
      var at: UInt32? = stop.id
      while let id = at, id != group.id {
        let authored: ExactSceneAuthored? = scene.row(id, .authored)
        if let state = authored?.state, state & macGroupSelected != 0 { return true }
        if !group.grid { break }
        at = UInt32(exactly: scene.parent(id))
      }
      return false
    }
  }

  /// Whether Tab would now stop at another control than in the last reading.
  func moved(_ host: SessionView, _ scene: Snapshot) -> Bool {
    guard !groups.isEmpty else { return false }
    let focus = host.activeFocusedMacNodeId().flatMap { Self.stop(scene, $0) }
    let owner = focus.flatMap { owners[$0] }
    if let focus, let owner, groups[owner]?.stop != focus { return true }
    return groups.values.contains { group in
      guard group.id != owner, let selected = Self.selected(group, scene) else { return false }
      return selected != group.stop
    }
  }

  /// The rank of a member in the Tab order, in place of its own `tabindex`.
  func rank(_ id: UInt32, _ scene: Snapshot) -> Int64? {
    guard let stop = Self.stop(scene, id), let owner = owners[stop] else { return nil }
    return groups[owner]?.stop == stop ? 0 : -1
  }

  /// Whether the group of a member is a Tab stop without Keyboard Navigation.
  func asked(_ id: UInt32, _ scene: Snapshot) -> Bool? {
    Self.stop(scene, id).flatMap { owners[$0] }.flatMap { groups[$0]?.asked }
  }

  /// Reads the groups of the scene and picks the Tab stop of each.
  mutating func read(_ host: SessionView, _ scene: Snapshot, _ shown: (UInt32) -> NSView?) {
    let last = groups
    (groups, owners) = ([:], [:])
    typealias Place = (group: UInt32?, row: UInt32?, cell: UInt32?)
    var places: [UInt32: Place] = [:]
    func place(_ id: UInt32) -> Place {
      if let known = places[id] { return known }
      var at: Place = UInt32(exactly: scene.parent(id)).map(place) ?? (nil, nil, nil)
      switch Self.role(scene, id) {
      case .listbox, .tree: at = (choiceControlled(scene, id) ? nil : id, nil, nil)
      case .toolbar, .grid: at = (id, nil, nil)
      case .tablist, .radiogroup, .menu, .dialog: at = (nil, nil, nil)
      case .row where at.group != nil: at = (at.group, id, nil)
      case .gridcell, .columnheader, .rowheader: if at.row != nil && at.cell == nil { at.cell = id }
      default: break
      }
      places[id] = at
      return at
    }
    // An action that hears the keys supplies them for the group.
    var supplied = Set<UInt32>()
    for id in host.keyListeners.order where scene.node(id)?.kind != SceneKind.field.rawValue {
      if let owner = place(id).group { supplied.insert(owner) }
    }
    var found: [UInt32: (group: FocusGroup, rows: [UInt32: Int], cells: [UInt32: Int])] = [:]
    for id in scene.order {
      let at = place(id)
      guard let owner = at.group, id != owner, !supplied.contains(owner),
        let node = scene.node(id), takes(node), !isAppToolbarChromeNode(scene, id),
        shown(id) != nil
      else { continue }
      let role = scene.role(owner)
      let choice = role == .listbox || role == .tree
      if choice && scene.role(id) != (role == .tree ? .treeitem : .option) { continue }
      let grid = role == .grid
      if grid && at.cell == nil { continue }
      // A hidden member stays out of the Tab loop as well as the arrow order.
      let stop = FocusStop(id: id, generation: node.generation)
      owners[stop] = owner
      if scene.isAccessibilityHidden(id) || choice && choiceHidden(scene, id, owner) { continue }
      var entry = found[owner] ?? (FocusGroup(id: owner, grid: grid), [:], [:])
      let (row, cell) = (grid ? at.row! : owner, grid ? at.cell! : id)
      let line = entry.rows[row] ?? entry.group.rows.count
      if line == entry.group.rows.count { entry.group.rows.append([]) }
      let index = entry.cells[cell] ?? entry.group.rows[line].count
      if index == entry.group.rows[line].count {
        var made = FocusGroupCell()
        if grid {
          let frame: CGRect
          if let box = host.views[cell] {
            frame = box.convert(box.bounds, to: nil)
          } else {
            let (parent, rect, origin, grid) = host.placement(cell, in: scene)
            frame = parent.convert(grid.snapRect(rect, origin: origin, in: parent), to: nil)
          }
          made.sides = frame.minX...max(frame.minX, frame.maxX)
        }
        entry.group.rows[line].append(made)
      }
      (entry.rows[row], entry.cells[cell]) = (line, index)
      entry.group.rows[line][index].stops.append(stop)
      if let rank = macTabRank(scene, id), rank >= 0 { entry.group.asked = true }
      found[owner] = entry
    }
    let focus = host.activeFocusedMacNodeId().flatMap { Self.stop(scene, $0) }
    for (id, entry) in found {
      var group = entry.group
      let live = Set(group.stops)
      // A window reached by End can contain only negative tab ranks.
      // Keep the existing group so arrows can leave that window.
      if [.listbox, .tree].contains(scene.role(id)),
        live.allSatisfy({ (macTabRank(scene, $0.id) ?? 0) < 0 }),
        last[id] == nil || !live.contains(where: { choiceList(scene, id, $0) })
      {
        for stop in live { owners.removeValue(forKey: stop) }
        continue
      }
      let old = last[id]
      let near = old.flatMap { old in old.stop.map { [$0] + old.near($0) } } ?? []
      group.stop =
        focus.flatMap { live.contains($0) ? $0 : nil } ?? Self.selected(group, scene)
        ?? near.first(where: live.contains) ?? group.stops.first
      groups[id] = group
    }
  }

  private func takes(_ node: ExactSceneNode) -> Bool {
    if node.kind == SceneKind.checkbox.rawValue || node.kind == SceneKind.switch.rawValue {
      return true
    }
    return node.flags & SceneFlag.pressable != 0 && !isFormControlSceneKind(node.kind)
  }

  static func focus(
    _ stop: FocusStop, _ host: SessionView, keyboard: Bool = true, reveal: Bool = true
  ) -> Bool {
    guard let scene = host.snapshot, scene.node(stop.id)?.generation == stop.generation,
      let owner = macInputWindow(host),
      let view = host.keyView(stop.id, in: scene, owner: owner), owner.makeFirstResponder(view)
    else { return false }
    if keyboard { macKeyboardLook(host, view) }
    if reveal { revealMacKeyView(host) }
    return true
  }

  /// Moves the focus within its group. False leaves the key to the focused control.
  static func move(
    _ event: NSEvent, _ session: @autoclosure () -> SessionView?, in window: NSWindow?
  ) -> Bool {
    let keys: [NSEvent.SpecialKey] = [.upArrow, .downArrow, .leftArrow, .rightArrow, .home, .end]
    guard event.type == .keyDown,
      event.specialKey.map(keys.contains) == true || choiceInput(event) != nil,
      let host = session(), macInputWindow(host) === window,
      let scene = host.snapshot, let id = host.activeFocusedMacNodeId(), grouped(scene, id)
    else { return false }
    host.rebuildKeyViewLoopIfNeeded()
    guard let stop = stop(scene, id), let owner = host.keyGroups.owners[stop],
      let group = host.keyGroups.groups[owner]
    else { return false }
    if [.listbox, .tree].contains(scene.role(owner)) {
      return choiceCommand(event, host, scene, group, stop)
    }
    guard let key = event.specialKey, keys.contains(key) else { return false }
    let ends = key == .home || key == .end
    let modifiers = event.modifierFlags.intersection([.shift, .control, .option, .command])
    guard let at = group.around(stop),
      modifiers.isEmpty || modifiers == .control && ends && group.grid
    else { return false }
    let across = key == .leftArrow || key == .rightArrow
    if !group.grid && !ends && across == macVerticalToolbar(scene, owner) { return false }
    let line = modifiers.isEmpty ? at.before.reversed() + [stop] + at.after : group.stops
    // A group's layout flag can describe scrolling. Read the row in window coordinates.
    func runsLeft() -> Bool {
      guard let first = line.first, let last = line.last, first != last,
        let start = host.views[first.id], let end = host.views[last.id]
      else { return false }
      return start.convert(start.bounds, to: nil).midX > end.convert(end.bounds, to: nil).midX
    }
    let targets: [FocusStop]
    switch key {
    case .home: targets = line
    case .end: targets = line.reversed()
    case .upArrow where group.grid: targets = at.up
    case .downArrow where group.grid: targets = at.down
    default:
      let forward = across ? (key == .rightArrow) != runsLeft() : key == .downArrow
      let (ahead, behind) = forward ? (at.after, at.before) : (at.before, at.after)
      targets = group.grid ? ahead : ahead + behind.reversed()
    }
    _ = targets.first { $0 == stop || focus($0, host) }
    // An action around the group hears the key after the focus has moved.
    _ = host.dispatchMacKeyEvent(event, toWorld: false)
    return true
  }

  /// The focused control before a revision that can take it away.
  struct Held {
    fileprivate let group: UInt32, stop: FocusStop, near: [FocusStop]
    weak var view: NSView?
    /// A virtualized grid also removes the rows that scroll away. Their focus must not scroll back.
    let shown: Bool
    let keyboard: Bool
  }

  static func hold(_ host: SessionView) -> Held? {
    guard let scene = host.snapshot, let id = host.activeFocusedMacNodeId(), grouped(scene, id)
    else { return nil }
    host.rebuildKeyViewLoopIfNeeded()
    guard let stop = stop(scene, id), let owner = host.keyGroups.owners[stop],
      let group = host.keyGroups.groups[owner]
    else { return nil }
    let view = macInputWindow(host)?.firstResponder as? NSView
    // The visible part of a view that does not clip can lie outside its bounds.
    let shown = view.map { $0.visibleRect.intersects($0.bounds) } ?? false
    return Held(
      group: owner, stop: stop, near: group.near(stop), view: view, shown: shown,
      keyboard: hasKeyboardLook(view))
  }

  /// Gives the focus to the nearest control that is left, unless something else took it.
  static func recover(_ held: Held?, _ host: SessionView) {
    guard let held, let scene = host.snapshot, let owner = macInputWindow(host) else { return }
    func available(_ stop: FocusStop) -> Bool {
      ![.option, .treeitem].contains(scene.role(stop.id))
        || !choiceHidden(scene, stop.id, held.group)
    }
    if scene.node(held.stop.id)?.generation == held.stop.generation, available(held.stop),
      host.keyView(held.stop.id, in: scene, owner: owner) != nil
    {
      return
    }
    let responder = owner.firstResponder
    guard
      responder === owner || responder === host || responder === owner.contentView
        || responder === held.view
    else { return }
    _ = held.near.first {
      $0 != held.stop && available($0)
        && focus($0, host, keyboard: held.keyboard, reveal: held.shown)
    }
  }
}

@MainActor private func macKeyboardLook<T>(_: T, _: NSView) {}
