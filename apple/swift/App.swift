import UIKit

// Core Animation commits in a before-waiting observer. This observer runs after it.
@discardableResult
func afterFrameCommit(_ action: @escaping () -> Void) -> CFRunLoopObserver? {
  let observer = CFRunLoopObserverCreateWithHandler(
    nil, CFRunLoopActivity.beforeWaiting.rawValue, false, CFIndex.max
  ) { _, _ in action() }
  CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
  return observer
}

#if OBSERVATION
  import os
  // Simulator checks wait for these events; a fixed checkpoint can read the screen before delivery.
  let entryLog = Logger(subsystem: "org.exact.skeleton", category: "entry")
  func logEvent(_ fields: [String: Any]) {
    do {
      let bytes = try JSONSerialization.data(
        withJSONObject: fields, options: [.sortedKeys, .withoutEscapingSlashes])
      entryLog.log("\(String(decoding: bytes, as: UTF8.self), privacy: .public)")
    } catch { entryLog.error("event refused: \(String(describing: error), privacy: .public)") }
  }
#endif
// With a scene manifest, UIKit sends URLs only to the scene delegate.
@main
final class AppDelegate: LaunchAppDelegate, UIApplicationDelegate {
  // Keep UIKit's C entry point visible to tools that launch the stamped host.
  static func main() {
    UIApplicationMain(
      CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AppDelegate.self))
  }

  private var exactApp: UnsafeMutableRawPointer?
  var loadedExactApp: UnsafeMutableRawPointer? { exactApp }
  private var nextSessionId: UInt64 = 0
  private var didConnectWindow = false
  func takeLaunchURL() -> String? {
    guard !didConnectWindow else { return nil }
    didConnectWindow = true
    guard let url = argument("--url"), !url.isEmpty else { return nil }
    return url
  }
  func sharedExactApp() -> UnsafeMutableRawPointer? {
    ensureSharedExactApp(self, &exactApp)
  }
  func allocateSessionId() -> UInt64 {
    nextSessionId &+= 1
    return nextSessionId
  }
  deinit { destroySharedExactApp(self, &exactApp) }
  func application(
    _ application: UIApplication, configurationForConnecting session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    guard ownsScene(session) else { return session.configuration }
    prepareRenderer(application)
    let configuration = UISceneConfiguration(name: "Exact", sessionRole: session.role)
    configuration.delegateClass = appSceneDelegate(SceneDelegate.self)
    return configuration
  }
}
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  private func activityLocation(_ activity: NSUserActivity) -> String? {
    if let raw = activity.userInfo?["exactUrl"] as? String, !raw.isEmpty { return raw }
    // The engine reads a web address by the web's rule only while it has its scheme.
    return activity.webpageURL?.absoluteString
  }
  // A launch by URL carries it here, never to scene(_:openURLContexts:).
  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    let activities = options.userActivities
    let spotlight = spotlightActivity(activities)
    let activity = spotlight == nil ? activities.first : nil
    guard let scene = scene as? UIWindowScene else { return }
    let controller = makeWindowScreen(scene)
    let url =
      options.urlContexts.first?.url.absoluteString ?? quickActionLocation(controller, options)
      ?? reminderLocation(scene, options) ?? spotlightLaunch(spotlight)
      ?? activity.flatMap(activityLocation)
    let restorable = supportsWindowRestoration(controller)
    let incoming: String?
    if restorable {
      // Consume the process argument even when this window has its own destination.
      let launchURL = (UIApplication.shared.delegate as? AppDelegate)?.takeLaunchURL()
      incoming = url ?? launchURL
    } else {
      incoming = url ?? argument("--url") ?? "exact3:///"
    }
    let location = sceneLocation(controller, incoming ?? "exact3:///", options.urlContexts.count)
    controller.location = location ?? "exact3:///"
    #if OBSERVATION
      logEvent([
        "event": "entry", "via": "willConnectTo", "url": location == nil ? "" : (url ?? ""),
      ])
    #endif
    let info = activity?.userInfo
    var rooted = info?["rooted"] as? Bool ?? (info?["exactUrl"] != nil)
    if restorable, incoming == nil || location == nil {
      controller.restorationActivity = session.stateRestorationActivity
      rooted = rooted || controller.restorationActivity?.userInfo?["rooted"] as? Bool == true
      if incoming == nil, controller.restorationActivity == nil {
        controller.location = freshWindowLocation(controller)
      }
    }
    controller.rootedLaunch = rooted
    controller.isPrimaryScene = !rooted && UIApplication.shared.connectedScenes.count <= 1
    prepareAppTransport(controller)
    observeWallClock(controller)
    hearPads(controller)
    #if FIELD_KEYS
      let window = KeyWindow(windowScene: scene)
    #else
      let window = UIWindow(windowScene: scene)
    #endif
    applyWindowAccent(window)
    #if ACCEPTANCE
      configureAcceptanceWindow(window)
    #endif
    window.rootViewController = controller
    self.window = window
    observeFrameHealth(window)
    window.makeKeyAndVisible()
  }
  func stateRestorationActivity(for scene: UIScene) -> NSUserActivity? {
    guard let controller = window?.rootViewController as? ScreenController else { return nil }
    guard supportsWindowRestoration(controller) else { return nil }
    if let pending = controller.restorationActivity { return pending }
    guard let session = controller.sessions.first else { return nil }
    return session.exportWindowRestorationActivity()
  }
  func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
    guard let controller = window?.rootViewController as? ScreenController else { return }
    controller.sessions.forEach { $0.syncWindowAuthFence() }
    if continueSpotlight(controller, userActivity) { return }
    if let target = activityLocation(userActivity) {
      let reusedSameURL =
        (userActivity.userInfo?["reuse"] as? Bool) == true
        && controller.sessions.contains { $0.isWindowAtURL(target) }
      if !reusedSameURL { controller.open(target) }
    }
  }
  func sceneWillEnterForeground(_ scene: UIScene) {
    guard let screen = window?.rootViewController as? ScreenController else { return }
    refreshWallClock(screen)
    screen.sessions.forEach { $0.syncWindowAuthFence() }
    resumeRestoration(screen, scene)
    observeLaunchForeground(screen)
    receiveSharedText(screen, foreground: true)
    askForMicrophone(screen)
  }
  func sceneDidDisconnect(_ scene: UIScene) {
    let screen = window?.rootViewController as? ScreenController
    stopLiveDevReloader(screen)
    suspendRestoration(screen)
    screen?.sessions.forEach { $0.dispose() }
  }
  func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
    guard let url = contexts.first?.url,
      let controller = window?.rootViewController as? ScreenController,
      let location = sceneLocation(controller, url.absoluteString, contexts.count)
    else { return }
    #if OBSERVATION
      logEvent([
        "event": "entry", "via": "openURLContexts", "url": url.absoluteString,
        "connected": window != nil,
      ])
    #endif
    controller.open(location)
  }
  #if DEVELOPMENT
    // The system routes an app's open of its own URL to scene(_:openURLContexts:) without the
    // confirmation it asks of a person for an open from another process; checks qualify the entry so.
    var ownURL = argument("--open-own-url")
    func sceneDidBecomeActive(_ scene: UIScene) {
      guard let text = ownURL else { return }
      ownURL = nil
      guard let url = URL(string: text) else {
        NSLog("Exact refused: --open-own-url %@ is not a URL; pass one such as exact3:///", text)
        return
      }
      // The launch location is handled before the URL leaves the app.
      window?.layoutIfNeeded()
      #if OBSERVATION
        logEvent(["event": "openOwnURL", "url": text])
      #endif
      UIApplication.shared.open(url) { opened in
        #if OBSERVATION
          logEvent(["event": "ownURLOpened", "url": text, "opened": opened])
        #endif
        if !opened {
          NSLog(
            "Exact refused: the system did not open %@; check the URL scheme in Info.plist", text)
        }
      }
    }
  #endif
}
private func simulatorArgument(_: some StringProtocol) -> String? { nil }
func argument(_ name: String) -> String? {
  guard let index = CommandLine.arguments.firstIndex(of: name),
    index + 1 < CommandLine.arguments.count
  else { return simulatorArgument(name) }
  return CommandLine.arguments[index + 1]
}
/// A reported docked rectangle can be smaller than the bottom safe area.
/// Only the unobserved guide needs its resting safe-area band filtered out.
@MainActor
func dockedKeyboardFrame(in host: UIView) -> CGRect? {
  guard #available(iOS 15.0, *) else { return nil }
  if let observed = observedKeyboardOverlap(host) {
    return observed.isEmpty ? nil : observed
  }
  let kb = host.keyboardLayoutGuide.layoutFrame
  let safeBottom = max(0, host.safeAreaInsets.bottom)
  // During rotation UIKit can move the resting portrait guide to the new
  // bottom before updating its size. Only a docked guide occludes the window.
  let safe = host.safeAreaLayoutGuide.layoutFrame
  let safeMaxY = safe.maxY
  guard !safe.isEmpty, kb.height.isFinite, kb.minY.isFinite, safeMaxY.isFinite,
    kb.minX.isFinite, kb.maxX.isFinite, kb.minX <= safe.minX + 1, kb.maxX >= safe.maxX - 1,
    kb.maxY >= host.bounds.maxY - 1,
    kb.height > safeBottom + 0.5, kb.minY < safeMaxY - 0.5
  else { return nil }
  return kb
}

@MainActor
func openKeyboardMinY(in host: UIView) -> CGFloat? {
  dockedKeyboardFrame(in: host)?.minY
}

/// How much of a sheet's page the docked keyboard covers. UIKit keeps the page's own height.
@MainActor
func sheetKeyboardDepth(_ view: SessionView, _ page: CGRect, in content: UIView?) -> CGFloat {
  guard !keepsViewportHeight(view), !readsKeyboardHeight(view), let host = view.superview,
    let content, content.window === host.window, let keys = dockedKeyboardFrame(in: host)
  else { return 0 }
  let top = returningSheetTop(content, host, keys) ?? content.convert(keys, from: host).minY
  return min(page.height - 1, max(0, page.maxY - top))
}

private func returningSheetTop(_: some UIView, _: UIView, _: CGRect) -> CGFloat? { nil }
@MainActor private func observeWallClock(_: some UIViewController) {}
@MainActor private func hearPads(_: some UIViewController) {}
@MainActor private func prepareRenderer(_: some UIApplication) {}
@MainActor private func observeFrameHealth(_: some UIView) {}
@MainActor private func refreshWallClock(_: some UIViewController) {}
@MainActor private func receiveSharedText(_: some UIViewController, foreground: Bool) {}
@MainActor private func askForMicrophone(_: some UIViewController) {}
@inline(__always) private func spotlightActivity<T>(_: T) -> NSUserActivity? { nil }
@inline(__always) private func spotlightLaunch<T>(_: T) -> String? { nil }
@inline(__always) private func continueSpotlight(_: some UIViewController, _: NSUserActivity)
  -> Bool
{
  false
}
@MainActor @inline(__always) private func launchWhenMounted<V: UIView>(
  _ screen: ScreenController, _ view: V, _ launch: (ScreenController, V) -> Void
) {
  launch(screen, view)
}
@MainActor private func readyForClicks(_: some UIView) {}
@MainActor private func reminderLocation<T>(_: some UIScene, _: T) -> String? { nil }
@MainActor private func quickActionLocation(
  _: some UIViewController, _: UIScene.ConnectionOptions
) -> String? { nil }

@MainActor private func makeWindowScreen<T: UIScene>(_: T) -> ScreenController {
  ScreenController()
}

class ScreenController: WindowScreen {
  var location = "exact3:///"
  var isPrimaryScene = true
  var rootedLaunch = false
  var restorationActivity: NSUserActivity?
  var sessions: [SessionView] = []
  // The first session can paint before its sibling has been added.
  var soleSession: SessionView? { count == 1 && sessions.count == 1 ? sessions.first : nil }
  #if RESIDENT
    var listener: ResidentListener?
  #endif
  #if ACCEPTANCE
    var acceptanceChecks: [AnyObject] = []
    private var appearedForAcceptance = false
    override func viewDidAppear(_ animated: Bool) {
      super.viewDidAppear(animated)
      guard !appearedForAcceptance else { return }
      appearedForAcceptance = true
      runAcceptanceAfterAppear()
    }
  #endif
  private var count = 1
  #if OBSERVATION
    var firstSlot = 0
    var observer: FrameObserver?
  #endif
  override func loadView() {
    view = UIView()
    view.backgroundColor = .systemBackground
  }
  private func keyboardAdjustedArea(_ base: CGRect) -> CGRect {
    let kbMinY = openKeyboardMinY(in: view)
    recordKeyboardLayout(self, base, kbMinY)
    if let kbMinY, kbMinY < base.maxY, kbMinY > base.minY {
      return CGRect(x: base.minX, y: base.minY, width: base.width, height: kbMinY - base.minY)
    }
    return base
  }
  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    prepareKeyboardHost(self)
    let area = keyboardAdjustedArea(view.safeAreaLayoutGuide.layoutFrame)
    guard area.width > 0 && area.height > 0 else { return }
    sessions.forEach { scheduleModalBoundsSyncHook($0) }
    // Every later layout carries the platform's size, safe area and text size to the sessions.
    guard sessions.isEmpty else {
      #if VIEWPORT
        return sessions.forEach { fitViewport($0, cover: $0.viewportCover) }
      #else
        return resized(
          sessions.enumerated().map { idx, s in s.resize(slot(idx, of: area)) }.contains(true))
      #endif
    }
    openSessions(in: area)
  }

  @inline(__always) final func mountSessions(
    _ indices: Range<Int>, location: String, launch: Bool = true, frame: (Int) -> CGRect
  ) {
    let appDelegate = UIApplication.shared.delegate as? AppDelegate
    let sharedApp = appDelegate?.sharedExactApp()
    for i in indices {
      let session: SessionView
      if let pending = adoptPendingSession(appDelegate, frame(i)) {
        session = pending
      } else {
        let sessionId = appDelegate?.allocateSessionId() ?? UInt64(i + 1)
        session = SessionView(
          frame: frame(i), identity: sessionId, openAtCreation: false,
          exactApp: sharedApp, isPrimary: isPrimaryScene && i == 0, rooted: rootedLaunch,
          screen: self
        )
      }
      recordSession(&sessions, i, session)
      #if ACCEPTANCE
        session.prepareAcceptanceTraitsOnMount()
      #endif
      mountPreview(view, session)
      installAppTransport(self, session)
      installIbexCarrier(self, session)
      followPage(self, session)
      followPlacedWidgets(session)
      followWatchState(session)
      adoptLaunchedModules(self, session)
      #if !RESIDENT
        guard launch else { continue }
        launchWhenMounted(self, session) { screen, session in
          let activity = i == 0 ? screen.restorationActivity : nil
          if activity != nil { screen.restorationActivity = nil }
          session.open(location, launching: true)
          if let activity { _ = session.restoreWindowActivity(activity) }
          readyForClicks(session)
        }
      #endif
    }
  }

  /// Called at each layout that finds no session.
  func openSessions(in area: CGRect) {
    count = CommandLine.arguments.contains("--two") ? 2 : 1
    mountSessions(0..<count, location: location) { slot($0, of: area) }
    #if RESIDENT
      if let first = sessions.first, first.session != nil, let path = argument("--host-socket") {
        do { listener = try ResidentListener(first, path) } catch {
          first.refuse(String(describing: error))
        }
      } else if let first = sessions.first {
        first.openInteractive(location)
        if let path = argument("--edit-socket") {
          do { listener = try ResidentListener(first, path) } catch {
            NSLog("Cannot listen for Contract saves: %@", String(describing: error))
          }
        }
      }
    #endif
    #if ACCEPTANCE
      attachScreenAcceptanceSuites(in: area)
    #endif
    handled(location)
    startLiveDevReloader(self)
    receiveSharedText(self, foreground: false)
    #if NOTES && DEVELOPMENT && !RESIDENT
      if CommandLine.arguments.contains("--notes-suite"), let first = sessions.first {
        notes = NotesDrive(first)
        notes?.start()
      }
    #endif
  }
  #if NOTES && DEVELOPMENT && !RESIDENT
    var notes: NotesDrive?
  #endif
  // Re-fit sessions when safe-area insets settle or change (e.g. Dynamic Island / home indicator).
  override func viewSafeAreaInsetsDidChange() {
    super.viewSafeAreaInsetsDidChange()
    view.setNeedsLayout()
  }
  // A text size change asks for a layout, which resizes the sessions.
  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if previous?.preferredContentSizeCategory != traitCollection.preferredContentSizeCategory {
      view.setNeedsLayout()
    }
  }
  #if VIEWPORT
    // Document regions read this controller's layout margins.
    override func viewLayoutMarginsDidChange() {
      super.viewLayoutMarginsDidChange()
      view.setNeedsLayout()
    }

    func fitViewport(_ session: SessionView, cover: Bool) {
      guard let idx = sessions.firstIndex(where: { $0 === session }) else { return }
      let raw =
        cover || usesOwnerViewport(session) ? view.bounds : view.safeAreaLayoutGuide.layoutFrame
      let area = keepsViewportHeight(session) ? raw : keyboardAdjustedArea(raw)
      _ = session.resize(previewFrame(session, slot(idx, of: area)))
    }
  #endif
  private func slot(_ index: Int, of area: CGRect) -> CGRect {
    #if OBSERVATION
      let index = firstSlot + index
    #endif
    let h = area.height / CGFloat(count)
    return CGRect(x: area.minX, y: area.minY + h * CGFloat(index), width: area.width, height: h)
  }
  func open(_ location: String) {
    // An address can arrive after the scene connects and before its first layout.
    if sessions.isEmpty {
      (self.location, restorationActivity, rootedLaunch) = (location, nil, false)
      return
    }
    sessions.forEach { $0.open(location) }
    handled(location)
  }
  private func resized(_ changed: Bool) {
    #if OBSERVATION
      guard changed else { return }
      logEvent([
        "event": "resized", "contentSize": traitCollection.preferredContentSizeCategory.rawValue,
        "sessions": sessions.map { $0.observation() },
      ])
    #endif
  }
  private func handled(_ location: String) {
    #if OBSERVATION
      logEvent([
        "event": "handled", "location": location, "main": Thread.isMainThread,
        "sessions": sessions.map { s -> [String: Any] in
          let o = s.observation()
          let nodes = o["nodes"] as? [[String: Any]] ?? []
          return [
            "session": o["session"] ?? 0, "revision": o["revision"] ?? 0,
            "label": nodes.first?["text"] ?? "", "refusal": o["refusal"] ?? "",
          ]
        },
      ])
      #if NOTES && DEVELOPMENT && !RESIDENT
        if CommandLine.arguments.contains("--notes-suite") { return }
      #endif
      if argument("--tree") != nil {
        if argument("--navigation-walk") != nil && observer != nil { return }
        observer = FrameObserver(controller: self)
        observer?.start()
      }
      armLaunchMark()
    #endif
  }
}
#if !REFERENCE
  extension SessionView {
    @inline(__always)
    func rootAccessibility(_ content: () -> [Any]) -> [Any] {
      #if ALERTS
        if dialogues.coversAccessibility(of: dialogues.hostController()) { return [] }
      #endif
      guard let elements = navigationAccessibility(content) else { return [] }
      return appendTabBarAccessibility(self, elements)
    }
  }
#endif
#if NAVIGATION || ALERTS
  extension UIViewController {
    var inPresentedSheet: Bool {
      // UIKit can supply sheet configuration before anything is presented.
      guard let nav = navigationController else { return false }
      return nav.presentingViewController?.presentedViewController === nav
        && nav.presentationController is UISheetPresentationController
    }
  }

  final class SceneContent: SceneContentBase {
    weak var host: SessionView? {
      didSet {
        if let host { bindLinkDestination(host, self) }
      }
    }
    #if COLOUR_SCOPES
      // An adopted route or presented sheet can inherit its controller's style after host layout.
      override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        if traitCollection.hasDifferentColorAppearance(comparedTo: previous) {
          host?.scheduleAppearanceRefresh()
        }
      }
    #endif
    #if APPEARANCE
      override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        sceneHit(self, point, event)
      }
    #endif
    #if NAVIGATION
      override func didMoveToWindow() {
        super.didMoveToWindow()
        pageOrigin = nil
        // A page shown again at its old size has no layout of its own. Its bar can be another.
        if window != nil { setNeedsLayout() }
        guard window == nil, let host,
          let nav = (next as? UIViewController)?.navigationController,
          let group = host.modals.group(of: nav),
          let root = host.snapshot?.entries.first(where: { $0.modal_group == group }),
          root.presentation == ScenePresentation.sheet.rawValue,
          let generation = host.snapshot?.node(root.node)?.generation
        else { return }

        // UIKit can detach a sheet without reporting dismissal. A covered sheet also
        // leaves the window, but keeps its presenter after the transition.
        let owner = host.modals.dismissalOwners[group] ?? (root.visit, root.node, generation)
        DispatchQueue.main.async { [weak host, weak nav] in
          guard let host, let nav, host.modals.navigation[group] === nav,
            nav.presentingViewController == nil, nav.viewIfLoaded?.window == nil
          else { return }
          host.finishSheetDismissal(group, owner)
        }
      }

      override func layoutSubviews() {
        super.layoutSubviews()
        reportLayout()
      }
      private func reportLayout() {
        guard let host else { return }
        sceneContentDidLayoutHook(host, self)
        // Another title or page can change the bar alone. What stands below the page ends with it.
        if host.contentRect.size != host.viewport { host.setNeedsLayout() }
        followOrigin(host)
      }
      var pageOrigin: CGPoint?
      override func layoutMarginsDidChange() {
        super.layoutMarginsDidChange()
        followBar()
      }
      override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        followBar()
      }
      private var barMoves = 0
      // UIKit can move a bar after it has laid out the page, so the page lays out again.
      // During an animated push each of these layouts can expand or shrink a large title once
      // more, and the pass never ends. Rotation, the most in ordinary use, moves the edges 8
      // times in one turn of the run loop. After 20, report the last position in the next turn.
      private func followBar() {
        if barMoves == 0 {
          DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let unreported = barMoves > 20 && window != nil
            barMoves = 0
            if unreported { reportLayout() }
          }
        }
        barMoves += 1
        if barMoves <= 20 { setNeedsLayout() }
      }
    #endif
    private func exposedElements(_ read: (SessionView) -> [Any]) -> [Any]? {
      #if ALERTS
        if host?.dialogues.coversAccessibility(of: next as? UIViewController) == true { return [] }
      #endif
      return host.map(read)
    }
    override var accessibilityElements: [Any]? {
      get { exposedElements { $0.accessibleContent(UInt32(tag)) } }
      set { super.accessibilityElements = newValue }
    }
    #if TEST_IDENTIFIERS
      @available(iOS 17.0, *)
      override var automationElements: [Any]? {
        get {
          exposedElements {
            containerAutomationList(self, $0.accessibleContent(UInt32(tag), forAutomation: true))
          }
        }
        set { super.automationElements = newValue }
      }
    #endif
  }
#endif

@inline(__always)
private func adoptPendingSession<T: UIResponder>(_: T?, _: @autoclosure () -> CGRect)
  -> SessionView?
{ nil }

@inline(__always)
private func recordSession<T>(_ sessions: inout [T], _: Int, _ session: T) {
  sessions.append(session)
}

@inline(__always)
private func ownsScene(_ session: some AnyObject) -> Bool { true }

@inline(__always)
private func appSceneDelegate<T: UIResponder>(_ ordinary: T.Type) -> AnyClass { ordinary }
private func ensureSharedExactApp(_: some UIResponder, _ slot: inout UnsafeMutableRawPointer?)
  -> UnsafeMutableRawPointer?
{ nil }
private func destroySharedExactApp(_: some UIResponder, _ slot: inout UnsafeMutableRawPointer?) {}
private func appendTabBarAccessibility(_: some UIView, _ base: [Any]) -> [Any] { base }
func applyWindowAccent(_: some UIView) {}
private func sceneContentDidLayoutHook(_: some UIView, _: UIView) {}
@MainActor @inline(__always) private func mountPreview(_ parent: UIView, _ view: some UIView) {
  parent.addSubview(view)
}
@inline(__always) private func previewFrame(_: some UIView, _ area: CGRect) -> CGRect { area }
private func keepsViewportHeight(_: some UIView) -> Bool { false }
@MainActor private func readsKeyboardHeight(_: some UIView) -> Bool { false }
private func scheduleModalBoundsSyncHook(_: some UIView) {}
private func installIbexCarrier<S: UIViewController, V: UIView>(_: S, _: V) {}
@MainActor private func followWatchState(_: some UIView) {}
@MainActor private func followPlacedWidgets(_: some UIView) {}
@MainActor private func followPage(_: some UIViewController, _: some UIView) {}
@MainActor private func adoptLaunchedModules(_: some UIViewController, _: some UIView) {}
private func usesOwnerViewport(_: some UIView) -> Bool { false }
private func prepareKeyboardHost<S: UIViewController>(_: S) {}
private func recordKeyboardLayout<S: UIViewController>(_: S, _: CGRect, _: CGFloat?) {}
private func observedKeyboardOverlap<V: UIView>(_: V) -> CGRect? { nil }

@inline(__always) func sceneLocation<T: UIViewController>(
  _ controller: T, _ raw: String, _ entries: @autoclosure () -> Int
) -> String? { raw }
@MainActor private func startLiveDevReloader(_: some UIViewController) {}
@MainActor private func stopLiveDevReloader<T: UIViewController>(_: T?) {}
@MainActor private func resumeRestoration(_: some UIViewController, _: UIScene) {}
@MainActor private func suspendRestoration<T: UIViewController>(_: T?) {}
private func supportsWindowRestoration(_: some UIViewController) -> Bool { false }

@inline(__always) private func freshWindowLocation<T: UIViewController>(_: T) -> String {
  "exact3:///"
}
