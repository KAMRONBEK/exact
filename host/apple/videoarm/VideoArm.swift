// @ref LLP 1042. An AVPlayer and native presentation survive every layout/keyboard change.
// The media session (LLP 1098) is NowPlaying.swift's, compiled into this arm.
import Foundation
import AVFoundation
import AVKit
#if os(macOS)
import AppKit
private typealias PlatformView = NSView
private typealias PlatformImageView = NSImageView
#else
import UIKit
private typealias PlatformView = UIView
private typealias PlatformImageView = UIImageView
#endif
public typealias VideoCallback = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void
public typealias VideoConfiguring = @convention(c) (UnsafeMutableRawPointer?, UnsafeMutableRawPointer?) -> Void

private final class VideoContainer: PlatformView {
    weak var arm: VideoArm?
    #if os(macOS)
    override var isFlipped: Bool { true }
    override func layout() { super.layout(); arm?.layout() }
    #else
    override func layoutSubviews() { super.layoutSubviews(); arm?.layout() }
    override func willMove(toWindow newWindow: UIWindow?) {
        // Release the old controller before UIKit checks a reparented route's subtree
        arm?.detach()
        super.willMove(toWindow: newWindow)
    }
    override func didMoveToWindow() { super.didMoveToWindow(); arm?.attach() }
    #endif
}

#if os(iOS) || os(tvOS)
private final class VideoLayerView: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
    var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
}
#endif

#if os(iOS)
/// AVKit's video overlay hides its controls in an audio element's 54-point
/// box. UIKit controls keep an audio-only player usable at that size.
private final class AudioControls: UIView {
    weak var arm: VideoArm?
    let toggle = UIButton(type: .system)
    let position = UISlider()
    let remaining = UILabel()

    init(arm: VideoArm) {
        self.arm = arm
        super.init(frame: .zero)
        toggle.addTarget(self, action: #selector(playPause), for: .touchUpInside)
        position.isContinuous = false
        position.accessibilityLabel = NSLocalizedString("Playback position", comment: "Audio scrubber")
        position.addTarget(self, action: #selector(scrub), for: .valueChanged)
        remaining.font = .monospacedDigitSystemFont(ofSize: UIFont.preferredFont(forTextStyle: .caption1).pointSize, weight: .regular)
        remaining.textColor = .secondaryLabel
        remaining.textAlignment = .right
        remaining.isAccessibilityElement = false
        addSubview(toggle)
        addSubview(position)
        addSubview(remaining)
        refresh()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let buttonWidth = min(44, bounds.width)
        let labelWidth = min(52, max(0, bounds.width - buttonWidth))
        toggle.frame = CGRect(x: 0, y: 0, width: buttonWidth, height: bounds.height)
        remaining.frame = CGRect(x: bounds.width - labelWidth, y: 0, width: labelWidth, height: bounds.height)
        position.frame = CGRect(x: buttonWidth + 4, y: 0, width: max(0, bounds.width - buttonWidth - labelWidth - 12), height: bounds.height)
    }

    func refresh() {
        guard let arm else { return }
        let playing = arm.player.timeControlStatus != .paused
        toggle.setImage(UIImage(systemName: playing ? "pause.fill" : "play.fill"), for: .normal)
        toggle.accessibilityLabel = playing ? NSLocalizedString("Pause", comment: "Audio control") : NSLocalizedString("Play", comment: "Audio control")
        toggle.isEnabled = arm.player.currentItem?.status == .readyToPlay
        let duration = arm.sessionDuration
        let finite = duration.isFinite && duration > 0
        position.isEnabled = toggle.isEnabled && finite
        position.maximumValue = finite ? Float(duration) : 1
        let elapsed = max(0, arm.seconds)
        if !position.isTracking { position.value = finite ? Float(elapsed) : 0 }
        remaining.text = finite ? "−" + Self.time(max(0, duration - elapsed)) : "–:––"
        position.accessibilityValue = finite ? "\(Self.time(elapsed)) / \(Self.time(duration))" : nil
    }

    private static func time(_ seconds: Double) -> String {
        let value = Int(seconds.rounded(.down))
        return String(format: "%d:%02d", value / 60, value % 60)
    }

    @objc private func playPause() { arm?.togglePlayPause(); refresh() }
    @objc private func scrub() { arm?.seek(Double(position.value)); refresh() }
}
#endif

/// One parsed asset per unchanged local file (LLP 1042): a feed that repeats a
/// source makes each new item from it instead of opening and inspecting the
/// file again. A remote source is always its own asset; a failed item's asset
/// is dropped. The file's size and modification time are part of the key, so
/// a replaced file is a new asset.
private enum SharedAssets {
    static let cache: NSCache<NSString, AVURLAsset> = { let c = NSCache<NSString, AVURLAsset>(); c.countLimit = 16; return c }()
    static func key(_ url: URL) -> NSString? {
        guard url.isFileURL else { return nil }
        var info = stat()
        guard stat(url.path, &info) == 0 else { return nil }
        return "\(info.st_size) \(info.st_mtimespec.tv_sec).\(info.st_mtimespec.tv_nsec) \(url.path)" as NSString
    }
    static func asset(_ url: URL) -> AVURLAsset {
        guard let key = key(url) else { return AVURLAsset(url: url) }
        if let asset = cache.object(forKey: key) { return asset }
        let asset = AVURLAsset(url: url)
        cache.setObject(asset, forKey: key)
        return asset
    }
    static func forget(_ url: URL) { if let key = key(url) { cache.removeObject(forKey: key) } }
}

public typealias VideoPlacement = @convention(c) (UnsafeMutableRawPointer?, Double, Double, Double, Double, UnsafeMutablePointer<Double>?) -> Void

private final class VideoArm: NSObject, NowPlayingPlayer {
    /// A queue player: with loop it runs on into a copy of the item queued
    /// behind it (`queueLoop`).
    let player = AVQueuePlayer()
    var placement: VideoPlacement?
    var configuringHook: VideoConfiguring?
    let container = VideoContainer(frame: .zero)
    let poster = PlatformImageView(frame: .zero)
    var positionedPicture: AVPlayerLayer?
    var positionedObservation: NSKeyValueObservation?
    weak var pictureOverlay: PlatformView?
    var nativeFullscreen = false
    #if os(macOS)
    let presentation = AVPlayerView(frame: .zero)
    /// The full-screen window `requestFullscreen` opened, while it shows.
    var fullscreen: FullscreenWindow?
    #else
    var controller: AVPlayerViewController?
    var inline: VideoLayerView?
    /// The full-screen presentation `requestFullscreen` made, while it shows.
    var fullscreen: FullscreenPlayer?
    #if os(iOS)
    private var floatingController: AVPlayerViewController?
    var audioControls: AudioControls?
    var presentation: UIView? { audioControls ?? controller?.view ?? inline }
    #else
    var presentation: UIView? { controller?.view ?? inline }
    #endif
    #endif
    let context: UnsafeMutableRawPointer?
    let callback: VideoCallback
    var props: [String: String] = [:]
    var observations: [NSKeyValueObservation] = []
    var playerObservations: [NSKeyValueObservation] = []
    var notifications: [NSObjectProtocol] = []
    var tick: Any?
    var lastError: String?
    var invalidated = false
    var generation = 0
    /// The item followed (`follow`). When the player's current item is
    /// another, the queue has moved on to a loop's copy.
    var watched: AVPlayerItem?
    var posterGeneration = 0
    /// HTML's show-poster flag, cleared: playback or a seek has begun since
    /// the source loaded. The poster still shows until the presentation has
    /// a frame to show instead (`frameReady`).
    var posterDismissed = false
    var displayObservations: [NSKeyValueObservation] = []
    var pendingSeek: Double?
    /// A source waiting for the box to have a size (`loadSource`).
    var sizedLoad: (asset: AVURLAsset, url: URL)?
    /// The new item's bound until its first variant is chosen, and the read
    /// of the playlist's variants it comes from (`makeItem`).
    var startBound: CGSize?
    var variantRead: Task<Void, Never>?
    /// A seek in flight: HTML's official playback position, which `currentTime`
    /// reads at once, while AVPlayer still reports where it was (jukebox F20).
    var seekTarget: Double?
    var seeks = 0
    /// Whether the current item reached readyToPlay: a failure before it is
    /// HTML's "source not supported", one after it a network or decode error.
    var itemReady = false
    var hdrItem = false
    var hdrTask: Task<Void, Never>?
    var naturalSize = CGSize.zero
    var wantsPlay = false {
        didSet {
            #if os(iOS)
            if !wantsPlay { mayContinueAfterHome = false }
            #endif
        }
    }
    /// The item played to its end (HTML's "ended playback"): the next play
    /// starts it over, as HTML's play() does (LLP 1042 §8: a sound effect
    /// replays by asking to play again).
    var atEnd = false
    var lastPaused = true
    var lastTimeStatus = AVPlayer.TimeControlStatus.paused
    var playingReported = false
    var observedTimebase: CMTimebase?
    var timebaseNotifications: [NSObjectProtocol] = []
    /// The playback rate last reported by `ratechange` (HTML's playbackRate):
    /// starting and pausing change the player's rate, not this.
    var reportedRate: Float = 1
    /// The volume and muting last reported by `volumechange`: AVPlayer's KVO
    /// also fires when a value is set to what it was (the web's never does).
    var reportedVolume: (Float, Bool) = (1, false)
    /// The media events the node handles. Only these, and state snapshots,
    /// cross the ABI, as the web glue sends only handled events.
    var listeners: Set<String> = []
    /// AVKit's own Now Playing publication, off while a claimant owns the
    /// media session (LLP 1098 D7); a controller made later, inline or full
    /// screen, takes it.
    var avkitPublishes = true

    init(context: UnsafeMutableRawPointer?, callback: @escaping VideoCallback) {
        self.context = context; self.callback = callback
        super.init()
        container.arm = self
        #if os(macOS)
        container.wantsLayer = true; container.layer?.masksToBounds = true
        presentation.player = player
        presentation.delegate = self
        poster.imageScaling = .scaleAxesIndependently
        #else
        container.clipsToBounds = true
        poster.contentMode = .scaleToFill
        poster.isUserInteractionEnabled = false
        #endif
        #if os(macOS)
        container.addSubview(presentation)
        #endif
        container.addSubview(poster)
        poster.isHidden = true
        #if os(macOS)
        displayObservations = [presentation.observe(\.isReadyForDisplay, options: [.new]) { [weak self] _, _ in self?.displayReadinessChanged() }]
        #endif
        playerObservations = [
            player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, change in
                guard let self else { return }
                self.timeStatusChanged(change.newValue ?? player.timeControlStatus, generation: self.generation)
            },
            player.observe(\.rate, options: [.new]) { [weak self] _, _ in self?.rateChanged() },
            player.observe(\.volume, options: [.new]) { [weak self] _, _ in self?.volumeChanged() },
            player.observe(\.isMuted, options: [.new]) { [weak self] _, _ in self?.volumeChanged() },
            // A loop comes round when the queue moves on to the copy.
            player.observe(\.currentItem, options: [.new]) { [weak self] _, _ in
                DispatchQueue.main.async { [weak self] in self?.advanced() }
            }
        ]
        #if os(iOS)
        NotificationCenter.default.addObserver(self, selector: #selector(backgrounded), name: UIApplication.didEnterBackgroundNotification, object: nil)
        #endif
        NowPlaying.shared.joined(self)
    }
    /// The periodic observer serves `timeupdate` handlers and inline audio
    /// controls; `state` reads the time from the player when asked.
    func updateTick() {
        var wants = listeners.contains("timeupdate")
        #if os(iOS)
        wants = wants || audioControls != nil && bool("controls")
        #endif
        wants = wants && !invalidated
        if wants && tick == nil {
            tick = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.25, preferredTimescale: 600), queue: .main) { [weak self] _ in
                // A seek in flight reports its own time when it lands.
                guard let self, !self.invalidated, self.seekTarget == nil else { return }
                #if os(iOS)
                self.audioControls?.refresh()
                #endif
                self.emit("timeupdate", payload: String(self.seconds))
            }
        } else if !wants, let tick {
            player.removeTimeObserver(tick); self.tick = nil
        }
    }
    #if os(iOS)
    private var continuesVideo: Bool {
        props["audiovisualBackgroundPlaybackPolicy"] == "continuesIfPossible"
            && VideoBackgroundPlayback.configured && !player.isMuted && player.volume > 0
    }

    private let backgroundTracks = VideoBackgroundPlayback()
    private var mayContinueAfterHome = false
    private var backgroundPolicyApplies: Bool { props["semanticTag"] != "audio" && floatingController == nil }

    private enum BackgroundEvent { case home, pictureInPictureStopped, update }
    @objc private func backgrounded() { backgroundPolicy(.home) }

    private func backgroundPolicy(_ event: BackgroundEvent = .update) {
        guard !invalidated, backgroundPolicyApplies else { return }
        let background = event == .home || UIApplication.shared.applicationState == .background
        let continues = continuesVideo
        if background && event != .update {
            mayContinueAfterHome = continues && player.timeControlStatus == .playing
                && backgroundTracks.hasAudio(player.currentItem)
            if !mayContinueAfterHome {
                wantsPlay = false
                // AVFoundation's automatic pause on Home cannot cover a later PiP exit.
                if event != .home || !VideoBackgroundPlayback.willPauseAtHome(player) { player.pause() }
            }
        } else if background && mayContinueAfterHome && !continues {
            sessionPause()
        }
        let allow = continues && (!background || mayContinueAfterHome)
        set(\.audiovisualBackgroundPlaybackPolicy, allow ? .continuesIfPossible : .pauses)
    }
    #endif

    func volumeChanged() {
        guard Thread.isMainThread else { DispatchQueue.main.async { [weak self] in self?.volumeChanged() }; return }
        let now = (player.volume, player.isMuted)
        guard !invalidated, now != reportedVolume else { return }
        reportedVolume = now
        #if os(iOS)
        backgroundPolicy()
        #endif
        emit("volumechange")
    }
    func rateChanged() {
        guard Thread.isMainThread else { DispatchQueue.main.async { [weak self] in self?.rateChanged() }; return }
        let rate = player.rate
        guard !invalidated, rate != 0, rate != reportedRate else { return }
        reportedRate = rate
        emit("ratechange")
    }
    /// The position, read from the item's timebase rather than
    /// `player.currentTime()`, which every report reads on main: a sample of
    /// the Bluesky clone (2026-10-09) showed main waiting on a lock inside
    /// `-[AVPlayerItem currentTime]` during a fling of autoplaying videos.
    /// The timebase read takes locks too, but a shorter path (unmeasured
    /// under that load; QUEUE). The two agree because the arm never schedules
    /// a start (`setRate(_:time:atHostTime:)`), where `currentTime()` holds
    /// the start position while the timebase advances to it from earlier.
    /// No item is at zero, as before.
    var seconds: Double {
        if let seekTarget { return seekTarget }
        let s = player.currentItem?.timebase.map { CMTimebaseGetTime($0).seconds } ?? 0
        return s.isFinite ? s : 0
    }
    func bool(_ name: String, _ fallback: Bool = false) -> Bool { props[name].map { $0 == "true" } ?? fallback }
    func number(_ name: String, _ fallback: Double) -> Double { props[name].flatMap(Double.init) ?? fallback }
    var rate: Float { Float(number("playbackRate", 1)) }
    var renderer: String {
        #if os(macOS)
        return "AVKit"
        #else
        #if os(iOS)
        if audioControls != nil { return "UIKit" }
        #endif
        return controller != nil ? "AVKit" : inline != nil ? "AVPlayerLayer" : "AVPlayer"
        #endif
    }
    var isFullscreen: Bool { fullscreen != nil }
    var snapshot: [String: Any] {
        let duration = player.currentItem?.duration.seconds ?? .nan
        var state: [String: Any] = ["currentTime": seconds, "duration": duration.isFinite ? duration as Any : NSNull(),
                "playing": player.timeControlStatus == .playing, "paused": player.rate == 0, "muted": player.isMuted, "volume": player.volume,
                "playbackRate": player.rate, "readyState": player.currentItem?.status == .readyToPlay ? 4 : 0,
                "videoWidth": naturalSize.width, "videoHeight": naturalSize.height,
                "error": (lastError ?? player.currentItem?.error?.localizedDescription).map { $0 as Any } ?? NSNull(),
                "src": props["src"] ?? "", "renderer": renderer, "generation": generation, "fullscreen": isFullscreen,
                "poster": poster.image == nil ? "none" : poster.isHidden ? "hidden" : "shown", "frameReady": frameReady,
                // @ref LLP 1100 D11
                "hdr": hdrItem, "eligibleForHDR": AVPlayer.eligibleForHDRPlayback,
                "dynamicRange": props["dynamicRangeLimit"] ?? "no-limit",
                "appliedDynamicRange": appliedDynamicRange]
        #if os(iOS)
        state["pictureInPicture"] = floatingController != nil
        #endif
        return state.merging(fullscreenReport) { $1 }
    }
    func emit(_ event: String = "snapshot", payload: String = "") {
        guard !invalidated else { return }
        // KVO and AVFoundation completion delivery are serialized onto main before crossing the ABI.
        guard Thread.isMainThread else {
            DispatchQueue.main.async { [weak self] in self?.emit(event, payload: payload) }; return
        }
        if Self.moves.contains(event) { NowPlaying.shared.moved(self) }
        guard event == "snapshot" || listeners.contains(event) else { return }
        send(["event": event, "payload": payload])
    }
    /// One message to ExactKit, with the state snapshot and this player's media session.
    func send(_ message: [String: Any]) {
        var message = message
        var state = snapshot
        state["session"] = NowPlaying.shared.report(self)
        message["state"] = state
        guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        data.withUnsafeBytes { callback(context, $0.bindMemory(to: UInt8.self).baseAddress, data.count) }
    }
    /// The reports that move the published position or state (LLP 1098 D4).
    static let moves: Set<String> = ["loadedmetadata", "durationchange", "play", "pause", "ratechange", "seeked", "ended"]

    // MARK: - the media session (LLP 1098; NowPlaying.swift)
    var sessionProps: [String: String] { props }
    var sessionPaused: Bool { player.timeControlStatus == .paused }
    /// HTML's duration: a live item's is infinite, an unknown one NaN.
    var sessionDuration: Double {
        guard let item = player.currentItem else { return .nan }
        return item.status == .readyToPlay && item.duration.isIndefinite ? .infinity : item.duration.seconds
    }
    var sessionElapsed: Double { seconds }
    var sessionRate: Double { Double(rate) }
    /// A remote play is a person's: ExactKit latches it over the visibility threshold (D3).
    func sessionPlay() {
        guard !invalidated else { return }
        send(["remote": "play"])
        wantsPlay = true
        loadIfNeeded()
        if lastError == nil { play() }
    }
    func sessionPause() { guard !invalidated else { return }; wantsPlay = false; player.pause() }
    func sessionAction(_ name: String, payload: String) { emit(name, payload: payload) }
    func sessionAVKitPublishes(_ on: Bool) {
        avkitPublishes = on
        #if os(macOS)
        presentation.updatesNowPlayingInfoCenter = on
        #elseif os(iOS)
        controller?.updatesNowPlayingInfoCenter = on
        fullscreen?.updatesNowPlayingInfoCenter = on
        #endif
    }
    /// `error`'s payload is a stable code, never AVFoundation's text (jukebox
    /// F6): the web glue's (media-glue.js) MediaError words, `invalid-value`
    /// for a number out of range. The text stays in `state.media`.
    func fail(_ code: String, _ message: String) {
        guard !invalidated else { return }
        lastError = message
        emit("error", payload: code)
    }
    static func code(_ error: Error?, ready: Bool) -> String {
        guard ready else { return "src-not-supported" }
        var next = error as NSError?
        while let current = next {
            if current.domain == NSURLErrorDomain { return "network" }
            next = current.userInfo[NSUnderlyingErrorKey] as? NSError
        }
        return "decode"
    }
    func timeStatusChanged(_ status: AVPlayer.TimeControlStatus, generation token: Int) {
        guard Thread.isMainThread else {
            DispatchQueue.main.async { [weak self] in self?.timeStatusChanged(status, generation: token) }; return
        }
        guard !invalidated, generation == token else { return }
        #if os(iOS)
        if status == .paused, player.timeControlStatus == .paused { mayContinueAfterHome = false }
        audioControls?.refresh()
        #endif
        let paused = status == .paused
        if paused != lastPaused { lastPaused = paused; emit(paused ? "pause" : "play"); if !paused { NowPlaying.shared.played(self) } }
        if status != lastTimeStatus {
            lastTimeStatus = status
            if status == .playing { posterDismissed = true; showPoster() }
            else { playingReported = false }
            if status == .waitingToPlayAtSpecifiedRate { emit("waiting") }
        }
        observePlaybackClock()
        playbackClockChanged()
    }
    /// AVPlayer's `.playing` can precede the item's clock by hundreds of
    /// milliseconds. Core Media's effective rate includes its source clocks;
    /// observing it leaves the 250 ms timeupdate observer unchanged.
    func observePlaybackClock() {
        guard let timebase = player.currentItem?.timebase, observedTimebase !== timebase else { return }
        clearPlaybackClock()
        observedTimebase = timebase
        let token = generation
        timebaseNotifications = [kCMTimebaseNotification_EffectiveRateChanged, kCMTimebaseNotification_TimeJumped].map { name in
            NotificationCenter.default.addObserver(forName: Notification.Name(name as String), object: timebase, queue: nil) { [weak self] _ in
                let advancing = CMTimebaseGetEffectiveRate(timebase) > 0
                // Core Media can post while holding a lock AVKit needs on
                // main. A notification queue of .main waits and deadlocks.
                DispatchQueue.main.async {
                    guard let self, !self.invalidated, self.generation == token,
                          self.observedTimebase === timebase else { return }
                    self.playbackClockChanged(advancing)
                }
            }
        }
    }
    func playbackClockChanged(_ advancing: Bool? = nil) {
        guard !invalidated, let timebase = observedTimebase, player.currentItem?.timebase === timebase else { return }
        guard advancing ?? (CMTimebaseGetEffectiveRate(timebase) > 0) else { playingReported = false; return }
        guard !playingReported, player.timeControlStatus == .playing, seekTarget == nil,
              player.currentItem?.status == .readyToPlay, !atEnd else { return }
        playingReported = true
        emit("playing")
    }
    func clearPlaybackClock() {
        timebaseNotifications.forEach(NotificationCenter.default.removeObserver)
        timebaseNotifications.removeAll()
        observedTimebase = nil
        playingReported = false
    }
    func update(_ values: [String: String]) {
        let old = props
        props = values
        listeners = Set((values["exactListeners"] ?? "").split(separator: " ").map(String.init))
        updateTick()
        let changed = { (name: String) in old[name] != values[name] }
        for (name, min, max) in [("volume", 0.0, 1.0), ("playbackRate", 0.25, 4.0), ("currentTime", 0.0, Double.greatestFiniteMagnitude), ("preferredPeakBitRate", 0.0, Double.greatestFiniteMagnitude), ("preferredForwardBufferDuration", 0.0, Double.greatestFiniteMagnitude)] {
            if let text = props[name], let value = Double(text), value.isFinite, value >= min, value <= max { continue }
            if props[name] != nil { fail("invalid-value", "Invalid \(name)"); props.removeValue(forKey: name) }
        }
        if let text = props["preferredMaximumResolution"], Self.resolution(text) == nil {
            fail("invalid-value", "Invalid preferredMaximumResolution"); props.removeValue(forKey: "preferredMaximumResolution")
        }
        #if os(macOS)
        presentation.controlsStyle = bool("controls") ? .inline : .none
        presentation.showsFullScreenToggleButton = !(props["controlslist"] ?? "").split(separator: " ").contains("nofullscreen")
        presentation.showsSharingServiceButton = false
        presentation.showsTimecodes = bool("showsTimecodes")
        presentation.allowsPictureInPicturePlayback = props["semanticTag"] != "audio" && !bool("disablepictureinpicture") && bool("allowsPictureInPicturePlayback", true)
        presentation.allowsVideoFrameAnalysis = bool("allowsVideoFrameAnalysis", true)
        #else
        configurePresentation()
        controller?.showsPlaybackControls = bool("controls")
        controller?.allowsPictureInPicturePlayback = props["semanticTag"] != "audio" && !bool("disablepictureinpicture") && bool("allowsPictureInPicturePlayback", true)
        // tvOS playback is always full screen and has no inline PiP or frame analysis.
        #if !os(tvOS)
        controller?.canStartPictureInPictureAutomaticallyFromInline = bool("canStartPictureInPictureAutomaticallyFromInline")
        controller?.entersFullScreenWhenPlaybackBegins = props["semanticTag"] != "audio" && bool("entersFullScreenWhenPlaybackBegins", !bool("playsinline"))
        controller?.exitsFullScreenWhenPlaybackEnds = bool("exitsFullScreenWhenPlaybackEnds")
        #endif
        controller?.requiresLinearPlayback = bool("requiresLinearPlayback")
        #if !os(tvOS)
        controller?.allowsVideoFrameAnalysis = bool("allowsVideoFrameAnalysis", true)
        #endif
        #endif
        // Each setter is a command to the media server and a KVO event; only a
        // changed value is sent.
        set(\.isMuted, bool("muted"))
        set(\.volume, Float(number("volume", 1)))
        set(\.allowsExternalPlayback, !bool("disableremoteplayback") && !(props["controlslist"] ?? "").split(separator: " ").contains("noremoteplayback"))
        set(\.automaticallyWaitsToMinimizeStalling, bool("automaticallyWaitsToMinimizeStalling", true))
        set(\.preventsDisplaySleepDuringVideoPlayback, bool("preventsDisplaySleepDuringVideoPlayback", true))
        // HTML's loop starts over at the end without pausing (no pause, play
        // or ended). The queue advances into the item's copy; a seek to the
        // start instead leaves an audible gap.
        set(\.actionAtItemEnd, bool("loop") ? .advance : .pause)
        if changed("poster") { loadPoster(keepExisting: !changed("src")) }
        if changed("dynamicRangeLimit") { applyDynamicRange() }
        if changed("src") {
            wantsPlay = props["paused"].map { $0 == "false" } ?? bool("autoplay")
            loadSource()
        }
        if changed("paused"), let value = props["paused"] {
            wantsPlay = value == "false"
            if wantsPlay {
                loadIfNeeded()
                if lastError == nil { play() }
            } else { player.pause() }
        }
        if changed("playbackRate") {
            if rate != reportedRate { reportedRate = rate; emit("ratechange") }
            if player.rate != 0 { player.rate = rate }
        }
        if changed("currentTime"), props["currentTime"] != nil { seek(number("currentTime", 0)) }
        // `load(id)`: the source again, as a changed `src` loads it (a retry
        // after an error, or a file written since); `fastSeek(id, seconds)`
        // seeks each time, to the exact time, which HTML's approximate-for-
        // speed allows (podcast F8, F18). Each is a numbered request.
        if changed("exactLoad"), props["exactLoad"] != nil {
            wantsPlay = props["paused"].map { $0 == "false" } ?? bool("autoplay")
            loadSource()
        }
        if changed("exactSeek"), let request = props["exactSeek"]?.split(separator: " ").last.flatMap({ Double($0) }) {
            if request.isFinite, request >= 0 { seek(request) } else { fail("invalid-value", "Invalid fastSeek") }
        }
        #if os(iOS)
        backgroundPolicy()
        #endif
        configureItem()
        queueLoop()
        if let error = props["sourceError"], error != old["sourceError"] { fail("src-not-supported", error) }
        applyAccessibility()
        layout()
        NowPlaying.shared.updated(self)
        // The driver's `tap … mediasession` (LLP 1098 D10): `<n> <action> [seconds]`,
        // the command target's own path, its status reported back at once.
        if changed("exactRemote"), let request = props["exactRemote"] {
            let parts = request.split(separator: " ").map(String.init)
            let status: String
            if parts.count < 2 { status = "unreadable" }
            else if NowPlaying.shared.owner !== self { status = "notOwner" }
            else {
                switch NowPlaying.shared.perform(parts[1], seconds: parts.count > 2 ? Double(parts[2]) : nil) {
                case .success: status = "success"
                case .noActionableNowPlayingItem: status = "noOwner"
                default: status = "commandFailed"
                }
            }
            send(["remoteResult": ["n": parts.first ?? "", "status": status]])
        }
        emit()
    }
    func set<Value: Equatable>(_ key: ReferenceWritableKeyPath<AVQueuePlayer, Value>, _ value: Value) {
        if player[keyPath: key] != value { player[keyPath: key] = value }
    }
    /// The props' item settings, on `next` before the player has it, else on
    /// every item in the queue: a loop's waiting copy plays with them too.
    /// Only a changed value is set, as setting one on an item that is
    /// playing interrupts its sound.
    func configureItem(_ next: AVPlayerItem? = nil) {
        let peak = number("preferredPeakBitRate", 0), buffer = number("preferredForwardBufferDuration", 0)
        let pitch: AVAudioTimePitchAlgorithm = bool("preservesPitch", true) ? .spectral : .varispeed
        // @ref LLP 1042.000 D1, D2 — unset, AVFoundation's own cap by the
        // presenter's size applies; the author's bound is under it.
        // The start bound is a variant within the author's bound (`boundedItem`).
        let resolution = startBound ?? props["preferredMaximumResolution"].flatMap(Self.resolution) ?? .zero
        for item in next.map({ [$0] }) ?? player.items() {
            if item.preferredPeakBitRate != peak { item.preferredPeakBitRate = peak }
            if item.preferredForwardBufferDuration != buffer { item.preferredForwardBufferDuration = buffer }
            if item.preferredMaximumResolution != resolution { item.preferredMaximumResolution = resolution }
            if item.audioTimePitchAlgorithm != pitch { item.audioTimePitchAlgorithm = pitch }
        }
    }
    /// HLS's `<width>x<height>` (RFC 8216 §4.3.4.2), as the compiler checks a literal.
    static func resolution(_ text: String) -> CGSize? {
        let parts = text.split(separator: "x", omittingEmptySubsequences: false)
        guard parts.count == 2, parts.allSatisfy({ !$0.isEmpty && $0.allSatisfy(\.isASCII) && $0.allSatisfy(\.isNumber) }),
              let width = UInt32(parts[0]), let height = UInt32(parts[1]), width > 0, height > 0 else { return nil }
        return CGSize(width: Int(width), height: Int(height))
    }
    func loadIfNeeded() {
        // A first-variant read or the first layout already owns the next
        // item. A simultaneous play request must keep its configured asset.
        if player.currentItem == nil, sizedLoad == nil, variantRead == nil, lastError == nil { loadSource() }
    }
    func loadSource() {
        generation += 1
        sizedLoad = nil; startBound = nil
        variantRead?.cancel(); variantRead = nil
        clearPlaybackClock()
        hdrTask?.cancel(); hdrTask = nil
        hdrItem = false
        lastError = nil
        observations.removeAll()
        notifications.forEach(NotificationCenter.default.removeObserver)
        notifications.removeAll()
        player.removeAllItems()
        watched = nil
        naturalSize = .zero
        itemReady = false; seekTarget = nil; atEnd = false
        posterDismissed = false; showPoster()
        pendingSeek = props["currentTime"].flatMap(Double.init)
        guard let source = props["src"], !source.isEmpty, let url = URL(string: source) else { return }
        makeItem(url)
    }
    /// The source's item, given to the player. The hatch runs before any
    /// asset properties are loaded, which can choose an HLS rendition.
    func makeItem(_ url: URL) {
        let asset: AVURLAsset
        if props["hatch"] != nil, let configuringHook {
            let configuration: NSMutableDictionary = ["url": url]
            configuringHook(context, Unmanaged.passUnretained(configuration).toOpaque())
            asset = configuration["asset"] as? AVURLAsset ?? SharedAssets.asset(url)
        } else {
            asset = SharedAssets.asset(url)
        }
        // AVFoundation leaves local HLS items unknown without reporting an error;
        // isPlayable also returns true for them on iOS.
        if asset.url.isFileURL, ["m3u8", "m3u"].contains(asset.url.pathExtension.lowercased()) {
            fail("src-not-supported", "Local HLS playlists are not supported; use MP4 or an HTTP(S) playlist URL")
            return
        }
        guard bool("startsOnFirstEligibleVariant"), props["semanticTag"] != "audio" else { return giveItem(asset) }
        guard !container.bounds.isEmpty else {
            // The box has no size until the node is laid out. Past that turn
            // the start is AVFoundation's (a video with no box loads, as
            // HTML's does).
            sizedLoad = (asset, url)
            let token = generation
            DispatchQueue.main.async { [weak self] in
                guard let self, !self.invalidated, self.generation == token, self.sizedLoad?.asset === asset else { return }
                self.sizedLoad = nil; self.giveItem(asset)
            }
            return
        }
        boundedItem(asset)
    }
    /// @ref LLP 1042.000 D3 — AVFoundation's first eligible variant does not
    /// weigh the view (measured, §2), so the listed
    /// start is bounded by the variant the view needs, from the playlist's
    /// variants on the asset the player then plays, until the first choice.
    /// No bound, no flag: a playlist that cannot be read or lists no sizes,
    /// or `object-fit: none`, starts where AVFoundation starts it.
    func boundedItem(_ asset: AVURLAsset) {
        let token = generation
        variantRead = Task { @MainActor [weak self] in
            let variants = (try? await asset.load(.variants)) ?? []
            guard let self, !Task.isCancelled, !self.invalidated, self.generation == token else { return }
            self.variantRead = nil
            let author = self.props["preferredMaximumResolution"].flatMap(Self.resolution)
            let sizes = variants.compactMap { $0.videoAttributes?.presentationSize }
                .filter { size in author.map { size.width <= $0.width && size.height <= $0.height } ?? true }
            let bound = self.neededVariant(sizes)
            self.giveItem(asset, bound: bound, first: bound != nil)
        }
    }
    /// The smallest of `sizes` that is at least the picture `object-fit`
    /// makes of it in this box, in device pixels (the rule AVFoundation's
    /// own choice follows on iOS, LLP 1042.000 §2); else the largest.
    /// `scale-down` is `contain`'s, the largest picture it can show. None
    /// for `none`, an empty box or no sizes.
    func neededVariant(_ sizes: [CGSize]) -> CGSize? {
        #if os(macOS)
        let scale = container.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 1
        #else
        let scale = container.window?.screen.scale ?? container.traitCollection.displayScale
        #endif
        let box = CGSize(width: container.bounds.width * scale, height: container.bounds.height * scale)
        let fit = props["objectFit"] ?? "fill"
        guard fit != "none", box.width > 0, box.height > 0 else { return nil }
        let usable = sizes.filter { $0.width > 0 && $0.height > 0 }.sorted { $0.width * $0.height < $1.width * $1.height }
        let fills = { (size: CGSize) -> Bool in
            switch fit {
            case "fill": return size.width >= box.width && size.height >= box.height
            case "cover": return max(box.width / size.width, box.height / size.height) <= 1
            default: return min(box.width / size.width, box.height / size.height) <= 1
            }
        }
        return usable.first(where: fills) ?? usable.last
    }
    func giveItem(_ asset: AVURLAsset, bound: CGSize? = nil, first: Bool = false) {
        // preload is a hint: AVKit may prepare an item so its native Play control works.
        #if os(iOS)
        if VideoBackgroundPlayback.configured, props["semanticTag"] != "audio" { backgroundTracks.prepare(asset) }
        #endif
        let item = AVPlayerItem(asset: asset)
        // Read only before the item's first variant choice.
        item.startsOnFirstEligibleVariant = first
        startBound = bound
        configureItem(item)
        player.replaceCurrentItem(with: item)
        follow(item)
        if wantsPlay { play() }
    }
    /// Follows the item the player now plays, the source's own or a loop's
    /// copy: its status, size, end and clock. What the source reports once
    /// (its metadata, `canplay`, HDR) comes from its first item's readiness.
    func follow(_ item: AVPlayerItem) {
        let token = generation
        watched = item
        observations = [item.observe(\.status, options: [.initial, .new]) { [weak self, weak item] _, _ in
            DispatchQueue.main.async {
                guard let self, let item, !self.invalidated, self.generation == token, self.watched === item else { return }
                if item.status == .failed {
                    self.clearPlaybackClock()
                    if let url = (item.asset as? AVURLAsset)?.url { SharedAssets.forget(url) }
                    self.fail(Self.code(item.error, ready: self.itemReady), item.error?.localizedDescription ?? "Media could not be loaded")
                }
                guard item.status == .readyToPlay else { return }
                self.naturalSize = item.presentationSize
                if !self.itemReady {
                    self.itemReady = true
                    // The first variant is chosen: after it, AVFoundation's own.
                    if self.startBound != nil { self.startBound = nil; self.configureItem() }
                    self.loadHDR(item, generation: token)
                    self.emit(self.listeners.contains("loadedmetadata") ? "loadedmetadata" : "snapshot")
                    if item.duration.seconds.isFinite { self.emit("durationchange", payload: String(item.duration.seconds)) }
                    self.emit("canplay")
                }
                if let time = self.pendingSeek { self.pendingSeek = nil; self.seek(time) }
                if self.wantsPlay { self.play() }
                self.observePlaybackClock()
                self.playbackClockChanged()
                self.queueLoop()
                self.layout()
            }
        }, item.observe(\.presentationSize, options: [.new]) { [weak self] item, _ in
            DispatchQueue.main.async { [weak self] in
                guard let self, !self.invalidated, self.generation == token else { return }
                self.naturalSize = item.presentationSize; self.layout(); self.emit()
            }
        }]
        notifications.forEach(NotificationCenter.default.removeObserver)
        notifications = [NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main) { [weak self, weak item] _ in
            guard let self, let item, !self.invalidated, self.generation == token else { return }
            // With loop the queue has moved on to the copy (`advanced`).
            guard !self.bool("loop"), self.player.currentItem === item else { return }
            // HTML's end without loop: `pause`, then `ended` (AVPlayer's
            // own pause arrives after this notification; it is the same one).
            self.wantsPlay = false; self.atEnd = true
            if !self.lastPaused { self.lastPaused = true; self.emit("pause") }
            self.emit("ended")
        }]
        observePlaybackClock()
    }
    /// The player's current item changed. When the queue has moved on to a
    /// loop's copy, which already plays from the start, this follows it and
    /// reports the jump to the start as a seek, as Chrome reports a loop. It
    /// follows the copy even when `loop` was switched off since, so the
    /// copy's end is reported. A queue that ran dry at the end (no copy was
    /// ready) starts the source over.
    func advanced() {
        guard !invalidated, watched != nil else { return }
        guard let current = player.currentItem else {
            if !(props["src"] ?? "").isEmpty { loadSource() }
            return
        }
        guard current !== watched else { return }
        follow(current)
        queueLoop()
        emit("seeking"); emit("seeked"); emit("timeupdate", payload: String(seconds))
    }
    /// With loop, keeps one copy of the current item queued behind it, so
    /// the queue (`actionAtItemEnd` `.advance`) runs on into it with no gap.
    /// The copy is made once the item is ready, when its start bound is
    /// gone. Without loop, removes any copy.
    func queueLoop() {
        let waiting = player.items().dropFirst()
        guard let current = player.currentItem, bool("loop") else { waiting.forEach(player.remove); return }
        guard waiting.isEmpty, current.status == .readyToPlay, startBound == nil else { return }
        let copy = AVPlayerItem(asset: current.asset)
        configureItem(copy)
        player.insert(copy, after: current)
    }
    func play() {
        #if os(iOS)
        if backgroundPolicyApplies, UIApplication.shared.applicationState == .background, !(continuesVideo && mayContinueAfterHome) {
            sessionPause()
            return
        }
        #endif
        player.defaultRate = rate
        if atEnd { atEnd = false; seek(0) }
        player.play()
    }
    /// The remote's Play/Pause (tvOS): play when paused, else pause, as a
    /// native control does; `play` and `pause` report it to the app.
    func togglePlayPause() {
        guard !invalidated, player.currentItem != nil else { return }
        if player.timeControlStatus == .paused { wantsPlay = true; play() } else { wantsPlay = false; player.pause() }
    }
    func seek(_ time: Double) {
        guard player.currentItem?.status == .readyToPlay else { pendingSeek = time; return }
        posterDismissed = true; showPoster()
        seekTarget = time; seeks += 1; atEnd = false
        playingReported = false
        emit("seeking")
        let token = generation, mine = seeks
        player.seek(to: CMTime(seconds: time, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] completed in
            DispatchQueue.main.async {
                // A seek another replaced completes unfinished; the last one lands.
                guard let self, !self.invalidated, self.generation == token, mine == self.seeks else { return }
                self.seekTarget = nil
                guard completed else { return }
                #if os(iOS)
                self.audioControls?.refresh()
                #endif
                self.emit("seeked"); self.emit("timeupdate", payload: String(self.seconds))
                self.playbackClockChanged()
            }
        }
    }
    /// Whether the presentation has the item's first frame to show.
    var frameReady: Bool {
        if let positionedPicture { return positionedPicture.isReadyForDisplay }
        #if os(macOS)
        return presentation.isReadyForDisplay
        #else
        return controller?.isReadyForDisplay ?? inline?.playerLayer.isReadyForDisplay ?? false
        #endif
    }
    /// The poster shows until playback or a seek has begun and a frame is
    /// ready to replace it, as a page's does: hidden when playback begins,
    /// it left a blank box for the 50 ms to 1 s AVPlayer takes to draw.
    func showPoster() {
        poster.isHidden = poster.image == nil || posterDismissed && frameReady
    }
    /// The poster's place by `object-fit`, as the video's frames take it
    /// (the container clips): a poster drawn to fit while the video covers
    /// would jump as the first frame replaced it.
    var posterFrame: CGRect {
        let bounds = container.bounds
        guard let size = poster.image?.size, size.width > 0, size.height > 0, bounds.width > 0, bounds.height > 0 else { return bounds }
        return placed(size, in: bounds)
    }
    func placed(_ natural: CGSize, in box: CGRect) -> CGRect {
        guard let placement else { return box }
        var rect = [Double](repeating: 0, count: 4)
        rect.withUnsafeMutableBufferPointer { placement(context, natural.width, natural.height, box.width, box.height, $0.baseAddress) }
        return CGRect(x: box.minX + rect[0], y: box.minY + rect[1], width: rect[2], height: rect[3])
    }
    func displayReadinessChanged() {
        guard Thread.isMainThread else { DispatchQueue.main.async { [weak self] in self?.displayReadinessChanged() }; return }
        guard !invalidated else { return }
        showPoster()
    }
    /// An HDR poster is decoded with its gain map: UIKit's reader must be
    /// asked; `NSImage` keeps it (LLP 1100 D11). A remote one is fetched
    /// through the shared HTTP cache; either is decoded here, off the main
    /// thread.
    func loadPoster(keepExisting: Bool = false) {
        posterGeneration += 1
        let token = posterGeneration
        guard let source = props["poster"], let url = URL(string: source) else { poster.image = nil; poster.isHidden = true; return }
        if !keepExisting { poster.image = nil; poster.isHidden = true }
        let show: (Data?) -> Void = { [weak self] data in
            #if !os(macOS)
            let image = data.flatMap { data -> UIImage? in
                var configuration = UIImageReader.Configuration()
                configuration.prefersHighDynamicRange = true
                configuration.preparesImagesForDisplay = true
                return UIImageReader(configuration: configuration).image(data: data)
            }
            #else
            let image = data.flatMap { NSImage(data: $0) }
            #endif
            DispatchQueue.main.async {
                guard let self, !self.invalidated, self.posterGeneration == token else { return }
                guard let image else { self.poster.image = nil; self.poster.isHidden = true; return }
                self.poster.image = image
                self.poster.frame = self.posterFrame
                self.applyDynamicRange()
                self.showPoster()
            }
        }
        if url.isFileURL {
            DispatchQueue.global(qos: .userInitiated).async { show(try? Data(contentsOf: url)) }
        } else {
            URLSession.shared.dataTask(with: url) { data, response, _ in
                show((response as? HTTPURLResponse).map { (200..<300).contains($0.statusCode) } == true ? data : nil)
            }.resume()
        }
    }

    /// Snapshots read only the cached flag: unloaded track properties can wait on the network.
    func loadHDR(_ item: AVPlayerItem, generation token: Int) {
        hdrTask = Task { @MainActor [weak self] in
            var hdr = false
            if let tracks = try? await item.asset.loadTracks(withMediaType: .video) {
                for track in tracks {
                    if let characteristics = try? await track.load(.mediaCharacteristics), characteristics.contains(.containsHDRVideo) {
                        hdr = true
                        break
                    }
                }
            }
            guard !Task.isCancelled, let self, !self.invalidated, self.generation == token else { return }
            self.hdrTask = nil
            self.hdrItem = hdr
            self.emit()
        }
    }

    /// Read the presentation objects, so diagnostics can catch a missed update.
    var appliedDynamicRange: [String: String] {
        var result: [String: String] = [:]
        #if os(iOS) || os(tvOS)
        if #available(iOS 26, tvOS 26, *), let layer = inline?.playerLayer {
            let range = layer.preferredDynamicRange
            result["layer"] = range == .standard ? "standard" : range == .constrainedHigh ? "constrained" : "no-limit"
        }
        #endif
        #if os(iOS) || os(macOS)
        if #available(iOS 26, macOS 26, *) {
            #if os(iOS)
            if let controller {
                let range = controller.preferredDisplayDynamicRange
                result["controller"] = range == .standard ? "standard" : range == .constrainedHigh ? "constrained" : "no-limit"
            }
            #else
            let range = presentation.preferredDisplayDynamicRange
            result["controller"] = range == .standard ? "standard" : range == .constrainedHigh ? "constrained" : "no-limit"
            #endif
        }
        #endif
        return result
    }

    /// `dynamic-range-limit` on the poster, AVKit's player and the inline
    /// layer (LLP 1100 D11). Before iOS/macOS 26 AVKit has no range control.
    func applyDynamicRange() {
        let limit = props["dynamicRangeLimit"] ?? "no-limit"
        if #available(iOS 26, tvOS 26, macOS 26, *), let positionedPicture {
            positionedPicture.preferredDynamicRange = limit == "standard" ? .standard : limit == "constrained" ? .constrainedHigh : .high
        }
        #if !os(macOS)
        let image: UIImage.DynamicRange = limit == "standard" ? .standard : limit == "constrained" ? .constrainedHigh : .high
        #else
        let image: NSImage.DynamicRange = limit == "standard" ? .standard : limit == "constrained" ? .constrainedHigh : .high
        #endif
        if poster.preferredImageDynamicRange != image { poster.preferredImageDynamicRange = image }
        #if os(iOS) || os(tvOS)
        if let layer = inline?.playerLayer {
            if #available(iOS 26, tvOS 26, *) {
                let wanted: CALayer.DynamicRange = limit == "standard" ? .standard : limit == "constrained" ? .constrainedHigh : .high
                if layer.preferredDynamicRange != wanted { layer.preferredDynamicRange = wanted }
            } else {
                #if os(iOS)
                layer.wantsExtendedDynamicRangeContent = limit != "standard"
                #endif
            }
        }
        #endif
        // tvOS has no AVKit range preference.
        #if os(iOS) || os(macOS)
        if #available(iOS 26, macOS 26, *) {
            let range: AVDisplayDynamicRange = limit == "standard" ? .standard : limit == "constrained" ? .constrainedHigh : .high
            #if os(iOS)
            if let controller, controller.preferredDisplayDynamicRange != range { controller.preferredDisplayDynamicRange = range }
            #else
            if presentation.preferredDisplayDynamicRange != range { presentation.preferredDisplayDynamicRange = range }
            #endif
        }
        #endif
    }
    #if os(iOS) || os(tvOS)
    /// A video without `controls` uses the native player layer, as Chrome's
    /// `<video>` without controls draws no UI (LLP 1042 §7 A): PiP and frame
    /// analysis select AVKit only when set by name, since without controls or
    /// automatic start PiP cannot be reached. Enabling a controller feature
    /// promotes the same player; an existing controller remains its owner
    /// until this node is destroyed.
    private func configurePresentation() {
        guard props["src"] != nil || presentation != nil else { return }
        // An `audio` has no picture to take full screen or to picture in
        // picture. Its inline controls are UIKit on iOS (LLP 1042 §8).
        let audio = props["semanticTag"] == "audio"
        #if os(iOS)
        if audio {
            if audioControls == nil && bool("controls") {
                let controls = AudioControls(arm: self)
                audioControls = controls
                container.insertSubview(controls, belowSubview: poster)
            }
            audioControls?.isHidden = !bool("controls")
            updateTick()
            return
        }
        #endif
        #if os(tvOS)
        // tvOS shows AVKit's controls only full screen (`requestFullscreen`):
        // an inline controller takes the remote's Play/Pause into a full
        // screen of its own, which the app never hears about.
        let needsController = false
        #else
        let needsController = bool("controls") || !audio && (
            (!bool("disablepictureinpicture") && props["allowsPictureInPicturePlayback"] == "true")
            || bool("canStartPictureInPictureAutomaticallyFromInline")
            || bool("entersFullScreenWhenPlaybackBegins", !bool("playsinline"))
            || bool("exitsFullScreenWhenPlaybackEnds") || bool("requiresLinearPlayback")
            || props["allowsVideoFrameAnalysis"] == "true")
        #endif
        if controller == nil && needsController {
            let native = AVPlayerViewController()
            native.player = player
            native.delegate = self
            // Its gravity before it is on screen: AVKit animates a later
            // change, and on iOS 17 that animation's mirrored
            // `sublayerTransform.scale.y` carries a CGSize, which
            // `renderInContext` throws on (object-fit does not animate in CSS).
            native.videoGravity = gravity
            controller = native
            #if os(iOS)
            native.updatesNowPlayingInfoCenter = avkitPublishes
            #endif
            applyDynamicRange()
            container.insertSubview(native.view, belowSubview: poster)
            displayObservations = [native.observe(\.isReadyForDisplay, options: [.new]) { [weak self] _, _ in self?.displayReadinessChanged() }]
            showPoster() // the controller has no frame yet
            inline?.playerLayer.player = nil
            inline?.removeFromSuperview()
            inline = nil
            attach()
        } else if controller == nil && inline == nil {
            let surface = VideoLayerView(frame: container.bounds)
            surface.isUserInteractionEnabled = false
            surface.playerLayer.player = player
            surface.playerLayer.videoGravity = gravity
            inline = surface
            displayObservations = [surface.playerLayer.observe(\.isReadyForDisplay, options: [.new]) { [weak self] _, _ in self?.displayReadinessChanged() }]
            applyDynamicRange()
            container.insertSubview(surface, belowSubview: poster)
        }
    }
    func attach() {
        guard let controller, container.window != nil else { return }
        var responder: UIResponder? = container.next
        while let current = responder {
            if let parent = current as? UIViewController {
                if controller.parent !== parent {
                    detach()
                    parent.addChild(controller)
                    controller.didMove(toParent: parent)
                }
                break
            }
            responder = current.next
        }
    }
    func detach() {
        guard let controller, controller.parent != nil else { return }
        controller.willMove(toParent: nil)
        controller.removeFromParent()
    }
    #endif
    /// Forward authored `aria-label` / `aria-labelledby` onto the media view:
    /// a named container for players with controls (keeping Play/scrubber reachable),
    /// or the inline surface itself when there are no controls.
    private func applyAccessibility() {
        let label = props["accessibilityLabel"].flatMap { $0.isEmpty ? nil : $0 }
        #if os(macOS)
        presentation.setAccessibilityLabel(label)
        #else
        #if os(iOS)
        if audioControls != nil {
            container.isAccessibilityElement = false
            container.accessibilityContainerType = label == nil ? .none : .semanticGroup
            container.accessibilityLabel = label
            return
        }
        #endif
        if let controller {
            container.isAccessibilityElement = false
            container.accessibilityContainerType = label == nil ? .none : .semanticGroup
            container.accessibilityLabel = label
            controller.view.accessibilityLabel = label
        } else if let inline {
            container.isAccessibilityElement = false
            container.accessibilityContainerType = .none
            container.accessibilityLabel = nil
            inline.isAccessibilityElement = label != nil
            inline.accessibilityLabel = label
        } else {
            container.isAccessibilityElement = false
            container.accessibilityContainerType = label == nil ? .none : .semanticGroup
            container.accessibilityLabel = label
        }
        #endif
    }
    /// CSS `object-fit` as AVFoundation's gravity.
    var gravity: AVLayerVideoGravity {
        let fit = props["objectFit"] ?? "fill"
        return fit == "contain" || fit == "scale-down" ? .resizeAspect : fit == "cover" ? .resizeAspectFill : .resize
    }
    func layout() {
        guard !invalidated else { return }
        #if os(iOS) || os(tvOS)
        attach()
        #endif
        let gravity = self.gravity
        let fittedView = props["objectPositionAuthored"] == "true" || ["none", "scale-down"].contains(props["objectFit"] ?? "fill")
        #if os(macOS)
        presentation.videoGravity = gravity
        if let fullscreen, fullscreen.player.videoGravity != gravity { fullscreen.player.videoGravity = gravity }
        #else
        if let controller, controller.videoGravity != gravity {
            UIView.performWithoutAnimation { controller.videoGravity = gravity }
        }
        let inlineGravity: AVLayerVideoGravity = fittedView ? .resize : gravity
        if let layer = inline?.playerLayer, layer.videoGravity != inlineGravity { layer.videoGravity = inlineGravity }
        // Full screen is the platform player's presentation; inline object-position belongs to the element's box.
        if let fullscreen, fullscreen.videoGravity != gravity { fullscreen.videoGravity = gravity }
        guard let presentation else { poster.frame = posterFrame; return }
        #endif
        let object = naturalSize.width > 0 && naturalSize.height > 0 ? placed(naturalSize, in: container.bounds) : container.bounds
        #if os(macOS)
        if presentation.superview === container { presentation.frame = container.bounds }
        presentation.layoutSubtreeIfNeeded()
        let overlay = presentation.contentOverlayView
        #else
        if presentation.superview === container { presentation.frame = controller == nil && inline != nil && fittedView ? object : container.bounds }
        presentation.layoutIfNeeded()
        let overlay = controller?.contentOverlayView
        #endif
        placePicture(fittedView && !nativeFullscreen ? object : nil, overlay: overlay)
        if let pending = sizedLoad, !container.bounds.isEmpty { sizedLoad = nil; boundedItem(pending.asset) }
        #if os(iOS)
        audioControls?.refresh()
        #endif
        poster.frame = posterFrame
    }
    /// AVKit's public overlay sits below its controls. Cover its centered picture
    /// and place a layer on the same player without moving the controls' container.
    func placePicture(_ rect: CGRect?, overlay: PlatformView?) {
        guard let rect, let overlay else {
            positionedObservation = nil
            positionedPicture?.player = nil
            positionedPicture?.removeFromSuperlayer(); positionedPicture = nil
            #if os(macOS)
            pictureOverlay?.layer?.backgroundColor = nil
            #else
            pictureOverlay?.layer.backgroundColor = nil
            #endif
            pictureOverlay = nil
            return
        }
        #if os(macOS)
        overlay.wantsLayer = true
        guard let layer = overlay.layer else { return }
        #else
        let layer = overlay.layer
        #endif
        CATransaction.begin(); CATransaction.setDisableActions(true)
        layer.backgroundColor = CGColor(gray: 0, alpha: 1)
        layer.masksToBounds = true
        if positionedPicture == nil {
            let picture = AVPlayerLayer(player: player)
            picture.videoGravity = .resize
            positionedPicture = picture
            positionedObservation = picture.observe(\.isReadyForDisplay, options: [.new]) { [weak self] _, _ in self?.displayReadinessChanged() }
            applyDynamicRange()
        }
        if let picture = positionedPicture {
            if picture.superlayer !== layer { layer.addSublayer(picture) }
            picture.frame = overlay.convert(rect, from: container)
        }
        pictureOverlay = overlay
        CATransaction.commit()
    }
    func invalidate() {
        guard !invalidated else { return }
        invalidated = true; generation += 1; posterGeneration += 1
        #if os(iOS)
        if let floatingController {
            self.floatingController = nil
            floatingController.player = nil
            // Removal ends this presentation before AVKit can report its stop (LLP 1042 §9.3).
            if listeners.contains("leavepictureinpicture") { send(["event": "leavepictureinpicture", "payload": ""]) }
        }
        #endif
        placePicture(nil, overlay: nil)
        variantRead?.cancel(); variantRead = nil
        clearPlaybackClock()
        hdrTask?.cancel(); hdrTask = nil
        NowPlaying.shared.left(self)
        player.pause()
        if let tick { player.removeTimeObserver(tick) }; tick = nil
        observations.removeAll(); playerObservations.removeAll(); displayObservations.removeAll()
        notifications.forEach(NotificationCenter.default.removeObserver); notifications.removeAll()
        player.removeAllItems(); watched = nil
        #if os(iOS) || os(tvOS)
        fullscreen?.left = nil; fullscreen?.dismiss(animated: false); fullscreen = nil
        detach()
        controller?.view.removeFromSuperview()
        inline?.playerLayer.player = nil
        inline?.removeFromSuperview()
        controller = nil; inline = nil
        #else
        fullscreen?.dismiss(); fullscreen = nil
        #endif
        container.removeFromSuperview()
    }
}

#if os(macOS)
extension VideoArm: AVPlayerViewDelegate {
    func playerViewWillEnterFullScreen(_ playerView: AVPlayerView) {
        nativeFullscreen = true; layout()
    }
    func playerViewDidExitFullScreen(_ playerView: AVPlayerView) {
        nativeFullscreen = false; layout()
    }
}
#else
extension VideoArm: AVPlayerViewControllerDelegate {
    #if os(iOS)
    func playerViewControllerDidStartPictureInPicture(_ source: AVPlayerViewController) {
        guard !invalidated, source.delegate === self else { return }
        let entered = floatingController == nil
        floatingController = source
        if entered { emit("enterpictureinpicture") }
    }
    func playerViewControllerDidStopPictureInPicture(_ source: AVPlayerViewController) {
        guard floatingController === source else { return }
        floatingController = nil
        backgroundPolicy(.pictureInPictureStopped)
        emit("leavepictureinpicture")
    }
    func playerViewController(_ source: AVPlayerViewController, failedToStartPictureInPictureWithError error: Error) {
        guard !invalidated, source.delegate === self else { return }
        emit("pictureinpictureerror", payload: error.localizedDescription)
    }
    func playerViewController(_ playerViewController: AVPlayerViewController, willBeginFullScreenPresentationWithAnimationCoordinator coordinator: UIViewControllerTransitionCoordinator) {
        guard playerViewController === controller else { return }
        nativeFullscreen = true; layout()
        coordinator.animate(alongsideTransition: nil) { [weak self] context in
            if context.isCancelled { self?.nativeFullscreen = false; self?.layout() }
        }
    }
    func playerViewController(_ playerViewController: AVPlayerViewController, willEndFullScreenPresentationWithAnimationCoordinator coordinator: UIViewControllerTransitionCoordinator) {
        guard playerViewController === controller else { return }
        coordinator.animate(alongsideTransition: nil) { [weak self] context in
            if !context.isCancelled { self?.nativeFullscreen = false; self?.layout() }
        }
    }
    #endif
}
#endif

#if os(iOS) || os(tvOS)
/// The full-screen player: AVKit's own controller on the inline one's
/// AVPlayer, so the time, the play or pause, and the rate are the same ones
/// when it closes (Menu on tvOS, Done on iOS) as when it opened.
final class FullscreenPlayer: AVPlayerViewController {
    var left: (() -> Void)?
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        guard isBeingDismissed || presentingViewController == nil else { return }
        // Let go of the player first: AVKit pauses the one a closed controller holds.
        player = nil
        left?(); left = nil
    }
}

extension VideoArm {
    /// `requestFullscreen` (HTML's Element.requestFullscreen): the picture
    /// takes the screen; `fullscreenchange` reports true, then false when it
    /// closes. A second request while it shows, or an `audio`, does nothing.
    func enterFullscreen() {
        guard !invalidated, fullscreen == nil, props["semanticTag"] != "audio", player.currentItem != nil else { return }
        var responder: UIResponder? = container.next
        while let current = responder, !(current is UIViewController) { responder = current.next }
        guard var host = responder as? UIViewController else { return }
        while let shown = host.presentedViewController { host = shown }
        let full = FullscreenPlayer()
        #if os(iOS)
        // AVKit's default publishes Now Playing, which a claimant may own.
        full.delegate = self
        full.allowsPictureInPicturePlayback = !bool("disablepictureinpicture") && bool("allowsPictureInPicturePlayback", true)
        full.updatesNowPlayingInfoCenter = avkitPublishes
        #endif
        full.player = player
        full.videoGravity = gravity
        full.modalPresentationStyle = .fullScreen
        // One picture at a time: the inline view lets go of the player while
        // the full-screen one shows it, and takes it back after.
        controller?.player = nil
        inline?.playerLayer.player = nil
        full.left = { [weak self] in self?.leftFullscreen() }
        fullscreen = full
        // The snapshot tells the host too, whether or not the app listens.
        host.present(full, animated: true) { [weak self] in self?.emit("fullscreenchange", payload: "true"); self?.emit() }
    }

    private func leftFullscreen() {
        guard !invalidated else { return }
        fullscreen = nil
        controller?.player = player
        inline?.playerLayer.player = player
        emit("fullscreenchange", payload: "false")
        emit()
    }

    var fullscreenReport: [String: Any] { [:] }
}
#else
/// The window `requestFullscreen` opens on macOS: AVKit's player view on the
/// leaf's own AVPlayer, alone in a window that takes the screen in a Space of
/// its own, as Safari and QuickTime Player present a video. It opens over the
/// leaf, so the zoom into full screen starts from where the video is, and
/// closes when it leaves full screen, however that happened: Escape, the
/// window's green button, Control-Command-F or Command-W.
final class FullscreenWindow: NSObject, NSWindowDelegate {
    final class Window: NSWindow {
        // Escape leaves full screen, as it leaves a video's on the web.
        override func cancelOperation(_ sender: Any?) {
            if styleMask.contains(.fullScreen) { toggleFullScreen(nil) } else { super.cancelOperation(sender) }
        }
    }
    let window: Window
    let player = AVPlayerView(frame: .zero)
    var entered: (() -> Void)?
    var left: (() -> Void)?
    private weak var opener: NSWindow?

    init(_ source: AVPlayer, over view: NSView, title: String) {
        opener = view.window
        let frame = view.window.map { $0.convertToScreen(view.convert(view.bounds, to: nil)) } ?? NSRect(x: 0, y: 0, width: 640, height: 360)
        window = Window(contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.backgroundColor = .black
        window.collectionBehavior = [.fullScreenPrimary]
        // The title names the window to VoiceOver, Mission Control and the Window menu.
        window.title = title
        window.delegate = self
        buttons(hidden: true)
        // AVKit's full-screen controls. Its own full screen button would open
        // a second full-screen presentation of AVKit's from this one.
        player.controlsStyle = .floating
        player.showsFullScreenToggleButton = false
        player.showsSharingServiceButton = false
        // The inline view goes on publishing Now Playing for the same player.
        player.updatesNowPlayingInfoCenter = false
        player.player = source
        window.contentView = player
    }
    /// The window's buttons only in full screen: at the leaf's size, on the
    /// way in and out, it is the video alone.
    private func buttons(hidden: Bool) {
        for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] { window.standardWindowButton(kind)?.isHidden = hidden }
    }
    func show() {
        window.makeKeyAndOrderFront(nil)
        window.toggleFullScreen(nil)
    }
    func windowWillEnterFullScreen(_ notification: Notification) { buttons(hidden: false) }
    func windowDidEnterFullScreen(_ notification: Notification) { entered?(); entered = nil }
    func windowWillExitFullScreen(_ notification: Notification) { buttons(hidden: true) }
    func windowDidExitFullScreen(_ notification: Notification) { window.close() }
    func windowDidFailToEnterFullScreen(_ window: NSWindow) { window.close() }
    func windowWillClose(_ notification: Notification) {
        window.delegate = nil
        // Let go of the player before the window goes, so it plays on inline.
        player.player = nil
        opener?.makeKeyAndOrderFront(nil)
        // The leaf drops this object when told; the window it owns stays until AppKit has closed it.
        let left = self.left
        self.left = nil
        DispatchQueue.main.async { withExtendedLifetime(self) {} }
        left?()
    }
    /// Closes it without telling the leaf, which is going.
    func dismiss() {
        entered = nil; left = nil
        if window.delegate != nil { window.close() }
    }
    /// The driver's view of it (LLP 1012): the window server's number for a
    /// `screencapture -l`, its frame on screen, and whether it is full screen yet.
    var report: [String: Any] {
        let frame = window.frame
        return ["window": window.windowNumber, "title": window.title, "fullScreen": window.styleMask.contains(.fullScreen),
                "frame": ["x": frame.minX, "y": frame.minY, "w": frame.width, "h": frame.height]]
    }
}

extension VideoArm {
    /// `requestFullscreen` (HTML's Element.requestFullscreen): the video takes
    /// the screen in its own window; `fullscreenchange` reports true once it
    /// has, then false when the window closes. The inline view keeps showing
    /// the player meanwhile, so the frame under the window is current when it
    /// zooms back. A second request while it shows, or an `audio`, does nothing.
    func enterFullscreen() {
        guard !invalidated, fullscreen == nil, props["semanticTag"] != "audio", player.currentItem != nil, container.window != nil else { return }
        let title = [props["accessibilityLabel"], props["title"], props["mediaTitle"], container.window?.title].compactMap { $0 }.first { !$0.isEmpty } ?? ""
        let full = FullscreenWindow(player, over: container, title: title)
        full.player.videoGravity = gravity
        full.player.allowsPictureInPicturePlayback = presentation.allowsPictureInPicturePlayback
        full.entered = { [weak self] in self?.emit("fullscreenchange", payload: "true"); self?.emit() }
        full.left = { [weak self] in self?.leftFullscreen() }
        fullscreen = full
        full.show()
    }

    private func leftFullscreen() {
        guard !invalidated else { return }
        fullscreen = nil
        emit("fullscreenchange", payload: "false")
        emit()
    }

    var fullscreenReport: [String: Any] { fullscreen.map { ["fullscreenWindow": $0.report] } ?? [:] }
}
#endif

@_cdecl("exact_video_create")
public func videoCreate(_ context: UnsafeMutableRawPointer?, _ callback: VideoCallback?, _ configuring: VideoConfiguring?, _ placement: VideoPlacement?,
                        _ player: UnsafeMutablePointer<UnsafeMutableRawPointer?>?) -> UnsafeMutableRawPointer? {
    guard let callback else { return nil }
    let object = VideoArm(context: context, callback: callback)
    object.configuringHook = configuring
    object.placement = placement
    // Borrowed for the arm's lifetime, as exact_video_view's view is.
    player?.pointee = Unmanaged.passUnretained(object.player).toOpaque()
    return Unmanaged.passRetained(object).toOpaque()
}
private func arm(_ raw: UnsafeMutableRawPointer?) -> VideoArm? { raw.map { Unmanaged<VideoArm>.fromOpaque($0).takeUnretainedValue() } }
@_cdecl("exact_video_view")
public func videoView(_ raw: UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? { arm(raw).map { Unmanaged.passUnretained($0.container).toOpaque() } }
@_cdecl("exact_video_update")
public func videoUpdate(_ raw: UnsafeMutableRawPointer?, _ bytes: UnsafePointer<UInt8>?, _ count: Int) {
    guard let object = arm(raw), let bytes, let values = try? JSONSerialization.jsonObject(with: Data(bytes: bytes, count: count)) as? [String: String] else { return }
    object.update(values)
}
@_cdecl("exact_video_fullscreen")
public func videoFullscreen(_ raw: UnsafeMutableRawPointer?) { arm(raw)?.enterFullscreen() }
@_cdecl("exact_video_toggle")
public func videoToggle(_ raw: UnsafeMutableRawPointer?) { arm(raw)?.togglePlayPause() }
@_cdecl("exact_video_state")
public func videoState(_ raw: UnsafeMutableRawPointer?) { arm(raw)?.emit() }
@_cdecl("exact_video_destroy")
public func videoDestroy(_ raw: UnsafeMutableRawPointer?) {
    guard let raw else { return }
    let object = Unmanaged<VideoArm>.fromOpaque(raw).takeRetainedValue(); object.invalidate()
}
