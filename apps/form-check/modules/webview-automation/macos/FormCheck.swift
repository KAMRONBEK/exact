import ExactAppModules
import ExactWebview
import WebKit

import enum ExactModules.ModuleCallError

final class WebviewAutomationModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [CheckPage.tag: CheckPage.factory { _, events in CheckPage(events: events) }]
  }
}

private final class CheckPage: LocalWebviewAutomation_CheckPage {
  private var browser: (instance: ExactNativeInstance, page: WKWebView)?
  private var source: URL?
  private let notices = LabelNotices()
  private var loading: NSKeyValueObservation?
  private var pending: Task<Void, Never>?
  private var closed = false

  override var view: ExactNativeView { browser!.page }

  override func update(_ props: Props) throws {
    guard !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    guard let url = URL(string: props.src), url.scheme == "http", url.host == "127.0.0.1",
      url.path == "/", url.query == nil, url.fragment == nil, source == nil || source == url
    else {
      throw ModuleCallError.invalidArgument(field: "src", detail: "Use one local form per mount.")
    }
    guard browser == nil else { return }
    let tab = try makeBrowser(
      src: props.src,
      events: ExactNativeEvents(emit: { _, _ in }, onIntrinsicSize: { _ in }))
    source = url
    browser = tab
    notices.owner = self
    tab.page.configuration.userContentController.add(
      notices, contentWorld: notices.world, name: "labelNotice")
    loading = tab.page.observe(\.isLoading) { [weak self] page, _ in
      MainActor.assumeIsolated {
        if page.isLoading { self?.cancel() }
      }
    }
  }

  private func cancel() {
    pending?.cancel()
    pending = nil
  }

  override func perform(_ command: Command) throws {
    guard let page = browser?.page, !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    guard let source, page.url == source, !page.isLoading, pending == nil else {
      throw ModuleCallError.declaredRefusal(reason: "Wait for the form or its pending action.")
    }
    let operation: String
    let selector: String
    var value = ""
    switch command {
    case .click(let target):
      operation = "click"
      selector = target
    case .type(let target, let text):
      guard text.utf8.count <= 512 else {
        throw ModuleCallError.invalidArgument(field: "text", detail: "Use at most 512 bytes.")
      }
      operation = "type"
      selector = target
      value = text
    case .read(let target):
      operation = "read"
      selector = target
    }
    guard (2...128).contains(selector.utf8.count), selector.first == "#" else {
      throw ModuleCallError.invalidArgument(field: "selector", detail: "Use a field ID.")
    }
    let world = notices.world
    pending = Task { @MainActor [weak self, weak page] in
      defer { if !Task.isCancelled { self?.pending = nil } }
      guard let page, !Task.isCancelled, page.url == source else { return }
      do {
        let result = try await page.callAsyncJavaScript(
          Self.act,
          arguments: [
            "source": source.absoluteString, "operation": operation,
            "id": String(selector.dropFirst()),
            "value": value,
          ], in: nil, contentWorld: world)
        guard !Task.isCancelled, page.url == source, let reply = result as? String else { return }
        try self?.emitOnreply(reply)
      } catch {
        if !Task.isCancelled { try? self?.emitOnreply("Form action failed") }
      }
    }
  }

  func receive(_ message: WKScriptMessage) {
    guard !closed, let page = browser?.page, !page.isLoading,
      message.webView === page, message.frameInfo.isMainFrame,
      let source, page.url == source, message.frameInfo.request.url == source,
      let text = message.body as? String, text.utf8.count <= 512
    else { return }
    try? emitOnnotice(text)
  }

  override func destroy() {
    closed = true
    cancel()
    loading = nil
    notices.owner = nil
    browser?.page.configuration.userContentController.removeScriptMessageHandler(
      forName: "labelNotice", contentWorld: notices.world)
    browser?.instance.destroy()
  }

  // Keep payloads in WebKit's argument dictionary. Only this isolated world
  // installs the listener and only the main document runs an action.
  private static let act = """
    // WebKit gives a native script call transient activation. Dispatch form
    // events in a separate task without passing that activation to handlers.
    if (operation !== "read") {
      await new Promise(resolve => {
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = () => { port1.close(); port2.close(); resolve(); };
        port2.postMessage(null);
      });
      if (navigator.userActivation.isActive) return "Wait for user activation to end";
    }
    if (location.href !== source) return "Page changed";
    if (!window.listening) {
      window.listening = true;
      const sent = [];
      window.addEventListener("message", event => {
        if (!event.isTrusted || event.source !== window || event.origin !== location.origin ||
            typeof event.data !== "string" || event.data.length > 512) return;
        const now = performance.now();
        if (sent.length === 8) {
          if (now - sent[0] < 1000) return;
          sent.shift();
        }
        sent.push(now);
        window.webkit.messageHandlers.labelNotice.postMessage(event.data);
      });
    }
    const node = document.getElementById(id);
    if (operation === "type" && node instanceof HTMLInputElement && node.type === "text" &&
        !node.readOnly && node.matches(":enabled") && node.autocomplete === "off") {
      node.value = value;
      node.dispatchEvent(new Event("input", { bubbles: true }));
      return "Typed";
    }
    if (operation === "click" && node instanceof HTMLButtonElement &&
        node.type === "button" && node.matches(":enabled")) {
      node.click();
      return "Clicked";
    }
    if (operation === "read" && node instanceof HTMLElement && node.getClientRects().length) {
      return node.innerText.slice(0, 4096);
    }
    return "Unsupported target";
    """
}

@MainActor private final class LabelNotices: NSObject, WKScriptMessageHandler {
  weak var owner: CheckPage?
  let world = WKContentWorld.world(name: "form-check")

  func userContentController(
    _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    owner?.receive(message)
  }
}
