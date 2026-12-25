import AVFoundation
import MediaPlayer

/// The latest audible start owns the system transport across windows. A paused
/// story keeps Play until another one starts or the view gives up the item.
@MainActor
final class StoryPlayback: NSObject {
  private static let claimed = Notification.Name("ExactStoryClaimed")
  private weak var player: AVPlayer?
  private var fields: [String] = []
  private let artwork = NowPlayingArtwork()
  private var active = false
  private var playing = false
  private var observations: [NSKeyValueObservation] = []

  func source(_ raw: String, _ flags: UInt32) -> String {
    fields = flags & 128 == 0 ? [] : raw.components(separatedBy: "\0")
    return fields.first ?? raw
  }

  func follow(_ next: AVPlayer?) {
    if next !== player {
      relinquish()
      observations = []
      player = next
      playing = false
      guard let next else { return }
      func watch<T>(_ key: KeyPath<AVPlayer, T>) -> NSKeyValueObservation {
        next.observe(key) { [weak self] observed, _ in
          DispatchQueue.main.async {
            guard let self, self.player === observed else { return }
            self.update()
          }
        }
      }
      observations = [watch(\.rate), watch(\.currentItem), watch(\.timeControlStatus)]
    }
    update()
  }

  private func update() {
    guard let player, let item = player.currentItem, !player.isMuted, player.volume > 0,
      item.status != .failed, player.status != .failed
    else {
      playing = false
      return relinquish()
    }
    let started = !playing && player.rate > 0
    playing = player.rate > 0
    if started && !active {
      let center = NotificationCenter.default
      center.post(name: Self.claimed, object: self)
      center.addObserver(self, selector: #selector(relinquish), name: Self.claimed, object: nil)
      center.addObserver(
        self, selector: #selector(itemChanged), name: AVPlayerItem.timeJumpedNotification,
        object: nil)
      center.addObserver(
        self, selector: #selector(itemChanged), name: AVPlayerItem.didPlayToEndTimeNotification,
        object: nil
      )
      let commands = MPRemoteCommandCenter.shared()
      for command in [commands.playCommand, commands.pauseCommand, commands.togglePlayPauseCommand]
      {
        command.addTarget(self, action: #selector(receive))
      }
      active = true
    }
    guard active else { return }
    let name =
      Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName")
      ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") ?? ""
    var info: [String: Any] = [
      MPMediaItemPropertyTitle: name,
      MPNowPlayingInfoPropertyPlaybackRate: player.timeControlStatus == .playing ? player.rate : 0,
    ]
    if fields.count == 5 {
      if !fields[1].isEmpty { info[MPMediaItemPropertyTitle] = fields[1] }
      info[MPMediaItemPropertyArtist] = fields[2]
      info[MPMediaItemPropertyAlbumTitle] = fields[3]
    }
    let cover = fields.count == 5 ? fields[4] : ""
    info[MPMediaItemPropertyArtwork] = artwork.at(cover) { [weak self] in self?.update() }
    let elapsed = player.currentTime().seconds
    if elapsed.isFinite { info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = elapsed }
    let duration = item.duration.seconds
    if duration.isFinite { info[MPMediaItemPropertyPlaybackDuration] = duration }
    MPNowPlayingInfoCenter.default().nowPlayingInfo = info
  }

  @objc nonisolated private func itemChanged(_ note: Notification) {
    guard let item = note.object as? AVPlayerItem else { return }
    let ended = note.name == AVPlayerItem.didPlayToEndTimeNotification
    DispatchQueue.main.async { [weak self] in
      guard let self, active, let player, player.currentItem === item else { return }
      // AudioPlayer handles its own completion. A looping video advances to the next item.
      if !ended { return update() }
      guard player.actionAtItemEnd == .pause, player.rate == 0 else { return }
      playing = false
      relinquish()
    }
  }

  @objc private func receive(_ event: MPRemoteCommandEvent) -> MPRemoteCommandHandlerStatus {
    performCommand(event.command)
  }

  func performCommand(_ command: MPRemoteCommand) -> MPRemoteCommandHandlerStatus {
    guard active, let player, let item = player.currentItem,
      item.status != .failed, !player.isMuted, player.volume > 0
    else { return .noActionableNowPlayingItem }
    let commands = MPRemoteCommandCenter.shared()
    if command === commands.pauseCommand
      || (command === commands.togglePlayPauseCommand && player.rate != 0)
    {
      player.pause()
    } else if player.rate == 0 {
      guard !(item.currentTime().seconds >= item.duration.seconds) else { return .noSuchContent }
      do {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback)
        try session.setActive(true)
      } catch { return .commandFailed }
      player.play()
    }
    update()
    return .success
  }

  @objc private func relinquish() {
    guard active else { return }
    active = false
    NotificationCenter.default.removeObserver(self)
    let commands = MPRemoteCommandCenter.shared()
    commands.playCommand.removeTarget(self)
    commands.pauseCommand.removeTarget(self)
    commands.togglePlayPauseCommand.removeTarget(self)
    MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    // Only the player that the system shows keeps its picture in memory.
    _ = artwork.at("") {}
  }

  isolated deinit { relinquish() }
}
