import Foundation
import QuartzCore

func color(_ rgba: UInt32) -> CGColor {
  func channel(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
  return CGColor(srgbRed: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
}

final class Layers {
  let root = CALayer()
  var layers: [CALayer] = []

  init(_ record: VectorRecord) {
    buildSublayers(for: record)
    for (i, node) in record.nodes.enumerated() {
      if case .color(let light, _) = node.shape?.fill {
        precondition(light == 0x00ff_00ff)
        (layers[i] as! CAShapeLayer).fillColor = color(light)
      }
    }
  }

  // GEOMETRY

  func matches(_ reference: [UInt32], scale: Int) -> Bool {
    let width = 32 * scale
    let height = 24 * scale
    let context = CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
      space: CGColorSpace(name: CGColorSpace.sRGB)!,
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
    root.render(in: context)
    let pixels = context.data!.assumingMemoryBound(to: UInt32.self)
    return (0..<(width * height)).allSatisfy { i in
      pixels[i] == reference[(i / width / scale) * 32 + (i % width / scale)]
    }
  }
}

// The pinned browser paints integer-aligned edges at every scale.
let grid = try String(contentsOfFile: "pixels", encoding: .utf8).filter { !$0.isWhitespace }
let colors: [Character: UInt32] = [".": 0, "G": 0xff00_ff00, "B": 0xffff_0000]
let blue = grid.map { colors[$0]! }
let red = blue.map { $0 == colors["B"] ? 0xff00_00ff : $0 }
for seed in 0..<Int(CommandLine.arguments[1])! {
  let data = try Data(contentsOf: URL(fileURLWithPath: String(seed)))
  let (record, end) = try VectorRecord.decode(data)
  precondition(end == data.count && (try? VectorRecord.decodeRuntime(data)) == nil)
  for flags in [8, 16, 32, 64, 128] as [UInt8] {
    precondition((try? VectorRecord.decodeRuntime(Data([flags, 0, 0, 0, 0, 0]))) == nil)
  }
  let drawing = Layers(record)
  let bound = record.nodes.firstIndex {
    if case .row(0) = $0.shape?.fill { return true }
    return false
  }!
  let layer = drawing.layers[bound] as! CAShapeLayer
  layer.fillColor = color(UInt32(CommandLine.arguments[2])!)
  for scale in 1...3 {
    precondition(drawing.matches(blue, scale: scale) == (seed == 0), "seed \(seed)")
    precondition(!drawing.matches(red, scale: scale), "stale fill")
  }
  layer.fillColor = color(UInt32(CommandLine.arguments[3])!)
  if seed == 0 {
    for index in [0, 3] {
      let target = drawing.layers[index]
      let saved = target.mask
      target.mask = nil
      precondition(!drawing.matches(red, scale: 1), "missing clip on layer \(index)")
      target.mask = saved
    }
  }
  for scale in 1...3 {
    precondition(drawing.matches(red, scale: scale) == (seed == 0), "seed \(seed)")
  }
}

let blank = [UInt32](repeating: 0, count: blue.count)
for name in ["empty", "flat"] {
  let (record, _) = try VectorRecord.decode(Data(contentsOf: URL(fileURLWithPath: name)))
  let drawing = Layers(record)
  for scale in 1...3 {
    precondition(drawing.matches(blank, scale: scale), "\(name) clip painted its target")
  }
  drawing.layers[0].mask = nil
  precondition(!drawing.matches(blank, scale: 1), "nothing to hide")
}
