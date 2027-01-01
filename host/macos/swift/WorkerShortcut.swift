@inline(__always) private func previewForwardsKeys<T>(_: T, _: NSWindow) -> Bool { false }

// Keep the original events for AppKit's input manager, including dead keys and composition.
struct AppShortcutInput {
  private var next: UInt64 = 0
  private var pending: UInt64?
  private var focusPending = false
  private var keyPending = false
  // The worker missed the time limit. Input passes until it has caught up.
  private var late = false
  var hasPendingKey: Bool { pending != nil }
  private enum Input {
    case key(NSEvent)
    case listener(@MainActor (SessionView) -> Void)
    case action(NSEvent, NSResponder, ExactSceneTarget, UInt64)
    case equivalent(NSEvent)
    case shortcut(UInt32, UInt32)
  }
  private var events: ArraySlice<Input> = []

  func queues(_ matches: (NSEvent) -> Bool) -> Bool {
    events.contains {
      guard case .key(let event) = $0 else { return false }
      return matches(event)
    }
  }

  private mutating func waiting(_ session: UnsafeMutableRawPointer) -> Bool {
    guard let request = pending else { return false }
    if exact_worker_key_needs_wake(session, request) { return !late }
    pending = nil
    late = false
    return false
  }

  // A worker that stops answering must not keep the keyboard. At the limit AppKit
  // gets the held input in order, as if no handler had cancelled anything.
  @MainActor private func limitWait(_ host: SessionView) {
    let request = pending
    DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(1)) { [weak host] in
      guard let host, let request, host.shortcutInput.pending == request,
        !host.shortcutInput.events.isEmpty, let window = Self.keyWindow(host)
      else { return }
      host.shortcutInput.late = true
      Self.replay(host, window, request, prevented: false)
    }
  }

  @MainActor private mutating func queue(_ input: Input, _ host: SessionView) {
    if events.isEmpty { limitWait(host) }
    events.append(input)
  }

  private mutating func didPost(_ session: UnsafeMutableRawPointer, focus: Bool = false) {
    if macFocusEvents { focusPending = focus }
    keyPending = false
    pending = next
    // During replay there can already be input behind this action.
    if !events.isEmpty { _ = waiting(session) }
  }

  @MainActor static func keyWindow(_ host: SessionView) -> NSWindow? {
    guard let window = macInputWindow(host) else { return nil }
    if window === host.window && !host.isWindowKey && !previewForwardsKeys(host, window) {
      return nil
    }
    return window
  }

  mutating func waitingForFocus(_ session: UnsafeMutableRawPointer) -> Bool {
    focusPending && waiting(session)
  }

  // The new owner may not be mounted yet. Preserve AppKit's fallback if the
  // settled scene has no command for this key.
  @MainActor mutating func holdEquivalent(_ event: NSEvent, _ host: SessionView) -> Bool {
    guard event.type == .keyDown, let session = host.session, waitingForFocus(session)
    else { return false }
    queue(.equivalent(event), host)
    return true
  }

  mutating func postFocus(
    _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ snapshot: Snapshot,
    _ kind: UInt32, _ related: String
  ) -> Bool {
    // The last responder change fences both halves of a move. A late acknowledgement
    // for its blur must not release a shortcut ahead of the new focus.
    next &+= 1
    guard postAppNativeEventWithRequest(session, target, kind, next, related, snapshot) else {
      return false
    }
    didPost(session, focus: true)
    return true
  }

  @MainActor mutating func postKey(
    _ host: SessionView, _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget,
    _ snapshot: Snapshot, _ event: NSEvent, composing: Bool = false
  ) -> Bool {
    let ordered = Self.keyWindow(host) != nil
    if ordered && hold(event, host) { return true }
    next &+= 1
    let payload = macKeyboardPayload(host.macKeyFocus, target.node, event, composing: composing)
    guard postAppNativeEventWithRequest(session, target, 6, ordered ? next : 0, payload, snapshot)
    else { return false }
    if ordered {
      didPost(session)
      keyPending = true
    }
    return true
  }

  // A list key changes the focus before the surrounding listener hears it.
  // During replay the listener goes ahead of any later keys already held.
  @MainActor mutating func holdListener(
    _ host: SessionView, _ send: @escaping @MainActor (SessionView) -> Void
  ) -> Bool {
    guard pending == next, let session = host.session, waiting(session) else { return false }
    if events.isEmpty { limitWait(host) }
    events.insert(.listener(send), at: events.startIndex)
    return true
  }

  @MainActor mutating func holdDefaultAction(
    _ host: SessionView, _ event: NSEvent, _ responder: NSResponder, _ target: ExactSceneTarget
  ) -> Bool {
    guard pending == next, let session = host.session, waiting(session) else { return false }
    if events.isEmpty { limitWait(host) }
    // During replay the rest of the keystrokes are already in the queue.
    events.insert(.action(event, responder, target, next), at: events.startIndex)
    return true
  }

  @MainActor mutating func post(
    _ host: SessionView, _ target: ExactSceneTarget, _ snapshot: Snapshot,
    _ activation: UInt64 = 0, _ value: String = ""
  ) -> Bool {
    guard let session = host.session, let authority = snapshot.authority else { return false }
    if holdPress(host, target.node, target.generation) { return true }
    var t = target
    next &+= 1
    if activation != 0 || !value.isEmpty, let kind = macMouseActivation {
      if next > UInt32.max { next = 1 }
      let request = next << 32 | activation
      guard postAppNativeEventWithRequest(session, target, kind, request, value, snapshot)
      else { return false }
    } else if !exact_worker_shortcut(session, &t, authority.raw, next) {
      return false
    }
    didPost(session)
    return true
  }

  @MainActor mutating func holdPress(
    _ host: SessionView, _ node: UInt32, _ generation: UInt32
  ) -> Bool {
    guard let session = host.session, waiting(session) else { return false }
    queue(.shortcut(node, generation), host)
    return true
  }

  mutating func cancel() {
    pending = nil
    late = false
    events.removeAll()
  }

  @MainActor mutating func hold(_ event: NSEvent, _ host: SessionView) -> Bool {
    guard pending != nil, let session = host.session else { return false }
    switch event.type {
    case .keyDown, .keyUp:
      // Marked text belongs to the input method. With nothing held there is no input to overtake.
      if keyPending, events.isEmpty,
        (Self.keyWindow(host)?.firstResponder as? NSTextView)?.hasMarkedText() == true
      {
        return false
      }
      guard waiting(session) else { return false }
      queue(.key(event), host)
      return true
    case .flagsChanged:
      guard !events.isEmpty, waiting(session) else { return false }
      queue(.key(event), host)
      return true
    case .leftMouseDown, .rightMouseDown, .otherMouseDown:
      if macFocusEvents && focusPending { events.removeAll() } else { cancel() }
      host.heldKeys.queueMoved(host)
    default:
      break
    }
    return false
  }

  // Let the window-update drain unwind before an editor can publish another change.
  @MainActor mutating func finish(_ host: SessionView, _ request: UInt64, prevented: Bool) {
    guard pending == request else { return }
    guard !events.isEmpty, let window = Self.keyWindow(host) else {
      cancel()
      host.heldKeys.queueMoved(host)
      return
    }
    DispatchQueue.main.async { [weak host, weak window] in
      guard let host, let window, host.shortcutInput.pending == request else { return }
      // The limit can pass between the answer and this turn.
      host.shortcutInput.late = false
      Self.replay(host, window, request, prevented: prevented)
    }
  }

  @MainActor private static func replay(
    _ host: SessionView, _ window: NSWindow, _ request: UInt64, prevented: Bool
  ) {
    if !host.shortcutInput.late { host.shortcutInput.pending = nil }
    var blocked: Bool { host.shortcutInput.pending != nil && !host.shortcutInput.late }
    // Stop as soon as a key posts another action. Keep the tail in place across worker turns.
    defer {
      if !blocked {
        host.shortcutInput.events.removeAll()
      } else if !host.shortcutInput.events.isEmpty {
        host.shortcutInput.limitWait(host)
      }
      host.heldKeys.queueMoved(host)
    }
    while !blocked, let input = host.shortcutInput.events.popFirst() {
      guard !host.retired, keyWindow(host) === window else { return }
      switch input {
      case .listener(let send): send(host)
      case .key(let event) where event.type == .flagsChanged: host.hearModifier(event)
      case .action(let event, let owner, let target, let key):
        // AppKit can share a single field editor between two controls.
        guard key == request, !prevented, host.editorData.delivered === event,
          let sender = macKeyRecipient(host, window, event),
          let responder = window.firstResponder, responder === owner,
          host.snapshot?.node(target.node)?.generation == target.generation
        else { continue }
        if let editor = responder as? NSTextView {
          if editor.hasMarkedText() { continue }
          if editor.isEditable || editor.isFieldEditor,
            host.activeFocusedMacNodeId() != target.node
          {
            continue
          }
        }
        sender.sendEvent(event)
      case .key(let event), .equivalent(let event):
        guard let sender = macKeyRecipient(host, window, event) else { return }
        if sender !== host.window && dispatchAppChord(host, event) { continue }
        if replayMacEdit(host, window, event) { continue }
        if macFocusEvents, case .equivalent = input,
          window.performKeyEquivalent(with: event)
            || NSApp.mainMenu?.performKeyEquivalent(with: event) == true
        {
          continue
        }
        // Sending to an AppKit sheet or popover bypasses the local event monitor and the menu bar.
        if sender !== host.window && sender !== host.routeSheets.front {
          if routeAppEditorKey(host, sender, event) { continue }
          if event.modifierFlags.contains(.command),
            sender.performKeyEquivalent(with: event)
              || NSApp.mainMenu?.performKeyEquivalent(with: event) == true
          {
            continue
          }
        }
        sender.sendEvent(event)
      case .shortcut(let node, let generation):
        guard host.performAccessiblePress(node, shortcut: true, queuedGeneration: generation)
        else { return }
      }
    }
  }
}
