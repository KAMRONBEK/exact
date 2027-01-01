import ObjectiveC
import UIKit

@MainActor private final class MotionHostAssocKey {
  static let token = MotionHostAssocKey()
}

@inline(__always) private func watchesEntries<T>(_: T) -> Bool { false }

@inline(__always) private func watchMotion(
  _: some UIView, _: UInt32, _: CAAnimation?, _: @autoclosure () -> String, _: Bool, _: Bool
) {}

private let pressDuration: CFTimeInterval = 0.12
private let pressEaseOutTiming = CAMediaTimingFunction(name: .easeOut)

@inline(__always)
private func trackLinkPress(_: some UIControl, _: Bool) {}

@inline(__always)
private func outerShadowLayers<T: UIView>(_: T, _: UInt32) -> [CALayer] { [] }

/// Opt-in native iOS tactile press feedback (`Table::PressFeedback`, `LLP 1061` D1/D7) and
/// Core Animation CSS keyframe / exit animation presenter (`Table::KeyframeAnim`, `LLP 1055` D5,
/// `LLP 1063`). Session-scoped via associated object on `SessionView` (`P12`), `0 B` on apps
/// without press feedback or animations (`P9`).
@MainActor
final class MotionHost: NSObject {
  struct PressState {
    var row: ExactScenePressFeedback
    // A named child points to its control. A shared background owns its row and has no control.
    let owner: UInt32
    weak var control: UIControl?
    enum Phase { case idle, down, tapped }
    var phase: Phase
    var downAt: CFTimeInterval = 0
    var isPressed: Bool {
      get { phase == .down }
      set { phase = newValue ? .down : .idle }
    }
  }

  private struct AnimState {
    let generation: UInt32
    var parentId: Int64
    var runToken: UInt64
    /// Where the tracks were placed on the device's clock, which can be in the future.
    var attachedAt: CFTimeInterval
    /// When this run starts on the session's clock. `lastStart` forgets a start that was cleared.
    let start: UInt32?
    var lastStart: UInt32?
    var lastWire: String
    var enterSpecs: [MotionAnimSpec]
    var exitSpecs: [MotionAnimSpec]
    var keys: [String] = []
    var completedSpecs: Set<Int> = []
    var pendingDelayedSpecs: Set<Int> = []
    // Every spec starts with its run until it resumes from a pause at a time of its own.
    var specStartTimes: [Int: CFTimeInterval] = [:]
    var pausedTimes: [Int: Double] = [:]
    var committedPose = MotionPose()
    var superseded: Set<PoseChannel> = []
    var hasPercentTranslate: Bool
    var hasBackgroundTrack: Bool
    var lastSize: CGSize
    let lastViewLayerId: ObjectIdentifier?
    var lastPaintLayerId: ObjectIdentifier?
    var lastRestingEffect: Float?
    var lastRestingBg: (UInt32, UInt32)?
    var lastRestingTransform: MotionRestTransform
    var isDark: Bool
    var reducedMotion: Bool
  }

  private enum PoseChannel: CaseIterable {
    case opacity
    case translate
    case scale
    case rotate
    case list
    case background
  }

  private(set) weak var session: SessionView?
  var pendingTaps: [UInt32: Tap] = [:]
  var postedInputs = 0
  var ranInputs = 0
  var appliedInputs = 0
  var pressStates: [UInt32: PressState] = [:]
  let timelines = ScrollTimelines()
  private let animationClock = AnimationClock()
  private var animStates: [UInt32: AnimState] = [:]
  let exits = ExitLayers()
  private var nextRunToken: UInt64 = 1
  var reduceMotionOverride: Bool?

  var isReduceMotionEnabled: Bool {
    reduceMotionOverride ?? UIAccessibility.isReduceMotionEnabled
  }

  private static func assocKey() -> UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(MotionHostAssocKey.token).toOpaque())
  }

  static func attached(to view: SessionView) -> MotionHost? {
    objc_getAssociatedObject(view, assocKey()) as? MotionHost
  }

  static func ensure(on view: SessionView) -> MotionHost {
    if let existing = attached(to: view) {
      existing.session = view
      return existing
    }
    let host = MotionHost()
    host.session = view
    host.animationClock.attach(view)
    objc_setAssociatedObject(view, assocKey(), host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return host
  }

  static func detach(from view: SessionView) {
    guard let host = attached(to: view) else { return }
    withoutMotionActions {
      for id in Array(host.pressStates.keys) { host.retirePress(id, departing: false, on: view) }
      for id in Array(host.animStates.keys) { host.retireKeyframes(id, departing: false, on: view) }
      host.exits.clear()
    }
    host.timelines.detach()
    host.animationClock.detach()
    host.pressStates.removeAll()
    host.animStates.removeAll()
    host.session = nil
    objc_setAssociatedObject(view, assocKey(), nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  // MARK: - Sync Lifecycle

  func restoreExitOrder() {
    exits.restoreOrder()
  }

  func syncTouched(_ touched: Set<UInt32>, on session: SessionView) {
    self.session = session
    restoreExitOrder()
    for id in touched {
      syncKeyframes(id, on: session)
      syncPress(id, on: session)
    }
    exits.endMount()
    // A control can get another view while the children that it names stay as they are.
    for (id, state) in pressStates
    where state.owner != id && touched.contains(state.owner) && !touched.contains(id) {
      syncPress(id, on: session)
    }
    SharedPress.refresh(self, on: session, animated: false)
    timelines.sync(self, session)
  }

  func reapplyTransforms(_ revision: SceneRevision, on session: SessionView) {
    self.session = session
    guard !animStates.isEmpty || !pressStates.isEmpty else { return }
    var ids = Set<UInt32>()
    for row in revision.transforms where animStates[row.node] != nil || pressStates[row.node] != nil
    {
      ids.insert(row.node)
    }
    // A gesture can give up a rotated pose without a replacement box row.
    for r in revision.removals
    where r.table == SceneTable.transform.rawValue || r.table == SceneTable.gesture.rawValue {
      let id = UInt32(truncatingIfNeeded: r.key)
      if animStates[id] != nil || pressStates[id] != nil { ids.insert(id) }
    }
    guard !ids.isEmpty else { return }
    for id in ids {
      flushElapsedEnterSpecs(for: id, on: session, reapplyPress: false)
      if var anim = animStates[id] {
        let hadTransform = anim.committedPose.hasTransform
        let size = targetBoundsSize(for: id, view: session.views[id], on: session)
        let rest = authoredTransform(for: id, size: size, on: session)
        if anim.lastRestingTransform != rest,
          anim.enterSpecs.contains(where: { !$0.transforms.isEmpty })
        {
          syncKeyframes(id, on: session)
          continue
        }
        updateRestingTransform(rest, in: &anim)
        animStates[id] = anim
        if anim.committedPose.hasTransform {
          applyPoseTransform(anim.committedPose, for: id, on: session)
        } else if hadTransform {
          let base = baseTransform(for: id, on: session)
          withoutMotionActions {
            session.views[id]?.layer.transform = base
            independentLayer(paintLayerFor(id, on: session), beside: session.views[id])?.transform =
              base
            syncBoxShadowTransformHook(session, id, base)
          }
        }
      }
      guard let press = pressStates[id] else { continue }
      if press.isPressed {
        applyPressVisual(id, row: press.row, pressed: true, animated: false, on: session)
      } else if let layer = session.views[id]?.layer {
        if press.row.flags & MotionPressFlag.hasScale != 0 {
          cancelStalePressTransform(id, layer: layer, target: layer.transform, on: session)
        }
        if press.row.flags & MotionPressFlag.hasOpacity != 0 {
          cancelStalePressOpacity(id, layer: layer, target: layer.opacity, on: session)
        }
      }
    }
  }

  func refreshAppearance(on session: SessionView) {
    self.session = session
    for id in Array(animStates.keys) {
      syncKeyframes(id, on: session)
    }
    timelines.sync(self, session)
    for id in pressStates.keys {
      refreshPressColor(id, on: session)
    }
  }

  private func isDeparting(_ id: UInt32, on session: SessionView) -> Bool {
    #if NAVIGATION || ALERTS
      guard !session.departingLayers.isEmpty else { return false }
      func matches(_ layer: CALayer) -> Bool {
        sequence(first: layer, next: \.superlayer).contains {
          session.departingLayers.contains($0)
        }
      }
      if let view = session.views[id], matches(view.layer) { return true }
      if let paintLayer = paintLayerFor(id, on: session), matches(paintLayer) { return true }
      return false
    #else
      return false
    #endif
  }

  func prepareExit(_ id: UInt32, on session: SessionView) {
    guard let state = animStates[id], !state.exitSpecs.isEmpty else { return }
    guard !isDeparting(id, on: session) else { return }
    if let live = session.snapshot?.node(id), live.generation == state.generation {
      return
    }
    if isReduceMotionEnabled { return }
    captureExit(
      id, on: session, parent: state.parentId, wire: state.lastWire, specs: state.exitSpecs)
  }

  func retire(_ id: UInt32, on session: SessionView) {
    let departing = isDeparting(id, on: session)
    retirePress(id, departing: departing, on: session)
    retireKeyframes(id, departing: departing, on: session)
    if !departing {
      let view = session.views[id]
      let paintLayer = paintLayerFor(id, on: session)
      clearPaintAnimations(paintLayer)
      exits.prune(attachedTo: view?.layer, paintLayer: paintLayer)
    }
  }

  func resetPooledLayer(_ layer: CALayer) {
    clearPaintAnimations(layer)
    exits.prune(attachedTo: nil, paintLayer: layer)
  }

  func resetRecycled(_ id: UInt32, _ view: UIView, on session: SessionView) {
    self.session = session
    timelines.remove(id)
    exits.forget(id)
    retirePress(id, departing: false, on: session)
    if let control = view as? UIControl {
      trackLinkPress(control, false)
      control.removeTarget(self, action: nil, for: .allEvents)
    }
    let paintLayer = paintLayerFor(id, on: session)
    let siblings = keyframePaint(paintLayer, session, id)
    clearPress(id, view.layer, paintLayer, on: session)
    if let state = animStates.removeValue(forKey: id) {
      for key in state.keys {
        removeKeyframe(key, view: view, paintLayer: siblings)
      }
      keyframeShadows(session, id).forEach { $0.opacity = 1 }
    }
    clearPaintAnimations(paintLayer)
    exits.prune(attachedTo: view.layer, paintLayer: paintLayer)
    withoutMotionActions {
      view.layer.transform = CATransform3DIdentity
      view.alpha = 1
      view.layer.opacity = 1
      view.layer.backgroundColor = nil
      if let paintLayer {
        paintLayer.transform = CATransform3DIdentity
        paintLayer.opacity = 1
        paintLayer.backgroundColor = nil
        #if APPEARANCE
          session.paintCache.removeValue(forKey: ObjectIdentifier(paintLayer))
        #endif
      }
      syncBoxShadowTransformHook(session, id, CATransform3DIdentity)
    }
  }

  func clearShadowPress(_ id: UInt32, on session: SessionView) {
    for layer in outerShadowLayers(session, id) {
      layer.removeAnimation(forKey: "exact.press.transform")
    }
  }

  func gestureVisual(
    for id: UInt32, rest: MotionRestTransform, alpha: CGFloat
  ) -> (CATransform3D, CGFloat)? {
    let press = pressStates[id]
    let held = animStates[id]?.committedPose
    guard press != nil || held?.hasTransform == true || held?.opacity != nil else { return nil }
    let row = press?.isPressed == true ? press?.row : nil
    let matrix = makeTransform(for: held ?? MotionPose(), restTransform: rest, press: row)
    let opacity = pressedAlpha(held?.opacity.map { CGFloat($0) } ?? alpha, row)

    // An explicit press animation masks model updates. Let a moving channel take
    // over while a stationary one finishes its press curve.
    if let press, let session, let layer = session.views[id]?.layer {
      if press.row.flags & MotionPressFlag.hasScale != 0,
        !CATransform3DEqualToTransform(layer.transform, matrix)
      {
        cancelStalePressTransform(id, layer: layer, target: matrix, on: session)
      }
      if press.row.flags & MotionPressFlag.hasOpacity != 0, layer.opacity != Float(opacity) {
        cancelStalePressOpacity(id, layer: layer, target: Float(opacity), on: session)
      }
    }
    return (matrix, opacity)
  }

  func refreshPressColor(_ id: UInt32, on session: SessionView) {
    guard let state = pressStates[id] else { return }
    if state.isPressed {
      applyPressVisual(id, row: state.row, pressed: true, animated: false, on: session)
    } else if let layer = paintLayerFor(id, on: session) ?? session.views[id]?.layer {
      let key = "exact.press.backgroundColor"
      guard let curve = layer.animation(forKey: key) as? CABasicAnimation,
        let end = curve.toValue,
        !CFEqual(end as CFTypeRef, layer.backgroundColor ?? UIColor.clear.cgColor)
      else { return }
      pendingTaps[id] = nil
      layer.removeAnimation(forKey: key)
    }
  }

  private func syncPress(_ id: UInt32, on session: SessionView) {
    guard let snapshot = session.snapshot,
      let row: ExactScenePressFeedback = snapshot.row(id, .pressfeedback)
        ?? SharedPress.trackingRow(id, snapshot)
    else {
      retirePress(id, departing: false, on: session)
      return
    }
    let above = { (node: UInt32) in UInt32(exactly: snapshot.parent(node)) }
    var owner = id
    let shared = SharedPress.follows(row)
    if !shared {
      for _ in 0..<(row.flags >> MotionPressFlag.upShift) { owner = above(owner) ?? owner }
    }
    let control = shared ? nil : session.views[owner] as? UIControl
    let previous = pressStates[id]
    let same = previous?.control === control && previous?.owner == owner
    if !same, let control {
      if owner != id { trackLinkPress(control, true) }
      control.addTarget(
        self, action: #selector(handlePressDown), for: [.touchDown, .touchDragEnter])
      control.addTarget(
        self, action: #selector(handlePressUp),
        for: [.touchUpOutside, .touchCancel, .touchDragExit])
      control.addTarget(self, action: #selector(finishTap), for: .touchUpInside)
    }
    let enabled =
      shared || (control?.isEnabled == true && control?.isUserInteractionEnabled == true)
    // Covering a route gates input but keeps its outgoing presentation.
    let releasing = previous?.phase == .tapped && control?.isEnabled == true
    let held = same && previous?.isPressed == true
    let phase = same && (enabled || releasing) ? previous?.phase ?? .idle : .idle
    pressStates[id] = PressState(
      row: row, owner: owner, control: control, phase: phase, downAt: previous?.downAt ?? 0)
    if phase == .idle && !pendingTaps.isEmpty { pendingTaps[id] = nil }
    if let previous, previous.phase != .down {
      if !same || control?.isEnabled == false || previous.row.bg_light != row.bg_light
        || previous.row.bg_dark != row.bg_dark
        || (previous.row.flags ^ row.flags) & MotionPressFlag.hasBg != 0
      {
        pendingTaps[id] = nil
        (paintLayerFor(id, on: session) ?? session.views[id]?.layer)?
          .removeAnimation(forKey: "exact.press.backgroundColor")
      } else {
        refreshPressColor(id, on: session)
      }
    }
    if !same { unhook(previous?.control) }
    // A child keeps its view, and so its pressed look, when its control gets another.
    let kept = owner != id && previous?.isPressed == true
    if held || kept, var released = previous?.row {
      if held && enabled {
        released.flags &=
          ~row.flags
          & (MotionPressFlag.hasOpacity | MotionPressFlag.hasScale | MotionPressFlag.hasBg)
      }
      if released.flags != 0 {
        applyPressVisual(id, row: released, pressed: false, animated: false, on: session)
      }
      if held && enabled {
        applyPressVisual(id, row: row, pressed: true, animated: false, on: session)
      }
    } else if enabled, let view = session.views[id],
      view.layer.animation(forKey: "exact.press.transform") != nil
        || view.layer.animation(forKey: "exact.press.opacity") != nil
    {
      inheritPressRelease(
        from: view.layer, to: independentLayer(paintLayerFor(id, on: session), beside: view),
        shadows: outerShadowLayers(session, id)
      )
    }
  }

  /// Stop listening to a control that no row shows any more.
  private func unhook(_ control: UIControl?) {
    guard let control else { return }
    var tracksSelf = false
    for (id, state) in pressStates where state.control === control {
      if state.owner != id { return }
      tracksSelf = true
    }
    trackLinkPress(control, false)
    if !tracksSelf { control.removeTarget(self, action: nil, for: .allEvents) }
  }

  @objc private func handlePressDown(_ control: UIControl) {
    if control.isEnabled && control.isUserInteractionEnabled { setPressPhase(control, .down) }
  }

  @objc private func finishTap(_ control: UIControl) {
    setPressPhase(control, .tapped)
  }

  @objc private func handlePressUp(_ control: UIControl) {
    setPressPhase(control, .idle)
  }

  func setPressPhase(_ control: UIControl, _ phase: PressState.Phase) {
    let pressed = phase == .down
    let now = CACurrentMediaTime()
    let owner = UInt32(truncatingIfNeeded: control.tag)
    guard let session else { return }
    for (id, state) in pressStates
    where state.owner == owner && state.control === control && state.phase != phase {
      // A forwarded tap without a press must not claim a cancelled release.
      if phase == .tapped && !state.isPressed { continue }
      if phase == .idle && pendingTaps[id] != nil { resumeFill(id, session) }
      pressStates[id]?.phase = phase
      if phase != .tapped { pendingTaps[id] = nil }
      if pressed { pressStates[id]?.downAt = now }
      guard state.isPressed != pressed else { continue }
      // A scroll view can forward both events before Core Animation commits the down state.
      let frame = 1.0 / 60
      let quick = phase == .tapped && now - state.downAt < frame
      applyPressVisual(
        id, row: state.row, pressed: pressed, animated: true, on: session,
        releaseAt: quick ? now + frame : nil)
    }
    SharedPress.refresh(self, on: session, animated: true)
  }

  /// Sleep moves the session's clock against the device's, so nothing keeps this result.
  private func begin(_ state: AnimState, at now: CFTimeInterval) -> CFTimeInterval {
    state.start.map { animationClock.start($0, at: now) } ?? state.attachedAt
  }

  /// Places the animations with a start again if the device slept.
  func followClock() {
    guard let session else { return }
    for (id, state) in animStates where state.start != nil { syncKeyframes(id, on: session) }
  }

  private func flushElapsedEnterSpecs(
    for id: UInt32, on session: SessionView, reapplyPress: Bool = true
  ) {
    guard let state = animStates[id], !state.keys.isEmpty else { return }
    let now = CACurrentMediaTime()
    for (idx, spec) in state.enterSpecs.enumerated() {
      guard !spec.paused, !state.completedSpecs.contains(idx) else { continue }
      let active = spec.activeDuration
      guard active.isFinite else { continue }
      let endSec = max(Double(spec.delayMs) / 1000 + active, 0)
      let start = state.specStartTimes[idx] ?? begin(state, at: now)
      if now >= start + endSec {
        handleEnterSpecCompleted(
          nodeId: id, specIndex: idx, runToken: state.runToken, reapplyPress: reapplyPress
        )
      }
    }
  }

  func applyPressVisual(
    _ id: UInt32,
    row: ExactScenePressFeedback,
    pressed: Bool,
    animated: Bool,
    on session: SessionView, releaseAt: CFTimeInterval? = nil
  ) {
    guard row.flags != 0, let view = session.views[id] else { return }
    flushElapsedEnterSpecs(for: id, on: session, reapplyPress: false)
    hoverPress(session, view, pressed ? row.flags : 0)
    let paintLayer = paintLayerFor(id, on: session)
    let independent = independentLayer(paintLayer, beside: view)
    let animate = animated && !isReduceMotionEnabled
    func source(_ layer: CALayer) -> CALayer {
      releaseAt == nil ? layer.presentation() ?? layer : layer
    }
    func update(_ layer: CALayer, _ path: String, _ key: String, from: Any, to: Any) {
      guard animate else { return layer.removeAnimation(forKey: key) }
      let curve = CABasicAnimation(keyPath: path)
      curve.fromValue = from
      curve.toValue = to
      curve.duration = pressDuration
      curve.timingFunction = pressEaseOutTiming
      if let releaseAt {
        curve.beginTime = layer.convertTime(releaseAt, from: nil)
        curve.fillMode = .backwards
      }
      if path == "backgroundColor", !pressed, pendingTaps[id] != nil {
        curve.speed = 0
      }
      layer.add(curve, forKey: key)
    }
    let committed = animStates[id]?.committedPose
    let gesture =
      row.flags & MotionPressFlag.hasOpacity != 0 && committed?.opacity == nil
      ? gestureMotionPose(session, id) : nil

    withoutMotionActions {
      if row.flags & MotionPressFlag.hasOpacity != 0 {
        let restAlpha =
          committed?.opacity.map { CGFloat($0) }
          ?? gesture?.alpha ?? restingAlpha(for: id, on: session)
        let targetAlpha = pressedAlpha(restAlpha, pressed ? row : nil)
        @MainActor func dim(_ layer: CALayer) {
          let old = source(layer).opacity
          if layer === view.layer {
            view.alpha = targetAlpha
          } else {
            layer.opacity = Float(targetAlpha)
          }
          update(layer, "opacity", "exact.press.opacity", from: old, to: Float(targetAlpha))
        }
        dim(view.layer)
        if let independent { dim(independent) }
      }

      if row.flags & MotionPressFlag.hasScale != 0 {
        let size = targetBoundsSize(for: id, view: view, on: session)
        let restTransform =
          gesture?.transform ?? restingTransform(for: id, size: size, on: session)
        let target = makeTransform(
          for: committed ?? MotionPose(), restTransform: restTransform, press: pressed ? row : nil)
        let start = source(view.layer).transform
        view.layer.transform = target
        independent?.transform = target
        syncBoxShadowTransformHook(session, id, target)
        let fromVal = NSValue(caTransform3D: start)
        let toVal = NSValue(caTransform3D: target)
        @MainActor func scale(_ layer: CALayer) {
          update(layer, "transform", "exact.press.transform", from: fromVal, to: toVal)
        }
        scale(view.layer)
        if let independent { scale(independent) }
        for layer in outerShadowLayers(session, id) { scale(layer) }
      }

      #if UNIFORM
        turnUniform(id, on: session, pressed: pressed ? row : nil, releaseAt: releaseAt)
        let hasBg = false
      #else
        let hasBg = row.flags & MotionPressFlag.hasBg != 0
      #endif
      if hasBg {
        let bgLayer = paintLayer ?? view.layer
        let oldBg = source(bgLayer).backgroundColor
        let targetBg: CGColor?
        if pressed {
          targetBg = resolvePackedColor(row.bg_light, row.bg_dark, for: view, on: session).cgColor
        } else if let cbg = committed?.background {
          targetBg = resolvePackedColor(cbg.0, cbg.1, for: view, on: session).cgColor
        } else {
          targetBg = restingBackgroundColor(for: id, view: view, on: session)
        }
        bgLayer.backgroundColor = targetBg
        let clear = UIColor.clear.cgColor
        update(
          bgLayer, "backgroundColor", "exact.press.backgroundColor",
          from: oldBg ?? clear, to: targetBg ?? clear)
      }
    }
  }

  #if UNIFORM
    /// The renderer shows the colours and the opacity of a press.
    private func turnUniform(
      _ id: UInt32, on session: SessionView, pressed row: ExactScenePressFeedback?,
      releaseAt: CFTimeInterval?
    ) {
      guard let releaseAt else {
        let scales = (row?.flags ?? 0) & MotionPressFlag.hasScale != 0
        UniformPages.of(session)?.state(.held, id, row != nil, scales: scales)
        return
      }
      let left = max(0, releaseAt - CACurrentMediaTime())
      DispatchQueue.main.asyncAfter(deadline: .now() + left) { [weak self, weak session] in
        guard let self, let session, pressStates[id]?.isPressed != true else { return }
        UniformPages.of(session)?.state(.held, id, false, scales: false)
      }
    }
  #endif

  private func clearPress(
    _ id: UInt32, _ view: CALayer?, _ paint: CALayer?, on session: SessionView
  ) {
    clearShadowPress(id, on: session)
    if let view { removePressAnimations(from: view) }
    if let paint { removePressAnimations(from: paint) }
  }

  private func retirePress(_ id: UInt32, departing: Bool, on session: SessionView) {
    pendingTaps[id] = nil
    guard let old = pressStates.removeValue(forKey: id) else { return }
    unhook(old.control)
    if old.isPressed { SharedPress.refresh(self, on: session, animated: false) }
    #if UNIFORM
      if departing && old.isPressed {
        UniformPages.of(session)?.state(.held, id, false, scales: false)
      }
    #endif
    if departing { return }
    clearPress(id, session.views[id]?.layer, paintLayerFor(id, on: session), on: session)
    if old.isPressed {
      applyPressVisual(id, row: old.row, pressed: false, animated: false, on: session)
    }
  }

  // MARK: - Part B: CSS Keyframe Animations

  private func completed(_ spec: MotionAnimSpec, at index: Int, in state: AnimState) -> Bool {
    state.reducedMotion
      ? !spec.infinite || spec.durationMs == 0
      : state.completedSpecs.contains(index)
  }

  /// Before a future start, a negative delay makes the animation active from the delay on, as
  /// Core Animation plays it.
  private func pausedProgress(_ spec: MotionAnimSpec, at time: Double) -> Double? {
    Self.directedProgress(spec, atLocalTime: time, earliest: -.infinity)
  }

  private func committedPose(for state: AnimState, basis: KeyframeBasis) -> MotionPose {
    var pose = MotionPose()
    for (idx, spec) in state.enterSpecs.enumerated() where !spec.stops.isEmpty {
      let progress: Double
      let before: Bool
      if spec.paused {
        let time = state.pausedTimes[idx] ?? 0
        guard let paused = pausedProgress(spec, at: time) else { continue }
        before = spec.beforeFlag(at: time, earliest: -.infinity)
        progress = paused
      } else if completed(spec, at: idx, in: state) {
        guard spec.fillsAfter else { continue }
        before = spec.finalBefore
        progress = Self.finalDirectedProgress(spec)
      } else if !state.reducedMotion && state.pendingDelayedSpecs.contains(idx) && spec.fillsBefore
      {
        before = spec.initialProgress == 0
        progress = spec.initialProgress
      } else {
        continue
      }
      pose.merge(sampleSpec(spec, atProgress: progress, before: before, basis: basis))
    }
    if state.superseded.contains(.opacity) { pose.opacity = nil }
    if state.superseded.contains(.translate) { pose.translate = nil }
    if state.superseded.contains(.scale) { pose.scale = nil }
    if state.superseded.contains(.rotate) { pose.rotateDeg = nil }
    if state.superseded.contains(.list) { pose.list = MotionList() }
    if state.superseded.contains(.background) { pose.background = nil }
    return pose
  }

  private func specTouches(_ spec: MotionAnimSpec, channel: PoseChannel) -> Bool {
    spec.stops.contains { stop in
      switch channel {
      case .opacity: return stop.opacity != nil
      case .translate: return stop.translate != nil
      case .scale: return stop.scale != nil
      case .rotate: return stop.rotate != nil
      case .list: return !spec.transforms.isEmpty
      case .background: return stop.background != nil
      }
    }
  }

  private func isHeldByCompletedPose(_ state: AnimState, channel: PoseChannel) -> Bool {
    var heldByCompleted = false
    for (idx, spec) in state.enterSpecs.enumerated() {
      guard specTouches(spec, channel: channel) else { continue }
      if !spec.paused && spec.fillsAfter && completed(spec, at: idx, in: state) {
        heldByCompleted = true
      } else if spec.paused || state.pendingDelayedSpecs.contains(idx)
        || (!state.reducedMotion && !state.completedSpecs.contains(idx))
      {
        heldByCompleted = false
      }
    }
    return heldByCompleted
  }

  private func isOverriddenByLaterCompletedFill(
    _ specIndex: Int, channel: PoseChannel, in state: AnimState
  ) -> Bool {
    for j in (specIndex + 1)..<state.enterSpecs.count {
      let later = state.enterSpecs[j]
      if state.completedSpecs.contains(j) && later.fillsAfter
        && specTouches(later, channel: channel)
      {
        return true
      }
    }
    return false
  }

  private func clearSupersededIfNotOverridden(
    specIndex: Int, spec: MotionAnimSpec, in state: inout AnimState
  ) {
    for channel in PoseChannel.allCases
    where specTouches(spec, channel: channel)
      && !isOverriddenByLaterCompletedFill(specIndex, channel: channel, in: state)
    {
      state.superseded.remove(channel)
    }
  }

  private func updateRestingTransform(_ rest: MotionRestTransform, in state: inout AnimState) {
    let old = state.lastRestingTransform
    guard old != rest else { return }
    state.lastRestingTransform = rest
    if (old.offset != rest.offset || old.depth != rest.depth)
      && isHeldByCompletedPose(state, channel: .translate)
    {
      state.superseded.insert(.translate)
      state.committedPose.translate = nil
    }
    if old.list != rest.list && isHeldByCompletedPose(state, channel: .list) {
      state.superseded.insert(.list)
      state.committedPose.list = MotionList()
    }
    if old.scale != rest.scale && isHeldByCompletedPose(state, channel: .scale) {
      state.superseded.insert(.scale)
      state.committedPose.scale = nil
    }
    if (old.angle != rest.angle || old.axisX != rest.axisX || old.axisY != rest.axisY
      || old.axisZ != rest.axisZ) && isHeldByCompletedPose(state, channel: .rotate)
    {
      state.superseded.insert(.rotate)
      state.committedPose.rotateDeg = nil
    }
  }

  private func specHoldsCommittedPose(
    _ spec: MotionAnimSpec, at idx: Int, in state: AnimState
  ) -> Bool {
    if spec.stops.isEmpty { return false }
    if spec.paused {
      return pausedProgress(spec, at: state.pausedTimes[idx] ?? 0) != nil
    }
    return state.completedSpecs.contains(idx) && spec.fillsAfter
  }

  private func pruneOverriddenEarlierKeys(
    overridingIndex: Int,
    spec: MotionAnimSpec,
    state: inout AnimState,
    view: UIView?,
    paintLayer: KeyframePaint
  ) {
    let overridden = Self.animatedKeyPaths(of: spec)
    guard !overridden.isEmpty else { return }
    state.keys.removeAll { key in
      guard let (idx, keyPath) = Self.parseKeyframeKey(key),
        idx < overridingIndex,
        overridden.contains(String(keyPath))
      else { return false }
      removeKeyframe(key, view: view, paintLayer: paintLayer)
      return true
    }
  }

  private func pruneAllOverriddenEarlierKeys(
    state: inout AnimState,
    view: UIView?,
    paintLayer: KeyframePaint
  ) {
    for (j, spec) in state.enterSpecs.enumerated()
    where specHoldsCommittedPose(spec, at: j, in: state) {
      pruneOverriddenEarlierKeys(
        overridingIndex: j, spec: spec, state: &state, view: view, paintLayer: paintLayer
      )
    }
  }

  func handleEnterSpecCompleted(
    nodeId: UInt32, specIndex: Int, runToken: UInt64, reapplyPress: Bool = true
  ) {
    guard let session, var state = animStates[nodeId], state.runToken == runToken else { return }
    guard specIndex >= 0, specIndex < state.enterSpecs.count,
      !state.completedSpecs.contains(specIndex)
    else { return }
    state.completedSpecs.insert(specIndex)
    state.pendingDelayedSpecs.remove(specIndex)

    let spec = state.enterSpecs[specIndex]
    if spec.fillsAfter {
      clearSupersededIfNotOverridden(specIndex: specIndex, spec: spec, in: &state)
    }

    let prefix = "exact.keyframe.\(specIndex)."
    let view = session.views[nodeId]
    let paintLayer = paintLayerFor(nodeId, on: session)
    let siblings = keyframePaint(paintLayer, session, nodeId)
    let size = targetBoundsSize(for: nodeId, view: view, on: session)
    let basis = KeyframeBasis(
      size: size, alpha: restingAlpha(for: nodeId, on: session),
      transform: restingTransform(for: nodeId, size: size, on: session),
      background: restingBackgroundPair(for: nodeId, on: session))
    let oldPose = state.committedPose
    state.committedPose = committedPose(for: state, basis: basis)

    withoutMotionActions {
      for key in state.keys where key.hasPrefix(prefix) {
        removeKeyframe(key, view: view, paintLayer: siblings)
      }
      state.keys.removeAll { $0.hasPrefix(prefix) }
      if spec.fillsAfter {
        pruneOverriddenEarlierKeys(
          overridingIndex: specIndex, spec: spec, state: &state, view: view, paintLayer: siblings)
      }
      animStates[nodeId] = state
      applyPose(
        state.committedPose, replacing: oldPose, for: nodeId, view: view, paintLayer: paintLayer,
        restTransform: basis.transform, isDark: isDarkScheme(for: view, on: session), on: session)
    }

    reapplyPressedIfNeeded(nodeId, enabled: reapplyPress, on: session)
  }

  private func reapplyPressedIfNeeded(
    _ id: UInt32, enabled: Bool = true, on session: SessionView
  ) {
    if enabled, let press = pressStates[id], press.isPressed {
      applyPressVisual(id, row: press.row, pressed: true, animated: false, on: session)
    }
  }

  private func syncKeyframes(_ id: UInt32, on session: SessionView) {
    guard let snapshot = session.snapshot,
      let row: ExactSceneKeyframeAnim = snapshot.row(id, .keyframeanim)
    else {
      retireKeyframes(id, departing: false, on: session)
      return
    }
    let start = row.flags & MotionAnimFlag.hasStart != 0 ? row.start : nil
    let wire = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.keyframeanim.rawValue, UInt64(id), $0)
    }
    let enterSpecs: [MotionAnimSpec]
    let exitSpecs: [MotionAnimSpec]
    let hasPct: Bool
    let hasBgTrack: Bool
    let wireUnchanged: Bool
    if let prev = animStates[id], prev.lastWire == wire {
      enterSpecs = prev.enterSpecs
      exitSpecs = prev.exitSpecs
      hasPct = prev.hasPercentTranslate
      hasBgTrack = prev.hasBackgroundTrack
      wireUnchanged = true
    } else {
      guard let decoded = MotionWire.decode(wire) else {
        retireKeyframes(id, departing: false, on: session)
        return
      }
      if timelines.drives(id) { retireKeyframes(id, departing: false, on: session) }
      let driven = timelines.update(id, decoded.timeline, decoded.enter)
      enterSpecs = exits.enter(
        driven ? [] : decoded.enter, address: decoded.exitAddress, id: id, session: session,
        host: self, mounting: animStates[id] == nil && !driven)
      exitSpecs = decoded.exit
      hasPct = enterSpecs.contains { spec in
        spec.stops.contains { s in
          if let t = s.translate { return t.2 != 0 || t.3 != 0 }
          return false
        }
      }
      hasBgTrack = enterSpecs.contains { spec in spec.stops.contains { $0.background != nil } }
      wireUnchanged = false
    }
    let gen = snapshot.node(id)?.generation ?? 0
    let parentId = snapshot.parent(id)
    let view = session.views[id]
    let paintLayer = paintLayerFor(id, on: session)
    let siblings = keyframePaint(paintLayer, session, id)
    let viewLayerId = view.map { ObjectIdentifier($0.layer) }
    let paintLayerId = paintLayer.map { ObjectIdentifier($0) }
    let size = targetBoundsSize(for: id, view: view, on: session)
    let isDark = isDarkScheme(for: view, on: session)
    let reduced = isReduceMotionEnabled
    let restEffect = (snapshot.row(id, .effect) as ExactSceneEffect?)?.opacity
    let restBgPair = authoredBackgroundPair(for: id, on: session)
    let resting = authoredTransform(for: id, size: size, on: session)

    flushElapsedEnterSpecs(for: id, on: session)

    func basis() -> KeyframeBasis {
      KeyframeBasis(
        size: size, alpha: restingAlpha(for: id, on: session),
        transform: restingTransform(for: id, size: size, on: session),
        background: restingBackgroundPair(for: id, on: session))
    }

    func transition(from old: MotionPose, to pose: MotionPose, resting: MotionRestTransform) {
      applyPose(
        pose, replacing: old, for: id, view: view, paintLayer: paintLayer,
        restTransform: resting, isDark: isDark, on: session)
    }

    func targetLayers() -> [CALayer] {
      var layers: [CALayer] = []
      if let view { layers.append(view.layer) }
      if let paint = independentLayer(paintLayer, beside: view) { layers.append(paint) }
      keyframeShadows(session, id).forEach { layers.append($0) }
      return layers
    }

    // A delayed or immediately completed spec requires a new sample of the committed pose.
    func attach(
      _ idx: Int, at time: Double, reattaching: Bool = false, to state: inout AnimState,
      layers: [CALayer],
      backgroundLayer: CALayer, basis: KeyframeBasis, background: CGColor?
    ) -> Bool {
      let spec = state.enterSpecs[idx]
      let mayBeCovered =
        watchesEntries(session) && !spec.infinite
        && enterSpecs[(idx + 1)...].contains { later in
          Self.channelMask(of: later) & Self.channelMask(of: spec) != 0
            || (!later.transforms.isEmpty && !spec.transforms.isEmpty)
        }
      let outcome = attachSingleKeyframeSpec(
        spec, index: idx, initialLocalTime: time, nodeId: id, runToken: state.runToken,
        layers: layers, bgLayer: backgroundLayer, basis: basis, restingBg: background,
        isDark: isDark, isExit: false,
        watchDelay: watchesEntries(session), watchClock: mayBeCovered,
        observe: { watchMotion(session, id, $0, enterSpecs.entryKey(idx), reattaching, $1) })
      let holdsPose: Bool
      switch outcome {
      case .running(let added):
        state.keys.append(contentsOf: added)
        return false
      case .delayedZeroActive(let added):
        state.pendingDelayedSpecs.insert(idx)
        state.keys.append(contentsOf: added)
        holdsPose = spec.fillsBefore
      case .completedImmediately:
        if reattaching { watchMotion(session, id, nil, enterSpecs.entryKey(idx), true, true) }
        state.completedSpecs.insert(idx)
        holdsPose = spec.fillsAfter
      case .paused:
        if start != nil { state.pausedTimes[idx] = time }
        return false
      case .none:
        return false
      }
      if holdsPose && !state.superseded.isEmpty {
        clearSupersededIfNotOverridden(specIndex: idx, spec: spec, in: &state)
      }
      return true
    }

    var prior: AnimState?
    if var existing = animStates[id] {
      existing.parentId = parentId
      existing.lastWire = wire
      existing.exitSpecs = exitSpecs
      let sizeUnchanged = !existing.hasPercentTranslate || existing.lastSize == size
      let paintUnchanged = existing.lastPaintLayerId == paintLayerId
      let schemeUnchanged = !existing.hasBackgroundTrack || existing.isDark == isDark
      let sameSpecsModuloPaused =
        wireUnchanged
        || (existing.enterSpecs.count == enterSpecs.count
          && zip(existing.enterSpecs, enterSpecs).allSatisfy {
            Self.sameSpecIgnoringPaused($0, $1)
          })

      // Clearing the start leaves this run in place. Setting it again starts another run.
      let sameStart = start == nil || start == existing.lastStart
      existing.lastStart = start
      // A view can gain or lose a sibling paint layer without starting a new entry.
      if sameStart, existing.generation == gen, existing.lastViewLayerId == viewLayerId,
        view != nil || paintUnchanged, sameSpecsModuloPaused, existing.reducedMotion == reduced
      {
        // A list track includes the box's own transform in every sample.
        let recompose =
          (!wireUnchanged || existing.lastRestingTransform != resting)
          && enterSpecs.contains { !$0.transforms.isEmpty }
        // Two readings of an unmoved clock differ by much less than this.
        let placed = begin(existing, at: CACurrentMediaTime())
        let clockMoved = abs(placed - existing.attachedAt) > 0.005
        if clockMoved { existing.attachedAt = placed }
        let reattachRunning =
          recompose || clockMoved || !paintUnchanged || !sizeUnchanged || !schemeUnchanged
        existing.lastPaintLayerId = paintLayerId
        existing.lastSize = size
        existing.isDark = isDark
        let preSupersedePose = existing.committedPose
        if existing.lastRestingEffect != restEffect {
          existing.lastRestingEffect = restEffect
          if isHeldByCompletedPose(existing, channel: .opacity) {
            existing.superseded.insert(.opacity)
            existing.committedPose.opacity = nil
          }
        }
        if existing.lastRestingBg?.0 != restBgPair?.0 || existing.lastRestingBg?.1 != restBgPair?.1
        {
          existing.lastRestingBg = restBgPair
          if isHeldByCompletedPose(existing, channel: .background) {
            existing.superseded.insert(.background)
            existing.committedPose.background = nil
          }
        }
        updateRestingTransform(resting, in: &existing)

        if (wireUnchanged || existing.enterSpecs == enterSpecs)
          && (existing.keys.isEmpty || !reattachRunning)
        {
          let restTransform = restingTransform(for: id, size: size, on: session)
          if !sizeUnchanged {
            let resized = KeyframeBasis(
              size: size, alpha: restingAlpha(for: id, on: session),
              transform: restTransform, background: restBgPair)
            existing.committedPose = committedPose(for: existing, basis: resized)
          }
          animStates[id] = existing
          if !preSupersedePose.isEmpty || !existing.committedPose.isEmpty {
            withoutMotionActions {
              transition(from: preSupersedePose, to: existing.committedPose, resting: restTransform)
            }
          }
          reapplyPressedIfNeeded(id, on: session)
          return
        } else if !reduced {
          if let primaryBg = paintLayer ?? view?.layer {
            let layers = targetLayers()
            let now = CACurrentMediaTime()
            let begun = begin(existing, at: now)
            func elapsed(_ idx: Int) -> Double {
              let time = now - (existing.specStartTimes[idx] ?? begun)
              return existing.start == nil ? max(time, 0) : time
            }
            let oldSpecs = existing.enterSpecs
            existing.enterSpecs = enterSpecs
            if reattachRunning {
              existing.runToken = nextRunToken
              nextRunToken &+= 1
              for key in existing.keys {
                removeKeyframe(key, view: view, paintLayer: siblings)
              }
              existing.keys = []
              existing.pendingDelayedSpecs.removeAll()
            }

            var toAttach: [(Int, Double)] = []
            for (idx, newSpec) in enterSpecs.enumerated() {
              let oldSpec = oldSpecs[idx]
              if !oldSpec.paused && newSpec.paused {
                existing.pausedTimes[idx] = elapsed(idx)
                existing.pendingDelayedSpecs.remove(idx)
                clearSupersededIfNotOverridden(specIndex: idx, spec: newSpec, in: &existing)
                if !reattachRunning {
                  let prefix = "exact.keyframe.\(idx)."
                  for key in existing.keys where key.hasPrefix(prefix) {
                    removeKeyframe(key, view: view, paintLayer: siblings)
                  }
                  existing.keys.removeAll { $0.hasPrefix(prefix) }
                }
              } else if oldSpec.paused && !newSpec.paused {
                let pausedAt = existing.pausedTimes.removeValue(forKey: idx) ?? 0.0
                if start == nil { existing.specStartTimes[idx] = now - pausedAt }
                toAttach.append((idx, elapsed(idx)))
              } else if reattachRunning && !newSpec.paused && !existing.completedSpecs.contains(idx)
              {
                toAttach.append((idx, elapsed(idx)))
              }
            }

            let rest = basis()
            let background = restingBackgroundColor(for: id, view: view, on: session)
            var pose = committedPose(for: existing, basis: rest)

            withoutMotionActions {
              if !preSupersedePose.isEmpty || !pose.isEmpty {
                transition(from: preSupersedePose, to: pose, resting: rest.transform)
              }
              var poseChanged = false
              for (idx, time) in toAttach {
                if attach(
                  idx, at: time, reattaching: !oldSpecs[idx].paused, to: &existing, layers: layers,
                  backgroundLayer: primaryBg,
                  basis: rest, background: background)
                {
                  poseChanged = true
                }
              }
              pruneAllOverriddenEarlierKeys(state: &existing, view: view, paintLayer: siblings)
              if poseChanged {
                let finalPose = committedPose(for: existing, basis: rest)
                transition(from: pose, to: finalPose, resting: rest.transform)
                pose = finalPose
              }
            }

            existing.committedPose = pose
            animStates[id] = existing
            reapplyPressedIfNeeded(id, on: session)
            return
          }
        }
        existing.committedPose = preSupersedePose
      }
      if sameStart, existing.generation == gen, existing.lastViewLayerId == viewLayerId,
        !reduced, !existing.reducedMotion
      {
        prior = existing
      }
      clearEnterAnimations(existing, id: id, on: session)
    }

    let now = CACurrentMediaTime()
    let attachedAt = start.map { animationClock.start($0, at: now) } ?? now
    var state = AnimState(
      generation: gen, parentId: parentId, runToken: nextRunToken,
      attachedAt: attachedAt, start: start, lastStart: start, lastWire: wire,
      enterSpecs: enterSpecs,
      exitSpecs: exitSpecs, hasPercentTranslate: hasPct, hasBackgroundTrack: hasBgTrack,
      lastSize: size, lastViewLayerId: viewLayerId, lastPaintLayerId: paintLayerId,
      lastRestingEffect: restEffect, lastRestingBg: restBgPair, lastRestingTransform: resting,
      isDark: isDark, reducedMotion: reduced)
    nextRunToken &+= 1
    guard let primaryBg = paintLayer ?? view?.layer else {
      animStates[id] = state
      return
    }

    let rest = basis()
    if !reduced && !enterSpecs.isEmpty {
      let layers = targetLayers()
      let background = restingBackgroundColor(for: id, view: view, on: session)
      for idx in enterSpecs.indices {
        var elapsed = now - attachedAt
        var resumes = false
        if let prior, let old = enterSpecs.predecessor(idx, in: prior.enterSpecs) {
          if start != nil, enterSpecs[idx].paused, let held = prior.pausedTimes[old] {
            elapsed = held
          } else if start == nil {
            let began = prior.specStartTimes[old] ?? begin(prior, at: now)
            elapsed = prior.pausedTimes[old] ?? max(0, now - began)
            state.specStartTimes[idx] = now - elapsed
            if enterSpecs[idx].paused { state.pausedTimes[idx] = elapsed }
          }
          resumes = !prior.enterSpecs[old].paused && !prior.enterSpecs[old].infinite
        }
        _ = attach(
          idx, at: elapsed, reattaching: resumes, to: &state, layers: layers,
          backgroundLayer: primaryBg,
          basis: rest, background: background)
      }
    }
    state.committedPose = committedPose(for: state, basis: rest)

    if !state.completedSpecs.isEmpty || !state.committedPose.isEmpty {
      withoutMotionActions {
        pruneAllOverriddenEarlierKeys(state: &state, view: view, paintLayer: siblings)
        if !state.committedPose.isEmpty {
          transition(from: MotionPose(), to: state.committedPose, resting: rest.transform)
        }
      }
    }

    animStates[id] = state
  }

  /// Reduce Motion ends an animation at once, but what a finger moves still follows the finger.
  func seek(
    _ id: UInt32, specs: [MotionAnimSpec], progress: Double?, byFinger: Bool = false,
    on session: SessionView
  ) {
    guard let state = animStates[id] else { return }
    let view = session.views[id]
    let basis = KeyframeBasis(
      size: state.lastSize, alpha: CGFloat(state.lastRestingEffect ?? 1),
      transform: restingTransform(for: id, size: state.lastSize, on: session),
      background: restingBackgroundPair(for: id, on: session))
    var pose = MotionPose()
    if let progress {
      for spec in specs {
        let directed: Double?
        let before: Bool
        if state.reducedMotion && !byFinger {
          before = spec.finalBefore
          directed = spec.fillsAfter ? Self.finalDirectedProgress(spec) : nil
        } else {
          let time = spec.timelineTime(progress)
          before = spec.beforeFlag(at: time)
          directed = Self.directedProgress(spec, atLocalTime: time)
        }
        if let directed {
          pose.merge(sampleSpec(spec, atProgress: directed, before: before, basis: basis))
        }
      }
    }
    animStates[id]?.committedPose = pose
    applyPose(
      pose, replacing: state.committedPose, for: id, view: view,
      paintLayer: paintLayerFor(id, on: session), restTransform: basis.transform,
      isDark: state.isDark, on: session)
    reapplyPressedIfNeeded(id, on: session)
  }

  private func clearEnterAnimations(_ state: AnimState, id: UInt32, on session: SessionView) {
    let view = session.views[id]
    let paintLayer = paintLayerFor(id, on: session)
    let siblings = keyframePaint(paintLayer, session, id)
    for key in state.keys { removeKeyframe(key, view: view, paintLayer: siblings) }
    guard !state.committedPose.isEmpty else { return }
    withoutMotionActions {
      restoreReleasedChannels(
        from: state.committedPose, to: MotionPose(), for: id, view: view,
        paintLayer: paintLayer, on: session)
    }
  }

  private func retireKeyframes(_ id: UInt32, departing: Bool, on session: SessionView) {
    timelines.remove(id)
    exits.forget(id)
    guard let old = animStates.removeValue(forKey: id) else { return }
    if departing { return }
    clearEnterAnimations(old, id: id, on: session)
  }
}

extension SessionView {
  func syncMotionApply(_ touched: Set<UInt32>) {
    guard let snapshot,
      MotionHost.attached(to: self) != nil
        || touched.contains(where: { id in
          snapshot.row(id, .pressfeedback) as ExactScenePressFeedback? != nil
            || snapshot.row(id, .keyframeanim) as ExactSceneKeyframeAnim? != nil
        })
    else { return }
    MotionHost.ensure(on: self).syncTouched(touched, on: self)
  }

  func reapplyMotionTransforms(_ revision: SceneRevision) {
    MotionHost.attached(to: self)?.reapplyTransforms(revision, on: self)
  }

  func prepareExitMotion(_ id: UInt32) {
    MotionHost.attached(to: self)?.prepareExit(id, on: self)
  }

  func retireMotion(_ id: UInt32) {
    MotionHost.attached(to: self)?.retire(id, on: self)
  }

  func refreshMotionAppearance() {
    MotionHost.attached(to: self)?.refreshAppearance(on: self)
  }
}

@MainActor private func hoverPress<T>(_: T, _: UIView, _: UInt32) {}
