import UIKit

extension SessionView {
  func mountedPictureView(_ id: UInt32, in window: UIWindow) -> UIView? {
    guard let view = views[id], view.window === window, !view.bounds.isEmpty,
      snapshot?.node(id) != nil
    else { return nil }
    var parent: UIView? = view
    while let next = parent {
      if next.isHidden || next.alpha <= 0 { return nil }
      parent = next.superview
    }
    return view
  }

  func clipboardPNG(_ id: UInt32) -> Data? {
    // A fullscreen route is in the window while this view is out of it.
    guard let window = views[id]?.window, let view = mountedPictureView(id, in: window),
      pictureReady(view)
    else { return nil }
    return renderSharePicture(view, drawnPicture(id, view)).pngData()
  }

  /// What the page draws of a node below its view, for a picture that UIKit draws the view in.
  func drawnPicture(_ id: UInt32, _ view: UIView) -> UIImage? {
    drawnPicture(id, view.bounds.size, view.traitCollection.displayScale, whole: false)
  }

  func drawnPicture(_ id: UInt32, _ size: CGSize, _ scale: CGFloat, whole: Bool) -> UIImage? {
    #if UNIFORM
      return uniformStill(self, id, size, scale, whole: whole)
    #else
      return nil
    #endif
  }
}

/// Draws a view over what the page draws below it.
@MainActor func renderSharePicture(_ view: UIView, _ drawn: UIImage? = nil) -> UIImage {
  // UIKit may lay out the whole window while it draws. Keep rows in the picture
  // visible through both drawing paths, but let other lists reveal rows that
  // have just scrolled into view.
  let resume = pauseRowCull(view)
  defer { resume?() }
  let format = UIGraphicsImageRendererFormat.preferred()
  format.scale = view.traitCollection.displayScale
  return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { context in
    drawn?.draw(at: view.bounds.origin)
    if !view.drawHierarchy(in: view.bounds, afterScreenUpdates: true) {
      context.cgContext.clear(view.bounds)
      drawn?.draw(at: view.bounds.origin)
      view.layer.render(in: context.cgContext)
    }
  }
}

@MainActor func pictureReady(_ view: UIView) -> Bool {
  guard let image = view as? UIImageView else { return true }
  return resolvedSceneImage(image) != nil
}

@MainActor @inline(__always)
private func resolvedSceneImage<T: UIImageView>(_ view: T) -> UIImage? { view.image }

@inline(__always) private func pauseRowCull(_: some UIView) -> (() -> Void)? { nil }
