import AppKit

@MainActor class MacParagraphBase: NSTextView {
  private weak var host: SessionView?
  private(set) var node: UInt32 = 0
  private weak var handledClick: NSEvent?

  func bindOwner(_ host: SessionView, _ id: UInt32) {
    self.host = host
    node = id
  }

  // NSTextView selects the clicked word inside super.menu(for:).
  private func request(_ event: NSEvent) -> Bool {
    guard let host, host.views[node] === superview, let scene = host.snapshot,
      let owner = scene.node(node), appContextTarget(scene, owner)
    else { return false }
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
    guard event !== handledClick, request(event) else { return super.menu(for: event) }
    handledClick = event
    return nil
  }

  override func mouseDown(with event: NSEvent) {
    // A Control-click falls through when menu(for:) returns nil.
    if event !== handledClick { super.mouseDown(with: event) }
  }
}
