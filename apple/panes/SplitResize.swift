import UIKit

@available(iOS 26.0, *)
@MainActor func resizeContainer(_ host: SessionView, _ nav: UINavigationController)
  -> UIViewController?
{
  ResizableSplit(host, nav)
}

@available(iOS 26.0, *)
private final class ResizableSplit: DetailSplit, UIGestureRecognizerDelegate {
  override func viewDidLoad() {
    super.viewDidLoad()
    let touch = UIPanGestureRecognizer(target: self, action: #selector(tracking))
    touch.delegate = self
    view.addGestureRecognizer(touch)
  }

  func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    let x = touch.location(in: view).x
    let leading =
      view.effectiveUserInterfaceLayoutDirection == .rightToLeft ? view.bounds.width - x : x
    return route != nil && abs(leading - projected) <= 20
  }

  func gestureRecognizer(
    _ recognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool { true }

  @objc private func tracking(_ pan: UIPanGestureRecognizer) {
    if pan.state == .changed, minimumPrimaryColumnWidth == maximumPrimaryColumnWidth,
      let route, let spec = host?.routeSplitWidths()[route]
    {
      minimumPrimaryColumnWidth = spec.min
      maximumPrimaryColumnWidth = spec.max
    }
  }

  private var route: UInt32?
  private var projected: CGFloat = 0
  private var pending = false

  private func splitRoute(_ primary: UIViewController?) -> UInt32? {
    guard let node = primary?.viewIfLoaded?.tag else { return nil }
    return host?.entryByNode[UInt32(clamping: node)]?.route
  }

  override func primaryWidth(_ primary: UINavigationController, width: CGFloat, placing: Bool)
    -> CGFloat
  {
    let next = splitRoute(primary.topViewController)
    if !placing, route == next, route != nil, width == projected {
      // The engine is echoing UIKit's measurement. Writing it back interrupts tracking.
      return preferredPrimaryColumnWidth
    }
    // UIKit remembers the last divider across windows. Hold this session's
    // width until UIKit starts a new drag at the seam.
    projected = width
    minimumPrimaryColumnWidth = width
    maximumPrimaryColumnWidth = width
    if let next, let spec = host?.routeSplitWidths()[next], spec.max > spec.min {
      route = next
      preferredSplitBehavior = .tile
      minimumSecondaryColumnWidth = 240
    } else {
      route = nil
      preferredSplitBehavior = .automatic
      minimumSecondaryColumnWidth = UISplitViewController.automaticDimension
    }
    return width
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    guard let route, !pending, primaryColumnWidth.rounded() != projected else { return }
    pending = true
    // Read the settled column after containment and safe area callbacks finish.
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      pending = false
      guard self.route == route, view.window != nil, !isCollapsed,
        displayMode == .oneBesideSecondary, let host, let session = host.session,
        let primary = viewController(for: .primary) as? UINavigationController,
        splitRoute(primary.topViewController) == route,
        let width = UInt32(exactly: primaryColumnWidth.rounded()), width > 0,
        CGFloat(width) != projected
      else { return }
      projected = CGFloat(width)
      let status = exact_session_set_split_width(session, route, width)
      if status > 0 { host.take() }
    }
  }
}
