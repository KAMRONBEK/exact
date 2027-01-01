import Accelerate
import CoreGraphics
import Foundation
import ImageIO

enum ImagePixels {
  static let encodedLimit = 16 * 1024 * 1024

  /// The request to follow a redirect with, or nil to refuse it: `hop` counts from 1
  /// (LLP 1240.003 D1). The validators belong to the picture of the first address.
  static func redirect(_ request: URLRequest, hop: Int) -> URLRequest? {
    guard hop <= 5, let url = request.url, url.scheme?.lowercased() == "https",
      let host = url.host, !host.isEmpty
    else { return nil }
    var next = request
    for name in ["If-None-Match", "If-Modified-Since"] {
      next.setValue(nil, forHTTPHeaderField: name)
    }
    return next
  }

  // ImageIO limits the longest edge. For a crop the short edge must
  // still cover the box. The requested size already includes display scale.
  static func longestEdge(_ natural: CGSize, pixels: CGSize, fit: UInt32) -> CGFloat {
    let longest = max(natural.width, natural.height)
    if fit == 4 { return longest }
    let x = pixels.width / natural.width
    let y = pixels.height / natural.height
    let factor = fit == 2 || fit == 5 ? min(x, y) : max(x, y)
    return max(1, ceil(longest * min(1, factor)))
  }

  static func source(_ data: Data) -> CGImageSource? {
    CGImageSourceCreateWithData(
      data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)
  }

  /// The box of the uniform renderer, whose threads decode a picture for each size that they show.
  static let whole = CGSize(width: 1 << 16, height: 1 << 16)

  /// The picture as its file has it, with the bytes of that file, which are all that it keeps in
  /// memory. Without the uniform renderer, nil for one that its file turns.
  static func undecoded(_ source: CGImageSource?) -> (image: CGImage, size: CGSize, bytes: Int)? {
    // Each call needs the option: after one without it, ImageIO keeps the decoded pixels of an image
    // that was made with it.
    let noCache = [kCGImageSourceShouldCache: false] as CFDictionary
    guard let source,
      let props = CGImageSourceCopyPropertiesAtIndex(source, 0, noCache) as? [CFString: Any],
      var image = CGImageSourceCreateImageAtIndex(source, 0, noCache)
    else { return nil }
    let orientation = props[kCGImagePropertyOrientation] as? Int ?? 1
    if orientation != 1 {
      #if TURNED_PICTURES
        guard (1...8).contains(orientation),
          let turned = TurnedPicture.image(image, orientation: orientation)
        else { return nil }
        image = turned
      #else
        return nil
      #endif
    }
    let file = CGImageSourceCopyProperties(source, noCache) as? [CFString: Any]
    let bytes = file?[kCGImagePropertyFileSize] as? Int ?? image.bytesPerRow * image.height
    return (image, CGSize(width: image.width, height: image.height), bytes)
  }

  static func decode(
    _ source: CGImageSource?, pixels: CGSize, fit: UInt32, allowFullImage: Bool = false
  ) throws -> (CGImage, CGSize) {
    return try decode(source, allowFullImage: allowFullImage) {
      longestEdge($0, pixels: pixels, fit: fit)
    }
  }

  static func decode(
    _ source: CGImageSource?, allowFullImage: Bool = false, limit: (CGSize) -> CGFloat
  ) throws -> (CGImage, CGSize) {
    guard let source,
      let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let width = props[kCGImagePropertyPixelWidth] as? CGFloat,
      let height = props[kCGImagePropertyPixelHeight] as? CGFloat, width > 0, height > 0
    else {
      throw NSError(domain: "image header cannot be decoded", code: 1)
    }
    let orientation = (props[kCGImagePropertyOrientation] as? Int) ?? 1
    let natural =
      orientation >= 5 ? CGSize(width: height, height: width) : CGSize(width: width, height: height)
    func thumbnail(_ edge: CGFloat) -> CGImage? {
      CGImageSourceCreateThumbnailAtIndex(
        source, 0,
        [
          kCGImageSourceCreateThumbnailFromImageAlways: true,
          kCGImageSourceCreateThumbnailWithTransform: true,
          kCGImageSourceShouldCacheImmediately: true,
          kCGImageSourceThumbnailMaxPixelSize: edge,
        ] as CFDictionary)
    }
    let edge = limit(natural)
    let longest = max(width, height)
    let jpeg = CGImageSourceGetType(source) as String? == "public.jpeg"
    func fallback() throws -> (CGImage, CGSize) {
      guard allowFullImage, let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        throw NSError(domain: "image pixels cannot be decoded", code: 1)
      }
      return (image, natural)
    }
    // JPEG can decode directly at these fractions. Keep the intermediate
    // within 4 MiB of RGB pixels and less than twice the requested edge.
    // Let ImageIO decide half-pixel ties, which can round in either direction.
    if jpeg, edge >= 1, edge < longest,
      props[kCGImagePropertyColorModel] as? String == kCGImagePropertyColorModelRGB as String,
      props[kCGImagePropertyDepth] as? Int == 8,
      (min(width, height) * edge).truncatingRemainder(dividingBy: longest) != longest / 2,
      let divisor = [CGFloat(8), 4, 2, 1].first(where: { longest / $0 >= edge }),
      width.truncatingRemainder(dividingBy: divisor) == 0,
      height.truncatingRemainder(dividingBy: divisor) == 0
    {
      let step = longest / divisor
      if step > edge, step < 2 * edge, step <= 1024 {
        guard let image = thumbnail(step) else { return try fallback() }
        if let resized = scale(image, to: edge) { return (resized, natural) }
      }
    }
    guard let cg = thumbnail(edge) else { return try fallback() }
    return (cg, natural)
  }

  private static func scale(_ image: CGImage, to edge: CGFloat) -> CGImage? {
    guard image.bitsPerComponent == 8, image.bitsPerPixel == 32,
      image.alphaInfo == .noneSkipFirst || image.alphaInfo == .noneSkipLast,
      let space = image.colorSpace, space.model == .rgb,
      let bytes = image.dataProvider?.data, let data = CFDataGetBytePtr(bytes),
      image.bytesPerRow >= 4 * image.width,
      CFDataGetLength(bytes) >= image.bytesPerRow * image.height
    else { return nil }
    let longest = CGFloat(max(image.width, image.height))
    func scaled(_ side: Int) -> Int {
      max(1, Int((CGFloat(side) * edge / longest).rounded()))
    }
    let width = scaled(image.width)
    let height = scaled(image.height)
    guard
      let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: 0, space: space, bitmapInfo: image.bitmapInfo.rawValue),
      let output = context.data
    else { return nil }
    var src = vImage_Buffer(
      data: UnsafeMutableRawPointer(mutating: data),
      height: UInt(image.height), width: UInt(image.width), rowBytes: image.bytesPerRow)
    var dst = vImage_Buffer(
      data: output, height: UInt(height), width: UInt(width),
      rowBytes: context.bytesPerRow)
    // The decode scheduler already runs several images concurrently.
    let flags = vImage_Flags(kvImageHighQualityResampling | kvImageDoNotTile)
    let result = withExtendedLifetime(bytes) { vImageScale_ARGB8888(&src, &dst, nil, flags) }
    return result == kvImageNoError ? context.makeImage() : nil
  }
}

#if TURNED_PICTURES
  /// A picture that its file turns, upright. It is decoded each time that Core Graphics reads its
  /// pixels, and they are freed after the read.
  private final class TurnedPicture {
    private let stored: CGImage, orientation: Int, width: Int, height: Int, info: CGBitmapInfo
    private static let space = CGColorSpace(name: CGColorSpace.sRGB)!

    private init(_ stored: CGImage, _ orientation: Int) {
      (self.stored, self.orientation) = (stored, orientation)
      let sides = (stored.width, stored.height)
      (width, height) = orientation < 5 ? sides : (sides.1, sides.0)
      let isOpaque = [.none, .noneSkipFirst, .noneSkipLast].contains(stored.alphaInfo)
      let alpha: CGImageAlphaInfo = isOpaque ? .noneSkipLast : .premultipliedLast
      info = CGBitmapInfo(rawValue: alpha.rawValue)
    }

    static func image(_ stored: CGImage, orientation: Int) -> CGImage? {
      let picture = TurnedPicture(stored, orientation)
      let (width, height) = (picture.width, picture.height)
      var callbacks = CGDataProviderDirectCallbacks(
        version: 0,
        getBytePointer: {
          Unmanaged<TurnedPicture>.fromOpaque($0!).takeUnretainedValue().pixels()
        },
        releaseBytePointer: { info, pixels in
          let picture = Unmanaged<TurnedPicture>.fromOpaque(info!).takeUnretainedValue()
          munmap(UnsafeMutableRawPointer(mutating: pixels), picture.width * picture.height * 4)
        }, getBytesAtPosition: nil,
        releaseInfo: { Unmanaged<TurnedPicture>.fromOpaque($0!).release() })
      let held = Unmanaged.passRetained(picture)
      guard
        let provider = CGDataProvider(
          directInfo: held.toOpaque(), size: off_t(width * height * 4), callbacks: &callbacks)
      else {
        held.release()
        return nil
      }
      return CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
        bytesPerRow: width * 4, space: space, bitmapInfo: picture.info, provider: provider,
        decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    /// Memory that the system has back at once. `malloc` keeps large blocks for a while.
    private func pages() -> UnsafeMutableRawPointer? {
      let size = width * height * 4
      let pages = mmap(nil, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0)
      return pages == MAP_FAILED ? nil : pages
    }

    private func pixels() -> UnsafeRawPointer? {
      guard let decoded = pages() else { return nil }
      defer { munmap(decoded, width * height * 4) }
      var format = vImage_CGImageFormat(
        bitsPerComponent: 8, bitsPerPixel: 32, colorSpace: .passUnretained(Self.space),
        bitmapInfo: info, version: 0, decode: nil, renderingIntent: .defaultIntent)
      var from = vImage_Buffer(
        data: decoded, height: UInt(stored.height), width: UInt(stored.width),
        rowBytes: stored.width * 4)
      let error = autoreleasepool {
        vImageBuffer_InitWithCGImage(
          &from, &format, nil, stored, vImage_Flags(kvImageNoAllocate))
      }
      guard error == kvImageNoError, let upright = pages() else { return nil }
      var to = vImage_Buffer(
        data: upright, height: UInt(height), width: UInt(width), rowBytes: width * 4)
      // Quarter turns to the left, by the orientations 1 to 8.
      let turns: [UInt8] = [0, 0, 2, 2, 3, 3, 1, 1]
      vImageRotate90_ARGB8888(&from, &to, turns[orientation - 1], [0, 0, 0, 0], 0)
      if [2, 4, 5, 7].contains(orientation) {
        let pixels = upright.assumingMemoryBound(to: UInt32.self)
        for row in 0..<height {
          var row = UnsafeMutableBufferPointer(start: pixels + row * width, count: width)
          row.reverse()
        }
      }
      return UnsafeRawPointer(upright)
    }
  }
#endif
