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
      contentRect: NSRect(x: 0, y: 0, width: 480, height: 320), styleMask: .borderless,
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
        keyCode: ["[": 33, "]": 30, "r": 15][key]!)!
      return window.performKeyEquivalent(with: event)
    }
    window.makeFirstResponder(nil)
    precondition(!shortcut("[", in: window))
    try pane.command("focus", args: [:])
    precondition(shortcut("[", in: window), "The docked page missed Back")
    try await wait("shortcut") { page.title == "/first" && page.canGoForward && !page.isLoading }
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
      page.title == "/first" && page.canGoForward && !page.isLoading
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

    let frames = Frames()
    let controller = page.configuration.userContentController
    controller.add(frames, name: "frame")
    _ = try await page.evaluateJavaScript("void window.webkit.messageHandlers.frame.postMessage(0)")
    try await wait("article frame") { frames.frame != nil }
    controller.removeScriptMessageHandler(forName: "frame")
    let frame = frames.frame!
    var decisions = [WKPermissionDecision]()
    page.uiDelegate!.webView!(
      page, requestMediaCapturePermissionFor: frame.securityOrigin, initiatedByFrame: frame,
      type: .cameraAndMicrophone
    ) { decisions.append($0) }
    if #available(macOS 27, *) {
      page.uiDelegate!.webView!(
        page, requestGeolocationPermissionFor: frame.securityOrigin, initiatedByFrame: frame
      ) { decisions.append($0) }
      try await wait("two permission decisions") { decisions.count == 2 }
    } else {
      try await wait("permission decision") { decisions.count == 1 }
    }
    precondition(decisions.allSatisfy { $0 == .deny })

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
    precondition(response.url?.host == "127.0.0.1" && response.url?.path == "/receipt")
    requests += 1
    return destination
  }

  func downloadDidFinish(_ download: WKDownload) { finished = true }
}

@MainActor private final class Frames: NSObject, WKScriptMessageHandler {
  var frame: WKFrameInfo?

  func userContentController(
    _ controller: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    frame = message.frameInfo
  }
}
