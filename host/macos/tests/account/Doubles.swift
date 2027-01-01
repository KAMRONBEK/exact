import AppKit

// What the account startup reaches of the host and of its links.

final class ExactWindow: NSWindow {
  weak var sessionView: SessionView?
  var presented: [NSWindow] = []
  override var sheets: [NSWindow] { presented }
  override func endSheet(_ sheet: NSWindow) { presented.removeAll { $0 === sheet } }
}

final class SessionView: NSView {
  var toolbarHostStorage: AnyObject?
  var originStartupStorage: AnyObject?
  var session: UnsafeMutableRawPointer?
  var retired = false
  var isWindowKey = false
  var picturesReady = false
  var updates = 0
  var mount = 0
  var asked = false
  var refusal = ""
  let startURL: String
  let sessionId: UInt64
  let isPrimaryWindow: Bool

  init(
    planData: Data, startURL: String, frame: NSRect, sessionId: UInt64 = 1, isPrimary: Bool = true
  ) {
    self.startURL = startURL
    self.sessionId = sessionId
    isPrimaryWindow = isPrimary
    super.init(frame: frame)
  }
  required init?(coder: NSCoder) { fatalError() }
  func presentRefusal(_ why: String) { refusal = why }
  func mountPreparedOriginSession(_ raw: UnsafeMutableRawPointer) {
    precondition(picturesReady, "first frame has no account pictures")
    session = raw
    mount = Int(bitPattern: raw)
    restoreMacValues(self, raw)
  }
  func take() { updates += 1 }
  func teardownForTermination() {
    if mount == 1 && CommandLine.arguments.contains("keep-old-view") { return }
    retired = true
    session = nil
  }
}

let macAccountSigningRemedy = "Signing refused"

enum MacAccountSigning {
  static func allows(_ id: String) -> Bool { !CommandLine.arguments.contains("unsigned") }
}

let measurePlainTextMac: Void = ()
func accountOriginRecord() -> String { "" }
let macRestoringUpdate = false
func exact_session_free(_ raw: UnsafeMutableRawPointer) { fatalError() }

@MainActor func accountOriginAuthorize(
  _ view: SessionView, _ url: String, _ callback: String, _ done: (Int32, String?) -> Void
) {
  view.asked = true
  done(0, callback)
}

struct AccountOriginEntries {
  var showPictures: ((AnyObject) -> Void)?
  var begin: (Void, String) -> UnsafeMutableRawPointer
  var pump: (UnsafeMutableRawPointer) -> Bool

  static func linked(
    record: String, support: String, appId: String, viewport: (Float, Float, Float), measure: Void
  ) -> Self {
    Self(
      showPictures: { ($0 as! SessionView).picturesReady = true },
      begin: { _, _ in UnsafeMutableRawPointer(bitPattern: 9)! }, pump: { _ in true })
  }
}

final class AccountOriginHost {
  let entries: AccountOriginEntries
  var refusal: String?
  var onMount: (UnsafeMutableRawPointer?) -> Void = { _ in }
  var onUpdate: () -> Void = {}
  var onRefusal: (String) -> Void = { _ in }
  var onAuthorize: (String, String, @escaping (Int32, String?) -> Void) -> Void = { _, _, _ in }
  init(
    entries: AccountOriginEntries, planPath: () -> String, isActive: () -> Bool,
    protectedData: Notification.Name, becameActive: Notification.Name
  ) { self.entries = entries }
  func begin() {
    _ = entries.begin((), "")
    onMount(UnsafeMutableRawPointer(bitPattern: 1))
  }
}
