import UIKit

/// On iOS 26 a bar over a hard edge follows a light or dark change at once only where the scroll
/// view itself is opaque (LLP 1172.002 E7). A layer under the view paints the scroller's box, so
/// the view takes the box's colour too, where that is opaque and all that the box shows.
@MainActor func paintScrollGround(_ session: SessionView, _ id: UInt32) {
  guard #available(iOS 26.0, *), let scroll = session.views[id] as? UIScrollView else { return }
  let row: ExactSceneScrollEdge? = session.snapshot?.row(id, .scrolledge)
  guard row != nil || ScrollEdgeHost.attached(to: session)?.isTracking(id) == true else { return }
  let ground = row.flatMap { scrollGround(session, id, $0) }
  if scroll.backgroundColor != ground { scroll.backgroundColor = ground }
}

@MainActor private func scrollGround(
  _ session: SessionView, _ id: UInt32, _ row: ExactSceneScrollEdge
) -> UIColor? {
  guard row.effect == 2 || row.hard & ~row.hidden != 0, let scene = session.snapshot,
    let paint: ExactScenePaint = scene.row(id, .paint),
    paint.background_light & paint.background_dark & 0xFF == 0xFF,
    (scene.row(id, .material) as ExactSceneMaterial?) == nil,
    (scene.row(id, .boxshadow) as ExactSceneBoxShadow?) == nil,
    (scene.row(id, .effect) as ExactSceneEffect?)?.opacity ?? 1 == 1,
    let layer = session.layers[id], layer.mask == nil, layer.contents == nil,
    layer.sublayers?.isEmpty != false, layer.borderWidth == 0, layer.cornerRadius == 0
  else { return nil }
  // A pane or a grouped list paints another colour than the row's.
  let colour = session.dynamicColor(paint.background_light, paint.background_dark)
  let looks = [UIUserInterfaceStyle.light, .dark].map(UITraitCollection.init(userInterfaceStyle:))
  let painted = looks.contains {
    colour.resolvedColor(with: $0).cgColor == layer.backgroundColor
  }
  return painted ? colour : nil
}
