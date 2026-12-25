import AVFoundation
import AppKit

class InputSurface: NSView {
  var interaction: ((VideoInput) -> Void)?
  var interactive = false {
    willSet { if !newValue { releaseInput() } }
  }
  var videoSize = CGSize.zero {
    willSet { if newValue != videoSize { releaseInput() } }
  }
  var rotation = 0 {
    willSet { if newValue != rotation { releaseInput() } }
  }
  private var drag: CGPoint?
  private var held = Set<UInt16>()

  override var acceptsFirstResponder: Bool { interactive && videoSize != .zero }

  override func becomeFirstResponder() -> Bool {
    guard acceptsFirstResponder, super.becomeFirstResponder() else { return false }
    layer?.borderColor = NSColor.keyboardFocusIndicatorColor.cgColor
    layer?.borderWidth = 2
    send("focus")
    return true
  }

  override func resignFirstResponder() -> Bool {
    guard super.resignFirstResponder() else { return false }
    cancelDrag()
    releaseKeys()
    layer?.borderWidth = 0
    send("blur")
    return true
  }

  func releaseInput() {
    if window?.firstResponder === self { window?.makeFirstResponder(nil) }
  }

  override func viewWillMove(toWindow next: NSWindow?) {
    if next !== window { releaseInput() }
    super.viewWillMove(toWindow: next)
  }

  private func cancelDrag() {
    guard let drag else { return }
    self.drag = nil
    send("pointercancel", at: drag)
  }

  private func releaseKeys() {
    let codes = held.sorted()
    held.removeAll()
    for code in codes { send("keyup", code: code) }
  }

  // Both the window event and the fitted rectangle use logical points.
  private func point(_ event: NSEvent, clamp: Bool = false) -> CGPoint? {
    guard acceptsFirstResponder, !bounds.isEmpty else { return nil }
    let swap = rotation % 180 != 0
    let size = swap ? CGSize(width: videoSize.height, height: videoSize.width) : videoSize
    let box = AVMakeRect(aspectRatio: size, insideRect: bounds)
    let p = convert(event.locationInWindow, from: nil)
    guard clamp || box.contains(p) else { return nil }
    let x = min(1, max(0, (p.x - box.minX) / box.width))
    let y = min(1, max(0, (p.y - box.minY) / box.height))
    switch rotation {
    case 90: return CGPoint(x: y, y: 1 - x)
    case 180: return CGPoint(x: 1 - x, y: 1 - y)
    case 270: return CGPoint(x: 1 - y, y: x)
    default: return CGPoint(x: x, y: y)
    }
  }

  override func mouseDown(with event: NSEvent) {
    guard let p = point(event) else { return super.mouseDown(with: event) }
    guard window?.makeFirstResponder(self) == true else { return }
    cancelDrag()
    drag = p
    send("pointerdown", at: p, event: event)
  }

  override func mouseDragged(with event: NSEvent) {
    guard drag != nil, let p = point(event, clamp: true) else {
      return super.mouseDragged(with: event)
    }
    drag = p
    send("pointermove", at: p, event: event)
  }

  override func mouseUp(with event: NSEvent) {
    guard drag != nil, let p = point(event, clamp: true) else {
      return super.mouseUp(with: event)
    }
    drag = nil
    send("pointerup", at: p, event: event)
  }

  override func scrollWheel(with event: NSEvent) {
    guard let p = point(event) else { return super.scrollWheel(with: event) }
    let factor: CGFloat = event.hasPreciseScrollingDeltas ? 1 : 10
    let dx = event.scrollingDeltaX * factor
    let dy = event.scrollingDeltaY * factor
    let delta: CGPoint
    switch rotation {
    case 90: delta = CGPoint(x: dy, y: -dx)
    case 180: delta = CGPoint(x: -dx, y: -dy)
    case 270: delta = CGPoint(x: -dy, y: dx)
    default: delta = CGPoint(x: dx, y: dy)
    }
    send("scroll", at: p, delta: delta, event: event)
  }

  override func keyDown(with event: NSEvent) {
    guard acceptsFirstResponder, window?.firstResponder === self,
      !event.modifierFlags.contains(.command)
    else { return super.keyDown(with: event) }
    held.insert(event.keyCode)
    send(
      "keydown", event: event, code: event.keyCode, text: event.characters ?? "",
      repeated: event.isARepeat)
  }

  // AppKit does not deliver the release of a key while Command is down.
  override func flagsChanged(with event: NSEvent) {
    if event.modifierFlags.contains(.command) { releaseKeys() }
    super.flagsChanged(with: event)
  }

  override func keyUp(with event: NSEvent) {
    guard held.remove(event.keyCode) != nil else { return super.keyUp(with: event) }
    send("keyup", event: event, code: event.keyCode)
  }

  private func send(
    _ kind: String, at point: CGPoint = .zero, delta: CGPoint = .zero,
    event: NSEvent? = nil, code: UInt16 = 0, text: String = "", repeated: Bool = false
  ) {
    let flags = event?.modifierFlags ?? []
    var modifiers: Int64 = 0
    if flags.contains(.shift) { modifiers |= 1 }
    if flags.contains(.control) { modifiers |= 2 }
    if flags.contains(.option) { modifiers |= 4 }
    if flags.contains(.command) { modifiers |= 8 }
    interaction?(
      VideoInput(
        kind: kind, x: point.x, y: point.y, dx: delta.x, dy: delta.y,
        code: Int64(code), text: text, modifiers: modifiers, repeated: repeated))
  }
}
