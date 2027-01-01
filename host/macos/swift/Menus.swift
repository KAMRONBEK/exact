import AppKit
import Foundation

/// Menu key equivalents and event dispatch use the same logical key and modifiers (LLP 1253.001).
struct MacKeyChord: Hashable {
  static let copy = MacKeyChord(key: "c", modifiers: .command)
  static let cut = MacKeyChord(key: "x", modifiers: .command)
  static let settings = MacKeyChord(key: ",", modifiers: .command)
  static let sidebar = MacKeyChord(key: "s", modifiers: [.command, .control])
  let key: String
  let modifiers: NSEvent.ModifierFlags

  // AppKit matches the resulting printable character. Only the authored
  // spelling needs translation. An event already carries the layout's glyph.
  private static let shiftedTable: [String?] = {
    var table = [String?](repeating: nil, count: 128)
    for (a, b) in zip("`1234567890-=[]\\;',./".utf8, "~!@#$%^&*()_+{}|:\"<>?") {
      table[Int(a)] = String(b)
    }
    return table
  }()

  fileprivate init(key: String, modifiers: NSEvent.ModifierFlags) {
    let shifted = modifiers.contains(.shift)
    if shifted, key.utf8.count == 1, let b = key.utf8.first, (33...126).contains(b) {
      self.key = (97...122).contains(b) ? String(UnicodeScalar(b - 32)) : key
    } else if shifted, key.first?.isLowercase == true,
      case let upper = key.uppercased(), upper.count == 1
    {
      self.key = upper
    } else {
      self.key = key
      self.modifiers = modifiers
      return
    }
    self.modifiers = modifiers.subtracting(.shift)
  }

  var belongsToEditor: Bool {
    modifiers.intersection([.command, .control]).isEmpty
      || (modifiers == [.command, .option] && key == "V")
      || macEditorArrow(self)
      || (modifiers == .command
        && (key == "a" || key == "c" || key == "v" || key == "x" || key == "z" || key == "Z"))
  }

  var typesCharacter: Bool {
    guard modifiers.isDisjoint(with: [.command, .control]), let scalar = key.unicodeScalars.first
    else { return false }
    return !CharacterSet.controlCharacters.contains(scalar)
      && !(0xF700...0xF8FF).contains(scalar.value)
  }

  var formatsMarkdown: Bool { modifiers == .command && macMarkdownCommand(key) != nil }

  func hash(into hasher: inout Hasher) {
    hasher.combine(key)
    hasher.combine(modifiers.rawValue)
  }

  static func from(_ event: NSEvent) -> MacKeyChord? {
    let modifiers = event.modifierFlags.intersection([.shift, .control, .option, .command])
    // AppKit supplies the logical key with Shift preserved. Translating the physical
    // key again can change it across layouts and initializes keyboard services here.
    let raw =
      event.charactersIgnoringModifiers
      ?? event.characters(byApplyingModifiers: modifiers.contains(.shift) ? [.shift] : []) ?? ""
    // AppKit gives keypad Enter a different character from Return.
    if event.keyCode == 76 && raw == "\u{3}" { return MacKeyChord(key: "\r", modifiers: modifiers) }
    // And Shift+Tab the back-tab character (`NSBackTabCharacter`) in place of Tab.
    if raw == "\u{19}" { return MacKeyChord(key: "\t", modifiers: modifiers) }
    guard !raw.isEmpty else { return nil }
    if raw.utf8.count == 1, let b = raw.utf8.first, b < 128 {
      let lower = (65...90).contains(b) && !modifiers.contains(.shift)
      return MacKeyChord(key: lower ? String(UnicodeScalar(b + 32)) : raw, modifiers: modifiers)
    }
    return MacKeyChord(key: raw.lowercased(), modifiers: modifiers)
  }

  /// Parse an authored `aria-keyshortcuts` token such as `"Meta+,"`, `"Meta+Shift+K"`,
  /// `"Control+S"`, `"Alt+Enter"` into a normalized `MacKeyChord` (`LLP 1258.001` D2).
  static func parse(_ spec: String) -> MacKeyChord? {
    var token = spec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if token == "+" { token = "plus" }
    if token.hasSuffix("++") { token = String(token.dropLast()) + "plus" }
    let parts = token.split(separator: "+", omittingEmptySubsequences: false)
    guard let last = parts.last, let key = logicalKey(last) else { return nil }
    var modifiers: NSEvent.ModifierFlags = []
    for part in parts.dropLast() {
      switch part {
      case "meta", "cmd", "command": modifiers.insert(.command)
      case "shift": modifiers.insert(.shift)
      case "alt", "option": modifiers.insert(.option)
      case "control", "ctrl": modifiers.insert(.control)
      default: return nil
      }
    }
    let shifted =
      modifiers.contains(.shift) && key.utf8.count == 1
      ? key.utf8.first.flatMap { $0 < 128 ? Self.shiftedTable[Int($0)] : nil } : nil
    return MacKeyChord(key: shifted ?? key, modifiers: modifiers)
  }

  private static func logicalKey(_ name: Substring) -> String? {
    if name.count == 1 { return String(name) }
    let code: Int
    switch name {
    case "space", "spacebar": return " "
    case "enter", "return": return "\r"
    case "escape", "esc": return "\u{1B}"
    case "tab": return "\t"
    case "backspace": return "\u{7F}"
    case "plus": return "+"
    case "comma": return ","
    case "delete": code = NSDeleteFunctionKey
    case "insert": code = NSInsertFunctionKey
    case "arrowup": code = NSUpArrowFunctionKey
    case "arrowdown": code = NSDownArrowFunctionKey
    case "arrowleft": code = NSLeftArrowFunctionKey
    case "arrowright": code = NSRightArrowFunctionKey
    case "home": code = NSHomeFunctionKey
    case "end": code = NSEndFunctionKey
    case "pageup": code = NSPageUpFunctionKey
    case "pagedown": code = NSPageDownFunctionKey
    default:
      guard name.first == "f", let n = Int(name.dropFirst()), (1...35).contains(n),
        name == "f\(n)"
      else { return macPadKey(name) }
      code = NSF1FunctionKey + n - 1
    }
    return UnicodeScalar(code).map(String.init)
  }

}

/// Contract validates the placement. Keep the title literal, including spaces and case.
func macMenuPlacement(_ raw: String)
  -> (title: String?, startsSection: Bool, dock: Bool, search: Bool)?
{
  var tokens = raw
  var custom: String?
  if let open = raw.range(of: "menu("), let close = raw.firstIndex(of: ")"), close > open.upperBound
  {
    custom = String(raw[open.upperBound..<close])
    tokens.removeSubrange(open.lowerBound...close)
  }
  let parts = tokens.split(whereSeparator: \.isWhitespace)
  let separator = parts.contains("separator")
  let dock = parts.contains("dock")
  if let custom { return (custom, separator, dock, false) }
  let id = parts.first { $0 != "dock" && $0 != "separator" } ?? ""
  switch id {
  case "status": return (nil, false, false, false)
  case "search": return (nil, separator, false, true)
  case "app", "about": return ("", separator, dock, false)
  case "file", "edit", "view", "go", "window", "help":
    return (id.capitalized, separator, dock, false)
  default: return dock ? (nil, false, true, false) : nil
  }
}

/// Projected menu or Dock item owned by one `SessionView` (`LLP 1253.001` D2, `P12`).
struct MacProjectedMenuItem: Equatable {
  let menuTitle: String?
  let title: String
  let nodeId: UInt32
  let generation: UInt32
  let chord: MacKeyChord?
  var enabled: Bool
  let checked: Bool
  let startsSection: Bool
  let toolTip: String?
  var physical = false
  var inDock = false
  var inSearch = false
  var inStatusBar: Bool { menuTitle == nil && !inDock && !inSearch }
  var isDefaultSettings = false

  func sameCommand(as other: Self) -> Bool {
    nodeId == other.nodeId && generation == other.generation
      && menuTitle == other.menuTitle && startsSection == other.startsSection
      && physical == other.physical && chord == other.chord
      && isDefaultSettings == other.isDefaultSettings
  }
}

/// The delegate owns one menu bar. Only the key session can dispatch its commands.
@MainActor
final class MacMainMenuController: NSObject {
  private(set) weak var activeHost: MacMenuHost?
  private weak var bar: NSMenu?
  private let standard = MacStandardMenus()
  private var deactivating = false
  var dockStorage: AnyObject?

  override init() {
    super.init()
    for name in [
      NSApplication.willHideNotification, NSApplication.willResignActiveNotification,
      NSApplication.didBecomeActiveNotification, NSWindow.didBecomeKeyNotification,
      NSWindow.didResignKeyNotification, NSWindow.willCloseNotification,
    ] {
      NotificationCenter.default.addObserver(
        self, selector: #selector(changed), name: name, object: nil)
    }
  }

  @objc private func changed(_ note: Notification) {
    switch note.name {
    case NSWindow.didResignKeyNotification:
      guard !deactivating, let host = activeHost?.host, let window = host.window,
        note.object as? NSWindow === window
      else { return }
      if let next = NSApp.keyWindow as? ExactWindow, next !== window { return }
      let kept =
        host.isPrimaryWindow && (NSApp.delegate as? ExactMacAppDelegate)?.keptWindow.active == true
      if !NSApp.isActive && (window.isMiniaturized || kept) { return }
      clear()
    case NSWindow.willCloseNotification:
      if note.object as? NSWindow === activeHost?.host?.window { clear() }
    case NSWindow.didBecomeKeyNotification:
      if (note.object as? ExactWindow)?.sessionView?.menuHostStorage == nil { clear() }
    case NSApplication.didBecomeActiveNotification:
      deactivating = false
      if activeHost?.host?.isWindowKey != true { clear() }
    default: deactivating = true
    }
  }

  func activate(_ menuHost: MacMenuHost) {
    deactivating = false
    guard let main = NSApp.mainMenu else { return }
    if bar !== main {
      clear()
      standard.install(on: main)
      bar = main
    }
    if activeHost !== menuHost {
      activeHost?.removeProjectedMenusFromMainMenu()
      activeHost = menuHost
      menuHost.offerStandardKeys(main)
      activateMacDock(self, menuHost)
    }
    menuHost.syncMountedProjection()
  }

  private func clear() {
    activeHost?.removeProjectedMenusFromMainMenu()
    activeHost = nil
    standard.restore()
    bar = nil
  }
}

private final class MacStandardMenus {
  static let omissions =
    (Bundle.main.object(forInfoDictionaryKey: "ExactMenuRemove") as? String ?? "")
    .split(whereSeparator: \.isWhitespace)
  private let removed = Set(omissions.flatMap { selectors[$0] ?? [] })
  private let closeKey =
    (Bundle.main.object(forInfoDictionaryKey: "ExactMenuKeys") as? String ?? "")
    .split(whereSeparator: \.isWhitespace).first { $0.hasPrefix("close-window=") }
    .map { String($0.dropFirst("close-window=".count)) }
  private var originalKey: (NSMenuItem, String, NSEvent.ModifierFlags)?
  private var detached: [(NSMenu, Int, NSMenuItem)] = []

  // Match native actions before adding authored items. Titles can be localized
  // and an authored command can have exactly the same name.
  @MainActor func install(on bar: NSMenu) {
    guard closeKey != nil || !removed.isEmpty else { return }
    for top in bar.items {
      guard let menu = top.submenu else { continue }
      for (index, item) in menu.items.enumerated() {
        guard let action = item.action else { continue }
        if action == #selector(NSWindow.performClose(_:)), let closeKey, originalKey == nil {
          originalKey = (item, item.keyEquivalent, item.keyEquivalentModifierMask)
          let chord = MacKeyChord.parse(closeKey)
          item.keyEquivalent = chord?.key ?? ""
          item.keyEquivalentModifierMask = chord?.modifiers ?? []
        } else if removed.contains(action) {
          detached.append((menu, index, item))
          menu.removeItem(item)
        }
      }
    }
  }

  @MainActor func restore() {
    if let (item, key, flags) = originalKey {
      item.keyEquivalent = key
      item.keyEquivalentModifierMask = flags
      originalKey = nil
    }
    for (menu, index, item) in detached where item.menu == nil {
      menu.insertItem(item, at: min(index, menu.numberOfItems))
    }
    detached.removeAll(keepingCapacity: true)
  }

  private static let selectors: [Substring: [Selector]] = [
    "minimize": [#selector(NSWindow.performMiniaturize(_:))],
    "zoom": [#selector(NSWindow.performZoom(_:)), #selector(NSWindow.zoom(_:))],
    "bring-all-to-front": [#selector(NSApplication.arrangeInFront(_:))],
    "enter-full-screen": [#selector(NSWindow.toggleFullScreen(_:))],
    "show-tab-bar": [#selector(NSWindow.toggleTabBar(_:))],
    "show-all-tabs": [#selector(NSWindow.toggleTabOverview(_:))],
    "show-previous-tab": [#selector(NSWindow.selectPreviousTab(_:))],
    "show-next-tab": [#selector(NSWindow.selectNextTab(_:))],
    "move-tab-to-new-window": [#selector(NSWindow.moveTabToNewWindow(_:))],
    "merge-all-windows": [#selector(NSWindow.mergeAllWindows(_:))],
    "paste-and-match-style": [#selector(NSTextView.pasteAsPlainText(_:))],
    "app-help": [#selector(NSApplication.showHelp(_:))],
  ]
}

final class MacMenuHost: NSObject, NSMenuDelegate {
  let allowsBack = !MacStandardMenus.omissions.contains("back")
  weak var host: SessionView?
  struct Command: Equatable {
    let nodeId: UInt32
    var item: MacProjectedMenuItem?
    var chords: [MacKeyChord]
  }

  // Apply already includes every descendant affected by inertness or a cover.
  var commands = MacProjectionIndex<Command>(inheritedChangesIncluded: true)
  var statusStorage: AnyObject?
  private(set) var shortcutIndex: [MacKeyChord: [UInt32]] = [:]
  private(set) var projectedItems: [MacProjectedMenuItem] = []
  // The first change while inactive saves the mounted state. Later changes only replace the target.
  private var mountedBeforeChanges: [MacProjectedMenuItem]?
  private(set) var mounted: [UInt32: NSMenuItem] = [:]
  private var inserted: [NSMenuItem] = []
  private var documentCommands: [(NSMenu, NSMenuItem)] = []
  private struct KeyItems {
    var commands: [NSMenuItem] = []
    var standard: NSMenuItem?
  }
  private var keyItems: [MacKeyChord: KeyItems] = [:]
  private var editorKeys: [MacKeyChord] = []
  private var editorOwnsKeys = true
  private var markdownOwnsKeys = true
  private var pageOwnsKeys = false
  var activeContextMenu: NSMenu?
  var locatingOwner = false
  var lists = MacListMenus()
  var menuRequest: UInt64 = 0
  var context: (owner: UInt32, generation: UInt32, menu: UInt32, version: UInt32, point: NSPoint)?

  @MainActor
  func setProjectedMenuItems(_ items: [MacProjectedMenuItem]) {
    guard items != projectedItems else { return }
    if mountedBeforeChanges == nil { mountedBeforeChanges = projectedItems }
    projectedItems = items
    // A menu with groups or submenus also receives revisions without command changes.
    if !macMenuSubmenus && !macMenuGroups { syncMountedProjection() }
  }

  @MainActor func syncMountedProjection(
    changed: Set<UInt32>? = nil, removed: [UInt32] = [],
    commandsChanged: Bool = true, headersChanged: Bool = true
  ) {
    guard host?.isWindowKey == true else { return }
    if let previous = mountedBeforeChanges {
      defer { mountedBeforeChanges = nil }
      let items = projectedItems
      // Keep AppKit's tracking and accessibility objects when only command state changes.
      guard previous.count == items.count, mounted.count == items.count,
        zip(previous, items).allSatisfy({ $0.sameCommand(as: $1) })
      else { return installProjectionOnMainMenu() }
      for (old, entry) in zip(previous, items) where old != entry {
        guard let item = mounted[entry.nodeId], item.menu?.supermenu === NSApp.mainMenu
        else { return installProjectionOnMainMenu() }
        if old.title != entry.title { item.title = entry.title }
        if old.toolTip != entry.toolTip { item.toolTip = entry.toolTip }
        if old.checked != entry.checked { item.state = entry.checked ? .on : .off }
        if old.enabled != entry.enabled { item.isEnabled = entry.enabled }
      }
    }
    if macMenuGroups && headersChanged { syncMenuHeaders() }
    if macMenuSubmenus, let snapshot = host?.snapshot {
      if syncSubmenus(snapshot, changed: changed, removed: removed) {
        return refreshMenuKeys()
      }
      if commandsChanged { updateShortcutIndex(currentCommands) }
    }
    if commandsChanged { syncEditorKeys(refresh: macMenuSubmenus && changed == nil) }
  }

  @MainActor private func syncMenuHeaders() {
    var groups: [String: UInt32] = [:]
    for entry in projectedItems {
      guard let title = entry.menuTitle, let item = mounted[entry.nodeId], let menu = item.menu
      else { continue }
      let old = item.representedObject as? NSMenuItem
      let header = macMenuHeader(host?.snapshot, entry.nodeId, &groups[title], old)
      if old === header { continue }
      if let header {
        menu.insertItem(header, at: menu.index(of: item))
        item.representedObject = header
        inserted.append(header)
      } else if let old {
        menu.removeItem(old)
        item.representedObject = nil
        inserted.removeAll { $0 === old }
      }
    }
  }

  private static let menuPositions = [
    "File": 1, "Edit": 2, "View": 3, "Go": 4, "Window": 6, "Help": 7,
  ]

  @MainActor private func installProjectionOnMainMenu() {
    guard let mainMenu = NSApp?.mainMenu else { return }
    removeProjectedMenusFromMainMenu()
    offerStandardKeys(mainMenu)
    guard !projectedItems.isEmpty else {
      if macMenuSubmenus { updateShortcutIndex(currentCommands) }
      return
    }
    let sections = Dictionary(grouping: projectedItems, by: \.menuTitle)
    var seen = Set<String>()
    for entry in projectedItems {
      guard let title = entry.menuTitle, seen.insert(title).inserted, let entries = sections[title]
      else { continue }
      // The application menu occupies the first slot regardless of the process name.
      let shared =
        title.isEmpty
        ? mainMenu.items.first?.submenu
        : mainMenu.items.dropFirst().first { $0.identifier?.rawValue == title }?.submenu
      let position = Self.menuPositions[title]
      let label = position == nil ? title : macMenuTitle(title)
      let topItem = shared == nil ? macMenuSection(title, title: label) : nil
      guard let submenu = shared ?? topItem?.submenu else { continue }
      var index = 0
      func insert(_ item: NSMenuItem) {
        submenu.insertItem(item, at: index)
        index += 1
        if shared != nil { inserted.append(item) }
      }
      if shared == nil {
        submenu.autoenablesItems = false
        submenu.delegate = self
      } else {
        // The library owns File shortcuts until the window takes a document.
        if title == "File", host?.window?.windowController == nil {
          for item in submenu.items
          where item.action == #selector(NSDocument.save(_:))
            || item.action == #selector(NSDocument.saveAs(_:))
            || item.representedObject is NSDocument.Type
          {
            documentCommands.append((submenu, item))
            submenu.removeItem(item)
          }
        }
        if !title.isEmpty {
          index = submenu.numberOfItems
          if index > 0 { insert(.separator()) }
        }
      }
      for (offset, entry) in entries.enumerated() {
        if offset > 0 && entry.startsSection { insert(.separator()) }
        let item = NSMenuItem(
          title: entry.title, action: #selector(handleProjectedMenuItem(_:)),
          keyEquivalent: "")
        if entry.physical { item.allowsAutomaticKeyEquivalentMirroring = false }
        item.keyEquivalentModifierMask = entry.chord?.modifiers ?? []
        item.target = self
        item.tag = Int(entry.nodeId)
        item.isEnabled = entry.enabled
        item.state = entry.checked ? .on : .off
        item.toolTip = entry.toolTip
        if macMenuAlternates, let snapshot = host?.snapshot {
          item.isAlternate = macMenuAlternate(snapshot, entry.nodeId)
        }
        watchMacListMenu(self, submenu, entry.nodeId)
        mounted[entry.nodeId] = item
        insert(item)
      }
      if title.isEmpty && index < submenu.numberOfItems { insert(.separator()) }
      guard let topItem else { continue }
      let slot = mainMenu.items.dropFirst().firstIndex {
        (Self.menuPositions[$0.identifier?.rawValue ?? ""] ?? 5) > (position ?? 5)
      }
      mainMenu.insertItem(topItem, at: slot ?? mainMenu.numberOfItems)
      inserted.append(topItem)
    }
    if macMenuGroups { syncMenuHeaders() }
    if macMenuSubmenus, let snapshot = host?.snapshot {
      _ = syncSubmenus(snapshot, changed: nil, removed: [])
    }
    installMenuKeys(mainMenu)
  }

  @MainActor func refreshMenuKeys() {
    guard let main = NSApp.mainMenu else { return }
    removeMenuKeys()
    offerStandardKeys(main)
    installMenuKeys(main)
  }

  @MainActor private func installMenuKeys(_ mainMenu: NSMenu) {
    // Only a command with a shortcut can take one from a standard item.
    var standard: [NSMenuItem] = []
    if macMenuSubmenus || projectedItems.contains(where: { $0.chord != nil }) {
      let edit = mainMenu.items.first { $0.identifier?.rawValue == "Edit" }
      standard = [mainMenu.items.first, edit].flatMap { $0?.submenu?.items ?? [] }
    }
    func register(_ chord: MacKeyChord, _ item: NSMenuItem) {
      if keyItems[chord] == nil {
        if chord.belongsToEditor || chord.formatsMarkdown { editorKeys.append(chord) }
        keyItems[chord] = KeyItems(
          standard: standard.first {
            $0.target !== self && $0.keyEquivalent == chord.key
              && $0.keyEquivalentModifierMask == chord.modifiers
          })
      }
      keyItems[chord, default: KeyItems()].commands.append(item)
    }
    for entry in projectedItems {
      guard let item = mounted[entry.nodeId] else { continue }
      if let chord = entry.chord { register(chord, item) }
      if macMenuSubmenus { macSubmenuKeys(item, register) }
    }
    if macMenuSubmenus { updateShortcutIndex(currentCommands) }
    syncEditorKeys(refresh: true)
  }

  // A shortcut can belong to a command with no menu item.
  @MainActor func offerStandardKeys(_ mainMenu: NSMenu) {
    if let item = macSidebarItem(mainMenu) {
      keyItems[.sidebar] = KeyItems(standard: item)
      syncKey(.sidebar)
    }
    if let item = macCollectionBackItem() {
      let back = MacKeyChord(key: "[", modifiers: .command)
      keyItems[back] = KeyItems(standard: item)
      syncKey(back)
    }
  }

  // The menus stay in the bar while the app is inactive and the window is not key.
  @MainActor func remountProjection() {
    if !inserted.isEmpty { installProjectionOnMainMenu() }
  }

  // AppKit visits menus in menu-bar order. Only the first live owner in
  // document order may take the key, even when its binding is an alternate.
  @MainActor private func syncKey(_ chord: MacKeyChord) {
    guard let items = keyItems[chord] else { return }
    let reserved = reserves(chord)
    let owner = shortcutIndex[chord]?.first
    for item in items.commands {
      if macMenuSubmenus && !macSubmenuDisplays(item, chord) { continue }
      var key = !reserved && chosen(item, items, owner) ? chord.key : ""
      // AppKit unfolds the pair if just one command has a key equivalent.
      if macMenuAlternates, let other = item.rowPartner {
        let held = MacKeyChord(key: chord.key, modifiers: other.keyEquivalentModifierMask)
        if let pair = keyItems[held],
          reserves(held) || !chosen(other, pair, shortcutIndex[held]?.first)
        {
          key = ""
        }
        if other.keyEquivalent != key { other.keyEquivalent = key }
      }
      if item.keyEquivalent != key { item.keyEquivalent = key }
    }
    if let standard = items.standard {
      let key = reserved || owner == nil ? chord.key : ""
      if standard.keyEquivalent != key { standard.keyEquivalent = key }
    }
  }

  private func reserves(_ chord: MacKeyChord) -> Bool {
    (editorOwnsKeys && chord.belongsToEditor)
      || (markdownOwnsKeys && chord.formatsMarkdown)
      || (pageOwnsKeys && chord.typesCharacter)
  }

  // Retain one disabled hint only when no native command needs the key.
  private func chosen(_ item: NSMenuItem, _ items: KeyItems, _ owner: UInt32?) -> Bool {
    owner.map { Int($0) == item.tag }
      ?? (items.standard == nil && item === items.commands.first)
  }

  // A module can host a web view without linking WebKit into the app host.
  private func pageHasFocus(_ responder: NSResponder?) -> Bool {
    guard let responder, responder !== host, let page = NSClassFromString("WKWebView") else {
      return false
    }
    return responder.isKind(of: page)
  }

  // AppKit also tries the menu after the window declines a keystroke.
  // Remove the equivalent while editing, keeping the action clickable.
  @MainActor
  func syncEditorKeys(refresh: Bool = false) {
    let responder = host.flatMap(macInputWindow)?.firstResponder
    let page = pageHasFocus(responder)
    let editor = responder as? NSTextView
    let native = editor != nil
    let markdown = macEditsMarkdown(editor)
    guard
      refresh || native != editorOwnsKeys || markdown != markdownOwnsKeys || page != pageOwnsKeys
    else { return }
    pageOwnsKeys = page
    editorOwnsKeys = native
    markdownOwnsKeys = markdown
    if refresh { return keyItems.keys.forEach(syncKey) }
    editorKeys.forEach(syncKey)
  }

  @MainActor
  private func removeMenuKeys() {
    for (chord, items) in keyItems {
      guard let standard = items.standard else { continue }
      // AppKit refuses a duplicate equivalent while the old row is still mounted.
      for item in items.commands where item.keyEquivalent == chord.key {
        item.keyEquivalent = ""
      }
      standard.keyEquivalent = chord.key
    }
    editorKeys.removeAll(keepingCapacity: true)
    keyItems.removeAll(keepingCapacity: true)
  }

  @MainActor func removeProjectedMenusFromMainMenu() {
    mountedBeforeChanges = []
    removeMenuKeys()
    mounted.removeAll(keepingCapacity: true)
    for item in inserted {
      unwatchMacListMenu(self, item.menu)
      item.menu?.removeItem(item)
    }
    inserted.removeAll(keepingCapacity: true)
    for (menu, item) in documentCommands { menu.addItem(item) }
    documentCommands.removeAll(keepingCapacity: true)
  }

  func menuDidClose(_ menu: NSMenu) {
    if activeContextMenu === menu { activeContextMenu = nil }
    listMenuClosed(menu)
  }

  /// Each owner contributes at most once to each chord, even if both side tables
  /// describe it. Publish the empty index too when the final command disappears.
  @MainActor
  private func updateShortcutIndex(_ ordered: [Command]) {
    let active = !macMenuSubmenus || host?.isWindowKey == true
    var next: [MacKeyChord: [UInt32]] = [:]
    next.reserveCapacity(ordered.count)
    for command in ordered {
      for chord in command.chords where next[chord]?.last != command.nodeId {
        if macMenuSubmenus, active, let items = keyItems[chord], let host,
          let snapshot = host.snapshot, let main = NSApp.mainMenu
        {
          let rows = items.commands.lazy.filter { $0.tag == Int(command.nodeId) }
          if !rows.isEmpty
            && !rows.contains(where: { macSubmenuAttached($0, host, snapshot, main) })
          {
            continue
          }
        }
        next[chord, default: []].append(command.nodeId)
      }
    }
    if next != shortcutIndex {
      let previous = shortcutIndex
      shortcutIndex = next
      if !active { return }
      // A shortcut-only owner can change without changing any visible item.
      for chord in keyItems.keys where previous[chord]?.first != next[chord]?.first {
        syncKey(chord)
      }
    }
  }

  // Native dialogs can cover a toolbar without a scene revision.
  @MainActor var currentCommands: [Command] {
    var ordered = commands.values
    if let host, macModalDialog(host) != nil, let snapshot = host.snapshot {
      for index in ordered.indices where isAppToolbarChromeNode(snapshot, ordered[index].nodeId) {
        ordered[index].item?.enabled = false
        ordered[index].chords = []
      }
    }
    return ordered
  }

  @MainActor func publishCommands() {
    let ordered = currentCommands
    // A sheet can receive shortcuts while the window's menu bar stays mounted.
    if !macMenuSubmenus || host?.isWindowKey != true { updateShortcutIndex(ordered) }
    // Keep one standard Settings slot for the first eligible owner of ⌘,.
    // When all owners are disabled, leave the first one visible but disabled.
    let activeSettings =
      macMenuSubmenus
      ? ordered.first { $0.chords.contains(.settings) }?.nodeId : shortcutIndex[.settings]?.first
    var items: [MacProjectedMenuItem] = []
    items.reserveCapacity(ordered.count)
    var settings: MacProjectedMenuItem?
    for command in ordered {
      guard let item = command.item, item.menuTitle != nil else { continue }
      if !item.isDefaultSettings {
        items.append(item)
      } else if settings == nil && (activeSettings == nil || activeSettings == item.nodeId) {
        settings = item
      }
    }
    if let settings { items.append(settings) }
    setProjectedMenuItems(items)
  }

  func dispatchKeyEquivalent(_ event: NSEvent) -> Bool {
    guard let host, let window = event.window ?? host.window,
      window === host.window ? host.isWindowKey : macHearsKeys(host, window),
      let chord = MacKeyChord.from(event)
    else { return false }
    if macFocusEvents && holdFocusEquivalent(host, event) { return true }
    return dispatchShortcut(chord, in: window)
  }

  func dispatchShortcut(
    _ chord: MacKeyChord, in window: NSWindow? = nil,
    handle: (ExactSceneNode) -> Bool = { _ in false }
  ) -> Bool {
    withShortcutOwner(chord, in: window) { host, _, node in
      handle(node) || pressMacAlertButton(host, node.node)
        || host.performAccessiblePress(
          node.node, shortcut: host.isWindowKey || macInputWindow(host) !== host.window)
    }
  }

  func withShortcutOwner(
    _ chord: MacKeyChord, in window: NSWindow? = nil,
    _ handle: (SessionView, Snapshot, ExactSceneNode) -> Bool
  ) -> Bool {
    guard let nodes = shortcutIndex[chord], let host, let snapshot = host.snapshot
    else { return false }
    let responder = (window ?? macInputWindow(host))?.firstResponder
    if let editor = responder as? NSTextView,
      chord.belongsToEditor || (chord.formatsMarkdown && macEditsMarkdown(editor))
    {
      return false
    }
    let typing = chord.typesCharacter
    if typing && pageHasFocus(responder) { return false }
    return macKeyOwners(host, nodes, snapshot).contains { id in
      guard let node = snapshot.node(id), !snapshot.inert(id) || macBarShortcut(snapshot, node),
        (node.flags & SceneFlag.disabled) == 0, host.hasCommandLayout(node, in: snapshot),
        snapshotEffectRow(snapshot, id)?.interactive != 0
      else { return false }
      var inSubmenu = false
      if macMenuSubmenus, host.isWindowKey, let items = keyItems[chord] {
        let rows = items.commands.lazy.filter { $0.tag == Int(id) }
        if !rows.isEmpty {
          guard let live = rows.first(where: validateMenuItem) else { return false }
          inSubmenu = live.menu?.supermenu !== NSApp.mainMenu
        }
      }
      // A closed popover retains its layout, so a frame alone cannot make its letters active.
      if typing && macosHasDialogs && !inSubmenu {
        var at = Int64(id)
        while at >= 0 {
          if isClosedAppDialog(host, UInt32(at), snapshot) { return false }
          at = snapshot.parent(UInt32(at))
        }
      }
      return handle(host, snapshot, node)
    }
  }

  var hasMenuRequest: Bool { context != nil }

  func requestMenu(for id: UInt32, at point: NSPoint, _ event: NSEvent?) -> Bool {
    guard let host, let session = host.session, let snapshot = host.snapshot else { return false }
    host.pendingContextMenu = nil
    menuRequest += 1
    let request = menuRequest
    context = nil
    host.lastContextMenuItems.removeAll()
    activeContextMenu?.cancelTracking()
    activeContextMenu = nil

    var at = Int64(id)
    var listener: UInt32?
    // The closest action runs and the closest menu opens. They can belong to two elements.
    while at >= 0 && (listener == nil || context == nil) {
      let owner = UInt32(at)
      if let node = snapshot.node(owner), reachable(node, snapshot),
        node.flags & SceneFlag.disabled == 0
      {
        if listener == nil && node.flags & SceneFlag.nativeContextMenu != 0 { listener = owner }
        if context == nil, let menu = snapshotContextMenuTarget(snapshot, owner),
          let root = snapshot.node(menu)
        {
          context = (owner, node.generation, menu, root.generation, point)
        }
      }
      at = snapshot.parent(owner)
    }
    guard let target = listener ?? context?.owner, let node = snapshot.node(target) else {
      return false
    }
    lists.onList = target == context?.owner
    let shown = ExactSceneTarget(
      revision: snapshot.header.revision, node: target, generation: node.generation)
    let ticket = macCoreOffMain && context != nil ? request : 0
    var value = ""
    if macContextEvents {
      let location = event?.locationInWindow ?? host.convert(point, to: nil)
      let client = host.pointerRoot.convert(location, from: nil)
      let offset =
        macSidebarOffset(host, target, location)
        ?? host.views[target]?.convert(location, from: nil) ?? client
      // As in a browser, a Control-click presses the first button. Neither click has a pressure.
      let buttons = event?.type == .leftMouseDown ? 1 : 2
      value =
        "\(offset.x),\(offset.y),\(client.x),\(client.y),0,\(buttons),\(event.map { macPointerModifiers($0) } ?? 0)"
        + macCharacterRange(host.views[target], event?.locationInWindow)
    }
    guard postAppNativeEventWithRequest(session, shown, 18, ticket, value, snapshot) else {
      context = nil
      if !macCoreOffMain { host.take() }
      return false
    }
    if context != nil { host.pendingContextMenu = (request, nil) }
    host.take()
    if !macCoreOffMain { resolveMenu(request) }
    return true
  }

  /// A toolbar item covers the button it stands for, and the button still takes its clicks.
  func reachable(_ node: ExactSceneNode, _ snapshot: Snapshot) -> Bool {
    !snapshot.inert(node.node) || snapshot.acceptsTarget(node.node, generation: node.generation)
  }

  private func liveContext(_ request: UInt64, page: Bool = false) -> Snapshot? {
    guard request == menuRequest, let context, let host, !host.retired,
      let snapshot = host.snapshot, let owner = snapshot.node(context.owner),
      owner.generation == context.generation, owner.flags & SceneFlag.disabled == 0,
      reachable(owner, snapshot),
      snapshot.node(context.menu)?.generation == context.version,
      (page
        ? macInvokedMenu(snapshot, context.owner)
        : snapshotContextMenuTarget(snapshot, context.owner)) == context.menu
    else { return nil }
    return snapshot
  }

  func resolveMenu(_ request: UInt64) {
    guard let host, host.pendingContextMenu?.request == request else { return }
    guard let snapshot = liveContext(request), let context else {
      host.pendingContextMenu = nil
      return
    }
    let menu = buildMenu(context.menu, snapshot, request, [])
    // A resource can fill the menu after the context action returns. Until then
    // it can hold a separator or a loading text.
    if !menu.items.contains(where: { !$0.isSeparatorItem }) {
      if host.pendingContextMenu?.retry == nil {
        host.pendingContextMenu?.retry = { [weak self] in self?.resolveMenu(request) }
      }
      return
    }
    host.pendingContextMenu = nil
    menu.delegate = self
    activeContextMenu = menu
    guard !ProcessInfo.processInfo.arguments.contains("--exact-background") else { return }
    // Menu tracking can start before the main dispatch queue runs again.
    CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) { [weak self] in
      guard let self, self.liveContext(request) != nil, let view = self.host,
        view.window != nil, view.isWindowKey
      else { return }
      MainActor.assumeIsolated {
        if !self.offerContextMenu(menu, in: view, at: context.point) {
          menu.popUp(positioning: nil, at: context.point, in: view)
        }
      }
    }
    CFRunLoopWakeUp(CFRunLoopGetMain())
  }

  @MainActor func offerContextMenu(
    _ menu: NSMenu, in view: SessionView, at point: NSPoint, closed: @escaping () -> Void = {}
  ) -> Bool {
    presentMacMenu(
      view, menu, in: view, at: point, selected: nil,
      style: { item in
        guard let link = item.representedObject as? MenuLink else { return (false, false) }
        return (link.destructive, link.checkable)
      }
    ) { [weak self, weak menu] item in
      guard let self, let menu, self.activeContextMenu === menu else { return }
      defer { closed() }
      self.activeContextMenu = nil
      let request = self.menuRequest
      defer { if self.menuRequest == request { self.context = nil } }
      guard let item, self.host?.isWindowKey == true else { return }
      var root = item.menu
      while let parent = root?.supermenu { root = parent }
      if root === menu { self.handleContextMenuItem(item) }
    }
  }

  private struct MenuLink {
    let request: UInt64
    let generation, menu, version: UInt32
    let destructive, checkable, page: Bool
  }

  func buildMenu(
    _ id: UInt32, _ snapshot: Snapshot, _ request: UInt64, _ ancestors: Set<UInt32>,
    page: Bool = false, into rootMenu: NSMenu? = nil
  ) -> NSMenu {
    let menu = rootMenu ?? NSMenu(title: "")
    menu.autoenablesItems = false
    guard let root = snapshot.node(id) else { return menu }
    let path = ancestors.union([id])
    let items = collectAppContextMenuItems(snapshot, id, submenus: true)
    if !page && ancestors.isEmpty { host?.lastContextMenuItems = items }
    var group: UInt32?
    for entry in items {
      if entry.title == "-" && entry.nodeId == 0 {
        menu.addItem(.separator())
        continue
      }
      guard let node = snapshot.node(entry.nodeId) else { continue }
      if macMenuGroups, let header = macMenuHeader(snapshot, entry.nodeId, &group, nil) {
        menu.addItem(header)
      }
      let item = entry.item(#selector(handleContextMenuItem(_:)))
      item.target = self
      item.tag = Int(entry.nodeId)
      let role = snapshot.role(entry.nodeId)
      item.representedObject = MenuLink(
        request: request, generation: node.generation, menu: id, version: root.generation,
        destructive: entry.destructive,
        checkable: role == .menuitemcheckbox || role == .menuitemradio, page: page)
      // A row that toggles an open menu closes it and stays a choice.
      if let target = macSubmenu(snapshot, entry.nodeId), !path.contains(target) {
        item.submenu = buildMenu(target, snapshot, request, path, page: page)
      }
      if macListMenuEmpty(snapshot, lists.onList ? context?.owner : nil, entry.nodeId) {
        item.isEnabled = false
      }
      menu.addItem(item)
    }
    macMenuPalettes(snapshot, id, menu)
    return menu
  }

  @objc func handleProjectedMenuItem(_ sender: NSMenuItem) {
    // A page in a sheet gets the focus without a call to `syncEditorKeys`.
    if let event = NSApp.currentEvent, event.type == .keyDown,
      let chord = MacKeyChord.from(event), chord.typesCharacter,
      chord.key == sender.keyEquivalent, chord.modifiers == sender.keyEquivalentModifierMask,
      pageHasFocus(event.window?.firstResponder)
    {
      return
    }
    guard !macMenuSubmenus || sender.submenu == nil, validateMenuItem(sender) else { return }
    let id = UInt32(clamping: sender.tag)
    if pressMacBarItem(self, id) { return }
    _ = host?.performAccessiblePress(
      id, shortcut: !sender.keyEquivalent.isEmpty)
  }

  @objc func validateMenuItem(_ item: NSMenuItem) -> Bool {
    guard let host, host.isWindowKey, let snapshot = host.snapshot,
      let id = UInt32(exactly: item.tag), let node = snapshot.node(id)
    else { return false }
    if macFocusEvents, let session = host.session, host.shortcutInput.waitingForFocus(session) {
      return false
    }
    if item.action == #selector(handleProjectedMenuItem(_:)) {
      guard macListAllows(self, snapshot, id, item), let main = NSApp.mainMenu,
        item.menu?.supermenu === main || macSubmenuAttached(item, host, snapshot, main),
        host.hasCommandLayout(node, in: snapshot)
      else { return false }
    }
    return (node.flags & SceneFlag.disabled) == 0 && reachable(node, snapshot)
      && snapshotEffectRow(snapshot, id)?.interactive != 0
  }

  @objc private func handleContextMenuItem(_ sender: NSMenuItem) {
    guard sender.submenu == nil, let leaf = sender.representedObject as? MenuLink,
      let snapshot = liveContext(leaf.request, page: leaf.page), let context,
      let id = UInt32(exactly: sender.tag)
    else { return }
    // Recheck every invoker. A submenu can outlive the button that opened it.
    var item = sender
    while true {
      guard let link = item.representedObject as? MenuLink, link.request == leaf.request,
        let key = UInt32(exactly: item.tag), item.isEnabled, let node = snapshot.node(key),
        node.generation == link.generation, node.flags & SceneFlag.disabled == 0,
        !snapshot.inert(key), snapshot.node(link.menu)?.generation == link.version
      else { return }
      var at = Int64(key)
      while at >= 0 && UInt32(at) != link.menu { at = snapshot.parent(UInt32(at)) }
      guard at >= 0 else { return }
      if link.menu == context.menu { break }
      var invoker = item.parent
      if #available(macOS 14, *), item.menu?.presentationStyle == .palette {
        invoker = invoker?.parent
      }
      guard let parent = invoker, let owner = UInt32(exactly: parent.tag),
        macSubmenu(snapshot, owner) == link.menu
      else { return }
      item = parent
    }
    rememberPickerMenu(host, id) { (context.owner, context.generation) }
    self.context = nil
    pressMacMenuItem(self, id)
  }
}

// The page is outside the responder chain of a sheet, an alert or a popover. AppKit chains a
// popover's window to the one it was shown from, which for a status item belongs to the menu bar.
// Take the keys that the window's own chain declined.
final class MacPresentedKeys: NSResponder {
  private weak var host: SessionView?

  init(_ host: SessionView, _ window: NSWindow) {
    self.host = host
    super.init()
    nextResponder = window.nextResponder
    window.nextResponder = self
    // A window does not retain its next responder.
    let key = unsafeBitCast(MacPresentedKeys.self, to: UnsafeRawPointer.self)
    objc_setAssociatedObject(window, key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  required init?(coder: NSCoder) { nil }

  // A game behind the window does not have the focus.
  override func keyDown(with event: NSEvent) {
    guard let host, !host.retired, host.dispatchMacKeyEvent(event, toWorld: false) else {
      return super.keyDown(with: event)
    }
  }
}

/// Only the current native popover may report a transient dismissal.
final class MacPopoverHost: NSObject, NSPopoverDelegate {
  private var active:
    [UInt32: (popover: NSPopover, onClose: (UInt32, Int?) -> Void, mouseDown: Int?)] = [:]

  typealias Anchor = (view: NSView, rect: NSRect)
  func show(
    _ id: UInt32, host: SessionView, content: NSView, anchor: Anchor, item: NSToolbarItem?,
    edge: NSRectEdge, transient: Bool,
    onClose: @escaping (UInt32, Int?) -> Void
  )
    -> Bool
  {
    close(id)
    content.removeFromSuperview()
    let vc = NSViewController()
    vc.view = content
    let pop = NSPopover()
    pop.behavior = transient ? .transient : .applicationDefined
    pop.delegate = self
    pop.contentViewController = vc
    if let item, #available(macOS 14, *) {
      pop.show(relativeTo: item)
    } else {
      pop.show(relativeTo: anchor.rect, of: anchor.view, preferredEdge: edge)
    }
    guard pop.isShown else { return false }
    if let window = content.window { _ = MacPresentedKeys(host, window) }
    active[id] = (pop, onClose, nil)
    return true
  }

  var popovers: [NSPopover] { active.values.map(\.popover) }

  func panel(_ id: UInt32) -> NSPopover? { active[id]?.popover }

  func resize(_ id: UInt32, to size: NSSize) {
    guard let pop = active[id]?.popover, let view = pop.contentViewController?.view,
      size.width > 0, size.height > 0
    else { return }
    // A page-zoomed container keeps its bounds in session points.
    let points = view.convert(NSRect(origin: .zero, size: size), to: nil).size
    guard pop.contentSize != points else { return }
    pop.contentSize = points
  }

  func close(_ id: UInt32) { active.removeValue(forKey: id)?.popover.performClose(nil) }

  private func presented(_ notification: Notification) -> UInt32? {
    guard let pop = notification.object as? NSPopover else { return nil }
    return active.first { $0.value.popover === pop }?.key
  }

  // The closing animation can outlast the click.
  func popoverWillClose(_ notification: Notification) {
    guard let id = presented(notification), let event = NSApp.currentEvent,
      event.type == .leftMouseDown
    else { return }
    active[id]?.mouseDown = event.eventNumber
  }

  func popoverDidClose(_ notification: Notification) {
    guard let id = presented(notification), let closed = active.removeValue(forKey: id)
    else { return }
    closed.onClose(id, closed.mouseDown)
  }
}

extension NSMenuItem {
  fileprivate var rowPartner: NSMenuItem? {
    guard let menu else { return nil }
    let index = menu.index(of: self) + (isAlternate ? -1 : 1)
    guard index >= 0, index < menu.numberOfItems, let other = menu.item(at: index),
      other.action == action, other.isAlternate != isAlternate
    else { return nil }
    return other
  }
}
