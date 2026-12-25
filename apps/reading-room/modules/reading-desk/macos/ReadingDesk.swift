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

@MainActor private struct Tab {
  let instance: ExactNativeInstance
  let page: WKWebView
  let files: ArticleFiles

  func close() {
    page.isInspectable = false
    page.uiDelegate = nil
    files.close()
    instance.destroy()
  }
}

private final class Article: LocalReadingDesk_ArticlePane {
  private let pane = ReadingPane()
  private var tabs: [Tab] = []
  private var home: String?
  private var selected = 0
  private var closed = false
  private var capture: Task<Void, Never>?

  override var view: ExactNativeView { pane }

  override func update(_ props: Props) throws {
    guard !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    guard props.src != home else { return }
    if let first = tabs.first {
      try first.instance.setProps(["src": props.src])
      if selected != 0 { select(0) }
    } else {
      pane.bar.send = { [weak self] in self?.handle($0) }
      pane.closedPanel = { [weak self] in self?.report("Article docked") }
      try open(props.src)
    }
    home = props.src
  }

  private func open(_ src: String) throws {
    guard tabs.count < ReadingBar.limit else {
      report("Close a tab before opening another article")
      return
    }
    let files = ArticleFiles()
    let events = ExactNativeEvents(
      emit: { [weak self, weak files] _, text in
        if let files { self?.receive(text, from: files) }
      }, onIntrinsicSize: { _ in })
    let browser = try makeBrowser(src: src, events: events, downloads: files)
    files.status = { [weak self, weak files] text in
      guard let self, tabs.indices.contains(selected), tabs[selected].files === files else {
        return
      }
      report(text)
    }
    files.page = browser.page
    browser.page.uiDelegate = files
    tabs.append(Tab(instance: browser.instance, page: browser.page, files: files))
    select(tabs.count - 1)
  }

  private func select(_ index: Int) {
    guard tabs.indices.contains(index) else { return }
    capture?.cancel()
    selected = index
    pane.select(tabs[index].page)
    refresh()
  }

  private func refresh() {
    let title = pane.bar.update(pages: tabs.map(\.page), selected: selected)
    report(title)
  }

  private func handle(_ action: ReadingBar.Action) {
    guard !closed, let home else { return }
    let tab = tabs[selected]
    do {
      switch action {
      case .new: try open(home)
      case .close:
        guard tabs.count > 1 else { return }
        let removed = tabs.remove(at: selected)
        pane.discardPage()
        select(min(selected, tabs.count - 1))
        removed.close()
      case .select(let index): select(index)
      case .find(let query):
        try tab.instance.command("find", args: ["query": query, "backwards": false])
      case .zoom(let delta):
        let zoom = delta == 0 ? 1 : min(5, max(0.25, tab.page.pageZoom + delta))
        try tab.instance.command("zoom", args: ["factor": zoom])
      case .navigate(let name):
        try tab.instance.command(name, args: [:])
      }
    } catch { report("Article command unavailable") }
  }

  private func report(_ text: String) {
    guard !closed else { return }
    do { try emitOnstatus(text) } catch { NSLog("Cannot report article status.") }
  }

  private func receive(_ text: String, from files: ArticleFiles) {
    guard !closed, let index = tabs.firstIndex(where: { $0.files === files }),
      let event = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let args = event["args"] as? [Any]
    else { return }
    let name = event["exact:event"] as? String
    guard index == selected else {
      if name == "onstate" { pane.bar.updateTitle(tabs[index].page, at: index) }
      return
    }
    switch name {
    case "onstate": refresh()
    case "onfailure": report(args.first as? String ?? "Load failed")
    case "onfind": report(args.first as? Bool == true ? "Match found" : "No match")
    case "onpopup":
      guard let url = args.first as? String, !tabs[index].page.isHiddenOrHasHiddenAncestor else {
        return
      }
      do { try open(url) } catch { report("Cannot open this article") }
    default: break
    }
  }

  override func perform(_ command: Command) throws {
    guard let page = pane.page, !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    let tab = tabs[selected].instance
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
    pane.closedPanel = nil
    pane.bar.send = nil
    pane.discardPage()
    for tab in tabs { tab.close() }
    tabs.removeAll()
  }
}

private final class ReadingPanel: NSPanel {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    (delegate as? ReadingPane)?.handleShortcut(event, in: self) == true
      || super.performKeyEquivalent(with: event)
  }
}
