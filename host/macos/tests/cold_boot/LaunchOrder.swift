import AppKit
import CoreSpotlight
import CoreText
import Foundation

private let menuGlyphs = DispatchSemaphore(value: 0)

func CTFontDrawGlyphs(
  _ font: CTFont, _ glyph: UnsafePointer<CGGlyph>, _ origin: UnsafePointer<CGPoint>,
  _ count: Int, _ context: CGContext
) {
  precondition(!Thread.isMainThread && count == 1 && glyph.pointee != 0)
  CoreText.CTFontDrawGlyphs(font, glyph, origin, count, context)
  let weights = Thread.current.threadDictionary
  let weight = (CTFontCopyTraits(font) as NSDictionary)[kCTFontWeightTrait] as! NSNumber
  var drawn = weights["drawn"] as? Set<NSNumber> ?? []
  drawn.insert(weight)
  weights["drawn"] = drawn
  if drawn.count == 3 { menuGlyphs.signal() }
}

// Exercises the launch order in `App.swift`.
let macScrollerFlags: [String] = []
let macAccessory = false
let macAutomatic = false
extension ExactMacAppDelegate {
  func watchMacActivation() { fatalError() }
  func updateMacActivation() { fatalError() }
}
let macosCanHideButtons = true
let macosHasHiddenTitle = false
let macosHasWindowBackground = false
let macosUsesOrigin = false
let macosHasSharedApp = false
let macosIsUniform = false
let macosHasMultiWindow = false
let macOpensStore = false
let readsWindowContent = false
let readsScreen = false
let readsOrientation = false
let readsNativeChain = false
let readsFullscreen = false
let readsScreenReader = false
let readsColorScheme = true
extension WindowSource { func followDisplay() {} }
let readsAuxiliary = false
let macosHasScroll = false
let macosHasTypography = false
let macosHasMiddleEllipsis = false
let macosHasInlinePills = false

private enum FirstSave: ExactQuitDelay {
  static func launch() -> () -> Void { {} }
  static func quitDelay() -> TimeInterval { Double(CommandLine.arguments[2])! }
}

private enum SecondSave: ExactQuitDelay {
  static func launch() -> () -> Void { {} }
  static func quitDelay() -> TimeInterval { Double(CommandLine.arguments[3])! }
}

let macLaunchParts: [ExactLaunchPart.Type] =
  CommandLine.arguments.contains("--delays") ? [FirstSave.self, SecondSave.self] : []

struct ExactSafeAreaInsets: Equatable { let top, right, bottom, left: Float }
struct ExactWindowRect { let x, y, width, height: Float }
struct ExactWindowFrames {
  let session, content, display: ExactWindowRect
  let content_safe: ExactSafeAreaInsets
  let page_zoom: Double
  let auxiliary: (ExactWindowRect, ExactWindowRect)
  let reads_auxiliary: Bool
}
struct Revision {
  var header = Header()
  struct Header { var whole = 0 }
  var viewports: [Int] = []
  var removals: [Removal] = []
  struct Removal { var table = 0 }
}
enum SceneTable: Int { case viewportfit }
struct MacKeptWindow {
  let center = UNUserNotificationCenter()
  var active: Bool { false }
  var window: ExactWindow? { nil }
}

struct ExactSceneMetrics: Equatable {
  var width: Float = 0, height: Float = 0, baseline: Float = 0
}
struct ExactSceneTextStyle {
  var size: Float = 13, weight: UInt32 = 400, slant: UInt32 = 0, numeric: UInt32 = 0
  var family: UInt32 = 0, spacing: Float = 0, line_height: Float = 0, line_height_set: UInt32 = 0
}
struct ExactSceneMeasureRun {
  var style = ExactSceneTextStyle()
  var text_offset: UInt32 = 0, text_count: UInt32 = 0
}
typealias ExactSceneResolvedStyle = ExactSceneTextStyle
struct ExactSceneMeasureParagraph {
  var strut = ExactSceneTextStyle()
  var whitespace: UInt32 = 0, clamp: UInt32 = 0, box_trim: UInt32 = 0, wrap: UInt32 = 0,
    field: UInt32 = 0
}
struct MacSmoothing: Hashable { func apply(to _: CGContext?) {} }
struct TextLineInk: Hashable {
  init() {}
  init<T>(_: T, _: UInt32) {}
  func mark(_: inout [NSAttributedString.Key: Any], dark: Bool) {}
}
struct TextLanguage: Hashable {}
struct MacInlineRuns: Hashable {
  static let enabled = false
  var joined: String? { nil }
  var hasPills: Bool { false }
  func attributed(_ style: NSParagraphStyle, _ fallback: Any, _ dark: Bool) -> NSAttributedString? {
    nil
  }
}
extension SceneTextView {
  func drawPills(
    _: MacLabel, _: NSAttributedString, _: [CTLine], _: [CGPoint], shortened: Bool, height: CGFloat,
    dark: Bool, in: CGContext
  ) {}
}
struct MacInlineToolTips {
  func textChanged(_ view: SceneTextView) {}
  func sync(_ view: SceneTextView) {}
}
struct MacInlineHits {
  func link(in view: SceneTextView, at point: NSPoint) -> SceneLinkTextView? { nil }
}
struct MacBorderLayers {
  func layout(_ view: NSView) {}
}
func macShadowBackground(_ view: NSView) -> CALayer? { nil }
struct MacBackground {
  func reset() {}
  func painted(_ layer: CALayer?) {}
}
struct ExactScenePaint { var background_light: UInt32 = 0, background_dark: UInt32 = 0 }
struct MacPaintedSelection {}
extension SceneTextView {
  var paintsSelection: Bool { false }
  func withdrawSelection() {}
  func takesSelection(_: NSPoint) -> Bool { false }
  func fillSelection(in _: CGContext) {}
}
@MainActor enum MacParagraph {
  static func reader(_ view: SceneTextView) -> NSTextView? { nil }
  static func display(_ reader: NSTextView, _ text: NSAttributedString) {}
}
func appContextTextHit(_ text: SceneTextView, _ point: NSPoint) -> Bool { false }
protocol MacBorderSurface: NSView {}
extension MacBorderSurface {
  func applySurfacePaint(_ paint: ExactScenePaint?, dark: Bool, clampRadius: Bool = false) {}
}
protocol MacAccessibilityLeaf: NSView {}
class SceneIdentifiedView: NSView {
  var axIdentifier = ""
  var acceptsWheel = false
  func padHit(_ point: NSPoint) -> NSView? { nil }
}
typealias MacLinkControl = SceneControlView
class SceneControlView: NSView {
  init(nodeId: UInt32, frame: NSRect = .zero) { super.init(frame: frame) }
  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError() }
  func resetForRecycle(newId: UInt32) {}
}
class MacTextBox: SceneBitmapView {
  var trimInk: CALayer? { nil }
  static func endsAtBaseline(_ p: ExactSceneMeasureParagraph) -> Bool { false }
  static func trim(
    _ m: inout ExactSceneMetrics, _ f: CTFrame, _ h: CGFloat, _ lh: CGFloat?, _ c: Int
  ) {}
  func sizeTrimInk(_ lines: [CTLine], _ limit: Int, pills: Bool) {}
}
func macTextDecoration(_ decoration: UInt32) -> [NSAttributedString.Key: Any] { [:] }
func macPaintMatches(_ a: ExactScenePaint, _ b: ExactScenePaint) -> Bool { true }
func packedNSColor(_ rgba: UInt32) -> NSColor { .labelColor }
func packedCGColor(_ rgba: UInt32) -> CGColor { NSColor.labelColor.cgColor }
func deferMacScrollText(_ view: SceneTextView) -> Bool { false }
func appRowImage(
  _ view: SceneTextView, _ label: MacLabel, _ ink: CGColor, _ scale: CGFloat,
  _ space: CGColorSpace, _ draw: () -> CGImage?, centered: Bool
) -> CGImage? { draw() }
func macWhitespaceIsNowrap(_ w: UInt32) -> Bool { false }
func macWhitespaceWraps(_ w: UInt32) -> Bool { true }
func macWhitespaceIsPre(_ w: UInt32) -> Bool { false }
func macWhitespaceIsPreLine(_ w: UInt32) -> Bool { false }
func resolveMacCustomFont(
  _ host: SessionView?, _ family: UInt32, _ size: CGFloat, _ weight: UInt32, _ slant: UInt32,
  _ numeric: UInt32
) -> NSFont? { nil }
func macWindowRGBSpace(_ window: NSWindow?) -> CGColorSpace { CGColorSpaceCreateDeviceRGB() }
func macBitmapContext(_ width: Int, _ height: Int, _ scale: CGFloat, _ space: CGColorSpace)
  -> CGContext?
{ nil }

@MainActor var lifecycleEvents: [String] = []

@MainActor func waitsForLoginItem(_: ExactMacAppDelegate) -> Bool {
  CommandLine.arguments.contains("--login-item")
}

@MainActor func captureLoginItemLaunch(_ app: ExactMacAppDelegate) {
  if waitsForLoginItem(app) { lifecycleEvents.append("login") }
}

@MainActor func openingViewportCover(_ raw: UnsafeMutableRawPointer) -> Bool { false }
@MainActor func exact_session_viewport_cover(_ raw: UnsafeMutableRawPointer) -> Bool { false }
@MainActor func refreshNavigationInsets(_ view: SessionView) {}
@MainActor func installMacDocumentCommands() {}
typealias AppMenuBar = NSMenu
func macMenuTitle(_ name: String) -> String { name }
func macAppMenuTitle(_ verb: String) -> String { verb }
@MainActor func addMacPlainPaste(to menu: NSMenu) {
  let paste = menu.addItem(
    withTitle: "Paste and Match Style", action: #selector(NSTextView.pasteAsPlainText(_:)),
    keyEquivalent: "V")
  paste.keyEquivalentModifierMask = [.command, .option]
}
@MainActor func reviewMacQuit(_ completion: @escaping @MainActor (Bool) -> Void)
  -> NSApplication.TerminateReply
{ .terminateNow }
@MainActor func clearMacReopen(_ window: ExactWindow) {}
@MainActor func registerAppWindow(
  _ app: ExactMacAppDelegate, _ win: ExactWindow, sessionId: UInt64 = 1
) {}
@MainActor func attachMacServices(_ window: ExactWindow, _ view: SessionView) {
  lifecycleEvents.append("attach")
}
@MainActor func macDeliveryRefused() {}
func loadBundledPlan(_ data: NSData) -> NSData? { data }
@MainActor func loadMacLaunchPlan(_ app: ExactMacAppDelegate, embedded: Data) -> Data { embedded }
@MainActor func reportWindowInsets(
  _ raw: UnsafeMutableRawPointer, _ width: Float, _ height: Float, _ font: Float,
  _ insets: ExactSafeAreaInsets, _ hasContent: Bool, _ content: ExactSafeAreaInsets,
  _ hasScreen: Bool, _ screen: ExactSafeAreaInsets, _ frames: UnsafePointer<ExactWindowFrames>?,
  _ hasScheme: Bool, _ dark: Bool, _ hasReader: Bool, _ reader: Bool,
  _ fullscreen: Bool, _ display: UInt32
) -> Int32 { 1 }

final class ExactWindow: NSWindow {
  weak var sessionView: SessionView?
  let restored: NSRect? = nil

  override func layoutIfNeeded() {
    lifecycleEvents.append("layout")
    super.layoutIfNeeded()
  }

  override func displayIfNeeded() {
    lifecycleEvents.append("draw")
    super.displayIfNeeded()
  }

  override var isMiniaturized: Bool {
    lifecycleEvents.first == "minimize" && !lifecycleEvents.contains("restore")
  }
  override func deminiaturize(_ sender: Any?) { lifecycleEvents.append("restore") }

  override func makeKeyAndOrderFront(_ sender: Any?) {
    lifecycleEvents.append("show")
    // Stay offscreen in tests; do not activate or flash on screen.
  }
}

final class SessionView: NSView {
  let firstFrameTime: Double? = nil
  let viewport = AppViewport()
  let pageZoom = MacPageZoom()
  func updateWindowTextScale() {}
  var routeOwners: SessionView { self }
  func fitChanged() {}
  private var booted = false

  init(
    planData: Data, startURL: String, frame: NSRect, appHandle: UnsafeMutableRawPointer?,
    sessionId: UInt64, isPrimary: Bool, rooted: Bool
  ) {
    if CommandLine.arguments.contains("--reminder") {
      precondition(startURL == "/rooms/general", "unexpected first route \(startURL)")
    }
    if CommandLine.arguments.contains("--spotlight") { precondition(startURL == "/article/7") }
    // A rooted window starts with one tab.
    precondition(isPrimary && !rooted, "the first window has only the tab it opened at")
    super.init(frame: frame)
  }

  required init?(coder: NSCoder) { fatalError() }

  func bootIfNeeded() {
    guard !booted else { return }
    booted = true
    lifecycleEvents.append("start")
  }

  func finishBoot(_ session: UnsafeMutableRawPointer) {}
  func teardownForTermination() {}
}

@MainActor func appSpotlightRoute(_ id: String) -> String {
  lifecycleEvents.append(id)
  return id == "a:7/notes?x=%20#café" ? "/article/7" : "/"
}

@MainActor func openMacProtocol(_ app: ExactMacAppDelegate, _ route: String) {
  precondition(app.started)
  lifecycleEvents.append(route)
}

extension ExactMacAppDelegate {
  @MainActor func runLaunchChecks() {
    let args = ProcessInfo.processInfo.arguments
    if args.contains("--delays") {
      var parts = MacLaunchParts()
      precondition(parts.quitDelay == 0)
      precondition(parts.start())
      precondition(parts.quitDelay == Double(args[4])!)
      parts.stop()
      precondition(parts.quitDelay == 0)
      exit(0)
    }
    precondition(menuGlyphs.wait(timeout: .now() + 30) == .success, "missing menu glyph")
    let spotlight = args.contains("--spotlight")
    let login = args.contains("--login-item")
    let reminder = args.contains("--reminder")
    let waits = args.contains("--waits") || spotlight || login || reminder
    let saved = "a:7/notes?x=%20#café"
    func send(_ id: Any, type: String = CSSearchableItemActionType) -> Bool {
      let activity = NSUserActivity(activityType: type)
      activity.userInfo = [CSSearchableItemActivityIdentifier: id]
      let delegate: NSApplicationDelegate = self
      return delegate.application!(NSApp, continue: activity) { _ in fatalError() }
    }

    applicationWillFinishLaunching(
      Notification(name: NSApplication.willFinishLaunchingNotification))
    if waits {
      precondition(!started, "the session started before its opening event arrived")
      if reminder {
        let center = UNUserNotificationCenter.current()
        precondition(center.delegate === self)
        let deadline = Date().addingTimeInterval(5)
        let response = UNNotificationResponse()
        center.delegate!.userNotificationCenter(center, didReceive: response) {}
        while !started && Date() < deadline { RunLoop.main.run(mode: .default, before: deadline) }
        precondition(started)
      }
      if spotlight {
        precondition(!send(saved, type: "other") && !send(17))
        precondition(send(saved) && started)
        precondition(lifecycleEvents.filter { $0 == saved }.count == 1)
      }
      applicationDidFinishLaunching(
        Notification(name: NSApplication.didFinishLaunchingNotification))
    }
    if login { precondition(lifecycleEvents.first == "login") }
    precondition(started, "delegate did not start")
    // AppKit may lay out and draw the window again after it appears.
    let expected = ["start", "attach", "layout", "draw", "show"]
    let first = expected.compactMap { lifecycleEvents.firstIndex(of: $0) }
    precondition(
      first.count == expected.count && first == first.sorted(),
      "wrong launch order: \(lifecycleEvents)")
    if spotlight {
      lifecycleEvents = ["minimize"]
      precondition(send("deleted") && send(saved))
      precondition(
        lifecycleEvents == [
          "minimize", "deleted", "/", "restore", "show", saved, "/article/7", "show",
        ], "\(lifecycleEvents)")
    }
    exit(0)
  }
}

// The system creates notification responses. Stand in for the center and its one response.
final class UNNotificationResponse: NSObject {
  let exactReminderPath: String? = "/rooms/general"
}
protocol UNUserNotificationCenterDelegate: AnyObject {
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completion: @escaping @Sendable () -> Void)
}
final class UNUserNotificationCenter {
  @MainActor static func current() -> UNUserNotificationCenter {
    (NSApp.delegate as! ExactMacAppDelegate).keptWindow.center
  }
  weak var delegate: UNUserNotificationCenterDelegate?
}
