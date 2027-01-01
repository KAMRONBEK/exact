import AVFoundation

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

/// Tells the app what the player of a video does, also when the system controls drive it. Both Apple
/// hosts share this, and each has its own file for the events and for leaving the app.
@MainActor final class VideoReports {
  private static let key = unsafeBitCast(VideoReports.self, to: UnsafeRawPointer.self)

  private weak var view: SceneVideoView?
  /// Takes an event, its seconds or speed, and the source that it belongs to.
  private let report: (SceneNativeEvent, Double, String) -> Void
  private var observers: PlayerObservers?
  private var player: AVPlayer?
  private var looper: AVPlayerLooper?
  private var source = ""
  /// The app has seen the player run since its last stop.
  private var running = false
  /// The app has heard from which second the player runs.
  private var placed = false
  private var ended = false
  private var failed = false
  private var length = 0.0
  /// The time that the app knows.
  private var time = 0.0
  private var speed: Float?

  private init(
    _ view: SceneVideoView, _ report: @escaping (SceneNativeEvent, Double, String) -> Void
  ) {
    (self.view, self.report) = (view, report)
  }

  static func of(_ view: SceneVideoView) -> VideoReports? {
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

  static func detach(_ view: SceneVideoView) {
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  /// Changing `loop` replaces the queued items on the same player. Keep the reports for that source.
  func watch(_ player: AVPlayer?, _ source: String, _ looper: AVPlayerLooper?) {
    let sameFile = self.source.utf8.elementsEqual(source.utf8)
    if self.player !== player || !sameFile {
      // Replacing a playing preview does not start another playback.
      running = running && sameFile && !failed && continuesCuts(self.player, player)
      (ended, failed, length, time, speed) = (false, false, 0, 0, nil)
    }
    (self.player, self.source, self.looper) = (player, source, looper)
    placed = false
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
      // The speed menu of the system sets the default. The rate is 0 in a pause.
      player.observe(\.defaultRate, options: .initial) { [weak self] _, _ in
        self?.later { $0.speedChanged() }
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
      if item === reports.player?.currentItem, !reports.hasPart { reports.reachedEnd() }
    }
    observe(AVPlayerItem.failedToPlayToEndTimeNotification) { reports, item in
      if item === reports.player?.currentItem { reports.fail() }
    }
    // The view starts the player again on the way to the foreground. A player with the system
    // controls stays paused there.
    if let videoReturns { observe(videoReturns) { reports, _ in reports.statusChanged() } }
    guard MediaPlayback.videoTicks else { return }
    // It also runs when the person moves the playhead. The first time of a start can overtake the
    // change of status, and the app hears of the start first.
    let token = player.addPeriodicTimeObserver(
      forInterval: CMTime(value: 1, timescale: 4), queue: .main
    ) { [weak self] _ in
      MainActor.assumeIsolated {
        self?.statusChanged()
        self?.reportTime(periodic: true)
      }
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
    defer { reportPlaying() }
    switch player?.timeControlStatus {
    case .playing where !running:
      (running, ended) = (true, false)
      send(.play)
    case .paused where running && isStopped && !pausedByLeaving(player):
      if isAtEnd { return reachedEnd() }
      // The part's end notification decides whether to repeat, continue or stop.
      if hasPart, let item = player?.currentItem {
        let limit = item.forwardPlaybackEndTime
        if item.currentTime() >= (limit.isNumeric ? limit : item.duration) { return }
      }
      running = false
      reportTime()
      send(.pause)
    default: break
    }
  }

  /// While a new `loop` replaces the items of a player, its status says that it is paused.
  private var isStopped: Bool {
    player?.rate == 0 && player?.currentItem?.status == .readyToPlay
  }

  private var hasPart: Bool { view.flatMap(partRests) != nil }

  private var isAtEnd: Bool {
    if let rests = view.flatMap(partRests) { return rests }
    guard looper == nil, let item = player?.currentItem else { return false }
    return item.duration.isNumeric && item.currentTime() >= item.duration
  }

  fileprivate func reachedEnd(goesOn: Bool = false) {
    guard looper == nil, !ended else { return }
    if !goesOn {
      finishCuts(player)
      (running, ended) = (false, true)
    }
    // The decoder stops just short of the exclusive end. Report the boundary before a seek.
    reportTime(atEnd: true)
    send(.ended)
  }

  func cutEnded(_ seconds: Double) {
    if MediaPlayback.videoTicks && time != seconds {
      time = seconds
      send(.timeupdate, time)
    }
    send(.ended)
  }

  private func itemChanged() {
    let item = player?.currentItem
    if looper?.status == .failed || item?.status == .failed { return fail() }
    guard let item, item.status == .readyToPlay else { return }
    statusChanged()
    let seconds = cutDuration(player, item.duration.seconds)
    guard seconds.isFinite, seconds > 0, seconds != length else { return }
    length = seconds
    send(.durationchange, seconds)
    cutReady(player)
  }

  private func speedChanged() {
    guard let rate = player?.defaultRate else { return }
    // On a new source the app already knows the speed it requested.
    let previous = speed ?? view?.authoredRate
    speed = rate
    guard rate != previous else { return }
    // The shortest decimal of the speed: 1.1, not 1.10000002.
    send(.ratechange, Double(rate.description) ?? Double(rate))
  }

  func fail() {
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

  private func position(atEnd: Bool = false) -> Double? {
    guard !isMoving, let item = player?.currentItem else { return nil }
    let seconds =
      atEnd && item.duration.isNumeric ? item.duration.seconds : item.currentTime().seconds
    return seconds.isFinite ? max(0, partTime(view, cutTime(player, seconds))) : nil
  }

  /// After Play, a wait for data or a move, on arrival.
  private func reportPlaying() {
    guard player?.timeControlStatus == .playing else {
      placed = false
      return
    }
    guard !placed, let position = position() else { return }
    placed = true
    send(.playing, position)
  }

  private func reportTime(atEnd: Bool = false, periodic: Bool = false) {
    guard MediaPlayback.videoTicks, let position = position(atEnd: atEnd) else { return }
    // Playback can start between reading the status and sampling the clock.
    if periodic && !running && player?.rate != 0 { return }
    guard position != time else { return }
    time = position
    send(.timeupdate, time)
  }

  /// A move is reported once, also to the second that the app knows.
  func moves(arrived: Bool, seeked: Bool) {
    if !arrived { (time, placed) = (-1, false) }
    reportTime()
    if MediaPlayback.videoSeeked && seeked { send(.seeked) }
    if arrived { reportPlaying() }
  }

  private func send(_ event: SceneNativeEvent, _ number: Double = 0) {
    later { [source] in $0.report(event, number, source) }
  }
}

@MainActor
func watchVideo(
  _ view: SceneVideoView, _ player: AVPlayer?, _ source: String, _ looper: AVPlayerLooper?
) { VideoReports.of(view)?.watch(player, source, looper) }

@MainActor func unwatchVideo(_ view: SceneVideoView) { VideoReports.detach(view) }

@MainActor func reportEnd(_ view: SceneVideoView, goesOn: Bool) {
  VideoReports.of(view)?.reachedEnd(goesOn: goesOn)
}

// VideoPart.swift replaces this in an app that plays a part of a video.
@MainActor private func partRests<T>(_: T) -> Bool? { nil }
@MainActor private func partTime<T>(_: T?, _ seconds: Double) -> Double { seconds }

@MainActor func videoMoves(_ view: SceneVideoView, arrived: Bool, seeked: Bool) {
  VideoReports.of(view)?.moves(arrived: arrived, seeked: seeked)
}

private func continuesCuts<T>(_: T, _: T) -> Bool { false }
@MainActor private func cutTime<T>(_: T, _ time: Double) -> Double { time }
@MainActor private func cutDuration<T>(_: T, _ time: Double) -> Double { time }
@MainActor private func cutReady<T>(_: T) {}
@MainActor private func finishCuts<T>(_: T) {}
