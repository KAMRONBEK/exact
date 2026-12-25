import AppKit

/// Grayscale pictures of a window's commits, one after another in `frames.gray`, with their times
/// in `frames.json`. The window draws each picture on the main thread. Conversion and writing run
/// on a queue that holds four pictures. A commit that finds it full is counted and not drawn.
@MainActor
final class MacControlTrace {
  let width: Int
  let height: Int
  private let area: NSRect
  private let directory: URL
  private let output: Output
  private let room = DispatchSemaphore(value: 4)
  private let startWallMs = Date().timeIntervalSince1970 * 1000
  private let start = ProcessInfo.processInfo.systemUptime
  private var times: [Double] = []
  private var dropped = 0

  /// The file belongs to the queue.
  private final class Output: @unchecked Sendable {
    let queue = DispatchQueue(label: "exact.macos.control.trace", qos: .userInitiated)
    let file: FileHandle
    var failure: Error?
    init(_ file: FileHandle) { self.file = file }
  }

  init(_ host: SessionView, directory: URL, width: Int) throws {
    area = host.bounds
    self.width = width
    height = max(1, Int((area.height * CGFloat(width) / max(area.width, 1)).rounded()))
    self.directory = directory
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let pixels = open(
      directory.appendingPathComponent("frames.gray").path, O_WRONLY | O_CREAT | O_NOFOLLOW, 0o644)
    guard pixels >= 0 else { throw CocoaError(.fileWriteUnknown) }
    output = Output(FileHandle(fileDescriptor: pixels, closeOnDealloc: true))
    // Two apps must not write one trace. A reader takes the index as the sign of a finished one.
    guard flock(pixels, LOCK_EX | LOCK_NB) == 0 || errno != EWOULDBLOCK,
      unlink(directory.appendingPathComponent("frames.json").path) == 0 || errno == ENOENT
    else { throw CocoaError(.fileWriteUnknown) }
    ftruncate(pixels, 0)
    record(host)
  }

  var commits: Int { times.count + dropped }

  /// Later pictures keep the size and scale of the first. A forgotten trace stops at a gigabyte.
  func record(_ host: SessionView) {
    guard (times.count + 1) * width * height <= 1 << 30, room.wait(timeout: .now()) == .success
    else {
      dropped += 1
      return
    }
    guard
      let picture = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)
    else {
      room.signal()
      dropped += 1
      return
    }
    picture.size = area.size
    times.append((ProcessInfo.processInfo.systemUptime - start) * 1000)
    host.layoutSubtreeIfNeeded()
    host.drawMacPicture(host, area, picture, allowDefer: true) { _ in }
    // Nothing else holds the picture.
    nonisolated(unsafe) let drawn = picture
    output.queue.async { [output, room] in
      do {
        try output.file.write(contentsOf: Self.luma(drawn))
      } catch {
        output.failure = output.failure ?? error
      }
      room.signal()
    }
  }

  /// Writes the index once every accepted picture is on disk.
  func finish() throws -> (frames: Int, dropped: Int) {
    output.queue.sync {}
    try output.file.close()
    if let failure = output.failure { throw failure }
    let index: [String: Any] = [
      "width": width, "height": height, "times": times, "startWallMs": startWallMs,
      "dropped": dropped, "frames": times.count,
    ]
    try JSONSerialization.data(withJSONObject: index, options: [.sortedKeys]).write(
      to: directory.appendingPathComponent("frames.json"), options: .atomic)
    return (times.count, dropped)
  }

  /// The Rec. 709 luma of each pixel, without row padding.
  private nonisolated static func luma(_ picture: NSBitmapImageRep) -> Data {
    let (width, height) = (picture.pixelsWide, picture.pixelsHigh)
    let (row, step) = (picture.bytesPerRow, picture.bitsPerPixel / 8)
    var gray = Data(count: width * height)
    guard let source = picture.bitmapData else { return gray }
    gray.withUnsafeMutableBytes { out in
      for y in 0..<height {
        for x in 0..<width {
          let pixel = source + y * row + x * step
          let (r, g, b) = (UInt32(pixel[0]), UInt32(pixel[1]), UInt32(pixel[2]))
          out[y * width + x] = UInt8((r * 54 + g * 183 + b * 19) >> 8)
        }
      }
    }
    return gray
  }
}
