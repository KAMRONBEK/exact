import UIKit

@objc(ExactSearchAction) final class SearchAction: UIButton {
  var previous: (UIView?, UITextField.ViewMode) = (nil, .never)
  var binding: (id: UInt32, generation: UInt32) = (0, 0)

  override func accessibilityActivate() -> Bool {
    guard isEnabled else { return false }
    sendActions(for: .touchUpInside)
    return true
  }
}

extension SearchEvents {
  // Keep Cancel and Clear in UIKit's trailing slot. The leading slot travels
  // with the field even while search covers the navigation buttons.
  func syncSearchControls(_ host: SessionView, _ bar: UISearchBar, _ scene: Snapshot) {
    let field = bar.searchTextField
    let old = field.leftView as? SearchAction
    guard let row: ExactSceneChromeItem = scene.row(id, .chromeitem),
      let parent = UInt32(exactly: scene.parent(id))
    else { return }
    let item = scene.children(parent).lazy.compactMap {
      scene.row($0, .chromeitem) as ExactSceneChromeItem?
    }.first { $0.flags & 2048 != 0 && $0.header == row.header }
    let selector = (item?.flags ?? 0) & 1024 != 0
    if let old, item == nil || selector {
      (field.leftView, field.leftViewMode) = old.previous
    }
    syncSearchScopes(host, bar, scene, selector ? item : nil)
    guard !selector, let item, let node = scene.node(item.node) else { return }
    let action = item.node
    let bound = old.flatMap { $0.binding == (action, node.generation) ? $0 : nil }
    let button = bound ?? SearchAction(type: .system)
    if bound == nil {
      button.binding = (action, node.generation)
      button.previous = old?.previous ?? (field.leftView, field.leftViewMode)
      button.addAction(
        UIAction { [weak field, weak button] _ in
          guard let field, let button, field.leftView === button,
            let host = searchFieldOwner(field), let scene = host.snapshot,
            scene.acceptsTarget(action, generation: button.binding.generation)
          else { return }
          host.dispatchPress(action, generation: button.binding.generation, snapshot: scene)
        }, for: .touchUpInside)
      field.leftView = button
      field.leftViewMode = .always
    }
    let (title, _, label) = decodeChromeItemSpec(host.chromeSideText(.chromeitem, action))
    button.accessibilityIdentifier = host.testIdentifier(action)
    button.accessibilityLabel = label.isEmpty ? title : label
    button.setTitle(title.isEmpty ? label : title, for: .normal)
    button.isEnabled = scene.acceptsTarget(action, generation: node.generation)
    button.isSelected = item.flags & 512 != 0
    button.sizeToFit()
  }
}

// A scope label or an ancestor's input gate can change without a new chrome row.
@MainActor func searchControlUpdate(_ scene: Snapshot, _ touched: Set<UInt32>, _ gates: Set<UInt32>)
  -> Bool
{
  func owns(_ id: UInt32) -> Bool {
    guard let row: ExactSceneChromeItem = scene.row(id, .chromeitem) else { return false }
    return row.flags & 2048 != 0
  }
  return !gates.isEmpty
    || touched.contains { owns($0) || UInt32(exactly: scene.parent($0)).map(owns) == true }
}
