import AppKit
import ExactAppModules
import ExactWebview
import LocalReadingDesk
import WebKit

@main struct ReadingDeskTest {
  @MainActor static func main() {
    _ = NSApplication.shared
    Task {
      do {
        try await exercise()
        exit(0)
      } catch { fatalError(String(describing: error)) }
    }
    NSApp.run()
  }

  @MainActor static func exercise() async throws {
    let base = CommandLine.arguments[1]
    var reports = [String]()
    let events = ExactNativeEvents(
      emit: { _, text in
        let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        precondition(event["exact:event"] as? String == "onstatus")
        reports.append((event["args"] as! [String])[0])
      }, onIntrinsicSize: { _ in })
    let provider = LocalReadingDeskProvider()
    let module = provider.init(context: ExactModuleContext())
    let pane = try provider.views["article-pane"]!.create(
      module: module, props: ["src": base + "/first"], events: events)
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 660, height: 390), styleMask: .borderless,
      backing: .buffered, defer: false)
    let root = pane.view
    root.frame = window.contentView!.bounds
    window.contentView!.addSubview(root)
    window.orderFrontRegardless()
    defer { window.orderOut(nil) }
    let page = root.subviews.compactMap { $0 as? WKWebView }.first!
    func wait(_ label: String, _ condition: () -> Bool) async throws {
      let deadline = Date().addingTimeInterval(10)
      while !condition() {
        precondition(Date() < deadline, "Timed out waiting for \(label): \(reports)")
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    try await wait("first") { reports.contains("/first") && !page.isLoading }
    precondition(!page.configuration.websiteDataStore.isPersistent && !page.isInspectable)
    try await checkPermissions(page, wait)
    try pane.command("toggle", args: [:])
    precondition(page.isHidden)
    try pane.setProps(["src": base + "/second"])
    try await wait("hidden page") { reports.contains("/second") && !page.isLoading }
    try pane.command("toggle", args: [:])
    func shortcut(_ key: String, in window: NSWindow) -> Bool {
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [.command], timestamp: 0,
        windowNumber: window.windowNumber, context: nil, characters: key,
        charactersIgnoringModifiers: key, isARepeat: false,
        keyCode: ["[": 33, "]": 30, "r": 15][key] ?? 0)!
      return window.performKeyEquivalent(with: event)
    }
    window.makeFirstResponder(nil)
    precondition(!shortcut("[", in: window))
    try pane.command("focus", args: [:])
    func press(_ key: String) -> Bool { shortcut(key, in: window) }
    precondition(press("["), "The docked page missed Back")
    try await wait("shortcut") { page.title == "/first" && page.canGoForward && !page.isLoading }
    func pages() -> [WKWebView] { root.subviews.compactMap { $0 as? WKWebView } }
    _ = try await page.evaluateJavaScript(
      """
      localStorage.setItem('note', 'first')
      document.querySelector('a').click()
      """)
    try await wait("separate tab for the link") { pages().count == 2 }
    let linked = pages().first { $0 !== page }!
    try await wait("linked article") {
      linked.title == "/new" && !linked.isLoading && reports.last == "/new"
    }
    precondition(page.isHidden && !linked.isHidden && page.canGoForward)
    let isolated = try await linked.evaluateJavaScript(
      "localStorage.getItem('note') === null && window.opener === null")
    precondition(isolated as? Bool == true)
    let controls = root.subviews.flatMap(\.subviews)
    let strip = controls.compactMap { $0 as? NSSegmentedControl }.first!
    let address = controls.compactMap { $0 as? NSTextField }.first { !($0 is NSSearchField) }!
    func click(_ name: String) {
      let button = controls.compactMap { $0 as? NSButton }.first { $0.toolTip == name }!
      precondition(button.isEnabled && button.sendAction(button.action, to: button.target), name)
    }
    precondition(address.stringValue == base + "/new")
    _ = try await page.evaluateJavaScript(
      "document.querySelector('a').click(); document.title = 'Background'")
    try await wait("background title") { strip.label(forSegment: 0) == "Background" }
    precondition(reports.last == "/new" && strip.selectedSegment == 1 && pages().count == 2)
    _ = try await linked.evaluateJavaScript("document.title = ''")
    try await wait("untitled article") { strip.label(forSegment: 1) == "127.0.0.1" }
    precondition(press("1") && strip.selectedSegment == 0 && address.stringValue == base + "/first")
    precondition(!page.isHidden && linked.isHidden && reports.last == "Background")
    precondition(press("=") && page.pageZoom > 1 && linked.pageZoom == 1)
    precondition(press("0") && page.pageZoom == 1)
    precondition(press("f"))
    let search = controls.compactMap { $0 as? NSSearchField }.first!
    precondition(search.currentEditor() != nil)
    search.stringValue = "Find this"
    precondition(search.sendAction(search.action, to: search.target))
    try await wait("toolbar search") { reports.last == "Match found" }
    strip.selectedSegment = 1
    precondition(strip.sendAction(strip.action, to: strip.target))
    precondition(reports.last == "127.0.0.1", "Untitled tab kept the previous status: \(reports)")
    _ = try await linked.evaluateJavaScript("location.href = '/stall'")
    try await wait("loading article") { linked.title == "/stall" && linked.isLoading }
    click("Stop")
    try await wait("stop") { !linked.isLoading }
    click("Reload")
    try await wait("reload") { linked.isLoading }
    precondition(press("w"))
    precondition(pages().count == 1 && linked.navigationDelegate == nil && linked.uiDelegate == nil)
    precondition(!page.isHidden && page.canGoForward)
    click("Forward")
    try await wait("forward") { page.title == "/second" && !page.isLoading }
    click("Back")
    try await wait("back") { page.url?.path == "/first" && page.canGoForward && !page.isLoading }
    try pane.command("capture", args: [:])
    precondition(press("t"))
    try await wait("new article") { pages().count == 2 && pages().last?.title == "/second" }
    let floating = pages().last!
    precondition(!floating.isHidden)
    try pane.command("float", args: [:])
    precondition(floating.window is NSPanel && !press("w"))
    let partial = Receipt()
    let request = URLRequest(url: URL(string: base + "/partial")!)
    var started: WKDownload?
    floating.startDownload(using: request) { download in
      download.delegate = partial
      started = download
    }
    try await wait("first download bytes") { (started?.progress.completedUnitCount ?? 0) > 0 }
    let transfer = started!
    precondition(!partial.finished)
    acceptTransfer(transfer)
    let files = transfer.delegate!
    let witness = WindowWitness()
    floating.addSubview(witness)
    click("Close tab")
    let count = reports.count
    files.downloadDidFinish?(transfer)
    files.download?(transfer, didFailWithError: URLError(.cancelled), resumeData: nil)
    precondition(reports.count == count)
    precondition(!witness.docked, "A closing tab returned to the main window")
    precondition(floating.window == nil && page.window === window && !page.isHidden)
    // The server waits for the download connection to close before serving this tab.
    precondition(press("t"))
    try await wait("download cancelled") { pages().last?.title == "/second" }
    precondition(press("t") && press("t") && press("t"))
    precondition(pages().count == 4 && reports.last == "Close a tab before opening another article")
    precondition(press("w") && press("w") && press("w") && !page.isHidden)
    window.makeFirstResponder(nil)
    precondition(!press("t") && pages().count == 1)
    try pane.command("focus", args: [:])
    try pane.command("capture", args: [:])
    try await wait("snapshot") { root.subviews.contains { ($0 as? NSImageView)?.image != nil } }
    let snapshot = root.subviews.compactMap { ($0 as? NSImageView)?.image }.first!
    page.goForward()
    try await wait("live navigation") { page.title == "/second" && !page.isLoading }
    precondition(
      page.isHidden && root.subviews.contains { ($0 as? NSImageView)?.image === snapshot })
    try pane.command("capture", args: [:])
    precondition(!page.isHidden)
    try pane.command("float", args: [:])
    let panel = page.window as! NSPanel
    precondition(panel.isVisible)
    func focusPanel() async throws {
      try pane.command("focus", args: [:])
      try await wait("panel focus") { panel.isKeyWindow && NSApp.keyWindow === panel }
    }
    try await focusPanel()
    precondition(!shortcut("[", in: window))
    precondition(shortcut("[", in: panel), "The floating page missed Back")
    try await wait("floating shortcut") {
      page.url?.path == "/first" && page.canGoForward && !page.isLoading
    }
    precondition(shortcut("]", in: panel), "The floating page missed Forward")
    try await wait("forward") { page.title == "/second" && !page.isLoading }
    _ = try await page.evaluateJavaScript("document.title = 'Edited'")
    try await wait("edited title") { page.title == "Edited" }
    precondition(shortcut("r", in: panel), "The floating page missed Reload")
    try await wait("reload") { page.title == "/second" && !page.isLoading }
    // A declined, cancelled or finished download is no failed load.
    func expectNoFailure() {
      precondition(
        !reports.contains { $0 == "Download failed" || $0.contains("interrupted") }, "\(reports)")
    }

    if #available(macOS 15.2, *) {
      try await focusPanel()
      try pane.setProps(["src": base + "/receipt"])
      try await wait("unrequested download") {
        reports.contains("Download declined") || panel.attachedSheet != nil
      }
      precondition(panel.attachedSheet == nil && page.url?.path == "/second")
      expectNoFailure()
      func saveSheet() async throws -> NSSavePanel {
        let before = reports.count
        try await focusPanel()
        _ = try await page.evaluateJavaScript(
          """
          var save = document.createElement("a")
          save.href = "/receipt"
          save.download = "article.txt"
          save.click()
          """)
        try await wait("save sheet") {
          panel.attachedSheet != nil || reports.dropFirst(before).contains("Download declined")
        }
        guard let sheet = panel.attachedSheet as? NSSavePanel, !(sheet is NSOpenPanel) else {
          fatalError("Missing save sheet: \(reports)")
        }
        return sheet
      }
      let sheet = try await saveSheet()
      let existing = URL(fileURLWithPath: CommandLine.arguments[0])
      precondition(sheet.delegate === page.uiDelegate)
      // Swift cannot lower the optional throwing AppKit method through the protocol.
      let files = ArticleFiles()
      try files.panel(sheet, validate: existing.appendingPathExtension("unused"))
      do {
        try files.panel(sheet, validate: existing)
        fatalError("Accepted an existing file")
      } catch CocoaError.fileWriteFileExists {}
      sheet.cancel(nil)
      try await wait("download cancellation") {
        panel.attachedSheet == nil && reports.contains("Download cancelled")
      }
      expectNoFailure()
      reports.removeAll()
    }

    try await focusPanel()
    _ = try await page.evaluateJavaScript(
      """
      const file = document.createElement("input")
      file.type = "file"
      file.oncancel = () => { document.title = "Upload cancelled" }
      file.click()
      """)
    try await wait("upload sheet") { panel.attachedSheet is NSOpenPanel }
    (panel.attachedSheet as! NSOpenPanel).cancel(nil)
    try await wait("upload cancellation") {
      panel.attachedSheet == nil && page.title == "Upload cancelled"
    }
    panel.performClose(nil)
    precondition(page.window === window && page.canGoBack && !panel.isVisible)
    precondition(reports.last == "Article docked", "\(reports)")
    try pane.command("inspect", args: [:])
    precondition(page.isInspectable)
    try pane.command("inspect", args: [:])
    precondition(!page.isInspectable)
    _ = try await page.evaluateJavaScript(
      """
      const link = document.createElement("a")
      link.href = "/download"
      link.download = "article.txt"
      link.click()
      """)
    try await wait("download with no active window") { reports.contains("Download declined") }
    _ = try await page.evaluateJavaScript("link.href = '/redirect'; link.click()")
    try await wait("redirect cancellation") { reports.contains("Download redirect declined") }
    precondition(window.attachedSheet == nil && page.url?.path == "/second")
    expectNoFailure()
    try pane.command("float", args: [:])
    try pane.command("toggle", args: [:])
    precondition(page.isHidden && page.window === window)
    try pane.command("float", args: [:])
    precondition(!page.isHidden && page.window is NSPanel)
    pane.destroy()
    precondition(page.window == nil && page.navigationDelegate == nil && page.uiDelegate == nil)
    module.destroy()

    let sink = Receipt()
    let browser = try makeBrowser(
      src: base + "/first",
      events: ExactNativeEvents(
        emit: { _, text in precondition(!text.contains("onfailure"), text) },
        onIntrinsicSize: { _ in }),
      downloads: sink)
    try await wait("receipt page") { browser.page.title == "/first" && !browser.page.isLoading }
    // Neither a link nor an attachment in a child frame reaches the delegate. The server answers in
    // order, so the last request shows that it has answered the attachment.
    _ = try await browser.page.callAsyncJavaScript(
      """
      const child = (src) => new Promise((loaded) => {
        const frame = document.createElement("iframe")
        frame.onload = () => loaded(frame)
        frame.src = src
        document.body.append(frame)
      })
      const link = (await child("/first")).contentDocument.createElement("a")
      link.download = "article.txt"
      link.href = "/ordinary-download"
      link.click()
      child("/receipt")
      await fetch("/second")
      """, in: nil, contentWorld: .page)
    try browser.instance.setProps(["src": base + "/receipt"])
    try await wait("attachment") { sink.finished }
    precondition(sink.requests == 1, "A child frame reached the download delegate")
    let bytes = try Data(contentsOf: sink.destination)
    precondition(bytes == Data("receipt".utf8))
    browser.instance.destroy()
  }

  @MainActor private static func checkPermissions(
    _ page: WKWebView, _ wait: @MainActor (String, () -> Bool) async throws -> Void
  ) async throws {
    let frame = MainDocument()
    let controller = page.configuration.userContentController
    controller.add(frame, contentWorld: .defaultClient, name: "document")
    _ = try await page.evaluateJavaScript(
      "window.webkit.messageHandlers.document.postMessage('ready'); true", in: nil,
      contentWorld: .defaultClient)
    try await wait("main document") { frame.value != nil }
    controller.removeScriptMessageHandler(forName: "document", contentWorld: .defaultClient)
    let source = frame.value!
    var decision: WKPermissionDecision?
    page.uiDelegate?.webView?(
      page, requestMediaCapturePermissionFor: source.securityOrigin,
      initiatedByFrame: source, type: .cameraAndMicrophone
    ) { decision = $0 }
    try await wait("capture policy") { decision != nil }
    precondition(decision == .deny)
    if #available(macOS 27, *) {
      var location: WKPermissionDecision?
      page.uiDelegate?.webView?(
        page, requestGeolocationPermissionFor: source.securityOrigin, initiatedByFrame: source
      ) { location = $0 }
      try await wait("location policy") { location != nil }
      precondition(location == .deny)
    }
  }
}

@MainActor private final class Receipt: NSObject, WKDownloadDelegate {
  let destination = URL(fileURLWithPath: CommandLine.arguments[0])
    .deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
  var finished = false
  var requests = 0
  func download(
    _ download: WKDownload, decideDestinationUsing response: URLResponse,
    suggestedFilename: String
  ) async -> URL? {
    precondition(
      response.url?.host == "127.0.0.1"
        && ["/receipt", "/partial"].contains(response.url?.path ?? ""))
    requests += 1
    return destination
  }

  func downloadDidFinish(_ download: WKDownload) { finished = true }
}

@MainActor private final class MainDocument: NSObject, WKScriptMessageHandler {
  var value: WKFrameInfo?
  func userContentController(
    _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    if message.frameInfo.isMainFrame { value = message.frameInfo }
  }
}

private final class WindowWitness: NSView {
  var docked = false

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    if let window, !(window is NSPanel) { docked = true }
  }
}
