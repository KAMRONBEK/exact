import UIKit

@MainActor func cullRows(_ scroll: SceneScroll) { RowCull.attached(scroll)?.layout(scroll) }
@MainActor func releaseRowCull(_ layer: CALayer) { RowCull.release(layer) }
@MainActor func cullAfterApply(_ host: SessionView) { RowCull.afterApply(host) }
@MainActor func pauseRowCull(_ view: UIView) -> (() -> Void)? { RowCull.pause(view) }
func hiddenForHit(_ view: UIView) -> Bool { view.layer.isHidden }
func skipHiddenLayer(_ view: UIView) -> Bool { hiddenForHit(view) }
@MainActor func hiddenForPicture(_ layer: CALayer) -> Bool {
  layer.isHidden && RowCull.owner(layer) == nil
}
@MainActor func showForPicture(_ layer: CALayer) { RowCull.showForPicture(layer) }
