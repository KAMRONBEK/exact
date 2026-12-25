import AppKit

// An app's context handler gets the first chance, including on an ancestor of the link.
@MainActor func showAppLinkMenu(_ host: SessionView, _ event: NSEvent) -> Bool {
  let point = event.locationInWindow
  var view = host.contentHit(at: point)
  while let hit = view {
    if let link = hit as? MacLinkControl {
      return link.showMenu(event)
    }
    view = hit.superview
  }
  return false
}

class MacLinkControl: SceneControlView, NSDraggingSource {
  private struct Destination: Equatable {
    let url: URL
    let generation: UInt32
  }

  private var middle: Destination?
  private var drag: (NSPoint, Destination)?

  private static func isWeb(_ url: URL) -> Bool {
    guard let host = url.host, !host.isEmpty else { return false }
    return ["http", "https"].contains(url.scheme?.lowercased())
  }

  private var destination: Destination? {
    guard axRole == .link, !isDisabled, !pointerEventsNone, !isHiddenOrHasHiddenAncestor,
      let host = enclosingSessionView(), !host.retired, !host.routeSheets.transitioning,
      macInputWindow(host) === window,
      let scene = host.snapshot, let node = scene.node(nodeId),
      scene.acceptsTarget(nodeId, generation: node.generation), !scene.inert(nodeId),
      let url = accessibilityURL(), Self.isWeb(url) || url.scheme?.lowercased() == "mailto"
    else { return nil }
    return Destination(url: url, generation: node.generation)
  }

  override func resetForRecycle(newId: UInt32) {
    (middle, drag) = (nil, nil)
    super.resetForRecycle(newId: newId)
  }

  override func otherMouseDown(with event: NSEvent) {
    guard event.buttonNumber == 2 else { return super.otherMouseDown(with: event) }
    middle = nil
    guard let link = destination, Self.isWeb(link.url),
      acceptsPointerPress(at: event.locationInWindow)
    else { return super.otherMouseDown(with: event) }
    middle = link
    enclosingSessionView()?.flushPendingFocusOut()
  }

  override func otherMouseUp(with event: NSEvent) {
    guard event.buttonNumber == 2, let link = middle else { return super.otherMouseUp(with: event) }
    middle = nil
    guard link == destination, acceptsPointerPress(at: event.locationInWindow) else { return }
    _ = enclosingSessionView()?.externalLinks.open(link.url)
  }

  // The session view asks for the menus of its own window. A sheet is outside that view.
  private func showSheetMenu(_ event: NSEvent) -> Bool {
    window !== enclosingSessionView()?.window && showMenu(event)
  }

  override func rightMouseDown(with event: NSEvent) {
    if !showSheetMenu(event) { super.rightMouseDown(with: event) }
  }

  override func mouseDown(with event: NSEvent) {
    drag = nil
    if event.modifierFlags.contains(.control), showSheetMenu(event) { return }
    defer { super.mouseDown(with: event) }
    guard let link = destination,
      !gestureRecognizers.contains(where: { $0 is NSPanGestureRecognizer })
    else { return }
    drag = (event.locationInWindow, link)
  }

  override func setPressed(_ value: Bool) {
    if !value { drag = nil }
    super.setPressed(value)
  }

  override func mouseDragged(with event: NSEvent) {
    guard drag != nil else { return super.mouseDragged(with: event) }
    guard let item = takeLinkDrag(at: event.locationInWindow) else { return }
    beginDraggingSession(with: [item], event: event, source: self)
  }

  func takeLinkDrag(at point: NSPoint) -> NSDraggingItem? {
    guard let (origin, link) = drag, max(abs(point.x - origin.x), abs(point.y - origin.y)) >= 3
    else { return nil }
    setPressed(false)
    guard link == destination, acceptsPointerPress(at: origin) else { return nil }
    let (owner, box) = (self as? SceneLinkTextView)?.inlineBox ?? (self, bounds)
    let rect = owner.visibleContentBounds.intersection(box)
    guard !rect.isEmpty, let bitmap = owner.bitmapImageRepForCachingDisplay(in: rect) else {
      return nil
    }
    owner.cacheDisplay(in: rect, to: bitmap)
    // Drawing can change the destination or move the link under another control.
    guard link == destination, acceptsPointerPress(at: origin) else { return nil }
    let writer = NSPasteboardItem()
    let text = link.url.absoluteString
    guard writer.setString(text, forType: .URL), writer.setString(text, forType: .string)
    else { return nil }
    if !axLabel.isEmpty {
      writer.setString(axLabel, forType: NSPasteboard.PasteboardType("public.url-name"))
    }
    let image = NSImage(size: rect.size)
    image.addRepresentation(bitmap)
    let item = NSDraggingItem(pasteboardWriter: writer)
    item.setDraggingFrame(convert(rect, from: owner), contents: image)
    return item
  }

  func draggingSession(
    _ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext
  ) -> NSDragOperation { .copy }

  static func copyAction(_ url: URL) -> (title: String, text: String)? {
    if isWeb(url) { return ("Copy Link", url.absoluteString) }
    guard url.scheme?.lowercased() == "mailto" else { return nil }
    let address = url.path.trimmingCharacters(in: .whitespacesAndNewlines)
    return address.isEmpty ? nil : ("Copy Email Address", address)
  }

  fileprivate func showMenu(_ event: NSEvent) -> Bool {
    guard acceptsPointerPress(at: event.locationInWindow), let menu = linkMenu() else {
      return false
    }
    NSMenu.popUpContextMenu(menu, with: event, for: self)
    return true
  }

  func linkMenu() -> NSMenu? {
    guard let link = destination, let action = Self.copyAction(link.url) else { return nil }
    let menu = NSMenu()
    menu.allowsContextMenuPlugIns = false
    let item = NSMenuItem(
      title: macMenuTitle(action.title), action: #selector(copyLink(_:)), keyEquivalent: "")
    item.target = self
    item.representedObject = link
    menu.addItem(item)
    return menu
  }

  @objc private func copyLink(_ sender: NSMenuItem) {
    copyLink(sender, to: .general)
  }

  func copyLink(_ item: NSMenuItem, to board: NSPasteboard) {
    guard let link = item.representedObject as? Destination, link == destination,
      let action = Self.copyAction(link.url)
    else { return }
    board.clearContents()
    board.setString(action.text, forType: .string)
  }
}
