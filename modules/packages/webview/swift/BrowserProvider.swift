import AppKit
import ExactAppModules
import WebKit

import enum ExactModules.ModuleCallError

final class ExactWebviewModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [BrowserTab.tag: BrowserTab.factory { _, events in BrowserTab(events: events) }]
  }
}

/// Compose a private tab inside an app-owned view. The caller owns its lifetime
/// and retains the download delegate for as long as it accepts transfers.
@MainActor public func makeBrowser(
  src: String, events: ExactNativeEvents, downloads: WKDownloadDelegate? = nil
) throws -> (instance: ExactNativeInstance, page: WKWebView) {
  let tab = BrowserTab(events: events)
  tab.page.downloads = downloads
  try tab.update(.init(src: src))
  return (tab, tab.page)
}

private final class BrowserTab: ExactWebview_Browser {
  let page = BrowserPage(frame: .zero, configuration: webConfiguration(scripts: true))
  private var supplied: String?
  private var observations: [NSKeyValueObservation] = []
  private var last: BrowserState?
  private var closed = false
  private var search = 0

  override var view: ExactNativeView { page }

  override func update(_ props: Props) throws {
    guard !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    // Swift compares by canonical equivalence; two spellings of a path can be two pages.
    if let supplied, supplied.utf8.elementsEqual(props.src.utf8) { return }
    supplied = props.src
    guard !props.src.isEmpty else { return }
    guard let url = URL(string: props.src), url.absoluteString.utf8.count <= 8192,
      let host = url.host, !host.isEmpty,
      let origin = ExactWebViewPolicy.origin(url, httpsOnly: host != "127.0.0.1")
    else {
      // Throwing here would replace the tab with an error label or refuse the whole scene.
      return try emitOnfailure("Use HTTPS or HTTP on 127.0.0.1 without credentials.")
    }
    if observations.isEmpty {
      page.owner = self
      page.navigationDelegate = page
      func watch<T>(_ key: KeyPath<BrowserPage, T>) -> NSKeyValueObservation {
        page.observe(key) { [weak self] _, _ in
          MainActor.assumeIsolated { self?.report() }
        }
      }
      observations = [
        watch(\.url), watch(\.title), watch(\.isLoading), watch(\.canGoBack), watch(\.canGoForward),
      ]
    }
    page.origins.insert(origin)
    page.load(URLRequest(url: url))
  }

  func report() {
    guard !closed else { return }
    // WebKit can expose the destination URL while the old document is still visible.
    let state = BrowserState(
      url: page.url?.absoluteString ?? "", title: page.title ?? "",
      icon: page.isLoading ? "" : page.icon,
      loading: page.isLoading, canGoBack: page.canGoBack, canGoForward: page.canGoForward)
    guard last != state else { return }
    do {
      try emitOnstate(state)
      last = state
    } catch { failure(error) }
  }

  func failure(_ error: Error) {
    guard !closed else { return }
    do { try emitOnfailure(error.localizedDescription) } catch {
      NSLog("Cannot encode browser error: %@", String(describing: error))
    }
  }

  override func perform(_ command: Command) throws {
    guard !closed else { throw ModuleCallError.cancelled(requestId: 0) }
    switch command {
    case .back: page.goBack()
    case .forward: page.goForward()
    case .reload: page.reload()
    case .stop: page.stopLoading()
    case .focus:
      guard page.window?.makeFirstResponder(page) == true else {
        throw ModuleCallError.declaredRefusal(reason: "Focus requires a mounted page.")
      }
    case .zoom(let factor):
      guard (0.25...5).contains(factor) else {
        throw ModuleCallError.invalidArgument(
          field: "factor", detail: "Use a zoom factor from 0.25 through 5.")
      }
      page.pageZoom = factor
    case .find(let query, let backwards):
      let options = WKFindConfiguration()
      options.backwards = backwards
      options.wraps = true
      search &+= 1
      let token = search
      let document = page.document
      page.find(query, configuration: options) { [weak self] result in
        guard let self, !closed, search == token, page.document == document else { return }
        do { try emitOnfind(result.matchFound) } catch { failure(error) }
      }
    }
  }

  override func destroy() {
    closed = true
    observations.removeAll()
    page.owner = nil
    page.downloads = nil
    page.stopLoading()
    page.navigationDelegate = nil
    page.removeFromSuperview()
  }
}

private final class BrowserPage: WKWebView, WKNavigationDelegate {
  weak var owner: BrowserTab?
  weak var downloads: WKDownloadDelegate?
  var origins: Set<String> = []
  private(set) var document = 0
  private(set) var icon = ""

  private func allows(_ url: URL?) -> Bool {
    guard owner != nil, let url, url.absoluteString.utf8.count <= 8192,
      let origin = ExactWebViewPolicy.origin(url, httpsOnly: false)
    else { return false }
    return origins.contains(origin)
  }

  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async
    -> WKNavigationActionPolicy
  {
    guard let url = action.request.url, allows(url) else { return .cancel }
    if action.targetFrame == nil {
      if action.sourceFrame.isMainFrame && action.navigationType == .linkActivated {
        do { try owner?.emitOnpopup(url.absoluteString) } catch { owner?.failure(error) }
      }
      return .cancel
    }
    guard action.shouldPerformDownload else { return .allow }
    return downloads != nil && action.targetFrame?.isMainFrame == true ? .download : .cancel
  }

  func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async
    -> WKNavigationResponsePolicy
  {
    guard allows(response.response.url) else { return .cancel }
    let disposition = (response.response as? HTTPURLResponse)?.value(
      forHTTPHeaderField: "Content-Disposition")?.prefix { $0 != ";" }
      .trimmingCharacters(in: CharacterSet(charactersIn: " \t\"")).lowercased()
    if response.canShowMIMEType && disposition != "attachment" { return .allow }
    return response.isForMainFrame && downloads != nil ? .download : .cancel
  }

  func webView(
    _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
  ) {
    download.delegate = downloads
  }

  func webView(
    _ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload
  ) {
    download.delegate = downloads
  }

  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    document &+= 1
    icon = ""
    owner?.report()
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    evaluateJavaScript(
      "document.querySelector('link[rel~=icon i]')?.href ?? ''", in: nil, in: .defaultClient
    ) { [weak self, token = document] result in
      guard let self, document == token, case .success(let value) = result,
        let address = value as? String, allows(URL(string: address))
      else { return }
      icon = address
      owner?.report()
    }
  }

  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
    let failure = error as NSError
    let interrupted = failure.code == WebKitErrorFrameLoadInterruptedByPolicyChange
    if interrupted && failure.domain == "WebKitErrorDomain" { return }
    if (error as? URLError)?.code != .cancelled { owner?.failure(error) }
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: Error
  ) {
    self.webView(webView, didFail: navigation, withError: error)
  }

  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
    document &+= 1
    owner?.failure(WKError(.webContentProcessTerminated))
  }
}
