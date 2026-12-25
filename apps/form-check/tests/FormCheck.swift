import AppKit
import ExactAppModules
import ExactWebview
import LocalWebviewAutomation
import WebKit

import enum ExactModules.ModuleCallError

@main struct FormCheckTest {
  @MainActor static func main() async throws {
    _ = NSApplication.shared
    let base = CommandLine.arguments[1] + "/"
    var replies = [String]()
    var notices = [String]()
    let events = ExactNativeEvents(
      emit: { _, text in
        let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        let value = (event["args"] as! [String])[0]
        switch event["exact:event"] as! String {
        case "onreply": replies.append(value)
        case "onnotice": notices.append(value)
        default: fatalError("unexpected event")
        }
      }, onIntrinsicSize: { _ in })
    let provider = LocalWebviewAutomationProvider()
    let module = provider.init(context: ExactModuleContext())
    let factory = provider.views["check-page"]!
    let tab = try factory.create(module: module, props: ["src": base], events: events)
    let reference = try makeBrowser(
      src: base, events: ExactNativeEvents(emit: { _, _ in }, onIntrinsicSize: { _ in }))
    defer {
      reference.instance.destroy()
      module.destroy()
    }
    guard let page = tab.view as? WKWebView else {
      throw ModuleCallError.declaredRefusal(reason: "Missing browser host")
    }
    let sibling = reference.page
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 960, height: 320), styleMask: .borderless,
      backing: .buffered, defer: false)
    for (index, view) in [sibling, page].enumerated() {
      view.frame = NSRect(x: index * 480, y: 0, width: 480, height: 320)
      window.contentView!.addSubview(view)
      precondition(!view.configuration.websiteDataStore.isPersistent)
    }
    func wait(_ label: String, _ condition: () -> Bool) async throws {
      let deadline = Date().addingTimeInterval(12)
      while !condition() {
        precondition(Date() < deadline, "Timeout waiting for \(label): \(replies) \(notices)")
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    try await wait("load") {
      page.title == "Plant labels" && sibling.title == "Plant labels"
        && !page.isLoading && !sibling.isLoading
    }
    for action in ["type", "click", "read"] {
      do {
        try reference.instance.command(action, args: ["selector": "#name", "text": "Maple"])
        fatalError("ordinary tab accepted \(action)")
      } catch ModuleCallError.declaredRefusal(let reason) where reason == action {}
    }
    _ = try await page.evaluateJavaScript(
      """
      window.formEvents = [];
      for (const type of ["input", "click"]) {
        document.addEventListener(type, event => {
          const active = event.isTrusted || navigator.userActivation.isActive;
          window.formEvents.push(active ? "activated" : type);
        });
      }
      """)
    let value = "Maple ' \" \\🌱"
    try tab.command("type", args: ["selector": "#name", "text": value])
    try await wait("type") { replies == ["Typed"] }
    try tab.command("click", args: ["selector": "#preview"])
    try await wait("click") { replies.last == "Clicked" && notices == ["Label updated"] }
    try tab.command("read", args: ["selector": "#result"])
    try await wait("read") { replies.last == "Plant · " + value }
    let observed = try await page.evaluateJavaScript("window.formEvents")
    precondition(
      observed as? [String] == ["input", "click"], "Unexpected form events: \(observed)")
    let unchanged = try await sibling.evaluateJavaScript(
      """
      document.getElementById("name").value === "" &&
        document.getElementById("result").innerText === "No label yet"
      """)
    precondition(unchanged as? Bool == true)
    try tab.command("type", args: ["selector": "#preview", "text": "Wrong control"])
    try await wait("wrong control") { replies.last == "Unsupported target" }
    for url in ["file:///refused", base + "other"] {
      do {
        _ = try factory.create(module: module, props: ["src": url], events: events)
        fatalError("mounted \(url)")
      } catch ModuleCallError.invalidArgument {}
    }
    do {
      try tab.command(
        "type", args: ["selector": "#name", "text": String(repeating: "é", count: 257)])
      fatalError("accepted a field value larger than 512 bytes")
    } catch ModuleCallError.invalidArgument {}
    do {
      try tab.command("read", args: ["selector": "body"])
      fatalError("accepted a non-ID selector")
    } catch ModuleCallError.invalidArgument {}
    _ = try await page.evaluateJavaScript(
      """
      window.postMessage("é".repeat(257), location.origin);
      window.postMessage({untyped: true}, location.origin);
      window.postMessage("End of notices", location.origin);
      """)
    try await wait("notice boundary") { notices.last == "End of notices" }
    precondition(notices == ["Label updated", "End of notices"])
    _ = try await page.evaluateJavaScript(
      """
      const group = document.createElement("fieldset");
      group.disabled = true;
      document.body.append(group);
      group.append(document.getElementById("name"), document.getElementById("preview"));
      document.getElementById("result").textContent = "a".repeat(4097);
      """)
    try tab.command("read", args: ["selector": "#result"])
    try await wait("bounded read") { replies.last == String(repeating: "a", count: 4096) }
    for (action, selector) in [("type", "#name"), ("click", "#preview")] {
      let before = replies.count
      try tab.command(action, args: ["selector": selector, "text": "Cedar"])
      try await wait("disabled control") { replies.count > before }
      precondition(
        replies.last == "Unsupported target", "Disabled control reported \(replies.last!)")
    }
    let count = replies.count
    _ = try await page.evaluateJavaScript("document.title = 'Before reload'")
    try tab.command("read", args: ["selector": "#result"])
    do {
      try tab.command("click", args: ["selector": "#preview"])
      fatalError("accepted two concurrent actions")
    } catch ModuleCallError.declaredRefusal {}
    page.reload()
    try await wait("reload") { page.title == "Plant labels" && !page.isLoading }
    // Register first so each message sets the clock before the provider reads it.
    _ = try await page.evaluateJavaScript(
      """
      let now = 0;
      performance.now = () => now;
      window.addEventListener("message", event => { now = Number(event.data); });
      """, in: nil, in: .world(name: "form-check"))
    try tab.command("read", args: ["selector": "#result"])
    try await wait("new document") { replies.count > count }
    precondition(replies.count == count + 1 && replies.last == "No label yet")
    notices.removeAll()
    // Ten messages straddle a second boundary. Only the first slot reopens at 1992 ms.
    _ = try await page.evaluateJavaScript(
      """
      for (const time of [992, 993, 994, 995, 996, 997, 998, 999, 1000, 1001, 1992]) {
        window.postMessage(String(time), location.origin);
      }
      """)
    try await wait("notice burst") { notices.last == "1992" }
    precondition(
      notices == (992...999).map(String.init) + ["1992"], "Unexpected notices: \(notices)")
    try tab.command("read", args: ["selector": "#result"])
    tab.destroy()
    _ = try await page.evaluateJavaScript("document.title")
    precondition(replies.count == count + 1 && page.superview == nil)
    do {
      try tab.command("click", args: ["selector": "#preview"])
      fatalError("acted after destroy")
    } catch ModuleCallError.cancelled {}
  }
}
