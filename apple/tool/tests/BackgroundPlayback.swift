private func checkedCenter() -> MPNowPlayingInfoCenter {
  precondition(Thread.isMainThread, "Now Playing update off the main thread")
  return .default()
}

extension MPRemoteCommand {
  fileprivate func unregister(_ target: Any) {
    removeTarget(target)
    NotificationCenter.default.post(name: .init("unregistered"), object: self)
  }
}

extension AVAudioSession {
  fileprivate func recordActivation() throws {
    try setActive(true)
    NotificationCenter.default.post(name: .init("activated"), object: self)
  }
}

@MainActor private final class Activations: NSObject {
  var count = 0
  var removals = 0
  override init() {
    super.init()
    NotificationCenter.default.addObserver(
      self, selector: #selector(active), name: .init("activated"), object: nil)
    NotificationCenter.default.addObserver(
      self, selector: #selector(unregistered), name: .init("unregistered"), object: nil)
  }
  @objc private func unregistered() { removals += 1 }
  @objc private func active() { count += 1 }
}

extension SceneVideoView {
  fileprivate func checkVideo() {
    let parent = UIViewController()
    parent.view.addSubview(self)
    let activations = Activations()
    func set(_ flags: UInt32, volume: Float = 1) {
      configure(source: "clip.mp4", flags: flags | 16 | 32, fit: 0, label: "", volume: volume)
      ensurePlaybackAudioSessionIfAudible()
    }
    set(65)
    guard let player, let controller = parent.children.first as? AVPlayerViewController else {
      fatalError("no video controls")
    }
    func check(_ continues: Bool) {
      precondition(controller.player === player && self.player === player)
      precondition(!controller.updatesNowPlayingInfoCenter)
      precondition(
        player.audiovisualBackgroundPlaybackPolicy == (continues ? .continuesIfPossible : .pauses))
    }
    check(true)
    precondition(activations.count == 0 && !audioSessionActivated)
    set(64)
    precondition(activations.count == 1)
    set(65)
    let session = AVAudioSession.sharedInstance()
    try! session.setCategory(.playAndRecord)
    set(64)
    precondition(session.category == .playback, "Play left the recording category active")
    let commands = MPRemoteCommandCenter.shared()
    let info = MPNowPlayingInfoCenter.default()
    func title(_ value: String, volume: Float = 1) {
      configure(
        source: "clip.mp4\0\(value)\0Reader\0Book\0assets/cover.png", flags: 16 | 32 | 64 | 128,
        fit: 0, label: "", volume: volume)
      precondition(self.player === player)
      let shown = info.nowPlayingInfo
      precondition(shown?[MPMediaItemPropertyTitle] as? String == (volume > 0 ? value : nil))
      precondition(shown?[MPMediaItemPropertyArtist] as? String == (volume > 0 ? "Reader" : nil))
    }
    title("One")
    func cover() -> MPMediaItemArtwork? {
      info.nowPlayingInfo?[MPMediaItemPropertyArtwork] as? MPMediaItemArtwork
    }
    func load() {
      precondition(cover() == nil)
      let deadline = Date(timeIntervalSinceNow: 10)
      while cover() == nil {
        precondition(Date() < deadline, "no picture for the system controls")
        RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
      }
    }
    load()
    let picture = cover()!
    precondition(picture.bounds.size == CGSize(width: 1024, height: 512), "\(picture.bounds)")
    // The system reads it on another queue.
    let drawn = DispatchQueue.global().sync { picture.image(at: CGSize(width: 64, height: 32)) }
    precondition(drawn != nil)
    set(64)
    title("One")
    precondition(cover() == nil, "the player kept its picture without metadata")
    precondition(story.performCommand(commands.pauseCommand) == .success)
    title("Two")
    precondition(player.rate == 0)
    NotificationCenter.default.post(name: AVAudioSession.interruptionNotification, object: session)
    precondition(!audioSessionActivated)
    try! session.setCategory(.playAndRecord)
    precondition(story.performCommand(commands.playCommand) == .success)
    precondition(player.rate == 1 && session.category == .playback)
    set(65)
    precondition(player.rate == 0 && story.performCommand(commands.playCommand) == .success)
    set(65)
    precondition(player.rate == 1)
    let sound = SceneAudioView()
    sound.startStory()
    precondition(story.performCommand(commands.pauseCommand) == .noActionableNowPlayingItem)
    set(64)
    precondition(info.nowPlayingInfo?[MPMediaItemPropertyTitle] as? String == "Sound")
    precondition(cover() == nil)
    sound.audio.checkCommands()
    sound.stop()
    precondition(info.nowPlayingInfo == nil)
    set(0)
    check(false)
    set(64 | 4)
    check(false)
    set(64, volume: 0)
    check(false)
    set(64)
    check(true)
    title("Three")
    load()
    title("Three", volume: 0)
    title("Three")
    precondition(cover() == nil, "the player kept its picture without the controls")
    configure(source: "clip.mp4", flags: 16 | 64, fit: 0, label: "")
    precondition(controls == nil)
    player.pause()
    NotificationCenter.default.post(
      name: UIApplication.willEnterForegroundNotification, object: nil)
    precondition(player.rate == 0)
    resetRecycledVideo()
    precondition(player.currentItem == nil && player.rate == 0)
    set(65)
    guard let transport = self.player, let controls = self.controls as? AVPlayerViewController
    else { fatalError() }
    func wait(_ condition: () -> Bool) {
      let deadline = Date(timeIntervalSinceNow: 5)
      while !condition() {
        precondition(Date() < deadline)
        RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
      }
    }
    let before = activations.count
    transport.play()
    wait { activations.count > before }
    transport.isMuted = true
    wait { transport.audiovisualBackgroundPlaybackPolicy == .pauses }
    transport.volume = 0
    transport.isMuted = false
    set(64)
    precondition(transport.audiovisualBackgroundPlaybackPolicy == .pauses)
    transport.volume = 1
    wait { transport.audiovisualBackgroundPlaybackPolicy == .continuesIfPossible }
    precondition(!controls.updatesNowPlayingInfoCenter)
    precondition(transport.rate == 1)
    continuesInBackground = false
    precondition(updatePolicy(transport, in: .background) && transport.rate == 0)
    resetRecycledVideo()
    for flags: UInt32 in [64, 0] {
      set(flags)
      guard let clip = self.player else { fatalError() }
      precondition(clip.rate == 1)
      if flags == 0 { precondition(clip.audiovisualBackgroundPlaybackPolicy == .pauses) }
      NotificationCenter.default.post(
        name: UIApplication.didEnterBackgroundNotification, object: nil)
      precondition(clip.rate == (flags == 64 ? 1 : 0))
      NotificationCenter.default.post(
        name: UIApplication.willEnterForegroundNotification, object: nil)
      resetRecycledVideo()
    }
  }
}

extension SceneAudioView {
  fileprivate func startStory() {
    resume()
    audio.configure(source: "clip.mp4\0Sound\0\0\0", flags: 128, volume: 1, rate: 1.5)
  }

  fileprivate func checkAudio() {
    let home = Notification(name: UIScene.didEnterBackgroundNotification)
    let activations = Activations()
    func set(_ flags: UInt32, volume: Float = 1) {
      audio.configure(source: "clip.mp4", flags: flags, volume: volume, rate: 1)
    }
    resume()
    set(4)
    precondition(activations.count == 0)
    set(0)
    precondition(activations.count == 1)
    guard let player = audio.player else { fatalError("no audio") }
    suspend(home)
    precondition(player.rate == 1)
    player.pause()
    resume()
    precondition(player.rate == 0)
    for (flags, volume) in [(UInt32(1), Float(1)), (4, 1), (0, 0)] {
      set(1)
      set(flags, volume: volume)
      suspend(home)
      precondition(player.rate == 0)
      resume()
      set(0)
      suspend(home)
      precondition(player.rate == 1)
      set(flags, volume: volume)
      set(0)
      precondition(player.rate == 0)
      resume()
      precondition(player.rate == 1)
    }
    suspend(home)
    audio.configure(source: "./clip.mp4", flags: 0, volume: 1, rate: 1)
    guard let next = audio.player else { fatalError() }
    precondition(player.currentItem == nil && next.rate == 0)
    resume()
    precondition(next.rate == 1)
    next.pause()
    set(0)
    guard let last = audio.player else { fatalError() }
    precondition(last !== next && last.rate == 0, "a new source ended a system pause")
    set(1)
    set(0)
    precondition(last.rate == 1)
    suspend(Notification(name: UIScene.didDisconnectNotification))
    precondition(last.rate == 0)
    stop()
    resume()
    precondition(last.currentItem == nil && last.rate == 0)
  }
}

extension AudioPlayer {
  fileprivate func checkPausedSeek() {
    let commands = MPRemoteCommandCenter.shared()
    precondition(story.performCommand(commands.pauseCommand) == .success)
    seek(to: 3600)
    let deadline = Date(timeIntervalSinceNow: 10)
    while goal != nil {
      precondition(Date() < deadline)
      RunLoop.main.run(mode: .default, before: deadline)
    }
    precondition(ended)
    precondition(
      MPNowPlayingInfoCenter.default().nowPlayingInfo == nil, "finished audio kept its title")
    precondition(story.performCommand(commands.playCommand) == .noActionableNowPlayingItem)
  }

  fileprivate func checkCommands() {
    let commands = MPRemoteCommandCenter.shared()
    suspend(playingOn: true)
    precondition(story.performCommand(commands.pauseCommand) == .success)
    resume()
    guard let player else { fatalError() }
    precondition(player.rate == 0)
    precondition(story.performCommand(commands.playCommand) == .success)
    precondition(player.rate == 1.5)
    func set(_ flags: UInt32) {
      configure(source: "clip.mp4", flags: flags, volume: 1, rate: 1.5)
    }
    set(1)
    precondition(player.rate == 0)
    precondition(story.performCommand(commands.playCommand) == .success, "audio lost Play")
    set(1)
    precondition(player.rate == 1.5)
    set(2)
    precondition(story.performCommand(commands.pauseCommand) == .success)
    let item = player.currentItem!
    let done = DispatchGroup()
    done.enter()
    DispatchQueue.global().async {
      NotificationCenter.default.post(name: AVPlayerItem.timeJumpedNotification, object: item)
      NotificationCenter.default.post(name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
      DispatchQueue.main.async { done.leave() }
    }
    let deadline = Date(timeIntervalSinceNow: 10)
    while done.wait(timeout: .now()) == .timedOut {
      precondition(Date() < deadline)
      RunLoop.main.run(mode: .default, before: deadline)
    }
    precondition(player.rate == 0, "a late loop completion undid Pause")
    precondition(story.performCommand(commands.playCommand) == .success, "loop lost Play")
    set(0)
    NotificationCenter.default.post(name: AVPlayerItem.didPlayToEndTimeNotification, object: item)
    precondition(story.performCommand(commands.playCommand) == .noActionableNowPlayingItem)
  }
}

/// Serves a cover, a file over the limit and an answer that never ends.
private final class PictureServer: URLProtocol, @unchecked Sendable {
  static let begun = DispatchSemaphore(value: 0)
  static let stopped = ["large": DispatchSemaphore(value: 0), "old": DispatchSemaphore(value: 0)]
  private var path: String { request.url!.lastPathComponent }

  override class func canInit(with request: URLRequest) -> Bool {
    request.url?.host() == "picture.test"
  }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func startLoading() {
    let answer = HTTPURLResponse(
      url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
    client!.urlProtocol(self, didReceive: answer, cacheStoragePolicy: .notAllowed)
    if path == "cover" {
      let file = Bundle.main.bundleURL.appendingPathComponent("assets/cover.png")
      client!.urlProtocol(self, didLoad: try! Data(contentsOf: file))
      client!.urlProtocolDidFinishLoading(self)
    } else if path == "large" {
      client!.urlProtocol(self, didLoad: Data(count: 16 * 1024 * 1024 + 1))
    } else {
      Self.begun.signal()
    }
  }
  override func stopLoading() { Self.stopped[path]?.signal() }
}

@MainActor private func checkRemoteArtwork() {
  URLProtocol.registerClass(PictureServer.self)
  let artwork = NowPlayingArtwork()
  func wait(_ label: String, _ done: () -> Bool) {
    let deadline = Date(timeIntervalSinceNow: 60)
    while !done() {
      precondition(Date() < deadline, label)
      RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
    }
  }
  var loaded = 0
  func at(_ path: String) -> MPMediaItemArtwork? {
    artwork.at("https://picture.test/\(path)") { loaded += 1 }
  }
  precondition(at("cover") == nil)
  wait("no picture from the network") { loaded == 1 }
  precondition(at("cover")?.bounds.size == CGSize(width: 1024, height: 512))
  precondition(at("large") == nil)
  func stopped(_ path: String) -> Bool {
    PictureServer.stopped[path]!.wait(timeout: .now()) == .success
  }
  wait("a file over the limit goes on") { stopped("large") }
  precondition(at("old") == nil)
  wait("no request") { PictureServer.begun.wait(timeout: .now()) == .success }
  precondition(artwork.at("") {} == nil)
  wait("the old picture goes on loading") { stopped("old") }
  precondition(loaded == 1)
}

@main
struct BackgroundPlayback {
  @MainActor static func main() throws {
    let assets = Bundle.main.bundleURL.appendingPathComponent("assets")
    try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
    try Data(CLIP_BYTES).write(to: assets.appendingPathComponent("clip.mp4"))
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let large = UIGraphicsImageRenderer(size: CGSize(width: 2000, height: 1000), format: format)
    try large.pngData { $0.fill(CGRect(x: 0, y: 0, width: 2000, height: 1000)) }
      .write(to: assets.appendingPathComponent("cover.png"))
    checkRemoteArtwork()
    SceneVideoView(frame: .zero).checkVideo()
    let audio = SceneAudioView()
    audio.checkAudio()
    audio.startStory()
    audio.audio.checkPausedSeek()
    audio.stop()
    let targets = Activations()
    autoreleasepool {
      let view = SceneAudioView()
      view.startStory()
      precondition(MPNowPlayingInfoCenter.default().nowPlayingInfo != nil)
    }
    precondition(targets.removals == 3 && MPNowPlayingInfoCenter.default().nowPlayingInfo == nil)
    print("background playback passed")
  }
}
