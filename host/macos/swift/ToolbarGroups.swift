import AppKit

struct MacToolbarGroup: Equatable {
  typealias Item = MacToolbarHost.ItemSpec
  var buttons: [Item] = []
  var compact = false

  @MainActor func item(_ owner: MacToolbarHost, _ spec: Item) -> NSToolbarItem? {
    guard !buttons.isEmpty else { return nil }
    let titles = buttons.map(\.title)
    let group = NSToolbarItemGroup(
      itemIdentifier: .init(spec.identifier), titles: titles, selectionMode: .momentary,
      labels: titles, target: owner, action: #selector(owner.pressGroup(_:)))
    group.label = spec.title
    group.title = spec.title
    group.isNavigational = spec.leading
    group.controlRepresentation = compact ? .collapsed : .automatic
    group.autovalidates = false
    group.isEnabled = spec.enabled

    // AppKit's default overflow menu enables disabled subitems.
    let menu = NSMenu(title: spec.title)
    menu.autoenablesItems = false
    for (subitem, button) in zip(group.subitems, buttons) {
      subitem.tag = Int(button.nodeId)
      subitem.toolTip = button.toolTip ?? button.title
      subitem.image = button.icon
      macApplyPriority(subitem, button.flags)
      subitem.autovalidates = false
      subitem.isEnabled = button.enabled
      let row = menu.addItem(
        withTitle: button.title, action: #selector(owner.pressOverflow(_:)), keyEquivalent: "")
      row.target = owner
      row.tag = subitem.tag
      row.image = subitem.image
      row.isEnabled = button.enabled
      row.toolTip = subitem.toolTip
    }
    if let highest = group.subitems.max(by: {
      $0.visibilityPriority.rawValue < $1.visibilityPriority.rawValue
    }) {
      group.visibilityPriority = highest.visibilityPriority
    }
    let entry = NSMenuItem(title: spec.title, action: nil, keyEquivalent: "")
    entry.submenu = menu
    entry.isEnabled = spec.enabled
    group.menuFormRepresentation = entry
    return group
  }
}

extension MacToolbarHost {
  @MainActor @objc fileprivate func pressGroup(_ group: NSToolbarItemGroup) {
    let index = group.selectedIndex
    guard group.subitems.indices.contains(index), group.subitems[index].isEnabled,
      let host = accepting(group)
    else { return }
    _ = host.performAccessiblePress(UInt32(group.subitems[index].tag), nativeButton: true)
  }

  @MainActor @objc fileprivate func pressOverflow(_ row: NSMenuItem) {
    guard row.isEnabled, let menu = row.menu,
      let group = toolbar.items.first(where: { $0.menuFormRepresentation?.submenu === menu }),
      let host = accepting(group)
    else { return }
    _ = host.performAccessiblePress(UInt32(row.tag), nativeButton: true)
  }
}

extension Array where Element == MacToolbarHost.ItemSpec {
  @MainActor func grouped(in scene: Snapshot) -> Self {
    var result: Self = []
    var rest = self[...]
    while let first = rest.first {
      guard let id = UInt32(exactly: scene.parent(first.nodeId)),
        let row = macButtonGroup(scene, id)
      else {
        result.append(first)
        rest = rest.dropFirst()
        continue
      }
      let run = rest.prefix { scene.parent($0.nodeId) == Int64(id) }
      rest = rest.dropFirst(run.count)
      // A segment has no view for a spinner or an individual context menu.
      guard run.count == row.count,
        !run.contains(where: { $0.hasMenu || isMacToolbarSpinner($0.symbolName) })
      else {
        result.append(contentsOf: run)
        continue
      }
      let group = MacToolbarGroup(buttons: Array(run), compact: row.state & macCompactGroup != 0)
      result.append(
        Element(
          identifier: "exact.group.\(id)", title: row.title, toolTip: nil, symbolName: nil,
          nodeId: id, enabled: run.contains(where: \.enabled), leading: first.leading,
          group: group))
    }
    return result
  }
}
