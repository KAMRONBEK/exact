import AppKit

@MainActor class MacParagraphBase: NSTextView {
  private weak var host: SessionView?
  private(set) var node: UInt32 = 0
  private weak var handledClick: NSEvent?
  private var menuWord: NSRange?

  func bindOwner(_ host: SessionView, _ id: UInt32) {
    self.host = host
    node = id
  }

  private var scene: Snapshot? {
    guard let host, host.views[node] === superview, let scene = host.snapshot,
      let owner = scene.node(node), appContextTarget(scene, owner)
    else { return nil }
    return scene
  }

  private func request(_ event: NSEvent) -> Bool {
    guard let host, let scene else { return false }
    let text: ExactSceneText? = scene.row(node, .text)
    host.flushPendingFocusOut()
    let sent = host.triggerContextMenu(
      for: node, at: host.convert(event.locationInWindow, from: nil), event)
    let menus = host.menuHostStorage as? MacMenuHost
    return text?.selectable == 2 || (sent && menus?.hasMenuRequest == true)
  }

  override func rightMouseDown(with event: NSEvent) {
    if request(event) { return }
    // AppKit asks for the system menu by calling menu(for:) with this event.
    handledClick = event
    super.rightMouseDown(with: event)
  }

  override func menu(for event: NSEvent) -> NSMenu? {
    guard event !== handledClick, request(event) else { return systemMenu(for: event) }
    handledClick = event
    return nil
  }

  /// NSTextView selects the clicked word inside super.menu(for:). Where the app takes the click,
  /// a selection that the person made stays, and the menu is for it.
  private func systemMenu(for event: NSEvent) -> NSMenu? {
    let selected = selectedRange()
    let fromMenu = selected.length == 0 || selected == menuWord
    var place = event
    if !fromMenu, scene != nil, let window {
      let rect = firstRect(forCharacterRange: selected, actualRange: nil)
      place =
        NSEvent.mouseEvent(
          with: event.type,
          location: window.convertPoint(fromScreen: NSPoint(x: rect.midX, y: rect.midY)),
          modifierFlags: event.modifierFlags, timestamp: event.timestamp,
          windowNumber: event.windowNumber, context: nil, eventNumber: event.eventNumber,
          clickCount: event.clickCount, pressure: event.pressure) ?? event
    }
    let menu = super.menu(for: place)
    menuWord = fromMenu || selectedRange() != selected ? selectedRange() : nil
    return menu
  }

  override func setSelectedRanges(
    _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
  ) {
    menuWord = nil
    super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
  }

  override func mouseDown(with event: NSEvent) {
    // A Control-click falls through when menu(for:) returns nil.
    if event !== handledClick { super.mouseDown(with: event) }
  }
}
