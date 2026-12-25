import AppKit
import ExactAppModules
import WebKit

typealias SceneNativeEvent = ExactNativeAction

/// Drives two tabs through the module host, with the mounts and the command table of an app.
@main struct Mounts {
  @MainActor static func main() async throws {
    _ = NSApplication.shared
    let base = CommandLine.arguments[1]
    // Another origin, which accepts a connection and never answers.
    let far = CommandLine.arguments[2]
    let scene = NSView(frame: NSRect(x: 0, y: 0, width: 480, height: 320))
    let host = AppModuleHost.owned(by: scene)
    let mounts = ["first": NativeMount(), "second": NativeMount()]
    var events: [String: [String]] = [:]
    func show(_ id: String, _ src: String) throws {
      let props = try JSONSerialization.data(withJSONObject: ["@exact:id": id, "src": src])
      try mounts[id]!.configure(
        owner: scene, parent: scene, node: id == "first" ? 1 : 2, generation: 1,
        payload: "exact-browser\0" + String(decoding: props, as: UTF8.self)
      ) { _, text in events[id, default: []].append(text) }
      host.applied(true)
    }
    func send(_ command: String, to id: String) -> Bool {
      let (tag, name) = appModuleCommand("local/@exact/webview.Browser.\(command)")!
      return host.capture(tag: tag, id: id, command: name, args: [:])()
    }
    func wait(_ label: String, _ condition: () -> Bool) async throws {
      let deadline = Date().addingTimeInterval(15)
      while !condition() {
        precondition(Date() < deadline, "Timed out waiting for \(label): \(events)")
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    // An app may not know the first address yet, or may supply one that the tab refuses.
    try show("first", "")
    try show("second", "http://example.org/")
    let instance = mounts["first"]!.instance!
    let first = instance.view as! WKWebView
    let second = mounts["second"]!.instance!.view as! WKWebView
    try await wait("refused first address") { events["second"] != nil }
    precondition(events["first"] == nil && events["second"]![0].contains("onfailure"))
    events.removeAll()
    try show("first", base + "/first")
    try show("second", base + "/second")
    try await wait("both pages") { first.title == "/first" && second.title == "/second" }
    try show("second", base + "/next")
    try await wait("next page") { second.title == "/next" && !second.isLoading }

    precondition(send("back", to: "second") && !send("back", to: "third"))
    try await wait("back") { second.title == "/second" && second.canGoForward }
    precondition(first.title == "/first")

    // A refused address is an event of its own tab. Both tabs keep their pages.
    try show("first", "http://example.org/")
    try await wait("refused address") {
      events["first"]!.contains { $0.contains("onfailure") }
    }
    precondition(mounts["first"]!.instance === instance && first.title == "/first")
    precondition(!events["second"]!.contains { $0.contains("onfailure") })
    precondition(send("forward", to: "second"))
    try await wait("forward") { second.title == "/next" }
    try show("first", base + "/next")
    try await wait("next address") { first.title == "/next" }

    // The other tab's origin is closed to this one until the app supplies it here too. The page
    // clicks a link to that origin and then its own link, and WebKit answers in order.
    try show("second", far)
    func offered() async throws -> [String] {
      let before = events["first"]!.count
      _ = try await first.callAsyncJavaScript(
        """
        const own = document.querySelector("a"), link = own.cloneNode()
        link.href = far
        link.click()
        own.click()
        """, arguments: ["far": far], in: nil, contentWorld: .page)
      func links() -> [String] {
        events["first"]!.dropFirst(before).filter { $0.contains("onpopup") }
      }
      try await wait("own link") { links().last?.contains("new") == true }
      return links()
    }
    let closed = try await offered()
    precondition(closed.count == 1, "A tab used the origin of another: \(closed)")
    try show("first", far)
    precondition(send("stop", to: "first"))
    let open = try await offered()
    precondition(open.count == 2, "A supplied origin stayed closed: \(open)")
    for mount in mounts.values { mount.teardown() }
    AppModuleHost.detach(from: scene)
  }
}
