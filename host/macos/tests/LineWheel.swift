/// Turn a wheel that has no phases by a number of lines.
@MainActor func wheelLine(_ view: SceneScrollView, _ y: Double, x: Double = 0) {
  let raw = CGEvent(
    scrollWheelEvent2Source: nil, units: .line, wheelCount: 2,
    wheel1: Int32(y), wheel2: Int32(x), wheel3: 0)!
  raw.flags = []
  raw.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: y)
  raw.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: x)
  let event = NSEvent(cgEvent: raw)!
  precondition(!event.hasPreciseScrollingDeltas && event.scrollingDeltaY == y)
  view.scrollWheel(with: event)
}

@MainActor func checkLineWheel() {
  checkWheelCurve()
  let view = SceneScrollView(nodeId: 33, frame: NSMakeRect(0, 0, 200, 100))
  view.updateExtent(CGSize(width: 600, height: 600))
  func turn(_ y: Double, x: Double = 0) { wheelLine(view, y, x: x) }
  turn(-5)
  precondition(view.contentView.scrollPosition.y == 200, "five lines should move 200 points")
  turn(0.5, x: -2)
  precondition(view.contentView.scrollPosition == CGPoint(x: 80, y: 180))
  turn(-30)
  precondition(view.contentView.scrollPosition.y == view.contentView.scrollRange.height)
  turn(40)
  precondition(view.contentView.scrollPosition.y == 0)
  checkWheelFrames(view)

  let parent = SceneScrollView(nodeId: 34, frame: view.frame)
  parent.updateExtent(CGSize(width: 200, height: 600))
  parent.flippedDoc.addSubview(view)
  view.moveClip(to: CGPoint(x: 0, y: view.contentView.scrollRange.height))
  for policy: UInt32 in [1, 2, 0] {
    view.overscrollY = policy
    turn(-1)
    precondition(parent.contentView.scrollPosition.y == (policy == 0 ? 40 : 0))
  }
}

private func checkWheelCurve() {
  // Positions at 25 ms intervals for cubic-bezier(0.42, 0, 0.58, 1).
  func check(_ axis: MacWheelAxis, from: Double, _ expected: [CGFloat]) {
    for (index, point) in expected.enumerated() {
      let time = from + Double(index + 1) * 0.025
      let actual = axis.sample(at: time).position
      precondition(abs(actual - point) < 0.02, "expected \(point) at \(time), got \(actual)")
    }
  }
  func tick(_ delta: CGFloat, pixel: CGFloat, late: Double = 0) -> MacWheelAxis {
    var axis = MacWheelAxis(0)
    axis.turn(delta, limit: 2000, pixel: pixel, now: 0, late: late)
    return axis
  }
  check(tick(40, pixel: 1), from: 0, [1.24, 5.17, 11.71, 20, 28.29, 34.83, 38.76, 40])
  check(tick(600, pixel: 1), from: 0, [77.5, 300, 522.5, 600])
  let single = tick(200, pixel: 1)
  check(single, from: 0, [7.92, 32.87, 73.47, 121.34, 163.31, 190.17, 199.91, 200])
  let retina = tick(200, pixel: 0.5)
  check(retina, from: 0, [17.1, 69.3, 137.93, 186.58, 200])
  var repeated = retina
  repeated.turn(200, limit: 2000, pixel: 0.5, now: 0.05, late: 0)
  check(repeated, from: 0.05, [157.12, 276.36, 370.39, 400])
  // A tick that leaves only a short distance at speed should finish early.
  var short = retina
  short.turn(-100, limit: 2000, pixel: 0.5, now: 0.05, late: 0)
  precondition(short.sample(at: 0.08).position == 100)
  var reverse = retina
  reverse.turn(-200, limit: 2000, pixel: 0.5, now: 0.05, late: 0)
  check(reverse, from: 0.05, [123.14, 148.79, 143.47, 111.79, 68.11, 29.29])
  var delayed = single
  delayed.turn(200, limit: 2000, pixel: 1, now: 0.05, late: 0.02)
  check(delayed, from: 0.05, [134.24, 257.62, 357.46, 398.75, 400])
  precondition(tick(200, pixel: 1, late: 0.21).sample(at: 0).position == 200)
  var shrinking = retina
  shrinking.turn(-40, limit: 140, pixel: 0.5, now: 0.05, late: 0)
  precondition(shrinking.target == 100)
}

@MainActor private func checkWheelFrames(_ view: SceneScrollView) {
  view.moveClip(to: .zero)
  let clip = view.contentView
  let wheel = MacLineWheel(view)
  view.lineWheel = wheel
  let delta = CGPoint(x: 0, y: 200)
  let duration = wheel.retarget(delta, at: 1, late: 0)
  precondition(abs(duration - 0.12222) < 0.00001)
  wheel.advance(to: 1.05)
  precondition(abs(clip.scrollPosition.y - 69.3) <= 0.5)
  _ = wheel.retarget(delta, at: 1.05, late: 0)
  wheel.advance(to: 1.1)
  precondition(abs(clip.scrollPosition.y - 276.36) <= 0.5)
  wheel.advance(to: 1.16)
  precondition(clip.scrollPosition.y == 400 && view.lineWheel == nil)

  view.lineWheel = wheel
  _ = wheel.retarget(delta, at: 2, late: 0)
  precondition(!view.canConsumeWheel(dx: 0, dy: -1, coarse: true))
  precondition(view.canConsumeWheel(dx: 0, dy: -1))
  view.revealPosition(CGPoint(x: 0, y: 75))
  wheel.advance(to: 2.1)
  precondition(clip.scrollPosition.y == 75 && view.lineWheel == nil)

  view.lineWheel = wheel
  _ = wheel.retarget(delta, at: 3, late: 0)
  clip.scrollToPosition(CGPoint(x: 0, y: 50))
  wheel.advance(to: 3.1)
  precondition(clip.scrollPosition.y == 50 && view.lineWheel == nil)
}
