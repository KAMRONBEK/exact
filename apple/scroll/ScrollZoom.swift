import UIKit

// The recognizer lives only on a zoomable scroll, even when double tap is disabled.
private final class PhotoTap: UITapGestureRecognizer, UIGestureRecognizerDelegate {
  weak var child: UIView?
  weak var installedDelegate: UIScrollViewDelegate?
  var generation: UInt32 = 0
  var source: String?
  var frame = CGRect.zero
  var extent = CGSize.zero
  var focus: CGPoint?
  var pending: (CGFloat, CGPoint)?
  var owner: UInt32?
  var applying = false
  var last: String?

  // Measure from the middle of the fitted image, including any letterboxing.
  func fitted(_ child: UIView) -> CGSize {
    let box = child.bounds.size
    guard let image = child as? UIImageView, let size = resolvedSceneImage(image)?.size,
      size.width > 0, size.height > 0
    else { return box }
    if image.contentMode == .center { return size }
    guard image.contentMode == .scaleAspectFit || image.contentMode == .scaleAspectFill
    else { return box }
    let x = box.width / size.width
    let y = box.height / size.height
    let k = image.contentMode == .scaleAspectFit ? min(x, y) : max(x, y)
    return CGSize(width: size.width * k, height: size.height * k)
  }

  func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    var hit = touch.view
    while let current = hit, current !== view {
      if current is UIControl || current is UITextView || current is UIScrollView { return false }
      hit = current.superview
    }
    return true
  }
}

class ZoomScroll: ZoomScrollBase {
  fileprivate var photo: PhotoTap? { gestureRecognizers?.first { $0 is PhotoTap } as? PhotoTap }

  // VoiceOver needs a focusable element for the zoom actions. Keep a compound child's
  // controls reachable, and speak a single photo through the scroll that zooms it.
  private var spokenPhoto: UIView? {
    guard #available(iOS 17, *), maximumZoomScale > 1, UIAccessibility.isVoiceOverRunning,
      let image = photo?.child as? UIImageView, image.isAccessibilityElement
    else { return nil }
    return image
  }

  override var isAccessibilityElement: Bool {
    get { spokenPhoto != nil || super.isAccessibilityElement }
    set { super.isAccessibilityElement = newValue }
  }

  override var accessibilityLabel: String? {
    get {
      let label = super.accessibilityLabel
      if let label, !label.isEmpty { return label }
      return spokenPhoto?.accessibilityLabel ?? label
    }
    set { super.accessibilityLabel = newValue }
  }

  override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
    guard super.gestureRecognizerShouldBegin(gesture) else { return false }
    guard maximumZoomScale > 1, gesture === panGestureRecognizer, gesture.numberOfTouches == 1
    else { return true }
    let pan = panGestureRecognizer
    let delta = pan.translation(in: self)
    let direction = delta == .zero ? pan.velocity(in: self) : delta
    let across = abs(direction.x) > abs(direction.y)
    func travels(_ scroll: UIScrollView) -> Bool {
      let inset = scroll.adjustedContentInset
      let d = across ? direction.x : direction.y
      let offset = across ? scroll.contentOffset.x + inset.left : scroll.contentOffset.y + inset.top
      let end =
        across
        ? scroll.contentSize.width + inset.left + inset.right - scroll.bounds.width
        : scroll.contentSize.height + inset.top + inset.bottom - scroll.bounds.height
      return d > 0 ? offset > 0.5 : offset < end - 0.5
    }
    if travels(self) { return true }
    // Let the page take a drag that starts at the photo's edge.
    var parent = superview
    while let view = parent {
      if let outer = view as? UIScrollView, outer.isScrollEnabled, travels(outer) { return false }
      parent = view.superview
    }
    return true
  }

  fileprivate func settled() {
    guard let tap = photo, let id = tap.owner, !tap.applying,
      let host = delegate as? SessionView, host.views[id] === self,
      let child = tap.child, child.frame.width > 0, child.frame.height > 0,
      !isDragging, !isDecelerating, !isZooming, !isZoomBouncing
    else { return }
    let frame = child.frame
    let x = max(0, min(1, (bounds.midX - frame.minX) / frame.width))
    let y = max(0, min(1, (bounds.midY - frame.minY) / frame.height))
    let value = "\(zoomScale),\(x),\(y)"
    guard tap.last != value else { return }
    tap.last = value
    postZoom(host, id, value)
  }

  fileprivate func alignPhoto() {
    guard let tap = photo, let child = tap.child else { return }
    let size = child.frame.size
    func axis(
      _ port: CGFloat, _ drawn: CGFloat, _ start: CGFloat, _ length: CGFloat, _ content: CGFloat
    )
      -> (CGFloat, CGFloat)
    {
      if drawn <= port { return (port / 2, port) }
      if length <= port { return (drawn / 2, drawn) }
      return (start + drawn / 2, drawn + content - length)
    }
    let f = tap.frame
    let (x, w) = axis(bounds.width, size.width, f.minX, f.width, tap.extent.width)
    let (y, h) = axis(bounds.height, size.height, f.minY, f.height, tap.extent.height)
    child.center = CGPoint(x: x, y: y)
    let extent = CGSize(width: w, height: h)
    if contentSize != extent { contentSize = extent }
  }

  @discardableResult private func magnify(_ scale: CGFloat, at point: CGPoint) -> Bool {
    guard let child = photo?.child else { return false }
    let next = min(maximumZoomScale, max(1, scale))
    guard next != zoomScale else { return false }
    let p = child.convert(point, from: self)
    let rect = CGRect(
      x: p.x - (point.x - bounds.minX) / next,
      y: p.y - (point.y - bounds.minY) / next, width: bounds.width / next,
      height: bounds.height / next)
    if next == 1 {
      setZoomScale(1, animated: !UIAccessibility.isReduceMotionEnabled)
    } else {
      zoom(to: rect, animated: !UIAccessibility.isReduceMotionEnabled)
    }
    if UIAccessibility.isReduceMotionEnabled { settled() }
    return true
  }

  @objc fileprivate func togglePhoto(_ tap: UITapGestureRecognizer) {
    magnify(zoomScale > 1 ? 1 : 2, at: tap.location(in: self))
  }

  @available(iOS 17.0, *)
  override func accessibilityZoomIn(at point: CGPoint) -> Bool {
    magnify(zoomScale * 2, at: point)
  }
  @available(iOS 17.0, *)
  override func accessibilityZoomOut(at point: CGPoint) -> Bool {
    magnify(zoomScale / 2, at: point)
  }
}

extension SessionView {
  @objc func viewForZooming(in scroll: UIScrollView) -> UIView? {
    (scroll as? ZoomScroll)?.photo?.child
  }

  @objc func scrollViewDidEndZooming(
    _ scroll: UIScrollView, with view: UIView?, atScale scale: CGFloat
  ) {
    (scroll as? ZoomScroll)?.settled()
  }

  @objc func scrollViewDidZoom(_ scroll: UIScrollView) {
    (scroll as? ZoomScroll)?.alignPhoto()
  }
}

@MainActor func reportSettledZoom(_ host: SessionView, _ scroll: UIScrollView) {
  (scroll as? ZoomScroll)?.settled()
}

@MainActor func retireScrollZoom(_ view: UIView, keepingDisplay: Bool) {
  if !keepingDisplay { resetScrollZoom(view) }
}

@MainActor func resetScrollZoom(_ view: UIView) {
  guard let scroll = view as? ZoomScroll, let tap = scroll.photo else { return }
  tap.owner = nil
  scroll.setZoomScale(1, animated: false)
  scroll.maximumZoomScale = 1
  scroll.removeGestureRecognizer(tap)
  if let delegate = tap.installedDelegate, scroll.delegate === delegate {
    scroll.delegate = nil
  }
  if #available(iOS 17, *) { scroll.accessibilityTraits.remove(.supportsZoom) }
}

// Applying the unscaled extent even briefly clamps the current pan to the layout bounds.
@MainActor func zoomOwnsExtent(_ scroll: UIScrollView) -> Bool { scroll.zoomScale != 1 }

@MainActor func rememberPhotoZoom(_ host: SessionView, _ frames: Set<UInt32>) {
  for id in frames {
    let view = host.views[id]
    guard let scroll = (view as? ZoomScroll) ?? (view?.superview as? ZoomScroll),
      scroll.zoomScale > 1, let tap = scroll.photo, let child = tap.child
    else { continue }
    let size = tap.fitted(child)
    guard size.width > 0, size.height > 0 else { continue }
    tap.focus = CGPoint(
      x: (scroll.bounds.midX - child.center.x) / (size.width * scroll.zoomScale),
      y: (scroll.bounds.midY - child.center.y) / (size.height * scroll.zoomScale))
  }
}

@MainActor private func resolvedSceneImage(_ image: some UIImageView) -> UIImage? { image.image }
private func zoomSource(_: some UIView) -> String? { nil }
private func zoomDoubleTap<T>(_: T, _: UInt32) -> Bool { true }

@MainActor func applyScrollZoom(
  _ host: SessionView, _ revision: Revision, _ scene: Snapshot, _ changed: Set<UInt32>
) {
  for id in zoomChanges(revision, scene, changed) {
    guard let scroll = host.views[id] as? ZoomScroll else { continue }
    let limit = zoomLimit(scene, id)
    if limit == 0 && scroll.photo == nil { continue }
    guard let key = scene.children(id).first, let child = host.views[key],
      child.superview === scroll, let node = scene.node(key), let (_, frame) = host.placement(key)
    else {
      resetScrollZoom(scroll)
      continue
    }
    if limit == 0 {
      resetScrollZoom(scroll)
      child.frame = frame
      scroll.contentSize = scene.scrollExtent(id)
      continue
    }
    let tap = scroll.photo ?? PhotoTap(target: scroll, action: #selector(ZoomScroll.togglePhoto))
    tap.applying = true
    defer { tap.applying = false }
    let mounting = tap.view == nil
    if mounting {
      tap.numberOfTapsRequired = 2
      tap.delegate = tap
      scroll.addGestureRecognizer(tap)
    }
    if scroll.delegate == nil {
      tap.installedDelegate = host
      scroll.delegate = host
    }
    let source = zoomSource(child)
    if child !== tap.child || tap.generation != node.generation || tap.source != source {
      scroll.setZoomScale(1, animated: false)
      scroll.contentOffset = .zero
      tap.focus = nil
      tap.pending = nil
      tap.last = nil
      tap.child = child
      tap.generation = node.generation
      tap.source = source
    }
    tap.frame = frame
    tap.extent = scene.scrollExtent(id)
    tap.isEnabled = limit > 1 && zoomDoubleTap(scene, id)
    if scroll.maximumZoomScale != limit { scroll.maximumZoomScale = limit }
    if scroll.zoomScale > limit { scroll.setZoomScale(limit, animated: false) }
    if #available(iOS 17, *) {
      if limit > 1 {
        scroll.accessibilityTraits.insert(.supportsZoom)
      } else {
        scroll.accessibilityTraits.remove(.supportsZoom)
      }
    }
    let (scale, centre, reports) = zoomSettings(scene, id)
    if !reports { tap.last = nil }
    tap.owner = reports ? id : nil
    if mounting && scale > 1 { tap.pending = (scale, centre) }
    let restoring = tap.pending != nil
    if let (initial, point) = tap.pending {
      guard !scroll.bounds.isEmpty, !child.bounds.isEmpty else { continue }
      tap.pending = nil
      scroll.setZoomScale(min(limit, initial), animated: false)
      tap.focus = CGPoint(x: point.x - 0.5, y: point.y - 0.5)
    }
    scroll.alignPhoto()
    if let focus = tap.focus {
      tap.focus = nil
      let size = restoring ? child.bounds.size : tap.fitted(child)
      let port = scroll.bounds.size
      func offset(
        _ middle: CGFloat, _ fraction: CGFloat, _ length: CGFloat, _ p: CGFloat, _ end: CGFloat
      ) -> CGFloat {
        max(0, min(middle + fraction * length * scroll.zoomScale - p / 2, end - p))
      }
      scroll.contentOffset = CGPoint(
        x: offset(child.center.x, focus.x, size.width, port.width, scroll.contentSize.width),
        y: offset(child.center.y, focus.y, size.height, port.height, scroll.contentSize.height))
    }
  }
}
