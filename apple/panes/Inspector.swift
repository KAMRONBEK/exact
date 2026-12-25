import UIKit

// UIKit can make room for an inspector by hiding an adjacent sidebar.
// A physical gap confines the split to the detail's own region.
@available(iOS 26.0, *)
@MainActor
class DetailSplit: UISplitViewController, UISplitViewControllerDelegate {
  weak var host: SessionView?
  var entry: ExactSceneEntry?
  private var generation: UInt32 = 0
  lazy var panel = UINavigationController()
  private var sheetBackground: (content: UIView, color: UIColor?, opaque: Bool)?

  init(_ host: SessionView, _ detail: UINavigationController) {
    self.host = host
    super.init(style: .doubleColumn)
    allowSidebar(false)
    setViewController(detail, for: .secondary)
    // The outer split already moves the stack. Letting UIKit merge it
    // again can report a pop while the viewport is still expanded.
    setViewController(detail, for: .compact)
    delegate = self
  }

  required init?(coder: NSCoder) { nil }

  private weak var sidebar: UINavigationController?

  private func allowSidebar(_ enabled: Bool) {
    preferredDisplayMode = enabled ? .automatic : .secondaryOnly
    displayModeButtonVisibility = enabled ? .automatic : .never
    presentsWithGesture = enabled
  }

  func primaryWidth(_ primary: UINavigationController, width: CGFloat, placing: Bool) -> CGFloat {
    width
  }

  func share(_ primary: UINavigationController, frames: [CGRect]) -> Bool {
    guard adjacentSplitColumns(frames), let parent, let host,
      sidebar === primary || (primary.parent === parent && primary.view.superview === host)
    else {
      releaseSidebar()
      return false
    }
    let frame = frames[0].union(frames[1])
    if traitCollection.horizontalSizeClass != .regular {
      // UIKit can publish compact traits before it collapses or the columns resize.
      if sidebar === primary && (!isCollapsed || frame.width > host.bounds.width.rounded(.up)) {
        return true
      }
      releaseSidebar()
      return false
    }
    let retained = sidebar === primary
    let resize = view.frame != frame
    let width = primaryWidth(primary, width: frames[0].width, placing: resize || !retained)
    if retained, !resize, preferredPrimaryColumnWidth == width { return true }
    func apply() {
      if resize { view.frame = frame }
      if preferredPrimaryColumnWidth != width { preferredPrimaryColumnWidth = width }
      if !retained {
        releaseSidebar()
        preserveSidebarEdit(primary)
        // Ending an edit can reenter layout while the primary still has its old parent.
        sidebar = primary
        detachStack(primary)
        allowSidebar(true)
        setViewController(primary, for: .primary)
      }
      view.layoutIfNeeded()
    }
    if retained { joinLayout(host, apply) } else { apply() }
    return true
  }

  private func releaseSidebar() {
    guard let primary = sidebar, let parent, let host else { return }
    preserveSidebarEdit(primary)
    refreshSidebar(host, primary, nil, force: false)
    sidebar = nil
    setViewController(nil, for: .primary)
    allowSidebar(false)
    parent.addChild(primary)
    host.addSubview(primary.view)
    primary.didMove(toParent: parent)
  }

  override func willMove(toParent parent: UIViewController?) {
    if parent == nil {
      clear()
      releaseSidebar()
    }
    super.willMove(toParent: parent)
  }

  // Releasing a column and mounting the same visit in a sheet can span
  // several turns. UIKit can still move the page after didMoveToWindow.
  private func keepEditor(_ visit: UInt64, _ stack: UINavigationController) {
    guard let host, let page = host.controllers[visit], stack.topViewController === page,
      let edit = SplitHost.carryEditor(page, in: host)
    else { return }
    host.modals.inspectorEdit = (
      edit.body, page.view,
      { [weak host] in
        guard let host else { return }
        // A compact snapshot can describe the same visit as a sheet.
        if page.viewIfLoaded?.window == nil, host.controllers[visit] === page,
          host.snapshot?.entries.contains(where: { $0.visit == visit }) == true
        {
          return
        }
        host.modals.inspectorEdit = nil
        edit.restore()
        // A presentation can suspend the keyboard while the field stays
        // first responder. Let UIKit finish the move before refreshing it.
        DispatchQueue.main.async { [weak input = edit.input] in
          guard let input, input.window != nil, input.isFirstResponder else { return }
          input.reloadInputViews()
        }
      }
    )
  }

  func clear() {
    guard let current = entry else { return }
    entry = nil
    if host?.entryByNode[current.node]?.visit == current.visit {
      keepEditor(current.visit, panel)
    }
    if let host { refreshInspectorPaint(host, panel, nil) }
    if let saved = sheetBackground {
      saved.content.backgroundColor = saved.color
      saved.content.isOpaque = saved.opaque
    }
    sheetBackground = nil
    panel.setViewControllers([], animated: false)
    setViewController(nil, for: .inspector)
  }

  func showInfo(_ next: ExactSceneEntry) -> Bool {
    guard let host, let stamp = host.snapshot?.node(next.node)?.generation else { return false }
    view.layoutIfNeeded()
    guard !isCollapsed else {
      if next.column == 3 { settle(next, stamp, attached: false) }
      clear()
      return false
    }
    if entry?.visit == next.visit, generation == stamp, entry?.node == next.node {
      if next.column != 3 { settle(next, stamp, attached: true) }
      return true
    }
    clear()
    if let sheet = host.modals.navigation[next.modal_group] {
      // The dismissal delegate settles a drag before moving this visit.
      if sheet.isBeingDismissed || sheet.transitionCoordinator?.isInteractive == true {
        return false
      }
      keepEditor(next.visit, sheet)
      let surface = sheet.presentationController?.containerView
      host.modals.retire(keeping: [])
      // UIKit can keep the emptied sheet onscreen past a nonanimated dismissal.
      if sheet.isBeingDismissed, let surface, !host.isDescendant(of: surface) {
        surface.isHidden = true
      }
    }
    entry = next
    generation = stamp
    // UIKit supplies the column material. Keep the route's own paint above it.
    let controller = host.modalEntryController(next)
    // A replacement split can request the same visit before the old split leaves.
    // Release its navigation item and restore its sheet backing before taking either.
    if let previous = controller.navigationController?.splitViewController as? DetailSplit,
      previous !== self, previous.panel === controller.navigationController
    {
      previous.clear()
    }
    let content = controller.view!
    sheetBackground = (content, content.backgroundColor, content.isOpaque)
    content.backgroundColor = .clear
    content.isOpaque = false
    panel.setViewControllers([controller], animated: false)
    setViewController(panel, for: .inspector)
    show(.inspector)
    view.layoutIfNeeded()
    let attached = isShowing(.inspector)
    if attached {
      refreshInspectorPaint(host, panel, next)
    } else {
      clear()
    }
    if attached || next.column == 3 { settle(next, stamp, attached: attached) }
    return attached
  }

  // A queued transition must still refer to this visit and this mount.
  private func currentHost(_ page: ExactSceneEntry, _ stamp: UInt32) -> SessionView? {
    guard view.window != nil, let host, host.entryByNode[page.node]?.visit == page.visit,
      host.snapshot?.node(page.node)?.generation == stamp
    else { return nil }
    return host
  }

  private func ownsPanel(_ visit: UInt64, showing: Bool) -> Bool {
    entry?.visit == visit && !isCollapsed && isShowing(.inspector) == showing
      && host?.controllers[visit]?.navigationController === panel
  }

  private func settle(_ next: ExactSceneEntry, _ stamp: UInt32, attached: Bool) {
    DispatchQueue.main.async { [weak self] in
      guard let self, parent != nil, let host = currentHost(next, stamp),
        let session = host.session,
        attached ? generation == stamp && ownsPanel(next.visit, showing: true) : entry == nil
      else { return }
      let id = ExactContentOwnerId(node: next.node, generation: stamp)
      let result = exact_session_attach_inspector(session, next.visit, id, attached)
      if result > 0 { host.take() }
      if result < 0 { host.refuse(host.sessionError()) }
    }
  }

  private func reconcile() {
    DispatchQueue.main.async { [weak self] in
      guard let self, self.parent != nil, self.view.window != nil,
        let host = self.host, let snapshot = host.snapshot
      else { return }
      // A trait-only collapse need not trigger another host resize.
      if self.isCollapsed, let primary = self.sidebar,
        let outlet = host.navigation.first(where: { $0.value === primary })?.key
      {
        host.layoutSplitColumns(outlet)
      }
      // An expansion can move an already presented sheet. If UIKit
      // declines the inspector the same visit must remain on screen.
      if syncInspector(host, snapshot.entries) == nil { host.presentWaitingModals() }
    }
  }

  override func viewWillTransition(
    to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator
  ) {
    // Expansion can detach the toolbar before the split delegate is called.
    if isCollapsed, let sidebar, viewController(for: .compact) == nil {
      preserveSidebarEdit(sidebar)
    }
    super.viewWillTransition(to: size, with: coordinator)
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    if entry != nil { reconcile() }
  }

  func splitViewController(
    _ svc: UISplitViewController,
    topColumnForCollapsingToProposedTopColumn proposed: UISplitViewController.Column
  ) -> UISplitViewController.Column {
    // Release the panel before UIKit can present it over the route's sheet.
    if entry == nil, let sidebar, viewController(for: .compact) == nil {
      preserveSidebarEdit(sidebar)
      return .primary
    }
    clear()
    return proposed
  }

  func splitViewControllerDidCollapse(_ svc: UISplitViewController) { reconcile() }
  func splitViewControllerDidExpand(_ svc: UISplitViewController) { reconcile() }

  func splitViewController(
    _ svc: UISplitViewController, willHide column: UISplitViewController.Column
  ) {
    guard column == .inspector, let entry else { return }
    let stamp = generation
    let finish = { [weak self] in
      guard let self, let host = currentHost(entry, stamp), ownsPanel(entry.visit, showing: false)
      else { return }
      if host.entryByNode[entry.node]?.backGuarded == true {
        self.show(.inspector)
        host.postBack(entry.outlet)
      } else {
        host.postBack(entry.outlet, dismissModal: (entry.visit, 1))
      }
    }
    let queued = transitionCoordinator?.animate(alongsideTransition: nil) { context in
      if !context.isCancelled { DispatchQueue.main.async { finish() } }
    }
    if queued != true { DispatchQueue.main.async { finish() } }
  }
}

private func adjacentSplitColumns(_ frames: [CGRect]) -> Bool {
  frames.count == 2 && !frames[0].isEmpty && !frames[1].isEmpty
    && (frames[0].maxX == frames[1].minX || frames[1].maxX == frames[0].minX)
}

@MainActor func emptyDetailFrames(
  _ host: SessionView, outlet: UInt32, searching: Bool, projected: () -> [CGRect]
) -> [CGRect]? {
  let regular = host.traitCollection.horizontalSizeClass == .regular
  guard #available(iOS 26.0, *), regular || searching,
    let primary = host.navigation[outlet], primary.viewControllers.count == 1,
    let tag = primary.topViewController?.viewIfLoaded?.tag, let id = UInt32(exactly: tag),
    let entry = host.entryByNode[id], entry.outlet == outlet,
    host.routeSplitWidths()[entry.route] != nil
  else { return nil }
  let frames = projected()
  let adjacent = adjacentSplitColumns(frames)
  // The projection can disappear before collapse or return after expansion.
  // An empty array keeps the mounted split without placing either column.
  if searching, let split = primary.splitViewController as? DetailSplit,
    frames.isEmpty || (adjacent && (split.isCollapsed || !regular))
  {
    if split.view.frame != host.bounds { joinLayout(host) { split.view.frame = host.bounds } }
    return []
  }
  return regular && adjacent ? frames : nil
}

@MainActor func shareSplitColumns(
  _ primary: UINavigationController, _ secondary: UINavigationController, _ frames: [CGRect]
) -> Bool {
  guard #available(iOS 26.0, *), let split = secondary.splitViewController as? DetailSplit else {
    return false
  }
  let shared = split.share(primary, frames: frames)
  if shared, let host = split.host { refreshSidebar(host, primary, secondary, force: false) }
  return shared
}

private func preserveSidebarEdit<T: UIViewController>(_ primary: T) {}
private func joinLayout(_: some UIView, _ change: () -> Void) { change() }

private func refreshSidebar(
  _: some UIView, _: UINavigationController, _: UINavigationController?, force: Bool
) {}

@MainActor func makeColumnContainer(_ host: SessionView, _ nav: UINavigationController)
  -> UIViewController
{
  if #available(iOS 26.0, *) { return resizeContainer(host, nav) ?? DetailSplit(host, nav) }
  return nav
}

private func resizeContainer(_: some UIView, _: UINavigationController) -> UIViewController? { nil }

@MainActor func columnContainer(_ nav: UINavigationController) -> UIViewController {
  if #available(iOS 26.0, *), let split = nav.splitViewController as? DetailSplit { return split }
  return nav
}

@MainActor func inspectorGuardsDetail(_ host: SessionView, _ nav: UINavigationController) -> Bool {
  guard #available(iOS 26.0, *), let split = nav.splitViewController as? DetailSplit,
    let info = split.entry, let current = host.entryByNode[info.node], current.visit == info.visit
  else { return false }
  return current.backGuarded
}

@MainActor func mountedInspector(_ host: SessionView) -> UInt64? {
  inspectorChrome(host)?.1.visit
}

@MainActor func inspectorChrome(_ host: SessionView) -> (UINavigationController, ExactSceneEntry)? {
  guard #available(iOS 26.0, *) else { return nil }
  for nav in host.splitColumnNavs() {
    if let split = nav.splitViewController as? DetailSplit, let entry = split.entry {
      return (split.panel, entry)
    }
  }
  return nil
}

// The detail scroller can extend behind the inspector. Let UIKit traverse
// the inspector first, keeping the native bars ahead of both columns.
@MainActor func inspectorAutomation(
  _ host: SessionView, _ content: [Any], container: @MainActor (NSObject) -> UIView?
) -> [Any] {
  // A modal can scope the list to a single element. Keep it scoped.
  guard content.count > 1, let (nav, entry) = inspectorChrome(host),
    host.entryByNode[entry.node]?.visit == entry.visit,
    let panel = nav.viewIfLoaded, panel.window != nil,
    content.contains(where: {
      ($0 as? NSObject).flatMap(container)?.isDescendant(of: panel) == true
    })
  else { return content }
  for view in sequence(first: panel, next: \.superview) {
    if view === host { return [panel] + content }
    if view.isHidden || view.accessibilityElementsHidden || view.alpha <= 0.01 { break }
  }
  return content
}

@MainActor func syncInspector(_ host: SessionView, _ entries: [ExactSceneEntry]) -> UInt64? {
  guard #available(iOS 26.0, *) else { return nil }
  let info = entries.first { $0.presentation == ScenePresentation.inspector.rawValue }
  var mounted: UInt64?
  for nav in host.splitColumnNavs() {
    guard let split = nav.splitViewController as? DetailSplit else { continue }
    // Orders restart in each column and each modal group on a tabbed stack.
    // The selected detail is the last occupied non-placeholder column.
    if let info, let owner = host.splitColumnOwner(nav),
      owner.outlet == info.outlet || info.outlet == 0,
      host.entriesForPop(owner.outlet).map(\.column).max() == owner.column,
      split.showInfo(info)
    {
      mounted = info.visit
    } else {
      split.clear()
    }
    #if BACK_GUARDS
      // The inspector can veto Back without a change to the detail row.
      if let top = nav.topViewController, let node = UInt32(exactly: top.view.tag),
        let detail = host.entryByNode[node]
      {
        host.updateBackGuard(detail)
      }
    #endif
  }
  host.modals.inspectorEdit?.finish()
  return mounted
}

private func refreshInspectorPaint(_: some UIView, _: UINavigationController, _: ExactSceneEntry?) {
}
