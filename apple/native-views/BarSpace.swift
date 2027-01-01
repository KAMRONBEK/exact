import UIKit

/// The room that a bottom bar takes in the scroll view of a module (LLP 1263.000 D5.1).
/// The module owns the insets. The bar adds its share and takes off the same share.
@MainActor private final class BarSpace {
  static let key = unsafeBitCast(BarSpace.self, to: UnsafeRawPointer.self)

  private struct Edge {
    var own: CGFloat
    var written: CGFloat

    init(_ value: CGFloat) { (own, written) = (value, value) }

    /// A value that the bar did not write is the module's own.
    mutating func add(_ share: CGFloat, to current: CGFloat) -> CGFloat {
      if current != written { own = current }
      written = own + share
      return written
    }
  }

  private weak var box: SceneNativeViewContainer?
  private(set) weak var scroll: UIScrollView?
  private var share: (content: CGFloat, track: CGFloat) = (0, 0)
  private var content = Edge(0)
  private var track = Edge(0)
  private var followsEnd = false
  private var writing = false
  private var insets: [NSKeyValueObservation] = []
  private var path: [ObjectIdentifier] = []
  private var places: [NSKeyValueObservation] = []

  init(_ box: SceneNativeViewContainer) { self.box = box }

  func reserve(_ row: ExactSceneScrollPolicy) {
    guard let box else { return }
    let next = box.contentScrollView
    if next !== scroll || (next == nil && !insets.isEmpty) {
      release()
      scroll = next
      if let next { adopt(next) }
    }
    watchPlace(of: next, in: box)
    let wanted = (content: CGFloat(row.content_bottom), track: CGFloat(row.vertical_bottom))
    guard let next, wanted != share || changed(next) else { return }
    share = wanted
    write(next, followingEnd: Self.restsAtEnd(next))
  }

  func release() {
    insets = []
    places = []
    path = []
    share = (0, 0)
    if let scroll {
      self.scroll = nil
      write(scroll, followingEnd: Self.restsAtEnd(scroll))
    }
  }

  private func adopt(_ scroll: UIScrollView) {
    content = Edge(scroll.contentInset.bottom)
    track = Edge(scroll.verticalScrollIndicatorInsets.bottom)
    // UIKit moves a list at its end when an inset shrinks, so read the place before the change.
    insets = [\UIScrollView.contentInset, \.verticalScrollIndicatorInsets].map { edge in
      scroll.observe(edge, options: .prior) { [weak self] _, change in
        let prior = change.isPrior
        MainActor.assumeIsolated { self?.moduleWrites(prior) }
      }
    }
  }

  private func moduleWrites(_ isPrior: Bool) {
    guard !writing, let scroll else { return }
    if isPrior {
      followsEnd = Self.restsAtEnd(scroll)
    } else if changed(scroll) {
      write(scroll, followingEnd: followsEnd)
    }
  }

  // UIKit also reports writes to other edges, including repeated assignments.
  private func changed(_ scroll: UIScrollView) -> Bool {
    scroll.contentInset.bottom != content.written
      || scroll.verticalScrollIndicatorInsets.bottom != track.written
  }

  private func write(_ scroll: UIScrollView, followingEnd: Bool) {
    writing = true
    defer { writing = false }
    let inset = scroll.contentInset.bottom
    let bottom = content.add(share.content, to: inset)
    if bottom != inset { scroll.contentInset.bottom = bottom }
    let indicator = scroll.verticalScrollIndicatorInsets.bottom
    let end = track.add(share.track, to: indicator)
    if end != indicator { scroll.verticalScrollIndicatorInsets.bottom = end }
    if followingEnd {
      scroll.contentOffset.y = max(-scroll.adjustedContentInset.top, Self.end(scroll))
    }
  }

  private static func end(_ scroll: UIScrollView) -> CGFloat {
    scroll.contentSize.height + scroll.adjustedContentInset.bottom - scroll.bounds.height
  }

  /// A list that fits rests at its top. A moving list stays with UIKit.
  private static func restsAtEnd(_ scroll: UIScrollView) -> Bool {
    let pixel = 0.5 / max(1, scroll.traitCollection.displayScale)
    let end = end(scroll)
    return !scroll.isTracking && !scroll.isDragging && !scroll.isDecelerating
      && scroll.bounds.height > 0 && end > pixel - scroll.adjustedContentInset.top
      && scroll.contentOffset.y >= end - pixel
  }

  /// UIKit does not tell the container when a module exchanges a view further down.
  private func watchPlace(of scroll: UIScrollView?, in box: SceneNativeViewContainer) {
    var views: [UIView] = [box]
    if let scroll {
      var parent = scroll.superview
      while let view = parent, view !== box {
        views.append(view)
        parent = view.superview
      }
    } else {
      // Until the module nominates a scroll view, any wrapper can gain it.
      guard path.isEmpty else { return }
      var index = 0
      while index < views.count {
        views.append(contentsOf: views[index].subviews)
        index += 1
      }
    }
    let next = (views + [scroll].compactMap { $0 }).map(ObjectIdentifier.init)
    guard next != path else { return }
    path = next
    places = views.map {
      $0.layer.observe(\.sublayers) { [weak self] _, _ in
        MainActor.assumeIsolated {
          if self?.scroll == nil { self?.path = [] }
          self?.box?.setNeedsLayout()
        }
      }
    }
    if let scroll {
      places.append(
        scroll.observe(\.isHidden) { [weak self] _, _ in
          MainActor.assumeIsolated { self?.box?.setNeedsLayout() }
        })
    }
  }
}

@MainActor private func barSpace(_ box: SceneNativeViewContainer) -> BarSpace? {
  objc_getAssociatedObject(box, BarSpace.key) as? BarSpace
}

@MainActor func refreshBarSpace(_ box: SceneNativeViewContainer) {
  guard box.instance != nil,
    let row: ExactSceneScrollPolicy = box.session?.snapshot?.row(box.nodeId, .scrollpolicy)
  else { return retireBarSpace(box) }
  let space = barSpace(box) ?? BarSpace(box)
  objc_setAssociatedObject(box, BarSpace.key, space, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  space.reserve(row)
}

@MainActor func retireBarSpace(_ parent: UIView) {
  guard let box = parent as? SceneNativeViewContainer, let space = barSpace(box) else { return }
  space.release()
  objc_setAssociatedObject(box, BarSpace.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func settleBarSpaces(_ host: SessionView, _ revision: Revision) {
  func refresh(_ view: UIView?) {
    if let box = view as? SceneNativeViewContainer { refreshBarSpace(box) }
  }
  if revision.header.whole != 0 { return host.views.values.forEach(refresh) }
  for row in revision.scroll_policies { refresh(host.views[row.node]) }
  for row in revision.removals where row.table == SceneTable.scrollpolicy.rawValue {
    refresh(host.views[UInt32(truncatingIfNeeded: row.key)])
  }
}
