import UIKit

// Read the current checkmarks when UIKit opens the menu. A change to a
// collection does not replace the bar button or interrupt its presentation.
@MainActor
func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? {
  guard let scene = host.snapshot, let target = menuTarget(scene, id) else { return nil }
  orderBarMenu(scene, id, item)
  let deferred = UIDeferredMenuElement.uncached { [weak host, weak item] complete in
    complete(barMenuElements(host, id, item))
  }
  return UIMenu(title: menuTitle(scene, target), children: [deferred])
}

@MainActor
private func orderBarMenu(_ scene: Snapshot, _ id: UInt32, _ item: UIBarButtonItem) {
  let opener: ExactSceneInvocation? = scene.row(id, .invocation)
  let order = menuElementOrder(opener?.menu_order)
  if item.preferredMenuElementOrder != order { item.preferredMenuElementOrder = order }
}

// A bar item stays while its menu's title or order changes.
@MainActor
func refreshBarMenus(_ host: SessionView) {
  guard let scene = host.snapshot else { return }
  for (id, item) in host.projectedBarItems {
    guard let menu = item.menu else { continue }
    guard let target = menuTarget(scene, id) else {
      item.preferredMenuElementOrder = .automatic
      continue
    }
    let titled = menu.titled(menuTitle(scene, target))
    if titled !== menu { item.menu = titled }
    orderBarMenu(scene, id, item)
  }
}

@MainActor
func barMenuElements(_ host: SessionView?, _ id: UInt32, _ item: UIBarButtonItem?)
  -> [UIMenuElement]
{
  guard let host, let item, let window = host.window,
    let (controller, button) = host.sharingBarItem(id, in: window), button === item,
    let snapshot = host.snapshot, let parent = snapshot.node(id),
    let target = menuTarget(snapshot, id), let menu = snapshot.node(target)
  else { return [] }
  let pop = snapshot.inert(menu.node) ? BarPop(host, controller) : nil
  let opening = snapshot.header
  return menuElements(host, snapshot, menu, pop: pop?.select) { [weak host, weak item] live in
    guard let host, let item, item.isEnabled, let window = host.window,
      live.header.session == opening.session, live.header.generation == opening.generation,
      host.sharingBarItem(id, in: window)?.1 === item
    else { return false }
    return live.acceptsTarget(id, generation: parent.generation) && menuTarget(live, id) == target
  }
}
