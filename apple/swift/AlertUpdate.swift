import UIKit

@MainActor private func dialogPanelMode(_ host: (some UIView)?, _ id: UInt32, _ modal: Bool?)
  -> Bool
{
  modal != nil
}

extension ExactSceneDialog {
  var reportsToggle: Bool { commanded == 2 }
}

extension DialogHost {
  func declaredDialog(_ id: UInt32) -> ExactSceneDialog? {
    let dialog: ExactSceneDialog? = host?.snapshot?.row(id, .dialog)
    return dialog?.commanded == 0 ? nil : dialog
  }

  func row(_ id: UInt32) -> ExactSceneDialog? {
    var dialog = declaredDialog(id)
    if dialog?.kind == 3, dialogPanelMode(host, id, nil) { dialog?.kind = 1 }
    return dialog
  }

  func endPanel(_ id: UInt32) {
    if declaredDialog(id)?.kind == 3 || host?.snapshot?.node(id) == nil {
      _ = dialogPanelMode(host, id, false)
    }
  }

  func beginPanel(_ id: UInt32, modal: Bool) -> Bool {
    dialogPanelMode(host, id, modal)
  }

  func text(_ id: UInt32) -> String {
    guard let s = host?.snapshot else { return "" }
    return stringBytes {
      exact_snapshot_side_text(s.raw, SceneTable.dialog.rawValue, UInt64(id), $0)
    }
  }
  func parts(_ id: UInt32) -> [ExactSceneDialogPart] {
    guard let s = host?.snapshot else { return [] }
    let parts: [ExactSceneDialogPart] = s.subtree([id]).compactMap { s.row($0, .dialogpart) }
    return parts.filter { $0.owner == id }
  }

  #if DEVELOPMENT || ACCEPTANCE
    func texts(_ id: UInt32) -> [String]? {
      if let alert = controllers[id] as? UIAlertController {
        guard alert.presentingViewController != nil else { return [] }
        return [alert.title, alert.message].compactMap { $0 }.filter { !$0.isEmpty }
          + alert.actions.compactMap { $0.title }
      }
      guard let part: ExactSceneDialogPart = host?.snapshot?.row(id, .dialogpart),
        let alert = controllers[part.owner] as? UIAlertController
      else { return nil }
      guard alert.presentingViewController != nil else { return [] }
      let actions = parts(part.owner).filter { $0.part == 4 }
      guard let index = actions.firstIndex(where: { $0.node == id }) else { return nil }
      return index < alert.actions.count ? [alert.actions[index].title ?? ""] : nil
    }
  #endif

  func alertActions(_ id: UInt32) -> [ExactSceneDialogPart] { parts(id).filter { $0.part == 4 } }

  /// The system's own word for Cancel, in the person's language.
  var cancelWord: String { systemWord("Cancel") }
  func systemWord(_ key: String) -> String {
    Bundle(for: UIAlertController.self).localizedString(forKey: key, value: nil, table: nil)
  }

  /// In a sheet without a cancel, the plain action with the system's word is the cancel, as it is
  /// for Escape in AppKit. A tap outside then runs its `press`.
  func servesAsCancel(_ part: ExactSceneDialogPart, in s: Snapshot) -> Bool {
    let actions = alertActions(part.owner)
    return row(part.owner)?.kind == 2 && !actions.contains { $0.style == 1 }
      && actions.first { $0.style == 0 && s.name($0.node) == cancelWord }?.node == part.node
  }

  /// What UIKit fixes when it creates the actions. `isEnabled` can change in place.
  func alertShape(_ actions: [ExactSceneDialogPart], in s: Snapshot) -> [String] {
    actions.map { part in
      let node = s.node(part.node)
      let flags = (node?.flags ?? 0) & ~SceneFlag.disabled
      let style = servesAsCancel(part, in: s) ? 1 : part.style
      return "\(part.node):\(node?.generation ?? 0):\(flags):\(style):\(s.name(part.node))"
    }
  }

  /// UIKit can add an action to an open alert, but it cannot rename, move or remove one.
  /// Returns `false` if the host refused the change.
  func updateActions(
    _ id: UInt32, _ alert: UIAlertController, from old: [String], to shape: [String],
    in s: Snapshot
  ) -> Bool {
    // Behind the host's own Cancel an action would be out of order, or a second cancel.
    if shape.starts(with: old), alert.actions.count == old.count {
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

  func actionEnabled(_ node: UInt32, in s: Snapshot, host: SessionView) -> Bool {
    guard let row = s.node(node), row.flags & SceneFlag.disabled == 0 else { return false }
    #if AUTHORED_INERT
      #if RESIDENT && !CANVAS
        if host.authoredInert != true { return true }
      #endif
      return !s.inert(node)
    #else
      return true
    #endif
  }

  func add(_ part: ExactSceneDialogPart, to alert: UIAlertController, in s: Snapshot) -> Bool {
    guard let host else { return false }
    let style = UIAlertAction.Style(rawValue: Int(part.style)) ?? .default
    guard let captured = s.nativeTarget(part.node) else {
      host.refuse("alert action disappeared; publish a whole revision")
      return false
    }
    let target = captured.target
    let handler: (AlertDelivery) -> Void = { [weak self, weak alert] deliver in
      guard let self, let host = self.host else { return }
      let current = host.snapshot
      let valid =
        alert != nil && self.controllers[part.owner] === alert
        && current?.node(target.node).map {
          $0.generation == target.generation && $0.flags & SceneFlag.disabled == 0
        } == true && current?.inert(target.node) == false
      guard valid || self.allowsRetiredAlertHandler(),
        let action = dialogTarget(captured, in: host)
      else { return }
      #if DEVELOPMENT || ACCEPTANCE
        self.handlerPresentations.append(alert?.presentingViewController != nil)
      #endif
      let close = { [weak self, weak alert] (timing: AlertClose) in
        guard let self, let alert, self.controllers[part.owner] === alert else { return }
        self.close(part.owner, timing: timing)
      }
      _ = deliver(action, close)
    }
    handlers[part.node] = handler
    let action = UIAlertAction(
      title: s.name(part.node), style: servesAsCancel(part, in: s) ? .cancel : style
    ) { [weak self] _ in
      handler { target, close in self?.deliverAlert(target, then: close) == true }
    }
    action.isEnabled = actionEnabled(part.node, in: s, host: host)
    identifierAction(part.node, action)
    alert.addAction(action)
    installDefault(part, action, on: alert)
    return true
  }

  func deliverAlert(_ target: NativeTarget, then close: @escaping (AlertClose) -> Void) -> Bool {
    guard let host else { return false }
    // UIKit dismisses before it invokes the alert action. Report that dismissal
    // after the activation in the input queue, including when its commit aborts.
    defer { close(.afterPostedTurn) }
    return host.nativeInput(target, .activate)
  }

  /// UIKit leaves out the row of a title or message that is `nil`.
  func setWords(_ id: UInt32, _ alert: UIAlertController, in s: Snapshot) {
    let title = text(id)
    let message = parts(id).filter {
      $0.part == 2 && s.node($0.node)?.kind == SceneKind.text.rawValue
    }.map { s.text($0.node) }.filter { !$0.isEmpty }.joined(separator: "\n")
    alert.title = title.isEmpty ? nil : title
    alert.message = message.isEmpty ? nil : message
  }

  /// UIKit reports a tap outside an action sheet only to its cancel action. Before iOS 26 an
  /// iPhone does not even close a sheet that has none.
  /// An alert without an action of its own gets the system's OK.
  func addCancel(_ id: UInt32, to alert: UIAlertController) {
    let word = alert.preferredStyle == .alert ? systemWord("OK") : cancelWord
    alert.addAction(
      UIAlertAction(title: word, style: .cancel) { [weak self, weak alert] _ in
        guard let self, let alert, self.controllers[id] === alert else { return }
        // UIKit has closed the sheet, so a `cancel` handler cannot keep it open.
        if self.pending == nil, let shown = self.presented[id]?.shown {
          self.request += 1
          self.host?.nativeInput(shown, .requestclose, request: self.request)
        }
        self.close(id, timing: .afterPostedTurn)
      })
  }

  static func scheduleAlertActionDeduplication(_ alert: UIAlertController) {
    guard #available(iOS 17.0, *), alert.presentingViewController != nil, !alert.isBeingDismissed
    else { return }
    deduplicateAlertActionViews(alert)
    DispatchQueue.main.async { [weak alert] in
      if let alert, alert.presentingViewController != nil, !alert.isBeingDismissed {
        deduplicateAlertActionViews(alert)
      }
    }
  }
  /// On iOS 27 an alert action can have two nested buttons in the automation tree.
  /// Keep the accessible outer button and leave VoiceOver's hierarchy intact.
  @available(iOS 17.0, *)
  static func deduplicateAlertActionViews(_ alert: UIAlertController) {
    guard let root = alert.viewIfLoaded else { return }
    var pending = root.subviews
    while let sub = pending.popLast() {
      if sub is UITextInput { continue }
      if sub.isAccessibilityElement, sub.accessibilityTraits.contains(.button),
        onlyDuplicateButtons(in: sub)
      {
        sub.automationElements = []
        continue
      }
      pending.append(contentsOf: sub.subviews)
    }
  }
  private static func onlyDuplicateButtons(in button: UIView) -> Bool {
    let id = button.accessibilityIdentifier.flatMap { $0.isEmpty ? nil : $0 }
    let label = button.accessibilityLabel.flatMap { $0.isEmpty ? nil : $0 }
    guard id != nil || label != nil else { return false }
    var found = false
    var stack = button.subviews
    while let child = stack.popLast() {
      if child is UITextInput { return false }
      stack.append(contentsOf: child.subviews)
      guard child.accessibilityTraits.contains(.button) else { continue }
      if let id, let other = child.accessibilityIdentifier, !other.isEmpty {
        guard id == other else { return false }
      } else if label == nil || child.accessibilityLabel != label {
        return false
      }
      found = true
    }
    return found
  }
}

@MainActor private func isPressed(_ view: UIView) -> Bool {
  view.gestureRecognizers?.contains { $0.numberOfTouches > 0 } == true
    || view.subviews.contains(where: isPressed)
}

@MainActor private func later(_ seconds: Double, _ run: @escaping @MainActor () -> Void) {
  DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { run() }
}
