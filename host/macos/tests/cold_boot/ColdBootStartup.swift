import AppKit
import Foundation

func macSystemTextWeight(_ font: CTFont, _ weight: UInt32) -> CTFont {
  precondition(!ExactWindow.headless, "background launch prepared menu fonts")
  return font
}

let macScrollerFlags: [String] = []
let macAccessory = false
let macAutomatic = false
extension ExactMacAppDelegate {
  func watchMacActivation() { fatalError() }
  func updateMacActivation() { fatalError() }
}
let macosCanHideButtons = true
let macosHasHiddenTitle = true
let macosHasWindowBackground = true
let macosUsesOrigin = false
let macosHasMultiWindow = CommandLine.arguments.contains("--fail-app")
let macosHasSharedApp = macosHasMultiWindow
let macOpensStore = false
let readsWindowContent = false
let readsScreen = false
let readsOrientation = false
let readsNativeChain = false
let readsFullscreen = false
let readsScreenReader = false
let readsColorScheme = true
extension WindowSource { func followDisplay() {} }

private enum FirstLaunch: ExactLaunchDefaults, ExactQuitDelay {
  static func registrationDefaults() -> [String: Any] {
    precondition(NSApp == nil)
    return ["ExactLaunchProbe": 5]
  }

  static func quitDelay() -> TimeInterval {
    let args = ProcessInfo.processInfo.arguments
    precondition(!args.contains("--cancel-quit"))
    guard args.contains("--pending-save") else { return 0 }
    let save = Timer(timeInterval: 0, repeats: false) { _ in print("saved") }
    RunLoop.main.add(save, forMode: .modalPanel)
    return 0.05
  }

  static func launch() throws -> () -> Void {
    precondition(UserDefaults.standard.integer(forKey: "ExactLaunchProbe") == 7)
    print("launch1.start")
    return { print("launch1.stop") }
  }
}

private enum SecondLaunch: ExactLaunchDefaults {
  static func registrationDefaults() -> [String: Any] {
    precondition(NSApp == nil && UserDefaults.standard.integer(forKey: "ExactLaunchProbe") == 5)
    return ["ExactLaunchProbe": 7]
  }

  static func launch() throws -> () -> Void {
    print("launch2.start")
    if ProcessInfo.processInfo.arguments.contains("--fail-launch2") {
      throw CocoaError(.userCancelled)
    }
    return { print("launch2.stop") }
  }
}

let macLaunchParts: [ExactLaunchPart.Type] = [FirstLaunch.self, SecondLaunch.self]

struct ExactSafeAreaInsets: Equatable {
  let top, right, bottom, left: Float
}
struct ExactWindowRect {
  let x, y, width, height: Float
}
let readsAuxiliary = false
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
struct MacKeptWindow { var active: Bool { false } }

final class ExactWindow: NSWindow {
  weak var sessionView: SessionView?
  let restored: NSRect? = nil
}

@MainActor func openingViewportCover(_ raw: UnsafeMutableRawPointer) -> Bool { false }
@MainActor func exact_session_viewport_cover(_ raw: UnsafeMutableRawPointer) -> Bool { false }
@MainActor func refreshNavigationInsets(_ view: SessionView) {}
@MainActor func installMacDocumentCommands() { print("menu") }
typealias AppMenuBar = NSMenu
func macMenuTitle(_ name: String) -> String { name }
func macAppMenuTitle(_ verb: String) -> String { verb }
@MainActor func addMacPlainPaste(to menu: NSMenu) {}
@MainActor func reviewMacQuit(_ completion: @escaping @MainActor (Bool) -> Void)
  -> NSApplication.TerminateReply
{
  let args = ProcessInfo.processInfo.arguments
  let cancel = args.contains("--cancel-quit")
  guard cancel || args.contains("--review-quit") else { return .terminateNow }
  let review = Timer(timeInterval: 0, repeats: false) { _ in
    if !cancel { print("approved") }
    MainActor.assumeIsolated { completion(!cancel) }
  }
  RunLoop.main.add(review, forMode: .modalPanel)
  return .terminateLater
}
@MainActor func clearMacReopen(_ window: ExactWindow) {}
@MainActor func registerAppWindow(
  _ app: ExactMacAppDelegate, _ win: ExactWindow, sessionId: UInt64 = 1
) {}
@MainActor func attachMacServices(_ window: ExactWindow, _ view: SessionView) {}

@MainActor func macDeliveryRefused() {
  print("delivery.refused")
}

func loadBundledPlan(_ data: NSData) -> NSData? {
  print("plan.read")
  return data
}

@MainActor func loadMacLaunchPlan(_ app: ExactMacAppDelegate, embedded: Data) -> Data {
  print("plan.load")
  return embedded
}

@MainActor func reportWindowInsets(
  _ raw: UnsafeMutableRawPointer, _ width: Float, _ height: Float, _ font: Float,
  _ insets: ExactSafeAreaInsets, _ hasContent: Bool, _ content: ExactSafeAreaInsets,
  _ hasScreen: Bool, _ screen: ExactSafeAreaInsets, _ frames: UnsafePointer<ExactWindowFrames>?,
  _ hasScheme: Bool, _ dark: Bool, _ hasReader: Bool, _ reader: Bool,
  _ fullscreen: Bool, _ display: UInt32
) -> Int32 {
  precondition(hasScheme)
  let view = Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue()
  view.schemes.append(dark)
  return 1
}

final class SessionView: NSView {
  let firstFrameTime: Double? = nil
  let viewport = AppViewport()
  let pageZoom = MacPageZoom()
  func updateWindowTextScale() {}
  var routeOwners: SessionView { self }
  func fitChanged() {}
  private var booted = false
  var schemes: [Bool] = []

  init(
    planData: Data, startURL: String, frame: NSRect, appHandle: UnsafeMutableRawPointer?,
    sessionId: UInt64, isPrimary: Bool, rooted: Bool
  ) {
    super.init(frame: frame)
  }

  required init?(coder: NSCoder) { fatalError() }

  private var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }

  func bootIfNeeded() {
    guard !booted else { return }
    booted = true
    viewport.start(self, raw)
    _ = viewport.resize(self, raw)
  }

  override func layout() {
    super.layout()
    if booted { _ = viewport.resize(self, raw) }
  }

  func finishBoot(_ session: UnsafeMutableRawPointer) {
    precondition(session == raw)
    print("open")
    let args = ProcessInfo.processInfo.arguments
    let systemDark = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    let dark = args.contains("dark") || (!args.contains("light") && systemDark)
    precondition(schemes == [dark], "pre-open schemes \(schemes), expected [\(dark)]")
    DispatchQueue.main.async {
      guard let win = self.window else { fatalError("missing window") }
      win.layoutIfNeeded()
      precondition(
        win.contentLayoutRect.size == ExactWindow.openingRect.size, "\(win.contentLayoutRect)")
      precondition(self.schemes == [dark], "redundant reports \(self.schemes)")
      self.checkAppearance(win, dark)
      for next in [!dark, dark] {
        win.appearance = NSAppearance(named: next ? .darkAqua : .aqua)
        self.appearance = win.appearance
        self.checkAppearance(win, next)
      }
      alarm(10)
      NSApp.terminate(nil)
      precondition(args.contains("--cancel-quit") && self.window === win)
      print("cancelled")
      exit(EXIT_SUCCESS)
    }
  }

  private func checkAppearance(_ win: NSWindow, _ dark: Bool) {
    precondition(
      effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == (dark ? .darkAqua : .aqua))
    win.effectiveAppearance.performAsCurrentDrawingAppearance {
      guard let rgb = win.backgroundColor.usingColorSpace(.sRGB) else { fatalError("missing RGB") }
      let args = ProcessInfo.processInfo.arguments
      if args.contains("--custom-window") {
        precondition(win.titleVisibility == .hidden && win.titlebarAppearsTransparent)
        precondition(win.toolbar?.items.isEmpty == true)
        precondition(win.toolbarStyle == (args.contains("--compact") ? .unifiedCompact : .unified))
        let bytes = [rgb.redComponent, rgb.greenComponent, rgb.blueComponent, rgb.alphaComponent]
          .map { Int(($0 * 255).rounded()) }
        precondition(bytes == (dark ? [15, 23, 42, 255] : [248, 250, 252, 255]))
        return
      }
      precondition(win.titleVisibility == .visible && win.toolbar == nil)
      precondition(win.backgroundColor == .windowBackgroundColor)
      let lum = (rgb.redComponent + rgb.greenComponent + rgb.blueComponent) / 3.0
      precondition(dark ? (0..<0.35).contains(lum) : lum > 0.75, "background \(lum), dark=\(dark)")
    }
  }

  func teardownForTermination() {
    viewport.stop()
    print("close")
  }
}
