import AppKit
import ExactModules

/// Saves the document of one window. AppKit chooses when to save and tracks unsaved edits.
@MainActor
public protocol ExactDocumentWriter: AnyObject, Sendable {
  associatedtype Snapshot: Sendable

  /// Copy what the next save needs. Edits made after this call belong to a later save.
  func snapshot() throws -> Snapshot

  /// Write a whole package. This runs away from the main actor and must not wait for it.
  nonisolated func write(_ snapshot: Snapshot, to package: ExactDocumentPackage) async throws
}

/// The package that one save produces. It replaces the saved one after the write returns.
public struct ExactDocumentPackage: Sendable {
  /// An empty folder to fill.
  public let url: URL
  /// The package as last saved. Read it only during the write.
  public let saved: URL?
  fileprivate let linked: Bool

  /// Bring an unchanged file over from the saved package. `path` is relative to the package.
  /// Returns false when the saved package does not have it, and throws for a folder or a path that
  /// leads out of the package.
  public func keep(_ path: String) throws -> Bool {
    let parts = path.split(separator: "/", omittingEmptySubsequences: false)
    guard parts.allSatisfy({ !["", ".", ".."].contains($0) }) else { throw refused(path) }
    guard let saved = saved?.resolvingSymlinksInPath() else { return false }
    let files = FileManager.default
    let old = saved.appendingPathComponent(path).resolvingSymlinksInPath()
    guard old.pathComponents.starts(with: saved.pathComponents) else { throw refused(path) }
    var folder: ObjCBool = false
    guard files.fileExists(atPath: old.path, isDirectory: &folder) else { return false }
    if folder.boolValue { throw refused(path) }
    let new = url.appendingPathComponent(path)
    try files.createDirectory(
      at: new.deletingLastPathComponent(), withIntermediateDirectories: true)
    // A document saved under another name must not share its files with the first one.
    if linked, (try? files.linkItem(at: old, to: new)) != nil { return true }
    try? files.removeItem(at: new)
    try files.copyItem(at: old, to: new)
    return true
  }

  private func refused(_ path: String) -> Error {
    let reason = "keep needs the relative path of a file in the saved package, not \"\(path)\""
    return CocoaError(.fileWriteInvalidFileName, userInfo: [NSLocalizedDescriptionKey: reason])
  }
}

/// The window that edits a document. The host commits its focused field and pending turns.
@MainActor
public protocol ExactDocumentEditor: NSView {
  /// Returns true once Swift has every edit made in the window.
  func commitDocumentEdits() -> Bool
  /// Adopt the document's title and commands.
  func documentOpened()
}

extension ExactModuleContext {
  /// Give this window a document, saved at `url` or not saved yet. Call
  /// `updateChangeCount(.changeDone)` on the result after each edit.
  public func openDocument(_ writer: some ExactDocumentWriter, at url: URL? = nil) throws
    -> NSDocument
  {
    guard let editor = displayView as? any ExactDocumentEditor, let window = editor.window else {
      throw ModuleCallError.declaredRefusal(reason: "A document needs an open window")
    }
    let old = window.windowController?.document as? ExactPackageDocument
    guard old?.replaceable != false else { throw ModuleCallError.busy(resource: "document") }
    let document = try ExactPackageDocument(editor, saved: url) { [weak writer] in
      guard let writer else { throw CocoaError(.userCancelled) }
      let snapshot = try writer.snapshot()
      return { try await writer.write(snapshot, to: $0) }
    }
    let controller = window.windowController ?? NSWindowController(window: window)
    document.addWindowController(controller)
    old?.close()
    NSDocumentController.shared.addDocument(document)
    editor.documentOpened()
    return document
  }
}

private final class ExactPackageDocument: NSDocument {
  typealias Write = @Sendable (ExactDocumentPackage) async throws -> Void

  private struct Kind {
    let type: String, name: String, suffix: String

    init() throws {
      let types = Bundle.main.object(forInfoDictionaryKey: "UTExportedTypeDeclarations")
      guard let row = (types as? [[String: Any]])?.first,
        let type = row["UTTypeIdentifier"] as? String,
        let name = row["UTTypeDescription"] as? String,
        let tags = row["UTTypeTagSpecification"] as? [String: [String]],
        let suffix = tags["public.filename-extension"]?.first
      else { throw ModuleCallError.declaredRefusal(reason: "Set host.macos.document in app.json") }
      (self.type, self.name, self.suffix) = (type, name, suffix)
    }
  }

  private enum Step {
    case write, autosaveWrite, panel, autosave, save, close

    /// Whether AppKit can ask for `next` to carry out this step. An autosave asks for its write
    /// in a later turn and holds the file until then, so no other write may come between.
    func asks(for next: Step) -> Bool {
      switch self {
      case .write, .autosaveWrite: false
      case .autosave: next == .autosaveWrite
      case .panel: next == .write
      case .save: next == .write || next == .panel
      case .close: next != .close
      }
    }
  }

  /// One step, from the request until AppKit has answered it.
  @MainActor private final class Request: NSObject {
    let step: Step
    let start: (Request, Bool) -> Void
    lazy var deadline = Date(timeIntervalSinceNow: 2)
    var answer: (Bool) -> Void = { _ in }

    init(_ step: Step, start: @escaping (Request, Bool) -> Void) {
      (self.step, self.start) = (step, start)
    }

    @objc func document(_: NSDocument, answered yes: Bool, info _: UnsafeMutableRawPointer?) {
      answer(yes)
    }
  }

  private let kind: Kind
  private let take: () throws -> Write
  private weak var editor: (any ExactDocumentEditor)?
  // AppKit passes nothing from the change token to `write`, and calls `write` again if it fails.
  // One write step runs at a time. It fills this on the main thread and empties it at its end.
  private nonisolated(unsafe) var snapshot: Result<Write, Error>?
  private var running: [Request] = []
  private var waiting: [Request] = []
  private var committing = false
  private var timer: Timer?

  init(_ editor: any ExactDocumentEditor, saved url: URL?, take: @escaping () throws -> Write)
    throws
  {
    kind = try Kind()
    self.editor = editor
    self.take = take
    super.init()
    fileType = kind.type
    guard let url else { return }
    fileURL = url
    fileModificationDate =
      try url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
  }

  // An untitled draft kept in Autosave Information could not be reopened, so none is kept and closing asks.
  override class var autosavesInPlace: Bool { true }
  override class var autosavesDrafts: Bool { false }
  override func autosave(
    withImplicitCancellability cancellable: Bool, completionHandler: @escaping (Error?) -> Void
  ) {
    guard fileURL != nil else { return completionHandler(nil) }
    request(.autosave) { request, _ in
      let done = { (error: Error?) in
        self.finish(request)
        completionHandler(error)
      }
      // The save it waited for can have covered every edit.
      guard self.hasUnautosavedChanges else { return done(nil) }
      super.autosave(withImplicitCancellability: cancellable, completionHandler: done)
    }
  }
  override class func isNativeType(_ type: String) -> Bool { true }
  override func writableTypes(for _: NSDocument.SaveOperationType) -> [String] { [kind.type] }
  override func fileNameExtension(
    forType _: String, saveOperation _: NSDocument.SaveOperationType
  ) -> String? { kind.suffix }

  var replaceable: Bool { running.isEmpty && waiting.isEmpty && !isDocumentEdited }

  /// Calls back with true once Swift has the window's edits and no save is running, or with false
  /// if the edits take over two seconds.
  func afterEdits(_ done: @escaping (Bool) -> Void) {
    request(.close) { request, ready in
      self.finish(request)
      done(ready)
    }
  }

  /// Start a step once only steps that can ask for it are running. AppKit would block the main
  /// thread to wait for another save.
  private func request(_ step: Step, start: @escaping (Request, Bool) -> Void) {
    waiting.append(Request(step, start: start))
    resume()
  }

  /// AppKit can still be ending its own activity when it answers, so the next step starts in the
  /// next pass of the run loop.
  private func finish(_ request: Request) {
    RunLoop.main.perform(inModes: [.common, .modalPanel]) {
      MainActor.assumeIsolated {
        self.running.removeAll { $0 === request }
        self.resume()
      }
    }
  }

  @objc private func resume() {
    guard !committing else { return }
    while let index = waiting.firstIndex(where: { next in
      running.allSatisfy { $0.step.asks(for: next.step) }
    }) {
      committing = true
      let ready = editor?.commitDocumentEdits() != false
      committing = false
      guard ready || Date() > waiting[index].deadline else { return poll() }
      let next = waiting.remove(at: index)
      running.append(next)
      next.start(next, ready)
    }
    timer?.invalidate()
    timer = nil
  }

  /// Nothing tells the document that Swift has the window's edits.
  private func poll() {
    guard timer == nil else { return }
    let timer = Timer(
      timeInterval: 0.01, target: self, selector: #selector(resume), userInfo: nil, repeats: true)
    for mode in [RunLoop.Mode.common, .modalPanel] { RunLoop.main.add(timer, forMode: mode) }
    self.timer = timer
  }

  /// Pass AppKit's answer to the caller and end the step.
  private func forward(
    _ request: Request, to delegate: Any?, _ selector: Selector?, _ info: UnsafeMutableRawPointer?
  ) -> Selector {
    request.answer = { [unowned request] yes in
      self.finish(request)
      reply(self, delegate, selector, yes, info)
    }
    return #selector(Request.document(_:answered:info:))
  }

  // An edit that arrives after its deadline marks the document again, so a save can go ahead.
  override func save(
    withDelegate delegate: Any?, didSave: Selector?, contextInfo: UnsafeMutableRawPointer?
  ) {
    request(.save) { request, _ in
      let answered = self.forward(request, to: delegate, didSave, contextInfo)
      super.save(withDelegate: request, didSave: answered, contextInfo: nil)
    }
  }

  override func runModalSavePanel(
    for operation: NSDocument.SaveOperationType, delegate: Any?, didSave: Selector?,
    contextInfo: UnsafeMutableRawPointer?
  ) {
    request(.panel) { request, _ in
      let answered = self.forward(request, to: delegate, didSave, contextInfo)
      super.runModalSavePanel(
        for: operation, delegate: request, didSave: answered, contextInfo: nil)
    }
  }

  override func canClose(
    withDelegate delegate: Any, shouldClose: Selector?, contextInfo: UnsafeMutableRawPointer?
  ) {
    request(.close) { request, ready in
      let answered = self.forward(request, to: delegate, shouldClose, contextInfo)
      if ready {
        super.canClose(withDelegate: request, shouldClose: answered, contextInfo: nil)
      } else {
        explainOpenWindow()
        request.answer(false)
      }
    }
  }

  override func save(
    to url: URL, ofType type: String, for operation: NSDocument.SaveOperationType,
    completionHandler: @escaping (Error?) -> Void
  ) {
    request(operation == .autosaveInPlaceOperation ? .autosaveWrite : .write) { request, _ in
      super.save(to: url, ofType: type, for: operation) { error in
        self.snapshot = nil
        self.finish(request)
        completionHandler(error)
      }
    }
  }

  override func canAsynchronouslyWrite(
    to _: URL, ofType _: String, for _: NSDocument.SaveOperationType
  ) -> Bool { true }

  // The token says which edits this save covers, so take the snapshot in the same turn.
  override func changeCountToken(for operation: NSDocument.SaveOperationType) -> Any {
    if running.contains(where: { [.write, .autosaveWrite].contains($0.step) }) {
      snapshot = Result { try take() }
    }
    return super.changeCountToken(for: operation)
  }

  override nonisolated func write(
    to url: URL, ofType _: String, for operation: NSDocument.SaveOperationType,
    originalContentsURL saved: URL?
  ) throws {
    guard let write = try snapshot?.get() else { throw CocoaError(.userCancelled) }
    unblockUserInteraction()
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    let inPlace = operation == .saveOperation || operation == .autosaveInPlaceOperation
    let package = ExactDocumentPackage(url: url, saved: saved ?? fileURL, linked: inPlace)
    let finished = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var failure: Error?
    Task.detached {
      do { try await write(package) } catch { failure = error }
      finished.signal()
    }
    finished.wait()
    if let failure { throw failure }
  }
}

/// Quitting reviews the documents that AppKit knows are edited. An edit can still be on its way.
public final class ExactDocumentController: NSDocumentController {
  private var packages: [ExactPackageDocument] {
    documents.compactMap { $0 as? ExactPackageDocument }
  }

  public override var hasEditedDocuments: Bool { !packages.isEmpty || super.hasEditedDocuments }

  public override func reviewUnsavedDocuments(
    withAlertTitle title: String?, cancellable: Bool, delegate: Any?,
    didReviewAllSelector: Selector?, contextInfo: UnsafeMutableRawPointer?
  ) {
    func review(_ rest: ArraySlice<ExactPackageDocument>) {
      guard let document = rest.first else {
        return super.reviewUnsavedDocuments(
          withAlertTitle: title, cancellable: cancellable, delegate: delegate,
          didReviewAllSelector: didReviewAllSelector, contextInfo: contextInfo)
      }
      document.afterEdits { ready in
        if ready { return review(rest.dropFirst()) }
        explainOpenWindow()
        reply(self, delegate, didReviewAllSelector, false, contextInfo)
      }
    }
    review(packages[...])
  }
}

@MainActor private func explainOpenWindow() {
  let alert = NSAlert()
  alert.messageText = "The edit is still in progress"
  alert.informativeText = "Finish typing and let the current save complete before closing."
  alert.runModal()
}

/// Send the answer that AppKit's document callbacks expect.
@MainActor private func reply(
  _ sender: AnyObject, _ delegate: Any?, _ selector: Selector?, _ yes: Bool,
  _ info: UnsafeMutableRawPointer?
) {
  guard let delegate = delegate as? NSObject, let selector else { return }
  typealias Reply =
    @convention(c) (
      NSObject, Selector, AnyObject, Bool, UnsafeMutableRawPointer?
    ) -> Void
  unsafeBitCast(delegate.method(for: selector), to: Reply.self)(
    delegate, selector, sender, yes, info)
}
