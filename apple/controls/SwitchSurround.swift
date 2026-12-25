import UIKit

extension SceneSwitch {
  func addSurround() {
    let surround = SwitchSurround()
    let tap = UITapGestureRecognizer(target: self, action: #selector(tappedBeside))
    tap.delegate = surround
    surround.addGestureRecognizer(tap)
    addSubview(surround)
  }

  @objc private func tappedBeside(_ tap: UITapGestureRecognizer) {
    // Unlike the switch's own gesture, this one goes on when the switch is disabled, its page
    // leaves or a list gives it to another row between the touch and its end.
    guard isEnabled, let node, (tap.view as? SwitchSurround)?.touched == node,
      host?.views[node] === self
    else { return }
    setOn(!isOn, animated: true)
    sendActions(for: .valueChanged)
    sendActions(for: .touchUpInside)
  }

  /// Whether a touch beside the switch belongs to it. UIKit's own hit test asks a view before its
  /// subviews, and an app without appearance styles has no other.
  func takesBeside(_ point: CGPoint, with event: UIEvent?) -> Bool {
    subviews.contains {
      $0 is SwitchSurround && $0.point(inside: convert(point, to: $0), with: event)
    }
  }

  /// The distance in the window from the centre to a point in the target, which is at least
  /// 44 points each way
  /// (https://developer.apple.com/design/human-interface-guidelines/accessibility#Mobility).
  /// A switch that takes no tap on its centre has no target: it is disabled, inert or covered.
  fileprivate func reach(_ spot: CGPoint) -> CGFloat? {
    let target = bounds.insetBy(
      dx: min(0, (bounds.width - 44) / 2), dy: min(0, (bounds.height - 44) / 2))
    guard target.contains(convert(spot, from: nil)), isEnabled, let window else { return nil }
    let centre = convert(CGPoint(x: bounds.midX, y: bounds.midY), to: nil)
    guard let front = window.hitTest(centre, with: nil), front.isDescendant(of: self)
    else { return nil }
    return hypot(spot.x - centre.x, spot.y - centre.y)
  }
}

/// Takes the taps around a switch, because UIKit's own gesture ignores a touch that starts off
/// the bounds. This is no control, so a scroll view can still take a drag that starts here.
private final class SwitchSurround: UIView, UIGestureRecognizerDelegate {
  var touched: UInt32?

  func gestureRecognizer(_: UIGestureRecognizer, shouldReceive _: UITouch) -> Bool {
    touched = (superview as? SceneSwitch)?.node
    return true
  }

  /// The switch goes before a row or a label that holds it. Anything else at the point keeps the
  /// tap, and between two switches the nearer one takes it. A walk without an event asks what
  /// lies at a point, so it does not count this view.
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    guard event != nil, let window, let toggle = superview as? SceneSwitch, let host = toggle.host,
      !toggle.bounds.contains(convert(point, to: toggle))
    else { return false }
    let spot = convert(point, to: nil)
    guard let distance = toggle.reach(spot) else { return false }
    for case let other as SceneSwitch in host.views.values
    where other !== toggle && other.window === window {
      if let nearer = other.reach(spot), nearer < distance { return false }
    }
    return window.hitTest(spot, with: nil).map(isDescendant) ?? true
  }
}
