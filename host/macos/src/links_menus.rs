//! The Swift links of dialogs, sheets and menus.

use crate::build::SelectedPlan;
use crate::links::{hooks, optional};
use crate::links_optional::{orders_items, reading_order, route_toolbars};
use exact_apple_tool::swift_sources;

pub(crate) fn emit_dialog_and_menu_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.menu_shortcuts => [include_str!("../swift/MenuShortcuts.swift")]);
    swift_sources!(swift; selected.status_items => [include_str!("../swift/StatusItems.swift")] else r#"@inline(__always) func hasMacStatusItems(_ host: SessionView) -> Bool { false }
@inline(__always) func macInStatusBar(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@inline(__always) func macStatusButton(_ host: SessionView, _ id: UInt32) -> NSStatusBarButton? { nil }
@inline(__always) func retireMacStatusItems(_ host: SessionView) {}
"#);
    if selected.status_items {
        swift_sources!(swift; selected.status_panels && selected.native_hints => [include_str!("../swift/StatusTracking.swift")]
            else r#"struct MacStatusTracking {
  @inline(__always) func sync(_ owner: MacStatusItems, _ item: NSStatusItem, _ id: UInt32, _ snapshot: Snapshot?) -> Bool { false }
}
"#);
        swift_sources!(swift; selected.archive_plan.images => [include_str!("../swift/StatusImages.swift")]
            else "@inline(__always) func macStatusImage(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) -> NSImage? { nil }\n");
    }
    swift_sources!(swift; selected.opens_page_menus() => [
        include_str!("../swift/PageMenu.swift")
    ] else r#"@inline(__always) func openPageMenuOnDown(_: SessionView, _: NSEvent) -> Bool { false }
@inline(__always) func handlePageMenu(_: SessionView, _: Snapshot, _: UInt32, _: UInt32, _: UInt32) -> Bool { false }
"#);
    let menus = selected.native_hints && selected.has_menu_host();
    swift_sources!(swift; selected.list_menus => [
        &format!("let macListSelectedMask: UInt32 = {}\n", exact_scene::state::SELECTED),
        include_str!("../../../apple/list-selection/ListActionRows.swift"),
        include_str!("../swift/ListMenus.swift")
    ] else r#"@inline(__always) func takeMacListKeys(_: SessionView, _: Snapshot, _: ExactSceneNode, shortcut: Bool) -> Bool? { nil }
"#);
    swift_sources!(swift; selected.sidebar_list => [
        include_str!("../../../apple/panes/SidebarSelection.swift"),
        include_str!("../swift/SidebarList.swift")
    ]
        else r#"@inline(__always) func syncMacSidebarFocus(_: ExactWindow) {}
struct MacSidebarLists {
  @MainActor @inline(__always) func track(_ view: NSView, in page: NSView) -> NSLayoutConstraint {
    view.bottomAnchor.constraint(equalTo: page.safeAreaLayoutGuide.topAnchor)
  }
  @inline(__always) func untrack() {}
  @MainActor @inline(__always) func routeFrame(_: SessionView, _: ExactSceneEntry, _ view: NSView, in page: NSView) -> CGRect {
    view.convert(view.bounds, to: page)
  }
  @inline(__always) func clear() {}
  @inline(__always) func windowFocusChanged(_: SessionView) {}
  @inline(__always) func countColours(
    _: SessionView, _: Snapshot, _: UInt32, _: inout (UInt32, UInt32)?, _: inout ExactScenePaint?
  ) {}
  @inline(__always) func holds(_: UInt32) -> Bool { false }
  @inline(__always) func sync(_: SessionView, _: Snapshot, _: Revision, _: Set<UInt32>) {}
}
@inline(__always) func isMacSidebarBacking(_: NSView) -> Bool { false }
"#);
    // A list with `bind=` that is no sidebar.
    swift_sources!(swift; selected.list_keys() && !selected.sidebar_list => [r#"@MainActor struct MacSidebarColumn {
  var rows: [UInt32] { [] }
  func typedText(_: NSEvent) -> String? { nil }
  func move(_: SessionView, event: NSEvent, text: String?) -> NSView? { nil }
}
extension MacSidebarLists {
  @inline(__always) func column(_: UInt32) -> MacSidebarColumn? { nil }
}
"#]);
    if selected.list_keys() {
        swift_sources!(swift; selected.list_paste => [
            include_str!("../swift/ListPaste.swift")
        ] else r#"extension FlippedDocumentView {
  var hearsPaste: Bool { false }
  var offersPaste: Bool { false }
}
"#);
        swift_sources!(swift; selected.private_paste => [
            include_str!("../../../apple/scene/PrivatePaste.swift")
        ]);
        swift_sources!(swift; selected.list_menus && selected.shortcuts => [
            include_str!("../swift/ListClipboard.swift")
        ] else r#"extension FlippedDocumentView {
  @inline(__always) func offersListEdit(_: Selector) -> Bool? { nil }
}
"#);
    }
    // `Menus.swift` is linked with each menu host.
    swift_sources!(swift; !selected.list_menus && selected.has_menu_host() => [r#"struct MacListMenus {
  @inline(__always) var onList: Bool {
    get { false }
    set {}
  }
}
@inline(__always) func macListAllows(_: MacMenuHost, _: Snapshot, _: UInt32, _ item: NSMenuItem) -> Bool { item.isEnabled }
@inline(__always) func macListMenuEmpty(_: Snapshot, _: UInt32?, _: UInt32) -> Bool { false }
@inline(__always) func pressMacMenuItem(_ menus: MacMenuHost, _ id: UInt32) { _ = menus.host?.performAccessiblePress(id) }
@inline(__always) func pressMacBarItem(_: MacMenuHost, _: UInt32) -> Bool { false }
@inline(__always) func watchMacListMenu(_: MacMenuHost, _: NSMenu, _: UInt32) {}
@inline(__always) func unwatchMacListMenu(_: MacMenuHost, _: NSMenu?) {}
extension MacMenuHost { @inline(__always) func listMenuClosed(_: NSMenu) {} }
"#]);
    let focus = menus && selected.ordered_keys && selected.focus_events && selected.shortcuts;
    let find = menus && selected.archive_plan.editor_find && selected.field;
    swift_sources!(swift; focus || find => [r#"final class AppMenuBar: NSMenu {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    let delegate = NSApp.delegate as? ExactMacAppDelegate
    let controller = delegate?.mainMenuControllerStorage as? MacMainMenuController
    let active = MainActor.assumeIsolated { controller?.activeHost?.host }
"#,
        optional(find, r#"    let editorOwnsKey = MainActor.assumeIsolated {
      macFindAction(event, in: event.window ?? NSApp.keyWindow ?? active?.window) != nil
    }
    if editorOwnsKey { return false }
"#),
        optional(focus, r#"    if let host = active,
      host.isWindowKey, event.window == nil || event.window === host.window,
      holdFocusEquivalent(host, event)
    {
      return true
    }
"#),
        r#"    return super.performKeyEquivalent(with: event)
  }
}
"#] else "typealias AppMenuBar = NSMenu\n");
    swift_sources!(swift; focus => [r#"func holdFocusEquivalent(_ host: SessionView, _ event: NSEvent) -> Bool {
  host.flushPendingFocusOut()
  return MainActor.assumeIsolated { host.shortcutInput.holdEquivalent(event, host) }
}
"#] else r#"@inline(__always) func holdFocusEquivalent(_ host: SessionView, _ event: NSEvent) -> Bool { false }
"#);
    swift_sources!(swift; menus || selected.tab_sidebar || (selected.native_hints && selected.nav_chrome) => [r#"private struct LengthPrefixedParts {
  private var bytes: ArraySlice<UInt8>
  init(_ raw: String) { bytes = ArraySlice(raw.utf8) }

  mutating func next() -> String? {
    guard let colon = bytes.firstIndex(of: 58),
      let length = Int(String(decoding: bytes[..<colon], as: UTF8.self)),
      length >= 0, length < bytes.endIndex - colon
    else { return nil }
    let start = colon + 1
    let end = start + length
    defer { bytes = bytes[end...] }
    return String(decoding: bytes[start..<end], as: UTF8.self)
  }
}
private func decodeLenPrefixed3(_ raw: String) -> (String, String, String) {
  var parts = LengthPrefixedParts(raw)
  return (parts.next() ?? "", parts.next() ?? "", parts.next() ?? "")
}
"#]);
    hooks! { swift, selected.menu_alternates;
        "macMenuAlternate(_ snapshot: Snapshot, _ id: UInt32) -> Bool" => [r#"{
  let placement = decodeLenPrefixed3(snapshot.sideText(id, .menucommand)).0
  return placement.hasSuffix(" alternate") || placement.hasSuffix(" alternate only")
}"#], "false";
    }
    if selected.nav_chrome {
        swift_sources!(swift; selected.search_menu => [include_str!("../swift/SearchMenu.swift")]
            else "@inline(__always) func isMacSearchCommand(_: Snapshot, _: UInt32) -> Bool { false }\n\
                  @inline(__always) func syncMacSearchMenu(_: SessionView, _: Snapshot, _: NSToolbarItem?) {}\n");
    }
    if menus {
        swift_sources!(swift; selected.menu_submenus => [include_str!("../swift/Submenus.swift")]
            else r#"extension MacMenuHost {
  @inline(__always) func syncSubmenus(_: Snapshot, changed: Set<UInt32>?, removed: [UInt32]) -> Bool { false }
}
@inline(__always) func macSubmenuKeys(_: NSMenuItem, _: (MacKeyChord, NSMenuItem) -> Void) {}
@inline(__always) func macSubmenuDisplays(_: NSMenuItem, _: MacKeyChord) -> Bool { true }
@inline(__always) func macSubmenuAttached(_: NSMenuItem, _: SessionView, _: Snapshot, _: NSMenu) -> Bool { false }
"#);
        hooks! { swift, selected.menu_groups;
            "macMenuHeader(_ snapshot: Snapshot?, _ id: UInt32, _ previous: inout UInt32?, _ existing: NSMenuItem?) -> NSMenuItem?" => [r#"{
  guard #available(macOS 14, *), let snapshot else { return nil }
  var at = UInt32(exactly: snapshot.parent(id))
  var group: UInt32?
  while let node = at {
    if snapshot.role(node) == .menu { break }
    if group == nil, snapshot.role(node) == .group, !snapshot.name(node).isEmpty { group = node }
    at = UInt32(exactly: snapshot.parent(node))
  }
  defer { previous = group }
  guard at != nil, let group, previous != group, macSubmenu(snapshot, group) != group else { return nil }
  let title = snapshot.name(group)
  let item = existing ?? NSMenuItem.sectionHeader(title: title)
  if item.title != title { item.title = title }
  item.tag = Int(group)
  return item
}"#], "nil";
        }
        swift_sources!(swift; selected.pad_buttons => [
            include_str!("../../../apple/keyboard/PadInputs.swift"),
            include_str!("../../../apple/keyboard/PadKeys.swift"),
            include_str!("../../../apple/keyboard/PadHolds.swift"),
            include_str!("../../../apple/keyboard/PadEvent.swift"),
            include_str!("../swift/PadButtons.swift")
        ]
            else r#"@inline(__always) func macPadKey(_: Substring) -> String? { nil }
"#);
        swift_sources!(swift; selected.dock => [include_str!("../swift/Dock.swift")]
            else "@inline(__always) func activateMacDock(_ controller: MacMainMenuController, _ owner: MacMenuHost) {}\n");
    }
    swift_sources!(swift; menus => [r#"private extension MacKeyChord {
  // The policy belongs to the displayed binding. Dispatch compares only the effective keys.
  static func bindings(_ keys: String) -> (chords: [MacKeyChord], physical: Bool) {
    var physical: Bool?
    let chords = keys.split(whereSeparator: \.isWhitespace).compactMap { word -> MacKeyChord? in
      let fixed = word.hasPrefix("Physical+")
      guard let chord = parse(String(fixed ? word.dropFirst("Physical+".count) : word)) else {
        return nil
      }
      if physical == nil && macMenuChord([chord]) != nil { physical = fixed }
      return chord
    }
    return (chords, physical ?? false)
  }
}
private func macMenuChord(_ chords: [MacKeyChord]) -> MacKeyChord? {
  "#, if selected.pad_buttons { r"chords.first(where: \.showsInMenu)" } else { "chords.first" }, r#"
}
@MainActor func activateAppWindowMenus(_ host: SessionView) {
  guard let menuHost = host.menuHostStorage as? MacMenuHost,
    let delegate = NSApp?.delegate as? ExactMacAppDelegate
  else { return }
  let controller = (delegate.mainMenuControllerStorage as? MacMainMenuController) ?? MacMainMenuController()
  delegate.mainMenuControllerStorage = controller
  controller.activate(menuHost)
}
@MainActor func syncAppEditorKeys(_ window: ExactWindow) {
  guard let host = window.sessionView, host.isWindowKey else { return }
  (host.menuHostStorage as? MacMenuHost)?.syncEditorKeys()
}
@MainActor func syncAppMenuCommands(
  _ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, whole: Bool,
  changed: Set<UInt32>, removed: [UInt32], reordered: Bool
) {
  guard let menuHost = host.menuHostStorage as? MacMenuHost else { return }
  var candidates = Set(revision.menu_commands.map(\.node))
  candidates.formUnion(revision.shortcuts.map(\.node))
  var refresh = !revision.entries.isEmpty || !revision.dialogs.isEmpty
  for removal in revision.removals {
    switch removal.table {
    case SceneTable.menucommand.rawValue, SceneTable.shortcut.rawValue:
      candidates.insert(UInt32(truncatingIfNeeded: removal.key))
    case SceneTable.entry.rawValue, SceneTable.dialog.rawValue: refresh = true
    default: break
    }
  }
  let updated = menuHost.commands.update(
    whole: whole, candidates: candidates, changed: changed, removed: removed, reordered: reordered,
    refreshAll: refresh, roots: revision.children.prefix(Int(revision.header.roots)),
    parent: { snapshot.parent($0) }, children: snapshot.children
  ) { id in
    let menu: ExactSceneMenuCommand? = snapshot.row(id, .menucommand)
    let shortcut: ExactSceneShortcut? = snapshot.row(id, .shortcut)
    guard menu != nil || shortcut != nil, let node = snapshot.node(id) else { return nil }
    let enabled = (node.flags & SceneFlag.disabled) == 0 && menuHost.reachable(node, snapshot)
      && ((menu?.flags ?? 0) & 1) == 0 && host.hasCommandLayout(node, in: snapshot)
      && snapshotEffectRow(snapshot, id)?.interactive != 0
    let spec = menu.map { _ in decodeLenPrefixed3(snapshot.sideText(id, .menucommand)) }
    let keys = shortcut.map { _ in snapshot.sideText(id, .shortcut) } ?? spec?.1 ?? ""
    let (chords, physical) = MacKeyChord.bindings(keys)
    var item: MacProjectedMenuItem?
    if let menu, let (placement, _, title) = spec, let destination = macMenuPlacement(placement) {
      let label = title.isEmpty ? snapshot.name(id) : title
      item = MacProjectedMenuItem(
        menuTitle: destination.title, title: label.isEmpty ? "Command" : label, nodeId: id,
        generation: node.generation, chord: macMenuChord(chords), enabled: enabled,
        checked: (menu.flags & 2) != 0, startsSection: destination.startsSection,
        toolTip: macAdvisoryTitle(snapshot, id), physical: physical, inDock: destination.dock, inSearch: destination.search)
    } else if (spec?.0 ?? "").isEmpty && chords.contains(.settings) {
      item = MacProjectedMenuItem(
        menuTitle: "", title: macMenuTitle("Settings…"), nodeId: id,
        generation: node.generation, chord: .settings,
        enabled: enabled, checked: false, startsSection: true,
        toolTip: macAdvisoryTitle(snapshot, id), isDefaultSettings: true)
    }
    return MacMenuHost.Command(nodeId: id, item: item, chords: enabled ? chords : [])
  }
  if updated { menuHost.publishCommands() }
"#,
        optional(selected.menu_submenus || selected.menu_groups, r#"  let all = whole || refresh || reordered || !revision.invocations.isEmpty
  let headers = macMenuGroups && (all || !revision.labels.isEmpty || !revision.roles.isEmpty
    || !revision.removals.isEmpty || !removed.isEmpty || updated)
  if macMenuSubmenus || updated || headers {
    menuHost.syncMountedProjection(changed: all ? nil : changed, removed: removed,
      commandsChanged: updated, headersChanged: headers)
  }
"#),
        optional(selected.search_menu, "  if updated { syncMacSearchMenu(host, snapshot, host.window?.toolbar?.items.last) }\n"),
        optional(selected.search_menu && route_toolbars(selected), "  if updated { for sheet in host.routeSheets.windows { syncMacSearchMenu(host, snapshot, sheet.toolbar?.items.last) } }\n"),
        optional(selected.status_items, "  syncMacStatusItems(menuHost, host, snapshot, updated || whole || reordered || refresh, changed, removed)\n"),
        "}\n"
    ] else r#"@inline(__always) func activateAppWindowMenus(_ host: SessionView) {}
@inline(__always) func syncAppEditorKeys(_ window: ExactWindow) {}
@inline(__always) func syncAppMenuCommands(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, whole: Bool, changed: Set<UInt32>, removed: [UInt32], reordered: Bool) {}
"#);
    hooks! { swift, selected.prompt_fields && selected.alert_default;
        @MainActor "macPromptReturn(_ host: SessionView?, _ id: UInt32, _ editor: NSTextView) -> Bool" => [r#"{
  guard let host, let dialogs = host.dialogHostStorage as? MacDialogHost,
    let sheet = editor.window, sheet.firstResponder === editor,
    let prompt = dialogs.openAlerts.values.first(where: { $0.window === sheet }),
    prompt.actions.contains(where: \.preferred)
  else { return false }
  return pressFieldDefault(host, id, editor, sheet) { _ in dialogs.ownsAlert(prompt) }
}"#], "false";
    }
    hooks! { swift, selected.dialogs && selected.native_hints;
        @MainActor "pointAppPopover(_ host: SessionView, _ event: NSEvent)" =>
            "(host.dialogHostStorage as? MacDialogHost)?.pointPopover(event)";
        "appPointedPopover(_ host: SessionView) -> (root: NSView, screen: NSPoint)?" =>
            "(host.dialogHostStorage as? MacDialogHost)?.pointedPopover", "nil";
        "clearAppPointedPopover(_ host: SessionView)" =>
            "(host.dialogHostStorage as? MacDialogHost)?.pointedPopover = nil";
        "appDialogRowsChanged(_ revision: Revision) -> Bool" => ["{ !revision.dialogs.isEmpty }"], "false";
        "retireAppPresentations(_ host: SessionView)" => "(host.dialogHostStorage as? MacDialogHost)?.retirePresentations()";
        "appRemovesDialog(_ row: ExactSceneRemoval) -> Bool" => ["{ row.table == SceneTable.dialog.rawValue }"], "false";
        "isExternallyHostedAppDialog(_ host: SessionView, _ dialogId: UInt32) -> Bool" =>
            "(host.dialogHostStorage as? MacDialogHost)?.isExternallyHostedDialog(dialogId) ?? false", "false";
        "macInputWindow(_ host: SessionView) -> NSWindow?" =>
            "(host.dialogHostStorage as? MacDialogHost)?.inputWindow ?? host.routeSheets.front ?? host.window", "host.routeSheets.front ?? host.window";
        "macHearsKeys(_ host: SessionView, _ window: NSWindow) -> Bool" =>
            "(host.dialogHostStorage as? MacDialogHost)?.hearsKeys(window) ?? host.routeSheets.hearsKeys(window)", "host.routeSheets.hearsKeys(window)";
        "appDialogsPresentedCount(_ host: SessionView) -> Int" =>
            "(host.dialogHostStorage as? MacDialogHost)?.presentedCount ?? 0", "0";
        "appOpenDialogsCount(_ host: SessionView) -> Int" =>
            "(host.dialogHostStorage as? MacDialogHost)?.openDialogCount ?? 0", "0";
        "appHasDialogSurfaces(_ host: SessionView) -> Bool" =>
            "((host.dialogHostStorage as? MacDialogHost)?.surfaceCount ?? 0) > 0", "false";
        "macModalDialog(_ host: SessionView) -> UInt32?" =>
            "(host.dialogHostStorage as? MacDialogHost)?.modal", "nil";
        "macKeyOwners(_ host: SessionView, _ nodes: [UInt32], _ snapshot: Snapshot) -> [UInt32]" =>
            "(host.dialogHostStorage as? MacDialogHost)?.keyOwners(nodes, in: snapshot) ?? nodes", "nodes";
        "pressMacAlertButton(_ host: SessionView, _ id: UInt32) -> Bool" =>
            "(host.dialogHostStorage as? MacDialogHost)?.pressAlertButton(id) ?? false", "false";
        "requestCloseAppDialog(_ host: SessionView, _ dialogId: UInt32) -> Bool" =>
            "(host.dialogHostStorage as? MacDialogHost)?.requestCloseDialog(dialogId) ?? false", "false";
        "requestCloseTopmostAppDialog(_ host: SessionView)" =>
            "(host.dialogHostStorage as? MacDialogHost)?.requestCloseTopmost()";
        "isInsideOpenAppDialog(_ host: SessionView, _ nodeId: UInt32, _ snapshot: Snapshot) -> Bool" =>
            "(host.dialogHostStorage as? MacDialogHost)?.containsDescendant(nodeId, in: snapshot) ?? false", "false";
        "syncAppDialogs(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision)" =>
            "(host.dialogHostStorage as? MacDialogHost)?.syncDialogs(in: snapshot, revision: revision)";
        "isClosedAppDialog(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) -> Bool" => [r#"{
  guard let row: ExactSceneDialog = snapshot.row(id, .dialog), row.commanded != 0 else { return false }
  return (host.dialogHostStorage as? MacDialogHost)?.isOpenDialog(id) != true
}"#], "false";
        @MainActor r#"handleAppDialogPress(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ mouseValue: String, _ mouse: NSEvent?) -> Bool?"# =>
            "(host.dialogHostStorage as? MacDialogHost)?.handleInvokerOrPart(id, snapshot, mouseValue, mouse)", "nil";
    }
    hooks! { swift, selected.dialogs && selected.native_hints && selected.popover_movement;
        "followAppNamedBoxes(_ host: SessionView, _ snapshot: Snapshot)" =>
            "(host.dialogHostStorage as? MacDialogHost)?.stack.forEach { $0.movePopover?(snapshot) }";
    }
    if selected.archive_plan.platform_paint {
        exact_apple_tool::build::emit_platform_paint(
            true,
            selected.archive_plan.backdrop_colour,
            false,
            selected.uniform,
            swift,
        );
    }
    if selected.archive_plan.apple_backdrop {
        if selected.archive_plan.backdrop_colour {
            exact_apple_tool::build::emit_backdrop_colours(true, swift);
            swift.push_str(include_str!("../swift/BackdropColour.swift"));
        } else {
            swift.push_str(
                r#"private typealias MacBackdropTint = NSView
private extension NSView {
  func readBackdropColour(_: Snapshot, _: UInt32) {}
  var resolvedBackdropColour: NSColor? { nil }
}
"#,
            );
        }
        // Dialogs sync before the applier updates the views' colour scopes.
        hooks! { swift, selected.scene_admission;
            "macDialogAppearance(_ snapshot: Snapshot, _ id: UInt32) -> NSAppearance?" => [r#"{
  var current: UInt32? = id
  while let node = current {
    if let scope: ExactSceneColourScope = snapshot.row(node, .colourscope),
      let appearance = macSchemeAppearance(scope.scheme & 3) { return appearance }
    current = UInt32(exactly: snapshot.parent(node))
  }
  return nil
}"#], "nil";
        }
    }
    hooks! { swift, selected.dialogs && selected.archive_plan.modal_panels;
        "macDialogCanOpen(_ snapshot: Snapshot, _ id: UInt32, _ modal: Bool) -> Bool" =>
            "exact_snapshot_dialog_can_open(snapshot.raw, id, modal)", "!snapshot.inert(id)";
        "updateModalPanel(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ modal: Bool)" =>
            [r#"{
  if exact_snapshot_set_modal_panel(snapshot.raw, id, modal) {
    host.refreshDialogGates(id, snapshot)
  }
}"#];
    }
    let custom_sheet = selected.focus_events || orders_items(selected);
    swift_sources!(swift; selected.dialogs && selected.native_hints => [
        if selected.archive_plan.apple_backdrop {
            include_str!("../swift/DialogBackdrop.swift")
        } else {
            "@inline(__always) func updateMacDialogBackdrop(_: NSView, _: Snapshot, _: UInt32, _: MacDialogHost) {}\n"
        },
        if selected.archive_plan.popover_rect {
            ""
        } else {
            "@inline(__always) func applyMacSourceRect(_: MacDialogCommand, _: MacDialogHost, _: SessionView, _: Snapshot) -> Bool { false }\n"
        },
        if selected.archive_plan.popover_side {
            include_str!("../swift/PopoverSide.swift")
        } else {
            r#"@inline(__always) func macPopoverEdge(_: Snapshot, _: UInt32, _: UInt32?, _: NSView) -> NSRectEdge? { nil }
@inline(__always) func macPopoverOrigin(_: Snapshot, _: UInt32, _: UInt32?, _: NSView, rect: NSRect, _: CGFloat, _: CGFloat) -> NSPoint {
  NSPoint(x: rect.minX, y: rect.maxY + 6)
}
"#
        },
        if selected.popover_movement {
            include_str!("../swift/PopoverMovement.swift")
        } else {
            "@inline(__always) func macPopoverMovement(_: SessionView, _: Snapshot, _: UInt32, _: UInt32, _: MacPopoverHost.Anchor, _: NSView?, _: NSPopover?) -> ((Snapshot) -> Void)? { nil }\n"
        },
        if selected.archive_plan.popover_anchor {
            include_str!("../swift/PopoverAnchor.swift")
        } else {
            r#"@inline(__always) func macStandsAtBox(_: SessionView, _: UInt32, _: Snapshot, _: inout MacPopoverHost.Anchor) -> Bool { false }
@inline(__always) func macNamedMovement(_: SessionView, _: Snapshot, _: UInt32, _: UInt32?, _: MacPopoverHost.Anchor?, _: MacPopoverHost.Anchor, _: NSView?, _: NSPopover?) -> ((Snapshot) -> Void)? { nil }
"#
        },
        if selected.alert_default {
            include_str!("../swift/AlertKeys.swift")
        } else {
            r#"extension MacAlertPresentation {
  @inline(__always) func installKeys(on alert: NSAlert) {}
}
"#
        },
        if selected.prompt_fields {
            include_str!("../swift/Prompt.swift")
        } else {
            r#"extension MacDialogHost {
  func promptPresentation(_ spec: MacDialogSpec, _ target: ExactSceneTarget, in scene: Snapshot, visible: Bool) -> MacAlertPresentation? { nil }
  func hostsPrompt(_ node: UInt32) -> Bool { false }
  func missingPrompt(_ id: UInt32, in scene: Snapshot) -> Bool { false }
  func finishPrompt(_ presentation: MacAlertPresentation) -> Bool { true }
  func mountPrompt(_ alert: NSAlert, _ opening: MacDialogOpening, _ host: SessionView) {}
}
"#
        },
        if selected.alert_checkboxes {
            include_str!("../swift/AlertSuppression.swift")
        } else {
            r#"struct MacAlertSuppression {
  mutating func mount(_ alert: NSAlert, _ dialog: UInt32, _ scene: Snapshot) {}
  mutating func sync(_ dialog: UInt32, _ scene: Snapshot) -> Bool { true }
  func commit(_ host: SessionView) -> Bool { true }
}
"#
        },
        if selected.alert_icon {
            include_str!("../swift/AlertIcon.swift")
        } else {
            r#"struct MacAlertIcon {
  @inline(__always) mutating func sync(_ alert: NSAlert?, _ dialog: UInt32, _ scene: Snapshot, _ host: SessionView?) {}
}
"#
        },
        optional(custom_sheet, "private final class MacDialogSheet: NSWindow { weak var host: SessionView? }\n"),
        optional(selected.focus_events, r#"extension MacDialogSheet {
  override func makeFirstResponder(_ responder: NSResponder?) -> Bool {
    guard super.makeFirstResponder(responder) else { return false }
    host?.responderChanged(in: self)
    return true
  }
}
"#),
        "func macDialogWindow(_ host: SessionView, _ frame: NSRect, _ background: Bool) -> NSWindow {\n  let sheet = ",
        if custom_sheet { "MacDialogSheet" } else { "NSWindow" },
        "(contentRect: frame, styleMask: [.titled, .closable], backing: .buffered, defer: background)\n",
        optional(custom_sheet, "  sheet.host = host\n"),
        "  return sheet\n}\n",
        if selected.material {
            include_str!("../swift/GlassPanel.swift")
        } else {
            "@inline(__always) func macGlassPanel(_ dialogs: MacDialogHost, _ id: UInt32, _ snapshot: Snapshot, _ frame: NSRect) -> NSPanel? { nil }\n"
        },
        &reading_order(selected, "MacDialogSheet", "host"),
        optional(selected.material, &reading_order(selected, "MacGlassPanel", "dialogs?.host")),
        optional(selected.material && selected.focus_events, r#"extension MacGlassPanel {
  override func makeFirstResponder(_ responder: NSResponder?) -> Bool {
    guard super.makeFirstResponder(responder) else { return false }
    dialogs?.host?.responderChanged(in: self)
    return true
  }
}
"#),
        r#"func applyAlertQuitPolicy(_ alert: NSAlert, _ snapshot: Snapshot, _ id: UInt32) {
"#,
        optional(selected.archive_plan.mac_alert_quit, r#"  guard let hints: ExactSceneKeyboardHints = snapshot.row(id, .keyboardhints) else { return }
  let policy = (hints.flags >> 7) & 3
  if policy != 0 { alert.window.preventsApplicationTerminationWhenModal = policy == 2 }
"#),
        "}\n",
        r#"func applyAppDialogCommands(_ host: SessionView, _ commands: [MacDialogCommand]) {
  (host.dialogHostStorage as? MacDialogHost)?.applyDialogCommands(commands)
}
func snapshotDialogSpec(_ snapshot: Snapshot, _ id: UInt32) -> MacDialogSpec? {
  guard let row: ExactSceneDialog = snapshot.row(id, .dialog), row.commanded != 0,
    let node = snapshot.node(id)
  else { return nil }
  let (title, detents) = snapshot.dialogAttributes(row)
  var msgParts: [String] = []
  var actions: [MacDialogActionSpec] = []
  for sub in snapshot.subtree([id]) where sub != id {
    guard let sn = snapshot.node(sub) else { continue }
    let part: ExactSceneDialogPart? = snapshot.row(sub, .dialogpart)
    let kind = SceneKind(rawValue: sn.kind) ?? .box
    if part?.part == 2 || (kind == .text && snapshot.parent(sub) == Int64(id)) {
      let t = snapshot.text(sub)
      if !t.isEmpty { msgParts.append(t) }
    } else if let part, part.owner == id, part.part == 4 {
      let label = snapshot.name(sub).isEmpty ? snapshot.text(sub) : snapshot.name(sub)
      actions.append(MacDialogActionSpec(
        node: sub, generation: sn.generation, title: label.isEmpty ? "OK" : label,
        style: part.style, preferred: part.preferred != 0,
        enabled: (sn.flags & SceneFlag.disabled) == 0 && !snapshot.inert(sub)))
    }
  }
  return MacDialogSpec(
    kind: row.kind, closedBy: row.closedby, title: title,
    detents: detents,
    message: msgParts.joined(separator: "\n"),
    size: node.frame.size, actions: actions"#,
        &if selected.critical_alerts {
            format!(
                ",\n    critical: (snapshot.row(id, .authored) as ExactSceneAuthored?).map {{ $0.state & {} != 0 }} == true",
                exact_scene::state::CRITICAL
            )
        } else {
            String::new()
        },
        ")\n}\n"
    ] else r#"@inline(__always) func trimMacDialogCaches(_ host: SessionView) {}
@inline(__always) func applyAppDialogCommands<T>(_ host: SessionView, _ commands: [T]) {}
"#);
    if !selected.worker_engine || !selected.dialogs {
        swift_sources!(swift; !selected.worker_engine && selected.native_hints && (selected.dialogs || selected.held_keys) => [r#"func queryAppNativeDecisionAllowed(_ session: UnsafeMutableRawPointer, _ reqId: UInt64, _ nodeId: UInt32) -> Bool? {
  var dec = ExactSceneNativeDecision()
  guard exact_session_native_decision(session, &dec), dec.request == reqId, dec.node == nodeId else {
    return true
  }
  return dec.allowed != 0
}
"#] else "@inline(__always) func queryAppNativeDecisionAllowed(_ session: UnsafeMutableRawPointer, _ reqId: UInt64, _ nodeId: UInt32) -> Bool { true }\n");
    }
}
