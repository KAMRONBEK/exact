import UIKit

extension SessionView {
  @objc func press(_ control: UIControl, forEvent event: UIEvent? = nil) {
    func ended(_ touches: Set<UITouch>?) -> UITouch? {
      touches?.first { $0.phase == .ended && $0.view?.isDescendant(of: control) == true }
    }
    // The touch can belong to an element with a gesture inside the button.
    guard let event, let touch = ended(event.touches(for: control)) ?? ended(event.allTouches)
    else { return controlPress(control, value: "") }
    let p = touch.location(in: control.window)
    let local = touch.location(in: control)
    let flags = event.modifierFlags
    let mask =
      (flags.contains(.shift) ? 1 : 0) | (flags.contains(.control) ? 2 : 0)
      | (flags.contains(.alternate) ? 4 : 0) | (flags.contains(.command) ? 8 : 0)
    let x = local.x - control.bounds.minX
    let y = local.y - control.bounds.minY
    // UIKit can report zero taps after a hold that ends inside the control.
    let count = max(1, touch.tapCount)
    controlPress(control, value: "\(p.x),\(p.y),\(mask),\(count),\(x),\(y)")
  }

  func pointerPress(_ input: NativeTarget, value: String) -> Bool {
    guard !value.isEmpty else { return false }
    // Only a host that captures shown input reads `shown`.
    if postNativeInput(input, .activate, value: value) {
      runPosted(shown: true, activation: true)
    }
    return true
  }

  func pointerPress(_ target: ExactSceneTarget, value: String) -> Bool {
    guard !value.isEmpty, var input = snapshot?.nativeTarget(target.node) else { return false }
    // A press held behind a dialog keeps the revision it was made in.
    input.target = target
    return pointerPress(input, value: value)
  }
}
