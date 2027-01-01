import AppKit

/// What a surface's view keeps between two events of the mouse or the trackpad.
@MainActor
final class SurfaceInput {
  /// The button of the last press. A second button is not heard until its release.
  fileprivate var button: Int?
  fileprivate var hoverKind: UInt8 = 1
  fileprivate var pressedKind: UInt8 = 1
  /// Whether the surface takes the scroll that goes on, as its start decided.
  fileprivate var scrolls = false
  fileprivate var pendingStart: NSEvent?
  fileprivate var area: NSTrackingArea?
}

extension NSEvent.Phase {
  /// The number that `exact_world_surface.h` gives this phase. Fingers that only rest have none.
  fileprivate var step: UInt8? {
    switch self {
    case .began: return 0
    case .changed, .stationary: return 1
    case .ended: return 2
    case .cancelled: return 3
    default: return nil
    }
  }
}

extension SurfaceView {
  private func modifiers(_ flags: NSEvent.ModifierFlags) -> UInt8 {
    let held: [(NSEvent.ModifierFlags, UInt8)] = [
      (.shift, 1), (.control, 2), (.option, 4), (.command, 8),
    ]
    return held.reduce(0) { $0 | (flags.contains($1.0) ? $1.1 : 0) }
  }

  override func resignFirstResponder() -> Bool {
    guard super.resignFirstResponder() else { return false }
    if let handle { exact_world_release_keys(handle) }
    return true
  }

  override func postKey(_ event: NSEvent, code: String, down: Bool) -> Bool {
    guard let handle else { return false }
    // AppKit raises an exception for characters on a modifier transition.
    let flags = event.type == .flagsChanged
    return exact_world_surface_key(
      handle, code, 0, down, modifiers(event.modifierFlags),
      flags ? "" : event.characters ?? "", flags ? "" : event.charactersIgnoringModifiers ?? "")
  }

  func listen() {
    guard input.area == nil else { return }
    let area = NSTrackingArea(
      rect: .zero,
      options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
      owner: self)
    addTrackingArea(area)
    input.area = area
  }

  private var pressed: Bool {
    guard let button = input.button else { return false }
    return NSEvent.pressedMouseButtons & (1 << button) != 0
  }

  /// Whether no press goes on. One whose release another app got is cancelled here.
  private func free(_ event: NSEvent) -> Bool {
    if pressed { return false }
    if input.button != nil { point(event, 3) }
    input.button = nil
    return true
  }

  private func at(_ event: NSEvent) -> CGPoint { convert(event.locationInWindow, from: nil) }

  @discardableResult
  private func point(_ event: NSEvent, _ phase: UInt8) -> Bool {
    guard let handle else { return false }
    let (at, flags) = (at(event), event.modifierFlags)
    let modifiers = modifiers(flags)
    // AppKit counts the right button before the middle one, and the web after it.
    let button = input.button ?? 0
    let number = button == 1 ? 2 : button == 2 ? 1 : UInt8(clamping: button)
    let kind: UInt8
    switch phase {
    // AppKit raises an exception for the subtype of an event of a tracking area.
    case 4 where event.type == .mouseEntered, 5: kind = input.hoverKind
    case 0, 4: kind = event.subtype == .tabletPoint ? 3 : 1
    default: kind = input.pressedKind
    }
    let accepted = exact_world_point(
      handle, phase, 0, kind, number, modifiers, Float(at.x), Float(at.y),
      event.timestamp)
    if accepted && phase == 0 { input.pressedKind = kind }
    if accepted && phase == 4 { input.hoverKind = kind }
    return accepted
  }

  private func press(_ event: NSEvent) {
    window?.makeFirstResponder(self)
    guard free(event) else { return }
    input.button = event.buttonNumber
    if !point(event, 0) { input.button = nil }
  }

  private func drag(_ event: NSEvent) {
    if input.button != nil { point(event, 1) }
  }

  private func release(_ event: NSEvent) {
    guard input.button == event.buttonNumber else { return }
    point(event, 2)
    input.button = nil
    if !bounds.contains(at(event)) { point(event, 5) }
  }

  override func mouseDown(with event: NSEvent) { press(event) }
  override func mouseDragged(with event: NSEvent) { drag(event) }
  override func mouseUp(with event: NSEvent) { release(event) }
  override func otherMouseDown(with event: NSEvent) { press(event) }
  override func otherMouseDragged(with event: NSEvent) { drag(event) }
  override func otherMouseUp(with event: NSEvent) { release(event) }
  override func rightMouseDragged(with event: NSEvent) { drag(event) }
  override func rightMouseUp(with event: NSEvent) { release(event) }
  override func rightMouseDown(with event: NSEvent) {
    press(event)
    // A box around the canvas can open its menu, which keeps the release to itself.
    super.rightMouseDown(with: event)
    if !pressed { release(event) }
  }

  override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }
  override func mouseMoved(with event: NSEvent) {
    // The window also sends its first responder moves that are elsewhere.
    if free(event), bounds.contains(at(event)) { point(event, 4) }
  }
  override func mouseExited(with event: NSEvent) {
    if !pressed { point(event, 5) }
  }

  override func scrollWheel(with event: NSEvent) {
    // A trackpad can begin at rest. Send the start and first movement to the same owner.
    if event.phase == .began { input.pendingStart = event }
    if let start = input.pendingStart, !event.phase.isEmpty {
      if event.phase == .cancelled || event.phase == .ended {
        input.pendingStart = nil
        return
      }
      let delta = event.macWheelPoints
      guard delta != .zero else { return }
      input.pendingStart = nil
      input.scrolls = !leaves(delta)
      if start !== event { sendWheel(start) }
    }
    sendWheel(event)
  }

  private func sendWheel(_ event: NSEvent) {
    let momentum = !event.momentumPhase.isEmpty
    let steps = event.phase.isEmpty && !momentum
    let phase = steps ? 255 : (momentum ? event.momentumPhase : event.phase).step
    let delta = event.macWheelPoints
    // A wheel step is independent of the fingers and their momentum.
    let takes = steps ? !leaves(delta) : input.scrolls
    guard takes, let handle, let phase else { return super.scrollWheel(with: event) }
    let at = at(event)
    exact_world_wheel(
      handle, phase, momentum, event.hasPreciseScrollingDeltas, Float(at.x), Float(at.y),
      Float(delta.x), Float(delta.y), modifiers(event.modifierFlags))
  }

  override func magnify(with event: NSEvent) {
    guard let handle, let phase = event.phase.step else { return super.magnify(with: event) }
    let at = at(event)
    exact_world_pinch(handle, phase, Float(at.x), Float(at.y), Float(1 + event.magnification))
  }
}
