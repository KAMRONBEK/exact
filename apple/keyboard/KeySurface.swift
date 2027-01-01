import UIKit

// Linked for a canvas or box with `tabindex` and a key handler. The key window delivers the first
// press of a key. The surface takes the focus and repeats a held key.
@MainActor
protocol KeySurface: UIView {
  var keys: SurfaceKeys { get }
}

@MainActor
final class SurfaceKeys: NSObject, UIGestureRecognizerDelegate {
  private weak var view: UIView?
  private weak var session: SessionView?
  private var held: (code: UIKeyboardHIDUsage, timer: Timer)?
  private(set) var enabled = false
  private(set) var opensKeyboard = false

  init(_ view: UIView) {
    self.view = view
    super.init()
    let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
    tap.cancelsTouchesInView = false
    tap.delegate = self
    view.addGestureRecognizer(tap)
  }

  func update(_ session: SessionView, _ node: ExactSceneNode, enabled: Bool) {
    self.session = session
    self.enabled = enabled && takesKeys(node)
    let opens = node.flags & SceneFlag.fieldEditable != 0
    defer { opensKeyboard = opens }
    guard let view, view.isFirstResponder else { return }
    if !self.enabled {
      view.resignFirstResponder()
    } else if opens != opensKeyboard {
      // UIKit reads the input view after this scene is in place.
      DispatchQueue.main.async { [weak view] in view?.reloadInputViews() }
    }
  }

  func gestureRecognizer(
    _: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith _: UIGestureRecognizer
  ) -> Bool { true }

  // A control or a nested surface inside this one keeps its own tap.
  func gestureRecognizer(_: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    let path = sequence(first: touch.view, next: { $0?.superview })
    let owner = path.first { $0 is any KeySurface || $0 is UIControl || $0 is any UITextInput }
    return enabled && owner == view
  }

  @objc private func tapped() { view?.becomeFirstResponder() }

  // UIKit names the characters of a software key, not the key that a person touched.
  func type(_ key: String) {
    guard enabled, let session, let view, let id = UInt32(exactly: view.tag),
      session.views[id] === view, let target = session.snapshot?.nativeTarget(id)
    else { return }
    let record = "\(key)\n\nfalse\nfalse"
    guard session.nativeInput(target, .key, value: record) else { return }
    session.releaseKey(id, target.target.generation, record)
  }

  // UIKit repeats a key only for text that it inserts itself.
  func began(_ presses: Set<UIPress>) {
    for case let key? in presses.map(\.key) where !key.isModifier {
      release()
      guard !key.modifierFlags.contains(.command) else { continue }
      // These are the delay and interval that iOS starts with in its keyboard settings.
      let timer = Timer(fire: Date(timeIntervalSinceNow: 0.4), interval: 0.1, repeats: true) {
        [weak self] _ in MainActor.assumeIsolated { self?.repeatKey(key) }
      }
      RunLoop.main.add(timer, forMode: .common)
      held = (key.keyCode, timer)
    }
  }

  func ended(_ presses: Set<UIPress>) {
    if presses.contains(where: { $0.key?.keyCode == held?.code }) { release() }
  }

  func focus(_ entered: Bool) {
    if let session, let view { surfaceFocus(session, view, entered) }
  }

  func release() {
    held?.timer.invalidate()
    held = nil
  }

  private func repeatKey(_ key: UIKey) {
    guard enabled, let session, let view, view.isFirstResponder, view.window?.isKeyWindow == true,
      let scene = session.snapshot, let id = UInt32(exactly: view.tag), session.views[id] === view,
      session.heldKeys[key.keyCode]?.node == id
    else { return release() }
    session.receiveKey(key, id, scene, focus: id, composing: false)
  }
}

extension UIKey {
  fileprivate var isModifier: Bool {
    keyCode == .keyboardCapsLock || (0xe0...0xe7).contains(keyCode.rawValue)
  }
}

@inline(__always) private func surfaceFocus<T>(_: T, _: UIView, _: Bool) {}

class KeyBox: PlatformBox, KeySurface {
  private(set) lazy var keys = SurfaceKeys(self)

  override var canBecomeFirstResponder: Bool { keys.enabled }

  override func becomeFirstResponder() -> Bool {
    guard super.becomeFirstResponder() else { return false }
    keys.focus(true)
    return true
  }

  override func resignFirstResponder() -> Bool {
    keys.focus(false)
    keys.release()
    return super.resignFirstResponder()
  }

  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.began(presses)
    super.pressesBegan(presses, with: event)
  }

  override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.ended(presses)
    super.pressesEnded(presses, with: event)
  }

  override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.ended(presses)
    super.pressesCancelled(presses, with: event)
  }
}

// An element that hears only a release has `keyCapture` alone.
private func hearsKeys(_ node: ExactSceneNode) -> Bool {
  node.flags & (SceneFlag.fieldKey | SceneFlag.keyCapture) != 0
}

private func takesKeys(_ node: ExactSceneNode) -> Bool {
  hearsKeys(node) && node.flags & SceneFlag.focusable != 0
}

// Only a view can be the first responder. A plain box is a layer, or nothing.
func keySurfaceView(_: SessionView, _ node: ExactSceneNode) -> Bool { takesKeys(node) }

private func keyCanvasType(_: some Any) -> UIView.Type? { nil }

@MainActor
func keySurfaceType(_: SessionView, _ node: ExactSceneNode, _ type: UIView.Type) -> UIView.Type {
  guard hearsKeys(node) else { return type }
  if type == PlatformBox.self { return KeyBox.self }
  return node.kind == SceneKind.canvas.rawValue ? keyCanvasType(type) ?? type : type
}

@MainActor
func applyKeySurface(
  _ session: SessionView, _ view: UIView, _ node: ExactSceneNode, enabled: Bool
) {
  (view as? any KeySurface)?.keys.update(session, node, enabled: enabled)
}

/// Whether a tap gives this box the focus. Other plain boxes let a touch through.
@MainActor
func takesKeyFocus(_ view: UIView) -> Bool { (view as? any KeySurface)?.keys.enabled == true }

func isKeySurface(_ responder: UIResponder) -> Bool { responder is any KeySurface }

@MainActor
func applySurfaceCommand(_ session: SessionView, _ kind: UInt32, _ id: UInt32) {
  if kind == 2, let surface = session.views[id] as? any KeySurface {
    _ = session.takeFocus(id, surface)
  } else if kind == 3 {
    session.views.values.first { $0.isFirstResponder && $0 is any KeySurface }?
      .resignFirstResponder()
  }
}
