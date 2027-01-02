import UIKit

typealias CollectionRecordOwner = AccountOriginStartup

/// The scene of an app whose plan declares an account partition (LLP 1172.026.006 §8, LLP
/// 1172.009 E15). It begins the account origin once its view has a size and the app is
/// active, and shows each engine the origin mounts in a session view of its own: at every
/// change of login the old view is disposed before the new one is shown, so nothing typed
/// under one account carries to the next, and every pump of the same mount presents what its
/// engine has new. With `delivery.json` the origin reads the active release's envelope once it
/// begins, after any prewarm, and the scene keeps the delivery host, lending it to each mounted
/// view: a change of login hands it back before the old view goes, so its health mark is never
/// cancelled, and it closes with the scene. The origin and its observers hang off this
/// controller and go with its scene (P12). `AccountScene` is the scene of an app with several.
///
/// `ScreenController` places the view like the view of any other app.
@MainActor
class AccountOriginStartup: ScreenController, UIWindowSceneDelegate {
  var window: UIWindow?
  var pageID: UInt64 { 1 }
  var mounted: SessionView? { sessions.first }
  private(set) var host: AccountOriginHost?
  private var refusal: UILabel?

  override func openSessions(in area: CGRect) { begin(area) }

  var bodyFont: Float {
    Float(UIFont.preferredFont(forTextStyle: .body, compatibleWith: traitCollection).pointSize)
  }

  /// What keeps the delivery host.
  var deliveryOwner: NSObject { self }

  func begin(_ area: CGRect) {
    guard host == nil else { return }
    let host = origin(area)
    host.onMount = { [weak self] session in
      guard let self else {
        // The controller went before the view it was handed: free it here.
        if let session { exact_session_free(session) }
        return
      }
      // Discard any credential retry belonging to the previous mount.
      self.host?.onUpdate = { [weak self] in
        self?.mounted?.take()
        pumpAccountModules(self?.mounted)
        scheduleAccountStreamFrame(self?.mounted)
      }
      self.mount(session, pictures: self.host?.entries.showPictures)
      scheduleAccountStreamFrame(self.mounted)
    }
    host.onRefusal = { [weak self] why in self?.show(why) }
    host.onAuthorize = { [weak self] url, callback, done in
      guard let view = self?.mounted else { return done(2, nil) }
      accountOriginAuthorize(view, url, callback, done)
    }
    self.host = host
    host.begin()
  }

  /// The app's origin, which has not begun, with its entries as `adapt` leaves them.
  func origin(
    _ area: CGRect, _ adapt: (inout AccountOriginEntries) -> Void = { _ in }
  ) -> AccountOriginHost {
    // https://developer.apple.com/documentation/foundation/filemanager/url(for:in:appropriatefor:create:)
    let support =
      (try? FileManager.default.url(
        for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil,
        create: false))?.path ?? ""
    var entries = AccountOriginEntries.linked(
      record: accountOriginRecord(), support: support, appId: Bundle.main.bundleIdentifier ?? "",
      viewport: (Float(area.width), Float(area.height), bodyFont), measure: measureText)
    // Run before the window adapter replaces any of the views.
    let pump = entries.pump
    entries.pump = { [weak owner = deliveryOwner] origin in
      guard let owner, let links = AccountLinks.of(owner) else { return pump(origin) }
      return links.pump(origin, owner, pump)
    }
    adapt(&entries)
    // The delivery manifests are read only as the origin begins, once the app is active.
    let plan = { [weak owner = deliveryOwner] () -> String in
      let delivered = owner.flatMap { originDeliveryPlan($0) }
      return delivered ?? Bundle.main.path(forResource: "origin", ofType: "plan") ?? ""
    }
    // https://developer.apple.com/documentation/uikit/uiapplication/protecteddatadidbecomeavailablenotification
    // https://developer.apple.com/documentation/uikit/uiapplication/applicationstate
    return AccountOriginHost(
      entries: entries, planPath: plan,
      isActive: { UIApplication.shared.applicationState == .active },
      protectedData: UIApplication.protectedDataDidBecomeAvailableNotification,
      becameActive: UIApplication.didBecomeActiveNotification)
  }

  func mount(
    _ session: UnsafeMutableRawPointer?, at url: String = "exact3:///",
    pictures: ((AnyObject) -> Void)? = nil
  ) {
    if mounted != nil { mountCallReader(self, nil) }
    remount { session.flatMap { self.shown($0, pictures: pictures) } }
    mountCallReader(self, mounted)
    guard let mounted, let session else { return }
    let resumed = AccountLinks.of(deliveryOwner)?.take(self)
    let start = openingShortcut(self, resumed ?? url)
    if location.isEmpty {
      let record = waitingForLogin(session) ? nil : takeOriginRecord(self)
      mounted.open(start, launching: true, restoring: record)
    } else {
      openLink(location, launching: true)
    }
  }

  /// Shows another view, or none, after the mounted one, which hands the delivery host back first.
  private func remount(_ make: () -> SessionView?) {
    let next = AccountOriginRemount.swap(
      mounted, keep: { keepOriginDelivery(self.deliveryOwner, from: $0) },
      dispose: {
        $0.dispose()
        $0.removeFromSuperview()
      }, make: make, lend: { lendOriginDelivery(self.deliveryOwner, to: $0) })
    sessions = next.map { [$0] } ?? []
  }

  private func shown(
    _ session: UnsafeMutableRawPointer, pictures: ((AnyObject) -> Void)?
  ) -> SessionView? {
    #if DEVELOPMENT
      do {
        try SessionView.installDevelopmentSites(session)
      } catch {
        exact_session_free(session)
        show(String(describing: error))
        return nil
      }
    #endif
    let area = view.safeAreaLayoutGuide.layoutFrame
    let shown = SessionView(frame: area, identity: 1, openAtCreation: false)
    shown.session = session
    pictures?(shown)
    attachRangeReader(shown, session)
    enableListPlacement(session)
    shown.font = bodyFont
    view.addSubview(shown)
    followPage(self, shown)
    return shown
  }

  func show(_ message: String) {
    mountCallReader(self, nil)
    let label = UILabel()
    label.text = message
    label.font = .preferredFont(forTextStyle: .body)
    label.textAlignment = .center
    label.numberOfLines = 0
    label.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(label)
    let margins = view.layoutMarginsGuide
    NSLayoutConstraint.activate([
      label.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
      label.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
      label.centerYAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerYAnchor),
    ])
    refusal = label
  }

  // https://developer.apple.com/documentation/uikit/uiscenedelegate/scene(_:willconnectto:options:)
  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    let startup = connectingAccount(self)
    if startup !== self {
      scene.delegate = startup
      return startup.scene(scene, willConnectTo: session, options: options)
    }
    guard let scene = scene as? UIWindowScene else { return }
    prepareLaunch(session, options)
    let window = UIWindow(windowScene: scene)
    applyWindowAccent(window)
    window.rootViewController = self
    self.window = window
    window.makeKeyAndVisible()
  }

  func prepareLaunch(_ session: UISceneSession, _ options: UIScene.ConnectionOptions) {
    observeWallClock(self)
    let launch = (UIApplication.shared.delegate as? AppDelegate)?.takeLaunchURL()
    let target =
      options.urlContexts.first?.url.absoluteString
      ?? options.userActivities.first?.webpageURL?.absoluteString ?? launch
    location = target.flatMap { sceneLocation(self, $0, options.urlContexts.count) } ?? ""
    // A push may already have opened the session before UIKit supplied the launch.
    let view = windowlessView(self)
    guard location.isEmpty else {
      if view != nil { openLink(location) }
      return
    }
    keepOriginRecord(self, session, options)
    if view != nil, let item = options.shortcutItem, pressIconRow(self, item) { return }
    connectShortcut(self, options)
    guard let view, let raw = view.session else { return }
    let shortcut = openingShortcut(self, "")
    if !shortcut.isEmpty {
      view.open(shortcut)
    } else if !waitingForLogin(raw), let record = takeOriginRecord(self) {
      _ = view.restoreWindowActivity(record)
    }
  }

  func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
    guard let url = contexts.first?.url,
      let route = sceneLocation(self, url.absoluteString, contexts.count)
    else { return }
    openLink(route)
  }

  func scene(_ scene: UIScene, continue activity: NSUserActivity) {
    if let url = activity.webpageURL { openLink(url.absoluteString) }
  }

  private func openLink(_ target: String, launching: Bool = false) {
    _ = takeOriginRecord(self)
    guard let mounted else {
      location = target
      return
    }
    location = ""
    mounted.open(target, launching: launching)
    guard mounted.failure == nil, let place = linkedPage else { return }
    AccountLinks.remember(self, place)
  }

  fileprivate var linkedPage: String? {
    mounted?.session.map { session in stringBytes { exact_session_url(session, $0) } }
  }

  // https://developer.apple.com/documentation/uikit/uiscenedelegate/scenediddisconnect(_:)
  func sceneDidDisconnect(_ scene: UIScene) {
    stopObservingWallClock(self)
    _ = AccountLinks.of(deliveryOwner)?.take(self)
    location = ""
    // The view goes before the origin it was made from.
    disconnectCalls(self)
    remount { nil }
    end()
    window = nil
  }

  /// The scene is gone, and its view. The origin and the delivery host go with it.
  func end() {
    host = nil
    closeOriginDelivery(deliveryOwner)
  }
}

/// Only a link that is still on screen when the person signs in follows them into
/// the new view. Each window keeps its own address until its first rows are ready.
@MainActor
private final class AccountLinks {
  private static let key = unsafeBitCast(AccountLinks.self, to: UnsafeRawPointer.self)
  private let pages = NSMapTable<AccountOriginStartup, NSString>.weakToStrongObjects()
  private var awaitingRows = false

  static func of(_ owner: NSObject) -> AccountLinks? {
    objc_getAssociatedObject(owner, key) as? AccountLinks
  }

  static func remember(_ scene: AccountOriginStartup, _ place: String) {
    let owner = scene.deliveryOwner
    let links = of(owner) ?? AccountLinks()
    guard !links.awaitingRows else { return }
    links.pages.setObject(place as NSString, forKey: scene)
    objc_setAssociatedObject(owner, key, links, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  func take(_ scene: AccountOriginStartup) -> String? {
    defer {
      pages.removeObject(forKey: scene)
      detachIfEmpty(scene.deliveryOwner)
    }
    return awaitingRows ? pages.object(forKey: scene) as String? : nil
  }

  private func detachIfEmpty(_ owner: NSObject) {
    if pages.count == 0 {
      objc_setAssociatedObject(owner, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  func pump(
    _ origin: UnsafeMutableRawPointer, _ owner: NSObject, _ pump: (UnsafeMutableRawPointer) -> Bool
  ) -> Bool {
    // Only a signed-out page can cross sign-in. After the pump its engine may be gone.
    if !awaitingRows {
      guard exact_account_origin_login(origin) == 1 else {
        objc_setAssociatedObject(owner, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return pump(origin)
      }
      for case let scene as AccountOriginStartup in pages.keyEnumerator().allObjects
      where scene.linkedPage != pages.object(forKey: scene) as String? {
        pages.removeObject(forKey: scene)
      }
    }
    let changed = pump(origin)
    let login = exact_account_origin_login(origin)
    if login == 2 {
      awaitingRows = true
    } else if awaitingRows || login != 1 {
      pages.removeAllObjects()
    }
    detachIfEmpty(owner)
    return changed
  }
}

@inline(__always)
@MainActor private func windowlessView(_: some UIViewController) -> SessionView? { nil }
@inline(__always)
@MainActor private func connectingAccount<T>(_ scene: T) -> T { scene }
@inline(__always)
@MainActor private func disconnectCalls(_: some UIViewController) {}
@inline(__always)
@MainActor private func mountCallReader(_: some UIViewController, _: SessionView?) {}
@inline(__always)
@MainActor private func pumpAccountModules<T>(_: T?) {}

@MainActor private func observeWallClock(_: some UIViewController) {}
@MainActor private func stopObservingWallClock(_: some UIViewController) {}
@MainActor private func followPage(_: some UIViewController, _: some UIView) {}

// Without delivery these private generic fallbacks compile to nothing; an app with
// `delivery.json` carries the account scene's own in `Links.swift`, which outrank them.
@inline(__always)
private func originDeliveryPlan<T: NSObject>(_: T) -> String? { nil }
@inline(__always)
private func lendOriginDelivery<T: NSObject>(_: T, to _: SessionView) {}
@inline(__always)
private func keepOriginDelivery<T: NSObject>(_: T, from _: SessionView) {}
@inline(__always)
private func closeOriginDelivery<T: NSObject>(_: T) {}

@MainActor private func pressIconRow(_: some UIViewController, _: UIApplicationShortcutItem) -> Bool
{
  false
}
@MainActor private func connectShortcut(_: some UIViewController, _: UIScene.ConnectionOptions) {}
@MainActor private func openingShortcut(_: some UIViewController, _ fallback: String) -> String {
  fallback
}

private func waitingForLogin<T>(_: T) -> Bool { false }
@MainActor private func keepOriginRecord(
  _: some UIViewController, _: UISceneSession, _: UIScene.ConnectionOptions
) {}
@MainActor private func takeOriginRecord(_: some UIViewController) -> NSUserActivity? { nil }

@MainActor private func scheduleAccountStreamFrame<T>(_ view: @autoclosure () -> T?) {}
