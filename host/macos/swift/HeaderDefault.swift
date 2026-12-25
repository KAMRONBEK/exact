@inline(__always) var macHeaderDefaultFlag: UInt32 { 1 << 12 }

@MainActor func headerDefaultRoute(_ scene: Snapshot, _ tag: Int) -> UInt32? {
  guard let id = UInt32(exactly: tag), let row: ExactSceneChromeItem = scene.row(id, .chromeitem),
    row.flags & macHeaderDefaultFlag != 0
  else { return nil }
  return row.route
}

@MainActor func installHeaderDefault(_ window: NSWindow, _ toolbar: NSToolbar?, _ scene: Snapshot) {
  let item = toolbar?.items.first { headerDefaultRoute(scene, $0.tag) != nil }
  let button = item?.view as? NSButton
  // AppKit drops a default whose view has not joined the window yet.
  if let button, button.window !== window { window.layoutIfNeeded() }
  let cell = button?.cell as? NSButtonCell
  guard window.defaultButtonCell !== cell else { return }
  button?.bezelStyle = .rounded
  window.defaultButtonCell = cell
}
