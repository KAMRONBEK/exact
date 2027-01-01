use crate::build::SelectedPlan;
use crate::links::optional;
use crate::links_optional::route_toolbars;
use exact_apple_tool::swift_sources;

pub(crate) fn document_title(selected: &SelectedPlan, header: &mut String) -> &'static str {
    if selected.archive_plan.mac_presenter_title {
        header.push_str(
            "const uint8_t *exact_mac_presenter_title(const void *, uint32_t, size_t *);\n",
        );
        "  let title = macPresenterTitle(host, snapshot)\n"
    } else {
        "  let title = stringBytes { exact_snapshot_title(snapshot.raw, $0) }\n"
    }
}

pub(crate) fn emit_toolbar_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.nav_chrome && selected.field && selected.worker_engine => [r#"@MainActor func prepareAppBackEdit(_ host: SessionView) -> Bool {
  guard let toolbar = host.toolbarHostStorage as? MacToolbarHost,
    let snapshot = host.snapshot else { return false }
  // The field that confirmed the edit can lose focus before the worker replies.
  if let pending = toolbar.confirmingField {
    if let node = snapshot.node(pending.id), node.generation == pending.generation,
      !macFieldSettled(host, node) { return false }
    toolbar.confirmingField = nil
  }
  if let id = host.activeFocusedMacNodeId(), let node = snapshot.node(id) {
    guard macFieldSettled(host, node) else { return false }
    if macWorkspaceComposing(host) { toolbar.confirmingField = (id, node.generation) }
  }
  return true
}
"#] else "@inline(__always) func prepareAppBackEdit(_ host: SessionView) -> Bool { true }\n");
    swift_sources!(swift; selected.search_controls && selected.field => [r#"@MainActor func ownsSearchEdit(_ host: SessionView, _ action: UInt32) -> Bool {
  guard let scene = host.snapshot, let control: ExactSceneKeyboardHints = scene.row(action, .keyboardhints),
    control.flags & 32 != 0, let id = host.activeFocusedMacNodeId(),
    let field: ExactSceneFieldHints = scene.row(id, .fieldhints), field.search != 0
  else { return false }
  return scene.parent(action) == scene.parent(id)
}
"#] else "@inline(__always) func ownsSearchEdit(_ host: SessionView, _ action: UInt32) -> Bool { false }\n");
    let header_select = selected.header_select
        && selected.nav_chrome
        && selected.form_controls
        && selected.native_hints;
    swift_sources!(swift; header_select => [include_str!("../swift/ToolbarSelect.swift")]);
    let scopes = selected.search_controls && selected.form_controls && selected.native_hints;
    swift_sources!(swift; scopes => [
        include_str!("../../../apple/scene/SearchOptions.swift"),
        include_str!("../swift/SearchScopes.swift")
    ]);
    swift_sources!(swift; selected.nav_chrome && scopes => [r#"@MainActor func macToolbarScopes(_ host: SessionView?, _ id: UInt32, _ enabled: Bool) -> NSControl? {
  guard let host, let scene = host.snapshot else { return nil }
  let control = MacSearchScopes()
  control.configure(host, id, scene, !enabled, scene.name(id), host.testIds[id])
  control.sizeToFit()
  return control
}
"#] else "@inline(__always) func macToolbarScopes(_ host: SessionView?, _ id: UInt32, _ enabled: Bool) -> NSControl? { nil }\n");
    swift_sources! { swift;
        selected.archive_plan.header_default && selected.nav_chrome => [include_str!("../swift/HeaderDefault.swift")]
            else "@inline(__always) var macHeaderDefaultFlag: UInt32 { 0 }\n\
                  @inline(__always) func macHeaderRoleTitle(_: UInt32) -> String? { nil }\n\
                  @MainActor @inline(__always) func installHeaderDefault(_: NSWindow, _: NSToolbar?, _: Snapshot) {}\n";
    }
    swift_sources!(swift; selected.archive_plan.bar_priority && selected.nav_chrome => [r#"
@inline(__always) var macPriorityMask: UInt32 { 3 << 21 }
@MainActor func macApplyPriority(_ item: NSToolbarItem, _ flags: UInt32) {
  item.visibilityPriority =
    switch flags >> 21 & 3 {
    case 1: .low
    case 2: .high
    default: .standard
    }
}
"#] else "@inline(__always) var macPriorityMask: UInt32 { 0 }\n\
          @MainActor @inline(__always) func macApplyPriority(_: NSToolbarItem, _: UInt32) {}\n");
    swift_sources!(swift; selected.wordmark && selected.nav_chrome && selected.native_hints => [
        include_str!("../swift/ToolbarWordmark.swift")
    ] else "typealias MacToolbarState = NSObject\n");
    let segments = selected.archive_plan.title_segments && selected.nav_chrome;
    swift_sources!(swift; segments => [include_str!("../swift/ToolbarSegments.swift")]
        else "@inline(__always) var macSegmentFlag: UInt32 { 0 }\n\
             @inline(__always) func macToolbarSegments(_: SessionView, _: Snapshot, _: NSObject, _: [Any]) -> [NSToolbarItem] { [] }\n");
    let search = selected.header_search && selected.nav_chrome && selected.native_hints;
    let tokens = selected.search_tokens();
    swift_sources!(swift; search || tokens => [include_str!("../swift/ToolbarSearch.swift")]);
    swift_sources!(swift; tokens => [
        &include_str!("../../../apple/scene/SearchFilters.swift").replace("SceneState.checked", "macFormCheckedMask"),
        include_str!("../swift/SearchTokens.swift"),
        "@MainActor func applySearchTokens(_ field: MacHeaderSearch, _ scene: Snapshot) { (field as? MacTokenSearch)?.applyTokens(scene) }\n"
    ] else "@inline(__always) func projectsSearchTokens(_: Snapshot, _: UInt32) -> Bool { false }\n\
             @inline(__always) func macTokenFields(_: Snapshot, _: some Sequence<UInt32>) -> [UInt32] { [] }\n");
    swift_sources!(swift; tokens && selected.field_suggestions => [
        include_str!("../../../apple/scene/TokenSuggestions.swift")
    ]);
    swift_sources!(swift; search => [
        optional(!tokens, "@MainActor func makeMacSearch(_ host: SessionView, _ node: ExactSceneNode, _: Snapshot) -> MacHeaderSearch { MacHeaderSearch(host, node) }\n\
             @inline(__always) func matchesMacSearch(_: MacHeaderSearch, _: Snapshot, _: UInt32) -> Bool { true }\n\
             @inline(__always) func applySearchTokens(_: MacHeaderSearch, _: Snapshot) {}\n"),
        include_str!("../swift/ToolbarSearchItem.swift")
    ]
        else "@inline(__always) func appSearchField(_ host: SessionView, _ id: UInt32) -> NSTextField? { nil }\n\
             @inline(__always) func focusAppSearchField(_ host: SessionView, _ id: UInt32, _ notifyEngine: Bool) -> Bool? { nil }\n");
    if (search || tokens) && selected.archive_plan.field_length {
        swift.push_str(&crate::links::asks_before_edits("MacHeaderSearch"));
    }
    if !selected.field || !selected.archive_plan.field_length {
        swift.push_str(
            "@inline(__always) func limitedText(_: NSView?, _ text: String) -> String { text }\n",
        );
    }
    let navigation = selected.nav_chrome && selected.native_hints;
    let toolbar = navigation || selected.tab_sidebar;
    let fullscreen = navigation && selected.fullscreen_toolbar;
    let hover = toolbar && selected.auto_hide_toolbar;
    swift_sources!(swift; toolbar => [include_str!("../swift/ToolbarFrame.swift")]);
    swift_sources!(swift; fullscreen || hover => [
        optional(fullscreen, include_str!("../swift/FullscreenToolbar.swift")),
        optional(hover, include_str!("../swift/AutoHideToolbar.swift")),
        r#"extension MacWindowRegistry {
  @MainActor func windowDidExitFullScreen(_ note: Notification) {
    guard let window = note.object as? ExactWindow, window.sessionView?.retired == false else { return }
    var visible: Bool?
"#,
        optional(hover, "    visible = takeToolbarVisibility(window)\n"),
        optional(fullscreen, r#"    if window.reservesWindowButtons {
      restoreWindowToolbar(window)
      visible = visible ?? true
    }
"#),
        r#"    if let visible, let bar = window.toolbar, bar.isVisible != visible { bar.isVisible = visible }
  }
}
"#
    ]);
    swift_sources!(swift; navigation => [
        include_str!("../swift/NavigationCover.swift"),
        optional(selected.clear_bars, include_str!("../swift/ClearToolbar.swift")),
        optional(selected.archive_plan.mac_presenter_title, include_str!("../swift/PresenterTitle.swift")),
        optional(selected.archive_plan.bar_placement, if selected.archive_plan.toolbar_changes {
            include_str!("../swift/ToolbarDisplay.swift")
        } else {
            "typealias MacToolbarDisplay = NSToolbar\n"
        }),
        optional(selected.archive_plan.bar_placement, include_str!("../swift/WindowToolbar.swift")),
        optional(!search, "@inline(__always) func macToolbarSearch(_: SessionView, _: Snapshot, _: NSWindow, _: MacToolbarHost, _: Set<UInt32>, _: [MacToolbarHost.Action]) -> NSToolbarItem? { nil }\n"),
        if selected.navigation_scroll && !selected.origin {
            r#"private func syncNavigationScroll(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, _ th: MacToolbarHost, whole: Bool) {
  let previous = th.primaryScrolls
  if whole {
    th.primaryScrolls.removeAll(keepingCapacity: true)
  } else {
    for removal in revision.removals where removal.table == SceneTable.chrome.rawValue {
      th.primaryScrolls.removeValue(forKey: UInt32(truncatingIfNeeded: removal.key))
    }
  }
  for row in revision.chrome {
    th.primaryScrolls[row.node] = row.scroll != 0 ? row.scroll : nil
  }
  for (route, id) in previous where th.primaryScrolls[route] != id {
    (host.views[id] as? SceneScrollView)?.setNavigationInsets(primary: false, creditLimit: NSEdgeInsets())
  }
  refreshNavigationInsets(host)
}
func refreshNavigationInsets(_ host: SessionView, route: UInt32? = nil) {
  guard let th = host.toolbarHostStorage as? MacToolbarHost,
    let session = host.session, let snapshot = host.snapshot else { return }
  func refresh(_ id: UInt32) {
    guard let scroll = host.views[id] as? SceneScrollView else { return }
    var measured = ExactNavigationClearance()
    guard exact_session_navigation_clearance(session, snapshot.header.revision, id, &measured) else { return }
    func edges(_ value: ExactSafeAreaInsets) -> NSEdgeInsets {
      NSEdgeInsets(top: CGFloat(value.top), left: CGFloat(value.left),
        bottom: CGFloat(value.bottom), right: CGFloat(value.right))
    }
    scroll.setNavigationInsets(primary: true, creditLimit: edges(measured.credit),
      padding: edges(measured.padding), readsInset: measured.edges != 0)
  }
  if let route {
    if let id = th.primaryScrolls[route] { refresh(id) }
  } else {
    for id in th.primaryScrolls.values { refresh(id) }
  }
}
"#
        } else {
            "@inline(__always) private func syncNavigationScroll(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, _ th: MacToolbarHost, whole: Bool) {}\n"
        },
        r#"@MainActor func syncAppToolbarChrome(
  _ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, whole: Bool,
  changed: Set<UInt32>, removed: [UInt32], reordered: Bool
) {
  guard let win = host.window else { return }
"#,
        // Restore the display mode before the sidebar measures the title bar.
        optional(selected.archive_plan.pane_choice && selected.archive_plan.bar_placement,
            "  defer { host.syncRouteHeader() }\n"),
        optional(selected.tab_sidebar && selected.archive_plan.bar_placement,
            "  defer { updateMacSidebar(host, snapshot, revision) }\n"),
        r#"  let th = MacToolbarHost.of(host)
  syncNavigationScroll(host, snapshot, revision, th, whole: whole)
"#,
        optional(header_select, "  defer { refreshToolbarSelects(win, snapshot, whole ? nil : changed) }\n"),
        optional(header_select && route_toolbars(selected), r#"  defer {
    for sheet in host.routeSheets.windows {
      refreshToolbarSelects(sheet, snapshot, whole ? nil : changed)
    }
  }
"#),
        r#"  var candidates = Set(revision.chrome_items.map(\.node))
  var routesChanged = !revision.entries.isEmpty || !revision.chrome.isEmpty
  var modalChanged = !revision.dialogs.isEmpty
  var named = !revision.labels.isEmpty
  for removal in revision.removals {
    switch removal.table {
    case SceneTable.chrome.rawValue, SceneTable.entry.rawValue: routesChanged = true
    case SceneTable.chromeitem.rawValue: candidates.insert(UInt32(truncatingIfNeeded: removal.key))
    case SceneTable.dialog.rawValue: modalChanged = true
    case SceneTable.label.rawValue: named = true
    default: break
    }
  }
  var fieldChanged = false
  let updated = th.actions.update(
    whole: whole, candidates: candidates, changed: changed, removed: removed, reordered: reordered,
    refreshAll: routesChanged || modalChanged,
    roots: revision.children.prefix(Int(revision.header.roots)),
    parent: { snapshot.parent($0) }, children: snapshot.children
  ) { id in
    guard let row = appToolbarChromeRow(snapshot, id),
      let node = snapshot.node(id) else { return nil }
    if node.kind == SceneKind.field.rawValue {
      fieldChanged = true
      let item = MacToolbarHost.ItemSpec(identifier: "exact.search.\(id).\(node.generation)",
        title: snapshot.name(id), toolTip: nil, symbolName: nil, nodeId: id,
        enabled: snapshot.acceptsTarget(id, generation: node.generation), leading: false)
      return MacToolbarHost.Action(route: row.route, ordinal: row.ordinal, item: item, field: true)
    }
    if isMacSearchCommand(snapshot, id) || projectsSearchTokens(snapshot, id) { return nil }
    let (title, symbol, label) = decodeLenPrefixed3(snapshot.sideText(id, .chromeitem))
    let points = symbol.isEmpty ? nil : snapshot.firstChild(id, only: true).flatMap { snapshot.font($0) }
"#,
        optional(selected.archive_plan.bar_placement, r#"
    if row.flags & 64 != 0 {
      var parts = LengthPrefixedParts(label)
      guard let name = parts.next(), let group = parts.next(), let command = parts.next() else { return nil }
      let identifier = "exact.window.\(group)"
      if th.savedToolbar.identifier != identifier {
        th.toolbar = MacSavedToolbar(identifier: identifier, flags: row.flags)
      }
"#),
        optional(selected.archive_plan.toolbar_changes, "      (th.savedToolbar as? MacSavedToolbar)?.reportChanges(row.header, snapshot)\n"),
        optional(selected.archive_plan.bar_placement, r#"
      if let bar = th.toolbar as? MacSavedToolbar, bar.delegate == nil {
        while let id = parts.next() { bar.defaults.append(.init("exact.command.\(id)")) }
      }
"#),
        optional(selected.archive_plan.bar_placement, if selected.choice_states {
            r#"      let authored: ExactSceneAuthored? = snapshot.row(id, .authored)
      let selected = (authored?.state ?? 0) & macChoiceMask != 0
      let flags = row.flags & macPriorityMask | (selected ? 512 : 0)
"#
        } else {
            "      let flags = row.flags & macPriorityMask\n"
        }),
        optional(selected.archive_plan.bar_placement, r#"      let item = MacToolbarHost.ItemSpec(identifier: "exact.command.\(command)",
        title: title.isEmpty ? name : title, toolTip: macAdvisoryTitle(snapshot, id),
        symbolName: symbol.isEmpty ? nil : symbol, nodeId: id,
        enabled: snapshot.acceptsTarget(id, generation: node.generation) && row.flags & 2 == 0,
        leading: false, flags: flags,
        detail: name.isEmpty || title.isEmpty || name == title ? nil : name,
        hasMenu: snapshotContextMenuTarget(snapshot, id) != nil, symbolPoints: points)
      return MacToolbarHost.Action(route: 0, ordinal: row.ordinal, item: item)
    }
"#),
        r#"    let scopes = row.flags & 1024 != 0
    let fallback = scopes ? "Search" : macHeaderRoleTitle(row.flags) ?? "Action"
    let display = scopes || title.isEmpty ? (label.isEmpty ? fallback : label) : title
    // The native action replaces its covered header. Scene admission excludes
    // that cover alone while retaining disabled, authored inert and modal checks.
    let enabled = snapshot.acceptsTarget(id, generation: node.generation) && (row.flags & (1 << 1)) == 0
    let states = (scopes ? snapshot.children(id) : []).map {
      (snapshot.node($0)?.flags ?? 0) & (SceneFlag.disabled | SceneFlag.authoredInert)
    }
    var item = MacToolbarHost.ItemSpec(identifier: "exact.chrome.\(id)", title: display,
      toolTip: macAdvisoryTitle(snapshot, id), symbolName: symbol.isEmpty ? nil : symbol,
      nodeId: id, enabled: enabled, leading: (row.flags & 1) == 0,
      flags: row.flags & (2048 | 512 | 1024 | macPriorityMask | macHeaderDefaultFlag | macSegmentFlag),
      hasMenu: snapshotContextMenuTarget(snapshot, id) != nil, symbolPoints: points)
    if scopes { item.detail = "\(node.generation) \(title) \(states) \(Array(snapshot.text(id).utf8))" }
"#,
        optional(segments && selected.archive_plan.images, r#"    if item.flags & macSegmentFlag != 0, !symbol.isEmpty {
      // Match the first visible symbol that chrome_item_spec chose for the tab.
      func firstSymbol(_ parent: UInt32) -> UInt32? {
        snapshot.withChildren(parent) { children in
          for child in children where !snapshot.displayNone(child) {
            if let image: ExactSceneImageSource = snapshot.row(child, .imagesource) {
              if image.kind == 2 { return child }
            } else if snapshot.row(child, .dialog) as ExactSceneDialog? == nil,
              let found = firstSymbol(child) {
              return found
            }
          }
          return nil
        }
      }
      item.detail = title
      item.symbolPoints = firstSymbol(id).flatMap { snapshot.font($0) }
    }
"#),
        r#"    return MacToolbarHost.Action(route: row.route, ordinal: row.ordinal, item: item)
  }
"#,
        optional(selected.archive_plan.toolbar_changes, "  (th.savedToolbar as? MacSavedToolbar)?.reportPendingMode()\n"),
        r#"  let backChanged = appToolbarBack(host).map { changed.contains($0.id) || removed.contains($0.id) } ?? false
  // Labels and title images can change without any change to the actions.
"#,
        "  let titleChanged = named",
        optional(selected.archive_plan.bar_groups, " || !revision.roles.isEmpty || revision.removals.contains { $0.table == SceneTable.authored.rawValue }"),
        optional(!selected.archive_plan.bar_groups, " && macSegmentFlag != 0 && th.actions.values.contains { $0.item.flags & macSegmentFlag != 0 }"),
        optional(selected.wordmark, " || th.wordmarkChanged(snapshot, revision, named || reordered)"),
        optional(selected.wordmark && route_toolbars(selected), " || host.routeSheets.windows.contains { ($0.toolbarStorage as? MacToolbarHost)?.wordmarkChanged(snapshot, revision, named || reordered) == true }"),
        "\n",
        optional(selected.clear_bars, "  let paintChanged = !changed.isDisjoint(with: host.routeRoots.toolbarRoutes)\n"),
        optional(selected.clear_bars && route_toolbars(selected), "    || host.routeSheets.windows.contains { $0.route.map(changed.contains) == true }\n"),
        "  guard ",
        optional(selected.clear_bars, "paintChanged || "),
        r#"updated || whole || routesChanged || modalChanged || backChanged || fieldChanged || titleChanged else { return }
  host.routeSheets.changedChrome()
  installMacToolbar(host, snapshot, win, th, th, host.routeRoots.toolbarRoutes,
    host.routeRoots.showBack, host.routeRoots.backRoute)
}
// A native dialog can open and close without a change to the header in the scene.
@MainActor func refreshDialogToolbar(_ host: SessionView) {
  guard let source = host.toolbarHostStorage as? MacToolbarHost, let win = host.window,
    let snapshot = host.snapshot else { return }
  installMacToolbar(host, snapshot, win, source, source, host.routeRoots.toolbarRoutes,
    host.routeRoots.showBack, host.routeRoots.backRoute)
"#,
        optional(selected.dialogs && selected.archive_plan.toolbar_changes,
            "  (source.savedToolbar as? MacSavedToolbar)?.reportPendingMode()\n"),
        optional(selected.dialogs && selected.menus, r#"  if let menus = host.menuHostStorage as? MacMenuHost {
    menus.publishCommands()
    if macMenuSubmenus || macMenuGroups { menus.syncMountedProjection() }
  }
"#),
        optional(route_toolbars(selected), "  syncRouteToolbars(host, snapshot)\n"),
        r#"
}
@MainActor private func installMacToolbar(_ host: SessionView, _ snapshot: Snapshot, _ win: NSWindow,
  _ source: MacToolbarHost, _ th: MacToolbarHost, _ activeRoutes: Set<UInt32>,
  _ showBack: Bool, _ backRoute: UInt32?) {
    let showBack = showBack && !macHidesBack(host, snapshot, backRoute)
    var actions = source.actions.values
"#,
        optional(selected.archive_plan.bar_placement, r#"    if th !== source { actions.removeAll { $0.item.isCommand } }
"#),
        r#"    if macModalDialog(host) != nil {
      for index in actions.indices { actions[index].item.enabled = false }
    }
    let activeRoutes = source.routes(activeRoutes, in: snapshot)
    let search = macToolbarSearch(host, snapshot, win, th, activeRoutes, actions)
    func onPage(_ action: MacToolbarHost.Action) -> Bool {
      activeRoutes.isEmpty || action.route == 0 || activeRoutes.contains(action.route)
    }
    let tabs = macToolbarSegments(host, snapshot, th, actions.filter(onPage))
"#,
        optional(selected.clear_bars, "    let clearPage = clearToolbarPage(win, snapshot, activeRoutes)\n"),
        if selected.wordmark {
            "    let segments = macTitleItems(host, snapshot, win, th, activeRoutes, tabs)\n"
        } else {
            "    let segments = tabs\n"
        },
        r#"
    syncMacSearchMenu(host, snapshot, search)
    let items = actions.filter { action in
      if action.item.flags & macSegmentFlag != 0 { return false }
      if action.item.isSearchControl {
        return actions.contains { $0.field && $0.route == action.route && $0.item.identifier == search?.itemIdentifier.rawValue }
      }
      return !action.field && onPage(action)
    }.sorted {
      $0.item.leading != $1.item.leading ? $0.item.leading : $0.ordinal < $1.ordinal
    }.map(\.item)"#,
        optional(selected.archive_plan.bar_groups, ".grouped(in: snapshot)"),
        r#"
    if let route = backRoute, route != 0,
      let chrome: ExactSceneChrome = snapshot.row(route, .chrome),
      chrome.header != 0, chrome.bar != 2, chrome.back != 0 {
      th.bindBack(chrome, in: snapshot, dialogOpen: appOpenDialogsCount(host) > 0)
    } else {
      th.back = nil
    }
    let toolbar: NSToolbar? = items.isEmpty && segments.isEmpty && !showBack && search == nil && macSidebarItems(th) == nil ? nil : th.toolbar
    th.sync(items: items, showBack: showBack, search: search, segments: segments)
    showMacToolbar(win, th.toolbar, toolbar != nil)
"#,
        optional(selected.archive_plan.bar_placement, "    th.projectPage(win)\n"),
        optional(selected.clear_bars, "    applyClearToolbar(host, win, snapshot, clearPage, titleFree: tabs.isEmpty"),
        optional(selected.clear_bars && selected.hidden_title && selected.wordmark, " && th.wordmark == nil"),
        optional(selected.clear_bars, ")\n"),
        r#"    installHeaderDefault(win, toolbar == nil ? nil : th.toolbar, snapshot)
}
"#,
        if selected.hidden_bars {
            r#"
@MainActor func macHidesBack(_ host: SessionView, _ snapshot: Snapshot, _ route: UInt32?) -> Bool {
  let entries = snapshot.entries
  // A tab numbers the pages of each split column from zero, so any visible page can be in front.
  let ordered = entries.contains {
    $0.node != 0 && $0.node == route && ($0.modal_group != 0 || entryPresentedStack($0) == 0)
  }
  let pages = entries.filter {
    ordered ? $0.node == route
      : $0.modal_group == 0 && $0.column != 3 && host.routeRoots.visible.contains($0.node)
  }
  let modes = pages.compactMap { (snapshot.row($0.node, .chrome) as ExactSceneChrome?)?.mode }
  return !modes.isEmpty && modes.allSatisfy { $0 == 1 }
}
"#
        } else {
            "@inline(__always) func macHidesBack(_: SessionView, _: Snapshot, _: UInt32?) -> Bool { false }\n"
        },
        optional(route_toolbars(selected), r#"@MainActor func syncRouteToolbars(_ host: SessionView, _ snapshot: Snapshot) {
  guard let th = host.toolbarHostStorage as? MacToolbarHost else { return }
  for sheet in host.routeSheets.windows {
    guard let route = sheet.route else { continue }
    let owner = sheet.toolbarStorage as? MacToolbarHost
      ?? MacToolbarHost(identifier: "exact.sheet.\(ObjectIdentifier(sheet).hashValue)", host: host)
    sheet.toolbarStorage = owner
    let title = snapshot.sideText(route, .chrome)
    if sheet.title != title { sheet.title = title }
    installMacToolbar(host, snapshot, sheet, th, owner, [route], sheet.pushed, sheet.pushed ? route : nil)
  }
}
"#),
        r#"
func appToolbarBack(_ host: SessionView) -> (id: UInt32, enabled: Bool)? {
  ((host.routeSheets.toolbar ?? host.toolbarHostStorage) as? MacToolbarHost)?.back
}
func appToolbarChromeRow(_ snapshot: Snapshot, _ id: UInt32) -> ExactSceneChromeItem? {
  (snapshot.row(id, .chromeitem) as ExactSceneChromeItem?).flatMap { ($0.flags & (1 << 5)) == 0 ? $0 : nil }
}
func isAppToolbarChromeNode(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  appToolbarChromeRow(snapshot, id) != nil
}
"#
    ] else "@inline(__always) func restoreMacCovers(_: SessionView, _: Snapshot, _: Revision, _: inout [UInt32]) {}\n\
             @inline(__always) func macHeaderCovered(_: Snapshot, _: UInt32) -> Bool { false }\n\
             @inline(__always) func syncAppToolbarChrome(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, whole: Bool, changed: Set<UInt32>, removed: [UInt32], reordered: Bool) {}\n\
             @inline(__always) func appToolbarBack(_ host: SessionView) -> (id: UInt32, enabled: Bool)? { nil }\n\
             @inline(__always) func isAppToolbarChromeNode(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }\n");
    let sheets = route_toolbars(selected);
    swift_sources!(swift; selected.header_subtitle => [
        r#"@MainActor func syncMacSubtitles(_ host: SessionView, _ snapshot: Snapshot) {
  func show(_ route: UInt32?, in window: NSWindow) {
    let row: ExactSceneChrome? = route.flatMap { snapshot.row($0, .chrome) }
    let node = row?.subtitle ?? 0
    let subtitle = node == 0 ? "" : collapseWhitespace(snapshot.text(node))
    if window.subtitle != subtitle { window.subtitle = subtitle }
  }
  let routes = host.routeRoots.toolbarRoutes
  let front = snapshot.entries.last { $0.node != 0 && routes.contains($0.node) }
  // The entry of a page without an outlet does not name its node.
  let page = front?.node ?? (routes != [0] ? nil : snapshot.all.first {
    (snapshot.row($0, .chrome) as ExactSceneChrome?)?.header ?? 0 != 0 && snapshot.showsOutsideStack($0)
  })
  if let window = host.window { show(page, in: window) }
"#,
        optional(sheets, "  for sheet in host.routeSheets.windows { show(sheet.route, in: sheet) }\n"),
        "}\n"
    ] else "@inline(__always) func syncMacSubtitles(_: SessionView, _: Snapshot) {}\n");
}
