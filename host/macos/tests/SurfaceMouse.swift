import AppKit

/// The view under the extension, with a page that takes the scrolls named in `pans`.
class Recorder: NSView {
  let handle = OpaquePointer(bitPattern: 1)
  override func resignFirstResponder() -> Bool { true }
  var pans: UInt32 = 0
  @objc dynamic func postKey(_ event: NSEvent, code: String, down: Bool) -> Bool { false }
  var passed = 0
  // SurfaceView.leaves
  override var isFlipped: Bool { true }
  override func scrollWheel(with event: NSEvent) { passed += 1 }
  override func rightMouseDown(with event: NSEvent) {}
}

/// The buttons that the mouse holds, as `NSEvent.pressedMouseButtons` would say.
var buttonsDown = 0
/// What the surface hears.
var heard: [String] = []
@discardableResult
func exact_world_point(
  _ handle: OpaquePointer, _ phase: UInt8, _ contact: UInt8, _ kind: UInt8, _ button: UInt8,
  _ modifiers: UInt8,
  _ x: Float, _ y: Float, _ time: Double
) -> Bool {
  heard.append(
    kind == 3 ? "pen \(phase)" : "point \(phase) button \(button) keys \(modifiers) at \(x) \(y)")
  return time != 42
}
func exact_world_release_keys(_ handle: OpaquePointer) { heard.append("release keys") }
func exact_world_surface_key(
  _ handle: OpaquePointer, _ code: String, _ usage: UInt32, _ down: Bool, _ modifiers: UInt8,
  _ text: String, _ plain: String
) -> Bool {
  guard code != "KeyX" else { return false }
  heard.append("\(code) \(down) \(modifiers) \(text) \(plain)")
  return true
}
func exact_world_wheel(
  _ handle: OpaquePointer, _ phase: UInt8, _ momentum: Bool, _ precise: Bool, _ x: Float,
  _ y: Float, _ dx: Float, _ dy: Float, _ modifiers: UInt8
) { heard.append("wheel \(phase) \(momentum) \(precise) by \(dx + 0) \(dy) keys \(modifiers)") }
func exact_world_pinch(
  _ handle: OpaquePointer, _ phase: UInt8, _ x: Float, _ y: Float, _ scale: Float
) { heard.append("pinch \(phase) \(scale)") }

/// AppKit makes no event with a phase or a magnification of ours.
final class Event: NSEvent {
  var at = NSPoint(x: 10, y: 20)
  var pen = false
  override var subtype: NSEvent.EventSubtype { pen ? .tabletPoint : .mouseEvent }
  var button = 0
  var keys: NSEvent.ModifierFlags = []
  var (fingers, runsOut): (NSEvent.Phase, NSEvent.Phase) = ([], [])
  var delta = CGPoint.zero
  var exact = false
  override var locationInWindow: NSPoint { at }
  override var buttonNumber: Int { button }
  override var modifierFlags: NSEvent.ModifierFlags { keys }
  var time: TimeInterval = 0
  override var timestamp: TimeInterval { time }
  override var phase: NSEvent.Phase { fingers }
  override var momentumPhase: NSEvent.Phase { runsOut }
  override var hasPreciseScrollingDeltas: Bool { exact }
  override var scrollingDeltaX: CGFloat { delta.x }
  override var scrollingDeltaY: CGFloat { delta.y }
  override var magnification: CGFloat { 0.25 }
}

func mouse(_ button: Int = 0, _ x: CGFloat = 10, keys: NSEvent.ModifierFlags = []) -> Event {
  let event = Event()
  (event.button, event.at.x, event.keys) = (button, x, keys)
  return event
}
func scroll(
  _ x: CGFloat, _ y: CGFloat, _ phase: NSEvent.Phase = [], momentum: NSEvent.Phase = []
) -> Event {
  let event = Event()
  (event.delta, event.fingers, event.runsOut) = (CGPoint(x: x, y: y), phase, momentum)
  event.exact = !phase.isEmpty || !momentum.isEmpty
  return event
}

func hears(_ view: Recorder) -> Bool {
  (heard, buttonsDown) = ([], 0)
  view.frame = NSRect(x: 0, y: 0, width: 100, height: 100)
  view.mouseMoved(with: mouse())
  view.mouseMoved(with: mouse(0, 200))
  buttonsDown = 1
  view.mouseDown(with: mouse(keys: [.shift, .command]))
  buttonsDown = 3
  view.rightMouseDown(with: mouse(1))
  view.mouseDragged(with: mouse(0, 200))
  view.rightMouseUp(with: mouse(1))
  buttonsDown = 0
  view.mouseUp(with: mouse(0, 200))
  // A menu took this release, and another app the next one.
  view.rightMouseDown(with: mouse(1))
  buttonsDown = 4
  view.otherMouseDown(with: mouse(2))
  buttonsDown = 1
  view.mouseDown(with: mouse())
  buttonsDown = 0
  view.mouseUp(with: mouse())
  let pen = mouse()
  pen.pen = true
  view.mouseDown(with: pen)
  view.mouseUp(with: mouse())
  view.mouseMoved(with: pen)
  let declined = mouse()
  declined.time = 42
  view.mouseDown(with: declined)
  view.mouseExited(with: mouse())
  // AppKit's own event, whose subtype raises an exception. The pen came last.
  view.mouseEntered(
    with: NSEvent.enterExitEvent(
      with: .mouseEntered, location: NSPoint(x: 10, y: 20), modifierFlags: [], timestamp: 0,
      windowNumber: 0, context: nil, eventNumber: 0, trackingNumber: 0, userData: nil)!)
  let step = scroll(0, -1)
  step.keys = [.control, .option]
  view.scrollWheel(with: step)
  // Up and down stay with the page, with the momentum of such a scroll in any direction.
  view.pans = 12
  view.scrollWheel(with: scroll(0, -5, .began))
  view.scrollWheel(with: scroll(0, -5, .changed))
  view.scrollWheel(with: scroll(-3, 0, momentum: .began))
  view.scrollWheel(with: scroll(-3, 1, .began))
  view.scrollWheel(with: scroll(0, -5, .ended))
  view.scrollWheel(with: scroll(0, -5, momentum: .changed))
  let key = NSEvent.keyEvent(
    with: .keyDown, location: .zero, modifierFlags: [.option], timestamp: 1,
    windowNumber: 0, context: nil, characters: "ø", charactersIgnoringModifiers: "o",
    isARepeat: false, keyCode: 31)!
  let modifier = NSEvent.keyEvent(
    with: .flagsChanged, location: .zero, modifierFlags: [.shift], timestamp: 2,
    windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "",
    isARepeat: false, keyCode: 56)!
  guard view.postKey(key, code: "KeyO", down: true),
    !view.postKey(key, code: "KeyX", down: true),
    view.postKey(modifier, code: "ShiftLeft", down: true)
  else { return false }
  guard view.resignFirstResponder() else { return false }
  let pinch = Event()
  pinch.fingers = .changed
  view.magnify(with: pinch)
  return view.passed == 3
    && heard == [
      "point 4 button 0 keys 0 at 10.0 80.0",
      "point 0 button 0 keys 9 at 10.0 80.0",
      "point 1 button 0 keys 0 at 200.0 80.0",
      "point 2 button 0 keys 0 at 200.0 80.0",
      "point 5 button 0 keys 0 at 200.0 80.0",
      "point 0 button 2 keys 0 at 10.0 80.0",
      "point 2 button 2 keys 0 at 10.0 80.0",
      "point 0 button 1 keys 0 at 10.0 80.0",
      "point 3 button 1 keys 0 at 10.0 80.0",
      "point 0 button 0 keys 0 at 10.0 80.0",
      "point 2 button 0 keys 0 at 10.0 80.0",
      "pen 0", "pen 2", "pen 4",
      "point 0 button 0 keys 0 at 10.0 80.0", "pen 5", "pen 4",
      "wheel 255 false false by 0.0 40.0 keys 6",
      "wheel 0 false true by 3.0 -1.0 keys 0",
      "wheel 2 false true by 0.0 5.0 keys 0",
      "wheel 1 true true by 0.0 5.0 keys 0",
      "KeyO true 4 ø o", "ShiftLeft true 1  ",
      "release keys", "pinch 1 1.25",
    ]
}

func routesScroll(_ view: Recorder) -> Bool {
  let deltas: [(CGFloat, CGFloat)] = [(3, 0), (-3, 0), (0, 3), (0, -3)]
  for (index, delta) in deltas.enumerated() {
    view.pans = 1 << index
    for (direction, move) in deltas.enumerated() {
      (view.passed, heard) = (0, [])
      view.scrollWheel(with: scroll(0, 0, .began))
      view.scrollWheel(with: scroll(0, 0, .changed))
      view.scrollWheel(with: scroll(move.0, move.1, .changed))
      view.scrollWheel(with: scroll(-delta.0, -delta.1, .changed))
      view.scrollWheel(with: scroll(0, 0, .ended))
      view.scrollWheel(with: scroll(-move.0, -move.1, momentum: .began))
      if index == direction {
        guard view.passed == 5, heard.isEmpty else { return false }
      } else {
        guard view.passed == 0, heard.count == 5,
          heard[0].hasPrefix("wheel 0 false"), heard[1].hasPrefix("wheel 1 false"),
          heard[4].hasPrefix("wheel 0 true")
        else { return false }
      }
    }
  }
  return true
}

for (index, view) in views.enumerated() {
  let right = hears(view) && routesScroll(view)
  precondition(
    right == (index == 0), "\(type(of: view)): \(heard) passed \(view.passed) pans \(view.pans)")
}
