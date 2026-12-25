import UIKit

/// Whether a view does something of its own while a finger rests on it.
@MainActor func ownsHold(_ view: UIView) -> Bool {
  view.gestureRecognizers?.contains {
    $0 is ExactReorderRecognizer || ($0 as? ExactGestureBridge)?.dsl.contains("long-press") == true
  } == true
}
