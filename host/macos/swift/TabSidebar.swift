import AppKit

@inline(__always) private func macReleasePicture(_: some StringProtocol)
  -> (() throws -> (Data, CGFloat)?)?
{ nil }

/// The tabs of the root `tablist` as the sidebar of a window. The app owns the selection: a click
/// or an arrow key presses the tab, and the list shows the tab that the app publishes.
@MainActor
class MacTabSidebar: NSSplitViewController, NSOutlineViewDataSource,
  NSOutlineViewDelegate
{
  struct Tab: Equatable {
    let node: UInt32
    let generation: UInt32
    let title: String
    /// The authored label where it is not the title.
    let spoken: String?
    /// A root icon, a section ID or a destination URL.
    let detail: String
    let badge: String
    var flags: UInt32
    let identifier: String?
    var selected: Bool { flags & 1 != 0 }
    var disabled: Bool { flags & 2 != 0 }
    var inert: Bool { flags & 16 != 0 }
  }

  let list = MacTabList()
  var edgeContainer: NSView { side.viewController.view }
  private let side: NSSplitViewItem
  unowned let host: SessionView
  private(set) var tabs: [Tab] = []
  private var customActive = false
  var hasTabs: Bool { !tabs.isEmpty }
  var hasSidebar: Bool { !tabs.isEmpty || customActive }
  /// Whether the sidebar was hidden when the last page with tabs went away.
  private var closed: Bool?
  private let body: MacSidebarPage
  /// The time of the event that proposed the last row.
  private var proposed: TimeInterval? = 0
  private var collapse: NSKeyValueObservation?

  func visibleOutlet(_ scene: Snapshot) -> UInt32? {
    guard !side.isCollapsed, let node = tabs.first?.node,
      let item: ExactSceneTabBarItem = scene.row(node, .tabbaritem),
      let bar: ExactSceneTabBar = scene.row(item.bar, .tabbar), bar.hidden == 0
    else { return nil }
    return bar.outlet
  }

  init(_ page: SessionView, minimumHeight: CGFloat) {
    body = MacSidebarPage(page, minimumHeight: minimumHeight)
    host = page
    let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 200, height: page.frame.height))
    scroll.drawsBackground = false
    scroll.hasVerticalScroller = true
    scroll.autohidesScrollers = true
    let (edge, content) = (NSViewController(), NSViewController())
    edge.view = customSidebarContainer(sidebarContainer(scroll, list))
    content.view = body
    side = NSSplitViewItem(sidebarWithViewController: edge)
    super.init(nibName: nil, bundle: nil)
    let column = NSTableColumn(identifier: .init("tab"))
    list.addTableColumn(column)
    list.outlineTableColumn = column
    list.headerView = nil
    list.style = .sourceList
    list.indentationPerLevel = 0
    (list.dataSource, list.delegate) = (self, self)
    (list.target, list.action) = (self, #selector(choose))
    (side.minimumThickness, side.maximumThickness) = (160, 320)
    side.isCollapsed = true
    addSplitViewItem(side)
    addSplitViewItem(NSSplitViewItem(viewController: content))
    // A hidden list is no stop of the Tab key.
    collapse = side.observe(\.isCollapsed) { [weak page] _, _ in
      MainActor.assumeIsolated {
        guard let page else { return }
        updateSidebarVisibility(page)
        page.keyViewLoopDirty = true
        sampleTabPresentation(page)
      }
    }
  }

  required init?(coder: NSCoder) { nil }

  /// A page without tabs, such as a dialog that hides them, has no sidebar. The next page with
  /// tabs has it as the person left it.
  func sync(_ snapshot: Snapshot) {
    var next: [Tab] = []
    var active: UInt32?
    var label = ""
    for id in snapshot.all {
      guard let bar: ExactSceneTabBar = snapshot.row(id, .tabbar), bar.adaptive != 0,
        bar.hidden == 0
      else { continue }
      active = id
      label = snapshot.name(id)
      let rows: [ExactSceneTabBarItem] = snapshot.children(id).compactMap {
        snapshot.row($0, .tabbaritem)
      }
      next = rows.sorted { $0.ordinal < $1.ordinal }.map { tab($0, snapshot) }
      break
    }
    let old = tabs
    let wasTabs = hasTabs
    let wasActive = hasSidebar
    tabs = next
    customActive = macSyncCustomSidebar(self, snapshot)
    let nowTabs = hasTabs
    let nowActive = hasSidebar
    list.setAccessibilityLabel(label)
    updateRows(snapshot, active, old)
    mountSidebarContent(side, host, snapshot, active)
    updateAccessibility()
    if !list.isAccessibilityElement(), list.window?.firstResponder === list {
      list.window?.makeFirstResponder(nil)
    }
    host.keyViewLoopDirty = true
    if wasTabs != nowTabs {
      body.track(nowTabs ? splitView : nil)
    }
    if wasActive != nowActive || wasTabs != nowTabs {
      if wasTabs && !nowTabs { closed = side.isCollapsed }
      if !nowActive {
        // AppKit saves what the person chose, and not that this page has no tabs.
        splitView.autosaveName = nil
        side.canCollapse = true
        side.isCollapsed = true
      } else {
        if !nowTabs { body.reachTop() }
        side.canCollapse = true
        if !nowTabs { splitView.autosaveName = nil }
        side.isCollapsed = false
        if nowTabs { splitView.autosaveName = saved }
        // The saved state can be older than what this window last showed.
        if nowTabs, let closed { side.isCollapsed = closed }
        // The app controls the visibility of a custom aside.
        side.canCollapse = nowTabs
        if customActive { macCustomSidebarPane(host)?.needsLayout = true }
      }
    }
    selectPublished()
  }

  func updateAccessibility() {
    list.inert = IndexSet(tabs.indices.filter { tabs[$0].inert })
    list.setAccessibilityElement(!tabs.allSatisfy(\.inert))
  }

  var hasSections: Bool { false }

  func updateRows(_ snapshot: Snapshot, _ bar: UInt32?, _ old: [Tab]) {
    let next = tabs
    if old.map(\.node) != next.map(\.node) {
      list.reloadData()
    } else {
      let changed = IndexSet(next.indices.filter { old[$0] != next[$0] })
      if !changed.isEmpty { list.reloadData(forRowIndexes: changed, columnIndexes: [0]) }
    }
  }

  func selectPublished() {
    select(tabs.firstIndex(where: \.selected))
  }

  func select(_ selected: Int?) {
    if selected != (list.selectedRow < 0 ? nil : list.selectedRow) {
      list.selectRowIndexes(selected.map { [$0] } ?? [], byExtendingSelection: false)
    }
  }

  /// The key of the saved width. AppKit brings a width past the limits back into them.
  var saved: String? {
    if host.isPrimaryWindow { return "ExactSidebar.main" }
    let name = macSidebarWindowName(host)
    return name.isEmpty ? nil : "ExactSidebar." + name
  }

  override func splitView(
    _ splitView: NSSplitView, effectiveRect proposedEffectiveRect: NSRect,
    forDrawnRect drawnRect: NSRect, ofDividerAt dividerIndex: Int
  ) -> NSRect {
    guard hasSidebar else { return .zero }
    return super.splitView(
      splitView, effectiveRect: proposedEffectiveRect, forDrawnRect: drawnRect,
      ofDividerAt: dividerIndex)
  }
  private func icon(_ name: String) -> NSImage? {
    guard name.hasPrefix("assets/") else {
      return macTemplateIcon(name, 16)
        ?? NSImage(systemSymbolName: name, accessibilityDescription: nil)
    }
    guard
      let image = try? macReleasePicture(name)?().map({ NSImage(data: $0.0) })
        ?? Bundle.main.resourceURL.flatMap({
          NSImage(contentsOf: $0.appendingPathComponent(name))
        }), image.size.width > 0, image.size.height > 0
    else { return nil }
    let fit = 16 / max(image.size.width, image.size.height)
    image.size = NSSize(width: image.size.width * fit, height: image.size.height * fit)
    image.isTemplate = true
    return image
  }

  func tab(_ row: ExactSceneTabBarItem, _ snapshot: Snapshot) -> Tab {
    let (title, symbol, badge) = decodeLenPrefixed3(snapshot.sideText(row.node, .tabbaritem))
    let authored: ExactSceneLabel? = snapshot.row(row.node, .label)
    let label = authored == nil ? "" : snapshot.name(row.node)
    return Tab(
      node: row.node, generation: snapshot.node(row.node)?.generation ?? 0, title: title,
      spoken: label.isEmpty || label == title ? nil : label, detail: symbol, badge: badge,
      flags: row.flags, identifier: host.testIds[row.node])
  }

  // A click on the shown tab proposes no row. It presses the tab here, which returns the tab to
  // its first screen. AppKit sends the action after any other click too.
  @objc private func choose() {
    if NSApp.currentEvent?.timestamp != proposed, let item = destination(list.clickedRow) {
      press(item)
    }
  }

  /// The tab under a point in the window, the frame of its row in the list, and the point in it.
  func target(at point: NSPoint) -> (
    node: UInt32, generation: UInt32, row: NSRect, offset: NSPoint
  )? {
    let place = list.convert(point, from: nil)
    let row = list.row(at: place)
    guard list.visibleRect.contains(place), tabs.indices.contains(row) else { return nil }
    let (tab, frame) = (tabs[row], list.rect(ofRow: row))
    return (
      tab.node, tab.generation, frame, NSPoint(x: place.x - frame.minX, y: place.y - frame.minY)
    )
  }

  func destination(_ row: Int) -> Tab? {
    tabs.indices.contains(row) ? tabs[row] : nil
  }

  func sectionKey(_ event: NSEvent) -> Bool { false }

  @discardableResult func press(_ tab: Tab) -> Bool {
    guard !tab.disabled, !tab.inert, host.snapshot?.node(tab.node)?.generation == tab.generation
    else { return false }
    return host.performAccessiblePress(tab.node)
  }

  override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
    guard item.action == #selector(toggleSidebar) else {
      return super.validateUserInterfaceItem(item)
    }
    (item as? NSMenuItem)?.title = macMenuTitle(side.isCollapsed ? "Show Sidebar" : "Hide Sidebar")
    return hasTabs
  }

  func outlineView(_ list: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
    item == nil ? tabs.count : 0
  }

  func outlineView(_ list: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
    NSNumber(value: tabs[index].node)
  }

  func outlineView(_ list: NSOutlineView, isItemExpandable item: Any) -> Bool { false }

  /// The press runs after AppKit has finished with the event, because it can change the rows. While
  /// the button is down the choice can still change, and `choose` presses at the end.
  func outlineView(
    _ list: NSOutlineView, selectionIndexesForProposedSelection rows: IndexSet
  ) -> IndexSet {
    let event = NSApp.currentEvent
    if event?.type != .leftMouseDown, event?.type != .leftMouseDragged, var row = rows.first,
      row != list.selectedRow
    {
      proposed = event?.timestamp
      let step = row > list.selectedRow ? 1 : -1
      // An arrow key passes a disabled tab and an inert one.
      while event?.type == .keyDown, let tab = destination(row),
        tab.disabled || tab.inert
      { row += step }
      if let tab = destination(row) {
        DispatchQueue.main.async { [weak self] in self?.press(tab) }
      }
    }
    return list.selectedRowIndexes
  }

  func outlineView(_ list: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
    guard let tab = tabs.first(where: { $0.node == (item as? NSNumber)?.uint32Value })
    else { return nil }
    let cell = NSTableCellView()
    let (title, badge) = (
      NSTextField(labelWithString: tab.title), NSTextField(labelWithString: tab.badge)
    )
    title.lineBreakMode = .byTruncatingTail
    title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    badge.textColor = .secondaryLabelColor
    let image = icon(tab.detail).map { NSImageView(image: $0) }
    let row = NSStackView(views: (image.map { [$0] } ?? []) + [title, badge])
    row.setHuggingPriority(.defaultLow, for: .horizontal)
    title.setContentHuggingPriority(.defaultLow, for: .horizontal)
    (row.spacing, badge.isHidden) = (6, tab.badge.isEmpty)
    row.frame = cell.bounds
    row.autoresizingMask = [.width, .height]
    cell.addSubview(row)
    (cell.textField, cell.imageView) = (title, image)
    // The symbol stands beside its name.
    image?.cell?.setAccessibilityElement(false)
    if tab.disabled {
      title.textColor = .disabledControlTextColor
      image?.contentTintColor = .disabledControlTextColor
    }
    if let spoken = tab.spoken {
      cell.setAccessibilityLabel(spoken)
      title.cell?.setAccessibilityElement(false)
    }
    cell.setAccessibilityIdentifier(tab.identifier)
    return cell
  }
}

final class MacTabList: NSOutlineView {
  /// The rows that accessibility leaves out. AppKit has no such setting for a row.
  var inert = IndexSet()

  // AppKit reads rows through the attributes, and children through both interfaces.
  override func accessibilityAttributeValue(_ name: NSAccessibility.Attribute) -> Any? {
    let value = super.accessibilityAttributeValue(name)
    guard !inert.isEmpty, [.children, .rows, .visibleRows, .selectedRows].contains(name),
      let elements = value as? NSArray,
      let rows = super.accessibilityAttributeValue(.rows) as? NSArray
    else { return value }
    if inert.count == numberOfRows { return [] }
    let hidden = NSSet(array: inert.filter { $0 < rows.count }.map { rows[$0] })
    return elements.filter { !hidden.contains($0) }
  }

  override func accessibilityChildren() -> [Any]? {
    inert.isEmpty
      ? super.accessibilityChildren() : accessibilityAttributeValue(.children) as? [Any]
  }

  /// An outline view passes the Tab key on, and nothing behind it moves the focus.
  override func keyDown(with event: NSEvent) {
    if (delegate as? MacTabSidebar)?.sectionKey(event) == true { return }
    guard event.keyCode == 48,
      event.modifierFlags.isDisjoint(with: [.command, .control, .option])
    else { return super.keyDown(with: event) }
    if event.modifierFlags.contains(.shift) {
      window?.selectKeyView(preceding: self)
    } else {
      window?.selectKeyView(following: self)
    }
  }
}

@MainActor func placeMacPage(_ window: ExactWindow, _ page: SessionView) {
  let frame = window.frame
  let sidebar = WindowSidebar(page, minimumHeight: window.contentMinSize.height)
  sidebar.view.frame = page.frame
  window.contentViewController = sidebar
  // A new content controller gives the window its own size.
  window.setFrame(frame, display: false)
}

@MainActor @inline(__always) private func sidebarContainer<T: NSView>(
  _ scroll: NSScrollView, _ list: T
) -> NSView {
  scroll.documentView = list
  return scroll
}
@inline(__always) private func updateSidebarVisibility<T>(_: T) {}
@inline(__always) private func mountSidebarContent<T>(
  _: NSSplitViewItem, _: T, _: Snapshot, _: UInt32?
) {}
@inline(__always) private func resizeSidebarContent<T>(_: T, _: Snapshot) {}

@inline(__always) private func sampleTabPresentation<T: NSView>(_: T) {}

@MainActor func updateMacSidebar(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {
  defer {
    resizeSidebarContent(host, snapshot)
    sampleTabPresentation(host)
  }
  let (bar, label) = (SceneTable.tabbar.rawValue, SceneTable.label.rawValue)
  let isTab = { (id: UInt32) in
    (snapshot.row(id, .tabbaritem) as ExactSceneTabBarItem?) != nil
  }
  guard
    (revision.header.tables & (1 << SceneTable.entry.rawValue) != 0
      && (host.window?.contentViewController as? MacTabSidebar)?.hasSections == true)
      || revision.header.whole != 0 || !revision.tab_bars.isEmpty || !revision.tab_bar_items.isEmpty
      || revision.labels.contains(where: { isTab($0.node) })
      || revision.removals.contains(where: {
        $0.table == bar || $0.table == SceneTable.tabbaritem.rawValue
          || $0.table == label && isTab(UInt32(truncatingIfNeeded: $0.key))
      })
  else { return }
  (host.window?.contentViewController as? MacTabSidebar)?.sync(snapshot)
}

/// Whether the sidebar shows this tab. Its row in the page is covered and has no size.
func macSidebarTab(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  guard let tab: ExactSceneTabBarItem = snapshot.row(id, .tabbaritem),
    let bar: ExactSceneTabBar = snapshot.row(tab.bar, .tabbar)
  else { return false }
  return bar.adaptive != 0 && bar.hidden == 0
}

@MainActor func appendMacSidebar(_ host: SessionView, _ stops: inout [NSView], in window: NSWindow)
{
  guard let sidebar = window.contentViewController as? MacTabSidebar,
    !sidebar.splitViewItems[0].isCollapsed, sidebar.hasTabs,
    sidebar.list.isAccessibilityElement()
  else { return }
  stops.append(sidebar.list)
}
