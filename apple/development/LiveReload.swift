import Foundation
import ObjectiveC
import UIKit

#if LINKED_LIVE
  import CryptoKit

  // The launcher replaces this file atomically after checking the native inputs.
  private struct LinkedRevision: Decodable {
    let origin: String
    let plan: String
    let sites: String
    let ibc: String?

    static func read() -> Self? {
      guard let path = argument("--live-revision"),
        let bytes = try? Data(contentsOf: URL(fileURLWithPath: path))
      else { return nil }
      return try? JSONDecoder().decode(Self.self, from: bytes)
    }

    func accepts(_ revision: LiveDevRevision) -> Bool {
      func digest(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
      }
      return plan == digest(revision.plan) && sites == digest(revision.sites)
        && ibc == revision.ibc.map(digest)
    }
  }
#endif

/// One complete iOS development revision: a plan paired with any required bytecode.
struct LiveDevRevision {
  let id: String
  let plan: Data
  let sites: Data
  let ibc: Data?

  /// Whether this revision has the bytes of `shown`, or of the bundle before the first revision.
  func repeats(_ shown: LiveDevRevision?) -> Bool {
    if let shown { return plan == shown.plan && sites == shown.sites && ibc == shown.ibc }
    func bundled(_ file: String) -> Data? {
      try? Data(
        contentsOf: Bundle.main.bundleURL.appendingPathComponent(file), options: .mappedIfSafe)
    }
    return plan == bundled("hello.plan") && sites == bundled("hello.sites")
      && ibc == bundled("app.ibc")
  }
}

/// Polls a local Exact dev server for paired iOS plan and bytecode revisions.
@MainActor
final class LiveDevReloader {
  private static let key = unsafeBitCast(LiveDevReloader.self, to: UnsafeRawPointer.self)
  private static let planMagic: [UInt8] = [0x45, 0x58, 0x50, 0x4c]  // EXPL
  private static let sitesMagic: [UInt8] = [0x58, 0x53, 0x54, 0x01]  // XST\x01
  private static let ibcMagic: [UInt8] = [0x49, 0x42, 0x43, 0x30]  // IBC0

  private weak var screen: ScreenController?
  private var pollTask: Task<Void, Never>?
  private var active: LiveDevRevision?
  private let session: URLSession

  #if LINKED_LIVE
    private struct Report: Encodable, Equatable {
      let pid = ProcessInfo.processInfo.processIdentifier
      let applied: String?
      let refused: String?
      let reason: String?
    }

    private var lastReport: Report?

    private func report(refused: String? = nil, reason: String? = nil) {
      let reply = Report(applied: active?.id, refused: refused, reason: reason)
      guard reply != lastReport, let path = argument("--live-revision") else { return }
      do {
        let file = URL(fileURLWithPath: path).appendingPathExtension("status")
        try JSONEncoder().encode(reply).write(to: file, options: .atomic)
        lastReport = reply
      } catch {
        NSLog("Exact cannot report the live revision: %@", error.localizedDescription)
      }
    }
  #endif

  static func attached(to screen: ScreenController) -> LiveDevReloader? {
    objc_getAssociatedObject(screen, key) as? LiveDevReloader
  }

  @discardableResult
  static func attach(to screen: ScreenController, session: URLSession? = nil) -> LiveDevReloader {
    if let existing = attached(to: screen) { return existing }
    let reloader = LiveDevReloader(screen: screen, session: session)
    objc_setAssociatedObject(screen, key, reloader, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return reloader
  }

  static func detach(from screen: ScreenController) {
    attached(to: screen)?.stop()
    objc_setAssociatedObject(screen, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  init(screen: ScreenController? = nil, session: URLSession? = nil) {
    self.screen = screen
    if let session {
      self.session = session
    } else {
      let cfg = URLSessionConfiguration.ephemeral
      cfg.timeoutIntervalForRequest = 10
      cfg.timeoutIntervalForResource = 60
      self.session = URLSession(configuration: cfg)
    }
  }

  deinit {
    pollTask?.cancel()
  }

  var currentRevision: LiveDevRevision? { active }

  static func serverBaseURL(from bundle: Bundle = .main) -> URL? {
    #if LINKED_LIVE
      guard let raw = LinkedRevision.read()?.origin else { return nil }
    #else
      guard let raw = bundle.object(forInfoDictionaryKey: "ExactLiveDevServer") as? String else {
        return nil
      }
    #endif
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return nil }
    let withScheme = trimmed.contains("://") ? trimmed : "http://\(trimmed)"
    let normalized = withScheme.hasSuffix("/") ? String(withScheme.dropLast()) : withScheme
    guard let url = URL(string: normalized),
      let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https",
      url.host != nil
    else { return nil }
    return url
  }

  static func hasMagic(_ data: Data, _ magic: [UInt8]) -> Bool {
    data.count >= magic.count && data.prefix(magic.count).elementsEqual(magic)
  }

  func startIfConfigured(bundle: Bundle = .main) {
    guard pollTask == nil, let base = Self.serverBaseURL(from: bundle) else { return }
    NSLog("Exact live dev: listening to %@", base.absoluteString)
    #if LINKED_LIVE
      // A save can need this process before it has a revision to report.
      report()
    #endif
    pollTask = Task { @MainActor [weak self] in
      await self?.pollLoop(base: base)
    }
  }

  func stop() {
    pollTask?.cancel()
    pollTask = nil
    session.invalidateAndCancel()
  }

  private struct Manifest: Decodable {
    let revision: String
    let plan: String
    let sites: String
    let ibc: String?
  }

  private func fetchBytes(_ url: URL, magic: [UInt8]? = nil) async -> Data? {
    var req = URLRequest(url: url)
    req.cachePolicy = .reloadIgnoringLocalCacheData
    guard let (data, resp) = try? await session.data(for: req),
      let http = resp as? HTTPURLResponse, http.statusCode == 200
    else { return nil }
    if let magic, !Self.hasMagic(data, magic) {
      return nil
    }
    return data
  }

  private static func validID(_ id: String) -> Bool {
    !id.isEmpty && id.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
  }

  /// Fetch one complete revision (manifest, plan, and any required bytecode).
  /// Returns nil without mutating `active` if any required artifact is missing, mismatched, or invalid.
  func fetchCompleteRevision(base: URL, expectedRevision: String) async -> LiveDevRevision? {
    guard Self.validID(expectedRevision) else { return nil }
    let prefix = "/__exact_dev/ios/\(expectedRevision)/"
    func artifact(_ name: String, magic: [UInt8]? = nil) async -> Data? {
      guard let url = URL(string: base.absoluteString + prefix + name) else { return nil }
      return await fetchBytes(url, magic: magic)
    }
    guard let manifestBytes = await artifact("manifest.json"),
      let manifest = try? JSONDecoder().decode(Manifest.self, from: manifestBytes),
      manifest.revision == expectedRevision,
      manifest.plan == prefix + "ios.plan", manifest.sites == prefix + "ios.sites",
      let plan = await artifact("ios.plan", magic: Self.planMagic),
      let sites = await artifact("ios.sites", magic: Self.sitesMagic)
    else { return nil }
    var ibc: Data?
    if let path = manifest.ibc {
      guard path == prefix + "ios.ibc",
        let bytes = await artifact("ios.ibc", magic: Self.ibcMagic)
      else { return nil }
      ibc = bytes
    }
    return LiveDevRevision(id: manifest.revision, plan: plan, sites: sites, ibc: ibc)
  }

  /// A revision with the bytes of the running page is acknowledged without replacing the session.
  @discardableResult
  func pollOnce(
    base: URL,
    onCommit: @MainActor (LiveDevRevision) -> Bool
  ) async -> Bool {
    let prev = active?.id ?? ""
    guard let versionURL = URL(string: "\(base.absoluteString)/__exact_dev/ios/version?\(prev)"),
      let data = await fetchBytes(versionURL),
      let rev = String(data: data, encoding: .utf8)?.trimmingCharacters(
        in: .whitespacesAndNewlines),
      !rev.isEmpty, rev != prev
    else { return false }

    guard let candidate = await fetchCompleteRevision(base: base, expectedRevision: rev) else {
      #if LINKED_LIVE
        if !Task.isCancelled, Self.validID(rev) {
          report(refused: rev, reason: "incomplete or invalid download")
        }
      #endif
      return false
    }
    #if LINKED_LIVE
      guard LinkedRevision.read()?.accepts(candidate) == true else { return false }
    #endif
    let shown = commit(candidate, reload: onCommit)
    #if LINKED_LIVE
      if shown {
        report()
      } else if !Task.isCancelled {
        report(refused: rev, reason: "could not open the current page")
      }
    #endif
    return shown
  }

  /// Show a revision that differs from the page. A refused one leaves the previous revision.
  func commit(
    _ candidate: LiveDevRevision, reload: @MainActor (LiveDevRevision) -> Bool
  ) -> Bool {
    let previous = active
    active = candidate
    if candidate.repeats(previous) || reload(candidate) { return true }
    active = previous
    return false
  }

  /// Open `revision`, or the bundled one, in place of a page that failed after it was shown.
  func reopen(_ revision: LiveDevRevision?) {
    active = revision
    if let refusal = screen?.reloadLiveDevSessions() {
      NSLog("Exact cannot open the last revision again: %@", refusal)
    }
  }

  private func pollLoop(base: URL) async {
    while !Task.isCancelled && screen != nil {
      _ = await pollOnce(base: base) { [weak self] revision in
        guard !Task.isCancelled, let screen = self?.screen, screen.reloadLiveDevSessions() == nil
        else { return false }
        NSLog(
          "Exact live dev: loaded revision %@ (plan=%ld bytes, ibc=%ld bytes)",
          revision.id, revision.plan.count, revision.ibc?.count ?? 0)
        return true
      }
      try? await Task.sleep(nanoseconds: 400_000_000)
    }
  }
}

@MainActor private func liveRevision(_ controller: UIViewController?) -> LiveDevRevision? {
  guard let screen = controller as? ScreenController else { return nil }
  return LiveDevReloader.attached(to: screen)?.currentRevision
}

@MainActor func liveDevPlan(for controller: UIViewController?) -> Data? {
  liveRevision(controller)?.plan
}

@MainActor func liveDevSites(for controller: UIViewController?) -> Data? {
  liveRevision(controller)?.sites
}

extension ScreenController {
  /// Open the active revision at the current URL of each session, or answer why the page stays.
  @MainActor func reloadLiveDevSessions() -> String? {
    guard !sessions.isEmpty, !view.bounds.isEmpty else { return "The app shows no page yet." }
    let previous = sessions
    sessions.removeAll()
    // A layout with no sessions would run launch handlers and deliver shared text again.
    for (index, old) in previous.enumerated() {
      #if LINKED_LIVE
        let current =
          old.session.map { session in stringBytes { exact_session_url(session, $0) } } ?? ""
      #else
        let current = old.interactiveLocation
      #endif
      let path = current.isEmpty ? location : current
      prepareAppTransport(self, restartingAt: path)
      mountSessions(index..<(index + 1), location: path, launch: false) { _ in old.frame }
      let next = sessions[index]
      if next.failure == nil {
        #if LINKED_LIVE
          next.open(path, launching: false, staging: true)
        #else
          next.openInteractive(path, staging: true)
        #endif
      }
      if next.session == nil || next.failure != nil {
        let refusal = next.failure?.text ?? "The app could not open this revision."
        retire(sessions)
        sessions = previous
        return refusal
      }
    }
    let positions = zip(previous, sessions).map { $0.scrollPositions(for: $1) }
    retire(previous)
    // didMoveToWindow attaches the navigation stacks and presents waiting sheets.
    for (session, saved) in zip(sessions, positions) {
      view.addSubview(session)
      session.restoreScrollPositions(saved)
    }
    return nil
  }

  private func retire(_ views: [SessionView]) {
    for session in views {
      session.dispose()
      session.removeFromSuperview()
    }
  }
}

extension SessionView {
  // UIKit owns the live offsets, including movement the engine has not heard about yet.
  fileprivate func scrollPositions(for next: SessionView) -> [UInt32: CGPoint] {
    guard let session, let replacement = next.session else { return [:] }
    typealias Pairs = [(UInt32, UInt32)]
    var pairs = Pairs()
    withUnsafeMutablePointer(to: &pairs) { buffer in
      exact_live_scroll_pairs(session, replacement, buffer) { context, from, to in
        context!.assumingMemoryBound(to: Pairs.self).pointee.append((from, to))
      }
    }
    var saved = [UInt32: CGPoint]()
    for (from, to) in pairs {
      guard let scroll = views[from] as? UIScrollView else { continue }
      let range = scroll.liveRange
      let at = scroll.contentOffset
      let x = scrollsLeft(self, from) ? range.maxX - at.x : at.x - range.minX
      saved[to] = CGPoint(
        x: min(range.width, max(0, x)), y: min(range.height, max(0, at.y - range.minY)))
    }
    return saved
  }

  fileprivate func restoreScrollPositions(_ saved: [UInt32: CGPoint]) {
    guard !saved.isEmpty else { return }
    (window ?? self).layoutIfNeeded()
    for (id, position) in saved {
      guard let scroll = views[id] as? UIScrollView else { continue }
      // A sheet can still have the full window's height until UIKit presents it.
      if window != nil && scroll.window == nil {
        let pending = LiveScrollAttachment()
        pending.restore = { [weak self, weak scroll] in
          guard let self, let scroll, self.views[id] === scroll, scroll.window != nil else {
            return
          }
          self.restoreScrollPositions([id: position])
        }
        scroll.addSubview(pending)
        continue
      }
      let range = scroll.liveRange
      let x = min(position.x, range.width)
      let target = CGPoint(
        x: scrollsLeft(self, id) ? range.maxX - x : range.minX + x,
        y: range.minY + min(position.y, range.height))
      if target != scroll.contentOffset { scroll.setContentOffset(target, animated: false) }
    }
    #if REPORTS
      // Materialize the rows at the new offset before committing the frame.
      flushReports()
    #endif
  }
}

private final class LiveScrollAttachment: UIView {
  var restore: (() -> Void)?

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard window != nil, let restore else { return }
    self.restore = nil
    DispatchQueue.main.async {
      self.removeFromSuperview()
      restore()
    }
  }
}

extension UIScrollView {
  fileprivate var liveRange: CGRect {
    let inset = adjustedContentInset
    return CGRect(
      x: -inset.left, y: -inset.top,
      width: max(0, contentSize.width - bounds.width + inset.left + inset.right),
      height: max(0, contentSize.height - bounds.height + inset.top + inset.bottom))
  }
}
