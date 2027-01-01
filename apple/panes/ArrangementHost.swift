import ObjectiveC
import UIKit

@inline(__always) private func nativeViewsShown(_: some UIView) {}

@MainActor
func arrangementCapability(_ host: SessionView) -> UInt32 {
  if #available(iOS 27.1, *) { return 1 << 31 }
  return 0
}

@MainActor
func arrangedParent(_ host: SessionView, _ id: UInt32) -> UIView? {
  if #available(iOS 27.1, *) { return Arrangements.installed(host)?.roots[id]?.view }
  return nil
}

@MainActor
func coveredArrangementRoots(_ host: SessionView) -> Set<UInt32>? {
  if #available(iOS 27.1, *) { return Arrangements.installed(host)?.covered() }
  return nil
}

/// What the arrangement makes of the pane that holds `node` (`exact_session_update_view_geometry`).
@MainActor
func arrangementState(_ host: SessionView, _ node: UInt32) -> UInt8 {
  guard #available(iOS 27.1, *), let state = Arrangements.installed(host) else { return 0 }
  return state.placement(host, node)
}

@MainActor
func closeArrangements(_ host: SessionView) {
  if #available(iOS 27.1, *) { Arrangements.installed(host)?.close(host) }
}

@MainActor
func arrangementOwnsBar(_ host: SessionView, _ controller: UIViewController) -> Bool {
  if #available(iOS 27.1, *) {
    return Arrangements.installed(host)?.ownsBar(controller) == true
  }
  return false
}

@MainActor
@discardableResult
func syncArrangements(
  _ host: SessionView, _ revision: Revision, moved: Bool = false,
  routeBars: () -> Void = {}
) -> Bool {
  if #available(iOS 27.1, *), let scene = host.snapshot {
    return Arrangements.sync(host, scene, revision, moved, routeBars)
  }
  routeBars()
  return false
}

@MainActor
func reportArrangedOwners(_ host: SessionView, in tabs: UITabBarController? = nil) {
  guard #available(iOS 27.1, *), let state = Arrangements.installed(host) else { return }
  for pane in state.roots.values where tabs == nil || pane.tabBarController === tabs {
    pane.report()
  }
}

/// For an app that links no paint: its panes have none.
@MainActor private func needsFullscreenBackdrop(_: some UIView, _: UInt32) -> Bool { true }

/// Where it is clear, leaves to the pane behind it the touches that nothing in it takes.
@available(iOS 27.1, *)
private final class PrimaryPaneView: UIView {
  private var observation: NSKeyValueObservation?
  private var orient: ((UIInterfaceOrientation) -> Void)?

  override func didMoveToWindow() {
    super.didMoveToWindow()
    watchOrientation()
  }

  private func watchOrientation() {
    observation = nil
    guard let orient else { return }
    observation = window?.windowScene?.observe(\.effectiveGeometry, options: [.initial]) {
      scene, _ in
      MainActor.assumeIsolated { orient(scene.effectiveGeometry.interfaceOrientation) }
    }
  }

  // The scene can rotate without a new dataset or a change to the pane bounds.
  func followEdges(
    _ edges: (portrait: NSDirectionalRectEdge, landscape: NSDirectionalRectEdge)?,
    on controller: UIArrangementViewController, animated: Bool
  ) {
    orient = nil
    if let edges {
      var applied: NSDirectionalRectEdge?
      orient = { [weak controller] orientation in
        let edge = orientation.isLandscape ? edges.landscape : edges.portrait
        guard applied != edge else { return }
        let animate = applied == nil && animated
        applied = edge
        var overlay = UIOverlayArrangement()
        var properties = overlay.defaultViewProperties
        properties.edge = edge
        overlay.setViewProperties(properties, for: .primary)
        controller?.updateArrangement(overlay, animated: animate)
      }
      orient?(
        controller.view.window?.windowScene?.effectiveGeometry.interfaceOrientation ?? .unknown)
    }
    watchOrientation()
  }

  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    let hit = super.hitTest(point, with: event)
    return hit === self && !isOpaque ? nil : hit
  }
}

private final class SecondaryPaneView: UIView {
  var contentHeight: CGFloat? {
    didSet {
      if oldValue != contentHeight { invalidateIntrinsicContentSize() }
    }
  }

  override var intrinsicContentSize: CGSize {
    guard let contentHeight else { return super.intrinsicContentSize }
    return CGSize(
      width: UIView.noIntrinsicMetric,
      height: contentHeight + safeAreaInsets.top + safeAreaInsets.bottom)
  }

  override func safeAreaInsetsDidChange() {
    super.safeAreaInsetsDidChange()
    if contentHeight != nil { invalidateIntrinsicContentSize() }
  }
}

@available(iOS 27.1, *)
extension ArrangementSettings {
  var overlayEdges: (portrait: NSDirectionalRectEdge, landscape: NSDirectionalRectEdge)? {
    guard let layout, layout.hasPrefix("overlay ") else { return nil }
    func edge(_ word: Substring) -> NSDirectionalRectEdge? {
      switch word {
      case "top": .top
      case "bottom": .bottom
      case "leading": .leading
      case "trailing": .trailing
      default: nil
      }
    }
    let words = layout.split(whereSeparator: \.isWhitespace)
    guard words.count == 3, let portrait = edge(words[1]), let landscape = edge(words[2])
    else { return nil }
    return (portrait, landscape)
  }

  // The engine admits two ordered triples. Keep the axis choice with UIKit.
  var secondaryRanges:
    (width: UISplitArrangement.DimensionRange, height: UISplitArrangement.DimensionRange)?
  {
    guard let layout, layout.hasPrefix("automatic ") else { return nil }
    func range(_ text: Substring) -> UISplitArrangement.DimensionRange? {
      let values = text.split(whereSeparator: \.isWhitespace).compactMap { Double($0.dropLast()) }
      guard values.count == 3 else { return nil }
      var range = UISplitArrangement.DimensionRange()
      range.minimum = .fractional(values[0] / 100)
      range.preferred = .fractional(values[1] / 100)
      range.maximum = .fractional(values[2] / 100)
      return range
    }
    let parts = layout.dropFirst("automatic ".count).split(separator: "/")
    guard parts.count == 2, let width = range(parts[0]), let height = range(parts[1])
    else { return nil }
    return (width, height)
  }
}

@available(iOS 27.1, *)
@MainActor
private final class Arrangements {
  private static let key = unsafeBitCast(Arrangements.self, to: UnsafeRawPointer.self)
  var roots: [UInt32: ContentPane] = [:]

  @MainActor
  private final class Pair {
    let controller = UIArrangementViewController()
    let panes: [ContentPane]
    let bar = ArrangementBar()
    var ownerNode: UInt32 = 0

    init(_ panes: [ContentPane]) {
      self.panes = panes
      controller.setViewController(panes[0], for: .primary)
      controller.setViewController(panes[1], for: .secondary)
    }
  }

  // A binding can arrive before either child mounts.
  private var bindings: [UInt32: ArrangementSettings] = [:]
  private var pairs: [UInt32: Pair] = [:]

  static func installed(_ host: SessionView) -> Arrangements? {
    objc_getAssociatedObject(host, key) as? Arrangements
  }

  func ownsBar(_ controller: UIViewController) -> Bool {
    pairs.values.contains { pair in
      guard pair.bar.settings?.title != nil, let owner = pair.controller.parent else {
        return false
      }
      return owner === controller || owner.navigationController === controller
    }
  }

  func close(_ host: SessionView) {
    for pair in pairs.values {
      if let owner = pair.controller.parent { pair.bar.release(owner) }
      pair.controller.willMove(toParent: nil)
      pair.controller.view.removeFromSuperview()
      pair.controller.removeFromParent()
    }
    objc_setAssociatedObject(host, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  func placement(_ host: SessionView, _ node: UInt32) -> UInt8 {
    var at = Int64(node)
    while at >= 0, roots[UInt32(at)] == nil { at = host.snapshot?.parent(at) ?? -1 }
    guard at >= 0, let pane = roots[UInt32(at)], pane.viewIfLoaded?.window != nil,
      let pair = pairs.values.first(where: { $0.panes.contains { $0 === pane } })
    else { return 0 }
    let first = pane === pair.panes[0]
    guard let own = pair.controller.state(for: first ? .primary : .secondary),
      let other = pair.controller.state(for: first ? .secondary : .primary)
    else { return 1 }
    // A pane that the system shows alone lies in front of nothing and beside nothing. During an
    // animated change UIKit can mark both hidden.
    guard own.isHidden == other.isHidden else { return 1 }
    let axis: UInt8 =
      switch own.splitAxis {
      case .horizontal: 1
      case .vertical: 2
      default: 0
      }
    return 1 | (own.zIndex > other.zIndex ? 2 : 0) | axis << 2
  }

  // UIKit can mark both placements hidden across an animated change.
  // Only suppress a pane when a mounted, opaque sibling covers it.
  func covered() -> Set<UInt32> {
    var hidden = Set<UInt32>()
    for pair in pairs.values {
      let container = pair.controller.viewIfLoaded
      guard let container, container.window != nil else { continue }
      func path(_ pane: ContentPane) -> [UIView] {
        var views: [UIView] = []
        var current = pane.viewIfLoaded
        while let view = current, view !== container {
          guard !view.isHidden, view.alpha > 0.01 else { return [] }
          views.append(view)
          current = view.superview
        }
        return current === container ? views : []
      }
      let first = path(pair.panes[0])
      let second = path(pair.panes[1])
      if first.isEmpty { hidden.insert(pair.panes[0].root) }
      if second.isEmpty { hidden.insert(pair.panes[1].root) }
      guard let a = first.first, let b = second.first,
        let (left, right) = zip(first.reversed(), second.reversed()).first(where: { $0 !== $1 }),
        let siblings = left.superview?.subviews,
        let l = siblings.firstIndex(of: left), let r = siblings.firstIndex(of: right)
      else { continue }
      let inFront =
        left.layer.zPosition == right.layer.zPosition
        ? l > r : left.layer.zPosition > right.layer.zPosition
      let (upper, lower) = inFront ? (a, b) : (b, a)
      guard upper.isOpaque, upper.convert(upper.bounds, to: lower).contains(lower.bounds)
      else { continue }
      hidden.insert(pair.panes[inFront ? 1 : 0].root)
    }
    return hidden
  }

  // A plain box can have no UIView. Its layer and its first mounted descendants
  // then move together when the pane gains or releases its controller.
  private func mount(_ host: SessionView, _ panes: [ContentPane]) {
    guard let scene = host.snapshot else { return }
    var views: [ObjectIdentifier: UIView] = [:]
    var layers: [ObjectIdentifier: CALayer] = [:]
    func visit(_ id: UInt32) {
      host.mount(
        id, ordering: true, tail: false, framing: true, lastView: &views, lastLayer: &layers)
      if host.views[id] == nil {
        for child in host.paintChildren(id, in: scene) { visit(child) }
      }
    }
    for pane in panes { visit(pane.root) }
  }

  static func sync(
    _ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ moved: Bool,
    _ routeBars: () -> Void
  ) -> Bool {
    let current = installed(host)
    guard current != nil || !revision.native_views.isEmpty else {
      routeBars()
      return false
    }
    let state = current ?? Arrangements()
    if current == nil {
      objc_setAssociatedObject(host, key, state, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    let changed = Set(revision.native_views.map(\.node))
    for id in changed { state.bindings[id] = readSettings(scene, id) }
    let routes = changed.union(
      revision.removals.compactMap {
        $0.table == SceneTable.nativeviewdata.rawValue ? UInt32(truncatingIfNeeded: $0.key) : nil
      })
    var bars: [(Pair, ArrangementSettings)] = []
    var claimed = Set<ObjectIdentifier>()
    var barChanged = false
    let candidates = Set(state.pairs.keys).union(state.bindings.keys)
    for id in candidates.sorted(by: { (scene.place($0) ?? .max) < (scene.place($1) ?? .max) }) {
      let pair = state.pairs[id]
      let binding: ExactSceneNativeViewData? = scene.row(id, .nativeviewdata)
      if binding == nil { state.bindings[id] = nil }
      let children = scene.children(id)
      let layout = state.bindings[id]?.layout
      let fitted = layout == "vertical-fit" || layout == "split fit"
      guard var settings = state.bindings[id], children.count == 2,
        let first = scene.node(children[0]), let second = scene.node(children[1]),
        first.kind == SceneKind.box.rawValue
          || (first.kind == SceneKind.scroll.rawValue && host.views[children[0]] is UIScrollView),
        (!fitted && second.kind == SceneKind.box.rawValue)
          || (second.kind == SceneKind.scroll.rawValue && host.views[children[1]] is UIScrollView),
        let (owner, ownerNode) = owner(host, scene, id),
        let (target, frame) = host.views[id].map({ ($0, $0.bounds) }) ?? host.placement(id)
      else {
        if let pair {
          if pair.bar.settings?.title != nil { barChanged = true }
          state.remove(host, id, pair)
        }
        continue
      }
      if let pair,
        pair.controller.parent !== owner
          || !children.elementsEqual(pair.panes.map(\.root))
          || pair.panes.contains(where: { scene.node($0.root)?.generation != $0.generation })
      {
        if pair.bar.settings?.title != nil { barChanged = true }
        state.remove(host, id, pair)
      }
      if state.pairs[id] == nil {
        let pair = Pair([
          ContentPane(
            host, children[0], first.generation,
            makePaneView: { PrimaryPaneView() }, mounted: arrangedParent),
          ContentPane(
            host, children[1], second.generation,
            makePaneView: { SecondaryPaneView() }, mounted: arrangedParent),
        ])
        state.pairs[id] = pair
        for pane in pair.panes { state.roots[pane.root] = pane }
        owner.addChild(pair.controller)
      }
      guard let pair = state.pairs[id] else { continue }
      let controller = pair.controller
      for pane in pair.panes where applyControllerMinimum(host, pane.root, pane) {
        pane.report()
      }
      let initial = pair.bar.settings == nil
      if controller.view.superview !== target {
        target.addSubview(controller.view)
        controller.view.frame = frame
      } else if controller.view.frame != frame {
        joinLayout(host) { controller.view.frame = frame }
      }
      let secondary = host.views[children[1]] as? UIScrollView
      let front = pair.panes[0].view!
      // The native view still has the previous revision's alpha until appearance is applied.
      let effect: ExactSceneEffect? = scene.row(children[0], .effect)
      let clear =
        settings.resolvedLayout.hasPrefix("overlay")
        && ((effect?.opacity ?? 1) < 1 || needsFullscreenBackdrop(host, children[0]))
      let opacityChanged = front.isOpaque == clear
      if opacityChanged {
        (front.isOpaque, front.backgroundColor) = (!clear, clear ? .clear : .systemBackground)
      }
      (pair.panes[1].view as? SecondaryPaneView)?.contentHeight =
        fitted ? secondary?.contentSize.height : nil
      let layoutChanged = settings.resolvedLayout != pair.bar.settings?.resolvedLayout
      if layoutChanged {
        let animated =
          !initial && controller.view.window != nil && !UIAccessibility.isReduceMotionEnabled
        let edges = settings.overlayEdges
        (front as? PrimaryPaneView)?.followEdges(edges, on: controller, animated: animated)
        switch settings.resolvedLayout {
        case _ where edges != nil: break
        case "horizontal":
          controller.updateArrangement(.split.axes(.horizontal), animated: animated)
        case "vertical": controller.updateArrangement(.split.axes(.vertical), animated: animated)
        case "overlay": controller.updateArrangement(.overlay, animated: animated)
        case "overlay horizontal":
          controller.updateArrangement(.overlay.axes(.horizontal), animated: animated)
        case "overlay vertical":
          controller.updateArrangement(.overlay.axes(.vertical), animated: animated)
        default:
          var split = UISplitArrangement()
          if settings.layout == "vertical-fit" { split = split.axes(.vertical) }
          var properties = split.defaultViewProperties
          if fitted {
            properties.height.minimum = .absolute(44)
            properties.height.preferred = .intrinsic
            properties.height.maximum = .fractional(1)
            split.setViewProperties(properties, for: .secondary)
          } else if let ranges = settings.secondaryRanges {
            properties.width = ranges.width
            properties.height = ranges.height
            split.setViewProperties(properties, for: .secondary)
          }
          controller.updateArrangement(split, animated: animated)
        }
      }
      if initial {
        controller.didMove(toParent: owner)
        state.mount(host, pair.panes)
      }
      // A pane can cover its sibling without either view leaving the window or changing size.
      if opacityChanged || layoutChanged { nativeViewsShown(host) }
      if settings.title != nil, !claimed.insert(ObjectIdentifier(owner)).inserted {
        settings.title = nil
      }
      if settings.title != pair.bar.settings?.title { barChanged = true }
      if moved || pair.ownerNode != ownerNode || routes.contains(ownerNode) || settings.title == nil
      {
        pair.bar.release(owner)
      }
      pair.ownerNode = ownerNode
      bars.append((pair, settings))
    }
    // A release writes the old route defaults back to the item. Finish every
    // release before installing the new defaults and choosing the reader.
    routeBars()
    for (pair, settings) in bars {
      guard let owner = pair.controller.parent else { continue }
      pair.bar.apply(
        settings, to: owner,
        primary: host.views[pair.panes[0].root] as? UIScrollView,
        secondary: host.views[pair.panes[1].root] as? UIScrollView)
      syncArrangementTitle(host, owner, pair.ownerNode)
    }
    if state.bindings.isEmpty {
      objc_setAssociatedObject(host, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    return barChanged
  }

  private static func owner(_ host: SessionView, _ scene: Snapshot, _ id: UInt32)
    -> (UIViewController, UInt32)?
  {
    var at = Int64(id)
    while at >= 0 {
      if let entry = host.entryByNode[UInt32(at)] {
        return host.controllers[entry.visit].map { ($0, entry.node) }
      }
      at = scene.parent(at)
    }
    return nil
  }

  private static func readSettings(_ scene: Snapshot, _ id: UInt32) -> ArrangementSettings? {
    let payload = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.nativeviewdata.rawValue, UInt64(id), $0)
    }
    return ArrangementSettings.decode(payload, prefix: "arranged-panes\0")
  }

  private func remove(_ host: SessionView, _ id: UInt32, _ pair: Pair) {
    pairs[id] = nil
    if let owner = pair.controller.parent {
      pair.bar.release(owner)
      if pair.ownerNode != 0, let entry = host.entryByNode[pair.ownerNode],
        host.controllers[entry.visit] === owner
      {
        syncArrangementTitle(host, owner, entry.node)
      }
    }
    pair.controller.willMove(toParent: nil)
    for pane in pair.panes where roots[pane.root] === pane {
      roots[pane.root] = nil
    }
    mount(host, pair.panes)
    nativeViewsShown(host)
    for pane in pair.panes { pane.releaseOwner() }
    pair.controller.view.removeFromSuperview()
    pair.controller.removeFromParent()
  }
}

@MainActor
private func syncArrangementTitle(_ host: SessionView, _ c: some UIViewController, _ node: UInt32) {
  syncBlankLargeTitle(host, c, node)
}
@MainActor private func syncBlankLargeTitle(_: some UIView, _: UIViewController, _: UInt32) {}
