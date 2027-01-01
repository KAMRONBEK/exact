import AppKit

// The next process gets only the windows of this quit. Normal launches and
// recovery after a failed start never replay this handoff.
private struct RelaunchWindow: Codable {
  let primary: Bool
  let key: Bool
  let frame: NSRect
  let miniaturized: Bool
  let hidden: Bool
  let name: String
  let settingsRoot: String?
  let record: Data?

  @MainActor init?(_ window: NSWindow) {
    guard let window = window as? ExactWindow, let host = window.sessionView,
      !host.retired, let raw = host.session
    else { return nil }
    primary = host.isPrimaryWindow
    key = window.isKeyWindow
    frame = window.frame
    miniaturized = window.isMiniaturized
    hidden = !window.isVisible && !miniaturized
    name = macSidebarWindowName(host)
    // Reusing Settings compares its original request with the new one, even on a subpage.
    settingsRoot = relaunchSettingsRoot(host)
    // Signed builds use a direct session, so the snapshot is ready before teardown.
    record = exportRelaunchRecord(raw)
  }

  @MainActor func prepare(_ window: ExactWindow, _ host: SessionView) {
    window.restored = frame
    window.setFrame(frame, display: false)
    restoreRelaunchRecord(window, record)
  }

  @MainActor func show(_ window: ExactWindow?) -> ExactWindow? {
    guard let window, !ExactWindow.headless else { return nil }
    if hidden, hideMacWindowIfKept(window) { return nil }
    if miniaturized {
      window.miniaturize(nil)
      return nil
    }
    clearMacReopen(window)
    window.orderFront(nil)
    return window
  }
}

private enum MacRelaunch {
  case checking, quitting

  static let key = unsafeBitCast(MacRelaunch.self, to: UnsafeRawPointer.self)
  static let flag = "-ExactRelaunch"

  @MainActor static func set(_ app: ExactMacAppDelegate, _ state: MacRelaunch?) {
    objc_setAssociatedObject(app, key, state, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  @MainActor static func state(_ app: ExactMacAppDelegate) -> MacRelaunch? {
    objc_getAssociatedObject(app, key) as? MacRelaunch
  }
}

var macRestoringUpdate: Bool { CommandLine.arguments.dropFirst().first == MacRelaunch.flag }

@MainActor func requestMacRelaunch(_ view: SessionView) {
  guard let app = NSApp.delegate as? ExactMacAppDelegate,
    MacRelaunch.state(app) == nil
  else { return }
  guard let host = DeliveryHost.attached(to: app) else {
    view.presentRefusal("relaunch() needs a working signed update store.")
    return
  }
  // Coalesce presses while checking. An unrelated quit must still exit normally.
  MacRelaunch.set(app, .checking)
  host.readStaged { [weak view] staged in
    guard staged, let view, !view.retired, DeliveryHost.attached(to: app) === host else {
      MacRelaunch.set(app, nil)
      return
    }
    // AppKit can return from terminate before consulting the app delegate. Ask the
    // document controller directly so we also hear when a save sheet cancels quit.
    let documents = NSDocumentController.shared
    if documents.hasEditedDocuments {
      documents.reviewUnsavedDocuments(
        withAlertTitle: nil, cancellable: true, delegate: app,
        didReviewAllSelector: #selector(app.reviewedForRelaunch), contextInfo: nil)
    } else {
      app.quitForRelaunch()
    }
  }
}

extension ExactMacAppDelegate {
  @MainActor @objc fileprivate func reviewedForRelaunch(
    _: NSDocumentController, approved: Bool, contextInfo: UnsafeMutableRawPointer?
  ) {
    if approved {
      quitForRelaunch()
    } else {
      MacRelaunch.set(self, nil)
    }
  }

  @MainActor fileprivate func quitForRelaunch() {
    MacRelaunch.set(self, .quitting)
    NSApp.terminate(nil)
  }
}

@MainActor func macQuitReply(_ app: ExactMacAppDelegate, _ reply: NSApplication.TerminateReply)
  -> NSApplication.TerminateReply
{
  if reply == .terminateCancel, MacRelaunch.state(app) == .quitting { MacRelaunch.set(app, nil) }
  return reply
}

/// The folder that this launch named for its collection. The next one opens the same rows.
private var collectionFolder: [String] {
  let arguments = ProcessInfo.processInfo.arguments
  guard let flag = arguments.firstIndex(of: "--exact-origin-dir"), flag + 1 < arguments.count
  else { return [] }
  return Array(arguments[flag...flag + 1])
}

@MainActor func macRelaunchAfterQuit(_ app: ExactMacAppDelegate) -> (() -> Void)? {
  guard MacRelaunch.state(app) == .quitting,
    let executable = Bundle.main.executableURL
  else { return nil }
  MacRelaunch.set(app, nil)
  // Keep hidden windows even when AppKit leaves them out of the stacking order.
  let ordered = NSApp.orderedWindows
  let listed = Set(ordered)
  let all = ordered + NSApp.windows.filter { !listed.contains($0) }
  let windows = all.compactMap { RelaunchWindow($0) }
  return {
    do {
      // Use an anonymous file so a large set of windows cannot block on pipe capacity.
      let bytes = try PropertyListEncoder().encode(windows)
      guard let file = tmpfile() else { throw CocoaError(.fileWriteUnknown) }
      defer { fclose(file) }
      let input = FileHandle(fileDescriptor: fileno(file), closeOnDealloc: false)
      try input.write(contentsOf: bytes)
      try input.seek(toOffset: 0)
      let next = Process()
      next.executableURL = executable
      next.arguments =
        [MacRelaunch.flag] + (ExactWindow.headless ? ["--exact-background"] : []) + collectionFolder
      next.standardInput = input
      try next.run()
    } catch {
      NSLog("Exact could not relaunch. Open the app again. %@", error.localizedDescription)
    }
  }
}

@MainActor func reopenMacUpdate(_ app: ExactMacAppDelegate) -> Bool {
  var info = stat()
  guard macRestoringUpdate, fstat(STDIN_FILENO, &info) == 0,
    info.st_mode & S_IFMT == S_IFREG, info.st_nlink == 0, info.st_uid == geteuid()
  else { return false }
  do {
    let input = FileHandle.standardInput
    let data = try input.readToEnd() ?? Data()
    let windows = try PropertyListDecoder().decode([RelaunchWindow].self, from: data)
    if let main = windows.first(where: { $0.primary }) {
      app.startIfNeeded(presentation: .restore, prepare: main.prepare)
    } else {
      app.startIfNeeded(presentation: .auxiliariesOnly)
    }
    var front: ExactWindow?
    var key: ExactWindow?
    for saved in windows.reversed() {
      let window =
        saved.primary ? app.sessionView?.window as? ExactWindow : reopenAuxiliary(app, saved)
      guard let shown = saved.show(window) else { continue }
      front = shown
      if saved.key { key = shown }
    }
    if let focus = key ?? front {
      activateMacWindows()
      focus.makeKey()
    }
    return app.started
  } catch {
    NSLog("Exact could not restore the windows. %@", error.localizedDescription)
    return false
  }
}
