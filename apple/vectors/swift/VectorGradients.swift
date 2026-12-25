// Gradient paint for a shape layer. Compiled only into a product whose plan
// has a gradient, so a drawing without one links none of it.
import UIKit

extension VectorShape {
  /// A gradient replaces the one paint of its shape, which the record leaves on the painted side.
  var paintsStroke: Bool {
    if case .none = fill { return true }
    return false
  }
}

/// A bitmap of the gradient behind the outline. The outline is the layer's
/// mask, so its edge stays as sharp as a solid shape's.
final class VectorGradientLayer: CALayer {
  private let ramp = CALayer()
  private var drawn: (box: CGRect, density: CGSize, colors: [CGColor])?

  func setOutline(_ shape: VectorShape, _ outline: CAShapeLayer) {
    let ink = CGColor(gray: 0, alpha: 1)
    outline.anchorPoint = .zero
    outline.fillColor = shape.paintsStroke ? nil : ink
    outline.strokeColor = shape.paintsStroke ? ink : nil
    mask = outline
  }

  func paint(
    _ node: VectorNode, in view: CALayer, scale: CGFloat,
    color: (VectorPaint, CGFloat) -> CGColor?
  ) {
    guard let gradient = node.gradient, let shape = node.shape else { return }
    let alpha = shape.paintsStroke ? shape.strokeOpacity : shape.fillOpacity
    let colors = gradient.stops.compactMap { color($0.paint, $0.opacity * alpha) }
    // A stop bound to state has no colour until its row arrives.
    guard colors.count == gradient.stops.count else { return }
    let origin = convert(CGPoint.zero, to: view)
    let x = convert(CGPoint(x: 1, y: 0), to: view)
    let y = convert(CGPoint(x: 0, y: 1), to: view)
    draw(
      gradient, in: shape, colors, visible: view.convert(view.bounds, to: self),
      density: CGSize(
        width: hypot(x.x - origin.x, x.y - origin.y) * scale,
        height: hypot(y.x - origin.x, y.y - origin.y) * scale))
  }

  /// `visible` is the drawing's box in this layer's space, which keeps the
  /// bitmap no larger than what is on screen. `density` is pixels in a user unit.
  private func draw(
    _ gradient: VectorGradient, in shape: VectorShape, _ colors: [CGColor], visible: CGRect,
    density: CGSize
  ) {
    var path = shape.path
    if shape.paintsStroke {
      path = path.copy(
        strokingWithWidth: shape.width, lineCap: shape.cap, lineJoin: shape.join,
        miterLimit: shape.miter)
    }
    var box = path.boundingBoxOfPath.intersection(visible)
    guard !box.isEmpty, density.width > 0, density.height > 0 else {
      ramp.contents = nil
      drawn = nil
      return
    }
    // One pixel more on each side keeps the bitmap's edge out of the mask's.
    box = box.insetBy(dx: -1 / density.width, dy: -1 / density.height)
    if let d = drawn, d.box == box, d.density == density, d.colors == colors { return }
    // A large view or a steep transform reaches past the screen, so the bitmap has a
    // limit, beyond which Core Animation enlarges it.
    let width = min((box.width * density.width).rounded(.up), 4096)
    let height = min((box.height * density.height).rounded(.up), 4096)
    // Like SVG, CGGradient interpolates these colours before it premultiplies them.
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
      let shading = CGGradient(
        colorsSpace: space, colors: colors as CFArray, locations: gradient.offsets),
      let context = CGContext(
        data: nil, width: Int(width), height: Int(height), bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return }
    context.translateBy(x: 0, y: height)
    context.scaleBy(x: width / box.width, y: -height / box.height)
    context.translateBy(x: -box.minX, y: -box.minY)
    context.concatenate(gradient.matrix)
    let ends: CGGradientDrawingOptions = [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    if gradient.radial {
      context.drawRadialGradient(
        shading, startCenter: .zero, startRadius: 0, endCenter: .zero, endRadius: 1, options: ends)
    } else {
      context.drawLinearGradient(shading, start: .zero, end: CGPoint(x: 1, y: 0), options: ends)
    }
    if ramp.superlayer == nil { addSublayer(ramp) }
    ramp.frame = box
    ramp.contents = context.makeImage()
    drawn = (box, density, colors)
  }
}
