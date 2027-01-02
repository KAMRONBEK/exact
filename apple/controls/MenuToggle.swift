import UIKit

private let openMenuKey = NSObject()

/// A recycled button can show a new menu before the old one's dismissal completes.
/// Keep the target with the configuration UIKit gives back at dismissal.
@MainActor private func reportMenu(
  _ configuration: UIContextMenuConfiguration, _ host: SessionView?, _ control: UIControl?
) {
  let key = Unmanaged.passUnretained(openMenuKey).toOpaque()
  guard let host, let scene = host.snapshot, let control, let id = UInt32(exactly: control.tag),
    host.views[id] === control, let menu = menuTarget(scene, id),
    let row: ExactSceneDialog = scene.row(menu, .dialog), row.reportsToggle,
    !scene.inert(menu), let target = scene.nativeTarget(menu),
    objc_getAssociatedObject(configuration, key) == nil
  else { return }
  objc_setAssociatedObject(configuration, key, target, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  host.nativeInput(target, .toggle, value: "closed,open", reportError: false)
}

extension SceneButton {
  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction,
    willDisplayMenuFor configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    super.contextMenuInteraction(
      interaction, willDisplayMenuFor: configuration, animator: animator)
    reportMenu(configuration, host, self)
  }

  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
    reportMenuEnd(configuration, host, animator)
  }
}

extension ControlMenuButton {
  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction,
    willDisplayMenuFor configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    super.contextMenuInteraction(
      interaction, willDisplayMenuFor: configuration, animator: animator)
    reportMenu(configuration, host, control)
  }

  override func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
    reportMenuEnd(configuration, host, animator)
  }
}

/// UIKit runs the chosen action while the menu leaves, and the action's `press` comes first.
@MainActor private func reportMenuEnd(
  _ configuration: UIContextMenuConfiguration, _ host: SessionView?,
  _ animator: UIContextMenuInteractionAnimating?
) {
  let key = Unmanaged.passUnretained(openMenuKey).toOpaque()
  guard let shown = objc_getAssociatedObject(configuration, key) as? NativeTarget else { return }
  objc_setAssociatedObject(configuration, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  let report = { [weak host] in
    let id = shown.target.node
    guard let host, let scene = host.snapshot,
      scene.node(id)?.generation == shown.target.generation, !scene.inert(id),
      let target = dialogTarget(shown, in: host)
    else { return }
    host.nativeInput(target, .toggle, value: "open,closed", reportError: false)
  }
  if let animator { animator.addCompletion(report) } else { report() }
}
