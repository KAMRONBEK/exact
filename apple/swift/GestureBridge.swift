import ObjectiveC.runtime
import UIKit
import UIKit.UIGestureRecognizerSubclass

@MainActor
private func resizeHeightDrag(_ layer: CALayer, to height: CGFloat, pinnedBottom: Bool) {
  guard layer.bounds.height != height else { return }
  func fixedEdge() -> CGPoint {
    let bounds = layer.bounds
    let point = CGPoint(x: bounds.midX, y: pinnedBottom ? bounds.maxY : bounds.minY)
    return layer.convert(point, to: layer.superlayer)
  }
  let before = fixedEdge()
  layer.bounds.size.height = height
  let after = fixedEdge()
  layer.position = CGPoint(
    x: layer.position.x + before.x - after.x, y: layer.position.y + before.y - after.y)
}

@MainActor @inline(__always) private func isGlassContact(_: some UIControl) -> Bool { false }
@MainActor private func cancelFoldAnimations(_: some UIView, _: CALayer, verticalOnly: Bool) {}
@MainActor private func syncFoldGestureDrag(_: some AnyObject, _: AnyObject, height: CGFloat) {}
@MainActor private func cancelFoldGestureHeight(_: some AnyObject, _: UIView, _: CALayer?) {}
@MainActor private func clearFoldGestureDrag(_: some AnyObject, _: AnyObject) {}
@MainActor private func syncFoldHeightDrag(
  _: some AnyObject, node: UInt32, view: UIView?, active: Bool
) {}

@inline(__always) private func gestureEnded<T>(_: T, _: UInt64?) {}
@inline(__always) private func gestureStarted<T>(_: T, _: UInt64, _: UInt32, _: UInt32, _: Bool) {}

private let gestureSessionAssocKey = UnsafeRawPointer(bitPattern: 0x6578_6773)!

@MainActor
private final class GestureDisplayLinkProxy: NSObject {
  weak var owner: GestureSessionHost?
  init(_ owner: GestureSessionHost) { self.owner = owner }
  @objc func step(_ link: CADisplayLink) { owner?.tickDisplayLink(link) }
}

/// Session-scoped native gesture host shared by all gesture views in one `SessionView` (`LLP 1215.002` D2, P12).
@MainActor
final class GestureSessionHost {
  private(set) var raw: UnsafeMutableRawPointer?
  private var bridges: [UInt64: ExactGestureBridge] = [:]
  private var photoHandles: [ExactGestureBridge] = []
  fileprivate struct Contact {
    let id: UInt32
    let owner: ObjectIdentifier
    weak var target: ExactGestureBridge?
    weak var origin: UIView?
  }
  private var touches: [ObjectIdentifier: Contact] = [:]
  private var nextTouchId: UInt32 = 1
  private var pinches = PinchFrames()
  private var displayLink: CADisplayLink?
  private var deadlineTimer: Timer?
  let onCommit: ((UInt64, UInt32, String) -> Void)?
  weak var sessionView: SessionView?
  /// The buttons around touched elements, by touch. UIKit gives a control no touch that lands on a
  /// view with a gesture inside it, so the bridge follows the touch and presses the button.
  private var outer:
    [ObjectIdentifier: (button: UIControl, bridge: ExactGestureBridge, start: CGPoint)] = [:]
  var reorder = ReorderState()

  private init(_ host: SessionView) {
    sessionView = host
    onCommit = host.gestureCommit
    raw = exact_gesture_session_create()
    NotificationCenter.default.addObserver(
      self, selector: #selector(motionChanged),
      name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
    motionChanged()
  }

  @objc private func motionChanged() {
    guard let raw else { return }
    let still = UIAccessibility.isReduceMotionEnabled
    exact_gesture_set_still(raw, still)
    if still && displayLink != nil { display(at: CACurrentMediaTime()) }
  }

  static func installed(_ host: SessionView) -> GestureSessionHost? {
    objc_getAssociatedObject(host, gestureSessionAssocKey) as? GestureSessionHost
  }

  static func forHost(_ host: SessionView) -> GestureSessionHost {
    if let existing = installed(host) { return existing }
    let created = GestureSessionHost(host)
    objc_setAssociatedObject(
      host, gestureSessionAssocKey, created, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return created
  }

  static func closeHost(_ host: SessionView) {
    guard let session = installed(host) else { return }
    session.close()
    objc_setAssociatedObject(host, gestureSessionAssocKey, nil, .OBJC_ASSOCIATION_ASSIGN)
  }

  func register(_ bridge: ExactGestureBridge) {
    bridges[bridge.nodeId] = bridge
    if bridge.targetDepth != 0 { photoHandles.append(bridge) }
  }

  static func sample(in view: SessionView, for id: UInt32) -> ExactGestureBridge.Sample? {
    guard let bridge = installed(view)?.bridges[UInt64(id)], bridge.targetDepth == 0
    else { return nil }
    return bridge.sample(now: CACurrentMediaTime())
  }

  private func handle(for target: UIView) -> ExactGestureBridge? {
    photoHandles.first { $0.photo === target }
  }

  static func photo(in host: SessionView, for id: UInt32) -> UIView? {
    guard let target = host.views[id] else { return nil }
    return installed(host)?.handle(for: target)?.photo
  }

  // A revision can change the timing alone and go straight to the transform presenter.
  fileprivate static func applyTransform(_ row: ExactSceneTransform, in host: SessionView) -> Bool {
    guard let session = installed(host) else { return false }
    if let bridge = session.bridges[UInt64(row.node)], bridge.targetDepth == 0 {
      bridge.applyTiming(row)
      return true
    }
    guard let view = host.views[row.node], let handle = session.handle(for: view)
    else { return false }
    handle.syncPhoto(in: host)
    return true
  }

  func unregister(_ bridge: ExactGestureBridge, replacing: Bool) {
    if bridges[bridge.nodeId] === bridge { bridges.removeValue(forKey: bridge.nodeId) }
    if bridge.targetDepth != 0 { photoHandles.removeAll { $0 === bridge } }
    gestureEnded(self, bridge.nodeId)
    if let raw {
      if replacing {
        exact_gesture_unregister_node(raw, bridge.nodeId)
      } else {
        exact_gesture_detach_node(raw, bridge.nodeId)
      }
    }
    if bridge.measuresPinch {
      pinches.remove(bridge.nodeId)
      // Detach can itself cancel a pinch. Post after the scene revision has finished.
      for (node, wire, value) in gestureCommits() {
        let id = UInt32(node)
        guard let generation = sessionView?.snapshot?.node(id)?.generation else { continue }
        DispatchQueue.main.async { [weak self] in
          guard let self, sessionView?.snapshot?.node(id)?.generation == generation else { return }
          deliver(node, wire, value)
        }
      }
    }
    if bridges.isEmpty && reorder.isEmpty { setDisplayLink(false) }
  }

  fileprivate func claimTouch(_ touch: UITouch, owner: ExactGestureBridge, down: Bool) -> Contact? {
    let (key, ownerKey) = (ObjectIdentifier(touch), ObjectIdentifier(owner))
    if let held = touches[key] { return held.owner == ownerKey ? held : nil }
    guard down, let target = owner.target(for: touch) else { return nil }
    let held = Contact(id: nextTouchId, owner: ownerKey, target: target, origin: touch.view)
    touches[key] = held
    nextTouchId &+= 1
    return held
  }

  /// Cancel the button under each contact that `bridge` measures or presses.
  fileprivate func cancelPresses(_ bridge: ExactGestureBridge) {
    for held in touches.values
    where held.owner == ObjectIdentifier(bridge) || held.target === bridge {
      if let origin = held.origin { bridge.cancelPress(from: origin) }
    }
  }

  func releaseTouch(_ touch: UITouch) {
    touches.removeValue(forKey: ObjectIdentifier(touch))
  }
  func releaseTouches(ownedBy owner: ExactGestureBridge, cancelAt now: Double) {
    for (key, held) in touches where held.owner == ObjectIdentifier(owner) {
      if let raw {
        _ = exact_gesture_step_pointer(raw, held.id, 3, 0, 0, now, .infinity, .infinity, nil, 0)
      }
      touches.removeValue(forKey: key)
    }
  }
  func owns(_ touch: UITouch, _ owner: ExactGestureBridge) -> Bool {
    touches[ObjectIdentifier(touch)]?.owner == ObjectIdentifier(owner)
  }
  func hasActiveTouches(for owner: ExactGestureBridge) -> Bool {
    touches.values.contains { $0.owner == ObjectIdentifier(owner) }
  }

  func holdOuter(_ button: UIControl, _ touch: UITouch, by bridge: ExactGestureBridge) {
    // Two gestures inside each other get the same touch. The first of them holds the button.
    guard outer[ObjectIdentifier(touch)]?.button !== button else { return }
    releaseOuter(button)
    outer[ObjectIdentifier(touch)] = (button, bridge, touch.location(in: nil))
    button.isHighlighted = true
    button.sendActions(for: .touchDown)
  }

  /// `holder` is the button or the bridge that holds it.
  func releaseOuter(_ holder: AnyObject) {
    for (touch, held) in outer where holder === held.button || holder === held.bridge {
      outer[touch] = nil
      held.button.isHighlighted = false
      held.button.sendActions(for: .touchCancel)
    }
  }

  func followOuter(_ touches: Set<UITouch>, _ event: UIEvent) {
    for touch in touches {
      guard let (button, _, start) = outer[ObjectIdentifier(touch)] else { continue }
      let scrolls = sequence(first: button as UIView, next: \.superview)
        .compactMap { $0 as? UIScrollView }
      let point = touch.location(in: nil)
      // `ScrollPressTracking` has the same limit.
      if scrolls.contains(where: \.isDragging)
        || !scrolls.isEmpty && hypot(point.x - start.x, point.y - start.y) > 22
      {
        releaseOuter(button)
        continue
      }
      let inside = button.point(inside: touch.location(in: button), with: event)
      guard inside != button.isHighlighted else { continue }
      button.isHighlighted = inside
      button.sendActions(for: inside ? .touchDragEnter : .touchDragExit)
    }
  }

  func pressOuter(_ touches: Set<UITouch>, _ event: UIEvent) {
    followOuter(touches, event)
    for touch in touches {
      guard let (button, _, _) = outer[ObjectIdentifier(touch)] else { continue }
      guard button.isHighlighted, button.isEnabled, button.isUserInteractionEnabled,
        button.window != nil
      else {
        releaseOuter(button)
        continue
      }
      outer[ObjectIdentifier(touch)] = nil
      button.isHighlighted = false
      for target in button.allTargets.map(\.base) {
        for action in button.actions(forTarget: target, forControlEvent: .touchUpInside) ?? [] {
          button.sendAction(Selector(action), to: target, for: event)
        }
      }
    }
  }

  func setDisplayLink(_ active: Bool) {
    if active {
      guard displayLink == nil else { return }
      let link = CADisplayLink(
        target: GestureDisplayLinkProxy(self), selector: #selector(GestureDisplayLinkProxy.step(_:))
      )
      link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
      link.add(to: .main, forMode: .common)
      displayLink = link
    } else {
      displayLink?.invalidate()
      displayLink = nil
    }
  }

  fileprivate func tickDisplayLink(_ link: CADisplayLink) {
    guard raw != nil else { return setDisplayLink(false) }
    flushPinches()
    display(at: link.timestamp)
  }

  func display(at time: Double) {
    setDisplayLink(sampleBridges(time, active: tickReorder(time)))
    gestureEnded(self, nil)
  }

  private func sampleBridges(_ time: Double, active: Bool) -> Bool {
    bridges.values.reduce(active) { $1.sampleAndApply(now: time) || $0 }
  }

  func playHaptic(_ kind: UInt32, in view: SessionView, swipe _: Bool) {
    playGestureHaptic(kind, in: view)
  }

  private func flushPinches() {
    for (node, value) in pinches.take() {
      onCommit?(node, SceneNativeEvent.pinch.rawValue, value)
    }
  }

  func drainCommits() {
    guard raw != nil, onCommit != nil else { return }
    for (node, wire, payload) in gestureCommits() { deliver(node, wire, payload) }
  }

  private func deliver(_ node: UInt64, _ wire: UInt32, _ payload: String) {
    if let event = SceneNativeEvent(rawValue: wire),
      event == .longpress || event == .swipeleft || event == .swiperight,
      let target = bridges[node]
    {
      cancelPresses(target)
      // A swipe commits after its contact is gone.
      target.cancelPress()
    }
    if pinches.update(node, wire, payload, bridges[node]?.view) {
      setDisplayLink(true)
    } else {
      onCommit?(node, wire, payload)
    }
  }

  func reconcilePhoto(_ node: UInt64) {
    guard let bridge = bridges[node], let id = UInt32(exactly: node),
      let generation = sessionView?.snapshot?.node(id)?.generation
    else { return }
    // Queue behind runPosted. A release can keep the same authored transform,
    // in which case the scene delta has no style change for this bridge.
    DispatchQueue.main.async { [weak self, weak bridge] in
      guard let self, let bridge, self.bridges[node] === bridge, let host = self.sessionView,
        let view = bridge.view, host.views[id] === view,
        host.snapshot?.node(id)?.generation == generation, !self.hasActiveTouches(for: bridge)
      else { return }
      guard bridge.targetDepth == 0 else { return bridge.syncPhoto(in: host) }
      host.gestureFace(id)
    }
  }

  func observe(
    _ id: UInt64, mask: UInt32, values: [(Float, Float)], at time: Double?, target: UInt32? = nil
  ) {
    guard let raw else { return }
    for (i, pair) in values.enumerated() where mask & (1 << i) != 0 {
      let active = exact_gesture_observe_style(
        raw, id, UInt32(i), Double(pair.0), Double(pair.1), time ?? 0)
      if time != nil && active {
        let skipped = finishGestureStyle(sessionView, raw, id, UInt32(i))
        gestureStarted(self, id, UInt32(i), target ?? UInt32(id), skipped)
        if !skipped { setDisplayLink(true) }
      }
    }
  }

  func scheduleDeadline(now: Double) {
    deadlineTimer?.invalidate()
    deadlineTimer = nil
    guard let raw else { return }
    let deadline = exact_gesture_next_deadline(raw)
    guard deadline >= 0 else { return }
    deadlineTimer = Timer.scheduledTimer(
      withTimeInterval: max(0.001, deadline - now), repeats: false
    ) {
      [weak self] _ in
      MainActor.assumeIsolated { self?.fireDeadline(at: deadline) }
    }
  }

  private func fireDeadline(at target: Double) {
    deadlineTimer = nil
    guard let raw else { return }
    _ = exact_gesture_advance(raw, target)
    drainHaptics()
    drainCommits()
    if sampleBridges(target, active: applyReorderVisuals(now: target)) { setDisplayLink(true) }
    scheduleDeadline(now: target)
  }

  fileprivate func noAnim(_ body: () -> Void) {
    // A per-view commit can display a gesture before the rest of its frame.
    let previous = CATransaction.disableActions()
    CATransaction.setDisableActions(true)
    defer { CATransaction.setDisableActions(previous) }
    body()
  }

  func resetRecycledRow(_ view: UIView) {
    ExactGestureBridge.detach(view)
    resetGrip(on: view)
    (view.transform, view.alpha, view.accessibilityCustomActions) = (.identity, 1, nil)
  }

  func syncReorder(in sv: SessionView) {
    for bridge in photoHandles { bridge.syncPhoto(in: sv) }
    syncGrips(in: sv)
  }

  func close() {
    NotificationCenter.default.removeObserver(self)
    deadlineTimer?.invalidate()
    deadlineTimer = nil
    setDisplayLink(false)
    closeReorder()
    bridges.removeAll()
    photoHandles.removeAll()
    touches.removeAll()
    outer.removeAll()
    guard let ptr = raw else { return }
    raw = nil
    exact_gesture_session_free(ptr)
  }

  deinit {
    deadlineTimer?.invalidate()
    displayLink?.invalidate()
    if let ptr = raw { exact_gesture_session_free(ptr) }
  }
}

/// Hybrid UIKit shell over session-scoped Rust `AppleGestureSession` (`LLP 1215.002` D2, P9, P12).
@MainActor
final class ExactGestureBridge: UIGestureRecognizer, UIGestureRecognizerDelegate {
  private let hostSession: GestureSessionHost
  let nodeId: UInt64
  private(set) var dsl: String
  fileprivate var measuresPinch: Bool { pinchesEnabled && registration.pinch }
  private var registration = ExactGestureRegistration()
  private var lastTime: Double = 0
  private var currentTy: Double = 0
  private var dragOriginCenter: CGPoint?
  private weak var pressOrigin: UIView?
  private weak var handoffScroll: UIScrollView?
  private var handoffLastY: Double = 0
  private var handoffConsumedY: Double = 0
  private var handoffLockedOffset: CGFloat = 0
  private var handoffSheetOwns: Bool = false
  fileprivate var targetDepth: UInt32 = 0
  private var authoredMask: UInt32 = 0
  fileprivate weak var photo: UIView?
  private var geometry: [Double]?
  private var visual: UIView? { targetDepth == 0 ? view : photo }

  fileprivate func applyTiming(_ row: ExactSceneTransform?) {
    guard var row, row.transitions & (1 | 4 | 128) != 0, let raw = hostSession.raw else { return }
    precondition(exact_gesture_set_transitions(raw, nodeId, &row))
    if row.scale_timing.curve == .max { sampleAndApply(now: max(lastTime, CACurrentMediaTime())) }
  }

  fileprivate func syncPhoto(in host: SessionView) {
    guard let snap = host.snapshot, let id = dragTarget(host, nodeId, targetDepth),
      let target = host.views[id], let image = snap.node(id),
      let parent = UInt32(exactly: snap.parent(id)), let clip = snap.node(parent),
      let handle = snap.node(UInt32(nodeId))
    else { return }
    if photo !== target { geometry = nil }
    photo = target
    paintLayer = host.reorderPaintLayer(id)
    let transform: ExactSceneTransform? = snap.row(id, .transform)
    applyTiming(transform)
    let now = max(lastTime, CACurrentMediaTime())
    hostSession.observe(
      nodeId, mask: 3,
      values: [(transform?.tx ?? 0, transform?.ty ?? 0), (transform?.scale ?? 1, 0)],
      at: now, target: id)
    sampleAndApply(now: now)
    let size = [Double(clip.width), Double(clip.height), Double(image.width), Double(image.height)]
    guard size != geometry else { return }
    geometry = size
    // Applying a revision cannot re-enter the input path. Coalesce resizes
    // and reject callbacks from recycled handles before delivering the fact.
    let generation = handle.generation
    DispatchQueue.main.async { [weak self, weak host] in
      guard let self, let host, self.geometry == size, self.view != nil,
        host.views[UInt32(self.nodeId)] === self.view,
        host.snapshot?.node(UInt32(self.nodeId))?.generation == generation
      else { return }
      self.hostSession.onCommit?(
        self.nodeId, SceneNativeEvent.transformgeometry.rawValue,
        size.map { String($0) }.joined(separator: ","))
    }
  }
  weak var paintLayer: CALayer?

  private init(nodeId: UInt64, dsl: String, session: GestureSessionHost) {
    self.nodeId = nodeId
    self.dsl = dsl
    hostSession = session
    super.init(target: nil, action: nil)
    if let raw = hostSession.raw {
      var copy = dsl
      registration = copy.withUTF8 {
        exact_gesture_register_dsl(raw, nodeId, $0.baseAddress, $0.count)
      }
    }
    delegate = self
    cancelsTouchesInView = false
  }

  static func sync(_ view: UIView, in host: SessionView, row: ExactSceneGesture, dsl: String) {
    let session = GestureSessionHost.forHost(host)
    let id = UInt64(row.node)
    let depth = row.target_depth
    let recognizers = (view.gestureRecognizers ?? []).filter {
      $0 is ExactHeightDrag || $0 is ExactGestureBridge
    }
    let only = recognizers.count == 1 ? recognizers.first : nil
    if depth != 0 && dsl.isEmpty {
      if let pan = only as? ExactHeightDrag, pan.session === session, pan.node == id,
        pan.depth == depth
      {
        return
      }
      detach(view)
      return view.addGestureRecognizer(ExactHeightDrag(session, id, depth))
    }
    let current = (only as? ExactGestureBridge).flatMap {
      $0.hostSession === session && $0.nodeId == id && $0.targetDepth == depth ? $0 : nil
    }
    // Restore a removed property once. Always sending identity would undo a
    // photo's unbound twist. Height has no initial value in the gesture engine.
    let authoredMask = row.style_mask & 15
    let mask = row.style_mask | (current?.authoredMask ?? 0)
    let values: [(Float, Float)] =
      mask == 0
      ? []
      : [
        (row.tx, row.ty), (row.scale, .zero), (row.rotate, .zero), (row.opacity, .zero),
        (row.height, .zero),
      ]
    let bridge: ExactGestureBridge
    if let current, session.retune(id, from: current.dsl, to: dsl) {
      current.dsl = dsl
      bridge = current
    } else {
      if let current {
        current.close(replacing: true)
        view.removeGestureRecognizer(current)
      } else {
        detach(view)
      }
      view.isMultipleTouchEnabled = true
      // Seed the pose before registration installs the spring for later edits.
      if depth == 0 {
        session.observe(id, mask: authoredMask, values: values, at: nil)
      } else if let target = dragTarget(host, id, depth),
        let transform: ExactSceneTransform = host.snapshot?.row(target, .transform)
      {
        session.observe(
          id, mask: 3, values: [(transform.tx, transform.ty), (transform.scale, 0)], at: nil)
      }
      bridge = ExactGestureBridge(nodeId: id, dsl: dsl, session: session)
      bridge.targetDepth = depth
      session.register(bridge)
      view.addGestureRecognizer(bridge)
    }
    guard depth == 0 else { return }
    bridge.authoredMask = authoredMask
    bridge.paintLayer = host.reorderPaintLayer(row.node)
    bridge.applyTiming(host.snapshot?.row(row.node, .transform))
    guard mask != 0 || current != nil && current !== bridge else { return }
    let now = max(bridge.lastTime, CACurrentMediaTime())
    session.observe(id, mask: mask, values: values, at: now)
    if bridge.sampleAndApply(now: now) { session.setDisplayLink(true) }
  }

  static func detach(_ view: UIView, returningTo host: SessionView? = nil) {
    for case let pan as ExactHeightDrag in view.gestureRecognizers ?? [] {
      pan.cancelHold()
      view.removeGestureRecognizer(pan)
    }
    for case let bridge as ExactGestureBridge in view.gestureRecognizers ?? [] {
      bridge.close(returningTo: host)
      view.removeGestureRecognizer(bridge)
    }
  }

  private func setVisual(_ transform: CATransform3D?, alpha: CGFloat) {
    hostSession.noAnim {
      if let transform {
        visual?.layer.transform = transform
        paintLayer?.transform = transform
      }
      guard targetDepth == 0 else { return }
      if let transform { syncGestureShadow(hostSession, nodeId, transform) }
      if let view, abs(view.alpha - alpha) > 1e-4 { view.alpha = alpha }
      paintLayer?.opacity = Float(alpha)
    }
  }

  func close(returningTo host: SessionView? = nil, replacing: Bool = false) {
    clearFoldGestureDrag(hostSession, self)
    (handoffScroll, dragOriginCenter) = (nil, nil)
    let id = UInt32(nodeId)
    // Style may have created or recycled the paint layer earlier in this revision.
    if targetDepth == 0, let owner = hostSession.sessionView, let view {
      paintLayer = owner.views[id] === view ? owner.reorderPaintLayer(id) : nil
    }
    // A live box applies its matrix later in this revision. Resetting opacity
    // to one in the meantime would expose a fully opaque frame.
    let snapshot = targetDepth == 0 ? host?.snapshot : nil
    let box: ExactSceneTransform? = snapshot?.row(id, .transform)
    let effect: ExactSceneEffect? = snapshot?.row(id, .effect)
    setVisual(box == nil ? CATransform3DIdentity : nil, alpha: CGFloat(effect?.opacity ?? 1))
    hostSession.releaseOuter(self)
    hostSession.releaseTouches(ownedBy: self, cancelAt: max(lastTime, CACurrentMediaTime()))
    hostSession.unregister(self, replacing: replacing)
  }

  struct Sample {
    let offset: CGPoint
    let scale: CGFloat
    let angle: CGFloat
    let alpha: CGFloat
    let height: CGFloat
    let active: Bool
  }

  fileprivate func sample(now: Double) -> Sample? {
    guard let raw = hostSession.raw, view != nil else { return nil }
    var vals = [Double](repeating: 0.0, count: 6)
    let active = exact_gesture_sample_transform(raw, nodeId, now, &vals)
    currentTy = vals[1]
    return Sample(
      offset: CGPoint(x: vals[0], y: vals[1]), scale: CGFloat(vals[2]),
      angle: CGFloat(vals[3]), alpha: CGFloat(min(1.0, max(0.0, vals[4]))),
      height: CGFloat(vals[5]), active: active
    )
  }

  @discardableResult
  fileprivate func sampleAndApply(now: Double) -> Bool {
    guard let pose = sample(now: now) else { return false }
    if targetDepth == 0 {
      followDragTimeline(hostSession.sessionView, nodeId, pose.offset)
    } else if let target = visual, let id = UInt32(exactly: target.tag),
      let host = hostSession.sessionView, host.views[id] === target
    {
      followDragTimeline(host, UInt64(id), pose.offset)
    }
    if targetDepth == 0,
      let (matrix, alpha) = gestureMotionVisual(hostSession.sessionView, nodeId, pose)
    {
      setVisual(matrix, alpha: alpha)
    } else {
      let transform = CGAffineTransform(translationX: pose.offset.x, y: pose.offset.y)
        .rotated(by: pose.angle * .pi / 180.0)
        .scaledBy(x: pose.scale, y: pose.scale)
      setVisual(CATransform3DMakeAffineTransform(transform), alpha: pose.alpha)
    }
    syncFoldGestureDrag(hostSession, self, height: pose.height)
    if let view, pose.height.isFinite, pose.height >= 0, pose.height != view.bounds.height {
      let offset = (pose.height - view.bounds.height) / 2
      hostSession.noAnim {
        let paint = paintLayer
        cancelFoldGestureHeight(hostSession, view, paint)
        view.bounds.size.height = pose.height
        view.center.y += offset
        paint?.bounds.size.height = pose.height
        paint?.position.y += offset
      }
    }
    return pose.active
  }

  func forEachBridge(_ visit: (ExactGestureBridge) -> Void) {
    visit(self)
    var parent = view?.superview
    while let ancestor = parent {
      for case let bridge as ExactGestureBridge in ancestor.gestureRecognizers ?? [] {
        visit(bridge)
      }
      parent = ancestor.superview
    }
  }

  private func edgeDistances(for point: CGPoint) -> (Double, Double) {
    guard let window = view?.window else { return (.infinity, .infinity) }
    let left = max(0.0, Double(point.x))
    let right = max(0.0, Double(window.bounds.width) - Double(point.x))
    return view?.effectiveUserInterfaceLayoutDirection == .rightToLeft
      ? (right, left) : (left, right)
  }

  /// The bridge whose press `touch` delivers when this one measures it. The photo measures both
  /// contacts. UIKit asks the views of a touch in no fixed order, so a press leaves its touch to a
  /// drag around it.
  fileprivate func target(for touch: UITouch) -> ExactGestureBridge? {
    guard let origin = touch.view else { return self }
    let drags = !registration.photo && !measuresPinch && !registration.pressOnly
    var inner: ExactGestureBridge?
    for v in sequence(first: origin, next: \.superview) {
      for case let bridge as ExactGestureBridge in v.gestureRecognizers ?? [] where bridge.isEnabled
      {
        let mine = bridge.hostSession === hostSession
        if mine && (bridge.registration.photo || bridge.measuresPinch) {
          return bridge === self ? inner ?? self : nil
        }
        guard mine && bridge.registration.pressOnly else {
          return drags ? inner ?? self : inner === self && !mine ? self : nil
        }
        if inner == nil { inner = bridge }
      }
    }
    return self
  }

  private func feed(_ touches: Set<UITouch>, phase: UInt32) {
    guard let raw = hostSession.raw else { return }
    let window = view?.window
    var latestTime: Double?
    for touch in touches {
      guard let held = hostSession.claimTouch(touch, owner: self, down: phase == 0) else {
        continue
      }
      var hit: [UInt64] = []
      if phase == 0 {
        held.target?.forEachBridge {
          hit.append($0.nodeId)
          measureKnee(raw, $0)
        }
      }
      let winPt = touch.location(in: window)
      var rawPt = winPt
      if measuresPinch {
        rawPt = touch.location(in: hostSession.sessionView)
      } else if !registration.handoff, let view = visual, let parent = view.superview {
        if phase == 0 && dragOriginCenter == nil { dragOriginCenter = view.center }
        let anchor = dragOriginCenter ?? view.center
        let p = touch.location(in: parent)
        rawPt = CGPoint(x: p.x - anchor.x, y: p.y - anchor.y)
      }
      latestTime = touch.timestamp
      lastTime = max(lastTime, touch.timestamp)
      var feedY = Double(rawPt.y)
      if registration.handoff {
        if phase == 0 {
          handoffScroll = sheetScroll(at: touch.view, within: view)
          if let scroll = handoffScroll {
            handoffLastY = feedY
            handoffConsumedY = 0
            handoffLockedOffset = max(scroll.contentOffset.y, -scroll.adjustedContentInset.top)
            handoffSheetOwns = currentTy > registration.minimum + 0.5
          }
        } else if let scroll = handoffScroll {
          if phase == 1 {
            let dy = feedY - handoffLastY
            handoffLastY = feedY
            let (topY, atTop) = scroll.panTop
            let expanded = currentTy <= registration.minimum + 0.5
            handoffSheetOwns = !expanded || (atTop && dy > 0)
            guard handoffSheetOwns else {
              handoffConsumedY += dy
              handoffLockedOffset = max(scroll.contentOffset.y, topY)
              continue
            }
            if atTop { handoffLockedOffset = topY }
            scroll.contentOffset.y = handoffLockedOffset
            scroll.panGestureRecognizer.setTranslation(.zero, in: scroll)
            feedY -= handoffConsumedY
          } else {
            if phase == 2 {
              if handoffSheetOwns { scroll.contentOffset.y = handoffLockedOffset }
              feedY -= handoffConsumedY
            }
            handoffScroll = nil
          }
        }
      }
      let (leading, trailing) = phase == 0 ? edgeDistances(for: winPt) : (.infinity, .infinity)
      if phase == 2, let root = view {
        let target = held.target ?? self
        hit = tapPositions(target.view?.isDescendant(of: root) == true ? target : self, touch)
      }
      let nextState = hit.withUnsafeBufferPointer {
        exact_gesture_step_pointer(
          raw, held.id, phase, Double(rawPt.x), feedY, touch.timestamp, leading, trailing,
          $0.baseAddress, $0.count)
      }
      // BRIDGE_TAKES_PRESS in apple/src/gestures.rs.
      if nextState & 8 != 0 {
        if registration.photo || measuresPinch {
          hostSession.cancelPresses(self)
        } else {
          cancelPress()
        }
      }
      if phase >= 2 { hostSession.releaseTouch(touch) }
      // A scroll view waits for the press that this photo delivers.
      if let target = held.target, target !== self, target.state == .possible,
        exact_gesture_node_failed(raw, target.nodeId)
      {
        target.state = .failed
      }
      applyState(nextState & 7, phase: phase)
    }
    guard let latestTime else { return }
    if phase >= 2 && !hostSession.hasActiveTouches(for: self) {
      dragOriginCenter = nil
      if state == .possible { state = .failed }
    }
    if state != .possible && state != .failed {
      if phase >= 2 && UIAccessibility.isReduceMotionEnabled {
        hostSession.display(at: latestTime)
      } else if sampleAndApply(now: latestTime) {
        hostSession.setDisplayLink(true)
      }
      hostSession.drainHaptics()
    }
    hostSession.drainCommits()
    hostSession.scheduleDeadline(now: latestTime)
  }

  /// The button under `source`, or under the first finger. It can also be this view or lie
  /// around it.
  private func button(from source: UIView? = nil) -> UIControl? {
    guard let origin = source ?? pressOrigin,
      let button = sequence(first: origin, next: \.superview).first(where: { $0 is UIControl })
        as? UIControl,
      !(button is UISlider || button is UISwitch),
      // A label and a date, time or file input are their own target.
      isGlassContact(button) || button.allTargets.contains(button)
        || button.actions(forTarget: hostSession.sessionView, forControlEvent: .touchUpInside)
          != nil
    else { return nil }
    return button
  }

  /// UIKit can still send touchUpInside after a gesture takes the contact.
  fileprivate func cancelPress(from source: UIView? = nil) {
    guard let button = button(from: source) else { return }
    hostSession.releaseOuter(button)
    if button.isTracking { button.cancelTracking(with: nil) }
  }

  private func applyState(_ code: UInt32, phase: UInt32) {
    switch code {
    case 1 where state == .possible: state = .began
    case 2 where state == .began || state == .changed: state = .changed
    case 3, 4:
      guard !hostSession.hasActiveTouches(for: self) || phase == 3 else { break }
      clearFoldGestureDrag(hostSession, self)
      if state == .began || state == .changed {
        state = code == 3 ? .ended : .cancelled
      } else if state == .possible {
        state = .failed
      }
    default: break
    }
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    // Only the first finger can press the button around a view. A view that leaves its touch to a
    // nested one is not reset.
    if event.touches(for: self)?.isSubset(of: touches) ?? true, let touch = touches.first {
      pressOrigin = touch.view
      if let view, let button = button(), button !== view, view.isDescendant(of: button),
        button.isEnabled, button.isUserInteractionEnabled,
        !button.showsMenuAsPrimaryAction
      {
        hostSession.holdOuter(button, touch, by: self)
      }
    }
    feed(touches, phase: 0)
  }
  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
    feed(touches, phase: 1)
    hostSession.followOuter(touches, event)
  }
  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
    // The bridge that owns the touch decides whether a gesture takes the press.
    let owned = touches.filter { hostSession.owns($0, self) }
    feed(touches, phase: 2)
    hostSession.pressOuter(owned, event)
    failUndecided(event)
  }
  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
    hostSession.releaseOuter(self)
    feed(touches, phase: 3)
    failUndecided(event)
  }
  /// UIKit can withhold the end of a press from its button while an outer recognizer is undecided.
  private func failUndecided(_ event: UIEvent) {
    let over = event.touches(for: self)?.allSatisfy { $0.phase == .ended || $0.phase == .cancelled }
    if over ?? true, state == .possible { state = .failed }
  }
  override func reset() {
    clearFoldGestureDrag(hostSession, self)
    (pressOrigin, handoffScroll, dragOriginCenter) = (nil, nil, nil)
    hostSession.releaseOuter(self)
    hostSession.releaseTouches(ownedBy: self, cancelAt: max(lastTime, CACurrentMediaTime()))
    super.reset()
  }

  private func scrollMask(_ other: UIGestureRecognizer) -> UInt32 {
    guard let raw = hostSession.raw, let scroll = other.view as? UIScrollView,
      scroll.panGestureRecognizer === other
    else { return 0 }
    if measuresPinch && registration.primary == 0 { return 1 }
    let axes = gestureScrollAxes(scroll)
    return axes == 0 ? 0 : exact_gesture_scroll_arbitration(raw, registration.primary, axes)
  }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool { (scrollMask(other) & 1) != 0 }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRequireFailureOf other: UIGestureRecognizer
  ) -> Bool { (scrollMask(other) & 2) != 0 }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool { (scrollMask(other) & 4) != 0 }
}

// The handle owns delivery. Every lookup walks the mounted scene, so two
// keyed sheets with the same authored id cannot move each other's contents.
@MainActor
private func dragTarget(_ host: SessionView, _ id: UInt64, _ depth: UInt32) -> UInt32? {
  guard let snap = host.snapshot, depth > 0 else { return nil }
  var node = UInt32(id)
  for _ in 0..<depth {
    guard let next = UInt32(exactly: snap.parent(node)) else { return nil }
    node = next
  }
  return node
}

@MainActor
final class ExactHeightDrag: UIPanGestureRecognizer, UIGestureRecognizerDelegate {
  weak var session: GestureSessionHost?
  let node: UInt64
  let depth: UInt32
  private weak var touchedView: UIView?
  private weak var sheet: UIView?
  private var targetNode: UInt32 = 0
  private var pinnedBottom = false
  private var start: CGFloat = 0

  init(_ session: GestureSessionHost, _ node: UInt64, _ depth: UInt32) {
    self.session = session
    self.node = node
    self.depth = depth
    super.init(target: nil, action: nil)
    maximumNumberOfTouches = 1
    delegate = self
    addTarget(self, action: #selector(step))
  }

  func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    touchedView = touch.view
    return true
  }

  func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
    sheetCanBegin(velocity(in: view?.window), at: touchedView, within: view)
  }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool { (other.view as? UIScrollView)?.panGestureRecognizer === other }

  private func display(_ height: CGFloat) {
    guard let sheet else { return }
    let sheetLayer = sheet.layer
    let host = session?.sessionView
    let paint = host?.views[targetNode] === sheet ? host?.reorderPaintLayer(targetNode) : nil
    let separate = paint !== sheetLayer ? paint : nil
    if let host {
      cancelFoldAnimations(host, sheetLayer, verticalOnly: true)
      if let separate { cancelFoldAnimations(host, separate, verticalOnly: true) }
    }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    resizeHeightDrag(sheetLayer, to: height, pinnedBottom: pinnedBottom)
    if let separate { resizeHeightDrag(separate, to: height, pinnedBottom: pinnedBottom) }
    CATransaction.commit()
  }

  func cancelHold() {
    if sheet != nil { display(start) }
    syncFoldHeightDrag(self, node: targetNode, view: nil, active: false)
    sheet = nil
    targetNode = 0
  }

  @objc private func step() {
    guard let host = session?.sessionView, host.views[UInt32(node)] === view,
      let id = dragTarget(host, node, depth), let target = host.views[id]
    else { return cancelHold() }
    func height() -> CGFloat { max(0, start - translation(in: target.window).y) }
    let phase = state
    switch phase {
    case .began:
      guard let row = host.snapshot?.node(id) else { return }
      pinnedBottom = row.flags & SceneFlag.heightDragPinnedBottom != 0
      sheet = target
      targetNode = id
      start = target.bounds.height
      syncFoldHeightDrag(self, node: id, view: target, active: true)
      display(height())
    case .changed, .ended:
      guard target === sheet else { return cancelHold() }
      if phase == .changed { return display(height()) }
      let payload = "\(Double(height())),\(Double(-velocity(in: target.window).y))"
      cancelHold()
      session?.onCommit?(node, SceneNativeEvent.heightrelease.rawValue, payload)
    case .cancelled, .failed: cancelHold()
    default: break
    }
  }
}

@MainActor func applyGestureTransform(_ row: ExactSceneTransform, in host: SessionView) -> Bool {
  GestureSessionHost.applyTransform(row, in: host)
}

@inline(__always) private func finishGestureStyle<T>(
  _: T?, _: UnsafeMutableRawPointer, _: UInt64, _: UInt32
) -> Bool { false }
