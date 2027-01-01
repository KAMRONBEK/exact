/// AppKit keeps these settings on the window across toolbar replacements.
@MainActor private final class WindowBarAppearance {
  static let key = unsafeBitCast(WindowBarAppearance.self, to: UnsafeRawPointer.self)
  let background: NSColor
  let transparent: Bool
  let title: String
  var heading: String?
  let separator: NSTitlebarSeparatorStyle

  init(_ window: NSWindow) {
    background = window.backgroundColor
    transparent = window.titlebarAppearsTransparent
    title = window.title
    separator = window.titlebarSeparatorStyle
  }

  func apply(_ window: NSWindow, clear: Bool, color: NSColor? = nil) {
    let fill = color ?? background
    let seeThrough = clear || transparent
    let line = clear ? .none : separator
    if window.backgroundColor != fill { window.backgroundColor = fill }
    if window.titlebarAppearsTransparent != seeThrough {
      window.titlebarAppearsTransparent = seeThrough
    }
    if window.titlebarSeparatorStyle != line { window.titlebarSeparatorStyle = line }
  }
}

// Release the outgoing title before a wordmark saves the window's defaults.
@MainActor private func clearToolbarPage(
  _ window: NSWindow, _ scene: Snapshot, _ routes: Set<UInt32>
) -> UInt32? {
  if routes.count == 1, let route = routes.first,
    let chrome: ExactSceneChrome = scene.row(route, .chrome), chrome.mode == 3
  {
    return route
  }
  let key = WindowBarAppearance.key
  if let saved = objc_getAssociatedObject(window, key) as? WindowBarAppearance {
    saved.apply(window, clear: false)
    if window.reservesWindowButtons && window.titleVisibility != .hidden {
      window.titleVisibility = .hidden
    }
    if window.title == saved.heading { window.title = saved.title }
    objc_setAssociatedObject(window, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  return nil
}

@MainActor private func applyClearToolbar(
  _ host: SessionView, _ window: NSWindow, _ scene: Snapshot, _ page: UInt32?,
  titleFree: Bool
) {
  let heading = page.map { scene.sideText($0, .chrome) } ?? ""
  if window.reservesWindowButtons {
    let visibility: NSWindow.TitleVisibility = titleFree && !heading.isEmpty ? .visible : .hidden
    if window.titleVisibility != visibility { window.titleVisibility = visibility }
  }
  guard let route = page else { return }
  let key = WindowBarAppearance.key
  let saved = objc_getAssociatedObject(window, key) as? WindowBarAppearance
  let original = saved ?? WindowBarAppearance(window)
  if saved == nil {
    objc_setAssociatedObject(window, key, original, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  var color: NSColor?
  if let paint: ExactScenePaint = scene.row(route, .paint),
    paint.background_light & 255 == 255, paint.background_dark & 255 == 255
  {
    color = macCaptionColor(paint.background_light, paint.background_dark)
  }
  original.apply(window, clear: true, color: color)
  guard window === host.window, window.windowController == nil else { return }
  if snapshotDocumentTitle(host, scene).isEmpty {
    let title = heading.isEmpty ? original.title : heading
    original.heading = title
    if window.title != title { window.title = title }
  }
}
