extension ExactWindow {
  var overlayState: (floating: Bool, clickThrough: Bool, opacity: CGFloat) {
    (level == .floating, ignoresMouseEvents, alphaValue)
  }
}

// A fade occupies two adjacent words in one acknowledged batch.
struct MacWindowFade {
  private var duration: UInt32?

  @MainActor mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool {
    let ms = duration
    duration = kind == 130 ? arg : nil
    guard kind == 131 else { return kind == 130 }
    if let ms, !host.retired {
      applyMacWindowCommand(host, 7, arg, milliseconds: Float(bitPattern: ms))
    }
    return true
  }
}

// Wire kinds come from host_command_wire. A command addresses the session that
// issued it even if another window became key before the acknowledgement.
@MainActor func applyMacWindowCommand(
  _ host: SessionView, _ kind: UInt32, _ arg: UInt32, milliseconds: Float = 0
) {
  if kind == 99, closeEmbeddedRoute(host) { return }
  guard let window = host.window as? ExactWindow, window.sessionView === host else { return }
  switch kind {
  case 5:
    showMacWindow(window)
  case 6:
    if !hideMacWindowIfKept(window) {
      host.presentRefusal(
        macAccessory
          ? "hideWindow() requires a primary window with an enabled status item in accessory mode"
          : "hideWindow() requires a primary window with keepRunning or a status item")
    }
  case 7:
    let opacity = Float(bitPattern: arg)
    guard (0...1).contains(opacity) else {
      host.presentRefusal("setWindowOpacity() requires an opacity from 0 to 1")
      return
    }
    guard milliseconds >= 0, milliseconds.isFinite else {
      host.presentRefusal("setWindowOpacity() requires a nonnegative duration in milliseconds")
      return
    }
    // Use the same animator for an immediate change so it cancels an outstanding fade.
    NSAnimationContext.runAnimationGroup { context in
      context.duration =
        milliseconds > 0 && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        ? Double(milliseconds) / 1000 : 0
      window.animator().alphaValue = CGFloat(opacity)
    }
  case 116:
    window.level = arg == 1 ? .floating : .normal
  case 117:
    window.ignoresMouseEvents = arg == 1
  case 74, 75:
    applyMacPageZoom(host, kind, arg)
  case 8:
    guard window.styleMask.contains(.fullScreen) != (arg == 1) else { return }
    let fits =
      window.styleMask.contains(.resizable)
      && !window.collectionBehavior.contains(.fullScreenNone)
    if arg == 1, !fits || !window.isVisible || window.isMiniaturized {
      fputs("exact-macos: this window cannot enter full screen now\n", stderr)
      return
    }
    window.toggleFullScreen(nil)
  case 135:
    requestMacRelaunch(host)
  case 99:
    if answerMacClose(host, arg == 0) { return }
    // The app ends with its last window, so the windows of the same action open first.
    drainAppWindowIntents(host)
    // performClose does nothing under a sheet, which a dialog and a modal page can be, so ask the
    // delegate as the close button does. An edited document alone needs AppKit's own review.
    if window.windowController != nil, window.attachedSheet == nil || window.isDocumentEdited {
      window.performClose(nil)
    } else if window.delegate?.windowShouldClose?(window) != false {
      window.close()
    }
  default:
    break
  }
}
