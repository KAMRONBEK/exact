import Metal
import UIKit

/// The fields that the scene's header gives the app.
struct ExactSceneTransitionTiming {
  var curve: UInt32 = 0
  var duration: Float = 0
  var delay: Float = 0
  var stiffness: Float = 0
  var damping: Float = 0
  var mass: Float = 0
  var x1: Float = 0
  var y1: Float = 0
  var x2: Float = 0
  var y2: Float = 0
}

func bytes(_ name: String) throws -> Data { try Data(contentsOf: URL(fileURLWithPath: name)) }

@MainActor func drawing(_ name: String) throws -> VectorView {
  let data = try bytes(name)
  let (record, end) = try VectorRecord.decode(data)
  precondition(end == data.count)
  let view = VectorView(record: record)
  view.animation = ExactSceneTransitionTiming.animation
  view.frame = CGRect(x: 0, y: 0, width: 100, height: 100)
  view.layoutIfNeeded()
  return view
}

/// Draws a view offscreen at any time on the clock of its animations.
@MainActor final class Screen {
  let side = 300
  let texture: MTLTexture
  let queue: MTLCommandQueue
  let renderer: CARenderer
  let root = CALayer()

  init() {
    let device = MTLCreateSystemDefaultDevice()!
    let shape = MTLTextureDescriptor.texture2DDescriptor(
      pixelFormat: .bgra8Unorm, width: side, height: side, mipmapped: false)
    shape.usage = [.renderTarget, .shaderRead, .shaderWrite]
    texture = device.makeTexture(descriptor: shape)!
    queue = device.makeCommandQueue()!
    renderer = CARenderer(
      mtlTexture: texture,
      options: [
        kCARendererMetalCommandQueue: queue,
        kCARendererColorSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
      ])
    root.frame = CGRect(x: 0, y: 0, width: 100, height: 100)
    root.backgroundColor = CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
    root.setAffineTransform(CGAffineTransform(scaleX: 3, y: 3))
    root.frame.origin = .zero
    renderer.layer = root
    renderer.bounds = CGRect(x: 0, y: 0, width: side, height: side)
  }

  func show(_ view: UIView) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    root.sublayers = [view.layer]
    CATransaction.commit()
    CATransaction.flush()
  }

  func pixels(at time: CFTimeInterval = CACurrentMediaTime()) -> [UInt8] {
    CATransaction.flush()
    renderer.beginFrame(atTime: time, timeStamp: nil)
    renderer.addUpdate(renderer.bounds)
    renderer.render()
    renderer.endFrame()
    let fence = queue.makeCommandBuffer()!
    fence.commit()
    fence.waitUntilCompleted()
    var bytes = [UInt8](repeating: 0, count: side * side * 4)
    texture.getBytes(
      &bytes, bytesPerRow: side * 4, from: MTLRegionMake2D(0, 0, side, side), mipmapLevel: 0)
    return bytes
  }
}

/// The number of channels that differ by more than the rounding of two rasterizers.
func difference(_ a: [UInt8], _ b: [UInt8], over limit: Int = 8) -> Int {
  zip(a, b).count { abs(Int($0) - Int($1)) > limit }
}

@MainActor func shapes(_ layer: CALayer) -> [CAShapeLayer] {
  let children = (layer.sublayers ?? []).flatMap(shapes)
  return (layer as? CAShapeLayer).map { [$0] + children } ?? children
}

@MainActor func running(_ view: UIView, _ key: String) -> [CABasicAnimation] {
  shapes(view.layer).compactMap { $0.animation(forKey: key) as? CABasicAnimation }
}

@MainActor func moving(_ view: UIView) -> Int {
  shapes(view.layer).reduce(0) { $0 + ($1.animationKeys() ?? []).count { $0 != "hidden" } }
}

/// Every offset draws the dashes that a record cuts at build time.
@MainActor func dashes(_ offsets: [CGFloat]) throws {
  let screen = Screen()
  let moving = try drawing("moving")
  var drawn: Set<[UInt8]> = []
  for (i, offset) in offsets.enumerated() {
    for row in 0..<2 { moving.setMetric(row, value: offset) }
    screen.show(moving)
    let seen = screen.pixels()
    screen.show(try drawing("still\(i)"))
    let count = difference(seen, screen.pixels())
    precondition(count == 0, "\(offset): \(count)")
    drawn.insert(seen)
  }
  precondition(drawn.count > 5, "the offset moves the dashes")
  // No number reaches the layer that Core Animation cannot draw.
  for offset in [CGFloat.nan, .infinity, -.infinity] {
    moving.setMetric(0, value: offset)
    precondition(shapes(moving.layer).allSatisfy { $0.lineDashPhase.isFinite })
  }
  let many = try drawing("many")
  many.setPath(0, wire: try bytes("long").base64EncodedString())
  screen.show(many)
  let line = screen.pixels()
  screen.show(try drawing("solid"))
  precondition(difference(line, screen.pixels()) == 0, "a stroke of too many dashes is solid")
}

/// The longest outline from data draws what the same literal draws.
@MainActor func segments() throws {
  let screen = Screen()
  let bound = try drawing("bound")
  screen.show(bound)
  let short = screen.pixels()
  let data = try bytes("long")
  precondition((try? VectorRecord.decodeRuntime(data)) == nil)
  bound.setPath(0, wire: data.base64EncodedString())
  screen.show(bound)
  let long = screen.pixels()
  precondition(difference(short, long) > 0, "the outline changes")
  screen.show(try drawing("literal"))
  precondition(difference(long, screen.pixels()) == 0, "the outline is the literal's")
}

typealias Step = @MainActor (VectorView) throws -> Void

/// Halfway through a linear change, a drawing covers the pixels of its middle
/// value, and the change writes one animation.
@MainActor func halfway(_ name: String, _ key: String, _ from: Step, _ to: Step, _ middle: Step)
  throws
{
  // The edge of a moving outline is smoothed in another way. An edge that lies
  // a tenth of a pixel away differs by more than this.
  let edge = 96
  let (screen, view, still) = (Screen(), try drawing(name), try drawing(name))
  try from(view)
  precondition(moving(view) == 0, "\(name): a first value does not move")
  screen.show(view)
  let first = screen.pixels()
  try to(view)
  let animations = running(view, key)
  precondition(animations.count == 1 && moving(view) == 1, "\(name): \(moving(view)) animations")
  let clock = animations[0]
  precondition(
    difference(screen.pixels(at: clock.beginTime - 0.05), first, over: edge) == 0,
    "\(name): the delay")
  let seen = screen.pixels(at: clock.beginTime + clock.duration / 2)
  let last = screen.pixels(at: clock.beginTime + clock.duration * 2)
  try middle(still)
  screen.show(still)
  let count = difference(seen, screen.pixels(), over: edge)
  precondition(count == 0, "\(name): \(count) channels differ halfway")
  let end = try drawing(name)
  try to(end)
  screen.show(end)
  precondition(difference(last, screen.pixels(), over: edge) == 0, "\(name): the end")
  precondition(difference(seen, first) > 100 && difference(seen, last) > 100, "\(name) moves")
}

@MainActor func path(_ wire: String) -> Step {
  { $0.setPath(0, wire: try bytes(wire).base64EncodedString()) }
}

@MainActor func metric(_ value: CGFloat) -> Step { { $0.setMetric(0, value: value) } }

@MainActor func colour(_ red: CGFloat, _ blue: CGFloat, _ alpha: CGFloat = 1) -> Step {
  { $0.setRow(0, color: UIColor(red: red, green: 0, blue: blue, alpha: alpha)) }
}

@MainActor func transitions() throws {
  try halfway("r", "path", metric(10), metric(40), metric(25))
  try halfway("r", "path", metric(0), metric(40), metric(20))
  try halfway("r", "path", metric(40), metric(0), metric(20))
  try halfway("dash", "lineDashPhase", metric(252), metric(52), metric(152))
  try halfway("fill", "fillColor", colour(1, 0), colour(0, 1), colour(0.5, 0.5))
  // A clear colour is black without alpha, and takes no black along.
  try halfway("fill", "fillColor", colour(0, 0, 0), colour(1, 0), colour(1, 0, 0.5))
  try halfway("stroke", "strokeColor", colour(1, 0), colour(0, 0, 0), colour(1, 0, 0.5))
  try halfway("rect", "path", path("rect0"), path("rect2"), path("rect1"))
  try halfway("rect", "path", path("rect2"), path("rect0"), path("rect1"))
  try halfway("d", "path", path("d0"), path("d2"), path("d1"))
  try halfway("dashed", "path", path("d0"), path("d2"), path("d1"))
}

/// An offset that moves goes on along a new outline.
@MainActor func redrawn() throws {
  let (screen, view, still) = (Screen(), try drawing("draws"), try drawing("draws"))
  func set(_ view: VectorView, _ offset: CGFloat, _ wire: String) throws {
    view.setMetric(0, value: offset)
    view.setPath(0, wire: try bytes(wire).base64EncodedString())
  }
  try set(view, 1, "d0")
  screen.show(view)
  try set(view, 0, "d2")
  let clock = running(view, "lineDashPhase")[0]
  let seen = screen.pixels(at: clock.beginTime + clock.duration / 2)
  precondition(moving(view) == 1, "one change moves")
  try set(still, 0.5, "d2")
  screen.show(still)
  let count = difference(seen, screen.pixels(), over: 96)
  precondition(count == 0, "\(count) channels differ along the new outline")
}

/// Changes that show at once, also while the last change still moves.
@MainActor func jumps() throws {
  let circle = try drawing("r")
  for value in [CGFloat(-1), .nan, .infinity, 1e6] {
    for (radius, count) in [(CGFloat(10), 0), (40, 1), (value, 0), (30, 0)] {
      circle.setMetric(0, value: radius)
      precondition(moving(circle) == count, "\(radius): \(moving(circle))")
    }
    circle.setMetric(0, value: -1)
  }
  let outline = try drawing("d")
  for (wire, count) in [("d0", 0), ("d2", 1), ("other", 0), ("d0", 0), ("d2", 1)] {
    try path(wire)(outline)
    precondition(moving(outline) == count, "\(wire): \(moving(outline))")
  }
  outline.setPath(0, wire: "")
  precondition(moving(outline) == 0 && shapes(outline.layer)[0].path!.isEmpty)
  let ring = try drawing("dash")
  for (offset, count) in [(CGFloat(1), 0), (100, 1), (2e6, 0), (100, 0), (.nan, 0), (1, 0)] {
    ring.setMetric(0, value: offset)
    precondition(moving(ring) == count, "\(offset): \(moving(ring))")
  }
  // A colour that changes with the theme stops where it goes.
  let themed = try drawing("fill")
  for red in [CGFloat(0), 1] {
    themed.setRow(
      0,
      color: UIColor {
        UIColor(red: red, green: $0.userInterfaceStyle == .dark ? 1 : 0, blue: 0, alpha: 1)
      })
  }
  precondition(moving(themed) == 1)
  themed.overrideUserInterfaceStyle = .dark
  themed.updateTraitsIfNeeded()
  precondition(moving(themed) == 0)
  // The opacity of a stroke has no transition, and its colour keeps its own.
  let faded = try drawing("faded")
  faded.setRow(0, color: UIColor(red: 1, green: 0, blue: 0, alpha: 1))
  faded.setMetric(1, value: 1)
  faded.setRow(0, color: UIColor(red: 0, green: 0, blue: 1, alpha: 1))
  faded.setMetric(1, value: 0.5)
  let clock = running(faded, "strokeColor")[0]
  for value in [clock.fromValue, clock.toValue] {
    precondition((value as! CGColor).alpha == 0.5)
  }
  faded.setMetric(1, value: 0)
  faded.setMetric(1, value: 1)
  precondition(moving(faded) == 0)
}

/// A change that interrupts another starts from what the layer shows, and a
/// reversal takes only the time that the first change used.
@MainActor func interruptions() throws {
  let (screen, view) = (Screen(), try drawing("r"))
  view.setMetric(0, value: 10)
  screen.show(view)
  view.setMetric(0, value: 40)
  CATransaction.flush()
  let first = running(view, "path")[0]
  // The drawing's own clock stands still a third of the way.
  (view.layer.speed, view.layer.timeOffset) = (0, first.beginTime + first.duration / 3)
  CATransaction.flush()
  let shown = shapes(view.layer)[0].presentation()!.path!.boundingBoxOfPath.width / 2
  precondition(abs(shown - 20) < 0.01, "\(shown)")
  view.setMetric(0, value: 10)
  let back = running(view, "path")[0]
  let start = (back.fromValue as! CGPath).boundingBoxOfPath.width / 2
  precondition(abs(start - shown) < 0.01, "\(start) is not \(shown)")
  let used = back.beginTime - 0.1 - first.beginTime
  precondition(abs(back.duration - used) < 0.02, "\(back.duration) is not \(used)")
}

/// The work of a change does not grow with the drawing.
@MainActor func work() throws {
  for count in [8, 64] {
    let view = try drawing("many\(count)")
    for step in 0..<2 {
      for row in 0..<count {
        view.setRow(row, color: UIColor(red: 0, green: CGFloat(step), blue: 0, alpha: 1))
        precondition(moving(view) == step * (row + 1), "\(count): \(moving(view))")
      }
    }
  }
}

/// A damaged section is refused, and no read leaves it.
@MainActor func damage() throws {
  let whole = try bytes("spring")
  _ = try VectorRecord.decode(whole)
  for end in 0..<whole.count {
    precondition((try? VectorRecord.decode(whole.prefix(end))) == nil, "\(end)")
  }
  // The one entry: node, value, curve, duration, delay, and the three numbers of a spring.
  let entry = whole.count - 24
  for (at, byte) in [(entry, UInt8(9)), (entry + 2, 4), (entry + 3, 7), (entry + 7, 0x7f)] {
    var data = whole
    data[at] = byte
    if at == entry + 7 { data[at - 1] = 0x80 }
    precondition((try? VectorRecord.decode(data)) == nil, "byte \(at)")
  }
  var twice = whole
  twice[entry - 2] = 2
  twice.append(whole.suffix(24))
  precondition((try? VectorRecord.decode(twice)) == nil)
}

@main struct Motion {
  @MainActor static func main() throws {
    let arguments = CommandLine.arguments.dropFirst()
    if arguments.first == "segments" { return try segments() }
    guard arguments.first == "transitions" else {
      return try dashes(arguments.map { CGFloat(Double($0)!) })
    }
    try transitions()
    try redrawn()
    try jumps()
    try interruptions()
    try work()
    try damage()
  }
}
