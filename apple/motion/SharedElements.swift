import ObjectiveC
import UIKit

/// Pairs on adjacent pages of one stack (LLP 1013.000). The upper view travels with UIKit's
/// transition so that a Back swipe can hold it in place or reverse it.
@MainActor private final class SharedElements {
  static let key = unsafeBitCast(SharedElements.self, to: UnsafeRawPointer.self)
  /// The element beneath, by the one above.
  var sources: [UInt32: UInt32] = [:]
  /// The pairs of a page that this revision closes, whose nodes are gone.
  struct Pair {
    let node: UInt32
    weak var element: UIView?
    weak var paint: CALayer?
    let source: UInt32
  }
  var closing: [Pair] = []
  /// A node that only paints or groups needs a view to fly. Keep that view until the node goes
  /// away, even when the page above closes and the pair disappears.
  var raised: Set<UInt32> = []
  let active = NSHashTable<PageProgress>.weakObjects()
  var pending: [() -> Void] = []

  static func of(_ host: SessionView) -> SharedElements {
    if let held = objc_getAssociatedObject(host, key) as? SharedElements { return held }
    let made = SharedElements()
    objc_setAssociatedObject(host, key, made, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return made
  }
}

/// Note the pairs of a revision before it removes a view.
@MainActor func raisedNodes(_ host: SessionView, _ revision: SceneRevision, _ ids: [UInt32])
  -> [UInt32]
{
  let shared = SharedElements.of(host)
  shared.closing.removeAll()
  if host.snapshot?.header.whole != 0 {
    shared.sources.removeAll()
    shared.raised.removeAll()
  }
  // Removing a node also removes its source without a separate table removal.
  for row in revision.removals {
    let node = UInt32(truncatingIfNeeded: row.key)
    if row.table == SceneTable.node.rawValue {
      shared.raised.remove(node)
    } else if row.table != SceneTable.routesource.rawValue {
      continue
    }
    if let source = shared.sources.removeValue(forKey: node), let view = host.views[node],
      host.keepsDepartingAttachment(view.layer)
    {
      shared.closing.append(
        .init(node: node, element: view, paint: host.independentPaint(node), source: source))
    }
  }
  for row in revision.route_sources where host.entryByNode[row.node] == nil {
    shared.sources[row.node] = row.source
    shared.raised.formUnion([row.node, row.source])
  }
  return ids + revision.route_sources.flatMap { [$0.node, $0.source] }
}

@MainActor func sharesElement(_ host: SessionView, _ node: ExactSceneNode) -> Bool {
  SharedElements.of(host).raised.contains(node.node)
}

/// A push starts during layout, before the revision mounts the new page's elements. A pop can
/// start in finishPendingPops, after the revision has removed them from the view index.
@MainActor func syncSharedElements(_ host: SessionView, applying: Bool) {
  let shared = SharedElements.of(host)
  if applying {
    // Keep retirement, row reuse and style changes in the page's own layer tree.
    for progress in shared.active.allObjects { progress.suspend() }
  } else {
    for progress in shared.active.allObjects { progress.resume(host) }
    let pending = shared.pending
    shared.pending.removeAll()
    for start in pending { start() }
  }
}

@MainActor func closeSharedElements(_ host: SessionView) {
  guard let shared = objc_getAssociatedObject(host, SharedElements.key) as? SharedElements else {
    return
  }
  shared.pending.removeAll()
  for progress in shared.active.allObjects { progress.finish() }
  objc_setAssociatedObject(host, SharedElements.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func flySharedElements(_ host: SessionView, _ nav: UINavigationController) {
  guard let change = nav.transitionCoordinator, change.isAnimated,
    !UIAccessibility.isReduceMotionEnabled, let from = change.viewController(forKey: .from),
    let to = change.viewController(forKey: .to), nav.topViewController === to
  else { return }
  let opens = nav.viewControllers.contains(from)
  let (above, beneath) = opens ? (to, from) : (from, to)
  if #available(iOS 18.0, *), above.preferredTransition != nil { return }
  let shared = SharedElements.of(host)
  let closing = shared.closing
  guard !shared.sources.isEmpty || !closing.isEmpty else { return }

  let progress = PageProgress()
  shared.active.add(progress)
  let start = { [weak host] in
    guard let host else { return }
    let pairs = SharedElements.of(host).sources.map { node, source in
      SharedElements.Pair(
        node: node, element: host.views[node], paint: host.independentPaint(node), source: source)
    }
    let flights = (pairs + closing).compactMap { pair -> Flight? in
      guard let element = pair.element, let source = host.views[pair.source] else { return nil }
      return Flight(
        pair.node, pair.source, element, paint: pair.paint, from: source,
        background: host.independentPaint(pair.source),
        above: above, beneath: beneath, opens: opens, change)
    }
    progress.start(flights, host)
  }
  progress.alpha = 0
  change.containerView.addSubview(progress)
  if !change.animate(
    alongsideTransition: { _ in
      progress.alpha = 1
      if host.installing { shared.pending.append(start) } else { start() }
    }, completion: { _ in progress.finish() })
  {
    progress.finish()
  }
}

/// UIKit animates the probe even when the new element isn't mounted yet. Its presentation
/// opacity follows the finger, including a pause or a reversal, on the same clock as the page.
@MainActor private final class PageProgress: UIView {
  private var flights: [Flight] = []
  private var link: CADisplayLink?
  private var last: Float = 0

  func start(_ flights: [Flight], _ host: SessionView) {
    guard !flights.isEmpty, superview != nil else { return }
    self.flights = flights
    UIView.performWithoutAnimation { for flight in flights { flight.start(host, 0) } }
    let link = CADisplayLink(target: self, selector: #selector(step))
    link.add(to: .main, forMode: .common)
    self.link = link
  }

  func suspend() {
    for flight in flights { flight.land() }
  }

  func resume(_ host: SessionView) {
    guard flights.first?.superview == nil else { return }
    flights.removeAll { !$0.canResume(host) }
    if flights.isEmpty, link != nil { finish() }
    for flight in flights { flight.start(host, CGFloat(last)) }
  }

  @objc private func step() {
    guard let value = layer.presentation()?.opacity, value != last else { return }
    last = value
    for flight in flights { flight.fly(CGFloat(value)) }
  }

  func finish() {
    link?.invalidate()
    link = nil
    suspend()
    flights.removeAll()
    removeFromSuperview()
  }
}

// An app without images has no view that waits for pixels.
private func lendPixels<T: UIView>(_: T, from _: UIView) {}

private func outerShadowLayers(_: some UIView, _: UInt32) -> [CALayer] { [] }

/// The moving view uses its original parent's coordinates so it can still receive layout updates.
@MainActor private final class Flight: UIView {
  private let node, sourceID: UInt32
  private let element: UIView
  private let source: UIView
  private let paint: CALayer?
  private let background: CALayer?
  private var hiddenLayers = [CALayer]()
  #if UNIFORM
    private var lift: UniformLift?
  #endif
  private weak var parent: UIView?
  private let slot = UIView()
  private let pages: (above: UIView, beneath: UIView)
  private let opens: Bool
  private let container: UIView
  /// What the source shows, for an element that looks different.
  private let picture = UIImageView()
  private var home: (frame: CGRect, radius: CGFloat, clips: Bool)
  private var paintRadius: CGFloat = 0
  private var maskPosition = CGPoint.zero

  init?(
    _ node: UInt32, _ sourceID: UInt32, _ element: UIView, paint: CALayer?, from source: UIView,
    background: CALayer?,
    above: UIViewController, beneath: UIViewController,
    opens: Bool, _ change: UIViewControllerTransitionCoordinator
  ) {
    guard let parent = element.superview, let page = above.viewIfLoaded,
      let under = beneath.viewIfLoaded, element.isDescendant(of: page),
      source.isDescendant(of: under),
      Self.shows(element, in: page), Self.shows(source, in: under), !Self.keepsPlace(element)
    else { return nil }
    (self.node, self.sourceID) = (node, sourceID)
    self.paint = paint
    self.background = background
    (self.element, self.source, self.parent, self.opens) = (element, source, parent, opens)
    pages = (page, under)
    container = change.containerView
    home = (element.frame, element.layer.cornerRadius, element.clipsToBounds)
    slot.isHidden = true
    super.init(frame: .zero)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
  }
  required init?(coder: NSCoder) { fatalError() }

  /// Whether a part of the view is in the page and in every box around it that clips.
  private static func shows(_ view: UIView, in page: UIView) -> Bool {
    guard view.transform.isIdentity, view.layer.mask?.affineTransform().isIdentity != false else {
      return false
    }
    var (box, seen) = (view, view.bounds)
    while box !== page, let outer = box.superview {
      if box.isHidden || box.alpha == 0 { return false }
      seen = box.convert(seen, to: outer)
      if outer.clipsToBounds || outer === page { seen = seen.intersection(outer.bounds) }
      if seen.width < 1 || seen.height < 1 { return false }
      box = outer
    }
    return true
  }

  /// An editor would lose its focus, and a view with a controller its place among the others.
  private static func keepsPlace(_ view: UIView) -> Bool {
    view is UITextInput || view.next is UIViewController
      || view.subviews.contains(where: keepsPlace)
  }

  private func pose(_ rect: CGRect, radius: CGFloat) {
    let scale = max(rect.width / home.frame.width, 0.001)
    transform = CGAffineTransform(scaleX: scale, y: scale)
    let size = CGSize(width: home.frame.width, height: rect.height / scale)
    bounds = CGRect(origin: home.frame.origin, size: size)
    center = CGPoint(x: rect.midX, y: rect.midY)
    if let paint, paint.superlayer === layer {
      if paint.mask != nil || !(paint.sublayers ?? []).isEmpty {
        // Scale the border paths and their mask together in their original coordinate space.
        paint.setAffineTransform(CGAffineTransform(scaleX: 1, y: size.height / home.frame.height))
        paint.position = CGPoint(x: bounds.midX, y: bounds.midY)
      } else {
        paint.frame = bounds
        paint.cornerRadius = radius / scale
      }
    }
    for view in [element, picture] {
      view.frame = bounds
      view.layer.cornerRadius = radius / scale
    }
    #if UNIFORM
      coverElement(size)
    #endif
    if let mask = element.layer.mask {
      mask.setAffineTransform(CGAffineTransform(scaleX: 1, y: size.height / home.frame.height))
      mask.position = CGPoint(
        x: maskPosition.x, y: maskPosition.y * size.height / home.frame.height)
    }
  }

  #if UNIFORM
    /// The renderer drew the element at its own size, which now covers the box, as a photo does.
    private func coverElement(_ size: CGSize) {
      guard let drawing = element.layer.sublayers?.first(where: { $0.zPosition == uniformDepth })
      else { return }
      let own = home.frame.size
      let scale = max(1, size.height / own.height)
      let middle = element is UIImageView ? 0.5 : 0
      let at = drawing.position
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      defer { CATransaction.commit() }
      drawing.setAffineTransform(
        CGAffineTransform(
          a: scale, b: 0, c: 0, d: scale,
          tx: middle * (size.width - scale * own.width) + (scale - 1) * at.x,
          ty: middle * (size.height - scale * own.height) + (scale - 1) * at.y))
    }
  #endif

  /// At rest each page fills the transition container. Convert within each page so UIKit's
  /// slide does not move the element a second time.
  func fly(_ progress: CGFloat) {
    guard let parent, element.superview === self else { return }
    let upper = parent.convert(home.frame, to: pages.above)
    let lower = source.convert(source.bounds, to: pages.beneath)
    let t = opens ? progress : 1 - progress
    func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + t * (b - a) }
    pose(
      CGRect(
        x: mix(lower.minX, upper.minX), y: mix(lower.minY, upper.minY),
        width: mix(lower.width, upper.width), height: mix(lower.height, upper.height)),
      radius: mix(source.layer.cornerRadius, home.radius))
    picture.alpha = 1 - t
  }

  func canResume(_ host: SessionView) -> Bool {
    guard let parent, element.superview === parent, element.isDescendant(of: pages.above),
      host.views[sourceID] === source, source.isDescendant(of: pages.beneath),
      host.independentPaint(sourceID) === background,
      Self.shows(element, in: pages.above), Self.shows(source, in: pages.beneath)
    else { return false }
    // UIKit still owns a popped page after the revision retires its nodes.
    if host.views[node] == nil { return !opens && element.tag == Int(node) }
    return host.views[node] === element && host.independentPaint(node) === paint
      && SharedElements.of(host).sources[node] == sourceID
  }

  func start(_ host: SessionView, _ progress: CGFloat) {
    guard let parent else { return }
    home = (element.frame, element.layer.cornerRadius, element.clipsToBounds)
    paintRadius = paint?.cornerRadius ?? 0
    if let mask = element.layer.mask { maskPosition = mask.position }
    lendPixels(element, from: source)
    if picture.image == nil {
      let format = UIGraphicsImageRendererFormat(for: source.traitCollection)
      picture.image = UIGraphicsImageRenderer(bounds: source.bounds, format: format).image {
        #if UNIFORM
          let (size, scale) = (source.bounds.size, source.traitCollection.displayScale)
          uniformStill(host, sourceID, size, scale, whole: true)?.draw(at: source.bounds.origin)
        #endif
        background?.render(in: $0.cgContext)
        source.layer.render(in: $0.cgContext)
      }
      picture.contentMode = .scaleAspectFill
      picture.clipsToBounds = true
    }
    #if UNIFORM
      lift = UniformLift(host, [node, sourceID], now: true)
    #endif
    // A slot preserves both orders even when adjacent views leave and return together.
    parent.insertSubview(slot, aboveSubview: element)
    parent.layer.insertSublayer(slot.layer, above: element.layer)
    let shadows = outerShadowLayers(host, node) + outerShadowLayers(host, sourceID)
    hiddenLayers = ([source.layer, background].compactMap { $0 } + shadows).filter { !$0.isHidden }
    for layer in hiddenLayers { layer.isHidden = true }
    container.addSubview(self)
    if let paint { layer.addSublayer(paint) }
    addSubview(element)
    addSubview(picture)
    element.clipsToBounds = home.clips || home.radius > 0 || source.layer.cornerRadius > 0
    fly(progress)
  }

  /// Return the element to its place among the views and the bare layers of its parent.
  func land() {
    guard superview != nil else { return }
    #if UNIFORM
      lift = nil
    #endif
    for layer in hiddenLayers { layer.isHidden = false }
    hiddenLayers.removeAll()
    if let parent = slot.superview, element.superview === self {
      parent.insertSubview(element, belowSubview: slot)
      parent.layer.insertSublayer(element.layer, below: slot.layer)
      element.frame = home.frame
      #if UNIFORM
        coverElement(home.frame.size)
      #endif
      element.layer.cornerRadius = home.radius
      element.clipsToBounds = home.clips
      if let mask = element.layer.mask {
        mask.setAffineTransform(.identity)
        mask.position = maskPosition
      }
      if let paint, paint.superlayer === layer {
        paint.setAffineTransform(.identity)
        paint.frame = home.frame
        paint.cornerRadius = paintRadius
        parent.layer.insertSublayer(paint, below: element.layer)
      }
    }
    slot.removeFromSuperview()
    removeFromSuperview()
  }
}
