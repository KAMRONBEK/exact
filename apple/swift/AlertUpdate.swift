import UIKit

extension DialogHost {
  func alertActions(_ id: UInt32) -> [ExactSceneDialogPart] { parts(id).filter { $0.part == 4 } }

  /// What UIKit fixes when it creates the actions. `isEnabled` can change in place.
  func alertShape(_ actions: [ExactSceneDialogPart], in s: Snapshot) -> [String] {
    actions.map { part in
      let node = s.node(part.node)
      let flags = (node?.flags ?? 0) & ~SceneFlag.disabled
      return "\(part.node):\(node?.generation ?? 0):\(flags):\(part.style):\(s.name(part.node))"
    }
  }

  /// UIKit can add an action to an open alert, but it cannot rename, move or remove one.
  /// Returns `false` if the host refused the change.
  func updateActions(
    _ id: UInt32, _ alert: UIAlertController, from old: [String], to shape: [String],
    in s: Snapshot
  ) -> Bool {
    if shape.starts(with: old) {
      for part in alertActions(id)[old.count...] where !add(part, to: alert, in: s) { return false }
      actionShapes[id] = shape
    } else if alert.textFields?.isEmpty != false {
      replaceAlert(id)
    } else if !isRetiring(alert) {
      // The keyboard would leave and come back.
      host?.refuse(
        "an open alert with a text field cannot rename, move or remove an action; close it first")
      return false
    }
    return true
  }

  /// Show the alert again, and cover the frames without it with a picture of the window.
  private func replaceAlert(_ id: UInt32) {
    guard let alert = controllers[id] as? UIAlertController, !isRetiring(alert),
      let presenter = alert.presentingViewController, let s = host?.snapshot,
      actionShapes[id] != alertShape(alertActions(id), in: s)
    else { return }
    // A press under way and a dialog above the alert go first.
    guard !alert.isBeingPresented, alert.presentedViewController == nil, !isPressed(alert.view),
      let window = alert.view.window
    else {
      guard waiting.insert(id).inserted else { return }
      return later(0.1) { [weak self] in
        self?.waiting.remove(id)
        self?.replaceAlert(id)
      }
    }
    let cover = window.snapshotView(afterScreenUpdates: false) ?? UIView()
    cover.layer.zPosition = CGFloat(Float.greatestFiniteMagnitude)
    window.addSubview(cover)
    // UIKit calls back at once. Never leave the picture over the app if it does not.
    later(1) { cover.removeFromSuperview() }
    replacing.insert(id)
    presenter.dismiss(animated: false) { [weak self] in
      if let self {
        if self.presented[id] == nil {
          self.replacing.remove(id)
        } else {
          self.show(id, animated: false)
        }
      }
      // The picture also takes a touch that was meant for an old action.
      window.bringSubviewToFront(cover)
      later(0.1) { cover.removeFromSuperview() }
    }
  }
}

@MainActor private func isPressed(_ view: UIView) -> Bool {
  view.gestureRecognizers?.contains { $0.numberOfTouches > 0 } == true
    || view.subviews.contains(where: isPressed)
}

@MainActor private func later(_ seconds: Double, _ run: @escaping @MainActor () -> Void) {
  DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { run() }
}
