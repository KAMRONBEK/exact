import AppKit

func macKeepsEditor(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  guard let row: ExactSceneKeyboardHints = snapshot.row(id, .keyboardhints) else { return false }
  return row.flags & 2 != 0
}

func addMacEditorKeepers(_ set: inout Set<UInt32>, _ revision: Revision) {
  for row in revision.keyboard_hints { set.insert(row.node) }
}

private enum MacHits { static let everyBox = TaskLocal(wrappedValue: false) }

func macHitsEveryBox() -> Bool { MacHits.everyBox.get() }

// As in a browser, the ancestors of the box under a press decide whether it keeps the edit, also
// when that box takes no presses itself.
@MainActor func macRetainsEdit(_ snapshot: Snapshot, _ event: NSEvent) -> Bool {
  guard let content = event.window?.contentView else { return false }
  let point =
    content.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow
  let hit = MacHits.everyBox.withValue(true) { content.hitTest(point) }
  for view in sequence(first: hit, next: { $0?.superview }) {
    guard let view else { return false }
    if let id = (view as? SceneBoxView)?.nodeId
      ?? macScrollDocumentNode(macScrollDocumentContainer(view) ?? view)
    {
      return macRetainsFocus(snapshot, id)
    }
  }
  return false
}

// AppKit asks the root before it moves focus there for a press.
@MainActor func macRetainsPress(_ host: SessionView) -> Bool {
  guard let window = host.window, window.firstResponder is NSText, let event = NSApp.currentEvent,
    event.type == .leftMouseDown, event.window === window, let snapshot = host.snapshot
  else { return false }
  return macRetainsEdit(snapshot, event)
}
