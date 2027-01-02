import Foundation

/// A window of a signed-in app, as `AccountWindows` shows it.
@MainActor
protocol AccountWindow: AnyObject {
  /// The page it shows; nil without one, or once that page is going.
  var page: SessionView? { get }
  /// Puts a page that shows `raw` from `url` on, or nothing, in the place of the one before.
  func replace(
    at url: String, with raw: UnsafeMutableRawPointer?, pictures: ((AnyObject) -> Void)?
  )
  /// The login changed: its page goes in this turn with all that it presents. `opened` is false
  /// for a window that has shown no mount yet.
  func leave(opened: Bool)
  /// Shows why the origin did not begin.
  func refuse(_ why: String)
}

/// The windows of a signed-in app over its one account origin (LLP 1172.009.001 §3 to §5).
@MainActor
class AccountWindows: NSObject {
  private struct Shown {
    weak var window: (any AccountWindow)?
    /// Where its next page opens.
    var url: String
    /// The mount its page was made for; 0 while it shows none.
    var mount: UInt64 = 0
    var opened = false
  }

  private var windows: [UInt64: Shown] = [:]
  private(set) var host: AccountOriginHost?
  private var origin: UnsafeMutableRawPointer?

  var isEmpty: Bool { windows.isEmpty }

  /// Begins the app's origin, whose entries ``adapt(_:)`` changed.
  func begin(_ host: AccountOriginHost) {
    self.host = host
    host.onRefusal = { [weak self] why in
      self?.windows.values.forEach { $0.window?.refuse(why) }
    }
    host.onAuthorize = { [weak self] url, callback, done in
      guard let page = self?.signingIn else { return done(1, nil) }
      accountOriginAuthorize(page, url, callback, done)
    }
    host.begin()
  }

  private var signingIn: SessionView? {
    origin.flatMap { windows[exact_account_origin_signing_in($0)]?.window?.page }
  }

  /// The origin's entries, with every window opened as it begins and shown after each pump.
  func adapt(_ entries: inout AccountOriginEntries) {
    let (begin, pump) = (entries.begin, entries.pump)
    entries.begin = { [weak self] host, plan in
      let origin = begin(host, plan)
      self?.opened(origin)
      return origin
    }
    entries.pump = { [weak self] origin in
      let changed = pump(origin)
      self?.show(origin)
      return changed
    }
  }

  private func opened(_ origin: UnsafeMutableRawPointer) {
    self.origin = origin
    for (id, shown) in windows { open(id, shown.url) }
  }

  /// `id` names the window for the origin, and never names a second one.
  func add(_ id: UInt64, _ window: any AccountWindow, at url: String) {
    windows[id] = Shown(window: window, url: url)
    open(id, url)
    if let why = host?.refusal { window.refuse(why) }
  }

  private func open(_ id: UInt64, _ url: String) {
    guard let origin else { return }
    Array(url.utf8).withUnsafeBufferPointer {
      exact_account_origin_open_window(origin, id, $0.baseAddress, $0.count)
    }
  }

  func remove(_ window: any AccountWindow) {
    guard let id = windows.first(where: { $0.value.window === window })?.key else { return }
    windows[id] = nil
    if let origin { exact_account_origin_close_window(origin, id) }
    if windows.isEmpty { finish() }
  }

  /// Shows what a pump changed in each window.
  private func show(_ origin: UnsafeMutableRawPointer) {
    if exact_account_origin_leaving(origin) { leave(origin) }
    for id in windows.keys.sorted() {
      guard let shown = windows[id], let window = shown.window else { continue }
      let mount = exact_account_origin_window_mount(origin, id)
      if mount != shown.mount {
        windows[id]?.mount = mount
        if mount != 0 { windows[id]?.opened = true }
        window.replace(
          at: shown.url, with: mount == 0 ? nil : exact_account_origin_window_view(origin, id),
          pictures: host?.entries.showPictures)
      } else if mount != 0 {
        window.page?.take()
      }
      if mount != 0 { scheduleAccountStreamFrame(window.page) }
    }
  }

  /// The login changed. Every page goes in this turn, and only then may the origin answer.
  private func leave(_ origin: UnsafeMutableRawPointer) {
    left()
    for (id, shown) in windows {
      windows[id]?.mount = 0
      windows[id]?.url = "/"
      shown.window?.leave(opened: shown.opened)
    }
    exact_account_origin_views_gone(origin)
  }

  /// The login changed: what the app keeps of it outside its windows goes first.
  func left() {}

  /// No window is left, or the app quits. It waits for the edits that its windows admitted.
  func finish() {
    if let origin { exact_account_origin_finish(origin, 3000) }
  }
}

@MainActor private func scheduleAccountStreamFrame<T>(_ view: @autoclosure () -> T?) {}
