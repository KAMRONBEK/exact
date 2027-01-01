private let scaleAxes: [String: CAValueFunctionName] = [
  "transform.scale.x": .scaleX, "transform.scale.y": .scaleY,
]

@MainActor func macKeyframeFill(_ box: SceneBoxView) -> Bool {
  macFillKeyframes && box.fillLayer != nil
    && box.enclosingSessionView()?.fades.hasFill(box.nodeId) == true
}

@MainActor func refreshKeyframeFills(
  _ host: SessionView, _ scene: Snapshot, _ ids: some Collection<UInt32>
) {
  guard macFillKeyframes else { return }
  let changed = ids.filter { host.fades.hasFill($0) }
  if !changed.isEmpty { host.fades.apply(host, scene, changed) }
}

/// Keep animation time on the layer. A retained row can move or receive
/// different exit instructions without restarting its entrance.
@MainActor final class MacFades: AppleKeyframeTracks {
  /// Transform tracks add to the static transform the laid-out frame holds.
  typealias Channel = KeyPath<Channels, Int?>
  typealias Track<T> = (path: String, value: (MotionStopSpec) -> T?)

  // Additive transforms would sum. Keep every clock but play only the last writer.
  struct Channels {
    var opacity, rotate, scale, translate, background: Int?

    init(_ specs: [MotionAnimSpec], atTurn: Bool = false) {
      // A filling entrance already shows. Among equal waits the last declaration wins.
      func wait(_ i: Int) -> Float { specs[i].fillsBefore ? 0 : max(0, specs[i].delayMs) }
      for i in specs.indices {
        let spec = specs[i]
        func wins(_ previous: Int?) -> Bool {
          !atTurn || previous.map { wait(i) <= wait($0) } != false
        }
        for stop in spec.stops {
          if macFillKeyframes && stop.background != nil, wins(background) { background = i }
          if stop.opacity != nil, wins(opacity) { opacity = i }
          if stop.rotate != nil, wins(rotate) { rotate = i }
          if macScaleKeyframes && stop.scale != nil, wins(scale) { scale = i }
          if stop.translate != nil, wins(translate) { translate = i }
        }
      }
    }
  }

  struct Basis: Equatable {
    let reduced: Bool, opacity, w, h: Float
    var angle, x, y, scale: Float
    var list = MotionList()
    /// The height's factor where it differs from the width's.
    var scaleY: Float? = nil
    var dark = false
    var background: UInt32 = 0

    /// An exit starts at the scale on screen. A negative scale and a half
    /// turn share a matrix, so take the sign from the placement.
    func shown(_ pose: CGAffineTransform) -> Basis {
      var basis = self
      basis.scale = copysign(Float(hypot(pose.a, pose.b)), scale)
      if macScalePairs { basis.scaleY = copysign(Float(hypot(pose.c, pose.d)), scale) }
      return basis
    }
  }

  typealias Clock = (start: Double, pause: Double?)

  nonisolated private static let returnPrefix = "exact.keyframe.return."

  private struct State {
    weak var layer: CALayer?
    weak var fill: CALayer? = nil
    let generation: UInt32
    let start: MacAnimationStart
    let wire: String
    let enter: [MotionAnimSpec]
    let exit: [MotionAnimSpec]
    let channels: Channels
    var clocks: [Clock]
    let basis: Basis
    #if MAC_EXITS
      var turn: Turn?
    #else
      var turn: Turn? { nil }
    #endif
    /// The track whose translation a timeline gives the view itself.
    var moves: Int? = nil

    func clear(keepingReturn: Bool = false) {
      clear(layer)
      if fill !== layer { clear(fill) }
      func clear(_ layer: CALayer?) {
        for key in layer?.animationKeys() ?? [] where key.hasPrefix("exact.keyframe.") {
          if keepingReturn && key.hasPrefix(MacFades.returnPrefix) { continue }
          layer?.removeAnimation(forKey: key)
        }
      }
    }
  }

  private static func rgba(_ layer: CALayer) -> UInt32 {
    let ink = (layer as? CAShapeLayer)?.fillColor ?? layer.backgroundColor
    guard let ink, let color = NSColor(cgColor: ink)?.usingColorSpace(.sRGB) else { return 0 }
    return [color.redComponent, color.greenComponent, color.blueComponent, color.alphaComponent]
      .reduce(UInt32(0)) { ($0 << 8) | UInt32(min(255, max(0, ($1 * 255).rounded()))) }
  }

  fileprivate let timelines = MacTimelines()
  private var states: [UInt32: State] = [:]

  #if MAC_EXITS
    // Search only the parent that still holds the picture. Removing the
    // parent or ending the animation also discards the address.
    final class Departure: CALayer {
      var address: [UInt8]?
      var start: Double = 0
      var specs: [MotionAnimSpec] = []
      var basis: Basis?
      var remaining: [Channel: Double] = [:]
      var cancel: (() -> Void)?
    }

  #endif
  // An implicit stop takes the new placement's scale at the same local time.
  func scale(_ id: UInt32, at time: Double? = nil, resting: CGFloat) -> CGFloat? {
    guard let state = states[id], let i = state.channels.scale, let layer = state.layer,
      !(macScalePairs && (state.enter[i].scalesAxes || state.basis.scaleY != nil))
    else { return nil }
    let now = time ?? layer.convertTime(CACurrentMediaTime(), from: nil)
    return sample(state, i, now, Double(resting), channel: \.scale) {
      $0.scale.map { Double($0.x) }
    }
    .map { CGFloat($0) }
  }

  private func sample(
    _ state: State, _ i: Int, _ now: Double, _ resting: Double,
    channel: Channel? = nil, _ value: (MotionStopSpec) -> Double?
  ) -> Double? {
    guard state.clocks.indices.contains(i) else { return nil }
    let clock = state.clocks[i]
    var spec = state.enter[i]
    let time = clock.pause ?? (now - clock.start)
    #if MAC_EXITS
      if let channel, let turn = state.turn, turn.resumes(channel, spec),
        let first = value(turn.shown)
      {
        if time < Double(spec.delayMs) / 1000 { return first }
        let offset = Self.resumeOffset(spec)
        let easing = spec.stops.last { $0.offset <= offset && value($0) != nil }?.easing
        let pose = turn.shown
        let start = MotionStopSpec(
          offset: offset, easing: easing, opacity: pose.opacity,
          translate: pose.translate, scale: pose.scale, rotate: pose.rotate, background: nil)
        spec.stops = [start] + spec.stops.drop { $0.offset <= offset }
      }
    #endif
    let progress: Double
    let before: Bool
    if state.basis.reduced && clock.pause == nil {
      guard spec.fillsAfter && spec.activeDuration.isFinite else { return nil }
      progress = Self.finalDirectedProgress(spec)
      before = spec.finalBefore
    } else {
      guard let p = Self.directedProgress(spec, atLocalTime: time, earliest: -.infinity) else {
        return nil
      }
      progress = p
      before = spec.beforeFlag(at: time, earliest: -.infinity)
    }
    return sampleTrack(
      spec: spec, progress: progress, before: before,
      resting: resting, extract: value,
      lerp: { $0 + ($1 - $0) * $2 })
  }

  /// A click, VoiceOver and a picture find the view by its frame, which a held animation leaves alone.
  private func move(_ id: UInt32, _ host: SessionView) {
    guard let state = states[id], let i = state.moves, let view = host.views[id] else { return }
    if let scene = host.snapshot { host.place(id, in: scene) }
    let b = state.basis
    let x = sample(state, i, 0, Double(b.x)) { $0.translate.map { Double($0.0 + $0.2 * b.w) } }
    let y = sample(state, i, 0, Double(b.y)) { $0.translate.map { Double($0.1 + $0.3 * b.h) } }
    guard let x, let y else { return }
    view.frame = view.frame.offsetBy(dx: x - Double(b.x), dy: y - Double(b.y))
  }

  #if MAC_EXITS
    private typealias Pose = (basis: Basis, matrix: CGAffineTransform, correction: CGPoint)

    /// In-process presentation composes additive matrices in the opposite order
    /// from the window server. Sample the tracks on the layer's clock instead.
    private func shown(_ state: State, _ layer: CALayer) -> Pose? {
      let b = state.basis
      let tall = b.scaleY ?? b.scale
      let i = state.channels.scale
      let axes =
        macScalePairs
        && (b.scaleY != nil || i.map { state.enter[$0].scalesAxes } == true
          || state.turn?.scalesAxes == true)
      guard !state.enter.contains(where: { !$0.transforms.isEmpty }),
        state.channels.rotate != nil || state.channels.translate != nil || (axes && i != nil)
          || state.turn != nil,
        b.scale != 0, tall != 0
      else { return nil }
      let now = layer.convertTime(CACurrentMediaTime(), from: nil)
      var pose = b
      func take(_ channel: Channel, _ resting: Float, _ value: (MotionStopSpec) -> Float?) -> Float
      {
        if let turn = state.turn, let clock = turn.returns[channel], let first = value(turn.shown) {
          let elapsed = now - turn.start
          guard elapsed < clock.duration else { return resting }
          return first + (resting - first)
            * Float(clock.easing.evaluate(at: elapsed / clock.duration))
        }
        let shown = state.channels[keyPath: channel].flatMap {
          sample(state, $0, now, Double(resting), channel: channel) { value($0).map(Double.init) }
        }
        return shown.map { Float($0) } ?? resting
      }
      pose.scale = take(\.scale, b.scale) { $0.scale?.x }
      if axes { pose.scaleY = take(\.scale, tall) { $0.scale?.y } }
      pose.angle = take(\.rotate, b.angle) { $0.rotate }
      pose.x = take(\.translate, b.x) { $0.translate.map { $0.0 + $0.2 * b.w } }
      pose.y = take(\.translate, b.y) { $0.translate.map { $0.1 + $0.3 * b.h } }
      let placed = layer.affineTransform()
      let half = CGPoint(x: layer.bounds.width / 2, y: layer.bounds.height / 2)
      let centre = half.applying(placed)
      let turn = CGFloat(pose.angle - b.angle) * .pi / 180
      let matrix = CGAffineTransform(translationX: -half.x, y: -half.y)
        .concatenating(
          .init(
            scaleX: CGFloat(pose.scale / b.scale), y: CGFloat((pose.scaleY ?? pose.scale) / tall))
        )
        .concatenating(.init(translationX: half.x, y: half.y)).concatenating(placed)
        .concatenating(.init(translationX: -centre.x, y: -centre.y))
        .concatenating(.init(rotationAngle: turn))
        .concatenating(
          .init(
            translationX: centre.x + CGFloat(pose.x - b.x), y: centre.y + CGFloat(pose.y - b.y)))
      // The uniform scale also centres the entry through its position track.
      // The sampled matrix already includes that shift.
      let shift = axes ? 0 : CGFloat(1 - pose.scale / b.scale)
      return (pose, matrix, CGPoint(x: shift * centre.x, y: shift * centre.y))
    }

  #endif
  func compact(floor: Int) { compactMacDict(&states, floor: floor) }

  func retire(
    _ host: SessionView, _ snapshot: Snapshot, _ removed: [UInt32], _ whole: Bool,
    _ recycled: (UInt32) -> Bool
  ) {
    guard !states.isEmpty else { return }
    let gone = whole ? host.views.keys.filter { snapshot.node($0) == nil } : removed
    guard !gone.isEmpty else { return }
    #if MAC_EXITS
      lazy var retiring = Set(gone.lazy.compactMap { host.views[$0].map(ObjectIdentifier.init) })
      lazy var reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    #endif
    for id in gone {
      timelines.remove(id)
      guard let old = states.removeValue(forKey: id) else { continue }
      defer { old.clear() }
      #if MAC_EXITS
        guard !old.exit.isEmpty, !recycled(id), !reduced, let view = host.views[id],
          view.window != nil, !view.isHiddenOrHasHiddenAncestor, let layer = old.layer,
          layer === view.layer
        else { continue }
        var parent = view.superview
        while let item = parent, !retiring.contains(ObjectIdentifier(item)) {
          parent = item.superview
        }
        if parent == nil {
          depart(
            view, layer, old.fill ?? layer, old.exit, old.wire, old.basis, shown(old, layer),
            old.turn,
            scale: host.textScale,
            finish: macExitResult(host, id))
        }
      #endif
    }
  }

  fileprivate func hasFill(_ id: UInt32) -> Bool { states[id]?.fill != nil }

  func apply(_ host: SessionView, _ snapshot: Snapshot, _ updates: [UInt32]) {
    guard !states.isEmpty || snapshot.hasTable(.keyframeanim) else { return }
    lazy var reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    for id in updates {
      if states[id]?.moves != nil { host.place(id, in: snapshot) }
      let row: ExactSceneKeyframeAnim? = snapshot.row(id, .keyframeanim)
      guard row != nil || states[id] != nil,
        let view = host.views[id], let layer = view.layer, let node = snapshot.node(id)
      else {
        timelines.remove(id)
        states.removeValue(forKey: id)?.clear()
        continue
      }
      let transform: ExactSceneTransform? = snapshot.row(id, .transform)
      let r = transform ?? .init()
      let factors = transform?.factors ?? CGPoint(x: 1, y: 1)
      let (w, h) = (Float(view.bounds.width) / 100, Float(view.bounds.height) / 100)
      var basis = Basis(
        reduced: reduced, opacity: layer.opacity, w: w, h: h,
        angle: r.axis_z < 0 ? -r.angle : r.angle, x: r.tx + r.tx_pct * w, y: r.ty + r.ty_pct * h,
        scale: Float(factors.x),
        list: MotionList(transform, centre: CGPoint(x: view.bounds.midX, y: view.bounds.midY)),
        scaleY: factors.y != factors.x ? Float(factors.y) : nil)
      lazy var wire = snapshot.sideText(id, .keyframeanim)
      lazy var decoded = MotionWire.decode(wire)
      func hasFill() -> Bool {
        if let old = states[id], old.turn != nil, old.fill != nil { return true }
        guard row != nil else { return false }
        if let old = states[id], old.wire == wire, old.layer === layer {
          return old.fill != nil || old.channels.background != nil
            || Channels(old.exit).background != nil
        }
        guard let decoded else { return false }
        return Channels(decoded.enter).background != nil || Channels(decoded.exit).background != nil
      }
      var fill: CALayer?
      if macFillKeyframes && hasFill() {
        basis.dark = macViewIsDark(view)
        // AppKit may defer painting until after the animation has started.
        if let link = view as? SceneLinkTextView {
          let label = link.textView
          label.displayIfNeeded()
          fill = macShadowBackground(label) ?? label.layer
        } else if let box = view as? SceneBoxView {
          if states[id]?.fill == nil { box.invalidateLayer() }
          box.updateLayer(animatingFill: true)
          fill = box.fillLayer ?? box.paintSurface.layer
        } else {
          view.displayIfNeeded()
          fill = macShadowBackground(view) ?? layer
        }
        basis.background = Self.rgba(fill ?? layer)
      }
      var old = states[id]
      if old?.layer !== layer || old?.generation != node.generation {
        old?.clear()
        old = nil
      }
      guard let row else {
        timelines.remove(id)
        states.removeValue(forKey: id)?.clear()
        // Removing a future exit leaves the current return on its original clock.
        if !reduced, let turn = old?.turn {
          let now = layer.convertTime(CACurrentMediaTime(), from: nil)
          play([], layer, basis, now, fill: fill, clocks: [], turn: turn)
          #if MAC_EXITS
            if let old, let clock = turn.returns[\.background], now < turn.start + clock.duration {
              states[id] = State(
                layer: layer, fill: fill, generation: node.generation, start: old.start, wire: "",
                enter: [], exit: [], channels: Channels([]), clocks: [], basis: basis, turn: turn)
            }
          #endif
        }
        continue
      }
      var previous = old?.basis
      if !basis.list.active, old?.channels.rotate == nil, old?.channels.scale == nil,
        old?.turn == nil,
        previous?.scale.sign == basis.scale.sign
      {
        previous?.scale = basis.scale
        previous?.scaleY = basis.scaleY
      }
      let start = MacAnimationStart(row)
      let startChanged = old?.start.ms != start.ms
      let unchanged =
        old?.fill === fill && !startChanged
        && old.map { $0.wire == wire && previous == basis } == true
      if unchanged, start.ms == nil { continue }
      let newStart = startChanged && start.ms != nil
      // Newly mounted layers can still be waiting for AppKit to attach
      // their ancestors. Start them on the window's existing clock.
      let now = (host.layer ?? layer).convertTime(CACurrentMediaTime(), from: nil)
      let sinceStart = start.elapsed(host)
      // A layout can arrive before the wake notification. Allow for the time between clock reads.
      var drifted = false
      if !startChanged, start.ms != nil, let old {
        drifted = zip(old.clocks, old.enter).contains { clock, spec in
          guard clock.pause == nil else { return false }
          let elapsed = now - clock.start
          return abs(elapsed - (sinceStart ?? 0)) > 0.005
            && elapsed < Double(spec.delayMs) / 1000 + spec.activeDuration
        }
      }
      if unchanged, !drifted { continue }
      guard let decoded else {
        timelines.remove(id)
        states.removeValue(forKey: id)?.clear()
        continue
      }
      let wasDriven = timelines.drives(id)
      let driven = timelines.update(id, decoded.timeline, decoded.enter)
      #if MAC_EXITS
        var turn =
          !reduced && !startChanged && driven == wasDriven ? old?.turn : nil
        if let old, old.enter != decoded.enter { turn?.update(old.enter, decoded.enter) }
        // AppKit attaches the view before it attaches the backing layer.
        if old == nil, let address = decoded.exitAddress,
          let departure = (layer.superlayer ?? view.superview?.layer)?.sublayers?.first(where: {
            ($0 as? Departure)?.address == address
          }) as? Departure
        {
          if !reduced {
            turn = Turn(departure, decoded.enter, self, now, resume: !driven && start.ms == nil)
          }
          departure.cancel?()
          departure.removeFromSuperlayer()
        }
      #else
        let turn: Turn? = nil
      #endif
      func prior(_ i: Int) -> Int? {
        guard !newStart, !wasDriven, let old else { return nil }
        return decoded.enter.predecessor(i, in: old.enter)
      }
      let clocks =
        driven
        ? []
        : decoded.enter.enumerated().map { i, spec -> Clock in
          var elapsed = sinceStart ?? 0
          if let old, let j = prior(i),
            start.ms == nil || (spec.paused && old.clocks[j].pause != nil)
          {
            elapsed = old.clocks[j].pause ?? (now - old.clocks[j].start)
          }
          return (now - elapsed, spec.paused ? elapsed : nil)
        }
      var channels = Channels(decoded.enter)
      #if MAC_EXITS
        if let turn {
          if turn.exits.background != nil { channels.background = turn.entries.background }
          if turn.exits.opacity != nil { channels.opacity = turn.entries.opacity }
          if turn.exits.scale != nil { channels.scale = turn.entries.scale }
          if turn.exits.rotate != nil { channels.rotate = turn.entries.rotate }
          if turn.exits.translate != nil { channels.translate = turn.entries.translate }
        }
      #endif
      let moves = driven ? channels.translate : nil
      if driven { channels.translate = nil }
      if newStart || drifted || driven || wasDriven || old?.enter != decoded.enter
        || previous != basis || old?.fill !== fill
      {
        old?.clear()
        if driven, let turn {
          play([], layer, basis, now, fill: fill, clocks: [], turn: turn)
        } else if !driven {
          var watched = 0
          func watch(_ i: Int, _ animation: CAAnimation?) {
            let previous = prior(i).flatMap { old?.enter[$0] }
            let resumes = previous.map { !$0.paused && !$0.infinite } ?? false
            if animation != nil || resumes {
              watchEntry(host, id, animation, decoded.enter.entryKey(i), resumes)
            }
          }
          play(
            decoded.enter, layer, basis, now, fill: fill, clocks: clocks, channels: channels,
            turn: turn
          ) { animation, i in
            guard watchesEntries(host), watched & (1 << i) == 0 else { return }
            watched |= 1 << i
            watch(i, animation)
          }
          if watchesEntries(host), !reduced {
            for (i, spec) in decoded.enter.enumerated()
            where watched & (1 << i) == 0 && !spec.paused && !spec.infinite {
              let end = clocks[i].start + Double(spec.delayMs) / 1000 + spec.activeDuration
              if end <= now {
                watch(i, nil)
              } else {
                // The last writer paints the property. An earlier entry still has its own end.
                let clock = CAAnimationGroup()
                clock.beginTime = now
                clock.duration = end - now
                watch(i, clock)
                layer.add(clock, forKey: "exact.keyframe.\(i).clock")
              }
            }
          }
        }
      }
      var state = State(
        layer: layer, fill: fill, generation: node.generation, start: start, wire: wire,
        enter: decoded.enter,
        exit: decoded.exit, channels: channels, clocks: clocks, basis: basis, moves: moves)
      #if MAC_EXITS
        state.turn = turn
      #endif
      states[id] = state
    }
    timelines.sync(host, snapshot)
  }

  func play(
    _ specs: [MotionAnimSpec], _ layer: CALayer, _ b: Basis, _ now: Double, fill: CALayer? = nil,
    clocks: [Clock]? = nil,
    channels: Channels? = nil, turn: Turn? = nil,
    observe: (CAAnimation, Int) -> Void = { _, _ in }
  ) {
    let writers = channels ?? Channels(specs)
    let prefix = clocks == nil ? "exact.exit" : "exact.keyframe"
    func attach<T: Equatable>(
      _ channel: Channel, _ track: Track<T>, to layer: CALayer,
      resting: T, lerp: (T, T, Double) -> T, encode: (T) -> Any,
      adapt: (ResolvedTrack<T>) -> ResolvedTrack<T> = { $0 }
    ) {
      var index = writers[keyPath: channel]
      var first: T?
      #if MAC_EXITS
        if let turn, let exit = turn.exits[keyPath: channel], let shown = track.value(turn.shown) {
          if let i = turn.entries[keyPath: channel] {
            guard specs.indices.contains(i) else { return }
            index = i
            if turn.resumes(channel, specs[i]) {
              first = shown
            }
          } else {
            let spec = turn.specs[exit]
            let duration = turn.duration(spec, channel, track)
            guard turn.start + duration > now else { return }
            play(
              spec, layer, Self.returnPrefix + track.path, 0, false, false, false, turn.start,
              track, resting, lerp, encode, adapt,
              first: shown, returning: duration
            ) { _ in }
            return
          }
        }
      #endif
      guard let i = index else { return }
      let paused = clocks?[i].pause
      let elapsed = paused ?? clocks.map { now - $0[i].start } ?? 0
      let key = "\(prefix).\(i).\(track.path)"
      play(
        specs[i], layer, key, elapsed, paused != nil || specs[i].paused, b.reduced, clocks == nil,
        now, track, resting, lerp, encode, adapt, first: first
      ) {
        if !specs[i].infinite { observe($0, i) }
      }
    }
    if let i = specs.lastIndex(where: { !$0.transforms.isEmpty }) {
      let spec = specs[i]
      let pause = clocks?[i].pause
      let elapsed = pause ?? clocks.map { now - $0[i].start } ?? 0
      let delay = Double(spec.delayMs) / 1000 - elapsed
      let key = "\(prefix).\(i).transform"
      let moved = CATransform3DMakeTranslation(CGFloat(b.x), CGFloat(b.y), 0)
      let turn = CATransform3DRotate(moved, CGFloat(b.angle) * .pi / 180, 0, 0, 1)
      let base = CATransform3DScale(turn, CGFloat(b.scale), CGFloat(b.scaleY ?? b.scale), 1)
      func matrix(_ list: MotionList) -> CATransform3D {
        b.list.applying(to: base, replacing: list)
      }
      // Core Animation fills a discrete track with its last interval. CSS
      // can jump to another value at the end of the delay or the final step.
      func fill(at end: Double) {
        guard spec.fillsAfter && spec.activeDuration.isFinite else { return }
        let list = listValue(spec, Self.finalDirectedProgress(spec), before: spec.finalBefore)
        let fill = CAKeyframeAnimation(keyPath: "transform")
        fill.beginTime = end
        fill.duration = 0.0001
        fill.fillMode = .forwards
        fill.isRemovedOnCompletion = false
        fill.values = Array(repeating: NSValue(caTransform3D: matrix(list)), count: 2)
        layer.add(fill, forKey: key + ".fill")
      }
      let paused = pause != nil || spec.paused
      if paused || b.reduced || spec.activeDuration == 0 || delay + spec.activeDuration <= 0 {
        let delayed = !paused && !b.reduced && delay > 0
        let current = Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity)
        let final =
          spec.fillsAfter && spec.activeDuration.isFinite ? Self.finalDirectedProgress(spec) : nil
        let progress = paused || delayed ? current : final
        if delayed || progress != nil {
          let before =
            paused || delayed
            ? spec.beforeFlag(at: elapsed, earliest: -.infinity) : spec.finalBefore
          let list = progress.map { listValue(spec, $0, before: before) } ?? MotionList()
          let value = NSValue(caTransform3D: matrix(list))
          let hold = CAKeyframeAnimation(keyPath: "transform")
          hold.beginTime = now
          hold.duration = delayed ? delay : 0.0001
          hold.fillMode = delayed ? .backwards : .both
          hold.isRemovedOnCompletion = delayed
          hold.values = [value, value]
          if delayed { observe(hold, i) }
          layer.add(hold, forKey: key)
        }
        if delayed { fill(at: now + delay) }
      } else if let tr = listTrack(spec, delayed: delay > 0, matrix) {
        let (anim, _) = makeAppleKeyframe(
          spec, "transform", tr.times, tr.values, tr.timings, layer, delay, clocks == nil, now: now)
        if delay == 0 { anim.beginTime = now }
        if spec.discrete && !spec.infinite && spec.fillsAfter {
          anim.fillMode = spec.fillsBefore ? .backwards : .removed
          anim.isRemovedOnCompletion = true
          fill(at: anim.beginTime + spec.activeDuration)
        }
        if !spec.infinite { observe(anim, i) }
        layer.add(anim, forKey: key)
      }
    }
    if macFillKeyframes {
      let target = fill ?? layer
      let path = target is CAShapeLayer ? "fillColor" : "backgroundColor"
      attach(
        \.background, (path, { $0.background.map { b.dark ? $0.1 : $0.0 } }),
        to: target, resting: b.background, lerp: Self.lerpPackedRGBA, encode: packedCGColor,
        adapt: Self.colorFrames)
    }
    func install(_ channel: Channel, _ track: Track<Double>) {
      let rest = channel == \.opacity ? Double(layer.opacity) : (channel == \.scale ? 1 : 0)
      attach(
        channel, track, to: layer, resting: rest, lerp: { $0 + ($1 - $0) * $2 }, encode: { $0 })
    }
    install(\.opacity, ("opacity", { $0.opacity.map(Double.init) }))
    let axes =
      macScalePairs
      && (b.scaleY != nil || writers.scale.map { specs[$0].scalesAxes } == true
        || turn?.scalesAxes == true)
    if axes {
      // Steps added first act first. CSS Transforms 2 scales a box before it turns.
      let y = b.scaleY ?? b.scale
      if b.scale != 0 {
        install(\.scale, ("transform.scale.x", { $0.scale.map { Double($0.x / b.scale) } }))
      }
      if y != 0 {
        install(\.scale, ("transform.scale.y", { $0.scale.map { Double($0.y / y) } }))
      }
    }
    install(\.rotate, ("transform", { $0.rotate.map { Double($0 - b.angle) * .pi / 180 } }))
    if macScaleKeyframes && !axes && b.scale != 0 {
      install(\.scale, ("transform.scale", { $0.scale.map { Double($0.x / b.scale) } }))
    }
    install(
      \.translate,
      ("transform.translation.x", { $0.translate.map { Double($0.0 + $0.2 * b.w - b.x) } }))
    install(
      \.translate,
      ("transform.translation.y", { $0.translate.map { Double($0.1 + $0.3 * b.h - b.y) } }))
  }

  private func play<T: Equatable>(
    _ spec: MotionAnimSpec, _ layer: CALayer, _ key: String, _ elapsed: Double, _ paused: Bool,
    _ reduced: Bool, _ exit: Bool, _ now: Double, _ track: Track<T>, _ resting: T,
    _ lerp: (T, T, Double) -> T, _ encode: (T) -> Any,
    _ adapt: (ResolvedTrack<T>) -> ResolvedTrack<T>,
    first: T? = nil, returning: Double? = nil, observe: (CAAnimation) -> Void
  ) {
    let scaling = track.path == "transform.scale"
    let axis = macScalePairs ? scaleAxes[track.path] : nil
    let path = scaling || axis != nil ? "transform" : track.path
    // AppKit anchors the layer at its origin. Measure the centre through the
    // transform it holds: its placement, and on exit the entry it interrupted.
    func add(_ anim: CAKeyframeAnimation, key: String) {
      anim.isAdditive = path.hasPrefix("transform")
      guard path == "transform" else { return layer.add(anim, forKey: key) }
      let c = CGPoint(x: layer.bounds.width / 2, y: layer.bounds.height / 2)
        .applying(layer.affineTransform())
      if scaling {
        // Apply scale after rotation. Move the origin on the same clock so
        // the presentation layer and the rendered image agree on the centre.
        let move = anim.copy() as! CAKeyframeAnimation
        move.keyPath = "position"
        move.values = (anim.values as! [Double]).map { s in
          NSValue(point: CGPoint(x: (1 - s) * c.x, y: (1 - s) * c.y))
        }
        layer.add(move, forKey: "\(key).position")
        for (axis, function) in [("x", CAValueFunctionName.scaleX), ("y", .scaleY)] {
          anim.valueFunction = CAValueFunction(name: function)
          layer.add(anim, forKey: "\(key).\(axis)")
        }
        return
      }
      // The window server applies each additive matrix after the last.
      anim.valueFunction = CAValueFunction(name: axis ?? .rotateZ)
      // A factor acts along the box's own axes. Undo the turn it rests at and restore it.
      let placed = layer.affineTransform()
      let flat = placed.a == 0 && placed.b == 0
      let turn =
        axis == nil ? 0 : flat ? atan2(-placed.c, placed.d) : atan2(placed.b, placed.a)
      for sign: CGFloat in [-1, 0, 1] {
        let pin = sign == 0 ? anim : anim.copy() as! CAKeyframeAnimation
        var step = CATransform3DMakeTranslation(sign * c.x, sign * c.y, 0)
        if turn != 0 {
          let turned = CATransform3DMakeRotation(sign * turn, 0, 0, 1)
          step =
            sign < 0 ? CATransform3DConcat(step, turned) : CATransform3DConcat(turned, step)
        }
        let move = NSValue(caTransform3D: step)
        if sign != 0 { (pin.valueFunction, pin.values) = (nil, anim.values?.map { _ in move }) }
        layer.add(pin, forKey: sign == 0 ? key : "\(key).\(sign)")
      }
    }
    var spec = spec
    var extract = track.value
    #if MAC_EXITS
      if let first {
        let offset = returning == nil ? Self.resumeOffset(spec) : 0
        let easing = spec.stops.last { $0.offset <= offset && track.value($0) != nil }?.easing
        let start = MotionStopSpec(
          offset: offset, easing: easing, opacity: nil, translate: nil,
          scale: nil, rotate: nil, background: nil)
        spec.stops = [start] + spec.stops.drop { $0.offset <= offset }
        extract = { $0.offset == offset ? first : track.value($0) }
        if let returning {
          guard first != resting else { return }
          spec.stops = [start]
          guard
            let raw = buildTrack(
              spec: spec, reverse: false, delayed: false,
              resting: resting, extract: extract, lerp: lerp)
          else { return }
          let frames = adapt(raw)
          let anim = CAKeyframeAnimation(keyPath: path)
          anim.beginTime = now
          anim.duration = returning
          anim.keyTimes = frames.times
          anim.values = frames.values.map(encode)
          if spec.discrete {
            anim.calculationMode = .discrete
          } else {
            anim.timingFunctions = frames.timings
          }
          return add(anim, key: key)
        }
      }
    #endif
    let delay = Double(spec.delayMs) / 1000 - elapsed
    let active = spec.activeDuration
    func sample(_ progress: Double, before: Bool) -> T {
      sampleTrack(
        spec: spec, progress: progress, before: before, resting: resting, extract: extract,
        lerp: lerp) ?? resting
    }

    if paused || reduced || active == 0 || delay + active <= 0 {
      let forward = spec.fillsAfter
      let final = Self.finalDirectedProgress(spec)
      let held = CAKeyframeAnimation(keyPath: path)
      (held.duration, held.fillMode, held.isRemovedOnCompletion) = (0.0001, .both, false)
      if paused {
        guard let p = Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity) else {
          return
        }
        held.values = Array(
          repeating: encode(sample(p, before: spec.beforeFlag(at: elapsed, earliest: -.infinity))),
          count: 2
        )
      } else if !reduced && active == 0 && delay > 0 {
        let before =
          Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity).map {
            sample($0, before: spec.beforeFlag(at: elapsed, earliest: -.infinity))
          } ?? resting
        (held.calculationMode, held.keyTimes) = (.discrete, [0, 1])
        held.values = [before, forward ? sample(final, before: spec.finalBefore) : resting].map(
          encode)
        (held.duration, held.beginTime, held.isRemovedOnCompletion) = (delay, now, !forward)
        observe(held)
      } else {
        guard forward && active.isFinite else { return }
        let value = sample(final, before: spec.finalBefore)
        guard value != resting else { return }
        held.values = [value, value].map(encode)
      }
      return add(held, key: key)
    }
    guard
      let raw = buildTrack(
        spec: spec, reverse: spec.direction == 1 || spec.direction == 3, delayed: delay > 0,
        resting: resting, extract: extract, lerp: lerp)
    else { return }
    let frames = adapt(raw)
    let (anim, _) = makeAppleKeyframe(
      spec, path, frames.times, frames.values.map(encode), frames.timings, layer, delay, exit,
      now: now)
    if delay == 0 { anim.beginTime = now }
    #if MAC_EXITS
      if let first, delay > 0, !spec.fillsBefore {
        // Backwards fill would show the first jump of steps(start) during the delay.
        let hold = CAKeyframeAnimation(keyPath: path)
        hold.beginTime = now
        hold.duration = delay
        hold.values = [first, first].map(encode)
        add(hold, key: key + ".hold")
      }
    #endif
    // Core Animation fills a stepped track with the last held interval.
    // CSS samples the endpoint, which can be on the other side of a jump.
    if !exit && !spec.infinite && spec.fillsAfter
      && spec.stops.contains(where: {
        if case .steps = $0.easing ?? spec.easing { return true }
        return false
      })
    {
      // Additive transforms would compose if both tracks owned the endpoint.
      let end = anim.beginTime + active
      anim.repeatCount = 0
      anim.repeatDuration = end.nextDown - anim.beginTime
      anim.fillMode = spec.fillsBefore ? .backwards : .removed
      anim.isRemovedOnCompletion = true
      let value = sample(Self.finalDirectedProgress(spec), before: spec.finalBefore)
      let fill = CAKeyframeAnimation(keyPath: path)
      fill.beginTime = end
      fill.values = [value, value].map(encode)
      fill.duration = 0.0001
      fill.fillMode = .forwards
      fill.isRemovedOnCompletion = false
      add(fill, key: key + ".fill")
    }
    observe(anim)
    add(anim, key: key)
  }

  #if MAC_EXITS
    // A negative delay has already consumed part of the entrance.
    private static func resumeOffset(_ spec: MotionAnimSpec) -> Float {
      guard spec.delayMs < 0, spec.durationMs > -spec.delayMs else { return 0 }
      return -spec.delayMs / spec.durationMs
    }

    final class Turn {
      let specs: [MotionAnimSpec]
      let remaining: [Channel: Double]
      var returns: [Channel: (duration: Double, easing: MotionEasingSpec)] = [:]
      let start: Double
      let resume: Bool
      var scalesAxes: Bool
      let elapsed: Double
      let shown: MotionStopSpec
      var exits, entries: Channels

      // A new writer supersedes only the property it takes over.
      func update(_ old: [MotionAnimSpec], _ enter: [MotionAnimSpec]) {
        let next = Channels(enter, atTurn: resume)
        for channel: WritableKeyPath<Channels, Int?> in [
          \.opacity, \.translate, \.scale, \.rotate, \.background,
        ] {
          let before = entries[keyPath: channel]
          let after = next[keyPath: channel]
          if before != after || before.map({ old[$0] != enter[$0] }) == true {
            exits[keyPath: channel] = nil
            returns[channel] = nil
          }
        }
        if exits.scale == nil { scalesAxes = false }
        entries = next
      }

      @MainActor init?(
        _ departure: Departure, _ enter: [MotionAnimSpec], _ player: MacFades,
        _ now: Double, resume: Bool
      ) {
        guard let b = departure.basis, let parent = departure.superlayer else { return nil }
        let time = parent.convertTime(CACurrentMediaTime(), from: nil) - departure.start
        let writers = Channels(departure.specs)
        // The matrix includes the offsets that centre a turn and a scale. Sample each
        // component on the picture's clock so those offsets are applied only once.
        func take(_ i: Int?, _ rest: Float, _ value: (MotionStopSpec) -> Float?) -> Float {
          guard let i else { return rest }
          let spec = departure.specs[i]
          // Core Animation holds a finished exit until its longest sibling ends.
          let progress =
            MacFades.directedProgress(spec, atLocalTime: time, earliest: -.infinity)
            ?? (time >= Double(spec.delayMs) / 1000 ? MacFades.finalDirectedProgress(spec) : nil)
          guard let progress else { return rest }
          return player.sampleTrack(
            spec: spec, progress: progress,
            before: spec.beforeFlag(at: time, earliest: -.infinity), resting: rest,
            extract: value, lerp: { $0 + ($1 - $0) * Float($2) }) ?? rest
        }
        specs = departure.specs
        remaining = departure.remaining
        start = now
        self.resume = resume
        scalesAxes = writers.scale.map { departure.specs[$0].scalesAxes || b.scaleY != nil } == true
        elapsed = time
        exits = writers
        let x = take(writers.translate, b.x) { $0.translate.map { $0.0 + $0.2 * b.w } }
        let y = take(writers.translate, b.y) { $0.translate.map { $0.1 + $0.3 * b.h } }
        let live = departure.presentation() ?? departure
        let color = writers.background.map { _ in MacFades.rgba(live.sublayers?.first ?? live) }
        shown = MotionStopSpec(
          offset: 0, easing: nil, opacity: live.opacity,
          translate: (x, y, 0, 0),
          scale: SIMD2(
            take(writers.scale, b.scale) { $0.scale?.x },
            take(writers.scale, b.scaleY ?? b.scale) { $0.scale?.y }),
          rotate: take(writers.rotate, b.angle) { $0.rotate }, background: color.map { ($0, $0) })
        entries = Channels(enter, atTurn: resume)
      }

      func resumes(_ channel: Channel, _ spec: MotionAnimSpec) -> Bool {
        resume && exits[keyPath: channel] != nil && spec.direction == 0 && spec.iterations == 1
          && !spec.infinite && !spec.paused && spec.transforms.isEmpty
      }

      func duration<T>(_ spec: MotionAnimSpec, _ channel: Channel, _ track: Track<T>) -> Double {
        if let clock = returns[channel] { return clock.duration }
        let delay = Double(spec.delayMs) / 1000
        let opening = spec.stops.last { $0.offset == 0 && track.value($0) != nil }
        let held = spec.fillsBefore && opening != nil
        let played = max(0, elapsed - (held ? min(0, delay) : delay))
        let duration = min(Double(spec.durationMs) / 1000, played + (remaining[channel] ?? 0))
        returns[channel] = (duration, opening?.easing ?? spec.easing)
        return duration
      }
    }

    // Only the image outlives the view. An exiting card neither receives
    // events nor remains in AppKit's accessibility tree.
    private func depart(
      _ view: NSView, _ source: CALayer, _ fill: CALayer, _ specs: [MotionAnimSpec], _ wire: String,
      _ b: Basis,
      _ pose: Pose?, _ turn: Turn?, scale: CGFloat, finish: @autoclosure () -> (Bool) -> Void
    ) {
      let visible = specs.contains {
        Double($0.durationMs) * Double($0.iterations) + Double($0.delayMs) > 0
      }
      let live = source.presentation() ?? source
      let bounds = source.bounds
      guard visible, let parent = source.superlayer, !bounds.isEmpty else { return }
      let factor = min(scale, 2048 / max(bounds.width, bounds.height))
      guard
        let context = macBitmapContext(
          Int(ceil(bounds.width * factor)), Int(ceil(bounds.height * factor)))
      else { return }
      let ghost = Departure()
      ghost.name = "exact.exit"
      // Before the first frame the model position has no additive scale offset.
      let correction = live === source ? .zero : pose?.correction ?? .zero
      ghost.position = CGPoint(x: live.position.x - correction.x, y: live.position.y - correction.y)
      ghost.anchorPoint = live.anchorPoint
      ghost.bounds = live.bounds
      ghost.transform = pose.map { CATransform3DMakeAffineTransform($0.matrix) } ?? live.transform
      ghost.zPosition = live.zPosition
      ghost.opacity = live.opacity
      ghost.contentsScale = factor
      // AppKit can flip an ancestor alone. Match the source's effective
      // coordinates when drawing into the bottom-up bitmap context.
      let flipped = source.contentsAreFlipped()
      if flipped { context.translateBy(x: 0, y: CGFloat(context.height)) }
      context.scaleBy(x: factor, y: flipped ? -factor : factor)
      context.translateBy(x: -bounds.origin.x, y: -bounds.origin.y)
      let alpha = source.opacity
      source.opacity = 1
      var backdrop: CALayer?
      var picture: CALayer = ghost
      var basis = pose?.basis ?? b.shown(live.affineTransform())
      if macFillKeyframes, Channels(specs).background != nil {
        // Finish pending appearance changes before taking the fill off the box.
        if let box = view as? SceneBoxView { box.updateLayer(animatingFill: true) }
        let shape = fill as? CAShapeLayer
        let saved = shape?.fillColor ?? fill.backgroundColor
        let displayed = fill.presentation() ?? fill
        basis.background = Self.rgba(displayed)
        let frame = source.convert(fill.bounds, from: fill)
        if shape != nil || frame != bounds || fill.mask != nil {
          // Keep the fill's outline off the captured borders and children.
          let ink = shape == nil ? CALayer() : CAShapeLayer()
          ink.frame = frame
          if let mask = fill.mask as? CAShapeLayer {
            let clip = CAShapeLayer()
            clip.frame = mask.frame
            clip.path = mask.path
            ink.mask = clip
          }
          ghost.addSublayer(ink)
          backdrop = ink
          picture = CALayer()
          picture.frame = bounds
          picture.contentsScale = factor
          ghost.addSublayer(picture)
        }
        let target = backdrop ?? ghost
        if let outline = target as? CAShapeLayer {
          outline.path = shape?.path
          outline.fillColor = packedCGColor(basis.background)
        } else {
          target.backgroundColor = packedCGColor(basis.background)
          target.cornerRadius = fill.cornerRadius
          target.cornerCurve = fill.cornerCurve
        }
        if let shape { shape.fillColor = nil } else { fill.backgroundColor = nil }
        // AppKit can repaint a clipped label during capture, even after displayIfNeeded.
        if let label = (view as? SceneLinkTextView)?.textView ?? (view as? SceneTextView) {
          label.withoutTextBackground { source.render(in: context) }
        } else {
          source.render(in: context)
        }
        if let shape { shape.fillColor = saved } else { fill.backgroundColor = saved }
      } else {
        source.render(in: context)
      }
      source.opacity = alpha
      guard let image = context.makeImage() else { return }
      picture.contents = image
      parent.insertSublayer(ghost, above: source)
      CATransaction.begin()
      let finish = finish()
      ghost.cancel = { finish(false) }
      let now = parent.convertTime(CACurrentMediaTime(), from: nil)
      if let turn {
        ghost.remaining = turn.returns.mapValues { max(0, turn.start + $0.duration - now) }
      }
      ghost.start = now
      ghost.address = MotionWire.decode(wire)?.exitAddress
      ghost.specs = specs
      ghost.basis = basis
      CATransaction.setCompletionBlock { [weak ghost] in
        ghost?.removeFromSuperlayer()
        finish(true)
      }
      play(specs, ghost, basis, now, fill: backdrop)
      CATransaction.commit()
    }
  #else
    enum Turn {
      var scalesAxes: Bool { false }
    }
  #endif
}

@inline(__always) private func macExitResult<T>(_: T, _: UInt32) -> (Bool) -> Void { { _ in } }
@inline(__always) private func watchesEntries<T>(_: T) -> Bool { false }
@inline(__always) private func watchEntry<T>(
  _: T, _: UInt32, _: CAAnimation?, _: String, _: Bool
) {}
