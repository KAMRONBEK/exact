import AppKit
import QuartzCore

struct MacWheelAxis {
  private var origin: CGFloat
  private(set) var target: CGFloat
  private var start = 0.0
  private(set) var end = 0.0
  private var slope: CGFloat = 0

  init(_ position: CGFloat) { (origin, target) = (position, position) }

  mutating func move(by points: CGFloat) {
    origin += points
    target += points
  }

  mutating func turn(_ points: CGFloat, limit: CGFloat, pixel: CGFloat, now: Double, late: Double) {
    let next = min(limit, max(0, min(limit, target) + points))
    guard next != target else { return }
    // Retarget at the event time, preserving velocity between display frames.
    let eventTime = now - late
    let time = end > eventTime ? max(start, eventTime) : now
    let (position, speed) = sample(at: time)
    let delta = next - position
    let duration = min(12, max(6, 14 - abs(delta) / pixel / 60)) / 60
    var remaining = duration - (time - eventTime)
    if delta * speed > 0 { remaining = min(remaining, 2.5 * delta / speed) }
    if abs(delta) <= pixel / 2 || remaining < 0.01 { remaining = 0 }
    (origin, target, start, end) = (position, next, time, time + remaining)
    slope = remaining > 0 ? speed * remaining / delta : 0
  }

  func sample(at time: Double) -> (position: CGFloat, speed: CGFloat) {
    guard time < end, end > start else { return (target, 0) }
    // Invert the time coordinate of cubic-bezier(0.42, 0.42 * slope, 0.58, 1).
    // Its derivative stays between 0.87 and 1.26.
    let share = max(0, (time - start) / (end - start))
    func cubic(_ t: CGFloat, _ a: CGFloat, _ b: CGFloat) -> (value: CGFloat, rate: CGFloat) {
      let u = 1 - t
      return (
        3 * u * u * t * a + 3 * u * t * t * b + t * t * t,
        3 * (u * u * a + 2 * t * u * (b - a) + t * t * (1 - b))
      )
    }
    var t = share
    for _ in 0..<5 {
      let x = cubic(t, 0.42, 0.58)
      t -= (x.value - share) / x.rate
    }
    let y = cubic(t, 0.42 * slope, 1)
    let distance = target - origin
    return (
      origin + distance * y.value,
      distance / (end - start) * y.rate / cubic(t, 0.42, 0.58).rate
    )
  }
}

@MainActor final class MacLineWheel {
  private weak var view: SceneScrollView?
  private var link: CADisplayLink?
  private var last: CGPoint
  private var x, y: MacWheelAxis

  init(_ view: SceneScrollView) {
    self.view = view
    last = view.contentView.scrollPosition
    (x, y) = (MacWheelAxis(last.x), MacWheelAxis(last.y))
  }

  var target: CGPoint { CGPoint(x: x.target, y: y.target) }

  func stop() {
    link?.invalidate()
    link = nil
    if view?.lineWheel === self { view?.lineWheel = nil }
  }

  /// Rows added above the reader move the content under a turn of the wheel.
  func moveContent(by points: CGFloat) {
    last.y += points
    y.move(by: points)
  }

  func retarget(_ delta: CGPoint, at now: Double, late: Double) -> Double {
    guard let clip = view?.contentView else { return 0 }
    let unit = clip.convert(CGSize(width: 1, height: 1), from: nil)
    let m = clip.scrollMetrics()
    guard m.valid, delta.x.isFinite, delta.y.isFinite else { return 0 }
    if m.position != last {
      (x, y) = (MacWheelAxis(m.position.x), MacWheelAxis(m.position.y))
      last = m.position
    }
    let pixel = clip.scrollPixel
    x.turn(delta.x * unit.width, limit: m.range.width, pixel: pixel, now: now, late: late)
    y.turn(delta.y * unit.height, limit: m.range.height, pixel: pixel, now: now, late: late)
    return max(x.end, y.end) - now
  }

  func turn(_ event: NSEvent) -> Double {
    guard let view else { return 0 }
    let late =
      event.timestamp > 0 ? max(0, ProcessInfo.processInfo.systemUptime - event.timestamp) : 0
    let remaining = retarget(
      event.macWheelPoints, at: CACurrentMediaTime(), late: late)
    guard remaining > 0, view.isLiveScrolling,
      view.window?.occlusionState.contains(.visible) == true,
      !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
      UserDefaults.standard.object(forKey: "NSScrollAnimationEnabled") as? Bool != false
    else {
      advance(to: .infinity)
      return 0
    }
    if link == nil {
      let display = view.displayLink(target: self, selector: #selector(frame))
      display.add(to: .main, forMode: .common)
      link = display
    }
    return remaining
  }

  @objc private func frame(_ link: CADisplayLink) {
    advance(to: link.targetTimestamp)
  }

  func advance(to time: Double) {
    guard let view, view.lineWheel === self, view.contentView.scrollPosition == last
    else { return stop() }
    let clip = view.contentView
    let range = clip.scrollRange
    let pixel = clip.scrollPixel
    func offset(_ axis: MacWheelAxis, _ limit: CGFloat) -> CGFloat {
      let value = axis.sample(at: time).position
      if axis.end == 0 { return value }
      if value >= limit { return limit }
      return min(limit, max(0, (value / pixel).rounded() * pixel))
    }
    view.moveClip(
      to: CGPoint(
        x: range.minX + offset(x, range.width), y: range.minY + offset(y, range.height)))
    last = clip.scrollPosition
    if time >= max(x.end, y.end) { stop() }
  }
}
