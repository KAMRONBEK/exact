@preconcurrency import AVFoundation
import ExactModules

func ms(_ value: Int) -> CMTime {
  CMTime(value: Int64(value), timescale: 1000)
}

func packet(_ time: Int) throws -> CMSampleBuffer {
  let format = AVAudioFormat(
    commonFormat: .pcmFormatInt16, sampleRate: 48000, channels: 1, interleaved: true)!
  let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 4800)!
  pcm.frameLength = 4800
  pcm.int16ChannelData![0].initialize(repeating: 16384, count: 4800)
  var sample: CMSampleBuffer?
  guard
    CMAudioSampleBufferCreateWithPacketDescriptions(
      allocator: nil, dataBuffer: nil, dataReady: false, makeDataReadyCallback: nil, refcon: nil,
      formatDescription: format.formatDescription, sampleCount: 4800,
      presentationTimeStamp: ms(time), packetDescriptions: nil, sampleBufferOut: &sample) == noErr,
    let sample,
    CMSampleBufferSetDataBufferFromAudioBufferList(
      sample, blockBufferAllocator: nil,
      blockBufferMemoryAllocator: nil, flags: 0, bufferList: pcm.audioBufferList) == noErr,
    CMSampleBufferSetDataReady(sample) == noErr
  else { throw CocoaError(.fileReadCorruptFile) }
  return sample
}

func frame(_ time: Int) throws -> CMSampleBuffer {
  var image: CVPixelBuffer?
  CVPixelBufferCreate(nil, 640, 480, kCVPixelFormatType_32BGRA, nil, &image)
  let pixels = image!
  CVPixelBufferLockBaseAddress(pixels, [])
  memset(CVPixelBufferGetBaseAddress(pixels), 0, CVPixelBufferGetDataSize(pixels))
  CVPixelBufferUnlockBaseAddress(pixels, [])
  return try CMSampleBuffer(
    imageBuffer: pixels, formatDescription: CMVideoFormatDescription(imageBuffer: pixels),
    sampleTiming: CMSampleTimingInfo(
      duration: ms(100), presentationTimeStamp: ms(time), decodeTimeStamp: .invalid))
}

func samples(_ packet: CMSampleBuffer) throws -> [Int16] {
  let data = packet.dataBuffer!
  var values = [Int16](repeating: 0, count: data.dataLength / 2)
  try values.withUnsafeMutableBytes { try data.copyDataBytes(to: $0) }
  return values
}

@main
struct Probe {
  static func main() async throws {
    let checks = Checks()
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID()).mp4")
    let movie = try MovieWriter(url: url)
    for clock in [CMTime.invalid, ms(100), ms(90)] {
      var sound = MovieSound()
      try sound.setMuted(true, at: ms(100))
      do {
        try sound.setMuted(false, at: clock)
        checks.that(false, "an uncertain clock enabled sound")
      } catch {
        let late = try samples(sound.filter(packet(100), at: ms(400)))
        checks.that(late.allSatisfy { $0 == 0 }, "a delayed muted packet leaked")
      }
    }
    let limit = ms(600_000)
    checks.that(try MovieWriter.durationMs(limit) == 600_000, "refused a take at the limit")
    let over = try? MovieWriter.durationMs(limit + CMTime(value: 1, timescale: 48000))
    checks.that(over == nil, "accepted a movie over ten minutes")
    try movie.sound.setMuted(false, at: ms(0))
    let early = try? samples(movie.sound.filter(packet(0), at: ms(0)))
    checks.that(early?.allSatisfy { $0 == 0 } == true, "same-tick audio must stay silent")
    try movie.append(packet(100), video: false, at: ms(200))
    checks.that(movie.writer.status == .unknown, "audio chose the start of the movie")
    try movie.sound.setMuted(true, at: ms(250))
    try movie.sound.setMuted(false, at: ms(750))
    var meter = movie.sound
    let split = try meter.filter(packet(200), at: ms(950))
    let raw = try samples(split)
    checks.that(
      raw.prefix(2400).allSatisfy { $0 == 16384 } && raw.suffix(2400).allSatisfy { $0 == 0 },
      "a packet crossing mute was not split at the capture mark")
    for time in stride(from: 0, to: 1000, by: 100) {
      let limit = ContinuousClock.now + .seconds(10)
      while time > 0
        && !(movie.video.isReadyForMoreMediaData && movie.audio.isReadyForMoreMediaData)
      {
        guard ContinuousClock.now < limit else {
          checks.that(false, "writer stalled")
          return
        }
        try await Task.sleep(for: .milliseconds(5))
      }
      try movie.append(frame(time), video: true, at: ms(time + 1000))
      if time == 0 {
        try movie.append(packet(-100), video: false, at: .invalid)
      }
      try movie.append(packet(time), video: false, at: ms(time + 1000))
    }
    let session = ExactMediaSession()
    let outputFile = try await movie.finish(in: session)
    checks.that(abs(outputFile.durationMs - 1000) <= 25, "a delayed packet truncated the take")
    let path = outputFile.path!
    let file = try await session.readFile(path)
    checks.that(try file == Data(contentsOf: url), "the lease returned different movie bytes")
    let asset = AVURLAsset(url: url)
    let tracks = try await asset.load(.tracks)
    checks.that(tracks.count == 2, "the MP4 needs two tracks")
    let audio = tracks.first { $0.mediaType == .audio }!
    let video = tracks.first { $0.mediaType == .video }!
    let a = try await audio.load(.timeRange)
    let v = try await video.load(.timeRange)
    checks.that(a.start == v.start, "tracks started apart")
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: audio,
      outputSettings: [
        AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 16,
        AVLinearPCMIsFloatKey: false,
      ])
    reader.add(output)
    checks.that(reader.startReading(), "the MP4 could not be opened")
    var decoded: [Int16] = []
    while let packet = output.copyNextSampleBuffer() {
      decoded += try samples(packet)
    }
    checks.that(reader.status == .completed && decoded.count >= 47000, "missing decoded audio")
    checks.that(
      decoded[18000..<30000].allSatisfy { abs(Int($0)) < 5 }, "muted samples reached the MP4")
    for at in [4800, 42000] {
      checks.that(decoded[at..<(at + 2400)].contains { $0 > 8000 }, "missing enabled sound")
    }
    try await session.removeFile(path)
    checks.that(!FileManager.default.fileExists(atPath: url.path), "the deleted movie survived")
    let burst = try MovieWriter(url: url)
    try burst.sound.setMuted(false, at: .zero)
    for time in stride(from: 0, to: 800, by: 100) {
      try burst.append(frame(time), video: true, at: ms(time + 1000))
      try burst.append(packet(time), video: false, at: ms(time + 1000))
    }
    let short = try await burst.finish(in: session)
    checks.that(short.durationMs > 0, "a burst of samples aborted the movie")
    try await session.removeFile(short.path!)
    let silent = try MovieWriter(url: url)
    try silent.append(frame(0), video: true, at: ms(0))
    let incomplete = try? await silent.finish(in: session)
    checks.that(incomplete == nil, "published a movie with no microphone track")
    checks.that(!FileManager.default.fileExists(atPath: url.path), "a partial take survived")
    // The writer started, but its video input could not accept the first frame.
    let blocked = try MovieWriter(url: url)
    checks.that(blocked.writer.startWriting(), "could not start the empty writer")
    let empty = try? await blocked.finish(in: session)
    checks.that(empty == nil && blocked.writer.status == .cancelled, "stop left a writer running")
    #if os(iOS)
      try await ExactMediaModule.probeCapture(checks)
    #endif
    checks.finish()
  }
}
