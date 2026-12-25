import AppKit
import ExactAppModules
import WebKit

import enum ExactModules.ModuleCallError

@main struct Panel {
  @MainActor static func main() async throws {
    _ = NSApplication.shared
    let base = CommandLine.arguments[1]
    for (source, origin) in [
      ("http://127.0.0.1:80/path", "http://127.0.0.1"),
      ("https://example.org:443/path", "https://example.org"),
      ("https://example.org:8443/path", "https://example.org:8443"),
    ] {
      precondition(
        ExactWebViewPolicy.origin(URL(string: source)!, httpsOnly: false) == origin, source)
    }
    var reports: [BrowserState] = []
    var matches: [Bool] = []
    var popups: [String] = []
    var failures: [String] = []
    let events = ExactNativeEvents(
      emit: { _, text in
        let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        let args = event["args"] as! [Any]
        switch event["exact:event"] as! String {
        case "onstate":
          let bytes = try! JSONSerialization.data(withJSONObject: args[0])
          reports.append(try! JSONDecoder().decode(BrowserState.self, from: bytes))
        case "onfind": matches.append(args[0] as! Bool)
        case "onpopup": popups.append(args[0] as! String)
        case "onfailure": failures.append(args[0] as! String)
        default: fatalError(text)
        }
      }, onIntrinsicSize: { _ in })
    let module = ExactWebviewModule(context: ExactModuleContext())
    let factory = ExactWebviewModule.views["Browser"]!
    func tab(_ path: String, events: ExactNativeEvents) throws -> ExactNativeInstance {
      try factory.create(module: module, props: ["src": base + path], events: events)
    }
    let a = try tab("/first", events: events)
    let b = try tab("/second", events: .init(emit: { _, _ in }, onIntrinsicSize: { _ in }))
    let web = a.view as! WKWebView
    let other = b.view as! WKWebView
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 480, height: 320), styleMask: .borderless,
      backing: .buffered, defer: false)
    for page in [web, other] {
      page.frame = window.contentView!.bounds
      window.contentView!.addSubview(page)
      precondition(!page.configuration.websiteDataStore.isPersistent)
    }
    func wait(_ label: String, _ condition: () -> Bool) async throws {
      let deadline = Date().addingTimeInterval(15)
      while !condition() {
        precondition(Date() < deadline, "Timed out waiting for \(label): \(reports)")
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    try await wait("first reports") {
      reports.last?.title == "/first" && reports.last?.icon == base + "/icon"
        && reports.last?.loading == false && other.title == "/second"
    }
    precondition(reports.contains { $0.loading })
    _ = try await web.evaluateJavaScript("localStorage.setItem('name','first')")
    let isolated = try await other.evaluateJavaScript("localStorage.getItem('name')===null")
    precondition(isolated as? Bool == true)
    _ = try await web.evaluateJavaScript("history.pushState({}, '', '#section')")
    try await wait("same document") { reports.last?.url == base + "/first#section" }
    precondition(reports.last?.icon == base + "/icon", "A history entry lost the document icon")
    web.isHidden = true
    try a.setProps(["src": base + "/next"])
    try await wait("hidden tab") {
      reports.last?.canGoBack == true && reports.last?.title == "/next" && !web.isLoading
    }
    precondition(
      reports.allSatisfy { $0.url != base + "/next" || $0.icon.isEmpty },
      "The new address carried a stale or disallowed icon")
    web.isHidden = false
    try a.command("back", args: [:])
    try await wait("back") {
      reports.last?.canGoForward == true && reports.last?.title == "/first"
        && reports.last?.icon == base + "/icon" && reports.last?.url == base + "/first#section"
    }
    try a.setProps(["src": base + "/next"])
    precondition(web.canGoForward)
    try a.command("forward", args: [:])
    try await wait("forward") { reports.last?.title == "/next" && !web.isLoading }
    let before = reports.count
    try a.command("reload", args: [:])
    try await wait("reload") { reports.dropFirst(before).contains { $0.loading } && !web.isLoading }
    try a.command("zoom", args: ["factor": 1.25])
    precondition(web.pageZoom == 1.25 && other.pageZoom == 1)
    try a.command("find", args: ["query": "Find this", "backwards": false])
    try await wait("find") { matches == [true] }
    try a.command("find", args: ["query": "missing", "backwards": true])
    try await wait("no match") { matches == [true, false] }
    // The second search ends after the first, whose document is gone by then.
    try a.command("find", args: ["query": "Find this", "backwards": false])
    web.navigationDelegate!.webView!(web, didCommit: nil)
    _ = try await web.find("Find this")
    precondition(matches.count == 2, "A search reported on a replaced document")
    try a.command("focus", args: [:])
    precondition(
      window.firstResponder === web
        || (window.firstResponder as? NSView)?.isDescendant(of: web) == true)
    _ = try await web.evaluateJavaScript("document.querySelector('a').click()")
    try await wait("popup") { popups == [base + "/new"] }
    precondition(web.url?.path == "/next")
    _ = try await web.evaluateJavaScript("location.href = '/second'")
    try await wait("link") { web.title == "/second" && !web.isLoading }
    // The last address fits before it is percent-encoded, but not after.
    for src in [
      "file:///refused", "http://example.org/", "https://user@example.org/",
      "https://example.org/" + String(repeating: "\u{6587}", count: 1000),
    ] {
      failures.removeAll()
      try a.setProps(["src": src])
      precondition(failures.count == 1 && web.url?.path == "/second", "\(src): \(failures)")
    }
    try a.setProps(["src": base + "/next"])
    try await wait("corrected address") { web.title == "/next" && !web.isLoading }
    _ = try await web.evaluateJavaScript(
      """
      const link = document.createElement("a")
      link.download = "receipt.txt"
      link.href = "/ordinary-download"
      link.click()
      """)
    for path in ["/receipt", "/quoted"] {
      let previous = reports.count
      try a.setProps(["src": base + path])
      try await wait("cancelled attachment") {
        reports.dropFirst(previous).contains { $0.loading } && !web.isLoading
      }
      precondition(web.url?.path == "/next" && web.title == "/next")
    }
    // `localhost` names the same server and another origin. The server fails if either request
    // reaches it.
    _ = try await web.callAsyncJavaScript(
      "location.href = foreign; await fetch('/first'); await fetch('/first')",
      arguments: ["foreign": base.replacing("127.0.0.1", with: "localhost") + "/foreign"],
      in: nil, contentWorld: .page)
    let earlier = reports.count
    try a.setProps(["src": base + "/leave"])
    try await wait("refused redirect") {
      reports.dropFirst(earlier).contains { $0.loading } && !web.isLoading
    }
    precondition(web.url?.path == "/next" && web.title == "/next")
    failures.removeAll()
    try a.setProps(["src": base + "/stall"])
    try await wait("unfinished response") { web.title == "/stall" && web.isLoading }
    try a.command("stop", args: [:])
    try await wait("stop") { !web.isLoading && reports.last?.loading == false }
    precondition(failures.isEmpty)
    try a.setProps(["src": base + "/disconnect"])
    try await wait("load error") { failures.first?.isEmpty == false }
    try a.command("find", args: ["query": "Find this", "backwards": false])
    a.destroy()
    _ = try await web.find("Find this")
    precondition(matches.count == 2, "A search reported on a closed tab")
    precondition(web.navigationDelegate == nil && web.uiDelegate == nil && web.superview == nil)
    do {
      try a.command("reload", args: [:])
      fatalError("reloaded after destroy")
    } catch ModuleCallError.cancelled {}
    precondition(other.title == "/second")
    b.destroy()
    module.destroy()
  }
}
