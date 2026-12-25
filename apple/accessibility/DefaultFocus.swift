import ObjectiveC
import UIKit

/// Each window suggests where VoiceOver starts once, from the first scene it shows in the
/// foreground (LLP 1172.015 E3).
@MainActor private final class DefaultFocus: NSObject {
  static let key = unsafeBitCast(DefaultFocus.self, to: UnsafeRawPointer.self)
  private weak var host: SessionView?
  private var offered = false

  init(_ host: SessionView) {
    self.host = host
    super.init()
    NotificationCenter.default.addObserver(
      self, selector: #selector(offer), name: UIScene.didActivateNotification, object: nil)
  }

  @objc func offer() {
    guard !offered, let host, host.window?.windowScene?.activationState == .foregroundActive
    else { return }
    offered = true
    NotificationCenter.default.removeObserver(self)
    // UIKit reports the new screen and its first responder in this turn. The suggestion has to
    // follow them.
    DispatchQueue.main.async { [weak host] in
      guard let element = host?.defaultFocusElement() else { return }
      UIAccessibility.post(notification: .screenChanged, argument: element)
    }
  }
}

/// Runs after each accepted scene, so the window's opening scene is on screen.
@MainActor func offerDefaultFocus(_ host: SessionView) {
  let held = objc_getAssociatedObject(host, DefaultFocus.key) as? DefaultFocus
  let focus = held ?? DefaultFocus(host)
  if held == nil {
    objc_setAssociatedObject(host, DefaultFocus.key, focus, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  focus.offer()
}

extension SessionView {
  func defaultFocusElement() -> Any? {
    guard let scene = snapshot, openModal == nil else { return nil }
    let covered = coveredControllerRoots(self)
    for id in scene.order
    where accessState(id) & SceneState.defaultFocus != 0
      && accessReachable(id, in: scene, covered: covered)
    {
      if let element = accessibleContent(id).first { return element }
    }
    return nil
  }
}
