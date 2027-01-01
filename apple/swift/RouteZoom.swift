import UIKit

/// A page grows out of the element that its route names with `navigationSource` and shrinks back
/// into it. A tap or a swipe during the zoom turns it around.
@MainActor func routeTransition(
  _ host: SessionView, _ entry: ExactSceneEntry, _ page: UIViewController
) {
  guard #available(iOS 18.0, *) else { return }
  let row: ExactSceneRouteSource? = host.snapshot?.row(entry.node, .routesource)
  guard let row, !UIAccessibility.isReduceMotionEnabled else {
    page.preferredTransition = nil
    return
  }
  let options = UIViewController.Transition.ZoomOptions()
  // UIKit's own drag and pinch close the page without asking a guarded Back, and a page can
  // begin to guard Back while it is open.
  options.interactiveDismissShouldBegin = { [weak host] in
    $0.willBegin && host?.entryByNode[entry.node]?.backGuarded != true
  }
  // Without a view on the screen, UIKit uses the middle of the page.
  page.preferredTransition = .zoom(options: options) { [weak host] zoom in
    // A box that paints nothing has no view. The first element in it stands for it.
    var source = row.source
    while host?.views[source] == nil, let first = host?.snapshot?.children(source).first {
      source = first
    }
    guard let view = host?.views[source], let window = view.window,
      window.bounds.intersects(view.convert(view.bounds, to: window))
    else { return nil }
    if let host { liftPreview(host, source, zoom.zoomedViewController) }
    return view
  }
}

/// A list can mount the source again as another node while its page is open.
@MainActor func applyRouteSources(_ host: SessionView, _ revision: SceneRevision) {
  for row in revision.route_sources {
    if let entry = host.snapshot?.entries.first(where: { $0.node == row.node }),
      let page = host.controllers[entry.visit]
    {
      routeTransition(host, entry, page)
    }
  }
}

/// The page on top while a zoom to it or from it still runs.
@MainActor func zoomingTop(_ nav: UINavigationController) -> UIViewController? {
  guard #available(iOS 18.0, *), let top = nav.topViewController,
    top.viewIfLoaded?.window != nil, !nav.view.isHidden,
    let change = nav.transitionCoordinator, !change.isInteractive, !change.initiallyInteractive,
    change.viewController(forKey: .to) === top,
    let from = change.viewController(forKey: .from)
  else { return nil }
  let page = nav.viewControllers.contains(from) ? top : from
  return page.preferredTransition == nil ? nil : top
}

@MainActor private func liftPreview(_: some UIView, _: UInt32, _: NSObject) {}
