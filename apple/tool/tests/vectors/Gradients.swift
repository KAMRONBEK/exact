import UIKit

/// The browser's colours at the centres of a grid of squares 6 user units wide.
/// `......` is the page and `------` lies on an edge.
struct Screen {
  let name: String
  let dark: Bool
  let row: UIColor
  let colors: [[[Int]?]]
}

func read(_ path: String) throws -> Data { try Data(contentsOf: URL(fileURLWithPath: path)) }

func rgba(_ v: UInt32) -> UIColor {
  func channel(_ shift: Int) -> CGFloat { CGFloat((v >> shift) & 255) / 255 }
  return UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
}

@main struct Gradients {
  @MainActor static func draws(_ view: VectorView, _ screen: Screen, scale: Int) -> Bool {
    view.overrideUserInterfaceStyle = screen.dark ? .dark : .light
    view.traitOverrides.displayScale = CGFloat(scale)
    view.setRow(0, color: screen.row)
    view.updateTraitsIfNeeded()
    view.layoutIfNeeded()
    let (width, height) = (240 * scale, 192 * scale)
    let context = CGContext(
      data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
      space: CGColorSpace(name: CGColorSpace.sRGB)!,
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.setFillColor(gray: screen.dark ? 0 : 1, alpha: 1)
    context.fill([CGRect(x: 0, y: 0, width: width, height: height)])
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
    view.layer.render(in: context)
    let pixels = context.data!.assumingMemoryBound(to: UInt8.self)
    for (row, colors) in screen.colors.enumerated() {
      for (column, color) in colors.enumerated() {
        guard let color else { continue }
        let at =
          4 * ((row * 6 + 3) * scale * width + (column * 6 + 3) * scale + (width + 1) * (scale / 2))
        // Two rasterizers round a ramp differently.
        let near = (0..<3).allSatisfy { abs(Int(pixels[at + $0]) - color[$0]) <= 4 }
        if !near { return false }
      }
    }
    return true
  }

  @MainActor static func view(_ record: VectorRecord) -> VectorView {
    let view = VectorView(record: record)
    view.frame = CGRect(x: 0, y: 0, width: 240, height: 192)
    return view
  }

  static func bitmaps(_ layer: CALayer) -> [CGImage] {
    let own = layer.contents.map { [$0 as! CGImage] } ?? []
    return own + (layer.sublayers ?? []).flatMap(bitmaps)
  }

  @MainActor static func main() throws {
    let lines = String(decoding: try read("pixels"), as: UTF8.self).split(separator: "\n")
    let screens = stride(from: 0, to: lines.count, by: 33).enumerated().map { index, start in
      let name = String(lines[start])
      let dark = name.hasPrefix("dark")
      let page = [Int](repeating: dark ? 0 : 255, count: 3)
      return Screen(
        name: name, dark: dark, row: rgba(UInt32(CommandLine.arguments[2 + index])!),
        colors: lines[start + 1..<start + 33].map { line in
          line.split(separator: " ").map { word in
            if word == "......" { return page }
            guard let v = Int(word, radix: 16) else { return nil }
            return [v >> 16, v >> 8 & 255, v & 255]
          }
        })
    }
    precondition(screens.count == 2)
    let data = try read("0")
    let (record, end) = try VectorRecord.decode(data)
    precondition(end == data.count && (try? VectorRecord.decodeRuntime(data)) == nil)
    // One view follows the theme, the bound colour and the density of its screen.
    let live = view(record)
    for screen in screens + screens {
      precondition(draws(live, screen, scale: 2), screen.name)
    }
    precondition(
      !draws(live, Screen(name: "", dark: false, row: .red, colors: screens[0].colors), scale: 2))
    for seed in 1..<Int(CommandLine.arguments[1])! {
      let (record, _) = try VectorRecord.decode(read(String(seed)))
      precondition(!draws(view(record), screens[0], scale: 2), "seed \(seed)")
    }

    // Steep transforms ask for far more pixels than a screen has.
    let steep = view(try VectorRecord.decode(read("steep")).0)
    steep.traitOverrides.displayScale = 3
    steep.updateTraitsIfNeeded()
    steep.layoutIfNeeded()
    let sizes = bitmaps(steep.layer).map { max($0.width, $0.height) }
    precondition(sizes.count == 2 && sizes.allSatisfy { $0 <= 4096 }, "\(sizes)")

    let small = [UInt8](try read("small"))
    func decodes(_ bytes: [UInt8]) -> Bool {
      guard let (_, end) = try? VectorRecord.decode(Data(bytes)) else { return false }
      return end == bytes.count
    }
    precondition(decodes(small))
    for length in 0..<small.count { precondition(!decodes(Array(small[..<length]))) }
    // The table is `count target radial stops matrix (offset opacity paint)*`, with 13-byte stops.
    let table = small.count - 2 * 13 - 31
    let changes: [(Int, [UInt8])] = [
      (0, [0, 0]), (0, [2, 0]), (2, [1, 0]), (4, [2]), (5, [1, 0]), (5, [255, 255]),
      (7, [0, 0, 192, 127]), (31, [0, 0, 64, 64]), (31 + 8, [0]), (31 + 13, [0, 0, 0, 191]),
    ]
    for (offset, bytes) in changes {
      var bad = small
      bad.replaceSubrange(table + offset..<table + offset + bytes.count, with: bytes)
      precondition(!decodes(bad), "offset \(offset)")
    }
  }
}
