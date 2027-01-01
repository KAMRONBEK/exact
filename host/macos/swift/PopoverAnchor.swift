/// Puts the popover's first place at its named box, if the box shows.
func macStandsAtBox(
  _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ anchor: inout MacPopoverHost.Anchor
) -> Bool {
  guard let box = macNamedBox(host, id, snapshot) else { return false }
  anchor = box
  return true
}

/// The box that the popover's `position-anchor` names, while the box shows.
private func macNamedBox(
  _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot
) -> MacPopoverHost.Anchor? {
  guard let part: ExactSceneDialogPart = snapshot.row(id, .dialogpart), part.part == 5
  else { return nil }
  return macBox(host, part.owner, snapshot)
}

/// Follows the named box through each revision. The button keeps the actions and the focus, and
/// it takes over the place when the box is gone. `start` is the place of a button in the title bar.
/// If no button shows, the popover moves to the middle of the window.
func macNamedMovement(
  _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ invoker: UInt32?,
  _ start: MacPopoverHost.Anchor?, _ named: MacPopoverHost.Anchor, _ overlay: NSView?,
  _ panel: NSPopover?
) -> ((Snapshot) -> Void)? {
  let place = MacNamedPlace(id, named, macPopoverEdge(snapshot, id, id, named.view), overlay, panel)
  func button(_ host: SessionView, _ now: Snapshot) -> MacPopoverHost.Anchor? {
    start ?? invoker.flatMap { macBox(host, $0, now) }
  }
  return { [weak host] next in
    guard let host else { return }
    guard place.atBox else { return place.move(next, to: button(host, next)) }
    if let box = macNamedBox(host, id, next) { return place.move(next, to: box) }
    // The app can close the popover in the turn that removes the box. It then stays put.
    DispatchQueue.main.async { [weak host] in
      guard place.atBox, let host, let now = host.snapshot, macNamedBox(host, id, now) == nil
      else { return }
      place.atBox = false
      place.move(now, to: button(host, now) ?? place.middle)
    }
  }
}

private final class MacNamedPlace: NSObject, NSPopoverDelegate {
  var atBox = true
  private weak var view: NSView?
  private weak var page: NSView?
  private var rect: NSRect
  private var edge: NSRectEdge?
  private let id: UInt32
  private let overlay: NSView?
  private weak var panel: NSPopover?
  private weak var popovers: MacPopoverHost?

  init(
    _ id: UInt32, _ box: MacPopoverHost.Anchor, _ edge: NSRectEdge?, _ overlay: NSView?,
    _ panel: NSPopover?
  ) {
    (self.id, view, rect, self.edge) = (id, box.view, box.rect, edge)
    (self.overlay, self.panel, popovers) = (overlay, panel, panel?.delegate as? MacPopoverHost)
    page = box.view.window?.contentView
    super.init()
    panel?.delegate = self
  }

  var middle: MacPopoverHost.Anchor? {
    page.map { ($0, NSRect(x: $0.bounds.midX, y: $0.bounds.midY, width: 1, height: 1)) }
  }

  func move(_ next: Snapshot, to anchor: MacPopoverHost.Anchor?) {
    guard let anchor else { return }
    let preferred = macPopoverEdge(next, id, id, anchor.view)
    // AppKit follows a view that moves.
    guard overlay != nil || (anchor.view, anchor.rect, preferred) != (view, rect, edge) else {
      return
    }
    (view, rect, edge) = (anchor.view, anchor.rect, preferred)
    moveMacPopover(next, id, id, anchor, preferred, overlay, panel)
  }

  /// AppKit closes a popover when the view it stands at leaves the window. This one moves instead.
  func popoverShouldClose(_ popover: NSPopover) -> Bool {
    !atBox || view?.window != nil || popovers?.popovers.contains(popover) != true
  }

  func popoverWillClose(_ notification: Notification) { popovers?.popoverWillClose(notification) }
  func popoverDidClose(_ notification: Notification) { popovers?.popoverDidClose(notification) }
}
