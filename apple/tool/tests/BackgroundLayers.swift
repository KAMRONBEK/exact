import Foundation
import Metal
import QuartzCore

final class Snapshot {
  var row: ExactSceneLinearGradient?
  func row<T>(_: UInt32, _: SceneTable) -> T? { row as? T }
}

/// The colour CSS gives a point: `at` measures it along the gradient, from 0 to 1.
struct Layer {
  let from, to: [Double]
  let at: (Double, Double) -> Double

  func over(_ below: [Double], _ x: Double, _ y: Double) -> [Double] {
    let t = min(max(at(x, y), 0), 1)
    // Colours are premultiplied, so both stops share an opacity here.
    let color = zip(from, to).map { $0 + ($1 - $0) * t }
    return zip(color, below).map { $0 * color[3] + $1 * (1 - color[3]) }.dropLast() + [1]
  }
}

func rgba(_ n: UInt32) -> [Double] { [24, 16, 8, 0].map { Double(n >> $0 & 255) / 255 } }

func ramp(_ from: UInt32, _ to: UInt32) -> ExactSceneGradientRamp {
  var ramp = ExactSceneGradientRamp()
  ramp.count = 2
  ramp.stops.0 = ExactSceneGradientStop(at: 0, rgba: from)
  ramp.stops.1 = ExactSceneGradientStop(at: 1, rgba: to)
  return ramp
}

// `CALayer.render(in:)` changes a gradient's colours, so draw through Core Animation.
@MainActor final class Screen {
  let texture: MTLTexture
  let queue: MTLCommandQueue
  let renderer: CARenderer
  let root = CALayer()

  init(_ width: Int, _ height: Int) {
    let device = MTLCreateSystemDefaultDevice()!
    let shape = MTLTextureDescriptor.texture2DDescriptor(
      pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
    shape.usage = [.renderTarget, .shaderRead, .shaderWrite]
    texture = device.makeTexture(descriptor: shape)!
    queue = device.makeCommandQueue()!
    renderer = CARenderer(
      mtlTexture: texture,
      options: [
        kCARendererMetalCommandQueue: queue,
        kCARendererColorSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
      ])
    root.frame = CGRect(x: 0, y: 0, width: width, height: height)
    root.backgroundColor = CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
    root.actions = ["sublayers": NSNull()]
    renderer.layer = root
    renderer.bounds = root.bounds
  }

  /// Rows of RGBA bytes from y = 0, with `layer` at the origin. The layer then leaves the tree,
  /// so a later change to it does not animate.
  func draw(_ layer: CALayer) -> [UInt8] {
    layer.frame.origin = .zero
    root.sublayers = [layer]
    defer {
      root.sublayers = nil
      CATransaction.flush()
    }
    CATransaction.flush()
    renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
    renderer.addUpdate(root.bounds)
    renderer.render()
    renderer.endFrame()
    let fence = queue.makeCommandBuffer()!
    fence.commit()
    fence.waitUntilCompleted()
    let (w, h) = (texture.width, texture.height)
    var bytes = [UInt8](repeating: 0, count: w * h * 4)
    texture.getBytes(
      &bytes, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
    for pixel in stride(from: 0, to: bytes.count, by: 4) { bytes.swapAt(pixel, pixel + 2) }
    return bytes
  }
}

/// Whether a pixel of the box differs from its CSS colour by more than 4 of 255.
func differs(
  _ image: [UInt8], _ w: Int, _ h: Int, _ color: (Double, Double) -> [Double]
) -> Bool {
  for y in stride(from: 2, to: h, by: 5) {
    for x in stride(from: 14, to: w - 14, by: 7) {
      let want = color(Double(x) + 0.5, Double(y) + 0.5)
      for channel in 0..<3 {
        let got = Double(image[(y * 160 + x) * 4 + channel])
        if abs(got - want[channel] * 255) > 4 { return true }
      }
    }
  }
  return false
}

@MainActor func run() -> [String] {
  var failures: [String] = []
  let screen = Screen(160, 60)
  let owner = CALayer()
  let view = NSObject()
  let snapshot = Snapshot()
  owner.cornerRadius = 12
  let (red, blue): (UInt32, UInt32) = (0xff00_0080, 0x0000_ff80)
  let (teal, sand): (UInt32, UInt32) = (0x14b8_a6ff, 0xffcf_a8ff)
  // A stripe above a circle that reaches the farthest corner, before and after a resize.
  for (w, h, dark) in [(100, 60, false), (160, 60, true)] {
    owner.bounds = CGRect(x: 0, y: 0, width: w, height: h)
    let (width, height) = (Double(w), Double(h))
    let radius = hypot(width * 0.75, height / 2)
    var row = ExactSceneLinearGradient()
    row.start_x = 0.25
    row.start_y = 0.5
    row.end_x = Float(0.25 + radius / width)
    row.end_y = Float(0.5 + radius / height)
    row.light = ramp(teal, sand)
    row.dark = ramp(sand, teal)
    row.radial = 1
    row.above_count = 1
    row.above.0 = ExactSceneGradientLayer(
      start_x: 0, start_y: 0.5, end_x: 1, end_y: 0.5, light: ramp(red, blue),
      dark: ramp(blue, red))
    snapshot.row = row
    NativeGradient.configure(view, snapshot, 1)
    NativeGradient.current(view)!.paint(owner, dark: dark)
    let circle = Layer(from: rgba(dark ? sand : teal), to: rgba(dark ? teal : sand)) {
      hypot($0 - width / 4, $1 - height / 2) / radius
    }
    let stripe = Layer(from: rgba(dark ? blue : red), to: rgba(dark ? red : blue)) { x, _ in
      x / width
    }
    let image = screen.draw(owner)
    let wrong = differs(image, w, h) { stripe.over(circle.over([1, 1, 1, 1], $0, $1), $0, $1) }
    if wrong { failures.append("\(w)x\(h) colours") }
    if image[0..<3] != [255, 255, 255] { failures.append("\(w)x\(h) corner") }
  }
  let bottom = owner.sublayers![0] as! CAGradientLayer
  // A mask on the bottom layer clips the layers above it.
  let shape = CAShapeLayer()
  shape.bounds = owner.bounds
  shape.path = CGPath(rect: CGRect(x: 0, y: 0, width: 80, height: 60), transform: nil)
  shape.fillColor = nil
  NativeGradient.current(view)!.paint(shape, dark: true)
  let masked = screen.draw(shape)
  if masked[(30 * 160 + 120) * 4..<(30 * 160 + 120) * 4 + 3] != [255, 255, 255] {
    failures.append("mask")
  }
  // One linear gradient at `45deg`, whose ends reach the corners.
  var row = ExactSceneLinearGradient()
  row.start_x = 0.5 - 55 / 160
  row.start_y = 0.5 + 55 / 60
  row.end_x = 0.5 + 55 / 160
  row.end_y = 0.5 - 55 / 60
  row.light = ramp(teal, sand)
  snapshot.row = row
  NativeGradient.configure(view, snapshot, 1)
  NativeGradient.current(view)!.paint(owner, dark: false)
  let diagonal = Layer(from: rgba(teal), to: rgba(sand)) { ($0 + 60 - $1) / 220 }
  if differs(screen.draw(owner), 160, 60, { diagonal.over([1, 1, 1, 1], $0, $1) }) {
    failures.append("diagonal")
  }
  if owner.sublayers?.first !== bottom { failures.append("layer") }
  if bottom.type != .axial || bottom.sublayers?.isEmpty == false { failures.append("leftover") }
  // A count past the row's end paints the three it holds, and an added layer is left alone.
  row.above_count = 9
  snapshot.row = row
  NativeGradient.configure(view, snapshot, 1)
  NativeGradient.current(view)!.paint(owner, dark: true)
  if bottom.sublayers?.count != 3 { failures.append("count") }
  bottom.addSublayer(CAGradientLayer())
  NativeGradient.current(view)!.paint(owner, dark: true)
  return failures
}

print(MainActor.assumeIsolated { run() }.joined(separator: ", "))
