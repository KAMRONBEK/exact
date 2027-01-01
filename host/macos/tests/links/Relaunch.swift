import AppKit

// Return to the caller before the delegate replies, even on systems that run a modal loop.
final class ReviewApplication: NSApplication {
  var replies: [Bool] = []
  var activations = 0
  override var orderedWindows: [NSWindow] { super.orderedWindows.filter(\.isVisible) }

  override func terminate(_ sender: Any?) {
    let controller = NSDocumentController.shared
    if controller.hasEditedDocuments {
      controller.reviewUnsavedDocuments(
        withAlertTitle: nil, cancellable: true, delegate: self,
        didReviewAllSelector: #selector(reviewed), contextInfo: nil)
    } else {
      consultDelegate()
    }
  }

  @objc private func reviewed(
    _: NSDocumentController, approved: Bool, contextInfo: UnsafeMutableRawPointer?
  ) {
    if approved { consultDelegate() }
  }

  private func consultDelegate() {
    let review = (delegate as! ExactMacAppDelegate).applicationShouldTerminate(self)
    precondition(review == .terminateLater)
  }
  override func reply(toApplicationShouldTerminate approved: Bool) {
    replies.append(approved)
  }
}

// Let AppKit review an edited document. Answer the save sheet offscreen.
final class Draft: NSDocument {
  var answer: ((Bool) -> Void)?
  override func canClose(
    withDelegate delegate: Any, shouldClose selector: Selector?,
    contextInfo: UnsafeMutableRawPointer?
  ) {
    let receiver = delegate as! NSObject
    let callback = selector!
    typealias Reply =
      @convention(c) (
        NSObject, Selector, NSDocument, Bool, UnsafeMutableRawPointer?
      ) -> Void
    answer = {
      self.answer = nil
      unsafeBitCast(receiver.method(for: callback), to: Reply.self)(
        receiver, callback, self, $0, contextInfo)
    }
  }
}

// Give the actual handoff to the reader in this process.
private final class Process {
  var executableURL: URL?
  var arguments: [String]?
  var standardInput: FileHandle?
  func run() throws {
    precondition(dup2(standardInput!.fileDescriptor, STDIN_FILENO) == STDIN_FILENO)
  }
}

@MainActor final class ExactMacAppDelegate: NSObject, NSApplicationDelegate {
  let store = DeliveryHost()
  var review: (@MainActor (Bool) -> Void)?
  var sessionView: SessionView?
  var windows: [ExactWindow] = []
  enum MacPresentation { case restore, auxiliariesOnly }
  var start: MacPresentation?
  var started: Bool { start != nil }

  func startIfNeeded(
    presentation: MacPresentation, prepare: (ExactWindow, SessionView) -> Void = { _, _ in }
  ) {
    start = presentation
    if presentation == .restore {
      let window = open(primary: true)
      sessionView = window.sessionView
      prepare(window, sessionView!)
    }
  }

  func open(primary: Bool) -> ExactWindow {
    let window = ExactWindow(
      contentRect: NSRect(x: -20000, y: -20000, width: 300 + 30 * windows.count, height: 200),
      styleMask: [.titled, .miniaturizable], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    window.alphaValue = 0
    window.animationBehavior = .none
    let view = SessionView()
    view.isPrimaryWindow = primary
    window.sessionView = view
    window.contentView = view
    windows.append(window)
    return window
  }

  func reviewMacQuit(_ completion: @escaping @MainActor (Bool) -> Void)
    -> NSApplication.TerminateReply
  {
    review = completion
    return .terminateLater
  }

  var finalReply: NSApplication.TerminateReply = .terminateNow
  func finishQuit() -> NSApplication.TerminateReply { finalReply }
}

@MainActor final class DeliveryHost {
  static func attached(to app: ExactMacAppDelegate) -> DeliveryHost? { app.store }
  func readStaged(_ reply: @escaping @MainActor (Bool) -> Void) { reply(true) }
}

final class SessionView: NSView {
  var isPrimaryWindow = true
  let retired = false
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  func presentRefusal(_ reason: String) { fatalError(reason) }
}

final class ExactWindow: NSWindow {
  static let headless = false
  var sessionView: SessionView?
  var restored: NSRect?
  var actions: [String] = []
  // A prohibited application cannot own the system key window.
  var wasKey = false
  override var isKeyWindow: Bool { wasKey }
  override func makeKey() { actions.append("key") }
  override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
    frameRect
  }
  func saveFrame(_ key: String) {}
  func restoreFrame(_ key: String) -> NSRect? {
    NSRect(x: 23, y: 34, width: 450, height: 300)
  }
}

final class MacWorkspace: NSObject {
  let host: SessionView? = SessionView()
}

func exportRelaunchRecord(_: UnsafeMutableRawPointer) -> Data? { nil }
func restoreRelaunchRecord(_: ExactWindow, _: Data?) {}
func macSidebarWindowName(_: SessionView) -> String { "" }
private func relaunchSettingsRoot(_: SessionView) -> String? { nil }
@MainActor private func reopenAuxiliary(_ app: ExactMacAppDelegate, _ saved: RelaunchWindow)
  -> ExactWindow?
{
  let window = app.open(primary: false)
  saved.prepare(window, window.sessionView!)
  return window
}

@MainActor func clearMacReopen(_ window: ExactWindow) { window.actions.append("show") }
@MainActor func activateMacWindows() {
  (NSApp as! ReviewApplication).activations += 1
}
@MainActor func hideMacWindowIfKept(_ window: ExactWindow) -> Bool {
  window.actions.append("hide")
  return true
}

@MainActor private func checkRelaunch() throws {
  precondition(CommandLine.arguments.contains("--exact-background"))
  let application = ReviewApplication.shared as! ReviewApplication
  application.setActivationPolicy(.prohibited)
  var failed = false
  func check(_ ok: Bool, _ name: String) {
    print(name, ok ? "passed" : "failed")
    if !ok { failed = true }
  }

  let app = ExactMacAppDelegate()
  application.delegate = app
  let view = SessionView()
  requestMacRelaunch(view)
  app.review!(false)
  check(application.replies == [false], "cancel")
  application.terminate(nil)
  app.review!(true)
  check(application.replies == [false, true] && macRelaunchAfterQuit(app) == nil, "ordinary quit")
  requestMacRelaunch(view)
  app.review!(true)
  let restart = macRelaunchAfterQuit(app)
  check(application.replies == [false, true, true] && restart != nil, "approve")
  restart?()
  check(reopenMacUpdate(app) && app.start == .auxiliariesOnly, "empty handoff")

  app.finalReply = .terminateCancel
  requestMacRelaunch(view)
  app.review!(true)
  check(application.replies.last == false && macRelaunchAfterQuit(app) == nil, "final quit refusal")
  app.finalReply = .terminateNow

  func checkDocumentReview() {
    for approve in [false, true] {
      let draft = Draft()
      let controller = NSDocumentController.shared
      controller.addDocument(draft)
      draft.updateChangeCount(.changeDone)
      app.review = nil
      requestMacRelaunch(view)
      precondition(app.review == nil && draft.isDocumentEdited)
      draft.answer!(approve)
      if !approve {
        check(app.review == nil && controller.documents.contains(draft), "cancel document review")
        application.terminate(nil)
        draft.answer!(true)
      }
      app.review!(true)
      let restart = macRelaunchAfterQuit(app) != nil
      check(
        restart == approve,
        approve ? "approved document review" : "ordinary quit after document cancellation")
    }
  }
  checkDocumentReview()

  func closeWindows() {
    for window in app.windows {
      window.orderOut(nil)
      window.close()
    }
    app.windows = []
    app.sessionView = nil
  }

  func checkWindowOrder() {
    let main = app.open(primary: true)
    let back = app.open(primary: false)
    let middle = app.open(primary: false)
    _ = app.open(primary: false)
    for window in [back, middle, main] { window.orderFront(nil) }
    middle.wasKey = true
    func widths() -> [CGFloat] {
      application.orderedWindows.compactMap { $0 as? ExactWindow }.filter {
        app.windows.contains($0)
      }
      .map { $0.frame.width }
    }
    let order = widths()
    precondition(order == [300, 360, 330])
    requestMacRelaunch(view)
    app.review!(true)
    macRelaunchAfterQuit(app)!()
    closeWindows()
    precondition(reopenMacUpdate(app))
    check(widths() == order, "restored order")
    check(
      app.windows.filter { $0.actions == ["hide"] }.map { $0.frame.width } == [390], "hidden window"
    )
    check(application.activations == 1 && !application.isActive, "activate once")
    check(
      app.windows.filter { $0.actions.contains("key") }.map { $0.frame.width } == [360],
      "key window")
    closeWindows()
  }
  checkWindowOrder()

  let frame = NSRect(x: -20000, y: -20000, width: 350, height: 250)
  let window = app.open(primary: true)
  defer { closeWindows() }
  let workspace = MacWorkspace()
  for (minimized, hidden, actions) in [
    (false, true, ["hide"]), (false, false, ["show"]), (true, false, []),
  ] {
    let data = try PropertyListSerialization.data(
      fromPropertyList: [
        "primary": true, "key": false,
        "frame": [[frame.minX, frame.minY], [frame.width, frame.height]],
        "miniaturized": minimized, "hidden": hidden, "name": "",
      ], format: .binary, options: 0)
    let saved = try PropertyListDecoder().decode(RelaunchWindow.self, from: data)
    window.actions = []
    saved.prepare(window, view)
    if hidden {
      workspace.install(in: window)
      check(window.frame == frame, "workspace frame")
    }
    _ = saved.show(window)
    check(window.actions == actions, "presentation \(actions)")
  }
  let deadline = Date(timeIntervalSinceNow: 10)
  while !window.isMiniaturized && Date() < deadline {
    _ = RunLoop.main.run(mode: .default, before: deadline)
  }
  check(window.isMiniaturized && !window.isVisible && !application.isActive, "minimized")
  if failed { exit(1) }
}

try MainActor.assumeIsolated { try checkRelaunch() }
