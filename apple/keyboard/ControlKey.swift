import UIKit

@MainActor private final class ControlKeys {
  static let key = unsafeBitCast(ControlKeys.self, to: UnsafeRawPointer.self)
  var last: UInt64 = 0
  var pending: [(Bool) -> Void] = []

  static func forHost(_ host: SessionView) -> ControlKeys {
    if let keys = objc_getAssociatedObject(host, key) as? ControlKeys { return keys }
    let keys = ControlKeys()
    objc_setAssociatedObject(host, key, keys, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return keys
  }
}

// A listener can move focus when its revision is acknowledged.
@MainActor func settleControlKeys(_ host: SessionView, _ accepted: Bool) {
  guard let keys = objc_getAssociatedObject(host, ControlKeys.key) as? ControlKeys,
    !keys.pending.isEmpty
  else { return }
  let pending = keys.pending
  keys.pending.removeAll(keepingCapacity: true)
  for decide in pending { decide(accepted) }
}

/// The window posts keydown before UIKit invokes the command. Either can finish first.
@MainActor final class ControlKey {
  let request: UInt64
  let stop: FocusStop
  private var allowed: Bool?
  private var action: (() -> Void)?

  init(_ host: SessionView, _ stop: FocusStop) {
    self.stop = stop
    let keys = ControlKeys.forHost(host)
    keys.last = keys.last == .max ? 1 : keys.last + 1
    request = keys.last
  }

  func decide(_ allowed: Bool) {
    self.allowed = allowed && action == nil
    if allowed { action?() }
    action = nil
  }

  func perform(_ stop: FocusStop, _ press: @escaping () -> Void) {
    guard stop == self.stop else { return }
    if let allowed {
      self.allowed = false
      if allowed { press() }
    } else {
      action = press
    }
  }
}

@MainActor func postControlKey(
  _ host: SessionView, _ held: inout HeldKey, _ target: NativeTarget, _ value: String
) -> Bool? {
  guard [.keyboardSpacebar, .keyboardReturnOrEnter, .keypadEnter].contains(held.key.keyCode),
    held.key.modifierFlags.intersection([.shift, .control, .alternate, .command]).isEmpty,
    held.focus.activation == nil, let session = host.session,
    let scene = host.snapshot, let stop = host.focusedControl(scene)
  else { return nil }
  let key = ControlKey(host, stop)
  held.focus.activation = key
  guard host.postNativeInput(target, .key, request: key.request, value: value) else {
    // UIKit will still dispatch the command. Refuse it until this key comes up.
    key.decide(false)
    held.rejected = true
    return false
  }
  let listener = target.target
  host.runPosted(shown: true) { [weak host] _ in
    var answer = ExactSceneNativeDecision()
    guard let host, host.session == session,
      exact_session_take_key_decision(session, key.request, &answer),
      answer.node == listener.node, answer.generation == listener.generation
    else { return key.decide(false) }
    if answer.allowed != 0 && host.acknowledgement != nil {
      ControlKeys.forHost(host).pending.append { [weak host] accepted in
        key.decide(accepted && host?.session == session)
      }
    } else {
      key.decide(answer.allowed != 0)
    }
  }
  return true
}

@MainActor func afterControlKey(
  _ host: SessionView, _ stop: FocusStop, _ input: String?, _ event: UIEvent?,
  _ press: @escaping () -> Void
) {
  let held = host.heldKeys
  let activation: ControlKey?
  if input == " " {
    activation = held[.keyboardSpacebar]?.focus.activation
  } else if let usage = (event as? UIPressesEvent)?.allPresses.first(where: {
    $0.phase == .began
      && ($0.key?.keyCode == .keyboardReturnOrEnter || $0.key?.keyCode == .keypadEnter)
  })?.key?.keyCode {
    activation = held[usage]?.focus.activation
  } else {
    // Some commands arrive without an event. The newest down owns this Return.
    activation = [UIKeyboardHIDUsage.keyboardReturnOrEnter, .keypadEnter]
      .compactMap { held[$0]?.focus.activation }.max { $0.request < $1.request }
  }
  guard let activation else { return press() }
  activation.perform(stop, press)
}
