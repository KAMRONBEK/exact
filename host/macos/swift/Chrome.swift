import AppKit
import Foundation

@inline(__always) @MainActor private func toolbarSelect<T>(_: T, _: NSToolbarItem, _: UInt32)
  -> Bool
{
  false
}

/// Native macOS window chrome, toolbar projection, workspace installation, drag regions,
/// and translucent/Liquid Glass material surfaces (`Trap 24`) (`LLP 1115.002`, `LLP 1252` Slice 2).

// Only apps with a window command set link the concrete overloads.
@inline(__always) private func macReconcileCommands<T, U>(_: T, _: U) -> Bool { false }
@inline(__always)
private func macCommandDefaults<T>(_: T, _: NSToolbar, restoring: Bool) -> [NSToolbarItem
  .Identifier]?
{ nil }
@inline(__always) private func macItemPreview<T>(_: T) -> NSToolbarItem? { nil }
@inline(__always) private func macCommandItem<T>(_: T, _: NSToolbar, _: NSToolbarItem.Identifier)
  -> NSToolbarItem?
{ nil }

/// Native macOS toolbar delegate minting fresh `NSToolbarItem` instances per toolbar so multi-window
/// apps never collide on shared toolbar items (`Exact2 Trap 29`).
final class MacToolbarHost: MacToolbarState, NSToolbarDelegate, NSToolbarItemValidation {
  struct ItemSpec: Equatable {
    let identifier: String
    let title: String
    let toolTip: String?
    let symbolName: String?
    let nodeId: UInt32
    var enabled: Bool
    let leading: Bool
    var flags: UInt32 = 0
    var isSearchControl: Bool { flags & 2048 != 0 }
    var selected: Bool { flags & 512 != 0 }
    // Changes to the scope options or a command's spoken name also refresh the item.
    var detail: String?
    var hasMenu = false
    var group = MacToolbarGroup()
    var symbolPoints: Float?
  }

  struct Action: Equatable {
    let route: UInt32
    let ordinal: UInt32
    var item: ItemSpec
    var field = false
  }

  var primaryScrolls: [UInt32: UInt32] = [:]
  var actions = MacProjectionIndex<Action>()
  weak var host: SessionView?
  var toolbar: NSToolbar
  private(set) var items: [ItemSpec] = []
  private(set) var searchItem: NSToolbarItem?
  private(set) var segments: [NSToolbarItem] = []
  private(set) var showBackButton = false
  var confirmingField: (id: UInt32, generation: UInt32)?
  var back: (id: UInt32, enabled: Bool)? {
    didSet { if back == nil { backLabel = nil } }
  }
  var backLabel: String? {
    didSet { if oldValue != backLabel, let backItem { nameBack(backItem) } }
  }

  /// The first item of the page.
  private var firstItem: NSToolbarItem? {
    guard let sidebar = macSidebarItems(self) else { return toolbar.items.first }
    return toolbar.items.dropFirst(sidebar.count).first
  }

  private var backItem: NSToolbarItem? {
    guard let item = firstItem, item.itemIdentifier == Self.backId else { return nil }
    return item
  }

  private func nameBack(_ item: NSToolbarItem) {
    let image = NSImage(systemSymbolName: "chevron.backward", accessibilityDescription: backLabel)
    item.label = backLabel ?? image?.accessibilityDescription ?? "Back"
    item.image = image
  }

  func validateToolbarItem(_ item: NSToolbarItem) -> Bool {
    guard item.itemIdentifier == Self.backId else { return item.isEnabled }
    return host?.routeRoots.backAllowed == true && (back?.enabled ?? true)
  }

  init(identifier: String, host: SessionView) {
    self.host = host
    self.toolbar = NSToolbar(identifier: NSToolbar.Identifier(identifier))
    super.init()
    self.toolbar.delegate = self
    self.toolbar.displayMode = .iconOnly
    self.toolbar.allowsUserCustomization = false
  }

  static func of(_ host: SessionView) -> MacToolbarHost {
    let owner =
      (host.toolbarHostStorage as? MacToolbarHost)
      ?? MacToolbarHost(
        identifier: "exact.macos.toolbar.\(ObjectIdentifier(host).hashValue)", host: host)
    host.toolbarHostStorage = owner
    return owner
  }

  /// A page without an outlet has an entry without a node. Its actions name the page.
  func routes(_ active: Set<UInt32>, in snapshot: Snapshot) -> Set<UInt32> {
    guard active == [0] else { return active }
    return active.union(Set(actions.values.map(\.route)).filter(snapshot.showsOutsideStack))
  }

  /// Keep Back visible but disabled while the root withholds it.
  func sync(
    items newItems: [ItemSpec], showBack: Bool, search: NSToolbarItem? = nil,
    segments newSegments: [NSToolbarItem] = []
  ) {
    if let backItem { backItem.isEnabled = validateToolbarItem(backItem) }
    guard
      newItems != items || showBack != showBackButton || search !== searchItem
        || !newSegments.elementsEqual(segments, by: ===)
    else { return }
    let previous = items
    items = newItems
    showBackButton = showBack
    searchItem = search
    segments = newSegments
    if macReconcileCommands(self, previous) { return }
    // Leave the sidebar's items, Back, the segments and the live field with its shared editor.
    let lead = macSidebarItems(self)?.count ?? 0
    for (index, item) in toolbar.items.enumerated().dropFirst(lead).reversed()
    where item !== search && !segments.contains(item) && !(showBack && item === backItem) {
      toolbar.removeItem(at: index)
    }
    for (index, id) in toolbarDefaultItemIdentifiers(toolbar).enumerated()
    where !toolbar.items.indices.contains(index) || toolbar.items[index].itemIdentifier != id {
      toolbar.insertItem(withItemIdentifier: id, at: index)
    }
    toolbar.centeredItemIdentifiers = Set(segments.map(\.itemIdentifier))
  }

  var identifiers: [NSToolbarItem.Identifier] {
    func names(_ leading: Bool) -> [NSToolbarItem.Identifier] {
      items.filter { $0.leading == leading }.map { NSToolbarItem.Identifier($0.identifier) }
    }
    return names(true) + segments.map(\.itemIdentifier) + names(false)
      + (searchItem.map { [$0.itemIdentifier] } ?? [])
  }

  static let backId = NSToolbarItem.Identifier("exact.nav.back")

  private func afterSidebar(_ own: [NSToolbarItem.Identifier]) -> [NSToolbarItem.Identifier] {
    macSidebarItems(self).map { $0 + own } ?? own
  }

  func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
    macCommandDefaults(self, toolbar, restoring: false) ?? afterSidebar([Self.backId] + identifiers)
  }

  func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
    macCommandDefaults(self, toolbar, restoring: true)
      ?? afterSidebar((showBackButton ? [Self.backId] : []) + identifiers)
  }

  func toolbar(
    _ toolbar: NSToolbar, itemForItemIdentifier itemIdentifier: NSToolbarItem.Identifier,
    willBeInsertedIntoToolbar flag: Bool
  ) -> NSToolbarItem? {
    if let searchItem, itemIdentifier == searchItem.itemIdentifier {
      return flag ? searchItem : macItemPreview(searchItem)
    }
    if let item = segments.first(where: { $0.itemIdentifier == itemIdentifier }) {
      return flag ? item : macItemPreview(item)
    }
    if itemIdentifier == Self.backId {
      let item = NSToolbarItem(itemIdentifier: itemIdentifier)
      nameBack(item)
      item.isNavigational = true
      item.target = self
      item.action = #selector(handleBack(_:))
      item.isEnabled = validateToolbarItem(item)
      return item
    }
    if let command = macCommandItem(self, toolbar, itemIdentifier) { return command }
    guard let spec = items.first(where: { $0.identifier == itemIdentifier.rawValue })
    else { return macSidebarDivider(self, itemIdentifier) }
    if let group = spec.group.item(self, spec) { return group }
    // Always mint a fresh `NSToolbarItem` per toolbar (`Exact2 Trap 29`).
    let item = NSToolbarItem(itemIdentifier: itemIdentifier)
    macApplyPriority(item, spec.flags)
    item.label = spec.title
    item.isNavigational = spec.leading
    item.toolTip = spec.toolTip ?? spec.title
    item.isEnabled = spec.enabled
    item.tag = Int(spec.nodeId)
    if spec.flags & 1024 != 0 {
      item.view = macToolbarScopes(host, spec.nodeId, spec.enabled)
      return item
    }
    if toolbarSelect(self, item, spec.nodeId) { return item }
    configureAction(item, spec)
    return item
  }

  @MainActor func configureAction(_ item: NSToolbarItem, _ spec: ItemSpec, spoken: String? = nil) {
    let icon = spec.icon
    let press = #selector(handleItem(_:))
    let menuButton = spec.hasMenu ? toolbarMenuButton(spec.title, self, press) : nil
    let busy = isMacToolbarSpinner(spec.symbolName)
    if let icon, spec.flags & ~macPriorityMask == 0, !MacShare.anchorsItems, menuButton == nil,
      spoken == nil
    {
      item.image = icon
    } else {
      let btn = menuButton ?? NSButton(title: spec.title, target: self, action: press)
      if let icon {
        // The button that AppKit makes for an image item has these values.
        btn.image = icon
        btn.imagePosition = .imageOnly
        btn.imageScaling = .scaleNone
        btn.setAccessibilityLabel(spec.title)
      }
      if spec.isSearchControl || spec.selected {
        btn.setButtonType(.pushOnPushOff)
        btn.state = spec.selected ? .on : .off
        btn.setAccessibilityLabel(spec.title)
      }
      if busy { showMacToolbarSpinner(spec.symbolName, in: btn) }
      if let spoken { btn.setAccessibilityLabel(spoken) }
      installButton(btn, on: item, for: spec)
    }
    item.target = self
    item.action = #selector(handleItem(_:))
  }

  private func installButton(_ btn: NSButton, on item: NSToolbarItem, for spec: ItemSpec) {
    btn.bezelStyle = .texturedRounded
    btn.tag = Int(spec.nodeId)
    btn.isEnabled = spec.enabled
    btn.toolTip = item.toolTip
    item.view = btn
    // AppKit's own entry in the overflow menu is always off for an item with a view.
    let entry = NSMenuItem(
      title: spec.title, action: spec.enabled ? #selector(handleItem(_:)) : nil, keyEquivalent: ""
    )
    entry.target = self
    entry.tag = btn.tag
    entry.state = btn.state
    item.menuFormRepresentation = entry
  }

  @objc private func handleBack(_ sender: Any?) {
    guard let host, !host.routeSheets.transitioning, macInputWindow(host)?.toolbar === toolbar,
      let item = sender as? NSToolbarItem, item === firstItem, item.isEnabled
    else { return }
    _ = host.performNavigationBack()
  }

  @objc func handleItem(_ sender: AnyObject?) {
    guard
      let tag = (sender as? NSToolbarItem)?.tag ?? (sender as? NSControl)?.tag
        ?? (sender as? NSMenuItem)?.tag,
      let host = accepting(sender)
    else { return }
    _ = host.performAccessiblePress(UInt32(clamping: tag), nativeButton: true)
  }

  /// The page, if a click on this item reaches it.
  func accepting(_ sender: AnyObject?) -> SessionView? {
    // An open popover leaves the title bar of the window under it usable.
    guard let host, !host.routeSheets.transitioning, macModalDialog(host) == nil,
      (host.routeSheets.front ?? host.window)?.toolbar === toolbar,
      toolbar.items.contains(where: {
        $0.isEnabled
          && ($0 === sender || $0.view === sender || $0.menuFormRepresentation === sender)
      })
    else { return nil }
    return host
  }
}

extension MacToolbarHost.ItemSpec {
  @MainActor var icon: NSImage? {
    symbolName.flatMap {
      if let icon = macTemplateIcon($0, symbolPoints.map { CGFloat($0) } ?? 17) {
        return icon
      }
      let image = NSImage(systemSymbolName: $0, accessibilityDescription: title)
      guard let symbolPoints else { return image }
      return image?.withSymbolConfiguration(
        .init(pointSize: CGFloat(symbolPoints), weight: .regular))
    }
  }
}

// An app whose tabs can be a sidebar links the concrete overloads.
@inline(__always) func macSidebarItems<T>(_: T) -> [NSToolbarItem.Identifier]? { nil }
@inline(__always) private func macSidebarDivider<T>(_: T, _: NSToolbarItem.Identifier)
  -> NSToolbarItem?
{ nil }

/// Reuse windows by target and apply the app's appearance across sessions
/// (LLP 1212.000, LLP 1252, LLP 1258.001 D2/D3).
final class MacWindowRegistry: NSObject, NSWindowDelegate {
  var files = MacFileOpens()
  private var windows: [UInt64: ExactWindow] = [:]
  // A link can request reuse even when the route has no window policy.
  private var requests: [UInt64: (target: String?, url: String, epoch: UInt64)] = [:]
  private var lastSettings: (root: String, pane: String, epoch: UInt64)?
  // The primary keeps session 1 even when AppKit restores it last.
  private var nextId: UInt64 = 2

  func allocateSessionId() -> UInt64 {
    defer { nextId += 1 }
    return nextId
  }
  var appHandle: UnsafeMutableRawPointer?

  func register(_ window: ExactWindow, sessionId: UInt64 = 0) -> UInt64 {
    let id = sessionId != 0 ? sessionId : nextId
    nextId = max(nextId, id + 1)
    window.delegate = self
    windows[id] = window
    return id
  }

  func windowName(_ sessionId: UInt64) -> String {
    let prefix = "exact:window:"
    guard let target = requests[sessionId]?.target, target.hasPrefix(prefix) else { return "" }
    return String(target.dropFirst(prefix.count))
  }

  func settingsRoot(_ sessionId: UInt64) -> String? {
    guard let request = requests[sessionId], request.target == "exact:window:settings" else {
      return nil
    }
    return request.url
  }

  func findWindow(sessionId: UInt64, targetId: String?) -> ExactWindow? {
    if let window = windows[sessionId] { return window }
    guard let targetId else { return nil }
    if targetId == "exact:window:main",
      let primary = windows.values.first(where: { $0.sessionView?.isPrimaryWindow == true })
    {
      return primary
    }
    for (id, request) in requests where request.target == targetId {
      guard let win = windows[id], let host = win.sessionView else { continue }
      if host.snapshot == nil || targetId.hasPrefix("exact:window:") { return win }
      if macosHasMultiWindow, let session = host.session,
        stringBytes({ exact_session_url(session, $0) }) == request.url
      {
        return win
      }
    }
    return nil
  }

  /// The windows went back to `/`, so none shows what it was opened for.
  func forgetRequests() { requests = [:] }

  // The retiring worker can still unregister its id after the new session opens.
  fileprivate func replaceSession(_ window: ExactWindow, _ id: UInt64) -> UInt64 {
    requests[id] = nil
    windows[id] = nil
    return register(window)
  }

  @MainActor func protocolCandidates(epoch: UInt64) -> [SessionView] {
    // AppKit leaves hidden windows out of its ordering. Keep those sessions
    // eligible after visible matches, in their creation order.
    var remaining = windows
    var ordered: [SessionView] = []
    func append(_ window: ExactWindow) {
      guard let view = window.sessionView, !view.retired, remaining[view.sessionId] === window
      else { return }
      remaining.removeValue(forKey: view.sessionId)
      if view.snapshot == nil, let request = requests[view.sessionId], request.epoch != epoch {
        return
      }
      ordered.append(view)
    }
    for case let win as ExactWindow in NSApp.orderedWindows where !win.isMiniaturized {
      append(win)
      for case let tab as ExactWindow in win.tabbedWindows ?? [] { append(tab) }
    }
    for id in remaining.keys.sorted() {
      if let win = remaining[id] { append(win) }
    }
    return ordered
  }

  func checkOpening(_ host: SessionView, epoch: UInt64) -> Bool {
    guard host.firstFrameTime == nil, let request = requests[host.sessionId] else { return true }
    let current = request.epoch == epoch
    if !current { host.window?.close() }
    return current
  }

  func applyAppSchemeToAllWindows(_ scheme: UInt8) {
    windows.values.forEach { $0.sessionView?.applyWindowScheme(UInt32(scheme)) }
  }

  /// Records where a named window reopens. A window that closes before its first page has not
  /// been placed by anyone, and full screen is not a place to return to.
  func saveFrame(of window: ExactWindow) {
    guard (window.tabbedWindows?.count ?? 0) < 2,
      let host = window.sessionView, host.snapshot != nil, !windowName(host.sessionId).isEmpty,
      let target = requests[host.sessionId]?.target
    else { return }
    window.saveFrame(target)
  }

  enum Placement { case automatic, separate, tab }

  /// Opens or shows the window that the page of `host` asked for, at the size of that page.
  @MainActor func openWindow(
    askedBy host: SessionView, planData: Data = Data(), url: String, target: String, reuse: Bool,
    epoch: UInt64, placement: Placement = .automatic
  ) {
    _ = openAuxiliaryWindow(
      planData: planData, url: url, title: host.window?.title ?? "Exact",
      size: host.frame.width > 100
        // A sidebar takes its width from the page, not from the window.
        ? NSSize(
          width: host.window?.contentLayoutRect.width ?? host.frame.width, height: host.frame.height
        )
        : NSSize(width: 680, height: 500),
      targetId: target.isEmpty ? nil : target, reuse: reuse, epoch: epoch,
      placement: placement, source: host.window)
  }

  @MainActor func openAuxiliaryWindow(
    planData: Data, url: String, title: String, size: NSSize, targetId: String? = nil,
    reuse: Bool, epoch: UInt64, present: Bool = true,
    placement: Placement = .automatic, source: NSWindow? = nil, restoring: ExactWindow? = nil,
    prepare: (ExactWindow, SessionView) -> Void = { _, _ in }
  ) -> ExactWindow {
    let named = macosHasNamedWindows && targetId?.hasPrefix("exact:window:") == true
    let settings = targetId == "exact:window:settings"
    if reuse, let targetId, !targetId.isEmpty,
      let existing = findWindow(
        sessionId: findAppWindowByTarget(appHandle, targetId), targetId: targetId)
    {
      if named, let host = existing.sessionView,
        let session = host.session, !(settings && requests[host.sessionId]?.url == url),
        stringBytes({ exact_session_url(session, $0) }) != url
      {
        let opened = Array(url.utf8).withUnsafeBufferPointer {
          exact_session_open(session, $0.baseAddress, $0.count)
        }
        if opened { host.take() }
      }
      showMacWindow(existing)
      return existing
    }
    let sessionId = allocateSessionId()
    let win =
      restoring
      ?? ExactWindow(
        title: title, contentRect: NSRect(origin: .zero, size: size),
        style: settings
          ? [.titled, .closable, .resizable] : [.titled, .closable, .miniaturizable, .resizable],
        named: named)
    if named, let targetId,
      let overrides = ExactWindow.options["named"] as? [String: [String: Double]],
      let sizes = overrides[String(targetId.dropFirst("exact:window:".count))],
      let width = sizes["width"], let height = sizes["height"],
      let minWidth = sizes["minWidth"], let minHeight = sizes["minHeight"]
    {
      win.contentMinSize = NSSize(width: minWidth, height: minHeight)
      win.setContentSize(NSSize(width: width, height: height))
      win.center()
    }
    var frame = win.frame
    if named, let targetId, let saved = win.restoreFrame(targetId) { frame = saved }
    var startURL = url
    if settings {
      win.tabbingMode = .disallowed
      win.collectionBehavior.insert(.fullScreenNone)
      win.standardWindowButton(.zoomButton)?.isEnabled = false
      if let saved = lastSettings, saved.epoch == epoch, saved.root == url {
        startURL = saved.pane
      }
    }
    if named {
      frame.size = frame.size.atLeast(win.minSize)
      if frame != win.frame { win.setFrame(frame, display: false) }
    }
    let view = SessionView(
      planData: planData, startURL: startURL, frame: win.contentLayoutRect,
      appHandle: appHandle,
      sessionId: sessionId,
      isPrimary: false, rooted: true)
    view.autoresizingMask = [.width, .height]
    if let ap = windows.values.first?.appearance {
      win.appearance = ap
      view.appearance = ap
    }
    if !named { enableMacRestoration(win, primary: false) }
    prepare(win, view)
    placeMacPage(win, view)
    win.sessionView = view
    win.initialFirstResponder = view
    _ = register(win, sessionId: sessionId)
    requests[sessionId] = (targetId, url, epoch)
    MainActor.assumeIsolated { installMacWorkspace(win, view) }
    view.bootIfNeeded()
    if present && windows[sessionId] != nil && !ExactWindow.headless {
      if !settings && placement != .automatic {
        if placement == .tab, let source, source.tabbingMode != .disallowed {
          source.addTabbedWindow(win, ordered: .above)
        } else {
          win.tabbingMode = .disallowed
        }
      }
      win.makeKeyAndOrderFront(nil)
      if macAutomatic { (NSApp.delegate as? ExactMacAppDelegate)?.updateMacActivation() }
      // A separate window can itself receive tabs after its first presentation.
      if !settings && placement != .automatic { win.tabbingMode = .automatic }
    }
    return win
  }

  func windowShouldClose(_ sender: NSWindow) -> Bool {
    guard let window = sender as? ExactWindow else { return true }
    return allowsMacClose(window) && !hideMacWindowIfKept(window) && canCloseMacWorkspace(window)
  }

  func windowWillClose(_ notification: Notification) {
    guard let win = notification.object as? ExactWindow else { return }
    if let sv = win.sessionView {
      if macosHasMultiWindow, let request = requests[sv.sessionId],
        request.target == "exact:window:settings",
        let session = sv.session, sv.snapshot != nil
      {
        let pane = stringBytes { exact_session_url(session, $0) }
        lastSettings = (request.url, pane, request.epoch)
      }
      sv.retireWindow()
      (NSApp.delegate as? ExactMacAppDelegate)?.releasePrimaryWindow(win)
    }
    // Re-resolve key safely without retaining a stale array index (`Exact2 Trap 27`).
    if let pair = windows.first(where: { $0.value === win }) {
      windows.removeValue(forKey: pair.key)
      requests.removeValue(forKey: pair.key)
    }
  }

  func teardownAuxiliarySessions() {
    if macosHasNamedWindows { windows.values.forEach(saveFrame) }
    // A module can close a window while it releases its resources.
    let sessions = windows.values.compactMap(\.sessionView)
    for session in sessions where !session.isPrimaryWindow {
      session.teardownForTermination()
    }
  }

  var liveCount: Int { windows.count }
}

@MainActor func replacementSessionId(_ window: ExactWindow, _ id: UInt64) -> UInt64 {
  (window.delegate as? MacWindowRegistry)?.replaceSession(window, id) ?? (id + 1)
}
