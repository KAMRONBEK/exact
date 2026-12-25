import UIKit

extension MenuPlacement {
  fileprivate init?(_ scene: Snapshot, _ id: UInt32) {
    guard let _: ExactSceneMenuCommand = scene.row(id, .menucommand) else { return nil }
    self.init(
      stringBytes {
        exact_snapshot_side_text(scene.raw, SceneTable.menucommand.rawValue, UInt64(id), $0)
      })
  }
}

// Retain only the structure UIKit built. Labels, state and press targets stay live.
@MainActor private final class MenuBindings {
  static let key = unsafeBitCast(MenuBindings.self, to: UnsafeRawPointer.self)
  weak var screen: ScreenController?
  var placements = [UInt32: MenuPlacement]()
  var visible = Set<UInt32>()
  var secondary = [UIKeyCommand]()
  var shared = ShortcutClaims.Shared()

  @available(iOS 26, *)
  static func observe(_ host: SessionView, _ screen: ScreenController) -> MenuBindings {
    if let current = objc_getAssociatedObject(host, key) as? MenuBindings { return current }
    let bindings = MenuBindings()
    bindings.screen = screen
    objc_setAssociatedObject(host, key, bindings, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    screen.watchShortcutWindow(bindings, action: #selector(activated))
    return bindings
  }

  @objc private func activated() { UIMenuSystem.main.setNeedsRebuild() }

  func changed(_ scene: Snapshot, _ revision: Revision) -> Bool {
    guard let screen else { return true }
    return revision.menu_commands.contains { placements[$0.node] != MenuPlacement(scene, $0.node) }
      || placements.keys.contains { visible.contains($0) != (menuNode(screen, scene, $0) != nil) }
      || shared.values.contains { screen.resolve($0.command)?.first != $0.owner }
  }
}

@available(iOS 26, *)
@MainActor private func placeCommands(
  _ screens: [ScreenController], _ builder: UIMenuBuilder, _ keys: [UIKeyCommand]
) -> [UIKeyCommand] {
  // UIKit checks for duplicate chords across the entire menu before validating its rows.
  guard let (screen, bindings) = ScreenController.activeMenuScreen(screens, MenuBindings.observe),
    let scene = screen.soleSession?.snapshot
  else { return [] }
  bindings.placements.removeAll(keepingCapacity: true)
  bindings.visible.removeAll(keepingCapacity: true)
  var claims = ShortcutClaims(keys)
  var menus = [MenuPlacement]()
  var rows = [UIMenu.Identifier: [[UICommand]]]()
  for id in scene.all {
    guard let place = MenuPlacement(scene, id) else { continue }
    bindings.placements[id] = place
    guard let node = menuNode(screen, scene, id) else { continue }
    bindings.visible.insert(id)
    let command = claims.command(screen, scene, id, generation: node.generation)
    let menu = place.menu
    if rows[menu] == nil { menus.append(place) }
    if rows[menu] == nil || place.separator { rows[menu, default: []].append([]) }
    let section = rows[menu]!.count - 1
    rows[menu]![section].append(command)
  }
  for place in menus {
    let groups = rows[place.menu]!.map { UIMenu(options: .displayInline, children: $0) }
    if place.menu == .application {
      builder.insertElements(groups, atStartOfMenu: .application)
    } else if builder.menu(for: place.menu) != nil {
      builder.insertElements(groups, atEndOfMenu: place.menu)
    } else {
      let menu = UIMenu(title: place.title, identifier: place.menu, children: groups)
      if place.menu == MenuPlacement.go {
        builder.insertSibling(menu, afterMenu: .view)
      } else {
        builder.insertSibling(menu, beforeMenu: .window)
      }
    }
  }
  bindings.secondary = claims.secondary
  bindings.shared = claims.shared
  return claims.remaining
}

@MainActor private func menuNode(_ screen: ScreenController, _ scene: Snapshot, _ id: UInt32)
  -> ExactSceneNode?
{
  guard let node = scene.node(id),
    screen.inShortcutPresentation(scene, id),
    ((node.width > 0 || node.height > 0) && !scene.inert(id))
      || exact_snapshot_native_chrome_control_exposed(scene.raw, id)
  else { return nil }
  let path = sequence(first: id, next: { UInt32(exactly: scene.parent($0)) })
  for owner in path {
    let role: ExactSceneAuthored? = scene.row(owner, .authored)
    if (role?.state ?? 0) & menuDisplayNone != 0 { return nil }
  }
  return node
}

@MainActor private func menuKeys(_ screen: ScreenController, _ keys: [UIKeyCommand]?)
  -> [UIKeyCommand]?
{
  guard let host = screen.soleSession,
    let bindings = objc_getAssociatedObject(host, MenuBindings.key) as? MenuBindings,
    !bindings.secondary.isEmpty
  else { return keys }
  return (keys ?? []) + bindings.secondary.filter { screen.resolve($0) != nil }
}

@MainActor private func placedTarget(
  _ screen: ScreenController, _ command: UICommand, validating: Bool
) -> [UInt32]? {
  guard let host = screen.soleSession, let scene = host.snapshot,
    screen.hasActiveShortcutWindow,
    let targets = command.propertyList as? [String: [UInt32]],
    let target = targets[String(host.identity)], target.count == 2,
    let id = target.first, let node = menuNode(screen, scene, id), node.generation == target[1],
    let row: ExactSceneMenuCommand = scene.row(id, .menucommand)
  else { return nil }
  if let key = command as? UIKeyCommand, !key.isShortcut(for: id, in: scene) { return nil }
  let enabled = row.flags & 1 == 0 && scene.acceptsTarget(id, generation: target[1])
  if validating {
    command.title = scene.name(id)
    command.state = row.flags & 2 != 0 ? .on : .off
    command.attributes = enabled ? [] : [.disabled]
  }
  return validating || enabled ? target : nil
}

extension AppDelegate {
  func application(
    _: UIApplication, didDiscardSceneSessions _: Set<UISceneSession>
  ) {
    if usesShortcutMenu { UIMenuSystem.main.setNeedsRebuild() }
  }
}

@MainActor private func updatePlacedCommands(
  _ host: SessionView, _ revision: Revision, _ structureChanged: Bool
) {
  guard usesShortcutMenu, let scene = host.snapshot else { return }
  if structureChanged || !revision.shortcuts.isEmpty
    || revision.removals.contains(where: {
      $0.table == SceneTable.shortcut.rawValue || $0.table == SceneTable.menucommand.rawValue
    })
  {
    UIMenuSystem.main.setNeedsRebuild()
  } else if !revision.menu_commands.isEmpty || !revision.nodes.isEmpty || !revision.roles.isEmpty
    || !revision.texts.isEmpty || !revision.labels.isEmpty || !revision.entries.isEmpty
    || !revision.dialogs.isEmpty || !revision.covered.isEmpty || !revision.removals.isEmpty
  {
    if let bindings = objc_getAssociatedObject(host, MenuBindings.key) as? MenuBindings,
      !bindings.changed(scene, revision)
    {
      UIMenuSystem.main.setNeedsRevalidate()
    } else {
      UIMenuSystem.main.setNeedsRebuild()
    }
  }
}
