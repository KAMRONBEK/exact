import UIKit

final class SessionView: UIView {
  var views: [UInt32: UIView] = [:]
  func deliverSwitch(_: UInt32, _: Bool) {}
  func syncSwitchAccent(_: UInt32) {}
}

// No page code runs while a finger rests on the screen, so this plays the recognizer's calls.
@main struct SwitchTouch {
  @MainActor static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let toggle = SceneSwitch()
    toggle.host = host
    toggle.node = 1
    host.views[1] = toggle
    host.addSubview(toggle)
    // UIKit's own tap recognizer is on the switch itself.
    let tap = toggle.subviews.lazy.compactMap { $0.gestureRecognizers?.first }
      .first { $0 is UITapGestureRecognizer }!
    func turns(_ change: () -> Void) -> Bool {
      let before = toggle.isOn
      _ = tap.delegate!.gestureRecognizer!(tap, shouldReceive: UITouch())
      change()
      toggle.perform(NSSelectorFromString("tappedBeside:"), with: tap)
      return toggle.isOn != before
    }
    func check(_ holds: Bool, _ message: String) {
      guard !holds else { return }
      FileHandle.standardError.write(Data("FAIL: \(message)\n".utf8))
      exit(2)
    }
    check(turns {}, "a tap beside a switch must turn it")
    check(!turns { toggle.isEnabled = false }, "a switch disabled under the finger turned")
    toggle.isEnabled = true
    check(!turns { host.views[1] = nil }, "a switch that left under the finger turned")
    host.views[1] = toggle
    let recycled = turns {
      toggle.node = 2
      host.views = [2: toggle]
    }
    check(!recycled, "a switch given to another row under the finger turned")
    print("SWITCH_TOUCH_PASSED")
  }
}
