import AppKit

extension NSEvent {
  // AppKit has already accelerated the count of lines.
  static let macWheelLine: CGFloat = 40
  var macWheelPoints: CGPoint {
    let unit = hasPreciseScrollingDeltas ? 1 : Self.macWheelLine
    return CGPoint(x: -scrollingDeltaX * unit, y: -scrollingDeltaY * unit)
  }
}
