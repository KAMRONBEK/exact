// An inherited AppKit appearance lets this process change the source without
// changing the user's settings. The session window keeps its own override.
private let NSApp = NSView()
private let macLaunchAppearance: NSAppearance? = nil
private let readsWindowContent = false
private let readsScreen = false
private let readsOrientation = true
private let readsNativeChain = false
private let readsFullscreen = false
private let readsScreenReader = true
private let readsColorScheme = true
extension WindowSource { func followDisplay() {} }
@MainActor private var readers: [Bool] = []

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

@MainActor func reportWindowInsets(
  _ raw: UnsafeMutableRawPointer, _ width: Float, _ height: Float, _ font: Float,
  _ insets: ExactSafeAreaInsets, _ hasContent: Bool, _ content: ExactSafeAreaInsets,
  _ hasScreen: Bool, _ screen: ExactSafeAreaInsets, _ frames: UnsafePointer<ExactWindowFrames>?,
  _ hasScheme: Bool, _ dark: Bool, _ hasReader: Bool, _ reader: Bool,
  _ fullscreen: Bool, _ display: UInt32
) -> Int32 {
  let view = Unmanaged<SessionView>.fromOpaque(raw).takeUnretainedValue()
  if let monitor = view.window?.screen ?? NSScreen.main {
    let id =
      monitor.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as! CGDirectDisplayID
    var expected = displayOrientation(monitor.frame.size, CGDisplayRotation(id))
    if #available(macOS 26, *) { expected |= 1 << 28 }
    precondition(display == expected)
  }
  precondition(!hasScreen, "orientation alone must leave the screen insets absent")
  if hasScheme { view.schemes.append(dark) }
  precondition(hasReader, "the reader is known in the first report")
  readers.append(reader)
  return exact_session_resize_with_insets(raw, width, height, font, insets)
}

@MainActor private func attachRangeReader(_: SessionView, _: UnsafeMutableRawPointer) {}
@MainActor private func attachNativeDestination(_: SessionView, _: UnsafeMutableRawPointer) {}
@MainActor private func enableAppListPlacement(_: SessionView, _: UnsafeMutableRawPointer) {}
@MainActor private func prepareMacDevelopment(_: SessionView, _: UnsafeMutableRawPointer) {}

extension SessionView {
  func installAppInputs(_: UnsafeMutableRawPointer) -> Bool { fatalError("ordinary session") }
  func sessionError() -> String { fatalError("ordinary session") }

  func resizeViewport(_ session: UnsafeMutableRawPointer) {
    _ = viewport.resize(self, session)
  }
}

MainActor.assumeIsolated {
  _ = NSApplication.shared
  let wide = CGSize(width: 1920, height: 1080)
  let tall = CGSize(width: 1080, height: 1920)
  // Screen Orientation §2.2. The frame is the shape after rotation.
  let types = [
    "portrait-primary", "portrait-secondary", "landscape-primary", "landscape-secondary",
  ]
  for (size, primary, secondary) in [
    (wide, "landscape-primary", "landscape-secondary"),
    (tall, "portrait-primary", "portrait-secondary"),
  ] {
    for (turn, expected) in [primary, primary, secondary, secondary].enumerated() {
      let bits = Int(displayOrientation(size, Double(turn * 90)) >> 21)
      precondition(types[bits & 3] == expected && bits >> 2 == turn)
    }
  }
  let system = NSView()
  system.addSubview(NSApp)
  let light = NSAppearance(named: .aqua)!
  let dark = NSAppearance(named: .darkAqua)!
  system.appearance = dark
  let frame = NSMakeRect(0, 0, 400, 300)
  let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: true)
  let host = SessionView(frame: frame)
  window.contentView = host
  window.appearance = light
  host.appearance = light
  func acceptRetry() {
    host.result = 1
    let attempts = host.schemes.count
    let deadline = Date().addingTimeInterval(5)
    while !host.needsLayout && host.schemes.count == attempts {
      precondition(Date() < deadline, "missing retry after queue full")
      RunLoop.main.run(mode: .default, before: deadline)
    }
    host.layoutSubtreeIfNeeded()
  }
  host.result = -2
  host.mountPreparedOriginSession(host.raw)
  precondition(host.samples.count == 1 && host.openings == 0, "collection opened before sample")
  host.ready = true
  precondition(host.schemes == [true] && host.openings == 0, "missing system dark before open")
  acceptRetry()
  precondition(host.schemes == [true, true] && host.openings == 1)
  for name in [
    NSWindow.didChangeScreenNotification, NSApplication.didChangeScreenParametersNotification,
  ] {
    precondition(!host.needsLayout)
    NotificationCenter.default.post(name: name, object: window)
    precondition(host.needsLayout)
    host.layoutSubtreeIfNeeded()
    precondition(host.schemes.count == 2)
  }
  host.schemes.removeAll()
  NSApp.appearance = light
  host.additionalSafeAreaInsets = NSEdgeInsets(top: 8, left: 0, bottom: 0, right: 0)
  host.layoutSubtreeIfNeeded()
  precondition(host.schemes == [true])
  system.appearance = light
  NSApp.appearance = nil
  host.layoutSubtreeIfNeeded()
  precondition(host.schemes == [true, false])
  host.result = -2
  system.appearance = dark
  host.layoutSubtreeIfNeeded()
  precondition(host.schemes == [true, false, true])
  acceptRetry()
  precondition(host.schemes == [true, false, true, true])
  host.needsLayout = true
  host.layoutSubtreeIfNeeded()
  precondition(host.schemes.count == 4 && host.samples.last?.top == 8)
  precondition(host.bounds.size == frame.size)
  precondition(Set(readers) == [NSWorkspace.shared.isVoiceOverEnabled])
  host.viewport.stop()
  system.appearance = light
  precondition(!host.needsLayout)
}
