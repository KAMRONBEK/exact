import UIKit

@MainActor
func applyBarConfirmation(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32) -> Bool {
  guard let row: ExactSceneChromeItem = scene.row(id, .chromeitem), row.flags & (1 << 12) != 0
  else { return false }
  if #available(iOS 26, *) {
    if item.style != .prominent { item.style = .prominent }
  } else {
    item.style = .done
  }
  return true
}
