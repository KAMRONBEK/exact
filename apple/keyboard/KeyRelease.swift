import UIKit

extension SessionView {
  /// The element that heard the press hears its release, also when a sheet covers the element or
  /// the focus has moved.
  func releaseKey(_ node: UInt32, _ generation: UInt32, _ record: @autoclosure () -> String) {
    guard let scene = snapshot, scene.node(node)?.generation == generation,
      let target = scene.nativeTarget(node)
    else { return }
    nativeInput(target, .key, value: record() + "\nup")
  }

  /// A key can come up in another app, so a scene that goes inactive releases the keys it holds.
  static func releaseKeysWhenInactive(_ window: KeyWindow) -> NSObjectProtocol? {
    NotificationCenter.default.addObserver(
      forName: UIScene.willDeactivateNotification, object: window.windowScene, queue: nil
    ) { [weak window] _ in
      MainActor.assumeIsolated {
        for host in (window?.rootViewController as? ScreenController)?.sessions ?? [] {
          let keys = host.heldKeys.values
          host.heldKeys = [:]
          for held in keys where !held.rejected {
            host.releaseKey(
              held.node, held.generation,
              held.prefix + keyboardPayload(held.key, repeated: false, composing: false, held: []))
          }
        }
      }
    }
  }
}
