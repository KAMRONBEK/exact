import Foundation
import ImageIO
import VideoToolbox

enum VideoFailure: Error {
  case malformed, decode
}

struct AccessUnit: Sendable {
  let bytes: Data
  let configuration: Data?
  let key: Bool
  let sequence: UInt64
}

struct FrameReader {
  let jpeg: Bool
  private var buffer = Data()
  private var configuration: Data?
  private var sequence: UInt64 = 0
  private var scan = 0
  private var inScan = false
  private static let limit = 8 << 20

  init(jpeg: Bool) { self.jpeg = jpeg }

  mutating func append(_ data: Data, emit: (AccessUnit) -> Void) throws {
    buffer.append(data)
    while let bytes = try jpeg ? nextJPEG() : nextRecord() {
      let tag = jpeg ? 4 : bytes[bytes.startIndex]
      let body = jpeg ? bytes : bytes.dropFirst()
      switch tag {
      case 1:
        guard body.count <= 65535 else { throw VideoFailure.malformed }
        configuration = Data(body)
      case 2, 3, 4:
        guard tag == 4 || configuration != nil else { throw VideoFailure.malformed }
        sequence &+= 1
        emit(
          AccessUnit(
            bytes: Data(body), configuration: tag == 4 ? nil : configuration,
            key: tag != 3, sequence: sequence))
      default: throw VideoFailure.malformed
      }
    }
    guard buffer.count <= Self.limit + 4 else { throw VideoFailure.malformed }
  }

  private mutating func nextRecord() throws -> Data? {
    guard buffer.count >= 4 else { return nil }
    let length = buffer.prefix(4).reduce(0) { ($0 << 8) | Int($1) }
    guard (2...Self.limit).contains(length) else { throw VideoFailure.malformed }
    guard buffer.count >= length + 4 else { return nil }
    defer { buffer.removeFirst(length + 4) }
    return buffer.dropFirst(4).prefix(length)
  }

  // Multipart headers can span reads. Keep the last byte for a split marker.
  private mutating func nextJPEG() throws -> Data? {
    guard buffer.count >= 2 else { return nil }
    if !buffer.starts(with: [0xff, 0xd8]) {
      guard let start = buffer.range(of: Data([0xff, 0xd8])) else {
        buffer.removeFirst(buffer.count - 1)
        return nil
      }
      buffer.removeFirst(start.lowerBound - buffer.startIndex)
    }
    // Metadata before the first scan can contain a complete thumbnail.
    scan = max(scan, 2)
    let count = try buffer.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) -> Int? in
      while scan < bytes.count {
        let start = bytes.baseAddress!
        guard let marker = memchr(start + scan, 0xff, bytes.count - scan) else {
          scan = bytes.count
          return nil
        }
        scan = start.distance(to: marker)
        guard scan + 1 < bytes.count else { return nil }
        let code = bytes[scan + 1]
        switch code {
        case 0xd8: throw VideoFailure.malformed
        case 0xd9: return scan + 2
        case 0xff: scan += 1
        case 0x00, 0xd0...0xd7: scan += 2
        case 0x01 where !inScan: scan += 2
        default:
          // Tables can follow a scan (ITU-T T.81, B.2.1). Bound their lengths, since a truncated
          // scan can end in a marker whose false length skips the next part.
          let lengths: ClosedRange<Int>? =
            switch code {
            case _ where !inScan: 2...65535
            case 0xc4: 19...2186
            case 0xda: 8...14
            case 0xdb: 67...518
            case 0xdc, 0xdd: 4...4
            default: nil
            }
          guard let lengths else { throw VideoFailure.malformed }
          guard scan + 4 <= bytes.count else { return nil }
          let length = Int(bytes[scan + 2]) * 256 + Int(bytes[scan + 3])
          guard lengths.contains(length) else { throw VideoFailure.malformed }
          if code == 0xda { inScan = true }
          scan += 2 + length
        }
      }
      return nil
    }
    guard let count else { return nil }
    guard count <= Self.limit else { throw VideoFailure.malformed }
    let image = buffer.prefix(count)
    buffer.removeFirst(count)
    scan = 0
    inScan = false
    return image
  }
}

// The producer relinquishes the sample after setting its display attachment.
struct VideoFrame: @unchecked Sendable {
  let sample: CMSampleBuffer
  let size: CGSize
  init(_ pixels: CVPixelBuffer) throws {
    let format = try CMVideoFormatDescription(imageBuffer: pixels)
    size = CGSize(width: CVPixelBufferGetWidth(pixels), height: CVPixelBufferGetHeight(pixels))
    sample = try CMSampleBuffer(
      imageBuffer: pixels, formatDescription: format,
      sampleTiming: CMSampleTimingInfo(
        duration: .invalid, presentationTimeStamp: .zero, decodeTimeStamp: .invalid))
    sample.sampleAttachments[0][.displayImmediately] = true
  }
}

final class FrameDecoder {
  private var session: VTDecompressionSession?
  private var format: CMVideoFormatDescription?
  private var configuration: Data?
  private var sequence: UInt64 = 0

  deinit { if let session { VTDecompressionSessionInvalidate(session) } }

  func decode(_ unit: AccessUnit, output: @escaping @Sendable (VideoFrame) -> Void) throws {
    // A dropped reference invalidates all deltas up to the next random access point.
    guard unit.key || (unit.sequence == sequence &+ 1 && unit.configuration == configuration) else {
      return
    }
    if let record = unit.configuration {
      if record != configuration {
        try open(Self.h264(record))
        configuration = record
      }
    } else {
      guard let source = CGImageSourceCreateWithData(unit.bytes as CFData, nil),
        let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        let width = info[kCGImagePropertyPixelWidth] as? Int,
        let height = info[kCGImagePropertyPixelHeight] as? Int,
        (1...8192).contains(width), (1...8192).contains(height)
      else { throw VideoFailure.malformed }
      if configuration != nil || format?.dimensions.width != Int32(width)
        || format?.dimensions.height != Int32(height)
      {
        try open(CMVideoFormatDescription(videoCodecType: .jpeg, width: width, height: height))
        configuration = nil
      }
    }
    guard let session, let format else { throw VideoFailure.decode }
    let block = try CMBlockBuffer(length: unit.bytes.count)
    try unit.bytes.withUnsafeBytes { try block.replaceDataBytes(with: $0) }
    let sample = try CMSampleBuffer(
      dataBuffer: block, formatDescription: format,
      numSamples: 1, sampleTimings: [], sampleSizes: [unit.bytes.count])
    // With asynchronous and temporal processing disabled the callback runs before return.
    nonisolated(unsafe) var callbackStatus: OSStatus?
    let status = VTDecompressionSessionDecodeFrame(
      session, sampleBuffer: sample, flags: [],
      infoFlagsOut: nil
    ) { status, _, image, _, _ in
      callbackStatus = status
      if status == noErr, let image, let frame = try? VideoFrame(image) { output(frame) }
    }
    guard status == noErr, callbackStatus == noErr else { throw VideoFailure.decode }
    sequence = unit.sequence
  }

  private func open(_ next: CMVideoFormatDescription) throws {
    let size = next.dimensions
    guard (1...8192).contains(size.width), (1...8192).contains(size.height),
      Int(size.width) * Int(size.height) <= 16_777_216
    else { throw VideoFailure.malformed }
    if let session { VTDecompressionSessionInvalidate(session) }
    let preferences = [kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: true]
    guard
      VTDecompressionSessionCreate(
        allocator: nil, formatDescription: next,
        decoderSpecification: preferences as CFDictionary, imageBufferAttributes: nil,
        outputCallback: nil, decompressionSessionOut: &session) == noErr
    else { throw VideoFailure.decode }
    format = next
  }

  private static func h264(_ record: Data) throws -> CMVideoFormatDescription {
    guard record.count >= 7, record[0] == 1 else { throw VideoFailure.malformed }
    let length = Int(record[4] & 3) + 1
    guard length != 3 else { throw VideoFailure.malformed }
    var sets: [Data] = []
    var index = 5
    for mask: UInt8 in [31, 255] {
      guard index < record.count else { throw VideoFailure.malformed }
      let count = record[index] & mask
      guard count > 0 else { throw VideoFailure.malformed }
      index += 1
      for _ in 0..<count {
        guard index + 2 <= record.count else { throw VideoFailure.malformed }
        let n = Int(record[index]) * 256 + Int(record[index + 1])
        index += 2
        guard n > 0, index + n <= record.count else { throw VideoFailure.malformed }
        sets.append(record.subdata(in: index..<(index + n)))
        index += n
      }
    }
    return try CMVideoFormatDescription(h264ParameterSets: sets, nalUnitHeaderLength: length)
  }
}
