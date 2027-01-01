extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker,
      let registry = windowRegistryStorage as? MacWindowRegistry
    else { fatalError("missing windows") }
    let other = registry.openAuxiliaryWindow(
      planData: planData, url: "/", title: "", size: NSSize(width: 720, height: 510),
      targetId: "exact:window:other", reuse: false, epoch: exact_app_auth_epoch(appHandle))
    defer { other.close() }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline {
          fatalError(
            "\(label) \(window.title) \(host.testIds.values) \(String(describing: window.toolbar?.items.map(\.label)))"
          )
        }
        window.layoutIfNeeded()
        other.layoutIfNeeded()
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func press(_ name: String) { precondition(host.performAccessiblePress(find(name)!)) }
    func mark(_ win: NSWindow) -> NSImageView? {
      win.toolbar?.items.compactMap { $0.view as? NSImageView }.first
    }
    func height(_ win: NSWindow) -> CGFloat { win.frame.height - win.contentLayoutRect.maxY }
    until("Library") {
      find("open") != nil && other.sessionView?.testIds.values.contains("open") == true
    }
    let branded = macosHasHiddenTitle
    precondition(window.reservesWindowButtons == branded && other.reservesWindowButtons == branded)
    if branded {
      until("wordmarks") { mark(window)?.image != nil && mark(other)?.image != nil }
      precondition(window.titleVisibility == .hidden && window.title == "Library")
    }
    let initialToolbar = window.toolbar
    let initialHeight = height(window)
    let secondMark = mark(other)
    let secondHeight = height(other)
    let originalTitle = window.title
    let transparent = window.titlebarAppearsTransparent
    let original = window.backgroundColor
    let separator = window.titlebarSeparatorStyle
    let otherTransparency = other.titlebarAppearsTransparent
    let otherSeparator = other.titlebarSeparatorStyle
    let second = other.backgroundColor
    press("open")
    until("Book") { find("scroll") != nil && window.toolbar?.items.last?.label == "Save" }
    let toolbar = window.toolbar!
    let band = height(window)
    func checkWindows() {
      if branded {
        precondition(window.toolbar === initialToolbar && height(window) == initialHeight)
        precondition(other.title == "Library" && other.titleVisibility == .hidden)
        precondition(mark(other) === secondMark && height(other) == secondHeight)
      }
    }
    func checkPaper(_ title: String) {
      checkWindows()
      precondition(window.toolbar === toolbar && toolbar.isVisible)
      guard window.title == title, window.accessibilityTitle() == title,
        window.titleVisibility == .visible, mark(window) == nil
      else {
        fatalError(
          "Expected visible \(title), got \(window.title), hidden \(window.titleVisibility == .hidden)"
        )
      }
      precondition(toolbar.items.map(\.label) == ["Back", "Save"])
      precondition(
        window.titlebarAppearsTransparent && window.titlebarSeparatorStyle == .none,
        "opaque toolbar")
      for (name, rgba) in [(NSAppearance.Name.aqua, UInt32(0xfff2_d0ff)), (.darkAqua, 0x221f_18ff)]
      {
        NSAppearance(named: name)!.performAsCurrentDrawingAppearance {
          precondition(macCGColorMatchesRGBA(window.backgroundColor.cgColor, rgba), "paper colour")
        }
      }
      precondition(
        other.backgroundColor == second && other.titlebarAppearsTransparent == otherTransparency
          && other.titlebarSeparatorStyle == otherSeparator)
      precondition(height(window) == band)
    }
    checkPaper("Book")
    let scroll = host.views[find("scroll")!] as! NSScrollView
    scroll.contentView.scroll(to: NSPoint(x: 0, y: 200))
    scroll.reflectScrolledClipView(scroll.contentView)
    precondition(scroll.contentView.bounds.minY > 0)
    checkPaper("Book")
    press("rename")
    until("Rename") { window.title == "New edition" }
    checkPaper("New edition")
    press("notes")
    until("Notes") {
      host.routeSheets.front?.sheetParent === window && !host.routeSheets.transitioning
        && host.routeSheets.front?.title == "Notes"
    }
    checkPaper("New edition")
    press("close")
    until("dismiss") { host.routeSheets.front == nil && !host.routeSheets.transitioning }
    checkPaper("New edition")
    let save = toolbar.items.last!
    precondition(save.isEnabled && NSApp.sendAction(save.action!, to: save.target, from: save))
    until("Save") { window.toolbar?.items.last?.isEnabled == false }
    checkPaper("New edition")
    // Back must also work when the wordmark needs a fresh decode.
    host.imageLoaderStorage = nil
    var visibility: [NSWindow.TitleVisibility] = []
    let observation = window.observe(\.titleVisibility) { win, _ in
      visibility.append(win.titleVisibility)
    }
    precondition(host.performNavigationBack())
    until("Back") {
      find("open") != nil && (branded ? mark(window)?.image != nil : window.toolbar == nil)
    }
    checkWindows()
    observation.invalidate()
    if branded {
      precondition(!visibility.isEmpty && window.titleVisibility == .hidden)
      if visibility.contains(.visible) {
        fatalError("Back exposed the title while loading the wordmark")
      }
    }
    precondition(
      window.backgroundColor == original && window.title == originalTitle
        && window.titlebarAppearsTransparent == transparent
        && window.titlebarSeparatorStyle == separator)
  }
}
