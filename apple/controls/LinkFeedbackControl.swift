import UIKit

@MainActor func trackLinkPress(_ control: UIControl, _ tracking: Bool) {
  (control as? LinkFeedbackControl)?.tracksChildPress = tracking
}

#if UNIFORM
  @MainActor func followHoldHook(_ host: SessionView, _ link: LinkFeedbackControl, _ node: UInt32) {
    link.hold = { [weak host] on in
      host.flatMap(UniformPages.of)?.state(.held, node, on, scales: true)
    }
  }
#endif

class LinkFeedbackControl: UIControl {
  var dimsLink = false {
    didSet {
      if oldValue && !dimsLink { layer.removeAnimation(forKey: "exact.link") }
    }
  }
  fileprivate var tracksChildPress = false {
    didSet {
      if tracksChildPress && !oldValue { layer.removeAnimation(forKey: "exact.link") }
    }
  }
  #if UNIFORM
    /// Hears when the link is held, which fades its view.
    var hold: ((Bool) -> Void)?
  #endif
  override var isHighlighted: Bool {
    didSet {
      guard dimsLink && !tracksChildPress else { return }
      #if UNIFORM
        hold?(isHighlighted)
      #endif
      let now = layer.convertTime(CACurrentMediaTime(), from: nil)
      let fade = CABasicAnimation(keyPath: "opacity")
      fade.isAdditive = true
      fade.fromValue = -0.35 * layer.opacity
      if isHighlighted {
        fade.toValue = fade.fromValue
        fade.beginTime = now
        fade.duration = .greatestFiniteMagnitude
      } else if oldValue, let hold = layer.animation(forKey: "exact.link") {
        // A scroller can deliver down and up together.
        fade.toValue = 0
        fade.beginTime = max(now, hold.beginTime + 0.1)
        fade.fillMode = .backwards
        fade.duration = 0.2
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
      } else {
        return layer.removeAnimation(forKey: "exact.link")
      }
      layer.add(fade, forKey: "exact.link")
    }
  }
  override func cancelTracking(with event: UIEvent?) {
    super.cancelTracking(with: event)
    if dimsLink { layer.removeAnimation(forKey: "exact.link") }
  }
}
