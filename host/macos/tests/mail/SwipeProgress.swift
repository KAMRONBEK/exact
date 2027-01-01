import Metal
import QuartzCore

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    func fail(_ reason: String) -> Never {
      FileHandle.standardError.write(Data((reason + "\n").utf8))
      fatalError(reason)
    }
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fail("missing swipe window") }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView { host.views[id(name)!]! }
    func result() -> String { host.snapshot!.text(id("result")!) }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        guard Date() < deadline else { fail("waiting for \(label), got \(result())") }
        RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    until("the card") { id("answer") != nil }
    if !window.isKeyWindow { window.becomeKey() }
    window.layoutIfNeeded()
    window.displayIfNeeded()
    let card = view("card")
    let home = card.frame.minX
    let top = card.frame.minY
    let answer = view("answer")
    let start = answer.convert(CGPoint(x: 155, y: answer.bounds.midY), to: nil)
    var pressY = start.y
    func send(_ type: NSEvent.EventType, _ dx: CGFloat, _ dy: CGFloat = 0) {
      if type == .leftMouseDown { pressY = start.y - (card.frame.minY - top) }
      window.sendEvent(
        NSEvent.mouseEvent(
          with: type, location: CGPoint(x: start.x + dx, y: pressY - dy), modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseUp ? 0 : 0.5)!)
    }

    // Present the window offscreen so the layer samples include the current mouse event.
    var root = view("good").layer!
    while let parent = root.superlayer { root = parent }
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(
      pixelFormat: .bgra8Unorm, width: Int(root.bounds.width), height: Int(root.bounds.height),
      mipmapped: false)
    descriptor.usage = [.renderTarget, .shaderRead, .shaderWrite]
    let texture = MTLCreateSystemDefaultDevice()!.makeTexture(descriptor: descriptor)!
    let queue = texture.device.makeCommandQueue()!
    let renderer = CARenderer(mtlTexture: texture, options: [kCARendererMetalCommandQueue: queue])
    renderer.layer = root
    renderer.bounds = root.bounds
    defer { renderer.layer = nil }
    func distance() -> CGFloat { card.frame.minX - home }
    var knee: CGFloat = 64
    func check(_ expected: CGFloat) {
      CATransaction.flush()
      renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
      renderer.addUpdate(renderer.bounds)
      renderer.render()
      renderer.endFrame()
      func opacity(_ name: String) -> CGFloat {
        guard let shown = view(name).layer?.presentation() else {
          fail("missing layer for \(name)")
        }
        return CGFloat(shown.opacity)
      }
      let good = opacity("good")
      let again = opacity("again")
      let threshold = opacity("threshold")
      guard abs(threshold - min(1, max(0, expected / knee))) < 0.02 else {
        fail("threshold opacity \(threshold) at \(expected) of \(knee)")
      }
      guard abs(distance() - expected) < 1,
        abs(good - min(1, max(0, expected / 64))) < 0.02,
        abs(again - min(1, max(0, -expected / 64))) < 0.02
      else { fail("expected \(expected), card \(distance()), Good \(good), Again \(again)") }
    }
    check(0)
    for still in [true, false] {
      exact_gesture_set_still(host.pointerInput.raw, still)
      send(.leftMouseDown, 0)
      send(.leftMouseDragged, 20, 8)
      guard card.frame.minY == top + 8 else { fail("vertical travel of the first drag") }
      for x: CGFloat in [32, 64, 32, 0, -32, 32] {
        send(.leftMouseDragged, x, 120)
        guard card.frame.minY == top + 120 else { fail("vertical travel at \(x)") }
        check(x)
      }
      if still {
        host.pointerInput.cancel()
        guard card.frame.minY == top else { fail("vertical travel after cancel") }
        check(0)
      } else {
        send(.leftMouseUp, 32, 120)
      }
    }

    until("the return") { distance() < 28 }
    guard host.performAccessiblePress(id("change")!) else { fail("missing change") }
    until("the new knee") {
      host.snapshot?.sideText(id("card")!, .gesture).contains("knee=56") == true
    }
    let caught = distance()
    guard caught > 8, result().isEmpty else { fail("lost the return at \(caught)") }
    send(.leftMouseDown, 0)
    knee = 56
    check(caught)
    let travel = 64 - caught
    send(.leftMouseDragged, travel)
    guard (56..<64).contains(distance()) else { fail("between knees at \(distance())") }
    check(distance())
    send(.leftMouseUp, travel)
    until("one commit at the new knee") { result() == "R" }
    until("the card at rest") { distance() == 0 }
    check(0)
    exact_gesture_set_still(host.pointerInput.raw, true)
    send(.leftMouseDown, 0)
    send(.leftMouseDragged, 32)
    check(32)
    send(.leftMouseUp, 32)
    check(0)
    send(.leftMouseDown, 0)
    send(.leftMouseUp, 0)
    until("a drag takes the press and a click answers") { result() == "RA" }
    send(.leftMouseDown, 0)
    send(.leftMouseDragged, 32)
    check(32)
    // A new resting place must not restart the hint under a stationary pointer.
    let good = view("good").layer!
    let key = "exact.keyframe.0.opacity"
    guard let held = good.animation(forKey: key) else { fail("missing held hint") }
    for x: Float in [16, 0] {
      guard host.performAccessiblePress(id("move")!) else { fail("missing move") }
      until("the new resting place") {
        let row: ExactSceneGesture? = host.snapshot?.row(id("card")!, .gesture)
        return row?.tx == x
      }
      check(32)
      guard good.animation(forKey: key) === held else {
        fail("replaced the held hint at 32 points")
      }
    }
    guard host.performAccessiblePress(id("disable")!) else { fail("missing disable") }
    until("the swipe to be removed") {
      host.snapshot?.row(id("card")!, .gesture) as ExactSceneGesture? == nil
    }
    check(0)
    send(.leftMouseUp, 32)
  }
}
