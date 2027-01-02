import AppKit
import Foundation

extension SessionView {
  func sequentialKeyView(_ id: UInt32, kind: UInt32) -> NSView? {
    guard let view = workspaceKeyView(self, id) ?? macTabKeyView(views[id]) ?? views[id]
    else { return nil }
    return isFormControlSceneKind(kind)
      ? macFocusTargetView(view)
      : macVideoKeyView(view) ?? macNativeKeyView(view) ?? macListKeyView(view) ?? view
  }

  func keyView(_ id: UInt32, in snapshot: Snapshot, owner: NSWindow) -> NSView? {
    guard let node = snapshot.node(id), node.flags & SceneFlag.disabled == 0,
      !sidebarLists.holds(id), let view = sequentialKeyView(id, kind: node.kind),
      view.acceptsFirstResponder,
      view.window === owner, !view.isHiddenOrHasHiddenAncestor,
      node.width > 0 && node.height > 0 || (view as? SceneLinkTextView)?.inlineBox != nil
    else { return nil }
    return view
  }

  // AppKit inserts toolbar buttons around the content under Keyboard Navigation.
  // Keep both ends of the active document or sheet in its own tab order.
  func traverseContent(from view: NSView, forward: Bool) -> Bool {
    rebuildKeyViewLoopIfNeeded()
    guard let owner = macInputWindow(self) else { return false }
    func select(_ target: NSView) -> Bool {
      guard owner.makeFirstResponder(target) else { return false }
      macKeyboardLook(self, target)
      return true
    }
    let end = lastContentStop.map(macModuleExit)
    let first = forward ? firstContentStop : end
    let last = forward ? end : firstContentStop
    let wrap = view === self || view === routeSheets.front?.contentView || view === last
    let stop = view is SceneControlView || isMacRouteDivider(view) || macListKeyView(view) != nil
    if wrap || (stop && view.nextKeyView != nil) {
      let neighbor = forward ? view.nextKeyView : view.previousKeyView
      guard let target = wrap ? first : neighbor, target.window === owner, target.canBecomeKeyView
      else { return false }
      return select(target)
    }
    // A selection and an explicitly focused negative rank are outside the cycle.
    guard let snapshot else { return false }
    let id: UInt32
    if let box = selectionTabOrigin(view), let node = views.first(where: { $0.value === box }) {
      id = node.key
    } else if let node = macNativeTabOrigin(self, snapshot, view, forward: forward)
      ?? macListTabOrigin(view)
    {
      id = node
    } else {
      guard macHasTabRanks, let active = activeFocusedMacNodeId(),
        (macTabRank(snapshot, active) ?? 0) < 0,
        view === owner.firstResponder
          || view === keyView(active, in: snapshot, owner: owner)
      else { return false }
      id = active
    }
    guard let target = contentStop(beside: id, in: snapshot, owner, forward: forward)
    else { return false }
    return select(target)
  }

  /// The next stop in reading order from a node that is outside the cycle.
  func contentStop(beside id: UInt32, in snapshot: Snapshot, _ owner: NSWindow, forward: Bool)
    -> NSView?
  {
    let order = snapshot.order
    guard let current = order.firstIndex(of: id) else { return nil }
    for step in 1..<order.count {
      let other = order[(current + (forward ? step : order.count - step)) % order.count]
      guard let target = keyView(other, in: snapshot, owner: owner),
        (keyGroups.rank(other, snapshot) ?? macTabRank(snapshot, other) ?? 0) >= 0,
        target.canBecomeKeyView
      else { continue }
      return forward ? target : macModuleExit(target)
    }
    return nil
  }

  // Only sequential traversal rebuilds the key loop. Ordinary keys never walk it.
  func rebuildKeyViewLoopIfNeeded() {
    mountMacStops(self)
    guard let snapshot, let owner = macInputWindow(self) else { return }
    func target(_ id: UInt32) -> NSView? { keyView(id, in: snapshot, owner: owner) }
    guard keyViewLoopDirty || nativeKeyViews.changed(target) || keyGroups.moved(self, snapshot)
    else { return }
    keyGroups.read(self, snapshot, target)
    nativeKeyViews.reset()
    keyViewLoopDirty = false
    keyLoopRebuildCount += 1
    var focusables: [NSView] = []
    var ranked: [(rank: Int64, view: NSView)] = []
    // The scene's reading order already excludes inert and covered subtrees.
    for id in snapshot.order {
      let candidate = target(id)
      nativeKeyViews.record(id, in: self, target: candidate)
      appendAtoms(views[id], &focusables)
      guard let view = candidate else { continue }
      let rank = keyGroups.rank(id, snapshot) ?? macTabRank(snapshot, id) ?? 0
      if rank > 0 {
        ranked.append((rank, view))
      } else if rank == 0 {
        focusables.append(view)
      } else {
        macModuleExit(view).nextKeyView = nil
      }
    }
    if !ranked.isEmpty {
      // Stable sorting keeps document order for equal ranks.
      ranked.sort { $0.rank < $1.rank }
      focusables.insert(contentsOf: ranked.map(\.view), at: 0)
    }
    routeDividers.appendStops(to: &focusables, in: owner)
    appendMacSidebar(self, &focusables, in: owner)
    firstContentStop = focusables.first
    lastContentStop = focusables.last
    let root = owner === window ? self : owner.contentView
    root?.nextKeyView = firstContentStop
    for (index, view) in focusables.enumerated() {
      linkMacKeyView(view, to: focusables[(index + 1) % focusables.count])
    }
    nativeKeyViews.recordLinks()
    restoreRootResponder()
  }

  // A window can remain its own responder at launch or after an editor is removed.
  // AppKit does not forward those keys to its content view.
  func restoreRootResponder() {
    guard let window, !retired, window.firstResponder === window, macInputWindow(self) === window
    else { return }
    window.makeFirstResponder(self)
  }

  func noteFieldBlur(_ nodeId: UInt32) {
    guard fieldFocus?.node == nodeId, fieldFocus?.ending == false else { return }
    fieldFocus?.ending = true
    // AppKit can end editing inside a responder change. A subsequent input
    // flushes this first. Without another input, blur still needs a turn.
    DispatchQueue.main.async { [weak self] in self?.flushPendingFocusOut() }
  }

  // Send any pending focus loss before the next key, pointer, IME or menu event. `next` is the
  // element that takes the focus, if AppKit already says so. Returns the element that lost it.
  @discardableResult func flushPendingFocusOut(to next: UInt32? = nil) -> String {
    guard let pending = fieldFocus, pending.ending else { return "" }
    guard snapshot?.node(pending.node)?.generation == pending.generation else {
      fieldFocus = nil
      return ""
    }
    deliverMacNodeFocus(pending.node, focused: false, other: focusWire(next))
    return macFocusPairs ? "\(pending.node) \(pending.generation)" : ""
  }

  /// An element as the engine reads the other one of a focus event: its node and generation.
  func focusWire(_ id: UInt32?) -> String {
    guard macFocusPairs, let id, let node = snapshot?.node(id) else { return "" }
    return "\(id) \(node.generation)"
  }

  // One viewport hit serves both hover and the cursor (LLP 1252 D3).
  func updatePointerTarget(
    windowPoint: NSPoint, motion: NSEvent? = nil, entry: NSEvent? = nil, resting: Bool = false,
    in pane: NSView? = nil
  ) {
    if pane == nil { clearAppPointedPopover(self) }
    var hit = contentHit(at: windowPoint, in: pane)
    // A list moving under a resting pointer hands hover to its row once it settles.
    if resting, appDefersRestingPointer(hit) { return }
    // A paragraph that only passes under the pointer needs no view.
    if hit != nil, motion != nil || !appDefersRestingPointer(hit),
      mountMacLinks(self, at: windowPoint, in: (pane ?? pointerRoot).window)
    {
      hit = contentHit(at: windowPoint, in: pane)
    }
    if let motion { pointerInput.moved(self, motion, hit) }
    interest.update(self, hit, keyboard: false)
    updateHover(hit, windowPoint, motion ?? entry)
    let handle = blockHover.move(hit, windowPoint)
    if let cursor = handle ?? pointerInput.cursor(hit) ?? macRouteDividerCursor(hit) {
      currentCursor = cursor
    } else if hit == nil {
      // Leave the cursor of a toolbar or another window alone.
      currentCursor = .arrow
      return
    } else if hit is NSTextField || hit is NSTextView || macShowsBeam(hit) {
      currentCursor = .iBeam
    } else if let box = hit as? SceneBoxView,
      sequence(first: box, next: \.enclosingBox).first(where: \.isPressable)?.isDisabled == false
    {
      currentCursor = .pointingHand
    } else {
      currentCursor = .arrow
    }
    if NSCursor.current !== currentCursor { currentCursor.set() }
  }

  func refreshPointerTarget() {
    guard !routeSheets.transitioning, !restingCursor.rests else { return }
    if let (page, screen) = appPointedPopover(self), let window = page.window {
      updatePointerTarget(
        windowPoint: window.convertPoint(fromScreen: screen), resting: true, in: page)
      return
    }
    guard let key = pointerRoot.window, key.isKeyWindow else { return }
    updatePointerTarget(windowPoint: key.mouseLocationOutsideOfEventStream, resting: true)
  }

  private func tracksPointer(_ event: NSEvent) -> Bool {
    if let sheet = interest.sheet?.window ?? routeSheets.front {
      return (event.window == nil || event.window === sheet)
        && macInputWindow(self) === sheet && !routeSheets.transitioning
    }
    return isWindowKey && (event.window == nil || event.window === window)
  }

  func routePointer(_ event: NSEvent, from sender: NSWindow) -> Bool {
    if appControlClick(self, event, sender), contextClick(event) { return true }
    let handled = pointerInput.route(self, event, from: sender)
    // Pointer down can present a sheet before the hover hit.
    if macosHasHover,
      event.type == .leftMouseDown
        || (macHoverPointer
          && (event.type == .leftMouseDragged || event.type == .rightMouseDragged
            || event.type == .otherMouseDragged)),
      event.belongs(to: sender),
      activePointerRoot(in: sender) != nil, tracksPointer(event)
    {
      clearAppPointedPopover(self)
      updateHover(contentHit(at: event.locationInWindow), event.locationInWindow, event)
    }
    return handled
  }

  override func mouseEntered(with event: NSEvent) {
    guard tracksPointer(event) else { return pointAppPopover(self, event) }
    guard appPointedPopover(self) != nil else { return }
    updatePointerTarget(windowPoint: event.locationInWindow, entry: event)
    currentCursor.set()
  }

  override func mouseMoved(with event: NSEvent) {
    restingCursor.wake()
    guard tracksPointer(event) else { return pointAppPopover(self, event) }
    updatePointerTarget(windowPoint: event.locationInWindow, motion: event)
  }

  func leavePointer(_ event: NSEvent? = nil) {
    restingCursor.wake()
    pointerInput.leaveHover()
    clearAppPointedPopover(self)
    interest.update(self, nil, keyboard: false)
    updateHover(nil, event?.locationInWindow ?? .zero, event)
    blockHover.move(nil)
    currentCursor = pointerInput.cursor(nil) ?? .arrow
  }

  override func mouseExited(with event: NSEvent) {
    restingCursor.wake()
    guard tracksPointer(event) else { return pointAppPopover(self, event) }
    guard appPointedPopover(self) == nil else { return }
    leavePointer(event)
    currentCursor.set()
  }

  override func cursorUpdate(with event: NSEvent) {
    guard tracksPointer(event) else { return pointAppPopover(self, event) }
    updatePointerTarget(windowPoint: event.locationInWindow, entry: event)
    if let window = pointerRoot.window, event.belongs(to: window),
      appDefersRestingPointer(contentHit(at: event.locationInWindow))
    {
      restingCursor.rest(in: window)
    }
  }

  override func rightMouseDown(with event: NSEvent) {
    if !contextClick(event) { super.rightMouseDown(with: event) }
  }

  private func contextClick(_ event: NSEvent) -> Bool {
    flushPendingFocusOut()
    let point = event.locationInWindow
    var view = appContextHit(self, point)
    while let hit = view {
      if let id = (hit as? SceneBoxView)?.nodeId ?? macFieldNodeId(hit)
        ?? macFormControlNodeId(hit) ?? appContextText(self, hit)
      {
        if triggerContextMenu(for: id, at: convert(point, from: nil), event) { return true }
        break
      }
      view = hit.superview
    }
    return showAppLinkMenu(self, event)
  }

  @discardableResult
  func triggerContextMenu(
    for nodeId: UInt32, at localPoint: NSPoint, _ event: NSEvent? = nil
  ) -> Bool {
    requestAppContextMenu(self, nodeId, localPoint, event)
  }

  func cancelQueuedKeys() {
    shortcutInput.cancel()
    heldKeys.queueMoved(self)
  }

  override func keyDown(with event: NSEvent) {
    if dispatchMacKeyEvent(event) || openPageMenuOnDown(self, event) { return }
    super.keyDown(with: event)
  }

  override func keyUp(with event: NSEvent) {
    if forwardMacWorldKey(self, event: event, down: false) { return }
    super.keyUp(with: event)
  }

  func keyListener(
    _ id: UInt32, in snapshot: Snapshot, modalOpen: Bool, flags: UInt32 = SceneFlag.fieldKey
  ) -> ExactSceneNode? {
    guard let node = snapshot.node(id),
      node.flags & flags != 0, node.flags & SceneFlag.disabled == 0,
      !snapshot.inert(id), !modalOpen || isInsideOpenAppDialog(self, id, snapshot)
    else { return nil }
    return node
  }

  var macKeyNode: UInt32? {
    macListKeyNode(macInputWindow(self)?.firstResponder) ?? activeFocusedMacNodeId()
  }

  var macKeyFocus: MacKeyFocus { MacKeyFocus(id: macKeyTarget ? macKeyNode : nil) }

  /// The listener for a key, and whether the press goes to the scene. An element that hears only
  /// the release leaves the press to the elements around it.
  func keyListener(
    in snapshot: Snapshot, modalOpen: Bool
  ) -> (node: ExactSceneNode, hearsPress: Bool)? {
    guard !keyListeners.order.isEmpty else { return nil }
    func eligible(_ id: UInt32) -> ExactSceneNode? {
      keyListener(id, in: snapshot, modalOpen: modalOpen, flags: macKeyFlags)
    }
    // Native superviews skip unpainted groups. Resolve focus once, then follow the scene.
    var current = macKeyNode
    var first: ExactSceneNode?
    while let id = current {
      if let listener = eligible(id) {
        first = first ?? listener
        if !macHearsOnlyRelease(listener.flags) { return (first!, true) }
      }
      current = UInt32(exactly: snapshot.parent(id))
    }
    if let first { return (first, false) }
    for id in keyListeners.order {
      guard let listener = eligible(id), listener.kind != SceneKind.field.rawValue else { continue }
      if !macHearsOnlyRelease(listener.flags) { return (listener, true) }
      first = first ?? listener
    }
    return first.map { ($0, false) }
  }

  @discardableResult
  func dispatchMacKeyEvent(
    _ event: NSEvent, toWorld: Bool = true, defaultOf: NSResponder? = nil
  ) -> Bool {
    editorIdle.activity()
    // AppKit can forward a key the native editor did not consume.
    if editorData.delivered === event { return true }
    flushPendingFocusOut()
    guard let session, let snapshot else { return false }
    if event.keyCode == 53, interest.dismiss(self) { return true }
    let modalOpen = macosHasDialogs && appOpenDialogsCount(self) > 0
    if modalOpen && (event.keyCode == 53 || event.charactersIgnoringModifiers == "\u{1B}"),
      !macComboEscape(self, snapshot)
    {
      requestCloseTopmostAppDialog(self)
      return true
    }
    if !event.modifierFlags.contains(.command), dispatchAppMenuKeyEquivalent(self, event) {
      return true
    }
    if let (node, hearsPress) = keyListener(in: snapshot, modalOpen: modalOpen) {
      let target = ExactSceneTarget(
        revision: snapshot.header.revision, node: node.node, generation: node.generation)
      if !hearsPress {
        heldKeys.press(event, target, self)
      } else if shortcutInput.postKey(self, session, target, snapshot, event) {
        heldKeys.press(event, target, self)
        if let defaultOf {
          editorData.delivered = event
          let held = shortcutInput.holdDefaultAction(self, event, defaultOf, target)
          take()
          return held || macInputWindow(self)?.firstResponder !== defaultOf
        }
        take()
        return true
      } else if !macCoreOffMain {
        take()
      }
    }
    let took = toWorld && forwardMacWorldKey(self, event: event, down: true)
    if !took { passedKey = event }
    return took
  }

  /// A key of a script or the control socket. The field with the focus takes a character as it takes
  /// a press. AppKit types nothing into a hidden window, so the text goes to the editor here. A view
  /// of a module gets the key from its window, and what it passes on comes back to the page.
  func pressScriptKey(_ characters: String, _ code: UInt16) -> Bool {
    let input = macInputWindow(self)
    guard
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: (input ?? window)?.windowNumber ?? 0, context: nil, characters: characters,
        charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
    else { return false }
    guard let input, let editor = input.firstResponder as? NSTextView, editor.isEditable,
      characters.count == 1, event.specialKey == nil,
      characters.rangeOfCharacter(from: .controlCharacters) == nil
    else {
      guard let input, let view = input.firstResponder as? NSView, macModule(view) != nil
      else { return dispatchMacKeyEvent(event) }
      input.sendEvent(event)
      return passedKey !== event
    }
    if !routeAppEditorKey(self, input, event) {
      editor.insertText(characters, replacementRange: editor.selectedRange())
    }
    return true
  }

  // Hidden commands have no layout. AppKit sizes native toolbar items separately, and a menu item
  // can take the place of its button.
  func hasCommandLayout(_ node: ExactSceneNode, in snapshot: Snapshot) -> Bool {
    node.width > 0 || node.height > 0 || isAppToolbarChromeNode(snapshot, node.node)
      || macSidebarTab(snapshot, node.node) || macMenuOnly(snapshot, node.node)
  }

  func performAccessiblePress(
    _ id: UInt32, shortcut: Bool = false, queuedGeneration: UInt32? = nil, mouse: NSEvent? = nil,
    nativeButton: Bool = false, stillEligible: () -> Bool = { true }
  ) -> Bool {
    flushPendingFocusOut()
    interest.dismiss(self)
    guard let session, let snapshot else { return false }
    // The toolbar owns Back while it covers the header button.
    if !shortcut, queuedGeneration == nil, appToolbarBack(self)?.id == id {
      return stillEligible() && performNavigationBack()
    }
    func pressTarget() -> ExactSceneNode? {
      guard let node = snapshot.node(id), snapshot.acceptsTarget(id, generation: node.generation),
        node.flags & (SceneFlag.pressable | SceneFlag.disabled) == SceneFlag.pressable
      else { return nil }
      if hasCommandLayout(node, in: snapshot) || macTableHeaderAction(self, id) { return node }
      guard MacInlineRuns.enabled, macosHasLinks, let link = views[id] as? SceneLinkTextView
      else { return nil }
      if let mouse { return contentHit(at: mouse.locationInWindow) === link ? node : nil }
      return link.accessibilityFrame().isEmpty ? nil : node
    }
    // Skip a stale shortcut without losing the keys queued behind it.
    guard let node = pressTarget() else { return queuedGeneration != nil }
    if let queuedGeneration, queuedGeneration != node.generation { return true }
    // The edit can remove or disable the command before the press is posted.
    let keepsMark = mouse != nil && macRetainsFocus(snapshot, id) && macWorkspaceComposing(self)
    let ready =
      keepsMark
      || prepareAppFieldPress(self, action: id) {
        self.session == session && self.snapshot === snapshot
          && pressTarget()?.generation == node.generation
      }
    guard ready else { return shortcut }
    guard stillEligible() else { return false }
    // A checkbox or a switch has a new value to send, and no press.
    if let view = views[id], scriptMacToggleControl(view) { return true }
    func done(_ delivered: Bool) -> Bool {
      // A button with only a double-click handler has no press to deliver.
      postMacDoubleClick(self, id, node.generation, mouse)
      return delivered
    }
    var mouseValue = ""
    if let mouse, macMouseValues || macSelectionRow(snapshot, id) {
      let p = pointerRoot.convert(mouse.locationInWindow, from: nil)
      guard let view = views[id] else { return false }
      let (owner, box) = (view as? SceneLinkTextView)?.inlineBox ?? (view, view.bounds)
      guard let local = listWindowPoint(owner, mouse.locationInWindow) else { return false }
      mouseValue =
        "\(p.x),\(p.y),\(macPointerModifiers(mouse, device: macPressPointer)),\(mouse.clickCount),\(local.x - box.minX),\(local.y - box.minY)"
    }
    addMacPressRange(self, id, to: &mouseValue)
    if let done = takeMacListKeys(self, snapshot, node, shortcut: shortcut) {
      return done || queuedGeneration != nil
    }
    // A native toolbar or status button has a click but no page coordinates.
    if macosHasDialogs,
      let delivered = handleAppDialogPress(
        self, id, snapshot, mouseValue, nativeButton ? NSApp.currentEvent : mouse)
    {
      return done(delivered)
    }
    if macosHasHrefs, let followed = followAppHref(self, id, snapshot) { return done(followed) }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: id, generation: node.generation)
    let activation = editorData.textExport.activation(self)
    let delivered: Bool
    if shortcut && (macOrderedKeys || activation == 0 && mouseValue.isEmpty) {
      delivered = shortcutInput.post(self, target, snapshot, activation, mouseValue)
    } else if let kind = macMouseActivation, !mouseValue.isEmpty || activation != 0 {
      delivered = postAppNativeEventWithRequest(
        session, target, kind, activation, mouseValue, snapshot)
    } else {
      delivered = postAppPress(session, target, snapshot)
    }
    return done(finishActivation(delivered))
  }

  // A direct run can publish a timer even when the input lost its target.
  @discardableResult func finishActivation(_ delivered: Bool) -> Bool {
    if delivered { activateNativeModules(self) }
    if delivered || !macCoreOffMain { take() }
    return delivered
  }
}

func macMouseModifiers(_ event: NSEvent) -> Int {
  let f = event.modifierFlags
  return (f.contains(.shift) ? 1 : 0) | (f.contains(.control) ? 2 : 0)
    | (f.contains(.option) ? 4 : 0) | (f.contains(.command) ? 8 : 0)
}

extension NSEvent {
  /// Whether `subtype` and `pressure` can be read. AppKit raises an exception for both on the
  /// events of a tracking area, such as `cursorUpdate`, and on those of the keyboard.
  var hasMouseFields: Bool {
    switch type {
    case .mouseMoved, .leftMouseDown, .leftMouseDragged, .leftMouseUp, .rightMouseDown,
      .rightMouseDragged, .rightMouseUp, .otherMouseDown, .otherMouseDragged, .otherMouseUp:
      return true
    default: return false
    }
  }
}

// numericPad identifies the key that sent the event. Apple keyboards have no Num Lock state.
func macPointerModifiers(_ event: NSEvent, device: Bool = true) -> Int {
  var flags = macMouseModifiers(event)
  if macPointerCaps && event.modifierFlags.contains(.capsLock) { flags |= 64 }
  if device && event.hasMouseFields && event.subtype == .tabletPoint { flags |= 32 }
  return flags
}

// Keep the four keyboard fields in the same order as apple/keyboard/FieldKeys.swift.
// `held` are the modifiers after a release that has no event of its own.
@MainActor func macKeyboardPayload(
  _ focus: MacKeyFocus, _ node: UInt32, _ event: NSEvent, composing: Bool, up: Bool = false,
  held: NSEvent.ModifierFlags? = nil
) -> String {
  let mods = held ?? event.modifierFlags
  let (specialName, code) = macKeyCodeToW3C(event.keyCode)
  // AppKit raises when a modifier key is asked for its characters or repeat.
  func typed() -> String {
    let c = event.modifierFlags.isDisjoint(with: [.command, .control]) ? event.characters : nil
    let typed = (c?.isEmpty == false ? c : event.charactersIgnoringModifiers) ?? ""
    return typed.isEmpty ? "Unidentified" : typed
  }
  let name = specialName ?? typed()
  var out = String()
  out.reserveCapacity(48)
  if macKeyTarget && focus.id != node {
    out += "\n@\(focus.id.map(String.init) ?? "")\n"
  }
  if macKeyCaps && mods.contains(.capsLock) { out.append("CapsLock+") }
  if mods.contains(.shift) { out.append("Shift+") }
  if mods.contains(.control) { out.append("Control+") }
  if mods.contains(.option) { out.append("Alt+") }
  if mods.contains(.command) { out.append("Meta+") }
  out.append(name)
  out.append("\n")
  out.append(code)
  let repeats = !up && event.type != .flagsChanged && event.isARepeat
  out.append(repeats ? "\ntrue\n" : "\nfalse\n")
  out.append(composing ? "true" : "false")
  if up { out.append("\nup") }
  return out
}

private let macKeyCodeTable: [(String?, String)] = {
  var table = [(String?, String)](repeating: (nil, ""), count: 127)
  for (c, n, w) in [
    (0, nil, "KeyA"), (1, nil, "KeyS"), (2, nil, "KeyD"), (3, nil, "KeyF"), (4, nil, "KeyH"),
    (5, nil, "KeyG"), (6, nil, "KeyZ"), (7, nil, "KeyX"), (8, nil, "KeyC"), (9, nil, "KeyV"),
    (11, nil, "KeyB"), (12, nil, "KeyQ"), (13, nil, "KeyW"), (14, nil, "KeyE"), (15, nil, "KeyR"),
    (16, nil, "KeyY"), (17, nil, "KeyT"), (18, nil, "Digit1"), (19, nil, "Digit2"),
    (20, nil, "Digit3"), (21, nil, "Digit4"), (22, nil, "Digit6"), (23, nil, "Digit5"),
    (24, nil, "Equal"), (25, nil, "Digit9"), (26, nil, "Digit7"), (27, nil, "Minus"),
    (28, nil, "Digit8"), (29, nil, "Digit0"), (30, nil, "BracketRight"), (31, nil, "KeyO"),
    (32, nil, "KeyU"), (33, nil, "BracketLeft"), (34, nil, "KeyI"), (35, nil, "KeyP"),
    (36, "Enter", "Enter"), (37, nil, "KeyL"), (38, nil, "KeyJ"), (39, nil, "Quote"),
    (40, nil, "KeyK"), (41, nil, "Semicolon"), (42, nil, "Backslash"), (43, nil, "Comma"),
    (44, nil, "Slash"), (45, nil, "KeyN"), (46, nil, "KeyM"), (47, nil, "Period"),
    (48, "Tab", "Tab"), (49, " ", "Space"), (50, nil, "Backquote"), (51, "Backspace", "Backspace"),
    (53, "Escape", "Escape"), (76, "Enter", "NumpadEnter"), (96, "F5", "F5"), (97, "F6", "F6"),
    (98, "F7", "F7"), (99, "F3", "F3"), (100, "F8", "F8"), (101, "F9", "F9"), (103, "F11", "F11"),
    (105, "F13", "F13"), (109, "F10", "F10"), (111, "F12", "F12"),
    (114, "Insert", "Insert"), (115, "Home", "Home"),
    (116, "PageUp", "PageUp"), (117, "Delete", "Delete"), (118, "F4", "F4"), (119, "End", "End"),
    (120, "F2", "F2"), (121, "PageDown", "PageDown"), (122, "F1", "F1"),
    (123, "ArrowLeft", "ArrowLeft"), (124, "ArrowRight", "ArrowRight"),
    (125, "ArrowDown", "ArrowDown"), (126, "ArrowUp", "ArrowUp"), (10, nil, "IntlBackslash"),
    (93, nil, "IntlYen"), (94, nil, "IntlRo"), (65, nil, "NumpadDecimal"), (95, nil, "NumpadComma"),
    (67, nil, "NumpadMultiply"), (69, nil, "NumpadAdd"), (71, "Clear", "NumLock"),
    (75, nil, "NumpadDivide"), (78, nil, "NumpadSubtract"), (81, nil, "NumpadEqual"),
    (54, "Meta", "MetaRight"), (55, "Meta", "MetaLeft"), (56, "Shift", "ShiftLeft"),
    (57, "CapsLock", "CapsLock"), (58, "Alt", "AltLeft"), (59, "Control", "ControlLeft"),
    (60, "Shift", "ShiftRight"), (61, "Alt", "AltRight"), (62, "Control", "ControlRight"),
  ] as [(Int, String?, String)] { table[c] = (n, w) }
  for (i, c) in [82, 83, 84, 85, 86, 87, 88, 89, 91, 92].enumerated() {
    table[c] = (nil, "Numpad\(i)")
  }
  for (i, c) in [107, 113, 106, 64, 79, 80, 90].enumerated() {
    table[c] = ("F\(i + 14)", "F\(i + 14)")
  }
  return table
}()

func macKeyCodeToW3C(_ keyCode: UInt16) -> (String?, String) {
  keyCode < 127 ? macKeyCodeTable[Int(keyCode)] : (nil, "")
}

/// The modifier of a key and the device-dependent bit of its side (IOKit `NX_DEVICE*KEYMASK`),
/// which Caps Lock lacks.
func macModifier(_ keyCode: UInt16) -> (flag: NSEvent.ModifierFlags, side: UInt)? {
  switch keyCode {
  case 54: (.command, 0x10)
  case 55: (.command, 0x8)
  case 56: (.shift, 0x2)
  case 57: (.capsLock, 0)
  case 58: (.option, 0x20)
  case 59: (.control, 0x1)
  case 60: (.shift, 0x4)
  case 61: (.option, 0x40)
  case 62: (.control, 0x2000)
  default: nil
  }
}

/// AppKit reports a modifier key only through `flagsChanged(with:)`. Caps Lock is down while it
/// is on. An event that a program made can lack the bits of the sides.
func macModifierIsDown(_ event: NSEvent) -> Bool? {
  guard let (flag, side) = macModifier(event.keyCode) else { return nil }
  let flags = event.modifierFlags
  return side == 0 || flags.rawValue & 0x207F == 0
    ? flags.contains(flag) : flags.rawValue & side != 0
}

@MainActor private func selectionTabOrigin(_ view: NSView) -> SceneTextView? {
  guard macKeyboardNavigation, let reader = view as? NSTextView, !reader.isEditable,
    reader.selectedRange().length > 0
  else { return nil }
  return reader.superview as? SceneTextView
}

extension NSWindow {
  // A dialog or popover has a plain window, which would order the controls by position.
  func moveFocus(from view: NSView, backward: Bool, _ host: SessionView?) {
    host?.rebuildKeyViewLoopIfNeeded()
    backward ? selectKeyView(preceding: view) : selectKeyView(following: view)
  }

  func handleContentTab(_ event: NSEvent, _ host: SessionView, from root: NSView) -> Bool {
    if MacKeyGroups.move(event, host, in: self) { return true }
    guard event.type == .keyDown, event.keyCode == 48,
      event.modifierFlags.isDisjoint(with: [.command, .control, .option]),
      macInputWindow(host) === self
    else { return false }
    let atRoot = firstResponder === self || firstResponder === root
    guard let origin = atRoot ? root : firstResponder as? NSView else { return false }
    let offer =
      atRoot || selectionTabOrigin(origin) != nil || (origin as? NSControl)?.isMacTabStop == true
    guard
      offer || origin is SceneControlView || isMacRouteDivider(origin)
        || macListTabOrigin(origin) != nil || macTabFocusNode(origin) != nil
    else { return false }
    if offer, host.editorData.delivered !== event,
      host.dispatchMacKeyEvent(event, defaultOf: macKeyboardNavigation ? firstResponder : nil)
    {
      return true
    }
    if event.modifierFlags.contains(.shift) {
      selectKeyView(preceding: origin)
    } else {
      selectKeyView(following: origin)
    }
    return true
  }
}

// Tab, Full Keyboard Access and VoiceOver can enter through any traversal method.
final class ExactWindow: NSWindow {
  weak var sessionView: SessionView?
  var restored: NSRect?

  /// AppKit's own saved frames leave out the toolbar, which can arrive after the window opens.
  func saveFrame(_ key: String) {
    if styleMask.contains(.fullScreen) { return }
    UserDefaults.standard.set(NSStringFromRect(frame), forKey: key)
  }

  /// The saved frame, unless no display shows it. An earlier version of the app can have had a
  /// smaller minimum. `restored` keeps the saved size, as the minimum changes with the title bar.
  func restoreFrame(_ key: String) -> NSRect? {
    let saved = NSRectFromString(UserDefaults.standard.string(forKey: key) ?? "")
    if NSScreen.screens.contains(where: { $0.visibleFrame.intersects(saved) }) { restored = saved }
    return restored.map { NSRect(origin: $0.origin, size: $0.size.atLeast(minSize)) }
  }

  override func makeFirstResponder(_ responder: NSResponder?) -> Bool {
    if macVideoBlocksFocus(responder) { return false }
    let accepted = super.makeFirstResponder(responder)
    if accepted && macFocusEvents { sessionView?.responderChanged(in: self) }
    if accepted { syncMacSidebarFocus(self) }
    syncAppEditorKeys(self)
    return accepted
  }

  private var traversalRoot: SessionView? {
    guard let host = sessionView, macInputWindow(host) === self else { return nil }
    return firstResponder === self || firstResponder === host ? host : nil
  }

  override func selectKeyView(following view: NSView) {
    defer { revealMacKeyView(sessionView, from: view) }
    if sessionView?.traverseContent(from: view, forward: true) == true { return }
    super.selectKeyView(following: view)
  }

  override func selectKeyView(preceding view: NSView) {
    defer { revealMacKeyView(sessionView, from: view) }
    if sessionView?.traverseContent(from: view, forward: false) == true { return }
    super.selectKeyView(preceding: view)
  }

  override func selectNextKeyView(_ sender: Any?) {
    if let root = traversalRoot { return selectKeyView(following: root) }
    sessionView?.rebuildKeyViewLoopIfNeeded()
    super.selectNextKeyView(sender)
  }

  override func selectPreviousKeyView(_ sender: Any?) {
    if let root = traversalRoot { return selectKeyView(preceding: root) }
    sessionView?.rebuildKeyViewLoopIfNeeded()
    super.selectPreviousKeyView(sender)
  }

  override func becomeKey() {
    super.becomeKey()
    sessionView?.restoreRootResponder()
    sessionView?.isWindowKey = true
    if let sessionView { activateAppWindowMenus(sessionView) }
  }

  override func resignKey() {
    super.resignKey()
    // Update visual window key state without blurring logical text-field focus (`LLP 1252` D3.3).
    sessionView?.isWindowKey = false
  }
}

// Pills that hear a press link the concrete overload.
@inline(__always) private func appendAtoms<T>(_: T, _: inout [NSView]) {}

// An app whose tabs can be a sidebar links the concrete overloads.
@inline(__always) private func appendMacSidebar<T>(_: T, _: inout [NSView], in _: NSWindow) {}
@inline(__always) private func macSidebarTab<T>(_: T, _: UInt32) -> Bool { false }

@MainActor private func macKeyboardLook<T>(_: T, _: NSView) {}

extension SessionView {
  /// The mounted element with this testId. The page of another tab and the page under the top one
  /// stay mounted, so the element that is easiest to reach comes first.
  func nodeByTestId(_ tid: String) -> UInt32? {
    guard macosHasTestIdentifiers, let snapshot else { return nil }
    // A box that only lays out has no view. It gives way to a control with the same testId.
    let ranks = testIds.filter { $0.value == tid }.keys.map {
      ($0, (reach($0), views[$0] == nil ? 1 : 0, snapshot.place($0) ?? .max))
    }
    return ranks.min { $0.1 < $1.1 }?.0
  }

  /// The scene keeps the words of a closed dialog, which are on no screen.
  func inClosedDialog(_ id: UInt32) -> Bool {
    guard macosHasDialogs, let snapshot else { return false }
    return sequence(first: id) { UInt32(exactly: snapshot.parent($0)) }
      .contains { isClosedAppDialog(self, $0, snapshot) }
  }

  /// 0 for an element in the open, 1 behind an open dialog or in a closed one, and 2 in another
  /// tab, under another page or not displayed.
  func reach(_ id: UInt32) -> Int {
    guard let snapshot, let node = snapshot.node(id) else { return 2 }
    var reach = snapshot.inert(id) ? 1 : 0
    var at = Int64(id)
    while let key = UInt32(exactly: at) {
      if routeRoots.hides(key) { return 2 }
      // A native bar or menu can show a command that the page does not.
      if snapshot.displayNone(key), !hasCommandLayout(node, in: snapshot) { return 2 }
      if macosHasDialogs, isClosedAppDialog(self, key, snapshot) { reach = 1 }
      at = snapshot.parent(key)
    }
    return reach
  }

  /// The element that a step of a script takes, or why there is none.
  func stepTarget(_ tid: String) -> (id: UInt32?, refusal: String) {
    guard let id = nodeByTestId(tid) else {
      return (nil, "No element with this testId is mounted.")
    }
    guard reach(id) < 2 else {
      let places = "in another tab, under another page or not displayed"
      return (nil, "The element with this testId is out of sight: \(places).")
    }
    return (id, "")
  }
}
