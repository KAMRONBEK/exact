import AppKit

@objc(ExactWindowRestoration)
@MainActor final class MacWindowRecord: NSObject, NSWindowRestoration {
  static let key = unsafeBitCast(MacWindowRecord.self, to: UnsafeRawPointer.self)
  static let primary = NSUserInterfaceItemIdentifier("exact.primary")
  static let field = "exact.window"
  var pending: Data?
  var saved: Data?
  var primaryWindow: ExactWindow?
  var auxiliaries: [ExactWindow] = []
  var ready = false

  static func state(_ object: NSObject) -> MacWindowRecord {
    if let record = objc_getAssociatedObject(object, key) as? MacWindowRecord { return record }
    let record = MacWindowRecord()
    objc_setAssociatedObject(object, key, record, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return record
  }

  static func restoreWindow(
    withIdentifier identifier: NSUserInterfaceItemIdentifier, state coder: NSCoder,
    completionHandler: @escaping (NSWindow?, Error?) -> Void
  ) {
    guard macRestoreWindows, !macRestoringUpdate, let app = NSApp.delegate as? ExactMacAppDelegate
    else {
      completionHandler(nil, nil)
      return
    }
    let main = identifier == primary
    guard main || (macosHasMultiWindow && identifier.rawValue.hasPrefix("exact.blank.")) else {
      completionHandler(nil, nil)
      return
    }
    if main, app.sessionView != nil {
      completionHandler(nil, nil)
      return
    }
    // AppKit needs the window during restoration. Mount the session after it
    // delivers the launch URL, which can claim the primary even at "/".
    let window = ExactWindow(
      title: macAppName, contentRect: ExactWindow.openingRect,
      style: [.titled, .closable, .miniaturizable, .resizable], named: main)
    window.identifier = identifier
    enableMacRestoration(window, primary: main)
    if coder.containsValue(forKey: field) {
      state(window).pending = coder.decodeObject(of: NSData.self, forKey: field) as Data?
    }
    let record = state(app)
    if main { record.primaryWindow = window } else { record.auxiliaries.append(window) }
    if record.ready { finishMacRestoration(app) }
    completionHandler(window, nil)
  }
}

@MainActor func waitsForMacRestoration(_ app: ExactMacAppDelegate) -> Bool { macRestoreWindows }

@MainActor func restoredMacPrimary(_ app: ExactMacAppDelegate, _ incoming: String?) -> ExactWindow?
{
  guard macRestoreWindows else { return nil }
  let state = MacWindowRecord.state(app)
  guard let window = state.primaryWindow else { return nil }
  state.primaryWindow = nil
  if incoming != nil {
    MacWindowRecord.state(window).pending = nil
    window.setContentSize(ExactWindow.openingRect.size)
    window.center()
    if window.isMiniaturized { window.deminiaturize(nil) }
  }
  return window
}

@MainActor func finishMacRestoration(_ app: ExactMacAppDelegate) {
  guard macRestoreWindows else { return }
  let state = MacWindowRecord.state(app)
  state.ready = true
  if state.primaryWindow != nil {
    app.startIfNeeded(presentation: .restore)
  } else if !state.auxiliaries.isEmpty {
    app.startIfNeeded(presentation: .auxiliariesOnly)
  }
  let windows = state.auxiliaries
  state.auxiliaries.removeAll()
  for window in windows { reopenMacWindow(app, window) }
}

@MainActor func enableMacRestoration(_ window: ExactWindow, primary: Bool) {
  guard macRestoreWindows else { return }
  if window.identifier == nil {
    window.identifier =
      primary ? MacWindowRecord.primary : .init("exact.blank." + UUID().uuidString)
  }
  window.restorationClass = MacWindowRecord.self
  window.isRestorable = true
}

extension ExactWindow {
  override func encodeRestorableState(with coder: NSCoder, backgroundQueue queue: OperationQueue) {
    super.encodeRestorableState(with: coder, backgroundQueue: queue)
    guard isRestorable else { return }
    let record = MacWindowRecord.state(self)
    if let saved = record.saved ?? record.pending {
      if !saved.isEmpty { coder.encode(saved, forKey: MacWindowRecord.field) }
    } else {
      guard let view = sessionView, !view.retired, let raw = view.session else { return }
      let reply = MacWindowReply(raw)
      let field = MacWindowRecord.field
      queue.addOperation {
        reply.ready.wait()
        if let bytes = reply.bytes { coder.encode(bytes, forKey: field) }
      }
    }
  }
}

@MainActor func restoreMacValues(_ host: SessionView, _ raw: UnsafeMutableRawPointer) {
  guard let win = host.window as? ExactWindow,
    let record = objc_getAssociatedObject(win, MacWindowRecord.key) as? MacWindowRecord
  else { return }
  guard let bytes = record.pending, !waitingForLogin(raw) else { return }
  record.pending = nil
  guard !bytes.isEmpty else {
    NSLog("Exact refused an empty window record.")
    return
  }
  let ok = bytes.withUnsafeBytes {
    restoreMacRecord(raw, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
  }
  if !ok {
    let reason = macCoreOffMain ? "The worker queue is full." : host.sessionError()
    NSLog("Exact refused saved window. %@", reason)
  }
}

@MainActor func invalidateMacValues(_ host: SessionView) {
  guard let win = host.window, win.isRestorable else { return }
  MacWindowRecord.state(win).saved = nil
  win.invalidateRestorableState()
}
