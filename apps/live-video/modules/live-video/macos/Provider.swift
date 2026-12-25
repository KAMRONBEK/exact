import AppKit
import ExactAppModules

final class LiveVideoModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Player.tag: Player.factory { _, events in Player(events: events) }]
  }
}

private final class Player: LocalLiveVideo_LiveVideo {
  let screen = VideoSurface()
  private var relay: LoopbackRelay?
  private var relaySource: String?
  override var view: NSView { screen }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    screen.playing = { [weak self] size in
      try? self?.emitPlaying(VideoSize(width: Int64(size.width), height: Int64(size.height)))
    }
    screen.interaction = { [weak self] event in
      try? self?.emitInteraction(event)
      self?.forward(event)
    }
    screen.disconnected = { [weak self] in self?.closeRelay() }
    screen.stalled = { [weak self] reason in try? self?.emitStalled(reason) }
  }

  override func update(_ props: Props) {
    let requested = props.interactive == true && props.relay == true ? props.source : nil
    if requested != relaySource {
      closeRelay()
      relaySource = requested
    }
    screen.interactive = props.interactive ?? false
    screen.configure(
      source: props.source, format: props.format, label: props.description,
      paused: props.paused ?? false, rotation: props.rotation ?? 0)
  }

  private func forward(_ event: VideoInput) {
    guard let relaySource else { return }
    if relay == nil {
      relay = LoopbackRelay(
        source: relaySource,
        token: ProcessInfo.processInfo.environment["VIEWER_INPUT_TOKEN"]
      ) { [weak self] in
        self?.unavailable()
      }
    }
    guard let relay else { return unavailable() }
    relay.send(event)
  }

  private func unavailable() {
    closeRelay()
    relaySource = nil
    try? emitUnavailable("Check the loopback receiver and VIEWER_INPUT_TOKEN.")
  }

  private func closeRelay() {
    relay?.stop()
    relay = nil
  }

  override func destroy() {
    screen.stop()
    relaySource = nil
    closeRelay()
  }
}
