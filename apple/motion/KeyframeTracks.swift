import QuartzCore

private let linearTiming = CAMediaTimingFunction(name: .linear)
private let easeTiming = CAMediaTimingFunction(controlPoints: 0.25, 0.1, 0.25, 1.0)
private let easeInTiming = CAMediaTimingFunction(controlPoints: 0.42, 0.0, 1.0, 1.0)
private let easeOutTiming = CAMediaTimingFunction(controlPoints: 0.0, 0.0, 0.58, 1.0)
private let easeInOutTiming = CAMediaTimingFunction(controlPoints: 0.42, 0.0, 0.58, 1.0)
private let zeroKeyTime = NSNumber(value: 0.0)
private let oneKeyTime = NSNumber(value: 1.0)

@inline(__always)
private func keyTimeNumber(_ offset: Double) -> NSNumber {
  if offset == 0.0 { return zeroKeyTime }
  if offset == 1.0 { return oneKeyTime }
  return NSNumber(value: offset)
}

extension MotionEasingSpec {
  func timingFunction() -> CAMediaTimingFunction {
    switch self {
    case .linear: return linearTiming
    case .ease: return easeTiming
    case .easeIn: return easeInTiming
    case .easeOut: return easeOutTiming
    case .easeInOut: return easeInOutTiming
    case .cubicBezier(let x1, let y1, let x2, let y2):
      return CAMediaTimingFunction(controlPoints: x1, y1, x2, y2)
    case .piecewiseLinear, .steps:
      return linearTiming
    }
  }

  /// Mirror cubic-bezier control points `(1 - x2, 1 - y2, 1 - x1, 1 - y1)` so playing a
  /// reversed keyframe track evaluates `1 - f(1 - u)` matching CSS Animations / Rust `exact_motion`.
  func reversed() -> MotionEasingSpec {
    switch self {
    case .linear:
      return .linear
    case .ease:
      return .cubicBezier(0.75, 0.0, 0.75, 0.9)
    case .easeIn:
      return .easeOut
    case .easeOut:
      return .easeIn
    case .easeInOut:
      return .easeInOut
    case .cubicBezier(let x1, let y1, let x2, let y2):
      return .cubicBezier(1.0 - x2, 1.0 - y2, 1.0 - x1, 1.0 - y1)
    case .steps(let count, let position):
      return .steps(count, position < 2 ? 1 - position : position)
    case .piecewiseLinear(let stops):
      return .piecewiseLinear(
        stops.reversed().map { MotionLinearStop(input: 1.0 - $0.input, output: 1.0 - $0.output) })
    }
  }

  func evaluate(at input: Double, before: Bool = false) -> Double {
    let x = min(max(input, 0.0), 1.0)
    switch self {
    case .linear:
      return x
    case .ease:
      return Self.solveBezier(x1: 0.25, y1: 0.1, x2: 0.25, y2: 1.0, x: x)
    case .easeIn:
      return Self.solveBezier(x1: 0.42, y1: 0.0, x2: 1.0, y2: 1.0, x: x)
    case .easeOut:
      return Self.solveBezier(x1: 0.0, y1: 0.0, x2: 0.58, y2: 1.0, x: x)
    case .easeInOut:
      return Self.solveBezier(x1: 0.42, y1: 0.0, x2: 0.58, y2: 1.0, x: x)
    case .cubicBezier(let x1, let y1, let x2, let y2):
      return Self.solveBezier(
        x1: Double(x1), y1: Double(y1), x2: Double(x2), y2: Double(y2), x: x
      )
    case .steps(let count, let position):
      let index = x * Double(count)
      let prior = before && index.rounded() == index
      return Self.step(count, position, Int(index) - (prior ? 1 : 0))
    case .piecewiseLinear(let stops):
      return Self.evaluatePiecewiseLinear(stops, at: x)
    }
  }

  // StepPosition wire order is jump-start, jump-end, jump-none, jump-both.
  static func step(_ count: Int, _ position: UInt8, _ index: Int) -> Double {
    let jumps = count + (position == 3 ? 1 : position == 2 ? -1 : 0)
    let first = position == 0 || position == 3 ? 1 : 0
    return Double(max(0, min(index + first, jumps))) / Double(jumps)
  }

  private static func evaluatePiecewiseLinear(_ stops: [MotionLinearStop], at x: Double) -> Double {
    // At a repeated input the last stop wins. Outside the stops continue
    // the first or last segment, as in the shared motion evaluator.
    let index = stops.firstIndex { Double($0.input) > x } ?? stops.count
    if index > 0 && Double(stops[index - 1].input) == x {
      return Double(stops[index - 1].output)
    }
    let upper = max(1, min(index, stops.count - 1))
    let a = stops[upper - 1]
    let b = stops[upper]
    if a.input == b.input { return Double(b.output) }
    let t = (x - Double(a.input)) / (Double(b.input) - Double(a.input))
    return Double(a.output) + (Double(b.output) - Double(a.output)) * t
  }

  private static func solveBezier(
    x1: Double, y1: Double, x2: Double, y2: Double, x: Double
  ) -> Double {
    if x <= 0.0 { return 0.0 }
    if x >= 1.0 { return 1.0 }
    if x1 == y1 && x2 == y2 { return x }
    let cx = 3.0 * x1
    let bx = 3.0 * (x2 - x1) - cx
    let ax = 1.0 - cx - bx
    let eps = 1e-7
    var t = x
    var solved = false
    for _ in 0..<8 {
      let err = ((ax * t + bx) * t + cx) * t - x
      if abs(err) < eps {
        solved = true
        break
      }
      let slope = (3.0 * ax * t + 2.0 * bx) * t + cx
      if abs(slope) < 1e-6 { break }
      t -= err / slope
    }
    if !solved {
      var low = 0.0
      var high = 1.0
      t = x
      for _ in 0..<64 {
        if high - low <= eps { break }
        if ((ax * t + bx) * t + cx) * t < x {
          low = t
        } else {
          high = t
        }
        t = (low + high) * 0.5
      }
    }
    let cy = 3.0 * y1
    let by = 3.0 * (y2 - y1) - cy
    let ay = 1.0 - cy - by
    return ((ay * t + by) * t + cy) * t
  }
}

extension MotionAnimSpec {
  func timelineTime(_ progress: Double) -> Double {
    let delay = Double(delayMs) / 1000
    return infinite ? max(0, delay) : progress * max(0, delay + activeDuration)
  }

  var discrete: Bool {
    guard case .steps = easing else { return false }
    return stops.allSatisfy { $0.easing == nil }
  }

  var fillsBefore: Bool { fillMode == 2 || fillMode == 3 }
  var fillsAfter: Bool { fillMode == 1 || fillMode == 3 }
  var initialProgress: Double { direction == 0 || direction == 2 ? 0 : 1 }
  // CSS Easing uses the value just before a jump while filling backwards
  // on a forward iteration or forwards on a reverse iteration.
  var finalBefore: Bool {
    let flipped =
      direction >= 2 && iterations > 0 && ceil(iterations).truncatingRemainder(dividingBy: 2) == 0
    return (initialProgress == 1) != flipped
  }

  func beforeFlag(at time: Double, earliest: Double = 0) -> Bool {
    let delay = Double(delayMs) / 1000
    if time < max(earliest, delay) { return initialProgress == 0 }
    return time >= max(earliest, delay + activeDuration) && finalBefore
  }

  var scalesAxes: Bool { stops.contains { $0.scale.map { $0.x != $0.y } == true } }

  var activeDuration: Double {
    if durationMs == 0 { return 0 }
    return infinite ? .infinity : Double(durationMs) / 1000 * Double(iterations)
  }
}

struct ResolvedTrack<T> {
  let times: [NSNumber]
  let values: [T]
  let timings: [CAMediaTimingFunction]
}

// CSS Animations pairs entries of each name from the end of the list.
extension Array where Element == MotionAnimSpec {
  private func laterEntries(_ index: Int) -> Int {
    self[(index + 1)...].count { $0.name == self[index].name }
  }

  func entryKey(_ index: Int) -> String {
    "\(laterEntries(index)).\(self[index].name)"
  }

  func predecessor(_ index: Int, in old: [MotionAnimSpec]) -> Int? {
    var skip = laterEntries(index)
    for i in old.indices.reversed() where old[i].name == self[index].name {
      if skip == 0 { return i }
      skip -= 1
    }
    return nil
  }
}

@MainActor protocol AppleKeyframeTracks {}

extension AppleKeyframeTracks {
  /// Premultiplied sRGB RGBA linear interpolation matching `motion/src/property.rs` (CSS Color 4).
  static func lerpPackedRGBA(_ a: UInt32, _ b: UInt32, _ t: Double) -> UInt32 {
    let aa = Double(a & 0xff) / 255.0
    let ba = Double(b & 0xff) / 255.0
    let pa = min(max(aa + (ba - aa) * t, 0.0), 1.0)
    if pa <= 0.0 { return 0 }
    func ch(_ shift: UInt32) -> UInt32 {
      let av = Double((a >> shift) & 0xff) / 255.0 * aa
      let bv = Double((b >> shift) & 0xff) / 255.0 * ba
      return UInt32(min(max(round(((av + (bv - av) * t) / pa) * 255.0), 0.0), 255.0))
    }
    let qa = UInt32(min(max(round(pa * 255.0), 0.0), 255.0))
    return (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | qa
  }

  // Core Animation interpolates straight components. CSS interpolates premultiplied
  // colour. At a transparent stop take the hue of the visible end of each leg.
  static func colorFrames(_ track: ResolvedTrack<UInt32>) -> ResolvedTrack<UInt32> {
    guard !track.timings.isEmpty, track.values.contains(where: { $0 & 255 != 255 }) else {
      return track
    }
    var times = [track.times[0]]
    var values = [track.values[0]]
    var timings = [CAMediaTimingFunction]()
    for (i, curve) in track.timings.enumerated() {
      let a = track.values[i]
      let b = track.values[i + 1]
      let start = track.times[i].doubleValue
      let end = track.times[i + 1].doubleValue
      func append(_ time: Double, _ value: UInt32, _ timing: CAMediaTimingFunction) {
        times.append(keyTimeNumber(time))
        values.append(value)
        timings.append(timing)
      }
      if a & 255 == b & 255 || start == end {
        append(end, b, curve)
      } else if b & 255 == 0 {
        append(end, a & 0xffff_ff00, curve)
      } else if a & 255 == 0 {
        if i == 0 {
          values[0] = b & 0xffff_ff00
        } else {
          append(start, b & 0xffff_ff00, linearTiming)
        }
        append(end, b, curve)
      } else {
        // Subdivide where straight interpolation misses the premultiplied
        // colour, especially near transparent ends and overshoot crossings.
        var p = [Float](repeating: 0, count: 2)
        var q = p
        curve.getControlPoint(at: 1, values: &p)
        curve.getControlPoint(at: 2, values: &q)
        typealias Sample = (time: Double, color: UInt32)
        func sample(_ t: Double) -> Sample {
          let u = 1 - t
          func point(_ axis: Int) -> Double {
            t * (3 * u * (u * Double(p[axis]) + t * Double(q[axis])) + t * t)
          }
          return (start + (end - start) * point(0), lerpPackedRGBA(a, b, point(1)))
        }
        func refine(_ left: Sample, _ right: Sample, _ t: Double, _ span: Double, _ depth: Int) {
          let mid = sample(t)
          let ratio = (mid.time - left.time) / (right.time - left.time)
          func misses(_ shift: UInt32) -> Bool {
            func byte(_ value: UInt32) -> Double { Double((value >> shift) & 255) }
            let first = byte(left.color)
            return abs(first + ratio * (byte(right.color) - first) - byte(mid.color)) > 0.9
          }
          if depth < 3 || (depth < 12 && (misses(0) || misses(8) || misses(16) || misses(24))) {
            refine(left, mid, t - span, span / 2, depth + 1)
            refine(mid, right, t + span, span / 2, depth + 1)
          } else {
            append(right.time, right.color, linearTiming)
          }
        }
        refine((start, a), (end, b), 0.5, 0.25, 0)
      }
    }
    return ResolvedTrack(times: times, values: values, timings: timings)
  }

  static func sameSpecIgnoringPaused(_ a: MotionAnimSpec, _ b: MotionAnimSpec) -> Bool {
    a.name == b.name
      && a.durationMs == b.durationMs
      && a.delayMs == b.delayMs
      && a.iterations == b.iterations
      && a.infinite == b.infinite
      && a.direction == b.direction
      && a.fillMode == b.fillMode
      && a.easing == b.easing
      && a.transformStops == b.transformStops
      && a.stops == b.stops
  }

  private static func directed(_ progress: Double, direction: UInt8, odd: Bool) -> Double {
    switch direction {
    case 1: return 1 - progress
    case 2: return odd ? 1 - progress : progress
    case 3: return odd ? progress : 1 - progress
    default: return progress
    }
  }

  static func finalDirectedProgress(_ spec: MotionAnimSpec) -> Double {
    finalDirectedProgress(
      direction: spec.direction, iterations: spec.iterations, infinite: spec.infinite)
  }

  static func finalDirectedProgress(direction: UInt8, iterations: Float, infinite: Bool) -> Double {
    if infinite { return directed(1, direction: direction, odd: false) }
    guard iterations.isFinite && iterations >= 0 else { return 0 }
    let count = Double(iterations)
    let whole = floor(count)
    let fraction = count - whole
    let odd = whole.truncatingRemainder(dividingBy: 2) != 0
    // At a positive whole count the last iteration ends at 1. Flip parity
    // instead of subtracting 1, which loses precision for large counts.
    if fraction == 0 && count > 0 {
      return directed(1, direction: direction, odd: !odd)
    }
    return directed(fraction, direction: direction, odd: odd)
  }

  /// Exact Web Animations / Rust `exact_motion` directed progress at local time `t` (seconds),
  /// or `nil` when the animation has no effect at `t`. Nothing is active before `earliest`.
  static func directedProgress(
    _ spec: MotionAnimSpec, atLocalTime t: Double, earliest: Double = 0
  ) -> Double? {
    guard t.isFinite, spec.durationMs.isFinite, spec.durationMs >= 0, spec.delayMs.isFinite,
      spec.iterations.isFinite, spec.iterations >= 0
    else { return nil }
    let dur = Double(spec.durationMs) / 1000.0
    let delay = Double(spec.delayMs) / 1000.0
    let activeDuration = spec.activeDuration
    let end = max(delay + activeDuration, earliest)
    let before = t < max(delay, earliest)
    let after = t >= end
    let active: Double
    if before {
      guard spec.fillsBefore else { return nil }
      active = max(t - delay, 0)
    } else if after {
      guard spec.fillsAfter else { return nil }
      active = max(min(t - delay, activeDuration), 0)
    } else {
      active = t - delay
    }
    let overall: Double
    if dur == 0.0 {
      overall = before ? 0.0 : (spec.infinite ? .infinity : Double(spec.iterations))
    } else {
      overall = active / dur
    }
    var simple: Double
    if !overall.isFinite {
      simple = 0.0
    } else {
      simple = overall - floor(overall)
    }
    if simple == 0.0 && !before && active == activeDuration
      && (spec.infinite || spec.iterations != 0)
    {
      simple = 1.0
    }
    let odd: Bool
    if (after && spec.infinite) || !overall.isFinite {
      odd = false
    } else if simple == 1.0 {
      odd = floor(overall).truncatingRemainder(dividingBy: 2.0) == 0.0
    } else {
      odd = floor(overall).truncatingRemainder(dividingBy: 2.0) != 0.0
    }
    return directed(simple, direction: spec.direction, odd: odd)
  }

  func sampleTrack<T>(
    spec: MotionAnimSpec,
    progress p: Double, before: Bool = false,
    resting: T,
    extract: (MotionStopSpec) -> T?,
    lerp: (T, T, Double) -> T
  ) -> T? {
    typealias Stop = (offset: Double, easing: MotionEasingSpec, value: T)
    var lower: Stop?
    var upper: Stop?
    for stop in spec.stops {
      guard let value = extract(stop) else { continue }
      let offset = Double(stop.offset)
      lower = upper
      if lower == nil && offset > 0 { lower = (0, spec.easing, resting) }
      upper = (offset, stop.easing ?? spec.easing, value)
      // Offsets are ordered. At an exact match the last stop at this offset wins.
      if lower != nil && offset > p { break }
    }
    guard var hi = upper else { return nil }
    if hi.offset < 1 && (lower == nil || hi.offset <= p) {
      lower = hi
      hi = (1, spec.easing, resting)
    }
    guard let lo = lower else { return hi.value }
    let span = hi.offset - lo.offset
    if span <= 0 { return p >= hi.offset ? hi.value : lo.value }
    return lerp(lo.value, hi.value, lo.easing.evaluate(at: (p - lo.offset) / span, before: before))
  }

  func buildTrack<T: BinaryFloatingPoint>(
    spec: MotionAnimSpec, reverse: Bool, delayed: Bool? = nil, resting: T,
    extract: (MotionStopSpec) -> T?
  ) -> ResolvedTrack<T>? {
    buildTrack(spec: spec, reverse: reverse, delayed: delayed, resting: resting, extract: extract) {
      a, b, t in
      T(Double(a) + (Double(b) - Double(a)) * t)
    }
  }

  func buildTrack<T>(
    spec: MotionAnimSpec,
    reverse: Bool,
    delayed: Bool? = nil,
    resting: T,
    extract: (MotionStopSpec) -> T?, lerp: (T, T, Double) -> T
  ) -> ResolvedTrack<T>? {
    var times: [NSNumber] = []
    var values: [T] = []
    var timings: [CAMediaTimingFunction] = []
    let discrete = spec.discrete
    let holdsBefore = spec.fillsBefore && (delayed ?? (spec.delayMs > 0))
    var previous = spec.easing
    var needsEnd = false
    var last = resting
    var displacedEnd = false
    func emit(_ time: Double, _ easing: MotionEasingSpec, _ value: T) {
      var end = value
      if let start = times.last?.doubleValue {
        let curve = reverse ? easing.reversed() : previous
        // At a jump the incoming and outgoing segments need separate values at the same time.
        func begin(_ first: T) {
          if times.count == 1 {
            values[0] = first
          } else {
            times.append(keyTimeNumber(start))
            values.append(first)
            timings.append(linearTiming)
          }
        }
        if case .steps(let count, let position) = curve, time > start {
          // Core Animation has one calculation mode per track. For a mixed
          // track put the held value and its successor at the same key time.
          // A reversed step still shows the higher-progress value at the
          // boundary. Start its successor at the next representable time.
          let holdStart = reverse || (start == 0 && holdsBefore)
          func jump(_ i: Int) -> Double {
            if i == count { return time }
            let edge = start + (time - start) * Double(i) / Double(count)
            return reverse || (i == 0 && holdStart) ? min(edge.nextUp, time) : edge
          }
          for i in 0..<count {
            let held = lerp(last, value, MotionEasingSpec.step(count, position, i))
            if i == 0 && !holdStart {
              if discrete { values[values.count - 1] = held } else { begin(held) }
            } else {
              if i == 0 && !discrete {
                times.append(keyTimeNumber(jump(0)))
                values.append(last)
                timings.append(linearTiming)
              }
              times.append(keyTimeNumber(jump(i)))
              values.append(held)
              if !discrete { timings.append(linearTiming) }
            }
            if !discrete {
              times.append(keyTimeNumber(jump(i + 1)))
              values.append(held)
              timings.append(linearTiming)
            }
          }
          displacedEnd = false
        } else if case .piecewiseLinear(let stops) = curve, time > start {
          let initial = curve.evaluate(at: 0)
          if displacedEnd || initial != 0 { begin(lerp(last, value, initial)) }
          for stop in stops where stop.input > 0 && stop.input < 1 {
            times.append(keyTimeNumber(start + (time - start) * Double(stop.input)))
            values.append(lerp(last, value, Double(stop.output)))
            timings.append(linearTiming)
          }
          let final = curve.evaluate(at: 1)
          end = lerp(last, value, final)
          displacedEnd = final != 1
        } else {
          if displacedEnd && time > start { begin(last) }
          displacedEnd = false
        }
        if !discrete { timings.append(curve.timingFunction()) }
      }
      times.append(keyTimeNumber(time))
      values.append(end)
      last = value
      previous = easing
    }
    let stops = spec.stops
    for i in stops.indices {
      let stop = stops[reverse ? stops.count - 1 - i : i]
      guard let value = extract(stop) else { continue }
      if times.isEmpty {
        let capacity = stops.count + 2
        times.reserveCapacity(capacity)
        values.reserveCapacity(capacity)
        timings.reserveCapacity(capacity - 1)
        if reverse ? stop.offset < 1 : stop.offset > 0 { emit(0, spec.easing, resting) }
      }
      let offset = Double(stop.offset)
      emit(reverse ? 1 - offset : offset, stop.easing ?? spec.easing, value)
      needsEnd = reverse ? offset > 0 : offset < 1
    }
    guard !times.isEmpty else { return nil }
    if needsEnd { emit(1, spec.easing, resting) }
    return ResolvedTrack(times: times, values: values, timings: timings)
  }

  // The engine has already eased continuous legs. For steps it sent the levels.
  // Use the same clock as the other properties to place each jump and its reverse.
  private func listClock(_ spec: MotionAnimSpec) -> MotionAnimSpec? {
    guard !spec.transforms.isEmpty else { return nil }
    var legs: [(Float, Float, MotionEasingSpec)] = []
    var start: Float = 0
    var curve = spec.easing
    func finish(_ end: Float) {
      if case .steps = curve, end > start { legs.append((start, end, curve)) }
    }
    for (i, stop) in spec.stops.enumerated() where spec.transformStops & (1 << i) != 0 {
      finish(stop.offset)
      start = stop.offset
      curve = stop.easing ?? spec.easing
    }
    finish(1)
    guard !legs.isEmpty else { return nil }
    var clock = spec
    let discrete = spec.discrete
    clock.stops = spec.transforms.compactMap { sample in
      let t = sample[0]
      let leg = legs.first { $0.0 <= t && t < $0.1 }
      if let leg, t > leg.0 { return nil }
      return MotionStopSpec(
        offset: t, easing: discrete ? nil : (leg?.2 ?? .linear), opacity: nil, translate: nil,
        scale: nil, rotate: nil, background: nil)
    }
    return clock
  }

  func listValue(_ spec: MotionAnimSpec, _ p: Double, before: Bool) -> MotionList {
    let time = listClock(spec).flatMap {
      sampleTrack(
        spec: $0, progress: p, before: before, resting: 0,
        extract: { Double($0.offset) }, lerp: { $0 + ($1 - $0) * $2 })
    }
    return MotionList(samples: spec.transforms, progress: time ?? p)
  }

  func listTrack(
    _ spec: MotionAnimSpec, delayed: Bool? = nil, _ apply: (MotionList) -> CATransform3D
  ) -> ResolvedTrack<
    NSValue
  >? {
    guard !spec.transforms.isEmpty else { return nil }
    let reverse = spec.direction == 1 || spec.direction == 3
    if let clock = listClock(spec),
      let track = buildTrack(
        spec: clock, reverse: reverse, delayed: delayed, resting: 0, extract: { Double($0.offset) })
    {
      let values = track.values.map {
        NSValue(caTransform3D: apply(MotionList(samples: spec.transforms, progress: $0)))
      }
      return ResolvedTrack(times: track.times, values: values, timings: track.timings)
    }
    let samples = reverse ? Array(spec.transforms.reversed()) : spec.transforms
    return ResolvedTrack(
      times: samples.map { NSNumber(value: reverse ? 1 - $0[0] : $0[0]) },
      values: samples.map { NSValue(caTransform3D: apply(MotionList(sample: $0))) },
      timings: Array(repeating: linearTiming, count: samples.count - 1))
  }

  func makeAppleKeyframe(
    _ spec: MotionAnimSpec, _ keyPath: String, _ keyTimes: [NSNumber],
    _ values: [Any], _ timings: [CAMediaTimingFunction], _ target: CALayer,
    _ effectiveDelay: Double, _ isExit: Bool, now: Double? = nil
  ) -> (CAKeyframeAnimation, Bool) {
    let dur = Double(spec.durationMs) / 1000
    let safeDur = max(dur, 0.0001)
    let autoreverses = spec.direction == 2 || spec.direction == 3
    let repeatCount: Float =
      spec.infinite
      ? .infinity : (autoreverses ? spec.iterations * 0.5 : spec.iterations)
    let keep = isExit || spec.fillsAfter
    let caFill: CAMediaTimingFillMode
    if spec.fillsBefore {
      caFill = keep ? .both : .backwards
    } else {
      caFill = keep ? .forwards : .removed
    }

    let anim = CAKeyframeAnimation(keyPath: keyPath)
    anim.keyTimes = keyTimes
    anim.values = values
    if spec.discrete {
      anim.calculationMode = .discrete
    } else {
      anim.timingFunctions = timings
    }
    anim.duration = safeDur
    anim.autoreverses = autoreverses
    anim.repeatCount = repeatCount
    anim.fillMode = caFill
    anim.isRemovedOnCompletion = !keep && !spec.infinite
    if effectiveDelay != 0 {
      let startOffset: Double
      if spec.infinite && effectiveDelay < 0 {
        let cycle = autoreverses ? 2.0 * safeDur : safeDur
        startOffset = -((-effectiveDelay).truncatingRemainder(dividingBy: cycle))
      } else {
        startOffset = effectiveDelay
      }
      anim.beginTime = (now ?? target.convertTime(CACurrentMediaTime(), from: nil)) + startOffset
    }
    return (anim, !isExit && spec.fillsAfter && !spec.infinite)
  }
}
