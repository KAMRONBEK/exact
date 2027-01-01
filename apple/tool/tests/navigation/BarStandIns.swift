import UIKit

// The app build writes these for an app without a default or prominent bar button
// or a search field.
@MainActor func applyBarConfirmation(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32)
  -> Bool
{ false }
@MainActor func barRole(_ flags: UInt32) -> (item: UIBarButtonItem.SystemItem, word: String)? {
  nil
}
let barPlacementMask: UInt32 = 0
@MainActor func installBarPlacements(
  _: UINavigationItem, _: [UIBarButtonItem], _: [UIBarButtonItem]
) {}
@MainActor func applyBarPriority(_: UIBarButtonItem, _: UInt32) {}
@MainActor func applyBarAxis(_ item: UIBarButtonItem, _ flags: UInt32) {}
@MainActor func applyBarProminence(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32) {}
@MainActor func searchToolbarItem(_ item: UINavigationItem) -> UIBarButtonItem? { nil }

extension Snapshot {
  func firstChild(_ id: UInt32, only: Bool) -> UInt32? {
    let kids = children(id)
    return only && kids.count != 1 ? nil : kids.first
  }
}
