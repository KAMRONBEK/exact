@MainActor func installMacDocumentCommands() {
  let item = macMenuSection("File", title: macMenuTitle("File"))
  NSApp.mainMenu?.insertItem(item, at: 1)
  item.submenu?.addItem(
    withTitle: macMenuTitle("Save"), action: #selector(NSDocument.save(_:)), keyEquivalent: "s")
  item.submenu?.addItem(
    withTitle: macMenuTitle("Save As…"), action: #selector(NSDocument.saveAs(_:)),
    keyEquivalent: "S")
}

// The app's own window is the starting point.
extension ExactMacAppDelegate {
  func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { false }
}
