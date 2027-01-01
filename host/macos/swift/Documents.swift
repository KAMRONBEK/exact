import AppKit

/// A file owns its edit history and URL independently of the library that exported it.
/// NSDocument supplies coordinated saves, the unsaved-dot indicator and close review.
@objc(ExactTextDocument)
final class ExactTextDocument: NSDocument {
  private var initialText = ""
  private weak var editor: NSTextView?

  override class var autosavesInPlace: Bool { true }

  override func read(from data: Data, ofType typeName: String) throws {
    let text = try MacTextFile.read(data)
    if let editor {
      editor.string = text
    } else {
      initialText = text
    }
  }

  override func data(ofType typeName: String) throws -> Data {
    Data((editor?.string ?? initialText).utf8)
  }

  override func makeWindowControllers() {
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 720, height: 580),
      styleMask: [.titled, .closable, .miniaturizable, .resizable],
      backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.isRestorable = true
    window.tabbingMode = .automatic
    window.contentMinSize = NSSize(width: 320, height: 200)
    window.center()
    let scroll = NSTextView.scrollableTextView()
    guard let text = scroll.documentView as? NSTextView else {
      preconditionFailure("NSTextView.scrollableTextView needs an editor")
    }
    text.isRichText = false
    text.setAccessibilityLabel("Document text")
    text.allowsUndo = true
    text.usesFindPanel = true
    text.textContainerInset = NSSize(width: 18, height: 14)
    text.font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    text.string = initialText
    initialText = ""
    editor = text
    window.contentView = scroll
    window.initialFirstResponder = text
    addWindowController(NSWindowController(window: window))
  }

  static func installCommands() {
    guard Bundle.main.object(forInfoDictionaryKey: "ExactWorkspace") != nil,
      let main = NSApp.mainMenu
    else { return }
    func section(_ name: String, at index: Int) -> NSMenu {
      let title = macMenuTitle(name)
      if let menu = main.items.first(where: { $0.title == title })?.submenu { return menu }
      let item = macMenuSection(name, title: title)
      main.insertItem(item, at: index)
      return item.submenu!
    }
    @discardableResult
    func add(_ menu: NSMenu, _ title: String, _ action: Selector, _ key: String = "") -> NSMenuItem
    {
      menu.addItem(withTitle: macMenuTitle(title), action: action, keyEquivalent: key)
    }
    let file = section("File", at: 1)
    let open = add(file, "Open…", #selector(NSDocumentController.openDocument(_:)), "o")
    open.target = NSDocumentController.shared
    add(file, "New Document from Selection", #selector(SessionView.copySelectionToDocument(_:)))
    add(file, "Save", #selector(NSDocument.save(_:)), "s")
    add(file, "Save As…", #selector(NSDocument.saveAs(_:)), "S")
    let view = section("View", at: main.items.count - 1)
    add(view, "Table View", #selector(SessionView.toggleWorkspaceTable(_:)), "2")
    add(view, "Focus Editor", #selector(SessionView.focusWorkspaceEditor(_:)), "3")
    add(view, "Reset Pane Widths", #selector(SessionView.resetWorkspacePanes(_:)))
  }
}

extension SessionView {
  fileprivate var workspace: MacWorkspace? { workspaceStorage as? MacWorkspace }

  func validateWorkspaceItem(_ item: NSMenuItem) -> Bool {
    guard let workspace, appOpenDialogsCount(self) == 0 else { return false }
    switch item.action {
    case #selector(toggleWorkspaceTable(_:)):
      item.state = workspace.showingTable ? .on : .off
      return true
    case #selector(copySelectionToDocument(_:)):
      return workspace.hasEditor && macDraftReady(self)
    case #selector(focusWorkspaceEditor(_:)):
      return workspace.hasEditor
    default:
      return true
    }
  }

  @objc func resetWorkspacePanes(_ sender: Any?) {
    workspace?.resetPanes()
  }

  @objc func focusWorkspaceEditor(_ sender: Any?) {
    if let workspace { _ = workspace.focus(workspace.options.documentField) }
  }

  @objc func toggleWorkspaceTable(_ sender: Any?) {
    workspace?.toggleTable()
  }

  func documentSelection() -> (title: String?, body: String)? {
    // A change handler can start a checkpoint. Retrying automatically could copy another note.
    guard let workspace, appOpenDialogsCount(self) == 0, workspace.hasEditor,
      macDraftReady(self), commitActiveFieldDraft(), macDraftReady(self),
      let body = workspace.text(workspace.options.documentField)
    else { return nil }
    return (workspace.text(workspace.options.documentTitle), body)
  }

  @objc func copySelectionToDocument(_ sender: Any?) {
    guard let selection = documentSelection() else { return NSSound.beep() }
    do {
      let controller = NSDocumentController.shared
      let document = try controller.makeUntitledDocument(ofType: "public.plain-text")
      try document.read(from: Data(selection.body.utf8), ofType: "public.plain-text")
      if let title = selection.title, !title.isEmpty {
        document.displayName = title
      }
      controller.addDocument(document)
      document.makeWindowControllers()
      document.updateChangeCount(.changeDone)
      showMacDocument(document)
    } catch {
      NSApp.presentError(error)
    }
  }
}

extension MacWorkspace: NSWindowDelegate {
  func install(in window: ExactWindow) {
    if window.delegate == nil { window.delegate = self }
    if host?.isPrimaryWindow == true && !ExactWindow.headless {
      if !macRestoringUpdate, let saved = window.restoreFrame(Self.frameName) {
        window.setFrame(saved, display: false)
      }
      for change in [NSWindow.didMoveNotification, NSWindow.didResizeNotification] {
        NotificationCenter.default.addObserver(
          self, selector: #selector(saveFrame), name: change, object: window)
      }
    }
  }

  private static let frameName = "Exact Main Workspace"

  @objc private func saveFrame(_ change: Notification) {
    (change.object as? ExactWindow)?.saveFrame(Self.frameName)
  }

  func windowShouldClose(_ sender: NSWindow) -> Bool {
    guard let window = sender as? ExactWindow else { return true }
    let review = Self.review(windows: [window]) { [weak window] ok in
      if ok { window?.close() }
    }
    return review == .terminateNow
  }

  static func review(
    windows: [ExactWindow], quitting: Bool = false, completion: @escaping @MainActor (Bool) -> Void
  )
    -> NSApplication.TerminateReply
  {
    // A window with a document has its own review.
    let workspaces = windows.filter {
      $0.windowController == nil && $0.sessionView?.retired == false
    }
    .compactMap(\.sessionView?.workspace)
    guard !workspaces.contains(where: \.waitingForReview) else { return .terminateCancel }
    return review(workspaces, quitting: quitting, deadline: .now() + 2, completion: completion)
  }

  // AppKit can hold the main dispatch queue while it waits for a quit reply.
  private static func retry(_ action: @escaping @MainActor () -> Void) {
    let timer = Timer(fire: Date().addingTimeInterval(0.01), interval: 0, repeats: false) { _ in
      MainActor.assumeIsolated { action() }
    }
    for mode in [RunLoop.Mode.common, .modalPanel] { RunLoop.main.add(timer, forMode: mode) }
  }

  private static func review(
    _ workspaces: [MacWorkspace], quitting: Bool, deadline: DispatchTime,
    completion: @escaping @MainActor (Bool) -> Void
  ) -> NSApplication.TerminateReply {
    // A keystroke can be in flight before the first unsaved indicator appears.
    let candidates = workspaces.compactMap(\.host)
    let windows = candidates.compactMap(\.window)
    guard windows.count == workspaces.count, !candidates.contains(where: \.retired)
    else { return .terminateCancel }
    guard candidates.allSatisfy({ $0.commitActiveFieldDraft() && macDraftReady($0) }) else {
      if DispatchTime.now() < deadline && !candidates.contains(where: macWorkspaceComposing) {
        for workspace in workspaces { workspace.waitingForReview = true }
        retry {
          for host in candidates { host.take() }
          for workspace in workspaces { workspace.waitingForReview = false }
          let result = review(
            workspaces, quitting: quitting, deadline: deadline, completion: completion)
          if result != .terminateLater { completion(result == .terminateNow) }
        }
        return .terminateLater
      }
      let warning = NSAlert()
      warning.messageText = "The edit is still in progress"
      warning.informativeText = "Finish typing and let the current save complete before closing."
      warning.runModal()
      return .terminateCancel
    }
    let dirty = candidates.filter { $0.window?.isDocumentEdited == true }
    guard !dirty.isEmpty else { return .terminateNow }
    let resumeEditing = pauseForReview(workspaces, candidates)
    func stillOpen() -> Bool {
      zip(candidates, windows).allSatisfy { !$0.retired && $0.window === $1 }
    }
    guard let choices = MacReview(dirty, choose: { $0.workspace?.choice() ?? .cancel }),
      stillOpen(),
      windows.allSatisfy({ window in
        guard let sheet = window.attachedSheet else { return true }
        return quitting && !sheet.preventsApplicationTerminationWhenModal
      })
    else {
      resumeEditing()
      return .terminateCancel
    }
    // The sheets block new edits in every reviewed window, including the clean ones.
    let sheets = windows.map { window in
      let sheet = ReviewSheet(saving: !choices.saves.isEmpty)
      if window.attachedSheet != nil {
        // A normal sheet would wait behind the alert that allowed Quit.
        window.beginCriticalSheet(sheet)
      } else {
        window.beginSheet(sheet)
      }
      return sheet
    }
    func cancelled() -> Bool { sheets.contains(where: \.cancelled) }
    func finish(_ failure: String?) {
      for (window, sheet) in zip(windows, sheets) { window.endSheet(sheet) }
      if let failure {
        resumeEditing()
        let warning = NSAlert()
        warning.messageText = failure
        warning.informativeText = "The window will stay open. Save your changes or try again."
        warning.runModal()
        completion(false)
      } else if cancelled() {
        resumeEditing()
        completion(false)
      } else {
        completion(true)
        if quitting {
          // A discarded draft must not autosave while AppKit finishes quitting.
          RunLoop.main.perform(inModes: [.default]) {
            MainActor.assumeIsolated { resumeEditing() }
          }
        } else {
          resumeEditing()
        }
      }
    }
    save(choices.saves, cancelled: cancelled) { saved in
      if cancelled() { return finish(nil) }
      guard saved && stillOpen() else { return finish("Couldn’t save this draft") }
      var remaining = choices.discards.count
      guard remaining > 0 else { return finish(nil) }
      for sheet in sheets { sheet.discarding() }
      var success = true
      for host in choices.discards {
        discardMacDraft(host) { ok in
          success = success && ok
          remaining -= 1
          if remaining == 0 { finish(success ? nil : "Couldn’t discard this draft") }
        }
      }
    }
    return .terminateLater
  }

  private static func pauseForReview(_ workspaces: [MacWorkspace], _ candidates: [SessionView])
    -> @MainActor () -> Void
  {
    // Keep periodic saves from racing the user's choices in the modal loop.
    let clocks = candidates.map(\.wakeStorage)
    for workspace in workspaces { workspace.waitingForReview = true }
    for host in candidates {
      cancelAppClock(host)
      pauseMacDraft(host, true)
    }
    return {
      for workspace in workspaces { workspace.waitingForReview = false }
      for (host, clock) in zip(candidates, clocks) where !host.retired {
        host.wakeStorage = clock
        pauseMacDraft(host, false)
        rearmAppClock(host)
      }
    }
  }

  private final class ReviewSheet: NSPanel {
    private let label = NSTextField(labelWithString: "Saving changes…")
    private(set) var cancelled = false

    init(saving: Bool) {
      super.init(
        contentRect: NSRect(x: 0, y: 0, width: 300, height: 62),
        styleMask: [.titled], backing: .buffered, defer: false)
      label.frame = NSRect(x: 20, y: 20, width: 174, height: 22)
      contentView?.addSubview(label)
      if saving {
        let cancel = NSButton(title: "Cancel", target: self, action: #selector(stopSaving))
        cancel.keyEquivalent = "\u{1b}"
        cancel.frame = NSRect(x: 194, y: 15, width: 90, height: 32)
        contentView?.addSubview(cancel)
      } else {
        discarding()
      }
    }

    @objc private func stopSaving() { cancelled = true }

    func discarding() {
      label.stringValue = "Discarding changes…"
      for button in contentView?.subviews ?? [] where button is NSButton {
        button.removeFromSuperview()
      }
    }
  }

  static func save(
    _ hosts: [SessionView], cancelled: @escaping @MainActor () -> Bool = { false },
    completion: @escaping @MainActor (Bool) -> Void
  ) {
    guard !hosts.isEmpty else { return completion(true) }
    var started = [(SessionView, UInt64)]()
    func settle() {
      for (host, _) in started { host.take() }
      var saved =
        started.count == hosts.count && !cancelled()
        && !started.contains { workspaceSaveStopped($0.0) }
      if saved && !started.allSatisfy({ workspaceSaveSettled($0.0) }) {
        return retry(settle)
      }
      for (host, revision) in started {
        let ok = endWorkspaceSave(host)
        saved =
          saved && ok && host.snapshot.map { $0.header.revision > revision } == true
          && host.window?.isDocumentEdited == false
      }
      completion(saved)
    }
    for host in hosts {
      guard let name = macSaveButton, let revision = host.snapshot?.header.revision else { break }
      let ids = host.testIds.filter { macSameUTF8($0.value, name) }
      guard ids.count == 1, let id = ids.first?.key, beginWorkspaceSave(host) else { break }
      guard host.performAccessiblePress(id) else {
        _ = endWorkspaceSave(host)
        break
      }
      started.append((host, revision))
    }
    retry(settle)
  }

  static func saveBeforeLeaving(
    _ host: SessionView, completion: @escaping @MainActor (Bool) -> Void
  ) {
    guard let window = host.window, let workspace = host.workspace, !workspace.waitingForReview
    else { return completion(false) }
    func finish(_ saved: Bool, cancelled: Bool = false) {
      if saved || cancelled { return completion(saved && !cancelled) }
      // AppKit still has the preceding sheet attached during its reply. Keep
      // the move pending until the user acknowledges the failed save.
      DispatchQueue.main.async {
        guard !host.retired, host.window === window else { return completion(false) }
        let warning = NSAlert()
        warning.messageText = "Couldn’t save this draft"
        warning.informativeText = "The editor will stay open. Save your changes or try again."
        warning.beginSheetModal(for: window) { _ in completion(false) }
      }
    }
    guard host.commitActiveFieldDraft(), macDraftReady(host) else { return finish(false) }
    let resumeEditing = pauseForReview([workspace], [host])
    let sheet = ReviewSheet(saving: true)
    window.beginSheet(sheet)
    func cancelled() -> Bool { sheet.cancelled }
    save([host], cancelled: cancelled) { saved in
      window.endSheet(sheet)
      resumeEditing()
      finish(saved, cancelled: sheet.cancelled)
    }
  }

  private func choice() -> MacReview<SessionView>.Choice {
    guard let window = host?.window else { return .cancel }
    window.makeKeyAndOrderFront(nil)
    let alert = draftAlert(closing: true, save: macSaveButton != nil)
    let response = alert.runModal()
    if macSaveButton == nil { return response == .alertSecondButtonReturn ? .discard : .cancel }
    switch response {
    case .alertFirstButtonReturn: return .save
    case .alertThirdButtonReturn: return .discard
    default: return .cancel
    }
  }
}

extension ExactMacAppDelegate {
  func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

  // The primary app window already supplies a starting point for opening documents.
  func applicationShouldOpenUntitledFile(_ sender: NSApplication) -> Bool { false }
}
