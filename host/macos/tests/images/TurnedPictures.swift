import Foundation
import ImageIO
import UniformTypeIdentifiers

let space = CGColorSpace(name: CGColorSpace.sRGB)!

func pixels(_ image: CGImage) -> [UInt8] {
  var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
  let context = CGContext(
    data: &bytes, width: image.width, height: image.height, bitsPerComponent: 8,
    bytesPerRow: image.width * 4, space: space,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
  return bytes
}

/// A picture in which no two corners are alike.
func sample(alpha: CGImageAlphaInfo) -> CGImage {
  let (width, height) = (12, 7)
  let bytes = (0..<width * height).flatMap { at -> [UInt8] in
    let a = alpha == .noneSkipLast ? 255 : 120 + at
    return [at * 3 * a / 255, at % width * 20 * a / 255, a / 2, a].map { UInt8($0) }
  }
  return CGImage(
    width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
    space: space, bitmapInfo: CGBitmapInfo(rawValue: alpha.rawValue),
    provider: CGDataProvider(data: Data(bytes) as CFData)!, decode: nil, shouldInterpolate: false,
    intent: .defaultIntent)!
}

for alpha in [CGImageAlphaInfo.noneSkipLast, .premultipliedLast] {
  for orientation in 1...8 {
    let file = NSMutableData()
    let type = UTType.png.identifier as CFString
    let destination = CGImageDestinationCreateWithData(file, type, 1, nil)!
    let turn = [kCGImagePropertyOrientation: orientation] as CFDictionary
    CGImageDestinationAddImage(destination, sample(alpha: alpha), turn)
    precondition(CGImageDestinationFinalize(destination))
    let source = ImagePixels.source(file as Data)
    let (decoded, natural) = try ImagePixels.decode(source, pixels: ImagePixels.whole, fit: 2)
    let kept = ImagePixels.undecoded(source)!
    precondition(kept.size == natural, "Turn \(orientation) has the size \(kept.size)")
    for read in 1...2 {
      precondition(
        pixels(kept.image) == pixels(decoded), "Turn \(orientation) differs in read \(read)")
    }
  }
}
