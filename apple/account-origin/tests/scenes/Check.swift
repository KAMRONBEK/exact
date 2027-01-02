import CoreGraphics
import Foundation

// Drive the scenes of one account over doubles of UIKit and of the origin: which scene opens
// where, which one closes, how long the origin stays, and what a change of login forgets. The
// process exits with the number of the first thing that is wrong.

// MARK: UIKit

@MainActor class UIScene: NSObject {
  enum ActivationState { case foregroundActive, background }
  final class ConnectionOptions { var userActivities: Set<NSUserActivity> = [] }
  let session = UISceneSession()
  var delegate: AnyObject?
  var activationConditions = UISceneActivationConditions()
  var activationState = ActivationState.foregroundActive
}
final class UISceneSession: NSObject {
  enum Role { case windowApplication }
  let role = Role.windowApplication
  var scene: UIScene?
}
final class UIWindow { var windowScene: UIScene? }
final class UISceneActivationConditions {
  var canActivateForTargetContentIdentifierPredicate = NSPredicate(value: true)
}
@MainActor final class AppDelegate: NSObject {
  private var last: UInt64 = 0
  func allocateSessionId() -> UInt64 {
    last += 1
    return last
  }
}
@MainActor final class UIApplication {
  static let shared = UIApplication()
  let delegate: NSObject? = AppDelegate()
  var supportsMultipleScenes = true
  var openSessions: Set<UISceneSession> = []
  var asked: [(session: UISceneSession?, activity: NSUserActivity)] = []
  var destroyed: [UISceneSession] = []
  var refreshed: Set<UISceneSession> = []

  var connectedScenes: Set<UIScene> { Set(openSessions.compactMap(\.scene)) }
  func requestSceneSessionActivation(
    _ session: UISceneSession?, userActivity: NSUserActivity, options: Void?, errorHandler: Void?
  ) { asked.append((session, userActivity)) }
  func requestSceneSessionDestruction(
    _ session: UISceneSession, options: Void?, errorHandler: Void?
  ) { destroyed.append(session) }
  func requestSceneSessionRefresh(_ session: UISceneSession) { refreshed.insert(session) }
}

// MARK: The origin and its view

typealias Raw = UnsafeMutableRawPointer
typealias Bytes = UnsafePointer<UInt8>

/// What the scenes told the origin, and what it shows them.
@MainActor final class Origin {
  var open: [UInt64: String] = [:]
  var mounts: [UInt64: UInt64] = [:]
  var leaving = false
  var finished = 0
  var asked: [(kind: UInt32, url: StaticString, reuse: Bool)] = []
  /// The location that each mount shows, by its session.
  var shown: [Raw: String] = [:]
  var mounted: UInt64 = 0
  var pending: Set<Raw> = []
}
@MainActor let double = Origin()

@MainActor func exact_account_origin_open_window(_: Raw, _ id: UInt64, _ url: Bytes?, _ n: Int) {
  double.open[id] = String(decoding: UnsafeBufferPointer(start: url, count: n), as: UTF8.self)
}
@MainActor func exact_account_origin_close_window(_: Raw, _ id: UInt64) { double.open[id] = nil }
@MainActor func exact_account_origin_window_mount(_: Raw, _ id: UInt64) -> UInt64 {
  double.mounts[id] ?? 0
}
@MainActor func exact_account_origin_window_view(_: Raw, _ id: UInt64) -> Raw? {
  Raw(bitPattern: UInt(double.mounts[id]!))
}
@MainActor func exact_account_origin_leaving(_: Raw) -> Bool { double.leaving }
@MainActor func exact_account_origin_views_gone(_: Raw) { double.leaving = false }
@MainActor func exact_account_origin_signing_in(_: Raw) -> UInt64 { 0 }
@MainActor func exact_account_origin_finish(_: Raw, _: UInt64) { double.finished += 1 }
@MainActor func exact_account_view_take_window_intent(
  _: Raw, _ url: inout Bytes?, _ urlLength: inout Int, _ target: inout Bytes?,
  _ targetLength: inout Int, _ reuse: inout Bool, _: inout UInt64
) -> UInt32 {
  guard !double.asked.isEmpty else { return 0 }
  let next = double.asked.removeFirst()
  (url, urlLength) = (next.url.utf8Start, next.url.utf8CodeUnitCount)
  reuse = next.reuse
  return next.kind
}

struct AccountOriginEntries {
  var showPictures: ((AnyObject) -> Void)?
  var begin: (Void, String) -> Raw
  var pump: (Raw) -> Bool
}
final class AccountOriginHost {
  let entries: AccountOriginEntries
  var refusal: String?
  var onRefusal: (String) -> Void = { _ in }
  var onAuthorize: (String, String, @escaping (Int32, String?) -> Void) -> Void = { _, _, _ in }
  init(_ entries: AccountOriginEntries) { self.entries = entries }
  func begin() { _ = entries.begin((), "") }
}
@MainActor func accountOriginAuthorize(
  _: SessionView, _: String, _: String, _: (Int32, String?) -> Void
) {}

/// The page, which a full-screen page took out of its window. Its session is the number of its
/// mount.
@MainActor final class SessionView: NSObject {
  var picturesReady = false
  var session: Raw?
  let window: UIWindow? = nil
  init(_ session: Raw) { self.session = session }
  var frame: (() -> Bool)?
  var takes = 0
  func take() { takes += 1 }
}

@MainActor final class ExactStreamFramePacer {
  weak var page: SessionView?
  init(presenter: SessionView) { page = presenter }
  func schedule(_ flush: @escaping () -> Bool) { page?.frame = flush }
}
func cancelLibraryStreamFrame(_: ExactStreamFramePacer) {}
@MainActor func exact_account_view_has_pending_latest(_ session: Raw) -> Bool {
  double.pending.contains(session)
}
@MainActor func exact_account_view_calls_pump_frame(_ session: Raw) -> Bool {
  double.pending.remove(session) != nil
}
@MainActor func lend(_ text: String?, _ count: UnsafeMutablePointer<Int>) -> Bytes? {
  count.pointee = text?.utf8.count ?? 0
  return text.map { UnsafeRawPointer(strdup($0)).assumingMemoryBound(to: UInt8.self) }
}
@MainActor func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> Bytes?) -> String {
  var count = 0
  let bytes = read(&count)
  return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
}
@MainActor func exact_session_url(_ raw: Raw, _ n: UnsafeMutablePointer<Int>) -> Bytes? {
  lend(double.shown[raw], n)
}
@MainActor func exact_session_open(_ raw: Raw, _ url: Bytes?, _ n: Int) -> Bool {
  double.shown[raw] = String(
    decoding: UnsafeBufferPointer(start: url, count: n), as: UTF8.self)
  return true
}
func exact_session_resize(_: Raw, _: Float, _: Float, _: Float) -> Bool { true }

struct Guide { let layoutFrame = CGRect(x: 0, y: 0, width: 400, height: 640) }
struct View { let safeAreaLayoutGuide = Guide() }

/// The scene of an app with one window, without its views.
@MainActor class AccountOriginStartup: NSObject {
  var pageID: UInt64 { 1 }
  let view = View()
  let bodyFont: Float = 17
  var mounted: SessionView?
  var ended = false
  var deliveryOwner: NSObject { self }
  func scene(
    _: UIScene, willConnectTo _: UISceneSession, options _: UIScene.ConnectionOptions
  ) {}
  func begin(_: CGRect) {}
  func origin(
    _: CGRect, _ adapt: (inout AccountOriginEntries) -> Void
  ) -> AccountOriginHost {
    var entries = AccountOriginEntries(begin: { _, _ in Raw(bitPattern: 9)! }, pump: { _ in true })
    entries.showPictures = { ($0 as! SessionView).picturesReady = true }
    adapt(&entries)
    return AccountOriginHost(entries)
  }
  func mount(_ session: Raw?, at url: String = "/", pictures: ((AnyObject) -> Void)? = nil) {
    mounted?.session = nil
    mounted = session.map { SessionView($0) }
    if let session {
      if let mounted { pictures?(mounted) }
      if mounted?.picturesReady != true { exit(16) }
      double.shown[session] = url
    }
  }
  func show(_: String) {}
  func end() { ended = true }
}

// MARK: The check

@main @MainActor enum Check {
  static let app = UIApplication.shared

  static func expect(_ fine: Bool, _ number: Int32) { if !fine { exit(number) } }

  /// UIKit connects a scene, for the last request if `asked`, and lays it out.
  static func connect(asked: Bool = false, lays: Bool = true) -> UIScene {
    let scene = UIScene()
    let options = UIScene.ConnectionOptions()
    if asked { options.userActivities = [app.asked.last!.activity] }
    let delegate = AccountScene()
    scene.delegate = delegate
    scene.session.scene = scene
    app.openSessions.insert(scene.session)
    delegate.scene(scene, willConnectTo: scene.session, options: options)
    if lays { delegate.begin(.zero) }
    pump()
    return scene
  }

  static func disconnect(_ scene: UIScene) {
    let delegate = scene.delegate as! AccountScene
    delegate.mount(nil)
    app.openSessions.remove(scene.session)
    scene.session.scene = nil
    delegate.end()
  }

  /// The origin mounts each window that has no page, and the scenes show it.
  static func pump() {
    for id in double.open.keys where double.mounts[id] == nil {
      double.mounted += 1
      double.mounts[id] = double.mounted
    }
    _ = AccountScenes.shared().host?.entries.pump(Raw(bitPattern: 9)!)
  }

  static func ask(_ scene: UIScene, _ asked: (UInt32, StaticString, Bool)...) {
    double.asked = asked.map { (kind: $0.0, url: $0.1, reuse: $0.2) }
    AccountScenes.open(askedBy: page(scene)!)
    RunLoop.main.run(until: Date())
  }

  static func page(_ scene: UIScene) -> SessionView? { (scene.delegate as! AccountScene).page }
  static func place(_ scene: UIScene) -> String? {
    page(scene).flatMap { double.shown[$0.session!] }
  }

  static func main() {
    // The first scene stays when it asks to close, and the scene that it asks for opens at its
    // place, which the system does not learn.
    // A caption arrived before the pump handed the scene its first view.
    double.pending.insert(Raw(bitPattern: 1)!)
    let first = connect()
    let shown = page(first)!
    expect(shown.frame != nil, 17)
    expect(shown.frame?() == false && shown.takes == 1 && double.pending.isEmpty, 18)
    let scenes = AccountScenes.shared()
    expect(place(first) == "/", 1)
    ask(first, (1, "/", true), (2, "", false))
    expect(app.destroyed.isEmpty && app.asked.last!.session === first.session, 2)
    ask(first, (1, "/notes/a", false))
    let request = app.asked.last!
    expect(request.session == nil && !"\(request.activity.userInfo!)".contains("notes"), 3)
    let second = connect(asked: true)
    expect(place(second) == "/notes/a" && AccountScenes.shared() === scenes, 4)

    // A request that brings a window forward finds the scene at that location.
    ask(first, (1, "/notes/a", true))
    expect(app.asked.last!.session === second.session, 5)
    ask(first, (1, "/notes/a", false))
    expect(app.asked.last!.session == nil, 6)

    // A change of login forgets the place that waits, and asks for new pictures of the scenes
    // that a person does not see.
    second.activationState = .background
    let gone = UISceneSession()
    app.openSessions.insert(gone)
    let old = [page(first)!, page(second)!]
    double.leaving = true
    double.mounts = [:]
    pump()
    RunLoop.main.run(until: Date())
    expect(old.allSatisfy { $0.session == nil }, 7)
    expect(app.refreshed == [second.session, gone], 8)
    app.openSessions.remove(gone)
    let third = connect(asked: true)
    expect([first, second, third].map(place) == ["/", "/", "/"], 9)

    // The last scene opens another and closes. The origin waits for the new one.
    disconnect(third)
    disconnect(second)
    ask(first, (1, "/notes/b", false), (2, "", false))
    expect(app.destroyed == [first.session], 10)
    let last = first.delegate as! AccountScene
    disconnect(first)
    expect(!last.ended && AccountScenes.shared() === scenes && double.finished == 1, 11)
    let fourth = connect(asked: true)
    expect(place(fourth) == "/notes/b", 12)

    // A scene may go before its first layout.
    ask(fourth, (1, "/notes/c", false))
    disconnect(connect(asked: true, lays: false))

    // An iPhone has one scene, so the place opens there.
    app.supportsMultipleScenes = false
    let count = app.asked.count
    ask(fourth, (1, "/notes/d", false), (2, "", false))
    expect(place(fourth) == "/notes/d" && app.asked.count == count, 13)
    expect(app.destroyed.count == 1, 14)

    // The origin goes with the last scene.
    let end = fourth.delegate as! AccountScene
    disconnect(fourth)
    expect(end.ended && AccountScenes.shared() !== scenes && double.finished == 2, 15)
  }
}
