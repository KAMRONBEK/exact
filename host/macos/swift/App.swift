import AppKit
import CoreText
import Foundation

@MainActor private func receiveMacClicks(_: some NSObject) -> Bool { false }

// NSData keeps a stable address for the lifetime of the bundle. A Data
// buffer borrowed through withUnsafeBytes alone ends with the closure.
private let bundledPlan: NSData? = {
  guard let planURL = Bundle.main.url(forResource: "plan", withExtension: "bin") else { return nil }
  guard let raw = try? NSData(contentsOf: planURL, options: .mappedIfSafe) else { return nil }
  return loadBundledPlan(raw)
}()

@_cdecl("exact_mac_bundled_plan")
public func exactMacBundledPlan(_ count: UnsafeMutablePointer<Int>) -> UnsafeRawPointer? {
  count.pointee = bundledPlan?.length ?? 0
  return bundledPlan?.bytes
}

let macAppName =
  Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
  ?? ProcessInfo.processInfo.processName

/// A menu bar section. Its identifier is the English or authored name in every language.
@MainActor func macMenuSection(_ name: String, title: String) -> NSMenuItem {
  let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
  identifyMacMenu(item, name)
  item.submenu = NSMenu(title: title)
  return item
}

// The first draw of each weight reads its glyph metadata. Give one thread a head
// start before the menu bar and the window draw text on several threads.
private func prepareMacMenuFonts() {
  guard let regular = CTFontCreateUIFontForLanguage(.system, 13, nil),
    let bold = CTFontCreateUIFontForLanguage(.emphasizedSystem, 13, nil),
    let context = CGContext(
      data: nil, width: 16, height: 16, bitsPerComponent: 8, bytesPerRow: 0,
      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
    )
  else { return }
  for font in [regular, macSystemTextWeight(regular, 500), bold] {
    var character = UInt16(UInt8(ascii: "i"))
    var glyph = CGGlyph()
    var origin = CGPoint(x: 4, y: 4)
    if CTFontGetGlyphsForCharacters(font, &character, &glyph, 1) {
      CTFontDrawGlyphs(font, &glyph, &origin, 1, context)
    }
  }
}

let macLaunchAppearance: NSAppearance? = {
  let args = ProcessInfo.processInfo.arguments
  guard let i = args.firstIndex(of: "--exact-appearance"), i + 1 < args.count else { return nil }
  switch args[i + 1].lowercased() {
  case "dark": return NSAppearance(named: .darkAqua)
  case "light": return NSAppearance(named: .aqua)
  default: return nil
  }
}()

/// A misspelled flag, or a report flag with no report, would otherwise run the app without what
/// it asked for.
private func refuseMacFlags() {
  let reporting = [
    "probe", "probe-wait-ms", "snapshot-png", "script", "exit-after-probe", "settings-dir",
  ].map { "--exact-" + $0 }
  let known =
    reporting + macScrollerFlags
    + ["background", "appearance", "control-socket", "fixtures", "origin-dir"]
    .map { "--exact-" + $0 }
  let args = CommandLine.arguments
  if let unknown = args.first(where: { $0.hasPrefix("--exact-") && !known.contains($0) }) {
    let nearest = known.max {
      unknown.commonPrefix(with: $0).count < unknown.commonPrefix(with: $1).count
    }
    fputs("exact-macos: unknown flag \(unknown). The nearest is \(nearest!).\n", stderr)
    exit(EXIT_FAILURE)
  }
  let report = args.drop { $0 != "--exact-probe" }.dropFirst().first ?? ""
  if report.isEmpty || report.hasPrefix("--"), let flag = args.first(where: reporting.contains) {
    fputs("exact-macos: \(flag) needs a report. Provide --exact-probe <report.json>.\n", stderr)
    exit(EXIT_FAILURE)
  }
}

private enum HiddenTitleFrame {
  static let key = unsafeBitCast(HiddenTitleFrame.self, to: UnsafeRawPointer.self)
}

extension ExactWindow {
  static let headless = ProcessInfo.processInfo.arguments.contains("--exact-background")
  static let options =
    Bundle.main.object(forInfoDictionaryKey: "ExactWindow") as? [String: Any] ?? [:]
  static let openingRect = NSRect(
    x: 0, y: 0, width: options["width"] as? Double ?? 900,
    height: options["height"] as? Double ?? 640)
  private static let openingBackground: NSColor = {
    guard let pair = options["background"] as? [Int], pair.count == 2 else {
      return .windowBackgroundColor
    }
    return NSColor(name: nil) { appearance in
      let rgb = pair[appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? 1 : 0]
      return NSColor(
        srgbRed: CGFloat(rgb >> 16 & 255) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
        blue: CGFloat(rgb & 255) / 255, alpha: 1)
    }
  }()
  private static let minimumContentSize = NSSize(
    width: options["minWidth"] as? Double ?? 320, height: options["minHeight"] as? Double ?? 240)

  convenience init(title: String, contentRect: NSRect, style: StyleMask, named: Bool) {
    self.init(contentRect: contentRect, styleMask: style, backing: .buffered, defer: true)
    self.title = title
    backgroundColor = macosHasWindowBackground ? Self.openingBackground : .windowBackgroundColor
    if macosCanHideButtons, named, Self.options["trafficLights"] as? Bool == false {
      styleMask.insert(.fullSizeContentView)
      titleVisibility = .hidden
      titlebarAppearsTransparent = true
      titlebarSeparatorStyle = .none
      for button in [ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
        standardWindowButton(button)?.isHidden = true
      }
      setContentSize(contentRect.size)
    } else if macosHasHiddenTitle, named, Self.options["hiddenTitle"] as? Bool == true {
      objc_setAssociatedObject(self, HiddenTitleFrame.key, true, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      titleVisibility = .hidden
      titlebarAppearsTransparent = true
      titlebarSeparatorStyle = .none
      toolbarStyle = Self.options["compactToolbar"] as? Bool == true ? .unifiedCompact : .unified
      let opening = NSToolbar(identifier: "exact.opening")
      opening.displayMode = .iconOnly
      toolbar = opening
      // Attaching a toolbar can add the old title bar's height to the content.
      setContentSize(contentRect.size)
    }
    if named { contentMinSize = Self.minimumContentSize }
    if let macLaunchAppearance { appearance = macLaunchAppearance }
    // Automatic restoration can stall scrolling on the window server.
    // ARC owns the window and the session builds its key-view loop on demand.
    (isRestorable, isReleasedWhenClosed, autorecalculatesKeyViewLoop) = (false, false, false)
    center()
  }
}

extension NSSize {
  /// AppKit applies the minimum of a window only while a person resizes it.
  func atLeast(_ least: NSSize) -> NSSize {
    NSSize(width: max(width, least.width), height: max(height, least.height))
  }
}

extension NSWindow {
  var hasHiddenWindowButtons: Bool {
    macosCanHideButtons && self is ExactWindow
      && standardWindowButton(.closeButton)?.isHidden == true
      && ExactWindow.options["trafficLights"] as? Bool == false
  }

  var reservesWindowButtons: Bool {
    macosHasHiddenTitle && objc_getAssociatedObject(self, HiddenTitleFrame.key) != nil
  }

  /// Keeps the height of an open or restored window after its title bar changed. An opening window
  /// keeps its content size and its top edge, unless that moves its bottom edge behind the Dock.
  func keepTop(of current: NSRect) {
    let window = self as? ExactWindow
    let kept = window?.sessionView?.firstFrameTime == nil ? window?.restored : current
    let before = kept ?? current
    var settled = frame
    if let kept { settled.size.height = max(kept.height, minSize.height) }
    settled.origin.y = before.maxY - settled.height
    guard settled != frame, let visible = (screen ?? .main)?.visibleFrame,
      settled.minY >= visible.minY || before.minY < visible.minY
    else { return }
    setFrame(settled, display: false)
  }
}

@main
final class ExactMacAppDelegate: NSObject, NSApplicationDelegate {
  private var window: ExactWindow?
  private(set) var sessionView: SessionView?
  private(set) var started = false
  private var launchParts = MacLaunchParts()
  var retiringSessions: [ObjectIdentifier: SessionView] = [:]
  private var sigtermSource: DispatchSourceSignal?
  var windowRegistryStorage: AnyObject?
  var keptWindow = MacKeptWindow()
  var appHandle: UnsafeMutableRawPointer?
  var planData: Data = Data()
  var mainMenuControllerStorage: AnyObject?

  @MainActor static func main() {
    MacLaunchParts.registerDefaults()
    let regular = !ExactWindow.headless && !macAccessory
    if regular { DispatchQueue.global(qos: .userInitiated).async { prepareMacMenuFonts() } }
    prepareMacUniform()
    let app = NSApplication.shared
    let delegate = ExactMacAppDelegate()
    app.delegate = delegate
    installMacDocuments()
    app.setActivationPolicy(regular ? .regular : .accessory)
    withExtendedLifetime(delegate) {
      if ExactWindow.headless {
        // Offscreen sessions use timers and the main queue. AppKit's event
        // loop can wait on the login session's text services before either.
        autoreleasepool {
          if !reopenMacUpdate(delegate) { delegate.startIfNeeded() }
        }
        RunLoop.main.run()
      } else {
        app.run()
      }
    }
  }

  /// Give an opening document, link, reminder or Spotlight selection the first window.
  func applicationWillFinishLaunching(_ notification: Notification) {
    let waitsForReminder = receiveMacClicks(self)
    if reopenMacUpdate(self) { return }
    let info = Bundle.main.infoDictionary ?? [:]
    let waits = ["CFBundleURLTypes", "CFBundleDocumentTypes", "UTExportedTypeDeclarations"]
    if !waitsForReminder, !waitsForMacRestoration(self), !waitsForLoginItem(self),
      !waitsForSpotlight(self),
      waits.allSatisfy({ info[$0] == nil })
    {
      startIfNeeded()
    }
  }
  func applicationDidFinishLaunching(_ notification: Notification) {
    captureLoginItemLaunch(self)
    finishWindowLaunch()
  }

  @MainActor func finishWindowLaunch() {
    guard !waitsForFinder(self) else { return }
    finishMacRestoration(self)
    startIfNeeded()
  }

  @MainActor private func startHost() {
    started = true
    refuseMacFlags()
    installSigtermHandler()
    guard launchParts.start() else { refuseLaunch() }
    if macAutomatic && !ExactWindow.headless { watchMacActivation() }
    if !macAccessory || macAutomatic {
      installStandardMenuBar()
      installMacDocumentCommands()
    }
    if !macosUsesOrigin {
      guard let bundledPlan else {
        refuseLaunch("exact-macos: cannot read Resources/plan.bin. Rebuild the app.\n")
      }
      planData = Data(referencing: bundledPlan)
    }
    planData = loadMacLaunchPlan(self, embedded: planData)
    if macosHasSharedApp && !macosUsesOrigin {
      guard let handle = createMacExactApp(planData) else {
        refuseLaunch("exact-macos: cannot open Resources/plan.bin. Rebuild the app.\n")
      }
      self.appHandle = handle
    }
  }

  enum MacPresentation { case show, restore, auxiliariesOnly }

  @MainActor var defaultStartURL: String {
    let raw = Bundle.main.object(forInfoDictionaryKey: "ExactStartURL") as? String ?? "/"
    return macLaunchLocation(self, raw)
  }

  @MainActor func startIfNeeded(
    at incoming: String? = nil, presentation: MacPresentation = .show,
    prepare: (ExactWindow, SessionView) -> Void = { _, _ in }
  ) {
    if started {
      guard presentation == .restore && sessionView == nil else { return }
    } else {
      startHost()
    }
    guard presentation != .auxiliariesOnly else { return }
    let startURL = incoming ?? defaultStartURL
    func makeView() -> SessionView {
      SessionView(
        planData: planData, startURL: startURL, frame: ExactWindow.openingRect,
        appHandle: appHandle, sessionId: 1, isPrimary: true, rooted: false)
    }
    // The store can open while AppKit builds the window. The engine needs
    // the attached view's backing scale and safe area before it can open.
    let earlyView = macOpensStore ? makeView() : nil
    if let earlyView, !startMacCalls(earlyView, planData) { refuseLaunch(view: earlyView) }
    let win =
      restoredMacPrimary(self, incoming)
      ?? ExactWindow(
        title: macAppName, contentRect: ExactWindow.openingRect,
        style: [.titled, .closable, .miniaturizable, .resizable], named: true)
    let view = earlyView ?? makeView()
    enableMacRestoration(win, primary: true)
    prepare(win, view)
    mountMacSession(view, in: win)
    (self.window, self.sessionView) = (win, view)
    registerAppWindow(self, win, sessionId: 1)
    installMacWorkspace(win, view)
    view.bootIfNeeded()
    // Without an early store, boot creates the services that attach here.
    attachMacServices(win, view)
    if !macosHasMultiWindow { planData = Data() }
    // Ordering even a background window can clamp its size to the screen.
    win.layoutIfNeeded()
    if presentation == .show && !ExactWindow.headless && !macAccessory && !keptWindow.active {
      win.displayIfNeeded()
      win.makeKeyAndOrderFront(nil)
      NSApp.activate(ignoringOtherApps: true)
      CATransaction.flush()
    }
  }

  /// `NSApp.terminate` would report success.
  @MainActor func refuseLaunch(_ reason: String = "", view: SessionView? = nil) -> Never {
    view?.teardownForTermination()
    launchParts.stop()
    macDeliveryRefused()
    fputs(reason, stderr)
    exit(EXIT_FAILURE)
  }

  @MainActor func showPrimaryWindow() {
    if let window { showMacWindow(window) }
  }

  func releasePrimaryWindow(_ closed: NSWindow) {
    guard window === closed else { return }
    sessionView = nil
    window = nil
  }

  func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    !keptWindow.active && !waitsForFinder(self)
  }

  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    let review = reviewMacQuit { approved in
      self.replyToQuit(approved ? self.finishQuit() : .terminateCancel)
    }
    return macQuitReply(self, review == .terminateNow ? finishQuit() : review)
  }

  @MainActor func replyToQuit(_ reply: NSApplication.TerminateReply) {
    if reply != .terminateLater {
      NSApp.reply(toApplicationShouldTerminate: macQuitReply(self, reply) == .terminateNow)
    }
  }

  @MainActor private func finishQuit() -> NSApplication.TerminateReply {
    for sheet in window?.sheets ?? [] { window?.endSheet(sheet) }
    if saveMacWindows(self) { return .terminateLater }
    return completeQuit()
  }

  @MainActor func completeQuit() -> NSApplication.TerminateReply {
    let delay = launchParts.quitDelay
    guard delay > 0 else { return reviewMacServicesQuit(sessionView) }
    // A quit from the main queue can hold that queue while AppKit runs its modal loop.
    let timer = Timer(timeInterval: delay, repeats: false) { _ in
      MainActor.assumeIsolated { NSApp.reply(toApplicationShouldTerminate: true) }
    }
    for mode in [RunLoop.Mode.common, .modalPanel] { RunLoop.main.add(timer, forMode: mode) }
    return .terminateLater
  }

  func applicationWillTerminate(_ notification: Notification) {
    // `NSApp.terminate(nil)` exits without running `SessionView.deinit`; stop background hosts
    // and unlink `--exact-control-socket` explicitly here (`Wave 5d Bug #2`).
    let relaunch = macRelaunchAfterQuit(self)
    sessionView?.teardownForTermination()
    closeAuxiliarySessions(self)
    // A closing window can leave the registry before its queued teardown runs.
    while let (_, view) = retiringSessions.popFirst() { view.teardownForTermination() }
    closeMacUpdates(self)
    if let app = appHandle {
      destroyMacExactApp(app)
      appHandle = nil
    }
    launchParts.stop()
    finishMacStreams()
    relaunch?()
  }

  /// Intercept `SIGTERM` cleanly via `DispatchSource` so teardown finishes instead of leaving
  /// half-closed sessions or sockets (`Exact2 Trap 34`).
  private func installSigtermHandler() {
    signal(SIGTERM, SIG_IGN)
    sigtermSource = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
    sigtermSource?.setEventHandler { NSApp.terminate(nil) }
    sigtermSource?.resume()
  }

  @MainActor private func installStandardMenuBar() {
    let mainMenu = AppMenuBar()
    func section(_ name: String) -> NSMenu {
      let item = macMenuSection(name, title: macMenuTitle(name))
      mainMenu.addItem(item)
      return item.submenu!
    }
    func add(_ menu: NSMenu, _ entries: [(String, Selector, String)]) {
      for (t, a, k) in entries {
        menu.addItem(withTitle: macMenuTitle(t), action: a, keyEquivalent: k)
      }
    }
    let appMenu = section("")
    add(
      appMenu,
      [
        (macAppMenuTitle("Hide"), #selector(NSApplication.hide(_:)), "h"),
        ("Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h"),
        ("Show All", #selector(NSApplication.unhideAllApplications(_:)), ""),
      ])
    appMenu.items[1].keyEquivalentModifierMask = [.command, .option]
    addMacServices(to: appMenu)
    appMenu.addItem(.separator())
    add(appMenu, [(macAppMenuTitle("Quit"), #selector(NSApplication.terminate(_:)), "q")])
    let editMenu = section("Edit")
    add(editMenu, [("Undo", Selector(("undo:")), "z"), ("Redo", Selector(("redo:")), "Z")])
    editMenu.addItem(.separator())
    add(
      editMenu,
      [
        ("Cut", #selector(NSText.cut(_:)), "x"), ("Copy", #selector(NSText.copy(_:)), "c"),
      ])
    let paste = editMenu.addItem(
      withTitle: macMenuTitle("Paste"), action: #selector(NSText.paste(_:)), keyEquivalent: "v")
    bindMacServicePaste(paste, self)
    addMacPlainPaste(to: editMenu)
    addMacListDelete(to: editMenu)
    add(editMenu, [("Select All", #selector(NSText.selectAll(_:)), "a")])
    let windowMenu = section("Window")
    add(
      windowMenu,
      [
        ("Close", #selector(NSWindow.performClose(_:)), "w"),
        ("Minimize", #selector(NSWindow.performMiniaturize(_:)), "m"),
      ])
    addMacCollectionBack(to: windowMenu)
    addMacWindowZoom(to: windowMenu)
    addMacSidebarCommand(to: mainMenu as NSMenu)
    (NSApp.mainMenu, NSApp.windowsMenu) = (mainMenu, windowMenu)
  }
}

// An app whose tabs can be a sidebar links the concrete overloads.
@MainActor func placeMacPage<T: SessionView>(_ window: ExactWindow, _ page: T) {
  window.contentView = page
}
@inline(__always) private func addMacCollectionBack<T>(to _: T) {}
@inline(__always) private func addMacSidebarCommand<T>(to _: T) {}
@inline(__always) private func addMacWindowZoom<T>(to _: T) {}

@MainActor func showMacDocument(_ document: NSDocument) {
  document.showWindows()
  if macAutomatic { (NSApp.delegate as? ExactMacAppDelegate)?.updateMacActivation() }
}

@MainActor func showMacWindow(_ window: ExactWindow) {
  clearMacReopen(window)
  guard !ExactWindow.headless else { return }
  if window.isMiniaturized { window.deminiaturize(nil) }
  window.makeKeyAndOrderFront(nil)
  activateMacWindows()
}

@MainActor func activateMacWindows() {
  if macAutomatic { (NSApp.delegate as? ExactMacAppDelegate)?.updateMacActivation() }
  if #available(macOS 14, *) { NSApp.activate() } else { NSApp.activate(ignoringOtherApps: true) }
}

@inline(__always) private func waitsForFinder(_: some NSObject) -> Bool { false }
@inline(__always) private func waitsForLoginItem(_: some NSObject) -> Bool { false }
@inline(__always) private func captureLoginItemLaunch(_: some NSObject) {}

@inline(__always) private func waitsForSpotlight(_: some NSObject) -> Bool { false }

@inline(__always) private func macLaunchLocation<T: NSObject>(_ app: T, _ raw: String) -> String {
  raw
}

extension ExactMacAppDelegate {
  func replacePrimarySession(_ view: SessionView) { sessionView = view }
}

@inline(__always) private func mountPreview(_: NSWindow, _: some NSView) -> Bool { false }

@MainActor func mountMacSession(_ view: SessionView, in win: ExactWindow) {
  view.autoresizingMask = [.width, .height]
  if let explicitAppearance = win.appearance { view.appearance = explicitAppearance }
  if !mountPreview(win, view) { placeMacPage(win, view) }
  (win.sessionView, win.initialFirstResponder) = (view, view)
}
