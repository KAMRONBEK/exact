import UIKit

@MainActor private final class PointerSequence: NSObject {
  weak var active: PointerInput?
  var id: UInt32 = 0

  override init() {
    super.init()
    NotificationCenter.default.addObserver(
      self, selector: #selector(interrupt), name: UIApplication.willResignActiveNotification,
      object: nil)
  }

  @objc func interrupt() { active?.cancel() }
  deinit { NotificationCenter.default.removeObserver(self) }
}

@MainActor private let pointerKey = unsafeBitCast(PointerSequence.self, to: UnsafeRawPointer.self)

@MainActor func interruptPointer(_ host: SessionView) {
  (objc_getAssociatedObject(host, pointerKey) as? PointerSequence)?.interrupt()
}

@MainActor private func pointerInput(_ view: UIView) -> PointerInput? {
  view.gestureRecognizers?.first { $0 is PointerInput } as? PointerInput
}

@inline(__always) private func capturesDown<T>(_: T) -> Bool { false }

@MainActor func hasPointer(_ view: UIView) -> Bool { pointerInput(view) != nil }

@MainActor func pointerView(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  (snapshot.row(id, .pointertarget) as ExactScenePointerTarget?) != nil
}

@MainActor func detachPointer(_ view: UIView) {
  guard let input = pointerInput(view) else { return }
  input.cancel()
  view.removeGestureRecognizer(input)
}

// A disabled child can opt back into hit testing under a pointer-events="none"
// ancestor. Keep it on the path without enabling the control.
@MainActor func disabledCaptureHit(_ view: UIView, _ event: UIEvent?) -> Bool {
  guard capturesDown(view), !view.isUserInteractionEnabled, !view.isHidden,
    (event?.type ?? .touches) == .touches, let id = UInt32(exactly: view.tag)
  else { return false }
  for parent in sequence(first: view, next: \.superview) {
    guard let observer = pointerInput(parent), observer.row.down & 2 != 0,
      let host = observer.host, host.views[id] === view,
      let scene = host.snapshot, let node = scene.node(id)
    else { continue }
    let effect: ExactSceneEffect? = scene.row(id, .effect)
    return node.flags & SceneFlag.disabled != 0 && !scene.inert(id) && effect?.interactive != 0
  }
  return false
}

extension SessionView {
  func pointerGates(_ revision: SceneRevision, _ snapshot: Snapshot, _ gates: inout Set<UInt32>) {
    for row in revision.pointer_targets { gates.insert(row.node) }
    for row in revision.effects where pointerView(snapshot, row.node) { gates.insert(row.node) }
    for removal in revision.removals
    where removal.table == SceneTable.pointertarget.rawValue
      || removal.table == SceneTable.effect.rawValue
    {
      gates.insert(UInt32(truncatingIfNeeded: removal.key))
    }
  }
}

@MainActor func applyPointer(
  _ host: SessionView, _ snapshot: Snapshot, _ view: UIView, _ id: UInt32, _ enabled: Bool
) {
  guard enabled, let row: ExactScenePointerTarget = snapshot.row(id, .pointertarget),
    (capturesDown(view) && row.down & 2 != 0)
      || (snapshot.row(id, .effect) as ExactSceneEffect?)?.interactive != 0
  else {
    detachPointer(view)
    return
  }
  if let input = pointerInput(view) {
    if input.node == id {
      input.row = row
      return
    }
    detachPointer(view)
  }
  let sequence: PointerSequence
  if let existing = objc_getAssociatedObject(host, pointerKey) as? PointerSequence {
    sequence = existing
  } else {
    sequence = PointerSequence()
    objc_setAssociatedObject(host, pointerKey, sequence, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  view.addGestureRecognizer(PointerInput(host, sequence, id, row))
}

/// Observe the control's own tracking. When a scroll wins, UIKit resets the observer.
@MainActor private final class PointerInput: UIGestureRecognizer {
  weak var host: SessionView?
  let contacts: PointerSequence
  let node: UInt32
  var row: ExactScenePointerTarget
  private var finger: UITouch?
  private var target: NativeTarget?
  private var point = (position: "", samples: PointerSamples(), facts: TouchFacts())
  private var pressure: CGFloat = 0
  private var flags = 0
  private var frame: CADisplayLink?

  init(
    _ host: SessionView, _ contacts: PointerSequence, _ node: UInt32, _ row: ExactScenePointerTarget
  ) {
    self.host = host
    self.contacts = contacts
    self.node = node
    self.row = row
    super.init(target: nil, action: nil)
    cancelsTouchesInView = false
    delaysTouchesEnded = false
  }

  private func updateModifiers(_ event: UIEvent) {
    let held = event.modifierFlags
    // UIKit bits 17 through 20 are Shift, Control, Option and Command in wire order.
    let modifiers = Int((held.rawValue >> 17) & 15)
    flags = (flags & 0x30) | modifiers | TouchFacts.locks(held)
  }

  private func sample(_ touch: UITouch, _ event: UIEvent, began: Bool = false, keep: Bool = true) {
    let local = PointerSamples.location(touch, in: view)
    let client = PointerSamples.location(touch, in: host)
    updateModifiers(event)
    point.facts.sample(touch, local, client, began, on: self)
    if keep { point.samples.append(local, touch) }
    point.position = "\(local.x),\(local.y),\(client.x),\(client.y)"
    let maximum = touch.maximumPossibleForce
    let force = maximum > 0 ? touch.force : 0
    pressure = force > 0 ? min(1, force / maximum) : 0.5
  }

  private func post(_ event: SceneNativeEvent, ending: Bool = false) {
    guard let target else { return }
    let value =
      "\(point.position),\(ending ? 0 : pressure),\(ending ? "0" : "1"),\(flags),\(contacts.id)"
    let drags = row.down & 1 != 0 && row.motion != 0 && row.up != 0
    host?.nativeInput(target, event, value: point.facts.value(value, drags) + point.samples.take())
  }

  // The nearest ordinary listener keeps the contact. A capture-only path needs
  // just one observer, even when several views hear the down.
  private func downRequest(_ hit: UIView) -> Bool? {
    let path = sequence(first: hit, next: \.superview)
    if !capturesDown(hit) {
      return path.first(where: hasPointer) === view ? row.down != 0 : nil
    }
    var first: PointerInput?
    var holder: PointerInput?
    var capture = false
    for view in path {
      guard let input = pointerInput(view) else { continue }
      if first == nil { first = input }
      let row = input.row
      if row.down & 2 != 0 { capture = true }
      if holder == nil && (row.down & 1 != 0 || row.motion != 0 || row.up != 0) {
        holder = input
      }
    }
    guard (holder ?? first) === self else { return nil }
    return capture || row.down & 1 != 0
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    guard contacts.active == nil, let touch = touches.first, let hit = touch.view,
      let sendDown = downRequest(hit),
      let snapshot = host?.snapshot, let input = snapshot.nativeTarget(node)
    else { return }
    contacts.active = self
    contacts.id = contacts.id == .max ? 1 : contacts.id + 1
    finger = touch
    target = input
    flags = touch.type == .pencil ? 32 : touch.type == .indirectPointer ? 0 : 16
    sample(touch, event, began: true, keep: sendDown)
    let transform: ExactSceneTransform? = snapshot.row(node, .transform)
    if (transform?.touch_action ?? 0) & 0x303 == 1 { state = .began }
    if sendDown { post(.pointerdown) }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let finger, touches.contains(finger) else { return }
    if row.motion != 0, let history = PointerSamples.history(event, finger) {
      // UIKit includes the current point in its history.
      for touch in history {
        if point.samples.full {
          post(.pointermove)
          guard self.finger === finger else { return }
        }
        sample(touch, event)
      }
    } else {
      sample(finger, event, keep: false)
    }
    if row.motion != 0 && frame == nil {
      frame = CADisplayLink(target: self, selector: #selector(flush))
      frame?.add(to: .main, forMode: .common)
    }
  }

  @objc private func flush() {
    guard let frame else { return }
    frame.invalidate()
    self.frame = nil
    post(.pointermove)
  }

  private func finish(_ event: SceneNativeEvent) {
    guard finger != nil else { return }
    finger = nil
    if row.up != 0 { post(event, ending: true) }
    contacts.active = nil
    target = nil
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let finger, touches.contains(finger) else { return }
    flush()
    guard self.finger === finger else { return }
    sample(finger, event, keep: row.up != 0)
    finish(.pointerup)
    state = state == .possible ? .failed : .ended
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let finger, touches.contains(finger) else { return }
    updateModifiers(event)
    cancel()
  }

  func cancel() {
    guard finger != nil else { return }
    frame?.invalidate()
    frame = nil
    point.samples = PointerSamples()
    finish(.pointercancel)
    (view as? UIControl)?.cancelTracking(with: nil)
    if state == .began || state == .changed { state = .cancelled }
  }

  override func reset() {
    cancel()
    super.reset()
  }
}
