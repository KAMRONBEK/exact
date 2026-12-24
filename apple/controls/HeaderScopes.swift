import UIKit

extension SearchEvents {
  func searchBar(_ bar: UISearchBar, selectedScopeButtonIndexDidChange index: Int) {
    guard let host = current(bar), let scene = host.snapshot,
      let (id, generation) = objc_getAssociatedObject(bar, Self.key) as? (UInt32, UInt32)
    else { return }
    if let value = scene.searchChoice(
      id, generation, index, restore: { bar.selectedScopeButtonIndex = $0 })
    {
      host.deliverSelectValue(id, value)
    }
  }

  func syncSearchScopes(
    _ host: SessionView, _ bar: UISearchBar, _ scene: Snapshot, _ item: ExactSceneChromeItem?
  ) {
    guard let item, let node = scene.node(item.node),
      scene.acceptsTarget(item.node, generation: node.generation)
    else {
      if bar.scopeButtonTitles != nil {
        objc_setAssociatedObject(bar, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        bar.scopeButtonTitles = nil
        bar.accessibilityLabel = nil
      }
      return
    }
    if #available(iOS 16.0, *), bar.scopeButtonTitles == nil,
      let visit = host.entryByNode[item.route]?.visit
    {
      host.controllers[visit]?.navigationItem.searchController?.scopeBarActivation =
        .onSearchActivation
    }
    objc_setAssociatedObject(
      bar, Self.key, (item.node, node.generation), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let (titles, selected) = scene.searchOptions(item.node)
    if bar.scopeButtonTitles != titles { bar.scopeButtonTitles = titles }
    if bar.selectedScopeButtonIndex != selected { bar.selectedScopeButtonIndex = selected }
    bar.accessibilityLabel = scene.name(item.node)
  }
}
