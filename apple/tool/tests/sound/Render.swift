// Renders the player without a device, in slices of 5 ms, and reads what it drew.
import AVFAudio
import Foundation

#if os(iOS)
  import UIKit
  let soundSession = (playback: true, mixes: true)
#endif

final class Clock: @unchecked Sendable {
  var now = 0.0
  var starts = 0
  /// How long after it is rendered a slice is heard.
  var latency = 0.0
  var refuses = false
}

@main
struct Render {
  static let rate = 48000.0
  static let frames: AVAudioFrameCount = 240

  static func wav(_ name: String, _ seconds: Double, in dir: URL, _ wave: (Double) -> Double)
    throws
  {
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1)!
    let count = Int(rate * seconds)
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count))!
    buffer.frameLength = AVAudioFrameCount(count)
    for i in 0..<count { buffer.floatChannelData![0][i] = Float(wave(Double(i) / rate)) }
    let settings: [String: Any] = [
      AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1,
      AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false,
    ]
    let file = try AVAudioFile(forWriting: dir.appendingPathComponent(name), settings: settings)
    try file.write(from: buffer)
  }

  static func main() throws {
    let dir = URL(fileURLWithPath: CommandLine.arguments[1])
    try wav("click.wav", 0.02, in: dir) { _ in 0.5 }
    try wav("hum.wav", 2, in: dir) { 0.5 * sin(2 * .pi * 500 * $0) }

    let clock = Clock()
    var device = SoundDevice()
    device.now = { clock.now }
    device.finished = .dataRendered
    device.slice = { _ in 5 }
    // Without a device a node's time is where the next slice begins.
    device.heard = { _ in clock.now + clock.latency }
    device.start = { engine in
      clock.starts += 1
      if clock.refuses { throw CocoaError(.featureUnsupported) }
      let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
      if !engine.isInManualRenderingMode {
        try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: frames)
      }
      try engine.start()
    }
    let player = SoundPlayer(device: device) { dir.appendingPathComponent($0) }

    var left: [Float] = []
    var right: [Float] = []
    func render(_ milliseconds: Int) throws {
      for _ in 0..<milliseconds / 5 {
        player.send([])
        try player.queue.sync {
          var drawn = [[Float]](repeating: [Float](repeating: 0, count: Int(frames)), count: 2)
          if let engine = player.engine, engine.isRunning {
            let out = AVAudioPCMBuffer(
              pcmFormat: engine.manualRenderingFormat, frameCapacity: frames)!
            guard try engine.renderOffline(frames, to: out) == .success else {
              fatalError("the engine rendered no slice")
            }
            for channel in 0..<2 {
              drawn[channel] = Array(
                UnsafeBufferPointer(start: out.floatChannelData![channel], count: Int(frames)))
            }
          }
          left += drawn[0]
          right += drawn[1]
          clock.now += 5
        }
      }
    }
    func onsets(from start: Int) -> [Double] {
      var found: [Double] = []
      var quiet = 1000
      for i in start..<left.count {
        if abs(left[i]) > 0.05 {
          if quiet > 200 { found.append(Double(i - start) / rate * 1000) }
          quiet = 0
        } else {
          quiet += 1
        }
      }
      return found
    }
    /// Upward zero crossings on the right in the last 40 ms.
    func cycles() -> Int {
      let tail = right.suffix(40 * 48)
      return zip(tail, tail.dropFirst()).filter { $0 <= 0 && $1 > 0 }.count
    }
    func check(_ passed: Bool, _ what: String) {
      guard !passed else { return }
      print("FAILED:", what)
      exit(1)
    }

    let even = SIMD3(1.0, 1, 0)
    player.prepare(["click.wav", "hum.wav"])
    // A hit asked for before its file is decoded waits for the file.
    player.send([.play(id: 1, src: "click.wav", at: 0, values: even)])
    let limit = Date() + 30
    while player.queue.sync(execute: { player.engine?.isRunning != true }) && Date() < limit {
      usleep(1000)
    }
    try render(100)
    check(onsets(from: 0).count == 1, "the first hit plays once its file is decoded")
    // The middle of the 20 ms click, at 0.5 from a mono file, comes 3 dB lower on each side.
    if let first = left.firstIndex(where: { $0 > 0.05 }) {
      check(abs(left[first + 480] - 0.354) < 0.01, "the centre plays at \(left[first + 480])")
    }

    let base = clock.now
    var start = left.count
    player.send(
      (0..<3).map {
        .play(
          id: UInt64(10 + $0), src: "click.wav", at: base + 100 + Double($0) * 125,
          values: SIMD3(1, [1, 2, 0.5][$0], 0))
      })
    try render(500)
    let hits = onsets(from: start)
    print("hits", hits)
    check(hits.count == 3, "three hits, got \(hits)")
    for (hit, due) in zip(hits, [100.0, 225, 350]) {
      check(abs(hit - due) < 0.5, "a hit due at \(due) ms started at \(hit) ms")
    }

    // A waiting hit keeps its time and gain while its rate changes.
    start = left.count
    player.send([.play(id: 18, src: "click.wav", at: clock.now + 60, values: even)])
    for i in 1...10 {
      player.send([.change(id: 18, values: SIMD3(.nan, 1 + Double(i) / 10, .nan), ramp: 0)])
      try render(5)
    }
    try render(50)
    let kept = onsets(from: start)
    check(kept.count == 1 && abs(kept[0] - 60) < 3, "a changed hit due at 60 ms: \(kept)")

    start = left.count
    player.send([.play(id: 19, src: "click.wav", at: clock.now - 101, values: even)])
    try render(50)
    check(onsets(from: start).isEmpty, "a hit more than 100 ms late is dropped")

    player.send([.play(id: 20, src: "hum.wav", at: clock.now, values: even)])
    try render(100)
    let low = cycles()
    player.send([.change(id: 20, values: SIMD3(.nan, 2, 1), ramp: 20)])
    try render(80)
    let high = cycles()
    print("cycles in 40 ms", low, high)
    check(abs(low - 20) <= 1 && abs(high - 40) <= 1, "the pitch doubles")
    let tail = 40 * 48
    check(left.suffix(tail).allSatisfy { abs($0) < 0.001 }, "a right pan leaves the left silent")
    check(right.suffix(tail).contains { $0 > 0.4 }, "a right pan plays on the right")

    // The hum still sounds, and a scheduled hit waits.
    player.send([
      .play(id: 21, src: "click.wav", at: clock.now + 50, values: even),
      .end(id: 20, at: clock.now), .end(id: 21, at: clock.now),
    ])
    // A stop takes effect at the next slices, and the speed unit's filter has a short tail.
    try render(15)
    start = left.count
    try render(200)
    check(
      left[start...].allSatisfy { $0 == 0 } && right[start...].allSatisfy { $0 == 0 },
      "stopping leaves silence")

    // An output change ends what sounds. The next hit starts a new engine.
    player.send([.play(id: 30, src: "hum.wav", at: clock.now, values: even)])
    try render(50)
    let old = player.queue.sync { player.engine }
    player.send([.play(id: 32, src: "click.wav", at: clock.now + 200, values: even)])
    try render(50)
    old?.stop()
    start = left.count
    NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: old)
    try render(200)
    let moved = onsets(from: start)
    check(moved.count == 1 && abs(moved[0] - 150) < 0.5, "only the waiting hit plays: \(moved)")
    // This hit is due before the first slice of its new engine is heard.
    clock.latency = 20
    start = left.count
    player.send([.play(id: 31, src: "click.wav", at: clock.now + 10, values: even)])
    try render(50)
    clock.latency = 0
    check(clock.starts == 2, "the next hit starts the engine, \(clock.starts) starts")
    let whole = left[start...].filter { abs($0) > 0.3 }.count
    check(whole > 900, "a hit due before the first slice plays whole, not \(whole) frames")

    try render(4000)
    check(player.queue.sync { player.engine?.isRunning == true }, "the engine waits 5 s")
    try render(1500)
    check(player.queue.sync { player.engine?.isRunning == false }, "an idle engine stops")

    clock.starts = 0
    clock.refuses = true
    player.send((40..<44).map { .play(id: $0, src: "click.wav", at: clock.now, values: even) })
    try render(20)
    check(
      clock.starts == 1, "a burst asks once for an output that refuses, not \(clock.starts) times")
    clock.refuses = false

    #if os(iOS)
      let center = NotificationCenter.default
      func interrupt(_ type: AVAudioSession.InterruptionType) {
        center.post(
          name: AVAudioSession.interruptionNotification, object: nil,
          userInfo: [AVAudioSessionInterruptionTypeKey: type.rawValue])
      }
      let session = AVAudioSession.sharedInstance()
      check(
        session.category == .playback && session.categoryOptions.contains(.mixWithOthers),
        "the session follows app.json, not \(session.category.rawValue)")
      for (lose, regain) in [
        ({ interrupt(.began) }, { interrupt(.ended) }),
        (
          { center.post(name: UIApplication.didEnterBackgroundNotification, object: nil) },
          { center.post(name: UIApplication.willEnterForegroundNotification, object: nil) }
        ),
      ] {
        clock.starts = 0
        start = left.count
        let id = UInt64(clock.now)
        player.send([
          .play(id: id, src: "hum.wav", at: clock.now, values: even),
          .play(id: id + 1, src: "click.wav", at: clock.now + 200, values: even),
          .play(id: id + 2, src: "click.wav", at: clock.now + 600, values: even),
        ])
        try render(50)
        lose()
        try render(350)
        check(clock.starts == 1, "a waiting hit leaves a lost output alone, \(clock.starts) starts")
        regain()
        try render(300)
        let heard = onsets(from: start)
        check(heard.count == 2 && abs(heard[1] - 600) < 3, "only the later hit plays: \(heard)")
        lose()
        player.send([.play(id: id + 3, src: "click.wav", at: clock.now, values: even)])
        try render(50)
        check(clock.starts == 3, "a new sound takes the output back, \(clock.starts) starts")
        lose()
      }
    #endif
    player.close()
    print("sound player passed")
  }
}
