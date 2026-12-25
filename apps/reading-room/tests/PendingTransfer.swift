extension ArticleFiles {
  fileprivate func accept(_ transfer: WKDownload) {
    transfers.insert(transfer)
  }
}

// The test's file delegate supplies a temporary destination instead of opening a save sheet.
@MainActor public func acceptTransfer(_ transfer: WKDownload) {
  let files = transfer.webView!.uiDelegate as! ArticleFiles
  transfer.delegate = files
  files.accept(transfer)
}
