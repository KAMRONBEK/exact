import AVFoundation
import AppKit
import Foundation
import QuartzCore

/// Native macOS `<video>` player view (`LLP 1042`, `LLP 1252` Slice 3, `P9` opt-in, `P12` session-owned).
/// Hosts an `AVPlayerLayer` sublayer preserving `object-fit` `fill`, `contain`, `cover`, `none`,
/// and `scale-down`, and loading bundled `.mp4`, `.m4v` and `.mov` from `Contents/Resources/`.
/// A plan that can show `controls` links AVKit's inline transport through `Links.swift`.
final class SceneVideoView: NSView, MacBorderSurface {
  var edgeLayers: MacBorderLayers?

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
    updateResolution()
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
    updateResolution()
  }
  var nodeId: UInt32
  var incarnation: UInt64 = 1
  let playerLayer = AVPlayerLayer()
  let snapshotStillLayer = CALayer()
  private(set) var player: AVQueuePlayer?
  /// AVKit's player view while the video shows native controls.
  var controls: NSView?
  var disabled = false
  var pointerNone = false
  private(set) var resolution = VideoResolution()
  private var looper: AVPlayerLooper? {
    didSet { if looper == nil { resolution.template = nil } }
  }
  private var currentItemObserver: NSKeyValueObservation?
  private var statusObserver: NSKeyValueObservation?
  private var sizeObserver: NSKeyValueObservation?
  /// A seek waits for the first item, then belongs to that pass until it completes.
  var pendingSeek: (time: CMTime, item: AVPlayerItem?, notify: Bool)?
  /// Where a seek that still runs will arrive.
  var resumeAt: CMTime? {
    guard let pendingSeek, pendingSeek.item == nil || pendingSeek.item === player?.currentItem
    else { return nil }
    return pendingSeek.time
  }
  private(set) var seekID: UInt64 = 0
  /// Play was asked for at the end. AVPlayer stays stopped if a second seek replaces the rewind
  /// while it plays, so playback starts when the last seek is done.
  private var playsAfterSeek = false
  private(set) var source = ""
  private struct Playback {
    var flags: UInt32 = 0b101  // paused, muted
    var fit: UInt32 = 0
    var volume: Float = 1
    var rate: Float = 1
    /// The second in `currentTime`, or -1 without one.
    var position: Float = -1
    var showsControls: Bool { flags & (1 << 5) != 0 }
    var paused: Bool { flags & 1 != 0 }
    var looping: Bool { flags & (1 << 1) != 0 }
    var muted: Bool { flags & (1 << 2) != 0 }
    var bundled: Bool { flags & (1 << 4) != 0 }
  }
  private var playback = Playback()
  var authoredRate: Float { playback.rate }
  private var resolvedAssetURL: URL?
  private var boxPaint: ExactScenePaint?
  private var boxDark: Bool?
  private var lastLabel: String?
  var axHidden: Bool = false

  private static let noActions: [String: any CAAction] = Dictionary(
    uniqueKeysWithValues: [
      "position", "bounds", "frame", "contents", "contentsGravity", "videoGravity",
    ].map { ($0, NSNull()) })

  init(nodeId: UInt32, frame: NSRect = .zero) {
    self.nodeId = nodeId
    super.init(frame: frame)
    wantsLayer = true
    layer?.masksToBounds = true
    setAccessibilityRole(.group)
    snapshotStillLayer.contentsGravity = .resizeAspect
    snapshotStillLayer.actions = Self.noActions
    playerLayer.videoGravity = .resizeAspect
    playerLayer.frame = bounds
    playerLayer.actions = Self.noActions
    layer?.addSublayer(snapshotStillLayer)
    layer?.addSublayer(playerLayer)
  }

  required init?(coder: NSCoder) { preconditionFailure("create SceneVideoView programmatically") }

  // AppKit releases the transport's view with this one.
  deinit { releasePlayer() }

  override var isFlipped: Bool { true }
  // The picture passes clicks through. AVKit's transport takes its own.
  override func hitTest(_ point: NSPoint) -> NSView? {
    disabled || pointerNone ? nil : controls?.hitTest(convert(point, from: superview))
  }

  func resetForRecycle(newId: UInt32) {
    nodeId = newId
    incarnation &+= 1
    stopPlayback()
    resolution = VideoResolution()
    forgetPart(self)
    source = ""
    resolvedAssetURL = nil
    boxPaint = nil
    boxDark = nil
    lastLabel = nil
    applyBoxChrome()
    playback = Playback()
    axHidden = false
    setAccessibilityLabel(nil)
    setAccessibilityIdentifier("")
    appearance = nil
  }

  func stopPlayback() {
    forgetPoster(self)
    forgetCuts(self)
    unwatchVideo(self)
    releasePlayer()
    placePicture()
  }

  private func releasePlayer() {
    cancelVideoStart(player)
    cancelCuts(player)
    currentItemObserver?.invalidate()
    currentItemObserver = nil
    statusObserver = nil
    sizeObserver?.invalidate()
    sizeObserver = nil
    looper?.disableLooping()
    looper = nil
    player?.pause()
    player?.removeAllItems()
    playerLayer.player = nil
    player = nil
    enterPart(self, nil)
    pendingSeek = nil
    playsAfterSeek = false
    snapshotStillLayer.contents = nil
  }

  func configure(
    source: String, flags: UInt32, fit: UInt32, label: String, paint: ExactScenePaint? = nil,
    volume: Float = 1, rate: Float = 1, position: Float = -1, viewport: (CGSize, CGFloat)? = nil
  ) {
    resolution.snapshot = viewport
    defer { resolution.snapshot = nil }
    let paintChanged = !macPaintMatches(boxPaint, paint)
    boxPaint = paint
    if paintChanged || boxDark != macViewIsDark(self) { applyBoxChrome() }
    if lastLabel != label {
      lastLabel = label
      setAccessibilityLabel(label.isEmpty ? nil : label)
    }
    let (raw, cutsChanged) = takeCuts(self, source, flags)
    let source = takePart(self, raw, flags)
    let previous = playback
    playback = Playback(
      flags: playsPart(self) ? flags & ~2 : flags, fit: fit, volume: volume, rate: rate,
      position: position)
    let layoutChanged = previous.fit != fit || previous.showsControls != playback.showsControls
    let fileChanged =
      !self.source.utf8.elementsEqual(source.utf8) || previous.bundled != playback.bundled
    let sourceChanged = cutsChanged || fileChanged
    let positioned = position >= 0 && previous.position != position
    let place = cutsChanged && !fileChanged && !positioned ? cutPosition(self) : nil
    if sourceChanged {
      if fileChanged { forgetPoster(self) }
      self.source = source
      rebuildPlayer()
    } else if previous.looping != playback.looping && !preparingVideo(player) {
      if playsPart(self), player?.currentItem != nil {
        looper?.disableLooping()
        looper = nil
        watchVideo(self, player, source, nil)
      } else {
        requeue()
      }
    }
    if sourceChanged || layoutChanged { updateVideoLayout() }
    // The transport owns play state and volume between authored changes.
    guard let player else { return }
    if sourceChanged || previous.muted != playback.muted { player.isMuted = playback.muted }
    if sourceChanged || previous.volume != volume { player.volume = volume }
    if sourceChanged || previous.rate != rate {
      player.defaultRate = rate
      if player.rate != 0 { player.rate = rate }
    }
    let part =
      sourceChanged ? nil : changePart(self, paused: playback.paused || previous.paused)
    if let place {
      seek(to: place.time, notify: place.notify)
    } else if fileChanged ? position > 0 : positioned {
      seek(to: Double(position))
    } else if let part {
      movePoster(self)
      seek(to: part.start, notify: false)
    }
    if sourceChanged || previous.paused != playback.paused {
      playsAfterSeek = false
      if playback.paused {
        player.pause()
      } else if pendingSeek == nil, let item = player.currentItem,
        partRests(self)
          ?? (cutCapped(player) || (item.duration.isNumeric && item.currentTime() >= item.duration))
      {
        playsAfterSeek = true
        seek(to: .zero, on: item)
      } else {
        player.play()
      }
    } else if part?.goesOn == true {
      playsAfterSeek = true
    }
  }

  private func applyBoxChrome() {
    guard let layer else { return }
    let dark = macViewIsDark(self)
    boxDark = dark
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    applySurfacePaint(boxPaint, dark: dark, clampRadius: true)
    if !layer.masksToBounds { layer.masksToBounds = true }
  }

  /// Populate `snapshotStillLayer` synchronously with the current (or first) decoded video frame
  /// before `NSView.cacheDisplay` runs, since macOS `AVPlayerLayer` IOSurface frames are not
  /// captured by software `cacheDisplay` (`Wave 5c V1`).
  func prepareForSnapshot() {
    applyBoxChrome()
    guard let url = resolvedAssetURL, url.isFileURL else {
      snapshotStillLayer.contents = nil
      return
    }
    let asset = player?.currentItem?.asset ?? AVURLAsset(url: url)
    let gen = AVAssetImageGenerator(asset: asset)
    gen.appliesPreferredTrackTransform = true
    gen.requestedTimeToleranceBefore = .zero
    gen.requestedTimeToleranceAfter = CMTime(seconds: 0.25, preferredTimescale: 600)
    let at = player?.currentTime() ?? .zero
    let targetTime = at.isValid && at.isNumeric && at.seconds > 0 ? at : .zero
    if let cg = try? gen.copyCGImage(at: targetTime, actualTime: nil) {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      snapshotStillLayer.contents = cg
      updateVideoLayout()
      CATransaction.commit()
    }
  }

  private func resolveURL() -> URL? {
    guard !source.isEmpty else { return nil }
    if !playback.bundled {
      if source.hasPrefix("app:/") {
        let mac = (Bundle.main.bundleIdentifier ?? "", NSTemporaryDirectory())
        return ExactAppFiles(home: NSHomeDirectory(), mac: mac).url(source)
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
    guard let resources = Bundle.main.resourceURL else { return nil }
    return ExactAppFiles.bundledMedia(rel, in: resources)
  }

  private func observeItem(_ item: AVPlayerItem?) {
    statusObserver = nil
    sizeObserver?.invalidate()
    sizeObserver = nil
    guard let item else { return }
    updateResolution()
    statusObserver = item.observe(\.status, options: [.initial, .new]) { [weak self] observed, _ in
      DispatchQueue.main.async {
        guard let self, self.player?.currentItem === observed, observed.status == .readyToPlay,
          let pending = self.pendingSeek, pending.item == nil
        else { return }
        self.seek(to: pending.time, on: observed, notify: pending.notify)
      }
    }
    sizeObserver = item.observe(\.presentationSize, options: [.initial, .new]) { [weak self] _, _ in
      DispatchQueue.main.async { self?.updateVideoLayout() }
    }
  }

  private func rebuildPlayer() {
    releasePlayer()
    placePicture()
    resolvedAssetURL = resolveURL()
    guard let url = resolvedAssetURL else { return watchVideo(self, nil, source, nil) }
    let pending = startCuts(self, url) ?? startVideo(self, url, playback.flags)
    let queuePlayer = pending ?? AVQueuePlayer()
    if pending == nil { fillQueue(queuePlayer, AVPlayerItem(url: url)) }
    player = queuePlayer
    enterPart(self, queuePlayer)
    if playsPart(self) { seek(to: .zero, on: queuePlayer.currentItem) }
    watchVideo(self, queuePlayer, source, looper)
    currentItemObserver = queuePlayer.observe(\.currentItem, options: [.initial, .new]) {
      [weak self] qPlayer, _ in
      DispatchQueue.main.async {
        guard let self, self.player === qPlayer else { return }
        self.observeItem(qPlayer.currentItem)
      }
    }
  }

  /// Moves the player each time it is asked.
  func seek(to seconds: Double, notify: Bool = true) {
    seek(to: CMTime(seconds: max(0, seconds), preferredTimescale: 600), notify: notify)
  }

  private func seek(to time: CMTime, notify: Bool) {
    if notify { movePoster(self) }
    guard let player else { return }
    seek(to: time, on: player.currentItem, notify: notify)
    videoMoves(self, arrived: false, seeked: false)
  }

  private func seek(to time: CMTime, on item: AVPlayerItem?, notify: Bool = false) {
    let time = withinPart(self, time)
    seekID &+= 1
    let item = notify && item?.status != .readyToPlay ? nil : item
    let goal = item == nil ? time : cutGoal(player, time)
    pendingSeek = (goal, item, notify)
    guard let item else { return }
    item.seek(to: goal, toleranceBefore: .zero, toleranceAfter: .zero) {
      [weak self, seekID] finished in
      DispatchQueue.main.async {
        guard let self, self.seekID == seekID, let item = self.pendingSeek?.item else { return }
        self.pendingSeek = nil
        guard self.player?.currentItem === item else { return }
        partArrived(self)
        videoMoves(self, arrived: true, seeked: notify && finished)
        guard self.playsAfterSeek else { return }
        self.playsAfterSeek = false
        self.player?.play()
      }
    }
  }

  static func displayScale(_ window: NSWindow?) -> CGFloat {
    window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
  }

  var fullScreen = false { didSet { updateResolution() } }
  var floating = false { didSet { updateResolution() } }

  func updateResolution() {
    guard let item = player?.currentItem else { return }
    setResolution(item, picture: item.presentationSize)
  }

  private func setResolution(_ item: AVPlayerItem, picture: CGSize) {
    resolution.update(
      item, box: bounds.size, scale: Self.displayScale(window),
      fit: playback.fit, picture: picture, inline: !fullScreen && !floating, looper: looper)
  }

  func resumeOrdinaryVideo() {
    requeue()
  }

  func finishVideoStart(_ queue: AVQueuePlayer, _ item: AVPlayerItem) {
    fillQueue(queue, item)
    watchVideo(self, queue, source, looper)
  }

  private func fillQueue(_ queuePlayer: AVQueuePlayer, _ item: AVPlayerItem) {
    // Keep a finished item so that the transport can replay it.
    queuePlayer.actionAtItemEnd = playback.looping ? .advance : .pause
    setResolution(item, picture: .zero)
    if playback.looping {
      resolution.template = item
      looper = AVPlayerLooper(player: queuePlayer, templateItem: item)
    } else {
      queuePlayer.insert(item, after: nil)
    }
  }

  /// Keep the live player's rate, mute and volume while the looper replaces its items.
  private func requeue() {
    guard let player, let url = resolvedAssetURL else { return }
    let target = resumeAt
    let time = target ?? player.currentTime()
    if time.isNumeric {
      seek(to: time, on: nil, notify: target != nil && pendingSeek?.notify == true)
    }
    looper?.disableLooping()
    looper = nil
    player.removeAllItems()
    fillQueue(player, AVPlayerItem(url: url))
    watchVideo(self, player, source, looper)
  }

  override func layout() {
    super.layout()
    if boxPaint != nil { applyBoxChrome() }
    updateVideoLayout()
  }

  func updateVideoLayout() {
    let item = player?.currentItem
    let natural = item?.presentationSize ?? .zero
    if let item { setResolution(item, picture: natural) }
    let hasIntrinsic =
      natural.width > 0 && natural.height > 0 && natural.width.isFinite && natural.height.isFinite
    // none centers the natural picture and clips it to bounds. scale-down centers it if it fits.
    let fits = natural.width <= bounds.width && natural.height <= bounds.height
    let unscaled = playback.fit == 4 || (playback.fit == 5 && hasIntrinsic && fits)
    let size = unscaled && hasIntrinsic ? natural : bounds.size
    let frame = CGRect(
      x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2,
      width: size.width, height: size.height)
    if playerLayer.frame != frame { playerLayer.frame = frame }
    if snapshotStillLayer.frame != bounds { snapshotStillLayer.frame = bounds }
    let (gravity, stillGravity): (AVLayerVideoGravity, CALayerContentsGravity) =
      switch playback.fit {
      case 1: (.resize, .resize)
      case 3: (.resizeAspectFill, .resizeAspectFill)
      default: (.resizeAspect, unscaled ? .center : .resizeAspect)
      }
    if playerLayer.videoGravity != gravity { playerLayer.videoGravity = gravity }
    if snapshotStillLayer.contentsGravity != stillGravity {
      snapshotStillLayer.contentsGravity = stillGravity
    }
    placePicture()
  }

  /// Give the picture to AVKit's view while it shows controls and take it back afterwards.
  private func placePicture() {
    defer { placePoster(self) }
    presentMacVideoControls(self, playback.showsControls)
    guard controls == nil, let layer else {
      // AVKit's view lies below this layer's sublayers, where a still would cover it.
      snapshotStillLayer.contents = nil
      return
    }
    if playerLayer.superlayer !== layer {
      layer.insertSublayer(playerLayer, above: snapshotStillLayer)
    }
    if playerLayer.player !== player { playerLayer.player = player }
  }

  override func accessibilityChildren() -> [Any]? {
    axHidden || disabled ? [] : super.accessibilityChildren()
  }

  override func isAccessibilityEnabled() -> Bool { !disabled }

  override func isAccessibilityElement() -> Bool {
    !axHidden && !(accessibilityLabel() ?? "").isEmpty
  }
}

@MainActor private func forgetPoster<T: NSView>(_: T) {}
@MainActor private func placePoster<T: NSView>(_: T) {}
@MainActor private func movePoster<T: NSView>(_: T) {}

// VideoReports.swift replaces these in an app that handles a playback event of a video.
@MainActor private func watchVideo<T: NSView>(
  _: T, _: AVPlayer?, _: String, _: AVPlayerLooper?
) {}
@MainActor private func unwatchVideo<T: NSView>(_: T) {}
@MainActor private func videoMoves<T: NSView>(_: T, arrived: Bool, seeked: Bool) {}

// VideoCuts.swift supplies these when the app queues cuts.
@MainActor private func forgetCuts<T>(_: T) {}
private func cancelCuts<T>(_: T) {}
@MainActor private func takeCuts<T>(_: T, _ source: String, _: UInt32) -> (String, Bool) {
  (source, false)
}
@MainActor private func cutPosition<T>(_: T) -> (time: CMTime, notify: Bool)? { nil }
@MainActor private func startCuts<T>(_: T, _: URL) -> AVQueuePlayer? { nil }
@MainActor private func cutCapped<T>(_: T) -> Bool { false }
@MainActor private func cutGoal<T>(_: T, _ time: CMTime) -> CMTime { time }

// VideoPart.swift replaces these in an app that plays a part of a video.
@MainActor private func takePart<T: NSView>(_: T, _ raw: String, _: UInt32) -> String { raw }
@MainActor private func forgetPart<T: NSView>(_: T) {}
@MainActor private func playsPart<T: NSView>(_: T) -> Bool { false }
@MainActor private func enterPart<T: NSView>(_: T, _: AVPlayer?) {}
@MainActor private func changePart<T: NSView>(_: T, paused: Bool) -> (
  start: Double, goesOn: Bool
)? { nil }
@MainActor private func withinPart<T: NSView>(_: T, _ time: CMTime) -> CMTime { time }
@MainActor private func partRests<T: NSView>(_: T) -> Bool? { nil }
@MainActor private func partArrived<T: NSView>(_: T) {}
