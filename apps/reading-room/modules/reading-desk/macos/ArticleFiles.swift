import AppKit
import WebKit

@MainActor
final class ArticleFiles: NSObject, WKUIDelegate, WKDownloadDelegate, NSOpenSavePanelDelegate {
  weak var page: WKWebView?
  var status: ((String) -> Void)?
  private var picker: NSSavePanel?
  private var transfers = Set<WKDownload>()

  func webView(
    _ webView: WKWebView, decideMediaCapturePermissionsFor origin: WKSecurityOrigin,
    initiatedBy frame: WKFrameInfo, type: WKMediaCaptureType
  ) async -> WKPermissionDecision {
    .deny
  }

  @available(macOS 27, *)
  func webView(
    _ webView: WKWebView, requestGeolocationPermissionFor origin: WKSecurityOrigin,
    initiatedBy frame: WKFrameInfo
  ) async -> WKPermissionDecision {
    .deny
  }

  private var activeWindow: NSWindow? {
    guard let page, !page.isHiddenOrHasHiddenAncestor, let window = page.window,
      window.isKeyWindow, window.attachedSheet == nil, picker == nil
    else { return nil }
    return window
  }

  private func confirm(_ panel: NSSavePanel, in window: NSWindow) async -> Bool {
    guard let source = page?.url else { return false }
    picker = panel
    defer { picker = nil }
    let result = await panel.beginSheetModal(for: window)
    return result == .OK && page?.window === window && page?.url == source
      && page?.isHiddenOrHasHiddenAncestor == false
  }

  func webView(
    _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
    initiatedByFrame frame: WKFrameInfo
  ) async -> [URL]? {
    guard webView === page, frame.isMainFrame, let window = activeWindow else { return nil }
    let panel = NSOpenPanel()
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection
    panel.canChooseDirectories = false
    panel.message = "Select files to send to \(frame.securityOrigin.host)"
    return await confirm(panel, in: window) ? panel.urls : nil
  }

  func download(
    _ download: WKDownload, decidedPolicyForHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest
  ) async -> WKDownload.RedirectPolicy {
    status?("Download redirect declined")
    return .cancel
  }

  func download(
    _ download: WKDownload, decideDestinationUsing response: URLResponse,
    suggestedFilename: String
  ) async -> URL? {
    guard #available(macOS 15.2, *), download.webView === page, download.isUserInitiated,
      download.originatingFrame.isMainFrame, download.originalRequest?.url == response.url,
      let window = activeWindow
    else {
      status?("Download declined")
      return nil
    }
    let panel = NSSavePanel()
    panel.nameFieldStringValue = URL(fileURLWithPath: suggestedFilename).lastPathComponent
    panel.delegate = self
    panel.message =
      "Choose a new filename for the download from \(response.url?.host ?? "this page")."
    guard await confirm(panel, in: window), let url = panel.url else {
      status?("Download cancelled")
      return nil
    }
    transfers.insert(download)
    status?("Downloading")
    return url
  }

  func panel(_ sender: Any, validate url: URL) throws {
    if FileManager.default.fileExists(atPath: url.path) {
      throw CocoaError(
        .fileWriteFileExists,
        userInfo: [
          NSLocalizedDescriptionKey: "Choose a new filename to save the download."
        ])
    }
  }

  func downloadDidFinish(_ download: WKDownload) {
    guard transfers.remove(download) != nil else { return }
    status?("Download finished")
  }

  func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
    guard transfers.remove(download) != nil else { return }
    status?("Download failed")
  }

  func close() {
    page = nil
    status = nil
    picker?.cancel(nil)
    for transfer in transfers { transfer.cancel(nil) }
    transfers.removeAll()
  }
}
