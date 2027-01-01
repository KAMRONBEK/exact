import UIKit

/// `ContextClick` replaces this for an app whose action takes the event, or that has an action on
/// another element.
@MainActor private func linkContext(_: SessionView, _: some UIInteraction, _: CGPoint)
  -> (UInt32, String)?
{ nil }

@MainActor private func menuOwner(_: some UIView, _: Snapshot, _ id: UInt32) -> UInt32? { id }

@MainActor
class LinkMenu: UIContextMenuInteraction {
  // Two different links can produce identical visible actions. The menu
  // opened last owns those actions even when neither aim changed a row.
  private static let token = NSObject()

  let id: UInt32
  let generation: UInt32

  init(_ host: SessionView, _ node: ExactSceneNode) {
    id = node.node
    generation = node.generation
    super.init(delegate: host)
  }

  // UIKit can defer the provider past a new opening or a recycled link.
  // Capture its identity at configuration, then use the same check before
  // lifting the link, posting the context action and using the menu.
  typealias Provider = (@escaping ([UIMenuElement]) -> Void) -> Void

  // The identifier stays with this opening when UIKit copies it.
  final class PreviewID: NSObject, NSCopying {
    let matches: @MainActor (LinkMenu, Snapshot) -> Bool

    init(_ matches: @escaping @MainActor (LinkMenu, Snapshot) -> Bool) {
      self.matches = matches
    }

    func copy(with zone: NSZone? = nil) -> Any { self }
  }

  func opening(_ host: SessionView, _ point: CGPoint) -> (id: PreviewID, provider: Provider)? {
    guard let scene = host.snapshot, let menu = source(host) else { return nil }
    let before = scene.header
    let destination = scene.hrefValue(id)
    let item = navigationItem
    let opening = NSObject()
    let key = Unmanaged.passUnretained(Self.token).toOpaque()
    objc_setAssociatedObject(host, key, opening, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let valid: @MainActor (Snapshot) -> Bool = { [weak host, weak self, weak opening] live in
      guard opening != nil, let host, let self, let root = self.source(host) else { return false }
      return before.session == live.header.session && before.generation == live.header.generation
        && live.hrefValue(self.id) == destination && root.node == menu.node
        && root.generation == menu.generation && self.navigationItem === item
    }
    // Refresh from this opening without dispatching the context action again.
    func present(
      _ host: SessionView, _ link: LinkMenu, _ scene: Snapshot,
      _ complete: ([UIMenuElement]) -> Void
    ) {
      let items = menuElements(host, scene, menu, of: link.id, valid: valid)
      _ = OpenMenu(host, link, items) { [weak link] host in
        guard let host, let link, let live = host.snapshot, valid(live) else { return (nil, []) }
        return (link.title(host), menuElements(host, live, menu, of: link.id, valid: valid))
      }
      complete(items)
    }
    let provider: Provider = { [weak host, weak self] complete in
      guard let host, let self, let current = host.snapshot, host.acknowledgement == nil,
        valid(current)
      else { return complete([]) }
      guard let (aim, value) = self.action(host, point) else {
        return present(host, self, current, complete)
      }
      guard let target = current.nativeTarget(aim),
        host.postNativeInput(target, .contextmenu, value: value)
      else { return complete([]) }
      // A repeated aim may succeed without changing any row.
      host.runPosted(shown: true, immediately: host.canResolveMenuNow) {
        [weak host, weak self] delivered in
        guard delivered, let host, let self, let applied = host.snapshot, valid(applied) else {
          return complete([])
        }
        present(host, self, applied, complete)
      }
    }
    let preview = PreviewID { [weak self] link, scene in link === self && valid(scene) }
    return (preview, provider)
  }

  // A deferred placeholder changes the size of the menu during the lift.
  // Only use one while a previous input is still in flight.
  static func menu(_ host: SessionView, _ link: LinkMenu, _ provider: @escaping Provider)
    -> UIMenu?
  {
    guard host.canResolveMenuNow else {
      let opened = link.title(host)
      return UIMenu(
        title: opened,
        children: [
          UIDeferredMenuElement { [weak host, weak link] complete in
            provider { items in
              complete(items)
              // The input in flight can change the title, and UIKit asks only for the rows.
              // An update in the turn that gives it the rows has no effect.
              DispatchQueue.main.async {
                guard let host, let link, !items.isEmpty else { return }
                let title = link.title(host)
                if title == opened { return }
                link.updateVisibleMenu { _ in UIMenu(title: title, children: items) }
              }
            }
          }
        ])
    }
    var items: [UIMenuElement] = []
    provider { items = $0 }
    return items.isEmpty ? nil : UIMenu(title: link.title(host), children: items)
  }

  private func title(_ host: SessionView) -> String {
    guard let scene = host.snapshot, let menu = source(host) else { return "" }
    return menuTitle(scene, menu.node)
  }

  /// The element whose `contextmenu` action runs before the menu opens, and the value of the event.
  func action(_ host: SessionView, _ point: CGPoint) -> (UInt32, String)? {
    if let scene = host.snapshot, menuOwner(host, scene, id) != id { return (id, "") }
    return linkContext(host, self, point) ?? (id, "")
  }

  func source(_ host: SessionView) -> ExactSceneNode? {
    guard let view, view.window != nil, (view as? UIControl)?.isEnabled != false,
      host.views[id] === view, let snapshot = host.snapshot,
      let owner = menuOwner(host, snapshot, id),
      let binding: ExactSceneContextMenu = snapshot.row(owner, .contextmenu)
    else { return nil }
    if view is UIControl {
      guard snapshot.acceptsTarget(id, generation: generation) else { return nil }
    } else {
      // A plain row receives context events without accepting a control press.
      guard let row = snapshot.node(id), row.generation == generation, !snapshot.inert(id),
        row.flags & (SceneFlag.nativeContextMenu | SceneFlag.disabled)
          == SceneFlag.nativeContextMenu
      else { return nil }
    }
    return snapshot.node(binding.target)
  }

  // A link can stay mounted while UIKit replaces the page at the top of its stack.
  private var navigationItem: UINavigationItem? {
    var responder = view?.next
    while let current = responder, !(current is UIViewController) { responder = current.next }
    return (responder as? UIViewController)?.navigationController?.topViewController?.navigationItem
  }
}

@MainActor
func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {
  let current = view.interactions.first { $0 is LinkMenu } as? LinkMenu
  let binding: ExactSceneContextMenu? = node.flatMap { node in
    guard let scene = host.snapshot, holdMenu(scene, node.node) == nil,
      let owner = menuOwner(host, scene, node.node)
    else { return nil }
    return scene.row(owner, .contextmenu)
  }
  let sameLink = current?.id == node?.node && current?.generation == node?.generation
  if binding != nil && sameLink && current?.delegate === host { return }
  if let current { view.removeInteraction(current) }
  if let node, binding != nil { view.addInteraction(LinkMenu(host, node)) }
}

extension SessionView: UIContextMenuInteractionDelegate {
  fileprivate var canResolveMenuNow: Bool { postedRuns == 0 }

  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
    highlightPreviewForItemWithIdentifier identifier: NSCopying
  ) -> UITargetedPreview? {
    guard let link = interaction as? LinkMenu, let scene = snapshot,
      let preview = configuration.identifier as? LinkMenu.PreviewID, preview.matches(link, scene),
      let view = link.view
    else { return nil }
    if let row = rowPreview(self, link, scene, preview) { return row }
    guard let target = linkPreviewTarget(view) else { return nil }
    let plain = UIPreviewParameters()
    plain.backgroundColor = .clear
    let parameters = linkLiftParameters(scene, link.id, view) ?? plain
    let shown = UITargetedPreview(view: view, parameters: parameters, target: target)
    liftPreview(self, link.id, shown)
    return shown
  }

  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint
  ) -> UIContextMenuConfiguration? {
    guard let link = interaction as? LinkMenu, let opening = link.opening(self, location) else {
      return nil
    }
    let providers = linkProviders(self, link, opening.id, opening.provider)
    let configuration = UIContextMenuConfiguration(
      identifier: opening.id, previewProvider: providers.preview
    ) {
      [weak self, weak link] _ in
      guard let self, let link else { return nil }
      return LinkMenu.menu(self, link, providers.actions)
    }
    let binding: ExactSceneContextMenu? = snapshot.flatMap { scene in
      menuOwner(self, scene, link.id).flatMap { scene.row($0, .contextmenu) }
    }
    configuration.preferredMenuElementOrder = menuElementOrder(binding?.menu_order)
    return configuration
  }
}

private func rowPreview(_: some UIView, _: LinkMenu, _: Snapshot, _: LinkMenu.PreviewID)
  -> UITargetedPreview?
{ nil }

typealias LinkProviders = (
  actions: LinkMenu.Provider, preview: UIContextMenuContentPreviewProvider?
)

@MainActor private func linkProviders(
  _: some UIView, _: LinkMenu, _: LinkMenu.PreviewID, _ actions: @escaping LinkMenu.Provider
) -> LinkProviders { (actions, nil) }

@MainActor private func liftPreview(_: some UIView, _: UInt32, _: NSObject) {}
