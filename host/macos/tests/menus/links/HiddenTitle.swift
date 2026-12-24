extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let registry = windowRegistryStorage as? MacWindowRegistry
    else { fatalError("missing windows") }
    func buttons(_ win: NSWindow) -> [NSPoint] {
      win.layoutIfNeeded()
      return [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton].map {
        let point = win.standardWindowButton($0)!.convert(NSPoint.zero, to: nil)
        return NSPoint(x: point.x, y: win.frame.height - point.y)
      }
    }
    let initial = buttons(window)
    let opening = window.frame.height - window.contentView!.frame.height
    let size = NSSize(width: 760, height: 510)
    func open(_ name: String) -> ExactWindow {
      let win = registry.openAuxiliaryWindow(
        planData: planData, url: "/preferences", title: "", size: size,
        targetId: "exact:window:\(name)", reuse: false, epoch: exact_app_auth_epoch(appHandle))
      win.layoutIfNeeded()
      precondition(win.titleVisibility == .hidden && win.titlebarAppearsTransparent)
      win.effectiveAppearance.performAsCurrentDrawingAppearance {
        let rgb = win.backgroundColor.usingColorSpace(.sRGB)!
        let color = [rgb.redComponent, rgb.greenComponent, rgb.blueComponent]
          .map { Int(($0 * 255).rounded()) }
        precondition(color == (macViewIsDark(win.contentView!) ? [15, 23, 42] : [248, 250, 252]))
      }
      precondition(buttons(win) == initial)
      return win
    }
    func reopen(_ name: String) -> ExactWindow {
      var win = open(name)
      win.setContentSize(NSSize(width: 800, height: 560))
      let frame = win.frame
      let content = win.contentView!.frame.size
      for _ in 0..<2 {
        win.close()
        win = open(name)
        precondition(win.frame == frame && win.contentView!.frame.size == content)
      }
      return win
    }
    let compose = reopen("compose")
    precondition(compose.frame.height - compose.contentView!.frame.height == opening)
    let cover = reopen("cover")
    precondition(cover.styleMask.contains(.fullSizeContentView))
    precondition(cover.toolbar?.items.isEmpty == false)
    let page = cover.sessionView!
    precondition(page.performAccessiblePress(page.testIds.first { $0.value == "done" }!.key))
    precondition(!cover.styleMask.contains(.fullSizeContentView))
    precondition(cover.titlebarAppearsTransparent)
    precondition(cover.toolbar?.items.isEmpty == true && buttons(cover) == initial)
  }
}
