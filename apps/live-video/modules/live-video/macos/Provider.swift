import AppKit
import ExactAppModules

final class LiveVideoModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Player.tag: Player.factory { _, events in Player(events: events) }]
  }
}

private final class Player: LocalLiveVideo_LiveVideo {
  let screen = VideoSurface()
  override var view: NSView { screen }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    screen.playing = { [weak self] size in
      try? self?.emitPlaying(VideoSize(width: Int64(size.width), height: Int64(size.height)))
    }
    screen.stalled = { [weak self] reason in try? self?.emitStalled(reason) }
  }

  override func update(_ props: Props) {
    screen.configure(
      source: props.source, format: props.format, label: props.description,
      paused: props.paused ?? false, rotation: props.rotation ?? 0)
  }

  override func destroy() { screen.stop() }
}
