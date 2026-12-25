import AVFoundation

/// Plays one source at a time. Its owner says when the app shows and hides.
@MainActor final class AudioPlayer {
  private let story = StoryPlayback()
  private(set) var player: AVPlayer?
  /// Called before the player makes a sound.
  var activate: (() -> Void)?
  /// Receives an event, its seconds and the source that it belongs to.
  var report: ((SceneNativeEvent, Double, String) -> Void)?
  private var center: [NSObjectProtocol] = []
  private var observers: [NSKeyValueObservation] = []
  private var ticker: Any?
  private var source = ""
  /// Counts the sources, so that a late callback of an earlier one is dropped.
  private var load = 0
  private var paused = true
  private var looping = false
  private var ended = false
  /// The system stopped the player. Only a new Play starts it again.
  private var held = false
  /// The app has not heard of that stop yet.
  private var owesPause = false
  /// This player was told to run. A rate of zero then means that the system stopped it.
  private var started = false
  /// The app has seen the player run since its last stop.
  private var running = false
  private enum Phase { case suspended, foreground, background }
  private var phase = Phase.suspended
  private var rate: Float = 1
  private var position: Float = -1
  /// The second to go to. It waits for the item to load and stays until the player is there.
  private var goal: Double?
  private var seeks = 0

  /// Pause until `resume`, or play on in the background. Neither is a stop for the app.
  func suspend(playingOn: Bool) {
    holdIfStopped()
    if playingOn, let player, Self.isAudible(player) {
      phase = .background
      return
    }
    phase = .suspended
    story.follow(nil)
    pause()
  }

  func resume() {
    let suspended = phase == .suspended
    phase = .foreground
    if suspended && !paused { play() }
  }

  private func play() {
    guard let player, !ended, !held, !isWaitingToSeek else { return }
    if Self.isAudible(player) { activate?() }
    player.rate = rate
    started = true
    story.follow(player)
  }

  private func pause() {
    started = false
    player?.pause()
  }

  private static func isAudible(_ player: AVPlayer) -> Bool {
    !player.isMuted && player.volume > 0
  }

  func configure(
    source: String, flags: UInt32, volume: Float, rate: Float, position: Float = -1,
    bundle: URL = Bundle.main.bundleURL
  ) {
    let source = story.source(source, flags)
    let changed = self.source != source
    let (previousRate, previousPosition) = (self.rate, self.position)
    let wasPaused = paused
    let pressedPlay = wasPaused && flags & 1 == 0
    let stops = changed && !pressedPlay && (isStopped || owesPause)
    if changed { unload() }
    self.source = source
    paused = flags & 1 != 0
    looping = flags & 2 != 0
    (self.rate, self.position) = (rate, position)
    if pressedPlay { (held, owesPause) = (false, false) }
    if stops { hold() }
    if changed && !source.isEmpty {
      guard let url = Self.url(source, bundle: bundle) else { return send(.mediaerror) }
      install(url)
    }
    guard let player else { return }
    if MediaPlayback.background && player.defaultRate != rate { player.defaultRate = rate }
    let muted = flags & 4 != 0
    let wasSilent = !Self.isAudible(player)
    if player.isMuted != muted { player.isMuted = muted }
    if player.volume != volume { player.volume = volume }
    if pressedPlay && ended {
      ended = false
      player.seek(to: .zero)
    }
    if MediaPlayback.audioReports && position >= 0 && (changed || position != previousPosition) {
      seek(to: Double(position))
    }
    // Defer a new Play to the foreground. Leave a system pause on the continuing item alone.
    if phase == .background
      && (changed || (pressedPlay && player.rate == 0)
        || (player.rate != 0 && (muted || volume == 0)))
    {
      phase = .suspended
    }
    // Reapplying the same paused value must not undo a Play from the system controls.
    if phase == .suspended || (paused && (changed || !wasPaused)) {
      let stops = paused && (running || player.rate != 0)
      pause()
      if stops { stopped() }
    } else if phase == .foreground && (changed || pressedPlay) {
      play()
    } else if player.rate != 0 {
      if wasSilent && Self.isAudible(player) { activate?() }
      if previousRate != rate { player.rate = rate }
    }
    story.follow(phase == .suspended || ended ? nil : player)
  }

  private func install(_ url: URL) {
    let item = AVPlayerItem(url: url)
    let player = AVPlayer(playerItem: item)
    // The end is handled here, so that a rate of zero always is a stop.
    player.actionAtItemEnd = .none
    self.player = player
    observe(AVPlayerItem.didPlayToEndTimeNotification, item) { $0.reachedEnd() }
    guard MediaPlayback.audioReports else { return }
    observe(AVPlayerItem.failedToPlayToEndTimeNotification, item) { $0.send(.mediaerror) }
    let current = load
    observers = [
      player.observe(\.timeControlStatus) { [weak self] _, _ in
        self?.later(current) { $0.statusChanged() }
      },
      item.observe(\.status) { [weak self] item, _ in
        switch item.status {
        case .failed: self?.later(current) { $0.send(.mediaerror) }
        case .readyToPlay: self?.later(current) { $0.loaded() }
        default: break
        }
      },
    ]
    guard MediaPlayback.audioTicks else { return }
    // It also runs when the time jumps and at a stop, which are reported on their own.
    ticker = player.addPeriodicTimeObserver(
      forInterval: CMTime(value: 1, timescale: 4), queue: .main
    ) { [weak self] _ in
      MainActor.assumeIsolated {
        guard let self, self.load == current, self.goal == nil, self.player?.rate != 0
        else { return }
        self.reportTime()
      }
    }
  }

  private func loaded() {
    if let seconds = player?.currentItem?.duration.seconds, seconds.isFinite, seconds > 0 {
      send(.durationchange, seconds)
    }
    guard let goal else { return }
    seek(to: goal)
    if phase != .suspended && !paused { play() }
  }

  /// Starting before the item has loaded would let its beginning be heard.
  private var isWaitingToSeek: Bool { goal != nil && player?.currentItem?.status != .readyToPlay }

  /// Go to a second, or to the end, without starting the player. A later call replaces this one.
  func seek(to seconds: Double) {
    guard seconds.isFinite, let player, let item = player.currentItem else { return }
    goal = max(0, seconds)
    seeks += 1
    guard item.status == .readyToPlay else { return }
    if ended { (ended, held) = (false, true) }
    var time = CMTime(seconds: max(0, seconds), preferredTimescale: 48_000)
    if item.duration.isNumeric { time = min(time, item.duration) }
    let (current, seek) = (load, seeks)
    player.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
      self?.later(current) { if $0.seeks == seek { $0.landed() } }
    }
  }

  private func landed() {
    goal = nil
    guard let player, let item = player.currentItem else { return }
    let atEnd = item.duration.isNumeric && player.currentTime() >= item.duration
    if ended {
      // The end overtook this seek and has reported the time.
      if atEnd { return }
      (ended, held) = (false, true)
    }
    // The end reports the time itself, unless the player goes on from the beginning.
    if atEnd && player.rate != 0 && !looping { return reachedEnd() }
    reportTime()
    guard atEnd else { return }
    if player.rate != 0 { return reachedEnd() }
    ended = true
    story.follow(nil)
  }

  private func reportTime() {
    guard MediaPlayback.audioTicks, let seconds = player?.currentTime().seconds, seconds.isFinite
    else { return }
    send(.timeupdate, max(0, seconds))
  }

  /// Run on the main queue, unless another source is loaded by then.
  nonisolated private func later(
    _ load: Int, _ handle: @escaping @MainActor (AudioPlayer) -> Void
  ) {
    DispatchQueue.main.async { [weak self] in
      guard let self, self.load == load else { return }
      handle(self)
    }
  }

  private func observe(
    _ name: Notification.Name, _ item: AVPlayerItem, _ handle: @escaping (AudioPlayer) -> Void
  ) {
    let current = load
    center.append(
      NotificationCenter.default.addObserver(forName: name, object: item, queue: .main) {
        [weak self] _ in
        MainActor.assumeIsolated {
          guard let self, self.load == current else { return }
          handle(self)
        }
      })
  }

  private func reachedEnd() {
    guard let player, !ended else { return }
    if looping { return player.seek(to: .zero) }
    ended = true
    story.follow(nil)
    running = false
    pause()
    reportTime()
    send(.ended)
  }

  private func statusChanged() {
    guard let player, phase != .suspended else { return }
    if player.timeControlStatus == .paused { return holdIfStopped() }
    // Waiting for data is neither.
    guard player.timeControlStatus == .playing, !running, !ended else { return }
    (held, started, running) = (false, true, true)
    send(.play)
  }

  /// Headphones that come off, a call and another app all stop a player that should run.
  private var isStopped: Bool {
    started && player?.rate == 0 && player?.currentItem?.status != .failed
  }

  private func holdIfStopped() {
    if isStopped { hold() }
  }

  private func hold() {
    (held, owesPause, started) = (true, true, false)
    stopped()
  }

  private func stopped() {
    running = false
    reportTime()
    send(.pause)
  }

  /// Report after the scene update or the callback that is running now.
  private func send(_ event: SceneNativeEvent, _ seconds: Double = 0) {
    guard MediaPlayback.audioReports else { return }
    later(load) { [source] in
      if event == .pause { $0.owesPause = false }
      $0.report?(event, seconds, source)
    }
  }

  /// Forget the source and what the system did to it.
  func stop() {
    unload()
    paused = true
    (held, owesPause) = (false, false)
  }

  private func unload() {
    story.follow(nil)
    center.forEach(NotificationCenter.default.removeObserver)
    center = []
    observers = []
    if let ticker { player?.removeTimeObserver(ticker) }
    ticker = nil
    player?.pause()
    player?.replaceCurrentItem(with: nil)
    player = nil
    source = ""
    load += 1
    ended = false
    running = false
    started = false
    goal = nil
  }

  deinit {
    if let ticker { player?.removeTimeObserver(ticker) }
    center.forEach(NotificationCenter.default.removeObserver)
    player?.pause()
    player?.replaceCurrentItem(with: nil)
  }

  static func url(_ source: String, bundle: URL = Bundle.main.bundleURL) -> URL? {
    if let url = URL(string: source), let scheme = url.scheme?.lowercased(), scheme != "app" {
      guard ["https", "http"].contains(scheme), url.host?.isEmpty == false else { return nil }
      return url
    }
    var path = source
    if path.hasPrefix("app:/") {
      path.removeFirst(5)
      let files = ExactAppFiles(home: NSHomeDirectory(), mac: nil)
      // A missing file must not play a bundled one with the same name.
      let folder = String(decoding: path.utf8.prefix { $0 != UInt8(ascii: "/") }, as: UTF8.self)
      if files.root(folder) != nil { return files.url(source) }
    }
    while path.hasPrefix("./") { path.removeFirst(2) }
    guard !path.contains(":") else { return nil }
    return ExactAppFiles.bundledMedia(path, in: bundle)
  }
}
