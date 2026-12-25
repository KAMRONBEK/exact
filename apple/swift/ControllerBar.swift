import UIKit

@MainActor
func hasVerticalBar(_ controller: UIViewController) -> Bool {
  guard #available(iOS 27.1, *) else { return false }
  return controller.traitCollection.verticalBarEdge != .unspecified
}
