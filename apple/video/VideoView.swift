import AVFoundation
import UIKit

/// Native UIKit `<video>` player view (`LLP 1042`, `P9` opt-in link unit, `P12` session-scoped).
///
/// Hosts an `AVPlayerLayer` sublayer clipped to the view's bounds so `object-fit` modes
/// (`fill`, `contain`, `cover`, `none`, `scale-down`) size and clip the video accurately using
/// the current item's `presentationSize`, supports seamless looping via `AVQueuePlayer` +
/// `AVPlayerLooper`, dynamic `src` switching, dynamic `paused` / `muted` / `loop` / `object-fit` /
/// `volume` / `playbackRate` / `currentTime` updates, rounded-corner clipping from the painted
/// layer, foreground resume, and clean teardown on retirement/disposal.
final class SceneVideoView: UIView {
  private let story = StoryPlayback()
  let playerLayer = AVPlayerLayer()
  private(set) var player: AVQueuePlayer?
  private(set) var controls: UIViewController?
  private var wantsControls = false
  private(set) var resolution = VideoResolution()
  private var looper: AVPlayerLooper? {
    didSet { if looper == nil { resolution.template = nil } }
  }
  private var foregroundObserver: NSObjectProtocol?
  private var currentItemObserver: NSKeyValueObservation?
  private var presentationSizeObserver: NSKeyValueObservation?
  private var statusObserver: NSKeyValueObservation?
  private var source = ""
  private var isBundled = false
  private var isPaused = true
  private var isLooping = false
  private var isMuted = true
  private var volume: Float = 1
  private(set) var authoredRate: Float = 1
  private var position: Float = -1
  /// The last time the app asked for, also after it cleared `currentTime`.
  private var requested = CMTime.invalid
  /// A video that had ended was moved, or the person closed its floating window. As in HTML, it
  /// waits there for the next Play.
  var waitsForPlay = false
  /// Play was asked for at the end. AVPlayer stays stopped if a second seek replaces the rewind
  /// while it plays, so playback starts when the last seek is done.
  private var playsAfterSeek = false
  /// A looper can supply its first item later. Once issued, a seek belongs to that pass alone.
  var pendingSeek: (time: CMTime, item: AVPlayerItem?, notify: Bool)?
  private(set) var seekID: UInt64 = 0
  /// Where a seek that still runs will arrive.
  var resumeAt: CMTime? {
    guard let pendingSeek, pendingSeek.item == nil || pendingSeek.item === player?.currentItem
    else { return nil }
    return pendingSeek.time
  }
  private var fit: UInt32 = 0
  private var hasCornerClip = false
  private var audioSessionActivated = false
  private var continuesInBackground = false
  private var transportObservers: [NSKeyValueObservation] = []

  override init(frame: CGRect) {
    super.init(frame: frame)
    clipsToBounds = true
    playerLayer.videoGravity = .resizeAspect
    playerLayer.frame = bounds
    layer.addSublayer(playerLayer)
    if MediaPlayback.background {
      NotificationCenter.default.addObserver(
        self, selector: #selector(interrupted), name: AVAudioSession.interruptionNotification,
        object: AVAudioSession.sharedInstance())
      NotificationCenter.default.addObserver(
        self, selector: #selector(backgrounded), name: UIApplication.didEnterBackgroundNotification,
        object: nil)
    }
  }

  @objc private func interrupted() { audioSessionActivated = false }

  // AVFoundation can keep an audio-only file playing even with the pauses policy.
  @objc private func backgrounded(_ notification: Notification) {
    guard MediaPlayback.background, let player else { return }
    if updatePolicy(player, in: .background) && wantsControls { updateVideoLayout() }
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  // A decorative video passes touches to its enclosing link or gesture.
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    controls == nil ? nil : super.hitTest(point, with: event)
  }

  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    updateVideoLayout()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window != nil { updateVideoLayout() }
  }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if previous?.displayScale != traitCollection.displayScale { updateResolution() }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    updateVideoLayout()
  }

  deinit {
    cancelVideoStart(player)
    cancelCuts(player)
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
      foregroundObserver = nil
    }
    clearItemObservers()
    currentItemObserver?.invalidate()
    currentItemObserver = nil
    looper?.disableLooping()
    looper = nil
    player?.pause()
    player?.removeAllItems()
    player = nil
  }

  var isAudiblyPlaying: Bool {
    guard let player else { return false }
    return player.rate != 0 && !player.isMuted && player.volume > 0
  }

  /// A new `position` seeks to that second. -1 leaves the playhead alone.
  func configure(
    source: String, flags: UInt32, fit: UInt32, label: String, volume: Float = 1, rate: Float = 1,
    position: Float = -1, viewport: (CGSize, CGFloat)? = nil
  ) {
    resolution.snapshot = viewport
    defer { resolution.snapshot = nil }
    let (raw, cutsChanged) = takeCuts(self, source, flags)
    let source = story.source(takePart(self, raw, flags), flags)
    let paused = (flags & (1 << 0)) != 0
    let loop = (flags & (1 << 1)) != 0 && !playsPart(self)
    let muted = (flags & (1 << 2)) != 0
    let bundled = (flags & (1 << 4)) != 0

    let interactive = (flags & (1 << 5)) != 0
    let layoutChanged = wantsControls != interactive || self.fit != fit
    wantsControls = interactive
    continuesInBackground = MediaPlayback.background && flags & 64 != 0
    self.fit = fit
    accessibilityLabel = label.isEmpty ? nil : label
    isAccessibilityElement = !interactive && !label.isEmpty

    let fileChanged = !self.source.utf8.elementsEqual(source.utf8) || self.isBundled != bundled
    let sourceChanged = cutsChanged || fileChanged
    let loopChanged = self.isLooping != loop
    let finishPass = loopChanged && playsPart(self) && player?.currentItem != nil
    let relooped = loopChanged && !finishPass && !preparingVideo(player)
    if !sourceChanged && finishPass {
      looper?.disableLooping()
      looper = nil
      watchVideo(self, player, source, nil)
    }
    let pausedChanged = self.isPaused != paused
    let mutedChanged = self.isMuted != muted
    let volumeChanged = self.volume != volume
    let rateChanged = authoredRate != rate
    let part = sourceChanged ? nil : changePart(self, paused: paused || self.isPaused)
    let positioned = position >= 0 && self.position != position
    let seeks = positioned || part != nil
    let place = cutsChanged && !fileChanged && !positioned ? cutPosition(self) : nil

    (self.volume, authoredRate, self.position) = (volume, rate, position)
    if seeks && !sourceChanged { movePoster(self) }
    if let place {
      requested = place.time
    } else if sourceChanged || positioned {
      requested =
        position >= 0 ? CMTime(seconds: Double(position), preferredTimescale: 600) : .invalid
    } else if let part {
      requested = CMTime(seconds: part.start, preferredTimescale: 90_000)
    }
    self.isPaused = paused
    self.isLooping = loop
    self.isMuted = muted

    if sourceChanged {
      if fileChanged { forgetPoster(self) }
      self.source = source
      self.isBundled = bundled
      let seek = fileChanged ? position > 0 : positioned
      rebuildPlayer(
        flags: flags, seekTo: seek ? requested : place?.time, notify: seek || place?.notify == true)
      if seek { movePoster(self) }
    } else if relooped && !source.isEmpty && (player == nil || playsPart(self)) {
      rebuildPlayer(
        flags: flags, seekTo: seeks ? requested : resumeAt,
        notify: positioned || (!seeks && resumeAt != nil && pendingSeek?.notify == true))
    } else if let player {
      let atEnd = isAtEnd()
      if relooped {
        // The replacement item starts at zero and may not know its duration yet.
        let replay = atEnd && pausedChanged && !paused && !loop
        requeue(player, keepTime: !seeks && !replay)
      }
      if mutedChanged {
        player.isMuted = muted
      }
      if volumeChanged { player.volume = volume }
      if rateChanged {
        player.defaultRate = rate
        if player.rate != 0 { player.rate = rate }
      }
      // The system transport can start playback again without an authored Play.
      if player.rate != 0 {
        waitsForPlay = false
      } else if (seeks || relooped) && atEnd && !playsAfterSeek {
        waitsForPlay = true
      }
      if seeks { seek(player, to: requested, notify: positioned) }
      if pausedChanged {
        audioSessionActivated = false
        waitsForPlay = false
        playsAfterSeek = false
        if paused {
          player.pause()
        } else {
          // A requested frame just before the end is where Play starts.
          let goal = cutGoal(Optional(player), requested, moving: false)
          if !relooped && !loop && !seeks && isAtEnd(within: 0.05),
            let item = player.currentItem,
            partRests(self) == true || goal >= item.duration
              || (resumeAt == nil && item.currentTime() != goal)
          {
            playsAfterSeek = true
            seek(player, to: .zero)
          } else {
            player.play()
          }
        }
      } else if part?.goesOn == true {
        waitsForPlay = false
        playsAfterSeek = true
      }
      updatePlayback(player, layoutChanged: layoutChanged)
    }
  }

  /// Moves the player each time it is asked. A paused or a finished video waits there for Play.
  func seek(to seconds: Double, notify: Bool = true) {
    if notify { movePoster(self) }
    guard let player else { return }
    if player.rate == 0 && isAtEnd() && !playsAfterSeek { waitsForPlay = true }
    requested = CMTime(seconds: max(0, seconds), preferredTimescale: 600)
    seek(player, to: requested, notify: notify)
  }

  private func updatePolicy(_ player: AVPlayer, in scene: UIScene.ActivationState?) -> Bool {
    let continues =
      videoFloats(self) || (continuesInBackground && !player.isMuted && player.volume > 0)
    let policy: AVPlayerAudiovisualBackgroundPlaybackPolicy =
      continues ? .continuesIfPossible : .pauses
    if !continues && scene == .background {
      playsAfterSeek = false
      if player.rate != 0 { player.pause() }
    }
    story.follow(continues ? player : nil)
    guard player.audiovisualBackgroundPlaybackPolicy != policy else { return false }
    player.audiovisualBackgroundPlaybackPolicy = policy
    return true
  }

  func updatePlayback() {
    if let player { updatePlayback(player) }
  }

  private func updatePlayback(_ player: AVQueuePlayer, layoutChanged: Bool = false) {
    let changed =
      MediaPlayback.videoPolicy && updatePolicy(player, in: window?.windowScene?.activationState)
    if layoutChanged || (changed && wantsControls) { updateVideoLayout() }

    // AVKit can change the player without a scene update.
    guard MediaPlayback.background || MediaPlayback.videoPolicy else { return }
    guard wantsControls || continuesInBackground else {
      transportObservers = []
      return
    }
    guard transportObservers.isEmpty else { return }
    func observe<T>(_ key: KeyPath<AVQueuePlayer, T>) -> NSKeyValueObservation {
      player.observe(key) { [weak self] observed, _ in
        DispatchQueue.main.async {
          guard let self, self.player === observed, !self.transportObservers.isEmpty else { return }
          self.updatePlayback(observed)
          self.ensurePlaybackAudioSessionIfAudible()
        }
      }
    }
    transportObservers = [observe(\.rate), observe(\.isMuted), observe(\.volume)]
  }

  func clipCorners(from paintLayer: CALayer?, hasClipRect: Bool = false) {
    if hasClipRect {
      // `Style.clip` owns `self.layer.mask` when an `ExactSceneClipRect` is active (already
      // combining any rounded corners); never overwrite or clear that mask here.
      if hasCornerClip {
        hasCornerClip = false
        if self.layer.cornerRadius != 0 { self.layer.cornerRadius = 0 }
      }
      return
    }
    if let m = paintLayer?.mask as? CAShapeLayer, let p = m.path {
      let c = (self.layer.mask as? CAShapeLayer) ?? CAShapeLayer()
      (c.frame, c.contentsScale, c.path) = (m.frame, m.contentsScale, p)
      if self.layer.mask !== c { self.layer.mask = c }
      if self.layer.cornerRadius != 0 { self.layer.cornerRadius = 0 }
      hasCornerClip = true
    } else if let l = paintLayer, l.cornerRadius > 0 {
      if self.layer.mask != nil { self.layer.mask = nil }
      if self.layer.cornerRadius != l.cornerRadius { self.layer.cornerRadius = l.cornerRadius }
      if self.layer.cornerCurve != l.cornerCurve { self.layer.cornerCurve = l.cornerCurve }
      if self.layer.maskedCorners != l.maskedCorners { self.layer.maskedCorners = l.maskedCorners }
      hasCornerClip = true
    } else if hasCornerClip {
      (hasCornerClip, self.layer.cornerRadius, self.layer.mask) = (false, 0, nil)
    }
  }

  func resetRecycledVideo() {
    frame = .zero
    stop()
    resolution = VideoResolution()
    forgetPart(self)
    source = ""
    isBundled = false
    wantsControls = false
    isPaused = true
    isLooping = false
    isMuted = true
    (volume, authoredRate, position, requested) = (1, 1, -1, .invalid)
    fit = 0
    accessibilityLabel = nil
    isAccessibilityElement = false
    clipCorners(from: nil)
    updateVideoLayout()
  }

  func stop(keepingDisplay: Bool = false) {
    forgetPoster(self, keepingDisplay: keepingDisplay)
    forgetCuts(self)
    unwatchVideo(self)
    unload(keepingDisplay: keepingDisplay)
  }

  private func unload(keepingDisplay: Bool = false) {
    cancelVideoStart(player)
    cancelCuts(player)
    story.follow(nil)
    transportObservers = []
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
      foregroundObserver = nil
    }
    clearItemObservers()
    currentItemObserver?.invalidate()
    currentItemObserver = nil
    player?.pause()
    playsAfterSeek = false
    // Tearing down the looper can remove the frame UIKit still shows during dismissal.
    if keepingDisplay {
      isPaused = true
      return
    }
    looper?.disableLooping()
    looper = nil
    enterPart(self, nil)
    pendingSeek = nil
    waitsForPlay = false
    player?.removeAllItems()
    player = nil
    playerLayer.player = nil
    audioSessionActivated = false
    updateVideoLayout()
  }

  private func clearItemObservers() {
    presentationSizeObserver?.invalidate()
    presentationSizeObserver = nil
    statusObserver?.invalidate()
    statusObserver = nil
  }

  private func observeItem(_ item: AVPlayerItem?) {
    clearItemObservers()
    guard let item else {
      updateVideoLayout()
      return
    }
    presentationSizeObserver = item.observe(\.presentationSize, options: [.initial, .new]) {
      [weak self] observed, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player?.currentItem === observed
        else { return }
        self.updateVideoLayout()
      }
    }
    statusObserver = item.observe(\.status, options: [.initial, .new]) { [weak self] observed, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player?.currentItem === observed
        else { return }
        if observed.status == .readyToPlay, let pending = self.pendingSeek,
          pending.item == nil, let player = self.player
        {
          self.seek(player, to: pending.time, notify: pending.notify)
        }
        self.updateVideoLayout()
      }
    }
    updateVideoLayout()
  }

  /// Compute the `AVPlayerLayer` frame and video gravity for `fit` given `bounds` and the item's
  /// intrinsic `presentationSize`.
  ///
  /// Wire `fit` matches `SceneVideoMedia.fit`: 0 = default (`contain`), 1 = `fill`,
  /// 2 = `contain`, 3 = `cover`, 4 = `none`, 5 = `scale-down`.
  static func videoLayerLayout(
    fit: UInt32, bounds: CGRect, presentationSize: CGSize
  ) -> (frame: CGRect, gravity: AVLayerVideoGravity) {
    let hasIntrinsic =
      presentationSize.width > 0 && presentationSize.height > 0 && presentationSize.width.isFinite
      && presentationSize.height.isFinite
    let centeredIntrinsicFrame = CGRect(
      x: bounds.midX - presentationSize.width * 0.5,
      y: bounds.midY - presentationSize.height * 0.5,
      width: presentationSize.width,
      height: presentationSize.height)
    switch fit {
    case 1:
      return (bounds, .resize)
    case 3:
      return (bounds, .resizeAspectFill)
    case 4:
      if hasIntrinsic {
        return (centeredIntrinsicFrame, .resize)
      }
      return (bounds, .resizeAspect)
    case 5:
      if hasIntrinsic && presentationSize.width <= bounds.width
        && presentationSize.height <= bounds.height
      {
        return (centeredIntrinsicFrame, .resize)
      }
      return (bounds, .resizeAspect)
    default:
      return (bounds, .resizeAspect)
    }
  }

  func updateVideoLayout() {
    // A window can stay open while its view has no place.
    if videoFloats(self) && superview == nil { return }
    let item = player?.currentItem
    let intrinsic = item?.presentationSize ?? .zero
    if let item { setResolution(item, picture: intrinsic) }
    let layout = Self.videoLayerLayout(fit: fit, bounds: bounds, presentationSize: intrinsic)
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    if playerLayer.videoGravity != layout.gravity {
      playerLayer.videoGravity = layout.gravity
    }
    if playerLayer.frame != layout.frame {
      playerLayer.frame = layout.frame
    }
    let interactive = wantsControls && superview != nil
    controls = presentVideoControls(self, controls, interactive ? player : nil, playerLayer)
    if controls == nil {
      if playerLayer.superlayer !== layer { layer.addSublayer(playerLayer) }
      if playerLayer.player !== player { playerLayer.player = player }
    }
    placePoster(self)
    CATransaction.commit()
  }

  private func resolveURL() -> URL? {
    guard !source.isEmpty else { return nil }
    if !isBundled {
      if source.hasPrefix("app:/") {
        return ExactAppFiles(home: NSHomeDirectory(), mac: nil).url(source)
      }
      guard let url = URL(string: source), let scheme = url.scheme?.lowercased(),
        scheme == "https" || scheme == "http", url.host?.isEmpty == false
      else { return nil }
      return url
    }
    var rel = source.trimmingCharacters(in: .whitespacesAndNewlines)
    while rel.hasPrefix("./") { rel.removeFirst(2) }
    while rel.hasPrefix("/") { rel.removeFirst() }
    guard ["mp4", "m4v", "mov"].contains((rel as NSString).pathExtension.lowercased())
    else { return nil }
    return ExactAppFiles.bundledMedia(rel, in: Bundle.main.bundleURL)
  }

  private func installForegroundObserverIfNeeded() {
    guard foregroundObserver == nil else { return }
    foregroundObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.willEnterForegroundNotification,
      object: nil,
      queue: .main
    ) { [weak self] _ in
      // AVKit owns transport state while its controls are active. The authored default
      // does not track a pause made with the system controls.
      guard let self, self.controls == nil, !self.isPaused, !self.waitsForPlay,
        !videoFloats(self),
        let player = self.player, !self.isAtEnd(),
        !MediaPlayback.videoPolicy
          || player.audiovisualBackgroundPlaybackPolicy != .continuesIfPossible
      else { return }
      player.play()
    }
  }

  private func rebuildPlayer(flags: UInt32, seekTo: CMTime?, notify: Bool) {
    unload()
    guard let url = resolveURL() else { return watchVideo(self, nil, source, nil) }
    installPlayer(url, flags: flags, seekTo: seekTo, notify: notify)
  }

  /// A finished item is exactly at its end. An unknown duration compares as not a number.
  private func isAtEnd(within slack: Double = 0) -> Bool {
    if let rests = partRests(self) { return rests }
    guard let item = player?.currentItem else { return false }
    return item.duration.seconds > 0 && item.currentTime().seconds >= item.duration.seconds - slack
  }

  private func seek(
    _ player: AVQueuePlayer, to time: CMTime, notify: Bool = false, deferUntilReady: Bool = false
  ) {
    let time = withinPart(self, time)
    seekID &+= 1
    let item = player.currentItem
    let waiting = (notify || deferUntilReady) && item?.status != .readyToPlay
    let goal = waiting ? time : cutGoal(Optional(player), time)
    pendingSeek = (goal, waiting ? nil : item, notify)
    videoMoves(self, arrived: false, seeked: false)
    guard let item, !waiting else { return }
    guard item.status == .readyToPlay else {
      // An internal move during loading needs no completion.
      pendingSeek = nil
      player.seek(to: goal, toleranceBefore: .zero, toleranceAfter: .zero)
      partArrived(self)
      return
    }
    player.seek(to: goal, toleranceBefore: .zero, toleranceAfter: .zero) {
      [weak self, seekID] finished in
      DispatchQueue.main.async {
        // Clearing currentTime lets the app ask for the same time again.
        guard let self, self.seekID == seekID, let item = self.pendingSeek?.item else { return }
        self.pendingSeek = nil
        guard self.player?.currentItem === item else { return }
        partArrived(self)
        videoMoves(self, arrived: true, seeked: notify && finished)
        guard self.playsAfterSeek, !self.isPaused else { return }
        self.playsAfterSeek = false
        self.player?.play()
        self.ensurePlaybackAudioSessionIfAudible()
      }
    }
  }

  var fullScreen = false { didSet { updateResolution() } }
  var floating = false { didSet { updateResolution() } }

  func updateResolution() {
    guard let item = player?.currentItem else { return }
    setResolution(item, picture: item.presentationSize)
  }

  private func setResolution(_ item: AVPlayerItem, picture: CGSize) {
    resolution.update(
      item, box: bounds.size, scale: traitCollection.displayScale,
      fit: fit, picture: picture, inline: !fullScreen && !floating, looper: looper)
  }

  func resumeOrdinaryVideo() {
    if let player { requeue(player, keepTime: true) }
  }

  func finishVideoStart(_ queue: AVQueuePlayer, _ item: AVPlayerItem) {
    fillQueue(queue, item)
    watchVideo(self, queue, source, looper)
    ensurePlaybackAudioSessionIfAudible()
  }

  private func fillQueue(_ queuePlayer: AVQueuePlayer, _ item: AVPlayerItem) {
    setResolution(item, picture: .zero)
    // Keep a finished item available for replay and let the system transport show Play.
    queuePlayer.actionAtItemEnd = isLooping ? .advance : .pause
    if isLooping {
      resolution.template = item
      looper = AVPlayerLooper(player: queuePlayer, templateItem: item)
    } else {
      queuePlayer.insert(item, after: nil)
    }
  }

  /// Replaces the items for another `loop`. The player keeps its speed, sound and play state, which
  /// the person can have changed in the system controls.
  private func requeue(_ player: AVQueuePlayer, keepTime: Bool) {
    guard let url = resolveURL() else { return }
    let target = resumeAt
    let time = target ?? player.currentTime()
    let notify = target != nil && pendingSeek?.notify == true
    looper?.disableLooping()
    looper = nil
    player.removeAllItems()
    fillQueue(player, AVPlayerItem(url: url))
    watchVideo(self, player, source, looper)
    if keepTime && time.isNumeric { seek(player, to: time, notify: notify, deferUntilReady: true) }
    // The end of the last seek went with its item.
    if playsAfterSeek {
      playsAfterSeek = false
      player.play()
    }
  }

  private func installPlayer(_ url: URL, flags: UInt32 = 0, seekTo: CMTime?, notify: Bool = false) {
    let pending = startCuts(self, url) ?? startVideo(self, url, flags)
    let queuePlayer = pending ?? AVQueuePlayer()
    if pending == nil { fillQueue(queuePlayer, AVPlayerItem(url: url)) }
    queuePlayer.isMuted = isMuted
    queuePlayer.volume = volume
    // `play()` starts at this speed.
    queuePlayer.defaultRate = authoredRate
    player = queuePlayer
    enterPart(self, queuePlayer)
    watchVideo(self, queuePlayer, source, looper)
    updatePlayback(queuePlayer, layoutChanged: true)
    currentItemObserver = queuePlayer.observe(\.currentItem, options: [.initial, .new]) {
      [weak self] player, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player === player else { return }
        self.observeItem(player.currentItem)
      }
    }
    installForegroundObserverIfNeeded()
    if playsPart(self) || seekTo != nil { seek(queuePlayer, to: seekTo ?? .zero, notify: notify) }
    if !isPaused { queuePlayer.play() }
    if continuesInBackground { story.follow(queuePlayer) }
  }

  func ensurePlaybackAudioSessionIfAudible() {
    guard isAudiblyPlaying else {
      audioSessionActivated = false
      return
    }
    guard !audioSessionActivated else { return }
    let session = AVAudioSession.sharedInstance()
    do {
      try session.setCategory(.playback, options: MediaPlayback.mix ? [.mixWithOthers] : [])
      try session.setActive(true)
      audioSessionActivated = true
    } catch {
      NSLog("Could not configure video playback: %@", error.localizedDescription)
    }
  }
}

// The overload for SceneVideoView is linked only for plans with native controls.
@MainActor
private func presentVideoControls<T: UIView>(
  _ host: T, _ current: UIViewController?, _ player: AVPlayer?, _ picture: AVPlayerLayer
) -> UIViewController? { nil }

@MainActor private func forgetPoster<T: UIView>(_: T, keepingDisplay: Bool = false) {}
@MainActor private func placePoster<T: UIView>(_: T) {}
@MainActor private func movePoster<T: UIView>(_: T) {}

// VideoReports.swift replaces these in an app that handles a playback event of a video.
@MainActor
private func watchVideo<T: UIView>(_: T, _: AVPlayer?, _: String, _: AVPlayerLooper?) {}
@MainActor private func unwatchVideo<T: UIView>(_: T) {}
@MainActor private func videoMoves<T: UIView>(_: T, arrived: Bool, seeked: Bool) {}

// VideoCuts.swift supplies these when the app queues cuts.
@MainActor private func forgetCuts<T>(_: T) {}
private func cancelCuts<T>(_: T) {}
@MainActor private func takeCuts<T>(_: T, _ source: String, _: UInt32) -> (String, Bool) {
  (source, false)
}
@MainActor private func cutPosition<T>(_: T) -> (time: CMTime, notify: Bool)? { nil }
@MainActor private func startCuts<T>(_: T, _: URL) -> AVQueuePlayer? { nil }
@MainActor private func cutGoal<T>(_: T, _ time: CMTime, moving: Bool = true) -> CMTime { time }

// VideoPart.swift replaces these in an app that plays a part of a video.
@MainActor private func takePart<T: UIView>(_: T, _ raw: String, _: UInt32) -> String { raw }
@MainActor private func forgetPart<T: UIView>(_: T) {}
@MainActor private func playsPart<T: UIView>(_: T) -> Bool { false }
@MainActor private func enterPart<T: UIView>(_: T, _: AVPlayer?) {}
@MainActor private func changePart<T: UIView>(_: T, paused: Bool) -> (
  start: Double, goesOn: Bool
)? { nil }
@MainActor private func withinPart<T: UIView>(_: T, _ time: CMTime) -> CMTime { time }
@MainActor private func partArrived<T: UIView>(_: T) {}
@MainActor private func partRests<T: UIView>(_: T) -> Bool? { nil }

// VideoPicture.swift replaces these in an app that can float a video.
@MainActor private func videoFloats<T: UIView>(_: T) -> Bool { false }

@MainActor private func shareVideoRates<T, U>(_: T, _: U) {}

extension SessionView {
  @inline(__always) private func syncPoster<T>(_: T, _: UInt32, _: UInt32) {}
  @inline(__always) private func reportVideo<T>(_: T, _: UInt32) {}
  @inline(__always) private func readyPicture<T>(_: T, _: UInt32, _: UInt32) {}
  @inline(__always) private func keepsPicture<T>(_: T) -> Bool { false }
  @inline(__always) private func detachPicture<T>(_: T) {}
  @inline(__always) private func floatVideo<T>(_: T?) {}

  func syncVideoFace(_ id: UInt32) {
    guard let snapshot = snapshot,
      let view = views[id] as? SceneVideoView
    else { return }
    let row: ExactSceneVideoMedia? = snapshot.row(id, .videomedia)
    let source =
      row == nil
      ? ""
      : stringBytes {
        exact_snapshot_side_text(snapshot.raw, SceneTable.videomedia.rawValue, UInt64(id), $0)
      }
    shareVideoRates(view, self)
    reportVideo(view, id)
    readyPicture(view, id, row?.flags ?? 0)
    view.configure(
      source: source,
      flags: row?.flags ?? 1,
      fit: row?.fit ?? 0,
      label: snapshot.name(id),
      volume: row?.volume ?? 1,
      rate: row?.rate ?? 1,
      position: row?.position ?? -1,
      viewport: (snapshot.node(id)?.frame.size ?? .zero, traitCollection.displayScale))
    syncPoster(view, id, row?.fit ?? 0)
    view.ensurePlaybackAudioSessionIfAudible()
  }

  func clipVideoCorners(_ id: UInt32, _ layer: CALayer?) {
    let hasClipRect: Bool = (snapshot?.row(id, .cliprect) as ExactSceneClipRect?) != nil
    (views[id] as? SceneVideoView)?.clipCorners(from: layer, hasClipRect: hasClipRect)
  }

  func retireVideoView(_ view: UIView, keepingDisplay: Bool) {
    guard let video = view as? SceneVideoView, !keepsPicture(video) else { return }
    video.stop(keepingDisplay: keepingDisplay)
  }

  func resetRecycledVideoView(_ view: UIView) {
    guard let video = view as? SceneVideoView else { return }
    detachPicture(video)
    video.resetRecycledVideo()
  }

  func disposeAllVideoViews() {
    floatVideo(nil as UInt32?)
    for view in views.values { (view as? SceneVideoView)?.stop() }
  }
}
