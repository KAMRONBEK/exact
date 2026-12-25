import AVFAudio
import Foundation

#if os(iOS)
  import UIKit
#else
  import AudioToolbox
#endif

/// One operation of the engine's voice table (LLP 1096 D8). Times are milliseconds of device
/// uptime. Values are gain, playback rate and pan, and a change holds NaN for one it leaves alone.
enum SoundOperation: Sendable {
  case play(id: UInt64, src: String, at: Double, values: SIMD3<Double>)
  case change(id: UInt64, values: SIMD3<Double>, ramp: Double)
  case end(id: UInt64, at: Double)
}

/// The clock and the output, which a test replaces to render without a device.
struct SoundDevice: Sendable {
  var now: @Sendable () -> Double = { Double(DispatchTime.now().uptimeNanoseconds) / 1_000_000 }
  /// Starts an engine whose voices are attached.
  var start: @Sendable (AVAudioEngine) throws -> Void = { try $0.start() }
  /// When a finished voice gives its unit back. Rendering without a device plays nothing back.
  var finished = AVAudioPlayerNodeCompletionCallbackType.dataPlayedBack
  /// The length in milliseconds of the slices the output asks for.
  var slice: @Sendable (AVAudioEngine) -> Double = { engine in
    #if os(iOS)
      return AVAudioSession.sharedInstance().ioBufferDuration * 1000
    #else
      var frames: UInt32 = 0
      var size = UInt32(MemoryLayout<UInt32>.size)
      guard let unit = engine.outputNode.audioUnit,
        AudioUnitGetProperty(
          unit, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &frames, &size)
          == noErr
      else { return 0 }
      return Double(frames) / engine.outputNode.outputFormat(forBus: 0).sampleRate * 1000
    #endif
  }
  /// When the slice that a node rendered last is heard.
  var heard: @Sendable (AVAudioTime) -> Double? = { time in
    time.isHostTimeValid ? AVAudioTime.seconds(forHostTime: time.hostTime) * 1000 : nil
  }
}

/// Plays one session's voices. All state belongs to `queue`, so the main thread never waits.
final class SoundPlayer: @unchecked Sendable {
  private struct Glide {
    var from: Double
    var to: Double
    var at: Double
    var ramp = 0.0
    func value(_ now: Double) -> Double {
      ramp > 0 && now < at + ramp ? from + (to - from) * (now - at) / ramp : to
    }
  }

  private final class Unit {
    let node = AVAudioPlayerNode()
    let speed = AVAudioUnitVarispeed()
    let format: AVAudioFormat
    /// Whether the node renders. Playing one waits for a slice, so it stays playing.
    var playing = false
    /// When the rate last changed. The node's clock follows from the next slice.
    var changed = 0.0

    init(_ format: AVAudioFormat, in engine: AVAudioEngine) {
      self.format = format
      engine.attach(node)
      engine.attach(speed)
      engine.connect(node, to: speed, format: format)
      engine.connect(speed, to: engine.mainMixerNode, format: format)
    }

    func set(_ values: [Double], _ now: Double) {
      node.volume = Float(values[0])
      if speed.rate != Float(values[1]) {
        speed.rate = Float(values[1])
        changed = now
      }
      // An input whose pan was never set plays mono 3 dB louder, and setting 0 does not count.
      node.pan = values[2] == 0 ? .ulpOfOne : Float(values[2])
    }

    func play() {
      if !playing { node.play() }
      playing = true
    }

    /// Drops what the node plays or waits to play.
    func silence() {
      let frame = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 1)!
      frame.frameLength = 1
      for channel in 0..<Int(format.channelCount) { frame.floatChannelData![channel][0] = 0 }
      node.scheduleBuffer(frame, at: nil, options: .interrupts)
    }

    /// The frame on the node's clock that is heard at `due`, and the next one it renders. A host
    /// time instead aborts the app when it falls before the node's first frame. The filter delays
    /// a frame, and at a high rate the node's clock trails the output's: the speed unit then reads
    /// a slice in parts, and the node keeps the time of a later one.
    func frames(at due: Double, slice: Double, _ device: SoundDevice) -> (
      due: Double, next: Double
    )? {
      func read() -> (due: Double, next: Double)? {
        guard let out = speed.lastRenderTime.flatMap(device.heard), let last = node.lastRenderTime,
          last.isSampleTimeValid, let own = device.heard(last), own > device.now() - 50,
          let mine = node.playerTime(forNodeTime: last)
        else { return nil }
        let behind = slice > 0 ? (out - own) / slice : 0
        // The two times can come from neighbouring slices.
        let part = behind - behind.rounded(.down)
        let trail = part < 0.95 ? part * slice : 0
        let wait = due - speed.auAudioUnit.latency * 1000 - trail - own
        let pace = format.sampleRate * Double(speed.rate) / 1000
        return (Double(mine.sampleTime) + wait * pace, Double(mine.sampleTime))
      }
      guard let first = read() else { return nil }
      guard speed.rate >= 2 else { return first }
      // A reading between two parts of a slice comes out early.
      usleep(100)
      guard let second = read(), second.due > first.due else { return first }
      return second
    }
  }

  private struct Voice {
    let src: String
    let at: Double
    var end = Double.infinity
    var glides: [Glide]
    var unit: Unit?
    var scheduled = false
    /// Tells the current start of this voice from one that was replaced.
    var attempt = 0

    mutating func unschedule() {
      scheduled = false
      attempt += 1
    }
  }

  /// How long before its start a voice takes a unit, so that the engine is running by then.
  private static let ahead = 500.0
  /// A hit later than this is dropped.
  private static let lateness = 100.0
  private static let step = 5.0
  private static let idleTime = 5000.0
  /// Units made with the engine. More are added when more voices sound at once.
  private static let ready = 8

  let queue = DispatchQueue(label: "exact.sound", qos: .userInteractive)
  private let device: SoundDevice
  private let locate: @Sendable (String) -> URL?
  private let timer: DispatchSourceTimer
  private var buffers: [String: AVAudioPCMBuffer] = [:]
  private var loading: Set<String> = []
  private var voices: [UInt64: Voice] = [:]
  private var pool: [Unit] = []
  private(set) var engine: AVAudioEngine?
  private var quietSince: Double?
  /// Whether an interruption or the background took the output. A waiting hit does not take it back.
  private var held = false
  private var observers: [NSObjectProtocol] = []

  init(device: SoundDevice = SoundDevice(), locate: @escaping @Sendable (String) -> URL?) {
    self.device = device
    self.locate = locate
    timer = DispatchSource.makeTimerSource(flags: .strict, queue: queue)
    timer.setEventHandler { [weak self] in self?.advance() }
    timer.activate()
    observe()
  }

  deinit { timer.cancel() }

  /// Decodes files and loads the engine's units before the first hit, but opens no output.
  func prepare(_ files: [String]) {
    queue.async { for src in files { self.load(src) } }
  }

  func send(_ operations: [SoundOperation]) {
    queue.async {
      for operation in operations { self.apply(operation) }
      self.advance()
    }
  }

  func close() {
    for observer in observers { NotificationCenter.default.removeObserver(observer) }
    queue.async {
      self.voices = [:]
      self.halt()
      self.timer.cancel()
    }
  }

  private func load(_ src: String) {
    guard buffers[src] == nil, loading.insert(src).inserted else { return }
    DispatchQueue.global(qos: .userInitiated).async { [locate, queue, weak self] in
      let result = Result {
        guard let url = locate(src) else { throw CocoaError(.fileNoSuchFile) }
        let file = try AVAudioFile(forReading: url)
        let frames = AVAudioFrameCount(file.length)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: frames)
        else { throw CocoaError(.fileReadCorruptFile) }
        try file.read(into: buffer)
        return buffer
      }
      queue.async {
        guard let self else { return }
        self.loading.remove(src)
        switch result {
        case .success(let buffer):
          self.buffers[src] = buffer
          if self.loading.isEmpty, self.engine == nil { self.build() }
        case .failure(let error):
          NSLog("Sound dropped: %@: %@", src, error.localizedDescription)
          self.voices = self.voices.filter { $0.value.src != src }
        }
        self.advance()
      }
    }
  }

  private func apply(_ operation: SoundOperation) {
    let now = device.now()
    switch operation {
    case .play(let id, let src, let at, let values):
      load(src)
      held = false
      let glides = (0..<3).map { Glide(from: values[$0], to: values[$0], at: at) }
      voices[id] = Voice(src: src, at: at, glides: glides)
    case .change(let id, let values, let ramp):
      guard var voice = voices[id] else { return }
      for i in 0..<3 where !values[i].isNaN {
        voice.glides[i] = Glide(
          from: voice.glides[i].value(now), to: values[i], at: now, ramp: ramp)
      }
      if voice.scheduled, !values[1].isNaN, let engine, voice.at - now > 5 * device.slice(engine) {
        // The rate decides on which frame a start is scheduled. A node that is interrupted closer
        // to that frame can play the clip early or twice.
        voice.unit?.silence()
        voice.unschedule()
      }
      voices[id] = voice
      show(voice, now)
    case .end(let id, let at): voices[id]?.end = at
    }
  }

  private func show(_ voice: Voice, _ now: Double) {
    voice.unit?.set(voice.glides.map { $0.value(now) }, now)
  }

  /// Starts, moves and ends the voices that are due, then sleeps until the next one is.
  private func advance() {
    var next = Double.infinity
    // A burst takes longer to start than one voice, which makes none of its hits late.
    var began = device.now()
    var opened = false
    for (id, voice) in voices.sorted(by: { $0.value.at < $1.value.at }) {
      let now = device.now()
      if voice.end <= now {
        finish(id)
      } else if let unit = voice.unit {
        next = min(next, voice.end)
        if !voice.scheduled { next = min(next, schedule(id, voice, unit)) }
        if voice.glides.contains(where: { $0.ramp > 0 && $0.at + $0.ramp + Self.step > now }) {
          show(voice, now)
          next = min(next, now + Self.step)
        }
      } else if voice.at - now > Self.ahead {
        next = min(next, voice.at - Self.ahead, voice.end)
      } else {
        let buffer = buffers[voice.src]
        let running = engine?.isRunning == true
        if buffer != nil, began - voice.at <= Self.lateness, !running, !opened, !held {
          opened = true
          open()
          began = device.now()
        }
        if began - voice.at > Self.lateness {
          NSLog("Sound dropped: %@ was not ready in time", voice.src)
          voices[id] = nil
        } else if let buffer, running || !held {
          begin(id, buffer)
          if let voice = voices[id], let unit = voice.unit {
            next = min(next, schedule(id, voice, unit))
          }
        } else {
          next = min(next, voice.at + Self.lateness + 1)
        }
      }
    }
    let now = device.now()
    if voices.values.contains(where: { $0.unit != nil }) {
      quietSince = nil
      if let unit = pool.first(where: { !$0.playing }) {
        unit.play()
        next = now
      }
    } else if let engine, engine.isRunning {
      let since = quietSince ?? now
      quietSince = since
      if now - since >= Self.idleTime {
        engine.stop()
      } else {
        next = min(next, since + Self.idleTime)
      }
    }
    timer.schedule(
      deadline: next.isFinite ? .now() + max(0, next - now) / 1000 : .distantFuture,
      leeway: .nanoseconds(0))
  }

  /// Takes a unit, at best one that plays at the voice's rate already.
  private func begin(_ id: UInt64, _ buffer: AVAudioPCMBuffer) {
    guard var voice = voices[id], let engine, engine.isRunning else {
      voices[id] = nil
      return
    }
    let fits = pool.indices.filter { pool[$0].format == buffer.format }
    let playing = fits.filter { pool[$0].playing }
    let same = playing.last { pool[$0].speed.rate == Float(voice.glides[1].to) }
    let unit =
      (same ?? playing.last ?? fits.last).map { pool.remove(at: $0) }
      ?? Unit(buffer.format, in: engine)
    voice.unit = unit
    voices[id] = voice
    show(voice, max(device.now(), voice.at))
    unit.play()
  }

  /// Schedules a voice once its unit's clock follows the rate, or returns when to look again.
  private func schedule(_ id: UInt64, _ voice: Voice, _ unit: Unit) -> Double {
    guard let engine, let buffer = buffers[voice.src] else { return .infinity }
    let now = device.now()
    var time: AVAudioTime?
    if voice.at > now {
      let slice = device.slice(engine)
      let settled = min(unit.changed + slice + 2, voice.at - 3 * slice)
      if settled > now { return settled }
      guard let frames = unit.frames(at: voice.at, slice: slice, device) else { return now + 1 }
      // The node cuts the start of a clip whose first frame it has passed.
      if frames.due > frames.next {
        let frame = AVAudioFramePosition(frames.due.rounded())
        time = AVAudioTime(sampleTime: frame, atRate: buffer.format.sampleRate)
      }
    }
    voices[id]?.scheduled = true
    let attempt = voice.attempt
    unit.node.scheduleBuffer(
      buffer, at: time, options: [], completionCallbackType: device.finished
    ) { [weak self] _ in
      guard let self else { return }
      self.queue.async {
        // An engine that stops gives back the hits that still wait.
        guard let voice = self.voices[id], voice.attempt == attempt, voice.at <= self.device.now()
        else { return }
        self.finish(id)
        self.advance()
      }
    }
    return .infinity
  }

  private func finish(_ id: UInt64) {
    if let unit = voices.removeValue(forKey: id)?.unit { release(unit) }
  }

  private func release(_ unit: Unit) {
    unit.silence()
    pool.append(unit)
  }

  private func build() {
    let engine = AVAudioEngine()
    for format in Set(buffers.values.map(\.format)) {
      pool += (0..<Self.ready).map { _ in Unit(format, in: engine) }
    }
    self.engine = engine
  }

  /// Starts the output.
  private func open() {
    do {
      #if os(iOS)
        try Self.activate()
      #endif
      if engine == nil { build() }
      try engine.map(device.start)
      for unit in pool {
        // A node that played before the engine stopped takes buffers but stays silent.
        unit.node.stop()
        unit.playing = false
      }
    } catch {
      NSLog("Sound dropped: %@", error.localizedDescription)
    }
  }

  /// Ends what sounds. The next start builds an engine for the output that is then current.
  private func halt() {
    for (id, voice) in voices where voice.unit != nil {
      voices[id] = voice.at > device.now() ? voice : nil
      voices[id]?.unit = nil
      voices[id]?.unschedule()
    }
    pool = []
    engine?.stop()
    engine = nil
    quietSince = nil
  }

  private func reopen() {
    halt()
    advance()
  }

  private func observe() {
    let center = NotificationCenter.default
    #if os(iOS)
      func on(_ name: Notification.Name, _ act: @escaping @Sendable (SoundPlayer) -> Void) {
        on(name) { _ in act }
      }
      func on(
        _ name: Notification.Name,
        _ choose: @escaping @Sendable (Notification) -> (@Sendable (SoundPlayer) -> Void)?
      ) {
        observers.append(
          center.addObserver(forName: name, object: nil, queue: nil) { [weak self] note in
            guard let self, let act = choose(note) else { return }
            self.queue.async { act(self) }
          })
      }
      let hold: @Sendable (SoundPlayer) -> Void = {
        $0.held = true
        $0.reopen()
      }
      let resume: @Sendable (SoundPlayer) -> Void = {
        $0.held = false
        $0.advance()
      }
      on(AVAudioSession.interruptionNotification) { note in
        let type = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
        return type == AVAudioSession.InterruptionType.ended.rawValue ? resume : hold
      }
      on(AVAudioSession.mediaServicesWereResetNotification) { $0.reopen() }
      on(AVAudioSession.routeChangeNotification) { note in
        let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt)
          .flatMap(AVAudioSession.RouteChangeReason.init)
        guard reason == .newDeviceAvailable || reason == .oldDeviceUnavailable else { return nil }
        return { $0.reopen() }
      }
      let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String]
      if modes?.contains("audio") != true {
        on(UIApplication.didEnterBackgroundNotification, hold)
        on(UIApplication.willEnterForegroundNotification, resume)
      }
    #endif
    observers.append(
      center.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: nil) {
        [weak self] note in
        let changed = (note.object as AnyObject?).map(ObjectIdentifier.init)
        self?.queue.async {
          // A change stops the engine. One that runs has started again since.
          guard let self, let engine = self.engine, changed == ObjectIdentifier(engine),
            !engine.isRunning
          else { return }
          self.reopen()
        }
      })
  }

  #if os(iOS)
    /// The session follows `audio_session` in app.json. A category that a player or a recording
    /// chose stays.
    private static func activate() throws {
      let session = AVAudioSession.sharedInstance()
      let category: AVAudioSession.Category = soundSession.playback ? .playback : .ambient
      if [.ambient, .soloAmbient].contains(session.category), session.category != category {
        try session.setCategory(category, options: soundSession.mixes ? [.mixWithOthers] : [])
      }
      try session.setActive(true)
    }
  #endif
}
