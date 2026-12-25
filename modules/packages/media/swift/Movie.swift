@preconcurrency import AVFoundation
import ExactModules

private let invalidTake = ModuleCallError.declaredRefusal(
  reason: "Record again with a live front camera and microphone on one clock.")

// Capture timestamps and mute edges are readings of the same session clock.
// Only complete frames inside an enabled interval may reach the encoder.
struct MovieSound {
  private var enabled: CMTime?
  private var intervals: [CMTimeRange] = []
  private var last = CMTime.invalid

  mutating func setMuted(_ muted: Bool, at time: CMTime) throws {
    guard time.isNumeric, !last.isValid || time > last else { throw invalidTake }
    last = time
    if muted, let start = enabled {
      intervals.append(CMTimeRange(start: start, end: time))
      enabled = nil
    } else if !muted && enabled == nil {
      enabled = time
    }
  }

  mutating func filter(_ sample: CMSampleBuffer, at now: CMTime) throws -> CMSampleBuffer {
    let start = sample.presentationTimeStamp
    guard let format = sample.formatDescription,
      let pcm = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
      pcm.mFormatID == kAudioFormatLinearPCM,
      pcm.mFormatFlags & kAudioFormatFlagIsNonInterleaved == 0,
      pcm.mFormatFlags & (kAudioFormatFlagIsFloat | kAudioFormatFlagIsSignedInteger) != 0,
      let rate = Int32(exactly: pcm.mSampleRate), rate > 0,
      let data = sample.dataBuffer, start.isNumeric, now.isNumeric, last.isNumeric, now >= last,
      data.dataLength == sample.numSamples * Int(pcm.mBytesPerFrame)
    else { throw invalidTake }
    last = now
    let end = start + CMTime(value: Int64(sample.numSamples), timescale: rate)
    guard end.isNumeric, end > start else { throw invalidTake }
    intervals.removeAll { $0.end <= start }
    if let enabled, start >= enabled, end <= now { return sample }

    // Do not modify the capture buffer. Other consumers may still own it.
    let copy = try CMBlockBuffer(length: data.dataLength)
    try copy.fillDataBytes(with: 0)
    var ranges = intervals
    if let enabled { ranges.append(CMTimeRange(start: enabled, end: now)) }
    for range in ranges where range.end > start && range.start < end {
      let lo = (max(start, range.start) - start).convertScale(
        rate, method: .roundTowardPositiveInfinity)
      let hi = (min(end, range.end) - start).convertScale(
        rate, method: .roundTowardNegativeInfinity)
      guard hi > lo else { continue }
      guard lo.value >= 0, hi.value <= sample.numSamples else { throw invalidTake }
      let stride = Int(pcm.mBytesPerFrame)
      let bytes = Int(lo.value) * stride..<Int(hi.value) * stride
      try data[bytes].withContiguousStorage { try copy[bytes].replaceDataBytes(with: $0) }
    }
    var result: CMSampleBuffer?
    guard
      CMAudioSampleBufferCreateReadyWithPacketDescriptions(
        allocator: nil, dataBuffer: copy, formatDescription: format, sampleCount: sample.numSamples,
        presentationTimeStamp: start, packetDescriptions: nil, sampleBufferOut: &result) == noErr,
      let result
    else { throw invalidTake }
    return result
  }
}

// All writes, clock readings and transitions run on the capture delegate queue.
final class MovieWriter {
  let writer: AVAssetWriter
  let video: AVAssetWriterInput
  let audio = AVAssetWriterInput(
    mediaType: .audio,
    outputSettings: [
      AVFormatIDKey: kAudioFormatMPEG4AAC, AVNumberOfChannelsKey: 1, AVSampleRateKey: 48000,
    ])
  var sound = MovieSound()
  private var firstFrame: CMTime?

  init(url: URL, portrait: Bool = false) throws {
    video = AVAssetWriterInput(
      mediaType: .video,
      outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264,
        AVVideoWidthKey: portrait ? 480 : 640, AVVideoHeightKey: portrait ? 640 : 480,
      ])
    writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
    writer.movieFragmentInterval = CMTime(seconds: 1, preferredTimescale: 600)
    for input in [video, audio] {
      input.expectsMediaDataInRealTime = true
      guard writer.canAdd(input) else { throw invalidTake }
      writer.add(input)
    }
  }

  func append(_ sample: CMSampleBuffer, video isVideo: Bool, at now: CMTime) throws {
    let time = sample.presentationTimeStamp
    guard time.isNumeric else { throw invalidTake }
    // Inputs can arrive out of order. Anchor both tracks to the first accepted picture.
    if let firstFrame {
      guard time >= firstFrame else { return }
    } else if !isVideo {
      return
    }
    if writer.status == .unknown && !writer.startWriting() { throw writer.error ?? invalidTake }
    guard writer.status == .writing else { throw writer.error ?? invalidTake }
    let input = isVideo ? video : audio
    guard input.isReadyForMoreMediaData else { return }
    if firstFrame == nil {
      writer.startSession(atSourceTime: time)
      firstFrame = time
    }
    guard try input.append(isVideo ? sample : sound.filter(sample, at: now)) else {
      throw writer.error ?? invalidTake
    }
  }

  func finish(in session: ExactMediaSession) async throws -> RecordingOutput {
    let url = writer.outputURL
    do {
      let duration = try await finalize()
      let path = "app:/tmp/\(url.lastPathComponent)"
      let output = RecordingOutput(
        durationMs: duration,
        fragmentedMp4: ExactMediaSession.topLevelBoxes(of: url).contains("moof"), path: path)
      try session.publish(url, as: path)
      return output
    } catch {
      if writer.status == .writing { writer.cancelWriting() }
      try? FileManager.default.removeItem(at: url)
      throw error
    }
  }

  private func finalize() async throws -> Int64 {
    guard firstFrame != nil, writer.status == .writing else { throw invalidTake }
    video.markAsFinished()
    audio.markAsFinished()
    await writer.finishWriting()
    guard writer.status == .completed else { throw writer.error ?? invalidTake }
    let asset = AVURLAsset(url: writer.outputURL)
    let tracks = try await asset.load(.tracks)
    guard let a = tracks.first(where: { $0.mediaType == .audio }),
      let v = tracks.first(where: { $0.mediaType == .video }),
      try await a.load(.timeRange).intersection(v.load(.timeRange)).duration > .zero
    else { throw invalidTake }
    return try await Self.durationMs(asset.load(.duration))
  }

  static func durationMs(_ duration: CMTime) throws -> Int64 {
    guard duration.isNumeric, duration > .zero else { throw invalidTake }
    guard duration <= CMTime(value: ExactMediaSession.maxRecordingDurationMs, timescale: 1000)
    else {
      throw ModuleCallError.custom(code: "DurationExceeded", message: "Stop before ten minutes.")
    }
    return duration.convertScale(1000, method: .default).value
  }
}
