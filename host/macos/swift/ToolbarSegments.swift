import AppKit

let macSegmentFlag: UInt32 = 1 << 17

/// The tab list of a page's header, in the middle of the toolbar.
final class MacTitleSegments: MacSegments {
  weak var toolbar: MacToolbarHost?
  private var tabs: [MacToolbarHost.ItemSpec] = []
  private let entry = NSMenuItem()

  override func press(_ index: Int) {
    guard let host = toolbar?.accepting(self), tabs.indices.contains(index) else { return }
    _ = host.performAccessiblePress(tabs[index].nodeId)
  }

  @objc private func chooseItem(_ item: NSMenuItem) { press(item.tag) }

  func show(
    _ next: [MacToolbarHost.ItemSpec], _ names: [String], label: String, list: UInt32,
    in item: NSToolbarItem
  ) {
    guard let host = toolbar?.host else { return }
    defer {
      entry.title = label
      entry.submenu?.title = label
      // AppKit replaces the entry when the item's label changes.
      item.menuFormRepresentation = entry
      for (segment, name) in zip(cell?.accessibilityChildren() ?? [], names) {
        (segment as? NSAccessibilityProtocol)?.setAccessibilityLabel(name)
      }
    }
    cell?.setAccessibilityLabel(label)
    cell?.setAccessibilityIdentifier(host.testIds[list])
    item.label = label
    guard next != tabs else { return }
    tabs = next
    segmentCount = tabs.count
    // An item with a view is always off in the overflow menu, so the menu lists the tabs itself.
    let menu = NSMenu()
    menu.autoenablesItems = false
    for (i, tab) in tabs.enumerated() {
      let icon = tab.icon
      // The overflow title includes the accessible name when the tab has no visible text.
      let caption = icon == nil ? tab.title : tab.detail ?? ""
      setLabel(caption, forSegment: i)
      setImage(icon, forSegment: i)
      setToolTip(tab.toolTip ?? (caption.isEmpty ? tab.title : nil), forSegment: i)
      setEnabled(tab.enabled, forSegment: i)
      let choice = menu.addItem(
        withTitle: tab.title, action: #selector(chooseItem), keyEquivalent: "")
      choice.target = self
      choice.tag = i
      choice.isEnabled = tab.enabled
      choice.state = tab.flags & 512 != 0 ? .on : .off
    }
    selection = tabs.firstIndex { $0.flags & 512 != 0 } ?? -1
    if selectedSegment != selection { selectedSegment = selection }
    cell?.setAccessibilityRole(.tabGroup)
    identify(tabs.map { host.testIds[$0.nodeId] ?? "" }, tabs: true)
    entry.submenu = menu
  }
}

/// One item for the header of each page in `actions`. A tab list that stays keeps its control.
@MainActor func macToolbarSegments(
  _ host: SessionView, _ scene: Snapshot, _ toolbar: MacToolbarHost,
  _ actions: [MacToolbarHost.Action]
) -> [NSToolbarItem] {
  let tabs = actions.filter { $0.item.flags & macSegmentFlag != 0 }
  var routes: [UInt32] = []
  for tab in tabs where !routes.contains(tab.route) { routes.append(tab.route) }
  return routes.compactMap { route in
    let own = tabs.filter { $0.route == route }.sorted { $0.ordinal < $1.ordinal }.map(\.item)
    guard let list = own.first.flatMap({ appToolbarChromeRow(scene, $0.nodeId)?.results }),
      let node = scene.node(list)
    else { return nil }
    let id = NSToolbarItem.Identifier("exact.segments.\(list).\(node.generation)")
    let item =
      toolbar.segments.first { $0.itemIdentifier == id } ?? NSToolbarItem(itemIdentifier: id)
    let control = item.view as? MacTitleSegments ?? MacTitleSegments(frame: .zero)
    if item.view == nil {
      control.prepare()
      control.toolbar = toolbar
      item.view = control
      item.visibilityPriority = .high
    }
    let named: ExactSceneLabel? = scene.row(list, .label)
    let label = named == nil ? scene.sideText(route, .chrome) : scene.name(list)
    control.show(own, own.map { scene.name($0.nodeId) }, label: label, list: list, in: item)
    return item
  }
}
