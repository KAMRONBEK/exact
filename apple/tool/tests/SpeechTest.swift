import AVFoundation
import Speech

@MainActor class ExactModule {
  let context = Permissions()
  func destroy() {}
}
@MainActor final class Permissions {
  enum Grant { case microphone }
  var limit = Duration.seconds(60)
  func request(_: Grant, for _: CallContext) async throws -> Bool { true }
}
struct CallContext {}
struct LocalSpeech_StartListeningArgs { let locale = "ja-JP" }
struct LocalSpeech_StopListeningArgs {}
enum ModuleCallError: Error {
  case busy(resource: String)
  case declaredRefusal(reason: String)
}

@MainActor final class AVAudioEngine {
  var running = false
  let inputNode = Input()
  func start() throws { running = true }
  func stop() { running = false }
}
@MainActor struct Input {
  func outputFormat(forBus: Int) -> AVAudioFormat {
    AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1)!
  }
  func installTap(
    onBus: Int, bufferSize: Int, format: AVAudioFormat,
    block: @escaping @Sendable (AVAudioPCMBuffer, Void) -> Void
  ) {}
  func removeTap(onBus: Int) {}
}

final class SFSpeechAudioBufferRecognitionRequest {
  var requiresOnDeviceRecognition = false
  var shouldReportPartialResults = false
  var ended = false
  func append(_: AVAudioPCMBuffer) {}
  func endAudio() { ended = true }
}
struct Words {
  let formattedString: String
  var bestTranscription: Words { self }
  var isFinal = false
}
@MainActor final class SFSpeechRecognitionTask {
  let request: SFSpeechAudioBufferRecognitionRequest
  let send: (Words?, Error?) -> Void
  var cancelled = false
  init(_ request: SFSpeechAudioBufferRecognitionRequest, _ send: @escaping (Words?, Error?) -> Void)
  {
    self.request = request
    self.send = send
  }
  func cancel() { cancelled = true }
}
@MainActor struct SFSpeechRecognizer {
  init?(locale: Locale) {}
  let isAvailable = true
  let supportsOnDeviceRecognition = true
  nonisolated static func requestAuthorization(
    _ reply: @escaping (SFSpeechRecognizerAuthorizationStatus) -> Void
  ) {
    nonisolated(unsafe) let reply = reply
    DispatchQueue.global().async { reply(.authorized) }
  }
  func recognitionTask(
    with request: SFSpeechAudioBufferRecognitionRequest,
    _ send: @escaping (Words?, Error?) -> Void
  ) -> SFSpeechRecognitionTask {
    SFSpeechRecognitionTask(request, send)
  }
}

extension SpeechModule {
  var microphone: AVAudioEngine { engine }
  var take: SFSpeechRecognitionTask? { recognition }
}

@main struct SpeechTest {
  @MainActor static func main() async throws {
    let module = SpeechModule()
    let context = CallContext()
    func start() async throws -> SFSpeechRecognitionTask {
      let started = try await module.startListening(context: context, args: .init())
      precondition(started && !module.take!.request.ended)
      return module.take!
    }
    func wait(_ done: () -> Bool) async {
      let deadline = ContinuousClock.now + .seconds(10)
      while !done() && ContinuousClock.now < deadline { await Task.yield() }
      precondition(done())
    }
    /// Presses Stop and returns once the microphone is off.
    func stop(_ take: SFSpeechRecognitionTask) async -> Task<String, Error> {
      let stop = Task { try await module.stopListening(context: context, args: .init()) }
      await wait { !module.microphone.running }
      precondition(take.request.ended, "The recognizer still waits for audio")
      precondition(!take.cancelled, "The last words cannot arrive")
      return stop
    }
    func expect(_ text: String, _ stop: Task<String, Error>) async throws {
      let words = try await stop.value
      precondition(words == text, "Expected \(text), got \(words)")
    }
    let error = CocoaError(.featureUnsupported)

    var take = try await start()
    take.send(Words(formattedString: "東京"), nil)
    var words = await stop(take)
    let again = Task { try await module.stopListening(context: context, args: .init()) }
    let early = try? await start()
    precondition(early == nil, "A take started before the last one ended")
    precondition(!take.cancelled)
    take.send(Words(formattedString: "東京駅", isFinal: true), nil)
    try await expect("東京駅", words)
    try await expect("東京駅", again)

    // A silent take ends with an error. Its late words stay out of the next take.
    let silent = try await start()
    words = await stop(silent)
    silent.send(nil, error)
    try await expect("", words)
    take = try await start()
    silent.send(Words(formattedString: "古い", isFinal: true), nil)
    take.send(Words(formattedString: "新しい"), nil)
    words = await stop(take)
    take.send(nil, error)
    try await expect("新しい", words)

    // An error before Stop fails the call.
    take = try await start()
    take.send(Words(formattedString: "途中"), error)
    let failed = try? await module.stopListening(context: context, args: .init())
    precondition(failed == nil && take.cancelled)

    for discard in [true, false] {
      take = try await start()
      take.send(Words(formattedString: "途中"), nil)
      words = await stop(take)
      let other = Task { try await module.stopListening(context: context, args: .init()) }
      if discard { module.destroy() } else { words.cancel() }
      await wait { take.cancelled }
      let kept = try? await words.value
      let old = try? await other.value
      precondition(kept == nil && old == nil)
    }

    module.context.limit = .milliseconds(1)
    take = try await start()
    take.send(Words(formattedString: "ここまで"), nil)
    words = await stop(take)
    await wait { take.cancelled }
    try await expect("ここまで", words)
  }
}
