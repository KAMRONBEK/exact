// Status items belong to the primary session, including while its window is ordered out.
func hasMacStatusItems(_ host: SessionView) -> Bool {
  guard let status = (host.menuHostStorage as? MacMenuHost)?.statusStorage as? MacStatusItems
  else { return false }
  return macAccessory ? status.reachable : !status.items.isEmpty
}

/// The menu bar shows this button, so no window of the app does.
func macInStatusBar(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  guard let _: ExactSceneMenuCommand = snapshot.row(id, .menucommand) else { return false }
  let (placement, _, _) = decodeLenPrefixed3(snapshot.sideText(id, .menucommand))
  return placement.split(whereSeparator: \.isWhitespace) == ["status"]
}

func macStatusButton(_ host: SessionView, _ id: UInt32) -> NSStatusBarButton? {
  let status = (host.menuHostStorage as? MacMenuHost)?.statusStorage as? MacStatusItems
  return status?.items[id]?.button
}

func retireMacStatusItems(_ host: SessionView) {
  guard let menus = host.menuHostStorage as? MacMenuHost,
    let status = menus.statusStorage as? MacStatusItems
  else { return }
  status.remove(except: [])
  menus.statusStorage = nil
}

func syncMacStatusItems(
  _ menus: MacMenuHost, _ host: SessionView, _ snapshot: Snapshot, _ refresh: Bool,
  _ changed: Set<UInt32>, _ removed: [UInt32]
) {
  guard host.isPrimaryWindow, !host.retired else { return }
  let status = menus.statusStorage as? MacStatusItems
  guard
    refresh || status?.observed.isDisjoint(with: changed) == false
      || status?.observed.isDisjoint(with: removed) == false
  else { return }
  let commands = menus.commands.values.compactMap(\.item).filter(\.inStatusBar)
  guard !commands.isEmpty else {
    retireMacStatusItems(host)
    return
  }
  let owner = status ?? MacStatusItems()
  menus.statusStorage = owner
  owner.sync(host, snapshot, commands)
}

final class MacStatusItems: NSObject {
  private let tracking = MacStatusTracking()
  fileprivate weak var host: SessionView?
  private(set) var reachable = false
  private lazy var quitTitle: String? = {
    guard macAccessory else { return nil }
    let removed = Bundle.main.object(forInfoDictionaryKey: "ExactMenuRemove") as? String ?? ""
    guard !removed.split(whereSeparator: \.isWhitespace).contains("status-quit") else { return nil }
    return macAppMenuTitle("Quit")
  }()
  private(set) var items: [UInt32: NSStatusItem] = [:]
  fileprivate(set) var observed = Set<UInt32>()
  private var generations: [UInt32: UInt32] = [:]

  func remove(except keep: Set<UInt32>) {
    for (id, item) in items where !keep.contains(id) {
      _ = tracking.sync(self, item, id, nil)
      item.menu = nil
      item.button?.target = nil
      item.button?.action = nil
      NSStatusBar.system.removeStatusItem(item)
      items[id] = nil
      generations[id] = nil
    }
  }

  func sync(_ host: SessionView, _ snapshot: Snapshot, _ commands: [MacProjectedMenuItem]) {
    self.host = host
    reachable = false
    observed.removeAll(keepingCapacity: true)
    var keep = Set<UInt32>()
    for command in commands {
      let id = command.nodeId
      observed.formUnion(snapshot.subtree([id]))
      guard let node = snapshot.node(id), node.width > 0 || node.height > 0 else { continue }
      keep.insert(id)
      if items[id] == nil {
        let background = ProcessInfo.processInfo.arguments.contains("--exact-background")
        let item = NSStatusBar.system.statusItem(
          withLength: background ? 0 : NSStatusItem.variableLength)
        if background { item.isVisible = false }
        items[id] = item
      }
      guard let item = items[id], let button = item.button else { continue }
      generations[id] = command.generation
      button.tag = Int(id)
      button.image = macStatusImage(host, snapshot, id)
      button.title = button.image == nil ? command.title : ""
      button.imagePosition = button.image == nil ? .noImage : .imageOnly
      button.setAccessibilityLabel(command.title)
      button.toolTip = command.toolTip ?? command.title
      button.state = command.checked ? .on : .off
      let menu = command.enabled ? makeMenu(snapshot, id) : nil
      item.menu = menu
      button.isEnabled = command.enabled
      if command.enabled { reachable = true }
      if tracking.sync(self, item, id, snapshot) {
        button.target = nil
        button.action = nil
      } else if menu == nil {
        button.target = self
        button.action = #selector(press(_:))
      }
    }
    remove(except: keep)
  }

  private func makeMenu(_ snapshot: Snapshot, _ id: UInt32) -> NSMenu? {
    guard let target = macSubmenu(snapshot, id) else { return nil }
    observed.formUnion(snapshot.subtree([target]))
    let rows = collectAppContextMenuItems(snapshot, target)
    guard quitTitle != nil || !rows.isEmpty else { return nil }
    let menu = NSMenu()
    menu.autoenablesItems = false
    func append(_ row: MacMenuRow, to parent: NSMenu) {
      if row.nodeId == 0 {
        parent.addItem(.separator())
        return
      }
      guard let node = snapshot.node(row.nodeId) else { return }
      let item = row.item(#selector(selectRow(_:)))
      parent.addItem(item)
      item.tag = Int(row.nodeId)
      if macMenuGroups, snapshot.role(row.nodeId) == .group {
        let submenu = NSMenu(title: row.title)
        submenu.autoenablesItems = false
        item.submenu = submenu
        for child in collectAppContextMenuItems(snapshot, row.nodeId) {
          append(child, to: submenu)
        }
      } else {
        item.target = self
        item.representedObject = (id, row.nodeId, node.generation)
      }
    }
    for row in rows { append(row, to: menu) }
    macMenuPalettes(snapshot, target, menu)
    if let quitTitle {
      if menu.items.last?.isSeparatorItem == false { menu.addItem(.separator()) }
      let item = menu.addItem(
        withTitle: quitTitle, action: #selector(NSApplication.terminate(_:)),
        keyEquivalent: "q")
      item.target = NSApp
    }
    return menu
  }

  @objc func press(_ sender: NSStatusBarButton) {
    guard let host, let id = UInt32(exactly: sender.tag) else { return }
    host.flushPendingFocusOut()
    guard !host.retired, let item = items[id], item.button === sender, item.menu == nil,
      sender.isEnabled, let generation = generations[id],
      host.snapshot?.acceptsTarget(id, generation: generation) == true
    else { return }
    _ = host.performAccessiblePress(id, nativeButton: true)
  }

  @objc private func selectRow(_ sender: NSMenuItem) {
    guard let host,
      let (id, row, generation) = sender.representedObject as? (UInt32, UInt32, UInt32)
    else { return }
    host.flushPendingFocusOut()
    guard !host.retired, let item = items[id], let menu = item.menu else { return }
    if sender.menu !== menu {
      guard sender.menu?.supermenu === menu else { return }
      if macMenuGroups, let parent = sender.parent, let group = UInt32(exactly: parent.tag),
        let scene = host.snapshot, macGroupRow(scene, group) != nil
      {
        guard parent.isEnabled, scene.parent(row) == Int64(group) else { return }
      } else {
        guard #available(macOS 14, *), sender.menu?.presentationStyle == .palette else { return }
      }
    }
    guard
      item.button?.isEnabled == true, sender.isEnabled,
      host.snapshot?.acceptsTarget(row, generation: generation) == true
    else { return }
    _ = host.performAccessiblePress(row)
  }
}
