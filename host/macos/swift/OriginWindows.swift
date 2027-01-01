@MainActor func startAppOriginSession(_ host: SessionView) {
  guard let app = NSApp.delegate as? ExactMacAppDelegate else {
    return host.presentRefusal("Start the collection under the app delegate.")
  }
  // The opening writer can outlive the last window while AppKit returns another one.
  if let shared = MacOriginWindows.current(app), shared.join(host) {
    return
  }
  // Closing the last window queues its teardown after the current take returns.
  if !app.retiringSessions.isEmpty {
    DispatchQueue.main.async { [weak host] in host?.bootIfNeeded() }
    return
  }
  let startup = MacOriginWindows()
  objc_setAssociatedObject(app, MacOriginWindows.key, startup, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  host.originStartupStorage = startup
  startup.begin(in: host)
}

@MainActor func findAppWindowByTarget(_: UnsafeMutableRawPointer?, _ targetId: String) -> UInt64 {
  Array(targetId.utf8).withUnsafeBufferPointer { bytes in
    for case let window as ExactWindow in NSApp.windows {
      guard let view = window.sessionView, !view.retired, let raw = view.session else { continue }
      if exact_origin_view_matches_target(raw, bytes.baseAddress, bytes.count) {
        return view.sessionId
      }
    }
    return 0
  }
}

/// A returning window can arrive before the writer answers the first window.
@MainActor private final class MacOriginWindows: MacOriginStartup {
  static let key = unsafeBitCast(MacOriginWindows.self, to: UnsafeRawPointer.self)
  static func current(_ app: ExactMacAppDelegate) -> MacOriginWindows? {
    objc_getAssociatedObject(app, key) as? MacOriginWindows
  }

  private var routes = MacOriginRoutes()
  private let views = NSHashTable<SessionView>.weakObjects()
  private var opening = true

  private var live: [SessionView] { views.allObjects.filter { !$0.retired } }

  override func begin(in host: SessionView) {
    views.add(host)
    super.begin(in: host)
  }

  func join(_ host: SessionView) -> Bool {
    let owner = live.first { $0.session != nil }?.session
    guard opening || owner != nil else { return false }
    host.originStartupStorage = self
    views.add(host)
    if let owner { attach(host, to: owner) }
    return true
  }

  private func attach(_ host: SessionView, to owner: UnsafeMutableRawPointer) {
    guard
      let raw = exact_origin_view_join(
        owner, host.sessionId, Float(max(1, host.bounds.width)), Float(max(1, host.bounds.height)),
        Float(NSFont.systemFontSize), measureStyledTextMac)
    else {
      return host.presentRefusal(stringBytes { exact_session_error(owner, $0) })
    }
    host.mountPreparedOriginSession(raw)
  }

  override func mount(_ raw: UnsafeMutableRawPointer, first: UInt64) {
    opening = false
    defer { finishRoutes() }
    let open = live
    for view in open where view.sessionId != first && !view.retired {
      attach(view, to: raw)
    }
    guard let initial = open.first(where: { $0.sessionId == first && !$0.retired }) else {
      return exact_session_free(raw)
    }
    initial.mountPreparedOriginSession(raw)
  }

  override func refuse(_ message: String) {
    opening = false
    routes = MacOriginRoutes()
    for view in live { showRefusal(message, in: view) }
  }

  override func resume() {
    let open = live
    guard let raw = open.first(where: { $0.session != nil })?.session else { return }
    exact_origin_session_pump(raw)
    for view in open where !view.retired && view.session != nil { view.take() }
  }
}
