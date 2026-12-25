@MainActor func checkSides(
  _ window: UIWindow, _ host: SessionView, _ anchor: UIButton, _ dialogs: DialogHost,
  _ frames: inout [String], _ check: (Bool, String) -> Void,
  _ require: (String, @MainActor () -> Bool) async -> Bool
) async {
  let bounds = window.bounds
  check(window.traitCollection.horizontalSizeClass == .regular, "expected a regular-width iPad")
  host.semanticContentAttribute = .forceRightToLeft
  host.snapshot?.sizes[2] = (320, 240)
  anchor.bounds.size = CGSize(width: 40, height: 40)
  guard let root = window.rootViewController as? LifecycleRootController else {
    return check(false, "missing presenter")
  }
  anchor.center = CGPoint(x: bounds.midX, y: bounds.midY)
  host.snapshot?.dialogs[2]?.side = 4
  root.skipOnce = true
  dialogs.show(2, invoker: 50, animated: false)
  anchor.isHidden = true
  dialogs.retryPendingShows()
  anchor.isHidden = false
  anchor.center.x += 1
  guard let retry = dialogs.controllers[2]?.popoverPresentationController,
    await require(
      "retry", { retry.presentedViewController.view.window === window && !dialogs.moving })
  else { return }
  check(retry.sourceItem == nil && retry.permittedArrowDirections.isEmpty, "retry lost fallback")
  dialogs.close(2)
  guard await require("retry closed", { root.presentedViewController == nil && !dialogs.moving })
  else { return }
  let openings: [(String, UInt32)] = [
    ("center", 4), ("center", 3), ("center", 1), ("center", 2), ("center", 0),
    ("adaptive", 4), ("press", 4), ("clipped", 4), ("edge", 4),
  ]
  for (name, side) in openings {
    let adaptive = name == "adaptive"
    let press = name == "press"
    let clipped = name == "clipped"
    let edge = name == "edge"
    anchor.center.x = adaptive ? bounds.maxX - 120 : edge ? bounds.maxX - 40 : bounds.midX
    let clip = UIView(frame: bounds)
    if clipped {
      clip.clipsToBounds = true
      clip.frame.origin.y = anchor.center.y
      host.addSubview(clip)
      anchor.center.y = 0
      clip.addSubview(anchor)
    }
    host.snapshot?.dialogs[2]?.side = side
    host.snapshot?.dialogs[2]?.has_detents = adaptive ? 1 : 0
    if adaptive || press { dialogs.refresh(replaced: [2]) }
    if press {
      UIView.performWithoutAnimation { check(dialogs.activate(50), "press") }
    } else {
      dialogs.show(2, invoker: 50, animated: false)
    }
    guard let panel = dialogs.controllers[2], let pop = panel.popoverPresentationController,
      await require("presentation", { panel.view.window === window && !dialogs.moving })
    else { return }
    func measure(_ label: String, _ expected: UInt32, width: CGFloat = 320) {
      let p = panel.view.convert(panel.view.bounds, to: window)
      let a = anchor.convert(anchor.bounds, to: window)
      let actual: UInt32 =
        p.minX >= a.maxX
        ? 4
        : p.maxX <= a.minX
          ? 3
          : p.maxY <= a.minY ? 1 : p.minY >= a.maxY ? 2 : 0
      let sample =
        "\(label) \(expected) -> \(actual) panel \(p) anchor \(a) window \(window.bounds)"
      frames.append(sample)
      check(expected == 0 ? pop.permittedArrowDirections == .any : actual == expected, sample)
      check(abs(p.width - width) < 1, "\(label) width \(p.width)")
    }
    if press {
      guard await require("updated press", { pop.arrowDirection == .right }) else { return }
    }
    measure(name, adaptive || press || edge ? 3 : side)
    if clipped {
      check(pop.sourceItem == nil, "a clipped word used its whole frame")
      anchor.center.x = bounds.maxX - 40
      guard await require("moved clipped word", { pop.arrowDirection == .right }) else { return }
      measure("clipped moved", 3)
      host.addSubview(anchor)
      anchor.center.y = bounds.midY
      clip.removeFromSuperview()
    }
    if edge {
      anchor.center.x = bounds.midX
      guard await require("moved anchor", { pop.arrowDirection == .left }) else { return }
      measure("moved", 4)
      root.additionalSafeAreaInsets.right = 100
      host.layoutIfNeeded()
      guard await require("right inset", { pop.arrowDirection == .right }) else { return }
      measure("inset \(host.safeAreaInsets)", 3)
      root.additionalSafeAreaInsets = .zero
      host.layoutIfNeeded()
      guard await require("inset removed", { pop.arrowDirection == .left }) else { return }
      anchor.center.x += 35
      host.snapshot?.sizes[2] = (390, 240)
      dialogs.refresh(replaced: [], reframed: [2], animated: false)
      guard
        await require(
          "wider content", { pop.arrowDirection == .right && panel.view.bounds.width == 390 })
      else { return }
      measure("wider", 3, width: 390)
      host.snapshot?.sizes[2] = (320, 240)
      dialogs.refresh(replaced: [], reframed: [2], animated: false)
      guard
        await require(
          "restored width", { pop.arrowDirection == .left && panel.view.bounds.width == 320 })
      else { return }
      window.frame.size.width = anchor.frame.maxX + 120
      window.layoutIfNeeded()
      guard await require("narrow window", { pop.arrowDirection == .right }) else { return }
      measure("narrow", 3)
      anchor.center.x = window.bounds.midX
      guard
        await require(
          "neither side fits", { pop.arrowDirection == .up || pop.arrowDirection == .down })
      else { return }
      measure("automatic", 0)
    }
    dialogs.close(2)
    guard await require("dismissal", { panel.presentingViewController == nil && !dialogs.moving })
    else { return }
  }
}
