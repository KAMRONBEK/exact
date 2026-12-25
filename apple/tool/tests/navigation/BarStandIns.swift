import UIKit

// The app build writes these for an app without a default or prominent bar button
// or a search field.
@MainActor func applyBarConfirmation(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32)
  -> Bool
{ false }
@MainActor func applyBarProminence(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32) {}
@MainActor func searchToolbarItem(_ item: UINavigationItem) -> UIBarButtonItem? { nil }
