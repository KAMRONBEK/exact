import UIKit

func withoutMotionActions(_ body: () -> Void) {
  CATransaction.begin()
  CATransaction.setDisableActions(true)
  body()
  CATransaction.commit()
}

func finishMotionOnMain(_ completion: @escaping @MainActor () -> Void) {
  if Thread.isMainThread {
    MainActor.assumeIsolated { completion() }
  } else {
    DispatchQueue.main.async(execute: completion)
  }
}

final class MotionCompletionDelegate: NSObject, CAAnimationDelegate {
  weak var host: MotionHost?
  let nodeId: UInt32
  let specIndex: Int
  let runToken: UInt64

  init(host: MotionHost, nodeId: UInt32, specIndex: Int, runToken: UInt64) {
    self.host = host
    self.nodeId = nodeId
    self.specIndex = specIndex
    self.runToken = runToken
  }

  func animationDidStop(_ anim: CAAnimation, finished flag: Bool) {
    guard flag else { return }
    finishMotionOnMain {
      self.host?.handleEnterSpecCompleted(
        nodeId: self.nodeId, specIndex: self.specIndex, runToken: self.runToken)
    }
  }
}

final class MotionExitDelayDelegate: NSObject, CAAnimationDelegate {
  weak var ghost: CALayer?
  let specIndex: Int
  let opacity: Float?
  let transform: CATransform3D?
  let hasBackground: Bool
  let background: CGColor?
  let overriddenPaths: Set<String>

  init(
    ghost: CALayer, specIndex: Int, opacity: Float?, transform: CATransform3D?,
    hasBackground: Bool, background: CGColor?, overriddenPaths: Set<String>
  ) {
    self.ghost = ghost
    self.specIndex = specIndex
    self.opacity = opacity
    self.transform = transform
    self.hasBackground = hasBackground
    self.background = background
    self.overriddenPaths = overriddenPaths
  }

  func animationDidStop(_ anim: CAAnimation, finished flag: Bool) {
    guard flag else { return }
    finishMotionOnMain {
      guard let ghost = self.ghost, ghost.superlayer != nil else { return }
      withoutMotionActions {
        let prefix = "exact.keyframe.\(self.specIndex)."
        for key in ghost.animationKeys() ?? [] where key.hasPrefix(prefix) {
          ghost.removeAnimation(forKey: key)
        }
        MotionHost.pruneGhostKeys(ghost, before: self.specIndex, keyPaths: self.overriddenPaths)
        if let op = self.opacity { ghost.opacity = op }
        if let t = self.transform { ghost.transform = t }
        if self.hasBackground { ghost.backgroundColor = self.background }
      }
    }
  }
}

enum AttachSpecOutcome {
  case running([String])
  case delayedZeroActive([String])
  case completedImmediately
  case paused
  case none
}

struct MotionRestTransform: Equatable {
  var offset: CGPoint = .zero
  var depth: CGFloat = 0
  /// Factors for the width and the height.
  var scale = CGPoint(x: 1, y: 1)
  var angle: CGFloat = 0
  var axisX: CGFloat = 0
  var axisY: CGFloat = 0
  var list = MotionList()
  var axisZ: CGFloat = 1

  var zDegrees: CGFloat {
    guard axisX == 0, axisY == 0 else { return 0 }
    return axisZ < 0 ? -angle : angle
  }

  /// Takes the scale and turn on screen. A box flipped along one axis has two readings,
  /// half a turn apart. Take the one nearer the placed angle. A box turned in space keeps
  /// its own values, and a box without a size on screen keeps its angle.
  @discardableResult mutating func adoptShown(_ t: CATransform3D) -> Bool {
    // A uniform scale track also scales the depth, which a flat box does not show.
    var plane = t
    (plane.m33, plane.m43) = (1, 0)
    guard CATransform3DIsAffine(plane) else { return false }
    let placed = zDegrees
    scale = CGPoint(x: hypot(t.m11, t.m12), y: hypot(t.m21, t.m22))
    if scale == .zero { return true }
    angle = (scale.x > 0 ? atan2(t.m12, t.m11) : atan2(-t.m21, t.m22)) * 180 / .pi
    if t.m11 * t.m22 < t.m12 * t.m21 {
      if abs((angle - placed).remainder(dividingBy: 360)) > 90 {
        scale.x = -scale.x
        angle += 180
      } else {
        scale.y = -scale.y
      }
    }
    (axisX, axisY, axisZ) = (0, 0, 1)
    return true
  }
}

private func mix(_ a: CGPoint, _ b: CGPoint, _ t: Double) -> CGPoint {
  CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)
}

struct KeyframeBasis {
  let size: CGSize
  let alpha: CGFloat
  let transform: MotionRestTransform
  var background: (UInt32, UInt32)?
}

extension MotionStopSpec {
  fileprivate func translation(in size: CGSize) -> CGPoint? {
    guard let t = translate else { return nil }
    return CGPoint(
      x: CGFloat(t.0) + CGFloat(t.2) * 0.01 * size.width,
      y: CGFloat(t.1) + CGFloat(t.3) * 0.01 * size.height)
  }

  fileprivate var factors: CGPoint? {
    scale.map { CGPoint(x: CGFloat($0.x), y: CGFloat($0.y)) }
  }
}

struct MotionPose {
  var opacity: Float?
  var translate: (CGPoint, CGFloat)?
  var scale: CGPoint?
  var rotateDeg: CGFloat?
  var background: (UInt32, UInt32)?

  var list = MotionList()
  var hasTransform: Bool { list.active || translate != nil || scale != nil || rotateDeg != nil }
  var isEmpty: Bool { opacity == nil && !hasTransform && background == nil }

  mutating func merge(_ other: MotionPose) {
    if other.list.active { list = other.list }
    if let o = other.opacity { opacity = o }
    if let t = other.translate { translate = t }
    if let s = other.scale { scale = s }
    if let r = other.rotateDeg { rotateDeg = r }
    if let b = other.background { background = b }
  }
}

extension MotionHost: AppleKeyframeTracks {
  static func channelMask(of spec: MotionAnimSpec) -> UInt8 {
    var mask: UInt8 = 0
    for stop in spec.stops {
      if stop.opacity != nil { mask |= MotionWire.propOpacity }
      if stop.translate != nil { mask |= MotionWire.propTranslate }
      if stop.scale != nil { mask |= MotionWire.propScale }
      if stop.rotate != nil { mask |= MotionWire.propRotate }
      if stop.background != nil { mask |= MotionWire.propBackground }
      if mask == MotionWire.propValidMask & ~MotionWire.propScaleY { break }
    }
    return mask
  }

  static func animatedKeyPaths(of spec: MotionAnimSpec) -> Set<String> {
    let mask = channelMask(of: spec)
    var paths = Set<String>()
    if !spec.transforms.isEmpty { paths.insert("transform") }
    if mask & MotionWire.propOpacity != 0 { paths.insert("opacity") }
    if mask & MotionWire.propTranslate != 0 {
      paths.insert("transform.translation.x")
      paths.insert("transform.translation.y")
    }
    if mask & MotionWire.propScale != 0 {
      paths.formUnion(["transform.scale", "transform.scale.x", "transform.scale.y"])
    }
    if mask & MotionWire.propRotate != 0 { paths.insert("transform.rotation.z") }
    if mask & MotionWire.propBackground != 0 { paths.insert("backgroundColor") }
    return paths
  }

  /// One track while both factors agree, otherwise one for each axis. Core Animation
  /// applies either before `transform.rotation.z`, as CSS Transforms 2 orders them.
  /// Tracks act in the order they are added. After a negative factor the next one acts
  /// mirrored, so a factor that crosses zero goes last and takes the other one's sign.
  private static func scaleTracks(_ values: [CGPoint]) -> [(path: String, values: [CGFloat])] {
    let (x, y) = (values.map(\.x), values.map(\.y))
    guard x != y else { return [("transform.scale", x)] }
    let flips = x.contains { $0 < 0 } && x.contains { $0 > 0 }
    let sign: CGFloat = (flips ? y : x).contains { $0 < 0 } ? -1 : 1
    return flips
      ? [("transform.scale.y", y), ("transform.scale.x", x.map { $0 * sign })]
      : [("transform.scale.x", x), ("transform.scale.y", y.map { $0 * sign })]
  }

  // UIKit can defer an animation added below a detached navigation page.
  // In that state neither animation(forKey:) nor removal sees it. Replace
  // the queued track before it can replay on the next occupant of the layer.
  func removeKeyframe(_ key: String, view: UIView?, paintLayer: KeyframePaint) {
    func cancel(_ layer: CALayer) {
      if view?.window == nil, layer.animation(forKey: key) == nil,
        let (_, path) = Self.parseKeyframeKey(key)
      {
        let reset = CABasicAnimation(keyPath: path == "delay" ? "zPosition" : String(path))
        reset.duration = 0.0001
        layer.add(reset, forKey: key)
      } else {
        layer.removeAnimation(forKey: key)
      }
    }
    if let view { cancel(view.layer) }
    cancelKeyframePaint(paintLayer, key, cancel)
  }

  // Removing a replacement before the transaction commits lets the deferred
  // animation replay. Only replacements use a basic animation in this namespace.
  func clearPaintAnimations(_ layer: CALayer?) {
    guard let layer, let keys = layer.animationKeys(), !keys.isEmpty else { return }
    var hasReplacement = false
    for key in keys {
      if key.hasPrefix("exact.keyframe."), layer.animation(forKey: key) is CABasicAnimation {
        hasReplacement = true
        break
      }
    }
    if !hasReplacement {
      layer.removeAllAnimations()
    } else {
      for key in keys
      where !key.hasPrefix("exact.keyframe.") || !(layer.animation(forKey: key) is CABasicAnimation)
      {
        layer.removeAnimation(forKey: key)
      }
    }
  }

  static func parseKeyframeKey(_ key: String) -> (Int, Substring)? {
    let prefix = "exact.keyframe."
    guard key.hasPrefix(prefix) else { return nil }
    let rest = key.dropFirst(prefix.count)
    guard let dot = rest.firstIndex(of: "."), let idx = Int(rest[..<dot]) else { return nil }
    return (idx, rest[rest.index(after: dot)...])
  }

  static func pruneGhostKeys(_ ghost: CALayer, before index: Int, keyPaths: Set<String>) {
    guard !keyPaths.isEmpty, let keys = ghost.animationKeys() else { return }
    for key in keys {
      if let (j, keyPath) = parseKeyframeKey(key), j < index, keyPaths.contains(String(keyPath)) {
        ghost.removeAnimation(forKey: key)
      }
    }
  }

  func restoreReleasedChannels(
    from oldPose: MotionPose, to newPose: MotionPose, for id: UInt32, view: UIView?,
    paintLayer: CALayer?, on session: SessionView
  ) {
    if oldPose.opacity != nil && newPose.opacity == nil {
      let restAlpha = restingAlpha(for: id, on: session)
      view?.alpha = restAlpha
      independentLayer(paintLayer, beside: view)?.opacity = Float(restAlpha)
      keyframeShadows(session, id).forEach { $0.opacity = Float(restAlpha) }
    }
    if oldPose.hasTransform && !newPose.hasTransform {
      let base = baseTransform(for: id, on: session)
      view?.layer.transform = base
      independentLayer(paintLayer, beside: view)?.transform = base
      syncBoxShadowTransformHook(session, id, base)
    }
    if oldPose.background != nil && newPose.background == nil,
      let bgLayer = paintLayer ?? view?.layer
    {
      bgLayer.backgroundColor = restingBackgroundColor(for: id, view: view, on: session)
    }
  }

  func applyPose(
    _ pose: MotionPose, replacing old: MotionPose, for id: UInt32,
    view: UIView?, paintLayer: CALayer?, restTransform: MotionRestTransform,
    isDark: Bool, on session: SessionView
  ) {
    restoreReleasedChannels(
      from: old, to: pose, for: id, view: view, paintLayer: paintLayer, on: session)
    if let op = pose.opacity {
      let clamped = min(max(CGFloat(op), 0), 1)
      view?.alpha = clamped
      independentLayer(paintLayer, beside: view)?.opacity = Float(clamped)
      keyframeShadows(session, id).forEach { $0.opacity = Float(clamped) }
    }
    if pose.hasTransform {
      let t = makeTransform(for: pose, restTransform: restTransform)
      view?.layer.transform = t
      independentLayer(paintLayer, beside: view)?.transform = t
      syncBoxShadowTransformHook(session, id, t)
    }
    if let bg = pose.background, let bgLayer = paintLayer ?? view?.layer {
      bgLayer.backgroundColor = packedCGColor(isDark ? bg.1 : bg.0)
    }
  }

  func applyPoseTransform(_ pose: MotionPose, for id: UInt32, on session: SessionView) {
    let view = session.views[id]
    let paintLayer = paintLayerFor(id, on: session)
    let size = targetBoundsSize(for: id, view: view, on: session)
    let t = makeTransform(
      for: pose, restTransform: restingTransform(for: id, size: size, on: session))
    withoutMotionActions {
      view?.layer.transform = t
      independentLayer(paintLayer, beside: view)?.transform = t
      syncBoxShadowTransformHook(session, id, t)
    }
  }

  // Siblings added after touch-up share the control's animation clock.
  func inheritPressRelease(from source: CALayer, to paint: CALayer?, shadows: [CALayer]) {
    func copy(_ key: String, to layer: CALayer) {
      if let curve = source.animation(forKey: key), layer.animation(forKey: key) == nil {
        layer.add(curve, forKey: key)
      }
    }
    if let paint {
      copy("exact.press.transform", to: paint)
      copy("exact.press.opacity", to: paint)
    }
    for shadow in shadows { copy("exact.press.transform", to: shadow) }
  }

  // The box presenter may already have written the new model transform. The
  // release curve still masks it until the curve reaches its old destination.
  func cancelStalePressTransform(
    _ id: UInt32, layer: CALayer, target: CATransform3D, on session: SessionView
  ) {
    let key = "exact.press.transform"
    guard let animation = layer.animation(forKey: key) as? CABasicAnimation,
      let end = animation.toValue as? NSValue,
      !CATransform3DEqualToTransform(end.caTransform3DValue, target)
    else { return }
    layer.removeAnimation(forKey: key)
    paintLayerFor(id, on: session)?.removeAnimation(forKey: key)
    clearShadowPress(id, on: session)
  }

  func cancelStalePressOpacity(
    _ id: UInt32, layer: CALayer, target: Float, on session: SessionView
  ) {
    let key = "exact.press.opacity"
    guard let animation = layer.animation(forKey: key) as? CABasicAnimation,
      let end = animation.toValue as? NSNumber, end.floatValue != target
    else { return }
    layer.removeAnimation(forKey: key)
    paintLayerFor(id, on: session)?.removeAnimation(forKey: key)
  }

  func removePressAnimations(from layer: CALayer) {
    layer.removeAnimation(forKey: "exact.press.opacity")
    layer.removeAnimation(forKey: "exact.press.transform")
    layer.removeAnimation(forKey: "exact.press.backgroundColor")
  }

  func pressedAlpha(_ rest: CGFloat, _ row: ExactScenePressFeedback?) -> CGFloat {
    guard let row, row.flags & MotionPressFlag.hasOpacity != 0 else { return rest }
    let factor: CGFloat = row.flags & MotionPressFlag.opacityAbsolute != 0 ? 1 : rest
    return min(max(CGFloat(row.opacity) * factor, 0), 1)
  }

  func makeTransform(
    for pose: MotionPose, restTransform: MotionRestTransform, press: ExactScenePressFeedback? = nil
  ) -> CATransform3D {
    let tr = pose.translate ?? (restTransform.offset, restTransform.depth)
    var t = CATransform3DMakeTranslation(tr.0.x, tr.0.y, tr.1)
    if let deg = pose.rotateDeg {
      t = CATransform3DRotate(t, deg * .pi / 180.0, 0, 0, 1)
    } else if restTransform.angle != 0 {
      t = CATransform3DRotate(
        t, restTransform.angle * .pi / 180, restTransform.axisX, restTransform.axisY,
        restTransform.axisZ)
    }
    var scale = pose.scale ?? restTransform.scale
    if let press, press.flags & MotionPressFlag.hasScale != 0 {
      let held = CGFloat(press.scale)
      // A child's pressed scale replaces its own.
      let named = press.flags >> MotionPressFlag.upShift != 0
      scale = named ? CGPoint(x: held, y: held) : CGPoint(x: scale.x * held, y: scale.y * held)
    }
    return restTransform.list.applying(
      to: CATransform3DScale(t, scale.x, scale.y, 1), replacing: pose.list)
  }

  func sampleSpec(
    _ spec: MotionAnimSpec, atProgress p: Double, before: Bool = false, basis: KeyframeBasis
  ) -> MotionPose {
    var pose = MotionPose()
    let mask = Self.channelMask(of: spec)
    guard mask != 0 || !spec.transforms.isEmpty else { return pose }
    pose.list = listValue(spec, p, before: before)
    if mask & MotionWire.propOpacity != 0,
      let op = sampleTrack(
        spec: spec, progress: p, before: before, resting: Float(basis.alpha),
        extract: { $0.opacity },
        lerp: { a, b, t in Float(Double(a) + (Double(b) - Double(a)) * t) })
    {
      pose.opacity = min(max(op, 0), 1)
    }
    if mask & MotionWire.propTranslate != 0,
      let pt = sampleTrack(
        spec: spec, progress: p, before: before, resting: basis.transform.offset,
        extract: { $0.translation(in: basis.size) }, lerp: mix)
    {
      pose.translate = (pt, basis.transform.depth)
    }
    if mask & MotionWire.propScale != 0,
      let sc = sampleTrack(
        spec: spec, progress: p, before: before, resting: basis.transform.scale,
        extract: \.factors, lerp: mix)
    {
      pose.scale = sc
    }
    if mask & MotionWire.propRotate != 0,
      let deg = sampleTrack(
        spec: spec, progress: p, before: before, resting: basis.transform.zDegrees,
        extract: { $0.rotate.map(CGFloat.init) }, lerp: { a, b, t in a + (b - a) * CGFloat(t) })
    {
      pose.rotateDeg = deg
    }
    if mask & MotionWire.propBackground != 0,
      let bg = sampleTrack(
        spec: spec, progress: p, before: before, resting: basis.background ?? (0, 0),
        extract: { $0.background },
        lerp: { a, b, t in (Self.lerpPackedRGBA(a.0, b.0, t), Self.lerpPackedRGBA(a.1, b.1, t)) })
    {
      pose.background = bg
    }
    return pose
  }

  func makeExitDelayDelegate(
    _ spec: MotionAnimSpec, index idx: Int, ghost: CALayer, basis: KeyframeBasis,
    restingTransform: CATransform3D, restingBg: CGColor?, isDark: Bool
  ) -> CAAnimationDelegate? {
    guard !spec.stops.isEmpty, !spec.paused, spec.activeDuration == 0, spec.delayMs > 0 else {
      return nil
    }
    if spec.fillsAfter {
      let afterPose = sampleSpec(
        spec, atProgress: Self.finalDirectedProgress(spec), before: spec.finalBefore, basis: basis)
      guard !afterPose.isEmpty else { return nil }
      return MotionExitDelayDelegate(
        ghost: ghost, specIndex: idx,
        opacity: afterPose.opacity.map { Float(min(max(CGFloat($0), 0), 1)) },
        transform: afterPose.hasTransform
          ? makeTransform(for: afterPose, restTransform: basis.transform) : nil,
        hasBackground: afterPose.background != nil,
        background: afterPose.background.map { packedCGColor(isDark ? $0.1 : $0.0) },
        overriddenPaths: Self.animatedKeyPaths(of: spec))
    }
    if spec.fillMode == 2 {
      let beforePose = sampleSpec(
        spec, atProgress: spec.initialProgress, before: spec.initialProgress == 0, basis: basis)
      guard !beforePose.isEmpty else { return nil }
      return MotionExitDelayDelegate(
        ghost: ghost, specIndex: idx,
        opacity: beforePose.opacity != nil ? Float(basis.alpha) : nil,
        transform: beforePose.hasTransform ? restingTransform : nil,
        hasBackground: beforePose.background != nil, background: restingBg, overriddenPaths: [])
    }
    return nil
  }

  func attachSingleKeyframeSpec(
    _ spec: MotionAnimSpec, index idx: Int, initialLocalTime: Double, nodeId: UInt32,
    runToken: UInt64, layers: [CALayer], bgLayer: CALayer, basis: KeyframeBasis,
    restingBg: CGColor?, isDark: Bool, isExit: Bool,
    watchDelay: Bool = false, watchClock: Bool = false,
    observe: (CAAnimation, Bool) -> Void = { _, _ in },
    exitDelayDelegate: CAAnimationDelegate? = nil
  ) -> AttachSpecOutcome {
    if spec.stops.isEmpty { return .none }
    if spec.paused { return .paused }

    let effectiveDelay = Double(spec.delayMs) / 1000 - initialLocalTime
    let totalActive = spec.activeDuration
    if totalActive == 0 {
      if effectiveDelay <= 0.0 {
        return .completedImmediately
      }
      guard isExit || watchDelay || spec.fillsBefore || spec.fillsAfter, let target = layers.first
      else {
        return .none
      }
      var delayedKeys: [String] = []
      if spec.fillsBefore {
        // Delay holds use transparent black for a missing background stop.
        var hold = basis
        hold.background = nil
        let beforePose = sampleSpec(
          spec, atProgress: spec.initialProgress, before: spec.initialProgress == 0, basis: hold)
        let keepHold = (spec.fillMode == 3)
        func addHold(_ keyPath: String, value: Any, to targets: [CALayer] = layers) {
          let holdKey = "exact.keyframe.\(idx).\(keyPath)"
          for layer in targets {
            let hold = CAKeyframeAnimation(keyPath: keyPath)
            hold.keyTimes = [0, 1]
            hold.values = [value, value]
            hold.duration = effectiveDelay
            hold.fillMode = keepHold ? .forwards : .removed
            hold.isRemovedOnCompletion = !keepHold
            layer.add(hold, forKey: holdKey)
          }
          if !targets.isEmpty { delayedKeys.append(holdKey) }
        }
        if let op = beforePose.opacity { addHold("opacity", value: op) }
        if beforePose.list.active {
          let matrix = makeTransform(for: beforePose, restTransform: basis.transform)
          addHold("transform", value: NSValue(caTransform3D: matrix))
        } else {
          if let (pt, _) = beforePose.translate {
            addHold("transform.translation.x", value: pt.x)
            addHold("transform.translation.y", value: pt.y)
          }
          if let rot = beforePose.rotateDeg {
            addHold("transform.rotation.z", value: CGFloat(rot) * .pi / 180.0)
          }
          for (path, values) in beforePose.scale.map({ Self.scaleTracks([$0]) }) ?? [] {
            addHold(path, value: values[0])
          }
        }
        if let bgPair = beforePose.background {
          addHold(
            "backgroundColor", value: packedCGColor(isDark ? bgPair.1 : bgPair.0), to: [bgLayer])
        } else if spec.stops.contains(where: { $0.background != nil }) {
          addHold("backgroundColor", value: restingBg ?? UIColor.clear.cgColor, to: [bgLayer])
        }
      }
      let anim = CAKeyframeAnimation(keyPath: "zPosition")
      anim.keyTimes = [0, 1]
      anim.values = [target.zPosition, target.zPosition]
      anim.duration = 0.0001
      anim.beginTime = target.convertTime(CACurrentMediaTime(), from: nil) + effectiveDelay
      anim.isRemovedOnCompletion = true
      if !isExit {
        anim.delegate = MotionCompletionDelegate(
          host: self, nodeId: nodeId, specIndex: idx, runToken: runToken)
      } else if let exitDelayDelegate {
        anim.delegate = exitDelayDelegate
      }
      let key = "exact.keyframe.\(idx).delay"
      observe(anim, true)
      target.add(anim, forKey: key)
      delayedKeys.append(key)
      return .delayedZeroActive(delayedKeys)
    }

    if !spec.infinite && effectiveDelay <= -totalActive {
      return .completedImmediately
    }

    let mask = Self.channelMask(of: spec)
    guard mask != 0 || !spec.transforms.isEmpty else { return .none }
    let rev = spec.direction == 1 || spec.direction == 3
    let delayed = effectiveDelay > 0
    var addedKeys: [String] = []
    let mediaNow = effectiveDelay != 0 ? CACurrentMediaTime() : 0
    let now0 =
      (effectiveDelay != 0 && !layers.isEmpty) ? layers[0].convertTime(mediaNow, from: nil) : nil
    let now1 =
      (effectiveDelay != 0 && layers.count > 1) ? layers[1].convertTime(mediaNow, from: nil) : nil
    func attach(
      _ path: String, times: [NSNumber], values: [Any], timings: [CAMediaTimingFunction],
      to targets: [CALayer] = layers, cachedNows: Bool = true
    ) {
      let key = "exact.keyframe.\(idx).\(path)"
      for (li, target) in targets.enumerated() {
        let now = cachedNows ? (li == 0 ? now0 : siblingTime(li, now1)) : nil
        let (anim, commit) = makeAppleKeyframe(
          spec, path, times, values, timings, target, effectiveDelay, isExit, now: now)
        if commit && li == 0 && !watchClock {
          anim.delegate = MotionCompletionDelegate(
            host: self, nodeId: nodeId, specIndex: idx, runToken: runToken)
        }
        if !spec.infinite && li == 0 && !watchClock { observe(anim, addedKeys.isEmpty) }
        target.add(anim, forKey: key)
      }
      if !targets.isEmpty { addedKeys.append(key) }
    }

    if let tr = listTrack(
      spec, delayed: delayed,
      { makeTransform(for: MotionPose(list: $0), restTransform: basis.transform) })
    {
      attach("transform", times: tr.times, values: tr.values, timings: tr.timings)
    }
    if mask & MotionWire.propOpacity != 0,
      let tr = buildTrack(
        spec: spec, reverse: rev, delayed: delayed, resting: Float(basis.alpha), extract: \.opacity)
    {
      attach("opacity", times: tr.times, values: tr.values, timings: tr.timings)
    }
    if mask & MotionWire.propTranslate != 0,
      let tr = buildTrack(
        spec: spec, reverse: rev, delayed: delayed, resting: basis.transform.offset,
        extract: { $0.translation(in: basis.size) }, lerp: mix)
    {
      let animX = tr.values.contains { $0.x != basis.transform.offset.x }
      let animY = tr.values.contains { $0.y != basis.transform.offset.y } || !animX
      if animX {
        attach(
          "transform.translation.x", times: tr.times, values: tr.values.map(\.x),
          timings: tr.timings)
      }
      if animY {
        attach(
          "transform.translation.y", times: tr.times, values: tr.values.map(\.y),
          timings: tr.timings)
      }
    }
    if mask & MotionWire.propRotate != 0,
      let tr = buildTrack(
        spec: spec, reverse: rev, delayed: delayed, resting: basis.transform.zDegrees * .pi / 180,
        extract: { $0.rotate.map { CGFloat($0) * .pi / 180 } })
    {
      attach("transform.rotation.z", times: tr.times, values: tr.values, timings: tr.timings)
    }
    if mask & MotionWire.propScale != 0,
      let tr = buildTrack(
        spec: spec, reverse: rev, delayed: delayed, resting: basis.transform.scale,
        extract: \.factors, lerp: mix)
    {
      for (path, values) in Self.scaleTracks(tr.values) {
        attach(path, times: tr.times, values: values, timings: tr.timings)
      }
    }
    if mask & MotionWire.propBackground != 0,
      let tr = buildTrack(
        spec: spec, reverse: rev, delayed: delayed,
        resting: (isDark ? basis.background?.1 : basis.background?.0) ?? 0,
        extract: { $0.background.map { isDark ? $0.1 : $0.0 } }, lerp: Self.lerpPackedRGBA)
    {
      let tr = Self.colorFrames(tr)
      attach(
        "backgroundColor", times: tr.times, values: tr.values.map(packedCGColor),
        timings: tr.timings,
        to: [bgLayer], cachedNows: layers.first === bgLayer)
    }

    guard !addedKeys.isEmpty else { return .none }
    if watchClock {
      // A later held pose can remove every painted property before this entry ends.
      let target = layers.first ?? bgLayer
      let clock = CAAnimationGroup()
      clock.duration = effectiveDelay + totalActive
      if spec.fillsAfter {
        clock.delegate = MotionCompletionDelegate(
          host: self, nodeId: nodeId, specIndex: idx, runToken: runToken)
      }
      observe(clock, true)
      let key = "exact.keyframe.\(idx).clock"
      target.add(clock, forKey: key)
      addedKeys.append(key)
    }
    return .running(addedKeys)
  }

  // MARK: - Helpers

  static func exitScale(_ size: CGSize, in window: CGSize, displayScale: CGFloat) -> CGFloat {
    let edge: CGFloat = 2048
    let longest = max(size.width, size.height)
    guard longest * displayScale > edge else { return displayScale }

    // A phone can fit the square bitmap budget even with a longer edge.
    // Preserve native pixels for visible-size exits within that budget.
    let pixels = ceil(size.width * displayScale) * ceil(size.height * displayScale)
    if size.width <= window.width, size.height <= window.height,
      longest * displayScale <= 2 * edge, pixels <= edge * edge
    {
      return displayScale
    }
    return edge / longest
  }

  func displayScale(for view: UIView?, on session: SessionView) -> CGFloat {
    let scale =
      view?.window?.windowScene?.screen.scale
      ?? session.window?.windowScene?.screen.scale
      ?? view?.traitCollection.displayScale
      ?? session.traitCollection.displayScale
    return scale > 0 ? scale : 1.0
  }

  func paintLayerFor(_ id: UInt32, on session: SessionView) -> CALayer? {
    #if APPEARANCE
      return session.layers[id]
    #else
      return nil
    #endif
  }

  func restingAlpha(for id: UInt32, on session: SessionView) -> CGFloat {
    guard let effect: ExactSceneEffect = session.snapshot?.row(id, .effect) else { return 1.0 }
    return min(max(CGFloat(effect.opacity), 0), 1)
  }

  func targetBoundsSize(for id: UInt32, view: UIView?, on session: SessionView) -> CGSize {
    if let view, view.bounds.size != .zero {
      return view.bounds.size
    }
    if let n = session.snapshot?.node(id) {
      return CGSize(width: CGFloat(n.width), height: CGFloat(n.height))
    }
    return .zero
  }

  // A spring sample is a presentation value. Only a change to its authored
  // target can supersede a completed keyframe on the same channel.
  func authoredTransform(
    for id: UInt32, size: CGSize, on session: SessionView
  ) -> MotionRestTransform {
    if let gesture = gestureMotionTarget(session, id) { return gesture }
    guard var box = boxTransform(for: id, size: size, on: session) else {
      return MotionRestTransform()
    }
    // A gesture encodes a planar rotation as signed degrees around positive z.
    if box.axisX == 0 && box.axisY == 0 {
      box.angle = box.zDegrees
      box.axisZ = 1
    }
    return box
  }

  func restingTransform(
    for id: UInt32, size: CGSize, on session: SessionView
  ) -> MotionRestTransform {
    gestureMotionPose(session, id)?.transform
      ?? boxTransform(for: id, size: size, on: session) ?? MotionRestTransform()
  }

  private func boxTransform(
    for id: UInt32, size: CGSize, on session: SessionView
  ) -> MotionRestTransform? {
    guard let tr: ExactSceneTransform = session.snapshot?.row(id, .transform) else { return nil }
    let dx = CGFloat(tr.tx) + CGFloat(tr.tx_pct) * 0.01 * size.width
    let dy = CGFloat(tr.ty) + CGFloat(tr.ty_pct) * 0.01 * size.height
    return MotionRestTransform(
      offset: CGPoint(x: dx, y: dy), depth: CGFloat(tr.tz),
      scale: CGPoint(x: CGFloat(tr.scale), y: CGFloat(tr.scale_y)), angle: CGFloat(tr.angle),
      axisX: CGFloat(tr.axis_x), axisY: CGFloat(tr.axis_y), list: MotionList(tr),
      axisZ: CGFloat(tr.axis_z))
  }

  func baseTransform(for id: UInt32, on session: SessionView) -> CATransform3D {
    let size = targetBoundsSize(for: id, view: session.views[id], on: session)
    let rest = restingTransform(for: id, size: size, on: session)
    return makeTransform(for: MotionPose(), restTransform: rest)
  }

  func isDarkScheme(for view: UIView?, on session: SessionView) -> Bool {
    var cur = view
    while let v = cur, v !== session {
      if v.overrideUserInterfaceStyle != .unspecified {
        return v.overrideUserInterfaceStyle == .dark
      }
      cur = v.superview
    }
    if session.overrideUserInterfaceStyle != .unspecified {
      return session.overrideUserInterfaceStyle == .dark
    }
    return session.traitCollection.userInterfaceStyle == .dark
  }

  private func packedColor(_ n: UInt32) -> UIColor {
    UIColor(
      red: CGFloat((n >> 24) & 255) / 255, green: CGFloat((n >> 16) & 255) / 255,
      blue: CGFloat((n >> 8) & 255) / 255, alpha: CGFloat(n & 255) / 255)
  }

  func packedCGColor(_ n: UInt32) -> CGColor { packedColor(n).cgColor }

  func resolvePackedColor(
    _ light: UInt32, _ dark: UInt32, for view: UIView?, on session: SessionView
  ) -> UIColor {
    packedColor(isDarkScheme(for: view, on: session) ? dark : light)
  }

  /// The pair in the scene, which tells an authored change from a change of contrast.
  func authoredBackgroundPair(for id: UInt32, on session: SessionView) -> (UInt32, UInt32)? {
    guard var p: ExactScenePaint = session.snapshot?.row(id, .paint) else { return nil }
    applyPlatformFill(session, session.snapshot, id, &p)
    return (p.background_light, p.background_dark)
  }

  func restingBackgroundPair(for id: UInt32, on session: SessionView) -> (UInt32, UInt32)? {
    guard var p: ExactScenePaint = session.snapshot?.row(id, .paint) else { return nil }
    resolveSystemBackground(session, &p)
    applyPlatformFill(session, session.snapshot, id, &p)
    return (p.background_light, p.background_dark)
  }

  func restingBackgroundColor(
    for id: UInt32, view: UIView?, on session: SessionView
  ) -> CGColor? {
    restingBackgroundPair(for: id, on: session).map {
      resolvePackedColor($0.0, $0.1, for: view, on: session).cgColor
    }
  }
}

@_transparent func independentLayer(_ paint: CALayer?, beside _: (some UIView)?) -> CALayer? {
  paint
}

private func resolveSystemBackground(_: some UIView, _: inout ExactScenePaint) {}

@MainActor func refreshScopedPress(_ session: SessionView, _ id: UInt32) {
  MotionHost.attached(to: session)?.refreshPressColor(id, on: session)
}

// A resize or wake can run posted input before its main-queue callback. The
// publisher's queue length excludes exactly the prefix that a take can show.
private func pendingTapInputs(_: some UIView, _: UnsafeMutableRawPointer) -> Int? { nil }

@MainActor func tapPosted(_ session: SessionView) {
  MotionHost.attached(to: session)?.postedInputs += 1
}

@MainActor func tapRan(_ session: SessionView) -> Bool {
  guard let motion = MotionHost.attached(to: session) else { return false }
  motion.ranInputs += 1
  return motion.pendingTaps.values.contains { tap in
    guard let input = tap.input else { return false }
    return input <= motion.ranInputs
  }
}

@MainActor func tapPosition(_ session: SessionView) -> Int {
  MotionHost.attached(to: session)?.postedInputs ?? 0
}

@MainActor func tapFrame(_ session: SessionView, _ raw: UnsafeMutableRawPointer) -> Int {
  guard let motion = MotionHost.attached(to: session), !motion.pendingTaps.isEmpty else { return 0 }
  guard let pending = pendingTapInputs(session, raw) else { return motion.ranInputs }
  return motion.postedInputs - pending
}

@MainActor func tapApplied(_ session: SessionView, _ through: Int) {
  guard through > 0, let motion = MotionHost.attached(to: session),
    through > motion.appliedInputs
  else { return }
  motion.appliedInputs = through
  for (id, tap) in motion.pendingTaps {
    if let input = tap.input, input <= through { motion.resumeFill(id, session) }
  }
}

extension MotionHost {
  final class Tap {
    var input: Int?
  }

  func resumeFill(_ id: UInt32, _ session: SessionView) {
    pendingTaps[id] = nil
    setFillPaused(false, id, session)
  }

  // Either UIControl target can run first. Pause an existing release here,
  // or let applyPressVisual install it paused when touch-up follows dispatch.
  func setFillPaused(_ paused: Bool, _ id: UInt32, _ session: SessionView) {
    let key = "exact.press.backgroundColor"
    guard pressStates[id]?.phase == .tapped,
      let layer = paintLayerFor(id, on: session) ?? session.views[id]?.layer,
      let curve = layer.animation(forKey: key)?.copy() as? CABasicAnimation,
      (curve.speed == 0) != paused
    else { return }
    if let end = curve.toValue,
      !CFEqual(end as CFTypeRef, layer.backgroundColor ?? UIColor.clear.cgColor)
    {
      return layer.removeAnimation(forKey: key)
    }
    curve.speed = paused ? 0 : 1
    if !paused && curve.beginTime <= layer.convertTime(CACurrentMediaTime(), from: nil) {
      curve.beginTime = 0
    }
    layer.add(curve, forKey: key)
  }
}

@MainActor func holdTap(_ session: SessionView, _ control: UIControl) -> ((Int) -> Void)? {
  guard let motion = MotionHost.attached(to: session), !motion.isReduceMotionEnabled else {
    return nil
  }
  var tap: MotionHost.Tap?
  for (id, state) in motion.pressStates
  where state.control === control && state.phase != .idle
    && state.row.flags & MotionPressFlag.hasBg != 0
  {
    if tap == nil { tap = MotionHost.Tap() }
    motion.pendingTaps[id] = tap
    motion.setFillPaused(true, id, session)
  }
  guard let tap else { return nil }
  return { [weak motion, weak session] before in
    guard let motion, let session else { return }
    if motion.postedInputs > before && motion.postedInputs > motion.appliedInputs {
      tap.input = motion.postedInputs
    } else {
      for (id, pending) in motion.pendingTaps where pending === tap {
        motion.resumeFill(id, session)
      }
    }
  }
}
