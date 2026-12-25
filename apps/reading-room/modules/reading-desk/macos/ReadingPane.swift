import AppKit
import WebKit

final class ReadingPane: NSView, NSWindowDelegate {
  private let snapshot = NSImageView()
  private var panel: NSPanel?
  private(set) var page: WKWebView?
  var floating: Bool { panel != nil }
  var showingSnapshot: Bool { snapshot.image != nil }

  let bar = ReadingBar()
  var closedPanel: (() -> Void)?
  private var content: NSRect {
    NSRect(x: 0, y: 0, width: bounds.width, height: max(0, bounds.height - 72))
  }

  func select(_ next: WKWebView) {
    dock()
    showPage()
    let first = bar.superview == nil
    page?.isHidden = true
    if first { addSubview(bar) }
    attach(next)
    next.isHidden = false
    if !first { window?.makeFirstResponder(next) }
  }

  private func attach(_ page: WKWebView) {
    self.page = page
    page.frame = content
    page.autoresizingMask = [.width, .height]
    if page.superview !== self { addSubview(page) }
  }

  func show(_ image: NSImage) {
    dock()
    snapshot.image = image
    snapshot.frame = content
    snapshot.autoresizingMask = [.width, .height]
    snapshot.imageScaling = .scaleProportionallyUpOrDown
    addSubview(snapshot)
    page?.isHidden = true
  }

  func showPage() {
    if showingSnapshot {
      snapshot.removeFromSuperview()
      snapshot.image = nil
      page?.isHidden = false
    }
  }

  func togglePanel() {
    guard let page else { return }
    if floating {
      dock()
      return
    }
    showPage()
    let panel = ReadingPanel(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 260),
      styleMask: [.titled, .closable, .resizable, .nonactivatingPanel], backing: .buffered,
      defer: false)
    panel.title = "Reading Room"
    panel.isReleasedWhenClosed = false
    panel.level = .floating
    panel.delegate = self
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    self.panel = panel
    page.isHidden = false
    panel.contentView?.addSubview(page)
    page.frame = panel.contentView!.bounds
    if window?.isVisible == true {
      panel.center()
      panel.orderFront(nil)
    }
  }

  func dock() {
    guard let panel else { return }
    panel.delegate = nil
    panel.orderOut(nil)
    self.panel = nil
    if let page { attach(page) }
  }

  func windowWillClose(_ notification: Notification) {
    dock()
    closedPanel?()
  }

  override func layout() {
    super.layout()
    bar.frame = NSRect(x: 0, y: content.height, width: bounds.width, height: 72)
    if !floating { page?.frame = content }
    if showingSnapshot { snapshot.frame = content }
  }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    handleShortcut(event, in: window) || super.performKeyEquivalent(with: event)
  }

  /// A floating article takes the history and reload keys. The others act on the tab strip, which
  /// stays in the main window.
  func handleShortcut(_ event: NSEvent, in window: NSWindow?) -> Bool {
    guard let page, !page.isHiddenOrHasHiddenAncestor, let window, page.window === window,
      let responder = window.firstResponder as? NSView, responder.isDescendant(of: page),
      event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command,
      let key = event.charactersIgnoringModifiers
    else { return false }
    return (!floating || ["r", "[", "]"].contains(key)) && bar.shortcut(key)
  }

  func discardPage() {
    page = nil
    dock()
    showPage()
  }
}

private final class ReadingPanel: NSPanel {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    (delegate as? ReadingPane)?.handleShortcut(event, in: self) == true
      || super.performKeyEquivalent(with: event)
  }
}
