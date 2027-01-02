import AppKit

@MainActor
enum MacAccountStartup {
  static func begin(in view: SessionView) {
    guard let window = view.window as? ExactWindow, let host = origin(under: view) else { return }
    view.originStartupStorage = host
    host.onMount = { [weak window, pictures = host.entries.showPictures] raw in
      guard let window, let old = window.sessionView, !old.retired else {
        if let raw { exact_session_free(raw) }
        return
      }
      replace(old, in: window, at: "/", with: raw, pictures: pictures)
      scheduleAccountStreamFrame(window.sessionView)
    }
    host.onRefusal = { [weak window] in window?.sessionView?.presentRefusal($0) }
    host.onUpdate = { [weak window] in
      window?.sessionView?.take()
      scheduleAccountStreamFrame(window?.sessionView)
    }
    host.onAuthorize = { [weak window] url, callback, done in
      guard let current = window?.sessionView, !current.retired else { return done(1, nil) }
      accountOriginAuthorize(current, url, callback, done)
    }
    host.begin()
  }

  /// The app's origin, which has not begun, with its entries as `adapt` leaves them. An app whose
  /// signature gives it no Keychain group of its own has none, and `view` says so.
  static func origin(
    under view: SessionView, _ adapt: (inout AccountOriginEntries) -> Void = { _ in }
  ) -> AccountOriginHost? {
    guard let id = Bundle.main.bundleIdentifier, MacAccountSigning.allows(id) else {
      let label = NSTextField(wrappingLabelWithString: macAccountSigningRemedy)
      label.frame = view.bounds.insetBy(dx: 20, dy: 20)
      label.autoresizingMask = [.width, .height]
      view.originStartupStorage = label
      view.addSubview(label)
      view.presentRefusal(macAccountSigningRemedy)
      return nil
    }
    let size = view.bounds.size
    let support = NSHomeDirectory() + "/Library/Application Support/" + id
    var entries = AccountOriginEntries.linked(
      record: accountOriginRecord(), support: support, appId: id,
      viewport: (Float(size.width), Float(size.height), Float(NSFont.systemFontSize)),
      measure: measurePlainTextMac)
    adapt(&entries)
    return AccountOriginHost(
      entries: entries, planPath: { Bundle.main.path(forResource: "origin", ofType: "plan") ?? "" },
      isActive: { NSApp.isActive },
      protectedData: NSApplication.didBecomeActiveNotification,
      becameActive: NSApplication.didBecomeActiveNotification)
  }

  /// Puts a new page in the place of `old`, which shows `raw` from `url` on, or nothing.
  static func replace(
    _ old: SessionView, in window: ExactWindow, at url: String, with raw: UnsafeMutableRawPointer?,
    pictures: ((AnyObject) -> Void)?
  ) {
    // A retired view may still own a field editor, a draft and a pending sheet.
    old.teardownForTermination()
    let next = SessionView(
      planData: Data(), startURL: url, frame: old.frame, sessionId: old.sessionId,
      isPrimary: old.isPrimaryWindow)
    next.originStartupStorage = old.originStartupStorage
    pictures?(next)
    next.autoresizingMask = [.width, .height]
    next.appearance = old.appearance
    placeMacPage(window, next)
    window.sessionView = next
    window.initialFirstResponder = next
    if next.isPrimaryWindow {
      (NSApp.delegate as? ExactMacAppDelegate)?.replacePrimarySession(next)
    }
    next.isWindowKey = window.isKeyWindow
    if let raw { next.mountPreparedOriginSession(raw) }
  }
}

@MainActor private func scheduleAccountStreamFrame<T>(_ view: @autoclosure () -> T?) {}
