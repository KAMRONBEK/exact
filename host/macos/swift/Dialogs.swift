import AppKit

/// Serialize presentations on each window outside CATransaction. A child sheet
/// can present its own dialog while its parent waits for it to close (LLP 1252).
final class MacSheetTransitions {
  typealias Transition = (@escaping () -> Void) -> Void
  private var queues: [ObjectIdentifier: [Transition]] = [:]
  private var onIdle: (() -> Void)?

  // The logical dialog can disappear a turn before AppKit releases its presenter.
  func waitForDismissal(_ resume: @escaping () -> Void) -> Bool {
    guard !queues.isEmpty else { return false }
    onIdle = resume
    return true
  }

  func enqueue(on presenter: NSWindow, _ op: @escaping Transition) {
    let key = ObjectIdentifier(presenter)
    if queues[key] != nil {
      queues[key]?.append(op)
    } else {
      queues[key] = []
      performImmediate(key, op)
    }
  }

  private func performImmediate(_ key: ObjectIdentifier, _ op: @escaping Transition) {
    CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) { [weak self] in
      op {
        guard let self else { return }
        if let next = self.queues[key]?.first {
          self.queues[key]?.removeFirst()
          self.performImmediate(key, next)
          return
        }
        self.queues[key] = nil
        if self.queues.isEmpty, let resume = self.onIdle {
          self.onIdle = nil
          DispatchQueue.main.async { resume() }
        }
      }
    }
    CFRunLoopWakeUp(CFRunLoopGetMain())
  }

  // End the sheet after any dialog it presents has left the screen.
  func end(_ sheet: NSWindow) {
    enqueue(on: sheet) { done in
      sheet.sheetParent?.endSheet(sheet)
      done()
    }
  }
}

struct MacDialogActionSpec: Equatable {
  let node, generation: UInt32
  let title: String
  let style: UInt32
  let preferred: Bool
  var enabled: Bool
}

struct MacDialogSpec {
  let kind, closedBy: UInt32  // 0=alert, 1=sheet, 2=actionSheet, 3=popover
  let title, detents, message: String
  let size: NSSize
  let actions: [MacDialogActionSpec]
  var critical = false

  func makeAlert() -> NSAlert {
    let alert = NSAlert()
    alert.messageText = title.isEmpty ? "Alert" : title
    alert.informativeText = message
    alert.alertStyle = critical ? .critical : .informational
    for action in actions {
      let button = alert.addButton(withTitle: action.title)
      button.isEnabled = action.enabled
      button.hasDestructiveAction = action.style == 2
    }
    if actions.isEmpty {
      alert.addButton(withTitle: "OK")
    } else if kind == 2 {
      // A sheet has no outside to click, so without a cancel it would hold the window.
      let title = Bundle(for: NSAlert.self)
        .localizedString(forKey: "Cancel", value: nil, table: "Common")
      if !actions.contains(where: { $0.style == 1 || $0.title == title }) {
        alert.addButton(withTitle: title).keyEquivalent = "\u{1b}"
      }
    }
    return alert
  }
}

class MacAlertPresentation {
  let target: ExactSceneTarget
  var actions: [MacDialogActionSpec]
  final weak var alert: NSAlert?
  final var window: NSWindow? { alert?.window }
  final var suppression = MacAlertSuppression()
  final var icon = MacAlertIcon()
  init(target: ExactSceneTarget, actions: [MacDialogActionSpec]) {
    (self.target, self.actions) = (target, actions)
  }
  func syncButtons(in snapshot: Snapshot) {
    guard let alert else { return }
    for (index, button) in zip(actions.indices, alert.buttons) {
      let action = actions[index]
      let enabled =
        snapshot.node(action.node).map {
          $0.generation == action.generation && $0.flags & SceneFlag.disabled == 0
            && !snapshot.inert(action.node)
        } == true
      if action.enabled != enabled {
        actions[index].enabled = enabled
        button.isEnabled = enabled
      }
    }
  }
}

extension Snapshot {
  func dialogTarget(_ id: UInt32) -> ExactSceneTarget? {
    node(id).map { .init(revision: header.revision, node: id, generation: $0.generation) }
  }

  func dialogAttributes(_ row: ExactSceneDialog) -> (title: String, detents: String) {
    let text = sideText(row.node, .dialog)
    if row.has_detents != 0 { return (name(row.node), text) }
    return (text.isEmpty ? name(row.node) : text, "")
  }
}

final class MacDialogOpening {
  let node, generation, kind, declaredKind: UInt32
  weak var surface: NSView?
  var hiding = false
  var detach: (() -> Void)?
  var movePopover: ((Snapshot) -> Void)?
  var height: MacSheetHeight = .automatic

  init(node: UInt32, generation: UInt32, kind: UInt32, modal: Bool = false) {
    (self.node, self.generation, declaredKind) = (node, generation, kind)
    self.kind = modal && kind == 3 ? 1 : kind
  }

  func matches(_ snapshot: Snapshot) -> Bool {
    guard snapshot.node(node)?.generation == generation,
      let row: ExactSceneDialog = snapshot.row(node, .dialog)
    else { return false }
    return row.commanded != 0 && row.kind == declaredKind
  }
}

@MainActor func trimMacDialogCaches(_ host: SessionView) {
  (host.dialogHostStorage as? MacDialogHost)?.trimForIdle()
}

final class MacDialogHost {
  weak var host: SessionView?
  let transitions = MacSheetTransitions()
  let background: Bool

  init(background: Bool = ProcessInfo.processInfo.arguments.contains("--exact-background")) {
    self.background = background
  }

  private var openSheets: [UInt32: NSWindow] = [:]
  private(set) var openBackgroundOverlays: [UInt32: NSView] = [:]
  private(set) var openAlerts: [UInt32: MacAlertPresentation] = [:]
  private struct Popover: Equatable {
    let dialog, generation: UInt32, invoker, invokerGeneration: UInt32?
  }
  let nativePopovers = MacPopoverHost()
  var pointedPopover: (root: NSView, screen: NSPoint)?
  private var toggles: [(opening: MacDialogOpening, old: String, new: String)] = []
  private var openPopovers: [UInt32: Popover] = [:], pendingClose: [UInt32: UInt64] = [:]
  private var lastDismissal: (popover: Popover, time: TimeInterval, mouseDown: Int?)?
  private(set) var stack: [MacDialogOpening] = []
  private var requestSeq: UInt64 = 0
  private(set) var presentedCount = 0

  var surfaceCount: Int { openSheets.count + openAlerts.count + openPopovers.count }
  var openDialogCount: Int {
    guard let hint = host?.interest.shown, openPopovers[hint] != nil else { return surfaceCount }
    return surfaceCount - 1
  }
  var openDialogIds: Set<UInt32> {
    surfaceCount == 0 ? [] : Set(openSheets.keys).union(openAlerts.keys).union(openPopovers.keys)
  }
  func isOpenDialog(_ id: UInt32) -> Bool {
    openSheets[id] != nil || openAlerts[id] != nil || openPopovers[id] != nil
  }
  var inputWindow: NSWindow? {
    stack.last { $0.node != host?.interest.shown }.flatMap { window(of: $0.node) }
  }
  private func window(of dialog: UInt32) -> NSWindow? {
    openAlerts[dialog]?.window ?? host?.views[dialog]?.window
  }
  /// A popover leaves the window behind it in use, so that window can have the focus.
  func hearsKeys(_ window: NSWindow) -> Bool {
    for opening in stack.reversed() where opening.node != host?.interest.shown {
      if self.window(of: opening.node) === window { return true }
      if opening.kind != 3 { return false }
    }
    return host?.routeSheets.hearsKeys(window) == true
  }
  var modal: UInt32? { stack.last { $0.kind != 3 }?.node }

  /// The buttons that hear a key, in the order that they hear it: those in the open popovers, then
  /// those in the dialog behind them. The page hears a key only while no dialog is open.
  func keyOwners(_ nodes: [UInt32], in snapshot: Snapshot) -> [UInt32] {
    var (heard, rest): ([UInt32], [UInt32]) = ([], nodes)
    for opening in stack.reversed() {
      func inside(_ id: UInt32) -> Bool {
        sequence(first: id) { UInt32(exactly: snapshot.parent($0)) }.contains(opening.node)
      }
      heard += rest.filter(inside)
      if opening.kind != 3 { return heard }
      rest.removeAll(where: inside)
    }
    return heard + rest
  }

  /// An alert shows native buttons for its actions. A press on one also takes the alert's field
  /// and checkbox, and closes the alert.
  func pressAlertButton(_ id: UInt32) -> Bool {
    for presentation in openAlerts.values {
      if let index = presentation.actions.firstIndex(where: { $0.node == id }),
        let alert = presentation.alert, alert.buttons.indices.contains(index)
      {
        alert.buttons[index].performClick(nil)
        return true
      }
    }
    return false
  }
  func requestCloseTopmost() {
    if let top = stack.last { requestCloseDialog(top.node) }
  }

  func containsDescendant(_ nodeId: UInt32, in snapshot: Snapshot) -> Bool {
    guard openDialogCount > 0 else { return false }
    var at = Int64(nodeId)
    while at >= 0 {
      if isOpenDialog(UInt32(at)) { return true }
      at = snapshot.parent(UInt32(at))
    }
    return false
  }

  /// The button outside every popover that opened the one with this node.
  private func popoverButton(_ id: UInt32, _ snapshot: Snapshot) -> (UInt32, UInt32)? {
    var button: (id: UInt32, generation: UInt32)?
    for popover in stack.reversed().compactMap({ openPopovers[$0.node] }) {
      var at = Int64(button?.id ?? id)
      while at >= 0, UInt32(at) != popover.dialog { at = snapshot.parent(UInt32(at)) }
      if at >= 0, let invoker = popover.invoker, let generation = popover.invokerGeneration {
        button = (invoker, generation)
      }
    }
    return button
  }

  /// AppKit owns placement of presented sheets, popovers and prompt fields.
  func isExternallyHostedDialog(_ dialogId: UInt32) -> Bool {
    openSheets[dialogId] != nil || openPopovers[dialogId] != nil || hostsPrompt(dialogId)
  }

  func applyDialogCommands(_ commands: [MacDialogCommand]) {
    for command in commands {
      guard let host, !host.retired, let snapshot = host.snapshot else { return }
      let id = command.target
      let action = command.action == 6 ? (isOpenDialog(id) ? UInt32(5) : 4) : command.action
      if action == 4 || action == 5 {
        guard openSheets[id] == nil, snapshot.node(id)?.generation == command.generation,
          let row: ExactSceneDialog = snapshot.row(id, .dialog), row.kind == 3, row.commanded != 0
        else { continue }
      }
      let source = action == 4 && command.source != 0 ? command.source : nil
      if let source, snapshot.node(source)?.generation != command.sourceGeneration { continue }
      if action == 4, applyMacSourceRect(command, self, host, snapshot) { continue }
      runCommand(action, id, source, explicit: true)
    }
  }

  func retirePresentations() {
    for opening in stack.reversed() {
      dismissDialog(opening.node, notifyClose: false, retiring: true)
    }
    toggles.removeAll()
    lastDismissal = nil
  }

  @MainActor private func trackPopover(_ page: NSView, _ opening: MacDialogOpening) {
    guard let host, let window = page.window else { return }
    opening.surface = page
    let moves = window.acceptsMouseMovedEvents
    window.acceptsMouseMovedEvents = true
    let area = host.trackPointer(in: page, activity: .activeInActiveApp)
    // A manual popover stays open when the app resigns, and its document window need not be key.
    let resigned = NotificationCenter.default.addObserver(
      forName: NSApplication.didResignActiveNotification, object: nil, queue: nil
    ) { [weak host, weak page] _ in
      MainActor.assumeIsolated {
        guard let page else { return }
        (host?.dialogHostStorage as? MacDialogHost)?.leavePopover(page)
      }
    }
    // AppKit owns the popover window, so it bypasses ExactWindow.makeFirstResponder.
    let focus =
      macFocusPairs
      ? window.observe(\.firstResponder) { [weak host] window, _ in
        MainActor.assumeIsolated { host?.responderChanged(in: window) }
      } : nil
    opening.detach = { [weak self, weak window] in
      focus?.invalidate()
      NotificationCenter.default.removeObserver(resigned)
      page.removeTrackingArea(area)
      window?.acceptsMouseMovedEvents = moves
      self?.leavePopover(page)
    }
  }

  @MainActor private func leavePopover(_ page: NSView) {
    guard pointedPopover?.root === page, let host, !host.retired else { return }
    host.leavePointer()
    host.currentCursor.set()
  }

  @MainActor func pointPopover(_ event: NSEvent) {
    guard let host, !host.retired, !host.routeSheets.transitioning,
      let window = event.window,
      let page = stack.last(where: { $0.kind == 3 && $0.surface?.window === window })?.surface
    else { return }
    if event.type == .mouseExited {
      leavePopover(page)
    } else {
      pointedPopover = (page, window.convertPoint(toScreen: event.locationInWindow))
      host.updatePointerTarget(windowPoint: event.locationInWindow, entry: event, in: page)
    }
  }

  // A native presentation can cover a pressed row without publishing a new scene.
  private func cancelPointer() { MainActor.assumeIsolated { host?.pointerInput.cancel() } }

  private func present(_ opening: MacDialogOpening) {
    cancelPointer()
    presentedCount += 1
    stack.append(opening)
    reportPresentedStack()
  }

  private func reportPresentedStack() {
    stack.removeAll { !isOpenDialog($0.node) }
    host?.keyViewLoopDirty = true
    guard let host, !host.retired, let session = host.session else { return }
    MainActor.assumeIsolated {
      refreshDialogToolbar(host)
      refreshDialogSections(host)
    }
    // A revision that opens or closes a dialog compares its own live regions first.
    DispatchQueue.main.async { [weak host] in
      guard let host else { return }
      host.liveRegions.applied(host)
      host.accessActions.applied(host)
      host.comboboxes.applied(host)
    }
    pendingClose = pendingClose.filter { isOpenDialog($0.key) }
    var presented = stack.map(\.node)
    if let hint = host.interest.shown { presented.removeAll { $0 == hint } }
    if !publishAppDialogStack(host, session, presented) {
      // Retry with the current stack if input filled the worker queue.
      DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(1)) { [weak self] in
        self?.reportPresentedStack()
      }
    }
  }

  // A covering content view extends under the title bar. Native sheets start below it.
  private func availableHeight(in surface: NSView) -> CGFloat {
    guard !background, let window = surface.window else { return surface.bounds.height }
    return min(surface.frame.height, window.contentLayoutRect.height)
  }

  /// Release the old container before the applier configures or reuses its view.
  func syncDialogs(in snapshot: Snapshot, revision: Revision) {
    for opening in stack {
      let id = opening.node
      guard opening.matches(snapshot), let node = snapshot.node(id) else {
        dismissDialog(id, notifyClose: false, retiring: true)
        continue
      }
      if host?.interest.stale(id, snapshot) == true || missingPrompt(id, in: snapshot)
        || openAlerts[id]?.suppression.sync(id, snapshot) == false
      {
        dismissDialog(id, notifyClose: false)
        continue
      }
      if let alert = openAlerts[id] {
        alert.syncButtons(in: snapshot)
        alert.icon.sync(alert.alert, id, snapshot, host)
      }
      if opening.kind == 3 {
        // The scene applier skips externally hosted views.
        nativePopovers.resize(id, to: node.frame.size)
        continue
      }
      guard let sheet = openSheets[id], let surface = opening.surface else { continue }
      if let row = revision.dialogs.first(where: { $0.node == id }) {
        let (title, detents) = snapshot.dialogAttributes(row)
        guard let height = MacSheetHeight(detents) else {
          host?.presentRefusal("Invalid sheet height. Publish the admitted navigationDetent.")
          continue
        }
        if sheet.title != title { sheet.title = title }
        opening.height = height
      }
      if let scrim = openBackgroundOverlays[id], let content = host?.views[id],
        let card = content.superview
      {
        updateMacDialogBackdrop(scrim, snapshot, id, self)
        let height = opening.height.resolve(
          content: CGFloat(node.height), available: availableHeight(in: surface))
        let frame = sheetCardFrame(scrim.bounds, sheetWidth(CGFloat(node.width)), height)
        guard card.frame != frame else { continue }
        card.frame = frame
        content.frame = card.bounds
        card.layer?.shadowPath = sheetShadow(card.bounds)
      } else {
        resizeSheet(sheet, opening, content: node.frame.size)
      }
    }
  }

  func resizeSheet(_ sheet: NSWindow, _ opening: MacDialogOpening, content: CGSize) {
    guard let surface = opening.surface, let pane = sheet.contentView else { return }
    let insets = pane.safeAreaInsets
    let height = opening.height.resolve(
      content: content.height, available: availableHeight(in: surface),
      clearance: max(0, insets.top) + max(0, insets.bottom))
    let width = sheetWidth(content.width) + max(0, insets.left) + max(0, insets.right)
    // AppKit aligns window frames to backing pixels.
    let grid = PixelGrid(scale: sheet.backingScaleFactor)
    let target = NSSize(width: grid.snap(width), height: grid.snap(height))
    if pane.bounds.size != target { sheet.setContentSize(target) }
  }

  /// Return nil for ordinary buttons so only those fall through to a press.
  @MainActor func handleInvokerOrPart(
    _ buttonId: UInt32, _ snapshot: Snapshot, _ mouseValue: String, _ mouse: NSEvent?
  ) -> Bool? {
    rememberPickerMenu(host, buttonId) { popoverButton(buttonId, snapshot) }
    let row: ExactSceneInvocation? = snapshot.row(buttonId, .invocation)
    let inv = row?.command == 0 ? nil : row
    let part: ExactSceneDialogPart? = snapshot.row(buttonId, .dialogpart)
    let partOwner = part?.part == 4 ? part?.owner : nil
    guard partOwner != nil || inv != nil,
      let host, let session = host.session, let target = snapshot.dialogTarget(buttonId)
    else { return nil }

    let opening = partOwner.flatMap { id in stack.first { $0.node == id } }
    let targetGeneration = inv.flatMap { snapshot.node($0.target)?.generation }
    // Native event wire: activate = 0.
    guard host.finishActivation(postAppNativeEvent(session, target, 0, mouseValue, snapshot))
    else { return false }
    if let owner = partOwner {
      let popover =
        (opening?.kind ?? (snapshot.row(owner, .dialog) as ExactSceneDialog?)?.kind) == 3
      if popover && inv?.command == 1 && inv?.target != owner {
        // The popover closes before its button's dialog opens. An `NSMenu` is not on the stack.
        if isOpenDialog(owner) { runCommand(5, owner, buttonId, explicit: false) }
      } else {
        // Taking the action can close and reopen this dialog.
        guard let opening, stack.contains(where: { $0 === opening }) else { return true }
        // Ordinary panel buttons can edit the contents without dismissing them.
        if opening.kind == 0 || opening.kind == 2 {
          runCommand(2, owner, buttonId, explicit: false)
          return true
        }
        if opening.kind == 3 && snapshot.role(owner) == .menu && inv == nil {
          runCommand(5, owner, buttonId, explicit: false)
          return true
        }
      }
    }
    guard let tgt = inv?.target, var cmd = inv?.command, !host.retired, let current = host.snapshot,
      current.node(buttonId)?.generation == target.generation,
      let targetGeneration, current.node(tgt)?.generation == targetGeneration
    else { return true }
    // Resolve toggle-popover against the stack left by the action.
    if handlePageMenu(host, current, buttonId, tgt, cmd) { return true }
    if cmd == 6 {
      // AppKit can dismiss on mouse-down before the button receives the matching mouse-up.
      if let lastDismissal, lastDismissal.popover.dialog == tgt,
        lastDismissal.popover.generation == targetGeneration
      {
        self.lastDismissal = nil
        if let mouse, mouse.type == .leftMouseUp || mouse.type == .leftMouseDown,
          lastDismissal.mouseDown == mouse.eventNumber
        {
          return true
        }
      }
      cmd = isOpenDialog(tgt) ? 5 : 4
    }
    runCommand(cmd, tgt, buttonId, explicit: false)
    return true
  }

  private func runCommand(_ cmd: UInt32, _ id: UInt32, _ source: UInt32?, explicit: Bool) {
    guard let host else { return }
    switch cmd {
    case 2...3 where openPopovers[id] != nil:
      return
    case 5 where openSheets[id] != nil:
      return
    case 1, 4:  // show-modal / show-popover
      finishPendingHide(id)
      showDialog(id, invoker: source, explicit: explicit, modal: cmd == 1)
    case 5 where host.window?.isVisible == false && stack.last?.node == id:
      guard let panel = stack.last, !panel.hiding else { return }
      panel.hiding = true
      afterClipboardWrites(host) { [weak self] in
        guard let self, self.stack.contains(where: { $0 === panel }) else { return }
        self.dismissDialog(id, notifyClose: true)
      }
    case 2, 5:  // close / hide-popover
      dismissDialog(id, notifyClose: true)
    case 3 where !explicit:  // request-close (checks `cancel` / `preventDefault()`)
      requestCloseDialog(id)
    default:
      break
    }
  }

  // A show after a hide replaces the opening even while a copy is pending.
  func finishPendingHide(_ id: UInt32) {
    if stack.contains(where: { $0.node == id && $0.hiding }) {
      dismissDialog(id, notifyClose: true)
    }
  }

  func ownsAlert(_ presentation: MacAlertPresentation) -> Bool {
    openAlerts[presentation.target.node] === presentation
  }

  @MainActor func finishAlert(
    _ presentation: MacAlertPresentation, _ response: NSApplication.ModalResponse
  ) {
    guard ownsAlert(presentation), finishPrompt(presentation) else { return }
    presentation.alert = nil
    let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    let id = presentation.target.node
    if let host, presentation.suppression.commit(host), presentation.actions.indices.contains(index)
    {
      let action = presentation.actions[index]
      _ = host.performAccessiblePress(action.node) {
        action.enabled && self.ownsAlert(presentation)
          && host.snapshot.flatMap { snapshotDialogSpec($0, id) }?.actions.contains(action) == true
      }
    } else if index > 0, index == presentation.actions.count {
      requestCloseDialog(id)  // The host's own Cancel.
    }
    // AppKit already closed the sheet even if its action became unavailable.
    if ownsAlert(presentation) { dismissDialog(id, notifyClose: true) }
  }

  func showDialog(
    _ dialogId: UInt32, invoker: UInt32?, explicit: Bool = false, modal: Bool = false,
    at fixed: MacPopoverHost.Anchor? = nil
  ) {
    guard let host, !host.retired, !isOpenDialog(dialogId), let snapshot = host.snapshot,
      let spec = snapshotDialogSpec(snapshot, dialogId),
      spec.kind != 3 || macDialogCanOpen(snapshot, dialogId, modal),
      let dTarget = snapshot.dialogTarget(dialogId)
    else { return }
    defer { MainActor.assumeIsolated { showMacUniform(host) } }

    let parent = stack.last { openSheets[$0.node] != nil }
    let sheet = background ? nil : parent.flatMap { openSheets[$0.node] }
    let presenter = sheet ?? host.routeSheets.front ?? host.window
    let opening = MacDialogOpening(
      node: dialogId, generation: dTarget.generation, kind: spec.kind, modal: modal)
    if spec.kind == 0 || spec.kind == 2 {
      let presentation =
        promptPresentation(spec, dTarget, in: snapshot, visible: !background && presenter != nil)
        ?? MacAlertPresentation(target: dTarget, actions: spec.actions)
      openAlerts[dialogId] = presentation
      present(opening)
      // Background probes keep the logical alert open without a modal window.
      guard !background, let window = presenter else { return }
      let alert = spec.makeAlert()
      presentation.suppression.mount(alert, dialogId, snapshot)
      presentation.icon.sync(alert, dialogId, snapshot, host)
      mountPrompt(alert, opening, host)
      applyAlertQuitPolicy(alert, snapshot, dialogId)
      presentation.alert = alert
      _ = MacPresentedKeys(host, alert.window)
      transitions.enqueue(on: window) { [weak self, weak window] done in
        guard let self, let window, self.ownsAlert(presentation) else { return done() }
        alert.beginSheetModal(for: window) { response in
          MainActor.assumeIsolated { self.finishAlert(presentation, response) }
          done()
        }
        presentation.installKeys(on: alert)
        if let cancel = presentation.actions.firstIndex(where: { $0.style == 1 }) {
          installAlertEscape(alert, cancel)
        }
      }
      return
    }

    func focusInitialField() {
      // An offscreen popover can accept focus without a field delegate callback.
      host.applyMacAutofocus(
        snapshot.subtree([dialogId]), in: snapshot, notifyEngine: opening.kind == 3)
    }

    // A picture of a hidden window shows the page, which is not the whole window beside a sidebar.
    let onPage = background && presenter === host.window
    let surface = onPage ? host : presenter?.contentView ?? host
    if opening.kind == 3 {
      guard let content = host.views[dialogId] else { return }
      let popover = Popover(
        dialog: dialogId, generation: dTarget.generation, invoker: invoker,
        invokerGeneration: invoker.flatMap { snapshot.node($0)?.generation })
      // A transient dismissal can pass the click on to the same invoker.
      // Decline that reopen before exposing the content or publishing the stack.
      if !explicit, invoker != nil, let lastDismissal, popover == lastDismissal.popover,
        ProcessInfo.processInfo.systemUptime - lastDismissal.time < 0.25
      {
        return
      }
      var anchor: MacPopoverHost.Anchor = (surface, surface.bounds)
      // A button of the page's header shows as an item in the title bar.
      let item =
        fixed == nil && macosHasNavChrome
        ? macToolbarAnchor(presenter?.toolbar, invoker, requireEnabled: explicit) : nil
      if let fixed {
        anchor = fixed
      } else if let item, let presenter {
        guard !explicit || item.isEnabled else { return }
        // The corner of the page under the title bar, at the side of the button.
        let page = surface.convert(presenter.contentLayoutRect, from: nil)
        let left = item.isNavigational != (NSApp.userInterfaceLayoutDirection == .rightToLeft)
        anchor.rect = NSRect(
          x: left ? page.minX : page.maxX - 1, y: surface.isFlipped ? page.minY : page.maxY - 1,
          width: 1, height: 1)
      } else if let id = invoker {
        let status = background && !explicit ? nil : macStatusButton(host, id)
        if let view = status ?? host.views[id] {
          anchor = (view, view.bounds)
        } else {
          guard let node = snapshot.node(id), host.macTier(snapshot, node) == .nothing else {
            return
          }
          let placement = host.placement(id, in: snapshot)
          anchor = (placement.parent, placement.frame)
        }
        let visible = anchor.view.window != nil && !anchor.view.isHiddenOrHasHiddenAncestor
        guard !explicit || (visible && !anchor.rect.isEmpty && !snapshot.inert(id)) else { return }
      }
      let start = anchor
      let named = fixed == nil && macStandsAtBox(host, dialogId, snapshot, &anchor)
      let placer = named ? dialogId : invoker
      lastDismissal = nil
      openPopovers[dialogId] = popover
      host.prepareDialogGlass(dialogId)
      content.isHidden = false
      if background {
        let w = max(180, spec.size.width > 0 ? spec.size.width : 280)
        let h = max(80, spec.size.height > 0 ? spec.size.height : 180)
        let anchorRect =
          placer == nil
          ? NSRect(origin: sheetCardFrame(surface.bounds, w, h).origin, size: .zero)
          : anchor.view.convert(anchor.rect, to: surface)
        let point = macPopoverOrigin(
          snapshot, dialogId, placer, surface, rect: anchorRect, w, h)
        let x = floor(max(8, min(surface.bounds.width - w - 8, point.x)))
        let y = floor(max(8, min(surface.bounds.height - h - 8, point.y)))
        let frame = NSRect(x: x, y: y, width: w, height: h)
        let overlay = backgroundCard(content, cardFrame: frame, popoverOn: surface)
        surface.addSubview(overlay)
        openBackgroundOverlays[dialogId] = overlay
      } else {
        content.setFrameSize(spec.size)
        let page = macPopoverContent(host, content, anchor.view)
        if !explicit { activateClipboardPopover(host, anchor.view) }
        let shown = nativePopovers.show(
          dialogId, host: host, content: page, anchor: anchor, item: named ? nil : item,
          edge: macPopoverEdge(snapshot, dialogId, placer, anchor.view) ?? .maxY,
          transient: spec.closedBy == 2
        ) {
          [weak self] id, mouseDown in
          self?.popoverClosedByPlatform(id, mouseDown: mouseDown)
        }
        guard shown else { return dismissDialog(dialogId, notifyClose: false) }
        MainActor.assumeIsolated { trackPopover(page, opening) }
      }
      if named {
        opening.movePopover = macNamedMovement(
          host, snapshot, dialogId, invoker, item == nil ? nil : start, anchor,
          openBackgroundOverlays[dialogId], nativePopovers.panel(dialogId))
      } else if let invoker, item == nil, fixed == nil {
        opening.movePopover = macPopoverMovement(
          host, snapshot, dialogId, invoker, anchor, openBackgroundOverlays[dialogId],
          nativePopovers.panel(dialogId))
      }
      host.resnapDescendants(dialogId, in: snapshot)
      present(opening)
      notifyToggle(opening, open: true)
      if host.interest.shown != dialogId { focusInitialField() }
      return
    }

    guard let parentWin = presenter, let content = host.views[dialogId] else { return }
    let w = sheetWidth(spec.size.width)
    guard let height = MacSheetHeight(spec.detents) else {
      host.presentRefusal("Invalid sheet height. Publish the admitted navigationDetent.")
      return
    }
    // A preview draws every scrim over the document, but a nested sheet
    // takes its height from the parent card just as it does in a window.
    let sizingSurface = (background ? parent.flatMap { host.views[$0.node] } : nil) ?? surface
    (opening.surface, opening.height) = (sizingSurface, height)
    let h = height.resolve(content: spec.size.height, available: availableHeight(in: sizingSurface))
    let frame = NSRect(x: 0, y: 0, width: w, height: h)
    let sheetWin: NSWindow
    if let panel = macGlassPanel(self, dialogId, snapshot, frame) {
      sheetWin = panel
    } else {
      sheetWin = macDialogWindow(host, frame, background)
      (sheetWin.isOpaque, sheetWin.backgroundColor) = (true, NSColor.windowBackgroundColor)
    }
    (sheetWin.isReleasedWhenClosed, sheetWin.title) = (false, spec.title)
    sheetWin.appearance = parentWin.appearance ?? host.appearance ?? parentWin.effectiveAppearance
    openSheets[dialogId] = sheetWin
    if spec.kind == 3 { updateModalPanel(host, snapshot, dialogId, true) }
    host.prepareDialogGlass(dialogId)
    present(opening)
    if background && !(sheetWin is NSPanel) {
      // In a capture, draw the shadow outside the clipped card.
      let scrim = NSView(frame: surface.bounds)
      (scrim.wantsLayer, scrim.autoresizingMask) = (true, [.width, .height])
      scrim.layer?.backgroundColor = NSColor(white: 0, alpha: 0.36).cgColor
      scrim.layer?.zPosition = 9_999
      scrim.addSubview(backgroundCard(content, cardFrame: sheetCardFrame(surface.bounds, w, h)))
      updateMacDialogBackdrop(scrim, snapshot, dialogId, self)
      surface.addSubview(scrim)
      openBackgroundOverlays[dialogId] = scrim
      return focusInitialField()
    }
    // Keep the scene's flipped coordinates and layer backing when AppKit installs the sheet.
    let container = MainActor.assumeIsolated { dialogPane(host, opening, frame) }
    (container.wantsLayer, container.autoresizingMask) = (true, [.width, .height])
    content.removeFromSuperview()
    (content.isHidden, content.frame, content.autoresizingMask) = (false, frame, [.width, .height])
    container.addSubview(content)
    sheetWin.contentView = container
    _ = MacPresentedKeys(host, sheetWin)
    if !background { host.interest.track(host, container) }
    host.resnapDescendants(dialogId, in: snapshot)
    refreshSheetSubtreeDisplay(content)
    focusInitialField()
    if background { return }
    transitions.enqueue(on: parentWin) {
      [weak self, weak parentWin, weak sheetWin, weak content] done in
      guard let self, let parentWin, let sheetWin, self.openSheets[dialogId] === sheetWin else {
        return done()
      }
      parentWin.beginSheet(sheetWin) { _ in
        // An immediate reopen can have a new sheet for the same scene id.
        if self.openSheets[dialogId] === sheetWin {
          self.dismissDialog(dialogId, notifyClose: true)
        }
        done()
      }
      sheetWin.contentView?.needsLayout = true
      if let content { refreshSheetSubtreeDisplay(content) }
    }
  }

  func retargetPopover(_ command: MacDialogCommand) {
    openPopovers[command.target] = Popover(
      dialog: command.target, generation: command.generation, invoker: command.source,
      invokerGeneration: command.sourceGeneration)
  }

  // AppKit also starts tracking when the app presents its own popover on the button.
  func statusPopover(_ id: UInt32, from invoker: Int) -> MacDialogOpening? {
    guard openPopovers[id]?.invoker == UInt32(exactly: invoker) else { return nil }
    return stack.last { $0.node == id && !$0.hiding }
  }

  func allowStatusReopen(_ id: UInt32) {
    // Waive the delay but keep the click for a status button that toggles the panel.
    if lastDismissal?.popover.dialog == id { lastDismissal?.time = -.infinity }
  }

  func popoverClosedByPlatform(_ dialogId: UInt32, mouseDown: Int? = nil) {
    guard let popover = openPopovers[dialogId] else { return }
    lastDismissal = (popover, ProcessInfo.processInfo.systemUptime, mouseDown)
    dismissDialog(dialogId, notifyClose: true)
  }

  /// True when the host posted the request to an open dialog, even if its `cancel` handler then
  /// keeps the dialog open.
  @discardableResult
  func requestCloseDialog(_ dialogId: UInt32) -> Bool {
    guard let host, let session = host.session, let snapshot = host.snapshot,
      let target = snapshot.dialogTarget(dialogId), isOpenDialog(dialogId)
    else { return false }
    if let spec = snapshotDialogSpec(snapshot, dialogId), spec.closedBy == 0 { return false }
    if openPopovers[dialogId] != nil {
      dismissDialog(dialogId, notifyClose: false)
      return true
    }
    requestSeq += 1
    let reqId = requestSeq
    // Native event wire: request-close = 2.
    guard postAppNativeEventWithRequest(session, target, 2, reqId, "", snapshot) else {
      if !macCoreOffMain { host.take() }
      return false
    }
    pendingClose[dialogId] = reqId
    host.take()
    if let allowed = queryAppNativeDecisionAllowed(session, reqId, dialogId) {
      resolveClose(dialogId, request: reqId, generation: target.generation, allowed: allowed)
    }
    return true
  }

  func resolveClose(_ id: UInt32, request: UInt64, generation: UInt32, allowed: Bool) {
    guard pendingClose[id] == request else { return }
    pendingClose.removeValue(forKey: id)
    if allowed, host?.snapshot?.node(id)?.generation == generation, isOpenDialog(id) {
      dismissDialog(id, notifyClose: true)
    }
  }

  func dismissDialog(_ dialogId: UInt32, notifyClose: Bool, retiring: Bool = false) {
    if let index = stack.lastIndex(where: { $0.node == dialogId }) {
      if stack[index].kind == 1 {
        for child in stack[(index + 1)...].reversed() {
          dismissDialog(child.node, notifyClose: false)
        }
      } else if stack[index].kind == 3, !retiring {
        notifyToggle(stack[index], open: false)
      }
    }
    let alert = openAlerts.removeValue(forKey: dialogId)
    let sheetWin = openSheets.removeValue(forKey: dialogId)
    let popover = openPopovers.removeValue(forKey: dialogId)
    host?.interest.closed(dialogId)
    if stack.last?.node == dialogId { cancelPointer() }
    guard alert != nil || sheetWin != nil || popover != nil else { return }
    let opening = stack.first { $0.node == dialogId }
    opening?.movePopover = nil
    opening?.detach?()
    sheetWin?.makeFirstResponder(nil)
    if sheetWin != nil, !background, let host {
      host.interest.track(
        host, stack.last { openSheets[$0.node] != nil }.flatMap { openSheets[$0.node]?.contentView }
      )
    }
    if !background, let window = alert?.window ?? sheetWin { transitions.end(window) }
    if popover != nil { nativePopovers.close(dialogId) }
    if retiring {
      // The new scene decides visibility and placement, even for a former alert.
      host?.views[dialogId]?.isHidden = false
    } else if alert == nil, let host, let content = host.views[dialogId] {
      content.removeFromSuperview()
      content.isHidden = true
      if host.snapshot?.role(dialogId) != .menu {
        let parent = host.snapshot.map { host.placement(dialogId, in: $0).parent } ?? host
        parent.addSubview(content)
      }
      if let scene = host.snapshot { host.resnapDescendants(dialogId, in: scene) }
    }
    openBackgroundOverlays.removeValue(forKey: dialogId)?.removeFromSuperview()
    if sheetWin != nil, opening?.declaredKind == 3, let host, let snapshot = host.snapshot {
      updateModalPanel(host, snapshot, dialogId, false)
    }
    reportPresentedStack()
    if notifyClose && popover == nil { notify(dialogId, .close, "") }
  }

  // A single turn can close and reopen the same mount. Preserve its first
  // old state and final new state, including a round trip (LLP 1021).
  func notifyToggle(_ opening: MacDialogOpening, open: Bool) {
    guard macosHasToggleEvents else { return }
    let next = open ? "open" : "closed"
    if toggles.isEmpty {
      DispatchQueue.main.async { [weak self] in self?.deliverToggles() }
    } else if let i = toggles.firstIndex(where: {
      $0.opening.node == opening.node && $0.opening.generation == opening.generation
    }) {
      toggles[i].new = next
      return
    }
    toggles.append((opening, open ? "closed" : "open", next))
  }

  private func deliverToggles() {
    let batch = toggles
    toggles.removeAll()
    for (opening, old, new) in batch where host?.snapshot.map(opening.matches) == true {
      notify(opening.node, .toggle, "\(old),\(new)")
    }
  }

  private func notify(_ id: UInt32, _ event: SceneNativeEvent, _ value: String) {
    guard let host, !host.retired, let session = host.session, let snapshot = host.snapshot,
      let target = snapshot.dialogTarget(id)
    else { return }
    _ = postAppNativeEvent(session, target, event.rawValue, value, snapshot)
    if !macCoreOffMain { host.take() }
  }

  @MainActor func trimForIdle() {
    compactMacDict(&openSheets, floor: 16)
    compactMacDict(&openBackgroundOverlays, floor: 16)
    compactMacDict(&openAlerts, floor: 16)
    compactMacDict(&openPopovers, floor: 16)
    compactMacDict(&pendingClose, floor: 16)
    compactMacArray(&stack, floor: 16)
    compactMacArray(&toggles, floor: 16)
  }
}

private func dialogPane<T: NSView>(_ host: T, _ opening: MacDialogOpening, _ frame: NSRect)
  -> NSView
{ MacSheetContainerView(frame: frame) }
final class MacSheetContainerView: NSView { override var isFlipped: Bool { true } }
private func sheetWidth(_ content: CGFloat) -> CGFloat { max(240, content > 0 ? content : 360) }
private func sheetCardFrame(_ bounds: NSRect, _ width: CGFloat, _ height: CGFloat) -> NSRect {
  NSRect(
    x: floor(max(0, (bounds.width - width) * 0.5)),
    y: floor(max(0, (bounds.height - height) * 0.5)), width: width, height: height)
}
private func sheetShadow(_ bounds: NSRect, radius: CGFloat = 12) -> CGPath {
  CGPath(roundedRect: bounds, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

private func backgroundCard(_ content: NSView, cardFrame: NSRect, popoverOn surface: NSView? = nil)
  -> NSView
{
  let shadowHost = NSView(frame: cardFrame)
  let popover = surface != nil
  let radius: CGFloat = popover ? 10 : 12
  shadowHost.wantsLayer = true
  if let layer = shadowHost.layer {
    if popover { layer.zPosition = 9_998 }
    // A window of its own would paint this behind the content. A closed menu is in no window and
    // has no appearance of the page yet.
    let shown = content.window == nil ? surface ?? content : content
    shown.effectiveAppearance.performAsCurrentDrawingAppearance {
      layer.backgroundColor = NSColor.windowBackgroundColor.cgColor
    }
    layer.cornerRadius = radius
    (layer.shadowColor, layer.shadowOpacity) = (NSColor.black.cgColor, popover ? 0.22 : 0.28)
    (layer.shadowRadius, layer.shadowOffset) = (
      popover ? 12 : 18, CGSize(width: 0, height: popover ? -4 : -8)
    )
    layer.shadowPath = sheetShadow(shadowHost.bounds, radius: radius)
  }
  content.removeFromSuperview()
  (content.isHidden, content.frame) = (false, shadowHost.bounds)
  content.layer?.cornerRadius = max(content.layer?.cornerRadius ?? 0, radius)
  content.layer?.cornerCurve = .continuous
  content.layer?.masksToBounds = true
  shadowHost.addSubview(content)
  return shadowHost
}

private func refreshSheetSubtreeDisplay(_ view: NSView) {
  (view.needsLayout, view.needsDisplay) = (true, true)
  if view is SceneBoxView || view is SceneTextView { view.updateLayer() }
  view.subviews.forEach(refreshSheetSubtreeDisplay)
}

func installAlertEscape(_ alert: NSAlert, _ cancel: Int) {
  // NSAlert assigns Escape by localized title when the sheet opens.
  for button in alert.buttons where button.keyEquivalent == "\u{1b}" {
    button.keyEquivalent = ""
  }
  let button = alert.buttons[cancel]
  if alert.buttons.count == 1 { button.keyEquivalent = "\r" }
  if button.keyEquivalent == "\r" {
    let escape = AlertEscape()
    escape.button = button
    alert.window.contentView?.addSubview(escape)
  } else {
    button.keyEquivalent = "\u{1b}"
  }
}

// A button has one key equivalent. Keep Escape local to the sheet when Return
// already belongs to its cancel button.
private final class AlertEscape: NSView {
  weak var button: NSButton?

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    guard event.keyCode == 53,
      event.modifierFlags.intersection([.command, .shift, .option, .control]).isEmpty,
      (window?.firstResponder as? NSTextView)?.hasMarkedText() != true,
      let button, button.isEnabled
    else { return false }
    button.performClick(nil)
    return true
  }
}

@inline(__always) private func refreshDialogSections<T>(_: T) {}
@inline(__always) private func refreshDialogToolbar<T>(_: T) {}
