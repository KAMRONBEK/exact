import AppKit
import ExactAppModules
import ExactWebview
import WebKit

import enum ExactModules.ModuleCallError

final class ReadingDeskModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Article.tag: Article.factory { _, events in Article(events: events) }]
  }
}

private final class Article: LocalReadingDesk_ArticlePane {
  private let pane = ReadingPane()
  private let files = ArticleFiles()
  private var tab: ExactNativeInstance?
  private var closed = false
  private var capture: Task<Void, Never>?

  override var view: ExactNativeView { pane }

  override func update(_ props: Props) throws {
    guard !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    if let tab {
      try tab.setProps(["src": props.src])
      return
    }
    let events = ExactNativeEvents(
      emit: { [weak self] _, text in self?.receive(text) }, onIntrinsicSize: { _ in })
    let browser = try makeBrowser(src: props.src, events: events, downloads: files)
    tab = browser.instance
    files.status = { [weak self] in self?.report($0) }
    files.page = browser.page
    browser.page.uiDelegate = files
    pane.attach(browser.page)
  }

  private func report(_ text: String) {
    guard !closed else { return }
    do { try emitOnstatus(text) } catch { NSLog("Cannot report article status.") }
  }

  private func receive(_ text: String) {
    guard let event = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let args = event["args"] as? [Any]
    else { return }
    switch event["exact:event"] as? String {
    case "onstate":
      if let state = args.first as? [String: Any], let title = state["title"] as? String,
        !title.isEmpty
      {
        report(title)
      }
    case "onfailure": report(args.first as? String ?? "Load failed")
    case "onpopup": report("Link requested a separate tab")
    default: break
    }
  }

  override func perform(_ command: Command) throws {
    guard let tab, let page = pane.page, !closed else {
      throw ModuleCallError.cancelled(requestId: 0)
    }
    capture?.cancel()
    switch command {
    case .focus:
      pane.showPage()
      page.isHidden = false
      page.window?.makeKeyAndOrderFront(nil)
      try tab.command("focus", args: [:])
    case .toggle:
      pane.showPage()
      page.isHidden.toggle()
      if page.isHidden { pane.dock() }
      report(page.isHidden ? "Article hidden" : "Article visible")
    case .inspect:
      page.isInspectable.toggle()
      report(page.isInspectable ? "Web Inspector enabled" : "Web Inspector disabled")
    case .float:
      pane.togglePanel()
      report(pane.floating ? "Article floating" : "Article docked")
    case .capture:
      if pane.showingSnapshot {
        pane.showPage()
        report("Live article")
        return
      }
      let address = page.url
      capture = Task { @MainActor [weak self, weak page] in
        do {
          guard let page else { return }
          let image = try await page.takeSnapshot(configuration: nil)
          guard !Task.isCancelled, let self, !closed, page.url == address else { return }
          pane.show(image)
          report("Snapshot. Compare again to return to the live article.")
        } catch {
          if !Task.isCancelled { self?.report("Snapshot unavailable") }
        }
      }
    }
  }

  override func destroy() {
    closed = true
    capture?.cancel()
    files.close()
    pane.close()
    tab?.destroy()
    tab = nil
  }
}

private final class ReadingPane: NSView, NSWindowDelegate {
  private let snapshot = NSImageView()
  private var panel: NSPanel?
  private(set) var page: WKWebView?
  var floating: Bool { panel != nil }
  var showingSnapshot: Bool { snapshot.image != nil }

  func attach(_ page: WKWebView) {
    self.page = page
    page.frame = bounds
    page.autoresizingMask = [.width, .height]
    addSubview(page)
  }

  func show(_ image: NSImage) {
    dock()
    snapshot.image = image
    snapshot.frame = bounds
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
    guard let panel, let page else { return }
    panel.delegate = nil
    panel.orderOut(nil)
    self.panel = nil
    attach(page)
  }

  func windowWillClose(_ notification: Notification) { dock() }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    handleShortcut(event, in: window) || super.performKeyEquivalent(with: event)
  }

  func handleShortcut(_ event: NSEvent, in window: NSWindow?) -> Bool {
    guard let page, !page.isHiddenOrHasHiddenAncestor, let window, page.window === window,
      let responder = window.firstResponder as? NSView, responder.isDescendant(of: page),
      event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command
    else { return false }
    switch event.charactersIgnoringModifiers {
    case "r": page.reload()
    case "[": page.goBack()
    case "]": page.goForward()
    default: return false
    }
    return true
  }

  func close() {
    dock()
    showPage()
    page?.isInspectable = false
    page?.uiDelegate = nil
    page = nil
  }
}

private final class ReadingPanel: NSPanel {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    (delegate as? ReadingPane)?.handleShortcut(event, in: self) == true
      || super.performKeyEquivalent(with: event)
  }
}
