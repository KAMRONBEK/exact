import UIKit

struct WorldMotion {
  var available: Bool { false }
  func listen(_ generation: UInt32, shaken: @escaping (Double) -> Void) {}
}

struct HapticCue {
  init?(world: UInt8) { return nil }
}

struct HapticFeedback {
  func stop() {}
  func play(_ cue: HapticCue, in view: UIView, intensity: CGFloat) {}
  func moved(to window: UIWindow?) {}
}
