import AppKit

@MainActor final class MacWindowPage: NSObject {
  private weak var host: SessionView?
  // AppKit can report no visible pixels until it has presented the window. Without a visible
  // sample since then, that is not a cover.
  private var seen = false
  var sent = (focused: false, hidden: false, kept: false, restores: UInt16(0))

  func stop() {
    NotificationCenter.default.removeObserver(self)
    host = nil
    seen = false
  }

  func observe(_ host: SessionView) {
    stop()
    guard !host.retired, let window = host.window else { return }
    self.host = host
    let center = NotificationCenter.default
    for name in [NSApplication.didHideNotification, NSApplication.didUnhideNotification] {
      center.addObserver(self, selector: #selector(changed), name: name, object: NSApp)
    }
    for name in [
      NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification,
      NSWindow.didChangeOcclusionStateNotification,
      NSWindow.didEnterFullScreenNotification, NSWindow.didExitFullScreenNotification,
    ] {
      center.addObserver(self, selector: #selector(changed), name: name, object: window)
    }
    // The window has no visible pixels while it changes its Space, but a person still sees it.
    for name in [
      NSWindow.willEnterFullScreenNotification, NSWindow.willExitFullScreenNotification,
    ] {
      center.addObserver(self, selector: #selector(changesSpace), name: name, object: window)
    }
    publishWindowPage(host)
  }

  @objc private func changesSpace(_ note: Notification) { seen = false }

  @objc private func changed(_ note: Notification) {
    if let host { publishWindowPage(host) }
  }

  func sample(_ host: SessionView) -> (focused: Bool, hidden: Bool, kept: Bool, restores: UInt16) {
    let primary = host.isPrimaryWindow ? (NSApp.delegate as? ExactMacAppDelegate)?.keptWindow : nil
    let kept = primary?.active == true
    var hidden = NSApp.isHidden || kept
    if let window = host.window {
      let visible = window.occlusionState.contains(.visible)
      // A kept window comes back like a new one.
      seen = !kept && (seen || visible)
      hidden = hidden || window.isMiniaturized || (seen && window.isVisible && !visible)
    }
    return (host.isWindowKey && !hidden, hidden, kept, primary?.restores ?? 0)
  }
}
