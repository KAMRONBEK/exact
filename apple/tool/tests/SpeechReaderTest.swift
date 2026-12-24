import Foundation

struct SpeechUtteranceInfo: Sendable {
  let id: String
}

struct SpeechSynthesisState: Equatable {
  let utterance: String
  let charIndex, charLength: Double
}

enum ModuleCallError: Error {
  case declaredRefusal(reason: String)
}

protocol AVSpeechSynthesizerDelegate {}
struct AVSpeechSynthesisVoice {
  static let unblock = DispatchSemaphore(value: 0)
  static let started = AsyncStream<Void>.makeStream()
  init?(language: String) {
    if language == "missing" { return nil }
    if language == "blocked" {
      Self.started.continuation.yield()
      Self.unblock.wait()
    }
  }
}

class AVSpeechUtterance {
  var voice: AVSpeechSynthesisVoice?
  init(string: String) {}
}

class AVSpeechSynthesizer {
  enum Boundary { case immediate }
  weak var delegate: SpeechReader?
  var spoken = [AVSpeechUtterance]()
  func speak(_ utterance: AVSpeechUtterance) { spoken.append(utterance) }
  func stopSpeaking(at: Boundary) {}
}

@main
struct ReadAlong {
  @MainActor static func main() async throws {
    DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
      print("Speech request did not retire")
      exit(1)
    }
    let reader = SpeechReader()
    var states = reader.states().makeAsyncIterator()
    let idle = await states.next()!
    var lookups = AVSpeechSynthesisVoice.started.stream.makeAsyncIterator()
    let stalled = Task { try await reader.speak("stalled", lang: "blocked") }
    await lookups.next()
    let first = try await reader.speak("🍵を飲む", lang: "ja-JP")
    guard case .failure(is CancellationError) = await stalled.result else { fatalError() }
    let voice = reader.output
    precondition(voice.spoken.count == 1)
    AVSpeechSynthesisVoice.unblock.signal()
    let old = voice.spoken[0]
    func range(_ u: AVSpeechUtterance, _ start: Int, _ length: Int) {
      reader.speechSynthesizer(
        voice, willSpeakRangeOfSpeechString: NSRange(location: start, length: length), utterance: u)
    }
    func check(_ id: String = "", _ start: Double = 0, _ length: Double = 0) async {
      await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
      var sample = reader.states().makeAsyncIterator()
      let state = await sample.next()
      precondition(
        state == SpeechSynthesisState(utterance: id, charIndex: start, charLength: length))
    }
    range(old, 2, 1)
    range(old, 0, 1)
    range(old, 1, 2)
    range(old, 4, 2)
    await check(first.id, 2, 1)
    let next = try await reader.speak("本を読む", lang: "ja-JP")
    precondition(next.id != first.id)
    let current = voice.spoken[1]
    range(current, 3, 1)
    range(old, 0, 2)
    reader.speechSynthesizer(voice, didFinish: old)
    reader.speechSynthesizer(voice, didCancel: old)
    await check(next.id, 3, 1)
    reader.speechSynthesizer(voice, didFinish: current)
    range(current, 1, 1)
    await check()
    _ = try await reader.speak("🍵", lang: "ja-JP")
    reader.stop()
    range(voice.spoken[2], 0, 2)
    await check()
    do {
      _ = try await reader.speak("🍵", lang: "missing")
      fatalError("Accepted a missing voice")
    } catch ModuleCallError.declaredRefusal {
      await check()
      precondition(voice.spoken.count == 3)
    }

    let pending = Task { try await reader.speak("pending", lang: "blocked") }
    await lookups.next()
    let waiting = await states.next()!
    precondition(!waiting.utterance.isEmpty)
    pending.cancel()
    guard case .failure(is CancellationError) = await pending.result else { fatalError() }
    let cancelled = await states.next()
    precondition(cancelled == idle)
    AVSpeechSynthesisVoice.unblock.signal()
    reader.close()
    let end = await states.next()
    precondition(end == nil)
    print("SpeechReader passed")
  }
}

extension SpeechReader {
  var output: AVSpeechSynthesizer { voice }
}
