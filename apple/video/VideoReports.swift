import AVFoundation
import UIKit

/// What watches one player. It stops when it is released.
private final class PlayerObservers {
  var center: [NSObjectProtocol] = []
  var changes: [NSKeyValueObservation] = []
  var ticker: (player: AVPlayer, token: Any)?

  deinit {
    if let ticker { ticker.player.removeTimeObserver(ticker.token) }
    center.forEach(NotificationCenter.default.removeObserver)
  }
}

/// Tells the app what the player of a video does, also when the system controls drive it.
@MainActor final class VideoReports {
  private static let key = unsafeBitCast(VideoReports.self, to: UnsafeRawPointer.self)

  private weak var view: SceneVideoView?
  /// Takes an event, its seconds and the source that it belongs to.
  private let report: (SceneNativeEvent, Double, String) -> Void
  private var observers: PlayerObservers?
  private var player: AVPlayer?
  private var looper: AVPlayerLooper?
  private var source = ""
  /// The app has seen the player run since its last stop.
  private var running = false
  private var ended = false
  private var failed = false
  private var length = 0.0
  /// The time that the app knows.
  private var time = 0.0

  private init(
    _ view: SceneVideoView, _ report: @escaping (SceneNativeEvent, Double, String) -> Void
  ) {
    (self.view, self.report) = (view, report)
  }

  static func of(_ view: UIView) -> VideoReports? {
    objc_getAssociatedObject(view, key) as? VideoReports
  }

  /// `report` stays with the view until its node goes.
  static func attach(
    _ view: SceneVideoView, _ report: @escaping (SceneNativeEvent, Double, String) -> Void
  ) {
    guard of(view) == nil else { return }
    objc_setAssociatedObject(
      view, key, VideoReports(view, report), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  static func detach(_ view: UIView) {
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  /// A new `loop` brings a new player for the same source, which goes on where the last one was.
  func watch(_ player: AVPlayer?, _ source: String, _ looper: AVPlayerLooper?) {
    if self.source != source {
      (running, ended, failed, length, time) = (false, false, false, 0, 0)
    }
    (self.player, self.source, self.looper) = (player, source, looper)
    let observers = PlayerObservers()
    self.observers = observers
    guard let player else {
      if !source.isEmpty { fail() }
      return
    }
    observers.changes = [
      player.observe(\.timeControlStatus, options: .initial) { [weak self] _, _ in
        self?.later { $0.statusChanged() }
      },
      player.observe(\.currentItem?.status, options: .initial) { [weak self] _, _ in
        self?.later { $0.itemChanged() }
      },
      player.observe(\.currentItem?.duration) { [weak self] _, _ in
        self?.later { $0.itemChanged() }
      },
    ]
    if let looper {
      observers.changes.append(
        looper.observe(\.status) { [weak self] _, _ in self?.later { $0.itemChanged() } })
    }
    func observe(
      _ name: Notification.Name, _ handle: @escaping @MainActor (VideoReports, AnyObject?) -> Void
    ) {
      observers.center.append(
        NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) {
          [weak self] note in
          let object = note.object as AnyObject?
          MainActor.assumeIsolated { if let self { handle(self, object) } }
        })
    }
    observe(AVPlayerItem.didPlayToEndTimeNotification) { reports, item in
      if item === reports.player?.currentItem { reports.reachedEnd() }
    }
    observe(AVPlayerItem.failedToPlayToEndTimeNotification) { reports, item in
      if item === reports.player?.currentItem { reports.fail() }
    }
    // The view starts the player again on the way to the foreground. A player with the system
    // controls stays paused there.
    observe(UIApplication.didBecomeActiveNotification) { reports, _ in reports.statusChanged() }
    guard MediaPlayback.videoTicks else { return }
    // It also runs when the person moves the playhead.
    let token = player.addPeriodicTimeObserver(
      forInterval: CMTime(value: 1, timescale: 4), queue: .main
    ) { [weak self] _ in
      MainActor.assumeIsolated { self?.reportTime() }
    }
    observers.ticker = (player, token)
  }

  /// Run after the scene update or the callback that is running now.
  nonisolated private func later(_ handle: @escaping @MainActor (VideoReports) -> Void) {
    DispatchQueue.main.async { [weak self] in
      if let self { handle(self) }
    }
  }

  private func statusChanged() {
    switch player?.timeControlStatus {
    case .playing where !running:
      (running, ended) = (true, false)
      send(.play)
    case .paused where running && !isLeft:
      if isAtEnd { return reachedEnd() }
      running = false
      reportTime()
      send(.pause)
    default: break
    }
  }

  /// Leaving the app pauses the player, unless it may play on. That is no stop for the app.
  private var isLeft: Bool {
    UIApplication.shared.applicationState == .background
      && player?.audiovisualBackgroundPlaybackPolicy != .continuesIfPossible
  }

  private var isAtEnd: Bool {
    guard looper == nil, let item = player?.currentItem else { return false }
    return item.duration.isNumeric && item.currentTime() >= item.duration
  }

  private func reachedEnd() {
    guard looper == nil, !ended else { return }
    (running, ended) = (false, true)
    reportTime()
    send(.ended)
  }

  private func itemChanged() {
    let item = player?.currentItem
    if looper?.status == .failed || item?.status == .failed { return fail() }
    guard let item, item.status == .readyToPlay else { return }
    let seconds = item.duration.seconds
    guard seconds.isFinite, seconds > 0, seconds != length else { return }
    length = seconds
    send(.durationchange, seconds)
  }

  private func fail() {
    guard !failed else { return }
    failed = true
    send(.mediaerror)
  }

  /// The player has its old time until it arrives, and at the end it stops short of a later goal.
  private var isMoving: Bool {
    guard let goal = view?.resumeAt, let item = player?.currentItem else { return false }
    let end = item.duration
    return item.currentTime() != (end.isNumeric ? min(goal, end) : goal)
  }

  private func reportTime() {
    guard MediaPlayback.videoTicks, !isMoving, let seconds = player?.currentTime().seconds,
      seconds.isFinite, max(0, seconds) != time
    else { return }
    time = max(0, seconds)
    send(.timeupdate, time)
  }

  /// A move is reported once, also to the second that the app knows.
  func moves(arrived: Bool) {
    if !arrived { time = -1 }
    reportTime()
  }

  private func send(_ event: SceneNativeEvent, _ seconds: Double = 0) {
    later { [source] in $0.report(event, seconds, source) }
  }
}

@MainActor
func watchVideo(
  _ view: SceneVideoView, _ player: AVPlayer?, _ source: String, _ looper: AVPlayerLooper?
) { VideoReports.of(view)?.watch(player, source, looper) }

@MainActor func unwatchVideo(_ view: SceneVideoView) { VideoReports.detach(view) }

@MainActor func videoMoves(_ view: SceneVideoView, arrived: Bool) {
  VideoReports.of(view)?.moves(arrived: arrived)
}

extension SessionView {
  func reportVideo(_ view: SceneVideoView, _ id: UInt32) {
    VideoReports.attach(view) { [weak self, weak view] event, seconds, source in
      guard let self, let view, self.views[id] === view,
        let target = self.snapshot?.nativeTarget(id)
      else { return }
      self.nativeInput(target, event, request: seconds.bitPattern, value: source)
    }
  }
}
