import AppKit
import QuartzCore

/// The session's clock. It counts the time that the Mac sleeps; a timer's clock does not.
func macHostNowMs() -> Double {
  Double(clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)) / 1_000_000.0
}

private final class MacDisplayLinkTarget: NSObject {
  weak var owner: MacWakeHost?

  init(owner: MacWakeHost) {
    self.owner = owner
  }

  @objc func step(_ link: CADisplayLink) {
    owner?.handleDisplayLink(link)
  }
}

/// Session-owned monotonic deadline wake timer (`LLP 1172.005` E1, `LLP 1258.003` D3, `P12`).
final class MacWakeHost {
  private let framePaced: Bool
  private var timer: DispatchSourceTimer?
  private var displayLink: CADisplayLink?
  private lazy var displayLinkTarget = MacDisplayLinkTarget(owner: self)
  private weak var timerHost: SessionView?
  private weak var displayLinkHost: SessionView?
  private var occlusionObserver: NSObjectProtocol?
  private weak var observedWindow: NSWindow?
  private var armedAt: Double?
  private var armedVisible = false
  private var armedToken: OpaquePointer?
  /// The frame interval that the session's engine has. Zero while its window is hidden.
  private var frameMs = 0.0

  init(framePaced: Bool = false) {
    self.framePaced =
      framePaced && !ProcessInfo.processInfo.arguments.contains("--exact-background")
    NSWorkspace.shared.notificationCenter.addObserver(
      self, selector: #selector(woke), name: NSWorkspace.didWakeNotification, object: nil)
  }

  /// An armed timer did not count the time asleep.
  @objc func woke() {
    guard armedAt != nil, let host = timerHost else { return }
    stopTimer()
    rearm(host)
  }

  deinit {
    cancel()
  }

  func cancel() {
    if let token = disarm(keepTimer: false) { releaseAppDeadlineArm(token) }
    stopDisplayLink()
    observeWindow(nil)
  }

  private func stopTimer() {
    timer?.cancel()
    timer = nil
    timerHost = nil
  }

  private func disarm(keepTimer: Bool = false) -> OpaquePointer? {
    if !keepTimer { stopTimer() }
    armedAt = nil
    defer { armedToken = nil }
    return armedToken
  }

  private func stopDisplayLink() {
    displayLink?.invalidate()
    displayLink = nil
    displayLinkHost = nil
  }

  private func observeWindow(_ host: SessionView?) {
    if let window = host?.window, window === observedWindow { return }
    if let observer = occlusionObserver {
      NotificationCenter.default.removeObserver(observer)
      occlusionObserver = nil
    }
    observedWindow = host?.window
    guard let window = observedWindow else { return }
    stopDisplayLink()
    occlusionObserver = NotificationCenter.default.addObserver(
      forName: NSWindow.didChangeOcclusionStateNotification,
      object: window,
      queue: .main
    ) { [weak self, weak host] _ in
      guard let self, let host else { return }
      // A fired timer waits for the worker's next deadline.
      self.rearm(host, queued: true)
    }
  }

  private static func clampedMicros(_ ms: Double, minimum: Int = 0) -> Int {
    guard ms.isFinite, ms > 0 else { return minimum }
    let maxMicros = Double(Int.max / 2)
    let raw = (ms * 1000.0).rounded(.up)
    if !raw.isFinite || raw >= maxMicros { return Int(maxMicros) }
    return max(minimum, Int(raw))
  }

  fileprivate func handleDisplayLink(_ link: CADisplayLink) {
    guard displayLink === link else { return }
    guard let host = displayLinkHost, let at = armedAt else { return cancel() }
    let now = macHostNowMs()
    guard now >= at else { return }
    fireArmed(host, now: now)
  }

  func advanceDuringQuit(_ host: SessionView) {
    guard let at = armedAt else { return }
    let now = macHostNowMs()
    guard now >= at else { return }
    // A queued dispatch timer must not fire again after the quit is cancelled.
    stopTimer()
    fireArmed(host, now: now)
  }

  private func fireArmed(_ host: SessionView, now: Double) {
    guard let session = host.session else { return cancel() }
    let tok = disarm(keepTimer: true)
    let accepted = postAppWake(session, tok, now)
    if let tok { releaseAppDeadlineArm(tok) }
    // Worker admission only queues the turn. Publication wakes the presenter.
    if macCoreOffMain { return rearm(host, queued: accepted) }
    guard accepted else { return rearm(host) }
    host.take()
    // A turn can end before take() queries the next deadline.
    if armedAt == nil { cancel() }
  }

  private func timerTolerance(_ leeway: Double) -> DispatchTimeInterval {
    .microseconds(Self.clampedMicros(armedVisible ? min(leeway, 500) : leeway, minimum: 100))
  }

  /// Tell the engine how long a frame of `screen` is. Returns whether that changed.
  private func presentFrames(_ session: UnsafeMutableRawPointer, _ screen: NSScreen?) -> Bool {
    let rate = screen?.maximumFramesPerSecond ?? 0
    let interval = rate > 0 ? 1000 / Double(rate) : 0
    guard interval != frameMs, presentAppFrames(session, interval) else { return false }
    frameMs = interval
    return true
  }

  func rearm(_ host: SessionView, queued: Bool = false) {
    guard let session = host.session else { return cancel() }
    var at = 0.0
    var leeway = 0.0
    var token: OpaquePointer?
    let now = macHostNowMs()
    guard queryAppDeadline(session, now, &at, &leeway, &token) else {
      // The fired one-shot stays dormant until the worker publishes its next deadline.
      if queued && timer != nil { return }
      return cancel()
    }
    observeWindow(host)
    let visible = host.window.map { window in window.occlusionState.contains(.visible) } ?? false
    if framePaced, presentFrames(session, visible ? host.window?.screen : nil) {
      if let token { releaseAppDeadlineArm(token) }
      return rearm(host, queued: queued)
    }
    let delayMs = max(0, at - now)
    let wantLink = framePaced && visible && delayMs <= 25.0
    if let prevAt = armedAt, abs(prevAt - at) < 0.01,
      sameAppDeadlineArm(armedToken, token), armedVisible == visible,
      wantLink ? displayLink != nil : timer != nil
    {
      if let tok = token { releaseAppDeadlineArm(tok) }
      return
    }
    if let old = disarm(keepTimer: !wantLink) { releaseAppDeadlineArm(old) }
    armedAt = at
    armedVisible = visible
    armedToken = token

    if wantLink {
      // Consecutive frame deadlines on this window share the same display subscription.
      if displayLink != nil { return }
      let link = host.displayLink(
        target: displayLinkTarget, selector: #selector(MacDisplayLinkTarget.step(_:)))
      link.add(to: .main, forMode: .common)
      displayLinkHost = host
      displayLink = link
      return
    }

    stopDisplayLink()
    timerHost = host
    let deadline = DispatchTime.now() + .microseconds(Self.clampedMicros(delayMs))
    let tol = timerTolerance(leeway)
    if let source = timer {
      source.schedule(deadline: deadline, repeating: .never, leeway: tol)
      return
    }
    let source = DispatchSource.makeTimerSource(queue: .main)
    source.setEventHandler { [weak self, weak source] in
      guard let self, let source, self.timer === source, let host = self.timerHost,
        self.armedAt != nil
      else { return }
      self.fireArmed(host, now: macHostNowMs())
    }
    timer = source
    source.schedule(deadline: deadline, repeating: .never, leeway: tol)
    source.resume()
  }
}
