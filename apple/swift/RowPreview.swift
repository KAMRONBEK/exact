import UIKit

// Express the source axes in the destination, including any intervening scales.
@MainActor private func basis(_ from: UIView, _ to: UIView, _ origin: CGPoint) -> CGAffineTransform
{
  let p = from.convert(origin, to: to)
  let x = from.convert(CGPoint(x: origin.x + 1, y: origin.y), to: to)
  let y = from.convert(CGPoint(x: origin.x, y: origin.y + 1), to: to)
  return CGAffineTransform(
    a: x.x - p.x, b: x.y - p.y, c: y.x - p.x, d: y.y - p.y, tx: p.x, ty: p.y)
}

@MainActor func cardOutline(_ owner: UIView, _ row: UIView) -> UIBezierPath? {
  let layer = owner.layer
  if let mask = layer.mask as? CAShapeLayer, let path = mask.path {
    let outline = UIBezierPath(cgPath: path)
    outline.apply(basis(owner, row, mask.frame.origin))
    return outline
  }
  guard owner.clipsToBounds, layer.cornerRadius > 0 else { return nil }
  // CACornerMask and UIRectCorner use the same four bits in UIKit coordinates.
  let radius = layer.cornerRadius
  let outline = UIBezierPath(
    roundedRect: owner.bounds,
    byRoundingCorners: UIRectCorner(rawValue: layer.maskedCorners.rawValue),
    cornerRadii: CGSize(width: radius, height: radius))
  outline.apply(basis(owner, row, .zero))
  return outline
}

@MainActor func rowPreview(
  _ host: SessionView, _ link: LinkMenu, _ scene: Snapshot, _ opening: LinkMenu.PreviewID
)
  -> UITargetedPreview?
{
  guard let linkView = link.view, !linkView.isHidden, !linkView.bounds.isEmpty,
    let id = UInt32(exactly: scene.parent(link.id)), let row = host.views[id],
    linkView.superview === row, let parent = UInt32(exactly: scene.parent(id)),
    let card = row.superview, let window = row.window, !row.bounds.isEmpty, !row.isHidden
  else { return nil }
  let wrapper: ExactSceneSite? = scene.row(parent, .site)
  let swipe = (wrapper?.grouped_edges ?? 0) & (16 | 256) != 0
  let site: ExactSceneSite? = swipe ? wrapper : scene.row(id, .site)
  let grouped = (site?.grouped_edges ?? 0) & 1 != 0
  let container = swipe ? UInt32(exactly: scene.parent(parent)) : parent
  guard grouped || container.map(scene.role) == .list else { return nil }
  let middle = CGPoint(x: row.bounds.midX, y: row.bounds.midY)
  var axes = basis(row, window, middle)
  let center = CGPoint(x: axes.tx, y: axes.ty)
  axes.tx = 0
  axes.ty = 0
  let determinant = axes.a * axes.d - axes.b * axes.c
  guard determinant.isFinite, determinant != 0 else { return nil }
  let target = UIPreviewTarget(container: window, center: center, transform: axes)
  let parameters = UIPreviewParameters()
  parameters.backgroundColor = .clear
  if grouped, let owner = swipe ? card.superview : card,
    let outline = cardOutline(owner, row)
  {
    let bounds = CGPath(rect: row.bounds, transform: nil)
    parameters.visiblePath = UIBezierPath(cgPath: outline.cgPath.intersection(bounds))
  }
  // UIKit briefly drops its platter clip. Give the live row the clipped paint
  // for this opening without moving either the view or its sibling layer.
  for layer in row.layer.sublayers ?? [] where layer is PreviewLayer {
    layer.removeFromSuperlayer()
  }
  let preview = UITargetedPreview(view: row, parameters: parameters, target: target)
  if let paint = host.independentPaint(id) {
    let fill = PreviewPaint(paint, row, parameters.visiblePath)
    let key = Unmanaged.passUnretained(preview).toOpaque()
    objc_setAssociatedObject(preview, key, fill, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  host.holdRow(row, opening)
  liftPreview(host, id, preview)
  return preview
}

private final class PreviewLayer: CALayer {}

private final class PreviewPaint {
  let layer = PreviewLayer()

  @MainActor init(_ paint: CALayer, _ row: UIView, _ outline: UIBezierPath?) {
    layer.frame = row.bounds
    layer.contents =
      UIGraphicsImageRenderer(bounds: row.bounds).image { context in
        outline?.addClip()
        paint.render(in: context.cgContext)
      }.cgImage
    // The original sibling sits behind the entire row, including negative z-index children.
    layer.zPosition = row.layer.sublayers?.reduce(0) { min($0, $1.zPosition) } ?? 0
    row.layer.insertSublayer(layer, at: 0)
  }

  deinit { layer.removeFromSuperlayer() }
}

// UIKit reads the live subtree until dismissal finishes, even after a menu
// action deletes the row. Overlapping dismissals release only their own row.
@MainActor private enum RowLifts {
  static let key = NSObject()
  typealias Table = NSMapTable<LinkMenu.PreviewID, UIView>
}

@MainActor func menuHoldsRow(_ host: SessionView, _ view: UIView) -> Bool {
  guard let rows = host.liftedRows?.objectEnumerator() else { return false }
  while let row = rows.nextObject() as? UIView {
    if view.isDescendant(of: row) { return true }
  }
  return false
}

extension SessionView {
  fileprivate var liftedRows: RowLifts.Table? {
    get {
      objc_getAssociatedObject(self, Unmanaged.passUnretained(RowLifts.key).toOpaque())
        as? RowLifts.Table
    }
    set {
      objc_setAssociatedObject(
        self, Unmanaged.passUnretained(RowLifts.key).toOpaque(), newValue,
        .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  fileprivate func holdRow(_ row: UIView, _ opening: LinkMenu.PreviewID) {
    if liftedRows == nil { liftedRows = .weakToWeakObjects() }
    liftedRows?.setObject(row, forKey: opening)
  }

  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration,
    animator: UIContextMenuInteractionAnimating?
  ) {
    guard let opening = configuration.identifier as? LinkMenu.PreviewID else { return }
    let release = { [weak self] in
      self?.liftedRows?.removeObject(forKey: opening)
      if self?.liftedRows?.count == 0 { self?.liftedRows = nil }
    }
    if let animator { animator.addCompletion(release) } else { release() }
  }

  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
    dismissalPreviewForItemWithIdentifier identifier: NSCopying
  ) -> UITargetedPreview? {
    let preview = contextMenuInteraction(
      interaction, configuration: configuration,
      highlightPreviewForItemWithIdentifier: identifier)
    return preview?.view === interaction.view ? nil : preview
  }
}

@MainActor private func liftPreview(_: some UIView, _: UInt32, _: NSObject) {}
