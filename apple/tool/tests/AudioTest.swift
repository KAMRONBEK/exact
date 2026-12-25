import AVFoundation

@MainActor class ExactModule {
  func destroy() {}
}
struct TransportPosition { let take: Double, timeMs: Double, startClockMs: Double? }
struct CallContext {}
struct LocalAudio_TransportTimeArgs {}
struct LocalAudio_StopTransportArgs {}
enum ModuleCallError: Error {
  case invalidArgument(field: String, detail: String)
  case declaredRefusal(reason: String)
}
struct SoundCue {
  var sample: Int64 = 0
  let atMs: Double
  let gain: Double
}
struct LocalAudio_ScheduleSoundsArgs {
  let durationMs: Int64 = 100
  let cues: [SoundCue]
  let gate: DispatchSemaphore?
  var samples: [String] {
    if let gate {
      precondition(gate.wait(timeout: .now() + 10) == .success)
      gate.signal()
    }
    return ["AEAAwA==", "yTI="]
  }
}

@MainActor final class AVAudioSession {
  static func sharedInstance() -> AVAudioSession { AVAudioSession() }
  let outputLatency = 0.02
}

@MainActor final class AVAudioEngine {
  var running = false
  nonisolated var isRunning: Bool { MainActor.assumeIsolated { running } }
  var stopped = false
  var player: AVAudioPlayerNode!
  let mainMixerNode: Void = ()
  func attach(_ node: AVAudioPlayerNode) { player = node }
  func connect(_ node: AVAudioPlayerNode, to: Void, format: AVAudioFormat) {
    precondition(format.sampleRate == 48000 && format.channelCount == 1)
  }
  func start() throws {
    running = true
  }
  func stop() {
    running = false
    stopped = true
  }
}

@MainActor final class AVAudioPlayerNode {
  var sampleTime: Int64 = 3000
  var sampleRate = 48000.0
  var playing = false
  var completed: (() -> Void)?
  /// The device clock read 100 s when frame `sampleTime` was rendered.
  var clock = AVAudioTime(hostTime: AVAudioTime.hostTime(forSeconds: 100))
  var lastRenderTime: AVAudioTime? { playing ? clock : nil }
  func playerTime(forNodeTime: AVAudioTime) -> AVAudioPlayerNode? { self }
  func scheduleBuffer(
    _ buffer: AVAudioPCMBuffer, completionCallbackType: AVAudioPlayerNodeCompletionCallbackType,
    completionHandler: @escaping (AVAudioPlayerNodeCompletionCallbackType) -> Void
  ) {
    completed = { completionHandler(.dataPlayedBack) }
    let frames = buffer.floatChannelData![0]
    precondition(buffer.frameLength == 4800 && completionCallbackType == .dataPlayedBack)
    precondition(frames[0] == 0 && frames[1] == 0.119027704)
    precondition(frames[59] == 0 && frames[60] == 0.75 && frames[61] == -0.75)
  }
  func play() { playing = completed != nil }
}

extension AudioModule {
  var engine: AVAudioEngine? { playing?.0 }
}

@main struct AudioTest {
  @MainActor static func main() async throws {
    let module = AudioModule()
    let context = CallContext()
    func start(
      _ at: Double = 1.25, sample: Int64 = 0, gain: Double = 0.5, gate: DispatchSemaphore? = nil
    ) async throws -> Double {
      let cues = [
        SoundCue(sample: sample, atMs: at, gain: gain), SoundCue(atMs: at, gain: 1),
        SoundCue(sample: 1, atMs: 1.0 / 96, gain: 0.2),
        SoundCue(sample: 1, atMs: 1.0 / 96, gain: 0.1),
      ]
      return try await module.scheduleSounds(context: context, args: .init(cues: cues, gate: gate))
    }
    func expect(_ take: Double, _ ms: Double, start: Double? = nil) async throws {
      let value = try await module.transportTime(context: context, args: .init())
      precondition(
        value.take == take && value.timeMs == ms, "Expected \(take) at \(ms), got \(value)")
      precondition(
        start == nil ? value.startClockMs == nil : abs(value.startClockMs! - start!) < 0.001,
        "Expected a start at \(String(describing: start)), got \(value)")
    }

    // Queue the second call on this actor, then hold the detached mix until that call returns.
    let gate = DispatchSemaphore(value: 0)
    let invalid = Task { @MainActor in
      defer { gate.signal() }
      return try? await start(99.999)
    }
    let take = try await start(gate: gate)
    let refused = await invalid.value
    precondition(refused == nil)
    let engine = module.engine!
    let badIndex = try? await start(sample: .max)
    let badTime = try? await start(.nan)
    let badGain = try? await start(gain: .nan)
    precondition(badIndex == nil && badTime == nil && badGain == nil)
    // The first frame left 62.5 ms before the last, and takes 20 ms to the output.
    engine.player.clock = AVAudioTime(sampleTime: 3000, atRate: 48000)
    try await expect(take, 62.5)
    engine.player.clock = AVAudioTime(hostTime: AVAudioTime.hostTime(forSeconds: 100))
    try await expect(take, 62.5, start: 99957.5)
    // Playback stalls for 200 ms.
    engine.player.clock = AVAudioTime(hostTime: AVAudioTime.hostTime(forSeconds: 100.2))
    try await expect(take, 62.5, start: 100157.5)
    engine.player.sampleRate = 0
    try await expect(take, 0, start: 100157.5)
    engine.player.sampleRate = 48000
    engine.stop()
    try await expect(0, 0)

    // A stop can trigger the callback or follow it before the main actor runs.
    for interrupted in [true, false] {
      let next = try await start()
      let current = module.engine!
      current.running = !interrupted
      current.player.completed!()
      current.running = false
      let deadline = ContinuousClock.now + .seconds(10)
      while !current.stopped && ContinuousClock.now < deadline { await Task.yield() }
      precondition(current.stopped)
      try await expect(
        interrupted ? 0 : next, interrupted ? 0 : 100, start: interrupted ? nil : 99957.5)
    }

    for destroy in [false, true] {
      _ = try await start()
      let engine = module.engine!
      let hold = DispatchSemaphore(value: 0)
      let stop = Task { @MainActor in
        defer { hold.signal() }
        if destroy {
          module.destroy()
        } else {
          try await module.stopTransport(context: context, args: .init())
        }
      }
      let cancelled = try? await start(gate: hold)
      try await stop.value
      precondition(cancelled == nil && module.engine == nil && !engine.isRunning)
      try await expect(0, 0)
    }
  }
}
