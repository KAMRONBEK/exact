import UIKit

struct HeldKey {
  let node: UInt32, generation: UInt32, key: UIKey
  var focus: HeldKeyFocus
  var rejected = false

  var prefix: String {
    guard sendsKeyTarget && focus.id != node else { return "" }
    return "\n@\(focus.id.map(String.init) ?? "")\n"
  }
}

// Observe one hardware press before UIKit edits, including presses for alert-owned fields.
final class KeyWindow: UIWindow {
  weak var editing: UIView?
  private lazy var inactive = SessionView.releaseKeysWhenInactive(self)

  override func sendEvent(_ event: UIEvent) {
    guard let keys = event as? UIPressesEvent, let screen = rootViewController as? ScreenController
    else { return super.sendEvent(event) }
    sendPresses(keys.allPresses, on: screen) { super.sendEvent(event) }
  }

  func sendPresses(_ presses: Set<UIPress>, on screen: ScreenController, dispatch: () -> Void) {
    var grid: [UIKey] = []
    _ = inactive
    for press in presses {
      guard let key = press.key else { continue }
      switch press.phase {
      case .began, .changed:
        if gridNavigationKey(key, screen.soleSession) {
          grid.append(key)
        } else {
          route(key, from: press.responder, on: screen)
        }
      case .ended, .cancelled:
        // A shortcut may present a controller or change focus before key-up.
        for host in screen.sessions {
          if let held = host.heldKeys.removeValue(forKey: key.keyCode) {
            host.releaseKey(held, key)
          }
        }
      default:
        break
      }
    }
    dispatch()
    // UIKit runs the grid command in dispatch. A surrounding listener sees the new cell.
    for key in grid {
      route(key, from: windowScene?.focusSystem?.focusedItem as? UIView, on: screen)
    }
  }

  private func route(_ key: UIKey, from source: UIResponder?, on screen: ScreenController) {
    var responder = source
    while let current = responder, !(current is any UIKeyInput) || isKeySurface(current) {
      responder = current.next
    }
    #if FIELD
      if let input = responder ?? editing {
        guard let field = input as? any TextInputView, let id = UInt32(exactly: field.tag),
          let host = field.textInputHost, host.views[id] === field, field.textInputIsEnabled,
          let scene = host.snapshot, !scene.fieldInert(id), let node = scene.node(id),
          node.flags & SceneFlag.disabled == 0
        else { return }
        if field.isFirstResponder {
          // An element that hears only a release has `keyCapture` alone.
          let captures = SceneFlag.keyCapture | SceneFlag.fieldKey
          let pressed =
            node.flags & SceneFlag.fieldKey != 0
            || scene.keyPath(from: id).dropFirst().contains {
              (scene.node($0)?.flags ?? 0) & (captures | SceneFlag.disabled) == captures
            }
          guard pressed || node.flags & captures != 0 else { return }
          // Keep the field as the event target so the recorder masks secure edits.
          return host.receiveKey(
            key, id, scene, focus: id, composing: field.markedTextRange != nil, pressed: pressed)
        }
        // iPad can report an idle field as the responder. Only its page may own the shortcut.
        guard editing == nil, field.window === self, host === screen.sessions.first,
          node.kind == SceneKind.field.rawValue, !scene.inert(id)
        else { return }
        var root = id
        while let parent = UInt32(exactly: scene.parent(root)) { root = parent }
        guard host.mountedRoots == [root] else { return }
      }
    #else
      guard responder == nil else { return }
    #endif
    guard isKeyWindow, let host = screen.soleSession, let scene = host.snapshot,
      let (id, focus) = keyListener(
        responder == nil ? source as? UIView : nil, in: host, scene: scene)
    else { return }
    host.receiveKey(key, id, scene, focus: focus, composing: false)
  }

  func keyListener(_ responder: UIView?, in host: SessionView, scene: Snapshot) -> (
    UInt32, UInt32?
  )? {
    func eligible(_ id: UInt32) -> Bool {
      guard let node = scene.node(id), node.kind != SceneKind.field.rawValue,
        node.flags & (SceneFlag.fieldKey | SceneFlag.keyCapture) != 0,
        node.flags & SceneFlag.disabled == 0
      else { return false }
      return !scene.inert(id)
    }
    var view = responder
    var boundary: UInt32?
    #if NAVIGATION
      if let group = host.modals.order.last {
        // A full-screen presentation can detach the session view from the window.
        guard let nav = host.modals.navigation[group], host.presentedAlone(nav),
          let page = host.settledTop(nav), let content = page.viewIfLoaded,
          content.window === self, let id = UInt32(exactly: content.tag),
          let entry = host.entryByNode[id], entry.modal_group == group,
          host.controllers[entry.visit] === page
        else { return nil }
        boundary = id
        if view?.isDescendant(of: content) != true { view = nil }
      }
      // Visit controllers own their content views outside the ordinary view table.
      func pageView(_ id: UInt32) -> UIView? {
        host.entryByNode[id].flatMap { host.controllers[$0.visit] }?.viewIfLoaded
      }
    #else
      func pageView(_ id: UInt32) -> UIView? { nil }
    #endif
    guard
      boundary != nil
        || (rootViewController?.presentedViewController == nil && host.window === self)
    else { return nil }
    while let current = view, current !== host {
      view = current.superview
      guard current.window === self, let id = UInt32(exactly: current.tag),
        host.views[id] === current || pageView(id) === current
      else { continue }
      for node in scene.keyPath(from: id) {
        if eligible(node) { return (node, id) }
        if node == boundary { break }
      }
      break
    }
    if let boundary { return eligible(boundary) ? (boundary, nil) : nil }
    guard !scene.hasModal else { return nil }
    let roots = host.mountedRoots.filter(eligible)
    let listener =
      roots.first { (scene.node($0)?.flags ?? 0) & SceneFlag.fieldKey != 0 } ?? roots.first
    return listener.map { ($0, nil) }
  }
}

@inline(__always) private func gridNavigationKey<T>(_: UIKey, _: @autoclosure () -> T) -> Bool {
  false
}

private func isKeySurface(_: some UIResponder) -> Bool { false }

extension Snapshot {
  fileprivate func keyPath(from id: UInt32) -> some Sequence<UInt32> {
    sequence(first: id) { UInt32(exactly: self.parent($0)) }
  }
}

extension SessionView {
  /// UIKit keeps the press of a field that hears only the release.
  func receiveKey(
    _ key: UIKey, _ id: UInt32, _ scene: Snapshot, focus: UInt32?, composing: Bool,
    pressed: Bool = true
  ) {
    guard let target = scene.nativeTarget(id) else { return }
    let old = heldKeys[key.keyCode]
    if old?.rejected == true { return }
    let repeated = old?.node == id && old?.generation == target.target.generation
    var held = HeldKey(
      node: id, generation: target.target.generation, key: key, focus: HeldKeyFocus(id: focus))
    let value = held.prefix + keyboardPayload(key, repeated: repeated, composing: composing)
    if let old {
      if repeated {
        // The release names the focus of the first press.
        held.focus = old.focus
      } else {
        heldKeys[key.keyCode] = nil
        releaseKey(old, key)
      }
    }
    if pressed {
      let posted =
        postControlKey(self, &held, target, value) ?? nativeInput(target, .key, value: value)
      guard posted || held.rejected else { return }
    }
    heldKeys[key.keyCode] = held
  }

  func releaseKey(_ held: HeldKey, _ key: UIKey) {
    guard !held.rejected else { return }
    releaseKey(
      held.node, held.generation,
      held.prefix + keyboardPayload(key, repeated: false, composing: false))
  }
}

private func postControlKey<Host, Target>(_: Host, _: inout HeldKey, _: Target, _: String) -> Bool?
{ nil }

/// `held` are the modifiers after a release that has no event of its own.
func keyboardPayload(
  _ key: UIKey, repeated: Bool, composing: Bool, held: UIKeyModifierFlags? = nil
) -> String {
  let modifiers = key.modifierFlags
  var chord = [
    (UIKeyModifierFlags.shift, "Shift+"), (.control, "Control+"),
    (.alternate, "Alt+"), (.command, "Meta+"),
  ].compactMap { (held ?? modifiers).contains($0.0) ? $0.1 : nil }.joined()
  if sendsKeyCaps && (held ?? modifiers).contains(.alphaShift) { chord = "CapsLock+" + chord }
  let (name, code) = keyboardNames(Int(key.keyCode.rawValue))
  let typed =
    modifiers.intersection([.command, .control]).isEmpty && !key.characters.isEmpty
    ? key.characters : key.charactersIgnoringModifiers
  return
    "\(chord)\(name ?? (typed.isEmpty ? "Unidentified" : typed))\n\(code)\n\(repeated)\n\(composing)"
}

private func keyboardNames(_ hid: Int) -> (String?, String) {
  let name: String
  switch hid {
  case 0x04...0x1d: return (nil, "Key" + String(UnicodeScalar(65 + hid - 0x04)!))
  case 0x1e...0x27: return (nil, "Digit\((hid - 0x1d) % 10)")
  case 0x28...0x2b: name = ["Enter", "Escape", "Backspace", "Tab"][hid - 0x28]
  case 0x2c: return (" ", "Space")
  case 0x2d...0x38:
    let code = [
      "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "IntlHash",
      "Semicolon", "Quote", "Backquote", "Comma", "Period", "Slash",
    ][hid - 0x2d]
    return (nil, code)
  case 0x39: name = "CapsLock"
  case 0x3a...0x45: name = "F\(hid - 0x39)"
  case 0x49...0x52:
    name =
      [
        "Insert", "Home", "PageUp", "Delete", "End", "PageDown",
        "ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp",
      ][hid - 0x49]
  case 0x53: return ("Clear", "NumLock")
  case 0x54...0x57:
    return (nil, ["NumpadDivide", "NumpadMultiply", "NumpadSubtract", "NumpadAdd"][hid - 0x54])
  case 0x58: return ("Enter", "NumpadEnter")
  case 0x59...0x62: return (nil, "Numpad\((hid - 0x58) % 10)")
  case 0x63: return (nil, "NumpadDecimal")
  case 0x67: return (nil, "NumpadEqual")
  case 0x85: return (nil, "NumpadComma")
  case 0xe0...0xe7:
    name = ["Control", "Shift", "Alt", "Meta"][hid % 4]
    return (name, name + (hid < 0xe4 ? "Left" : "Right"))
  default: return (nil, "")
  }
  return (name, name)
}
