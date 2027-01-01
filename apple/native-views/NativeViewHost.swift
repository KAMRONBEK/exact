import Foundation
import QuartzCore

#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

#if canImport(UIKit)
  // A provider can register its own scene accessory. Keep the system configuration for it.
  @MainActor func ownsScene(_ scene: UISceneSession) -> Bool { scene.role == .windowApplication }

  @MainActor private func nativeViewOwner(_: some UIView, _: UInt32) -> UIViewController? { nil }

  func isNativeViewContainer(_ view: UIView) -> Bool { view is SceneNativeViewContainer }

  @MainActor
  func nativeAutomationSurfaces(_ entries: [Any]) -> [UIView] {
    entries.compactMap { $0 as? SceneNativeViewContainer }
  }
#endif

/// The scene owns the container. The module owns its single child.
@MainActor
final class SceneNativeViewContainer: ExactNativeView {
  private let mount = NativeMount()
  var nonce: UInt64 { mount.nonce }
  var instance: ExactNativeInstance? { mount.instance }
  #if !os(macOS)
    func setAccessoryAdopted(_ adopted: Bool) { mount.setAccessoryAdopted(adopted, on: self) }
  #endif
  private var measurementNonce: UInt64 = 0
  private typealias Measurement = (width: Float, height: Float, firstBaseline: Float?)
  private var pendingMeasurement: Measurement?
  /// The last report that the engine has applied.
  private var lastMeasurement: Measurement = (0, 0, nil)

  override init(frame: CGRect) {
    super.init(frame: frame)
    #if canImport(UIKit)
      isOpaque = false
    #else
      wantsLayer = true
      clipsToBounds = false
    #endif
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  /// Whether the host shows the page or pane that holds this view. An attached view can be in a
  /// hidden pane, or below a list of search results.
  var shown: Bool {
    guard window != nil else { return false }
    #if canImport(UIKit)
      return !sequence(first: self as UIView, next: \.superview).contains(where: \.isHidden)
        && !(session.map { searchCovers($0, self) || $0.hiddenInScene(nodeId) } ?? false)
    #else
      return !isHiddenOrHasHiddenAncestor
    #endif
  }

  func updateFrames() {
    #if os(iOS)
      mount.requestPlacement()
    #endif
    mount.events?.updateFrames()
    refreshWidgetBack(self)
  }

  #if os(iOS)
    private var readyOwner: UIViewController? {
      guard let window, !bounds.isEmpty, let session, let owner = nativeViewOwner(session, nodeId),
        !owner.isBeingDismissed, owner.viewIfLoaded?.window === window || owner.isBeingPresented
      else { return nil }
      return owner
    }
  #endif

  #if canImport(UIKit)
    private(set) weak var session: SessionView?
    private(set) var nodeId: UInt32 = 0

    override func didMoveToWindow() {
      super.didMoveToWindow()
      updateFrames()
    }

    var contentScrollView: UIScrollView? {
      guard mount.child != nil, let scroll = instance?.contentScrollView,
        scroll.isDescendant(of: self)
      else {
        return nil
      }
      return scroll
    }

    #if NAV_CHROME
      fileprivate var pendingPage: PendingPage? {
        get { objc_getAssociatedObject(self, PendingPage.key) as? PendingPage }
        set {
          objc_setAssociatedObject(
            self, PendingPage.key, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
      }

      override func willRemoveSubview(_ subview: UIView) {
        pendingPage = nil
        super.willRemoveSubview(subview)
      }
    #endif

    // Only the mounted view can claim a touch. Leave the rest to siblings below.
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
      let hit = super.hitTest(point, with: event)
      return hit === self ? nil : hit
    }

    override func layoutSubviews() {
      super.layoutSubviews()
      #if os(iOS)
        // UIKit can still be forwarding appearance during didMoveToWindow.
        if mount.contain(in: readyOwner) {
          #if NAV_CHROME
            if contentScrollView != nil {
              DispatchQueue.main.async { [weak self] in
                self?.session?.applyNavigationChrome(changed: true, coverage: [])
              }
            }
          #endif
        }
      #endif
      fitChild()
      refreshBarSpace(self)
    }
  #else
    var blocked = false
    override var isFlipped: Bool { true }

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      updateFrames()
    }
    override func viewDidHide() {
      super.viewDidHide()
      updateFrames()
    }
    override func viewDidUnhide() {
      super.viewDidUnhide()
      updateFrames()
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
      guard !blocked, !isHidden else { return nil }
      let local = convert(point, from: superview)
      guard bounds.contains(local) else { return nil }
      if let path = (layer?.mask as? CAShapeLayer)?.path, !path.contains(local) {
        return nil
      }
      let hit = super.hitTest(point)
      return hit === self && mount.child != nil ? nil : hit
    }
    override func layout() {
      super.layout()
      if let mask = layer?.mask, mask.frame != bounds { mask.frame = bounds }
      fitChild()
    }
  #endif

  func fitChild() {
    if let child = mount.child, child.frame != bounds {
      child.frame = bounds
    }
  }

  func configure(nodeId: UInt32, payload: String, sessionView: SessionView, accepted: Bool = false)
    throws
  {
    let generation = sessionView.snapshot?.node(nodeId)?.generation ?? 0
    var deferMount: (() -> Void)?
    #if canImport(UIKit)
      (session, self.nodeId) = (sessionView, nodeId)
    #else
      if sessionView.firstFrameTime == nil {
        deferMount = { sessionView.deferNativeView(self, nodeId) }
      } else if !accepted, instance == nil, let parent = superview,
        let snapshot = sessionView.snapshot
      {
        // A replacement child sees its viewport as soon as it enters the window.
        let (target, rect, origin, grid) = sessionView.placement(nodeId, in: snapshot)
        let snapped = grid.snapRect(rect, origin: origin, in: target)
        let transform: ExactSceneTransform? = snapshot.row(nodeId, .transform)
        if parent !== target || transform != nil || frameRotation != 0 || frame != snapped
          || bounds != CGRect(origin: .zero, size: snapped.size)
        {
          removeFromSuperview()
        }
      }
    #endif
    try mount.configure(
      owner: sessionView, parent: self, node: nodeId, generation: generation, payload: payload,
      accepted: accepted, deferMount: deferMount,
      shown: { [weak self] in self?.shown == true },
      measure: { [weak self, weak sessionView] size, firstBaseline in
        guard let self, let sessionView else { return }
        self.measure(size, firstBaseline, nodeId, sessionView)
      },
      deliver: { [weak self, weak sessionView] kind, value in
        guard let self, let sessionView, sessionView.views[nodeId] === self,
          sessionView.snapshot?.node(nodeId)?.generation == generation
        else { return }
        sessionView.deliverNativeViewEvent(nodeId: nodeId, kind: kind, value: value)
      })
    #if canImport(UIKit) && NAV_CHROME
      configureWidgetBack(self)
      if instance is ExactNavigationItemObserver {
        NavigationViews.register(self, on: sessionView)
      }
    #endif
    refreshBarSpace(self)
  }

  // Factories and setProps can measure while a revision is being applied.
  // Publish only the last measurement after its mount has been acknowledged.
  private func measure(
    _ size: CGSize, _ firstBaseline: CGFloat?, _ id: UInt32, _ owner: SessionView
  ) {
    let (w, h) = (Float(size.width), Float(size.height))
    guard size == .zero || (w.isFinite && h.isFinite && w > 0 && h > 0) else { return }
    let baseline = firstBaseline.map { Float($0) }
    if let baseline, !(0...h ~= baseline) {
      NSLog(
        "Exact ignored a native view's size: its first baseline %g must lie between 0 and its height %g",
        baseline, h)
      return
    }
    guard let generation = owner.snapshot?.node(id)?.generation
    else { return }
    if measurementNonce != nonce {
      measurementNonce = nonce
      lastMeasurement = (0, 0, nil)
      pendingMeasurement = nil
    }
    let scheduled = pendingMeasurement != nil
    // Two zeroes clear the size and have no baseline.
    pendingMeasurement = (w, h, h > 0 ? baseline : nil)
    if !scheduled { sendMeasurement(id, generation, owner) }
  }

  private func sendMeasurement(_ id: UInt32, _ generation: UInt32, _ owner: SessionView) {
    let mine = nonce
    queueNativeViewTurn(AppModuleHost.attached(to: owner)) { [weak self, weak owner] in
      guard let self, self.nonce == mine, let latest = self.pendingMeasurement else { return }
      self.pendingMeasurement = nil
      guard latest != self.lastMeasurement, let owner, owner.views[id] === self,
        owner.snapshot?.node(id)?.generation == generation
      else { return }
      let last = self.lastMeasurement
      guard
        acceptsSlotHeight(
          self.instance, CGSize(width: CGFloat(latest.width), height: CGFloat(latest.height)),
          CGSize(width: CGFloat(last.width), height: CGFloat(last.height)), self.mount.tag)
      else { return }
      var value = "\(latest.width),\(latest.height)"
      if let baseline = latest.firstBaseline { value += ",\(baseline)" }
      let revision = owner.snapshot?.header.revision
      let settle = { [weak self, weak owner] (applied: Bool) in
        guard let self, let owner, self.nonce == mine else { return }
        if applied {
          self.lastMeasurement = latest
          return
        }
        // The engine dropped this report for its revision. A newer report takes its place.
        guard self.pendingMeasurement == nil else { return }
        self.pendingMeasurement = latest
        if owner.snapshot?.header.revision != revision {
          self.sendMeasurement(id, generation, owner)
        } else {
          AppModuleHost.attached(to: owner)?.awaitingViews.append { [weak self, weak owner] _ in
            guard let self, let owner, self.nonce == mine else { return }
            self.sendMeasurement(id, generation, owner)
          }
        }
      }
      #if canImport(UIKit)
        owner.postNativeSize(id, value, settle)
      #else
        settle(owner.postNativeViewInput(id, generation, .intrinsicsize, value))
      #endif
    }
  }

  #if canImport(UIKit)
    func clipCorners(from paintLayer: CALayer?, hasClipRect: Bool = false) {
      // Style installs the scene clip before projecting the paint layer.
      if hasClipRect {
        if layer.cornerRadius != 0 { layer.cornerRadius = 0 }
      } else if let mask = paintLayer?.mask as? CAShapeLayer, let path = mask.path {
        let copy = (layer.mask as? CAShapeLayer) ?? CAShapeLayer()
        (copy.frame, copy.contentsScale, copy.path) = (mask.frame, mask.contentsScale, path)
        if layer.mask !== copy { layer.mask = copy }
        if layer.cornerRadius != 0 { layer.cornerRadius = 0 }
      } else if let l = paintLayer, l.cornerRadius > 0 {
        if layer.mask != nil { layer.mask = nil }
        if layer.cornerRadius != l.cornerRadius { layer.cornerRadius = l.cornerRadius }
        if layer.cornerCurve != l.cornerCurve { layer.cornerCurve = l.cornerCurve }
        if layer.maskedCorners != l.maskedCorners { layer.maskedCorners = l.maskedCorners }
      } else {
        if layer.mask != nil { layer.mask = nil }
        if layer.cornerRadius != 0 { layer.cornerRadius = 0 }
      }
      let clipped = hasClipRect || layer.mask != nil || layer.cornerRadius > 0
      if clipsToBounds != clipped { clipsToBounds = clipped }
    }
  #endif

  func teardown(keepingDisplay: Bool = false) {
    retireWidgetBack(self)
    retireNativeSlots(self)
    mount.teardown(keepingDisplay: keepingDisplay)
    lastMeasurement = (0, 0, nil)
    pendingMeasurement = nil
  }

  #if canImport(UIKit)
    func resetRecycledNativeView() {
      frame = .zero
      teardown()
      accessibilityLabel = nil
      isAccessibilityElement = false
      clipCorners(from: nil)
    }
  #endif

}

extension SessionView {
  func syncNativeViewFace(_ id: UInt32, accepted: Bool = false) throws {
    guard let snapshot, let container = views[id] as? SceneNativeViewContainer else { return }
    let payload = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.nativeviewdata.rawValue, UInt64(id), $0)
    }
    guard !payload.isEmpty else {
      container.teardown()
      return
    }
    let label = snapshot.name(id)
    let axLabel = label.isEmpty ? nil : label
    // A label alone must leave the module's own controls reachable.
    let element = axLabel != nil && snapshot.role(id) != .none
    #if canImport(UIKit)
      if container.accessibilityLabel != axLabel { container.accessibilityLabel = axLabel }
      if container.isAccessibilityElement != element { container.isAccessibilityElement = element }
    #else
      container.setAccessibilityLabel(axLabel)
      container.setAccessibilityRole(.group)
      container.setAccessibilityElement(element && !snapshot.isAccessibilityHidden(id))
    #endif
    try container.configure(nodeId: id, payload: payload, sessionView: self, accepted: accepted)
    assignNativeSlots(self, id, container)
  }

  #if os(macOS)
    var nativeViewWorkPending: Bool {
      (AppModuleHost.attached(to: self)?.queuedViewTurns ?? 0) > 0
    }
  #endif

  #if canImport(UIKit)
    /// The engine drops a size for an older revision. Run each one at once and take afterwards, so
    /// that the sizes of several views count for the same revision. An earlier input can run in
    /// place of the size. Its own run is already on the main queue and then runs the size, so the
    /// size was applied if the revision is still the same when the take starts.
    fileprivate func postNativeSize(
      _ id: UInt32, _ value: String, _ settle: @escaping (_ applied: Bool) -> Void
    ) {
      guard let session, let host = AppModuleHost.attached(to: self), let snapshot,
        let target = snapshot.nativeTarget(id),
        postNativeInput(target, .intrinsicsize, value: value, reportError: false)
      else { return settle(false) }
      #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
        var ran = false
        _ = exact_session_run_shown(session, &ran)
      #else
        _ = exact_session_run(session)
      #endif
      let revision = snapshot.header.revision
      host.sentSizes.append { [weak self] in
        settle(self?.snapshot?.header.revision == revision)
      }
      guard host.sentSizes.count == 1 else { return }
      DispatchQueue.main.async { [weak self, weak host] in
        let sent = host?.sentSizes ?? []
        host?.sentSizes = []
        for settle in sent { settle() }
        self?.take()
      }
    }

    func deliverNativeViewEvent(nodeId: UInt32, kind: SceneNativeEvent, value: String) {
      guard let snapshot, let target = snapshot.nativeTarget(nodeId) else { return }
      nativeInput(target, kind, value: value)
    }

    func clipNativeViewCorners(_ id: UInt32, _ layer: CALayer?) {
      let hasClipRect: Bool = (snapshot?.row(id, .cliprect) as ExactSceneClipRect?) != nil
      (views[id] as? SceneNativeViewContainer)?.clipCorners(from: layer, hasClipRect: hasClipRect)
    }

    fileprivate func hiddenInScene(_ id: UInt32) -> Bool {
      guard let snapshot else { return false }
      let covered = coveredArrangementRoots(self)
      return sequence(first: id, next: { UInt32(exactly: snapshot.parent($0)) })
        .contains { snapshot.displayNone($0) || covered?.contains($0) == true }
    }

    func retireNativeViewChild(_ view: UIView, keepingDisplay: Bool) {
      (view as? SceneNativeViewContainer)?.teardown(keepingDisplay: keepingDisplay)
    }

    func resetRecycledNativeViewChild(_ view: UIView) {
      (view as? SceneNativeViewContainer)?.resetRecycledNativeView()
    }
  #endif

  func disposeAllNativeViews() {
    for view in views.values { (view as? SceneNativeViewContainer)?.teardown() }
    AppModuleHost.detach(from: self)
  }
}

#if canImport(UIKit)
  /// UIKit reports no change when it hides an ancestor or another view covers the page.
  @MainActor func nativeViewsShown(_ host: SessionView) {
    for view in host.views.values { (view as? SceneNativeViewContainer)?.updateFrames() }
  }

  /// A zero-size widget can gain or lose a box without a UIKit layout pass.
  /// Compare display before applying the scene, then visit the new descendants.
  @MainActor func nativeDisplayChanges(
    _ host: SessionView, _ scene: Snapshot, _ change: Revision, _ movedRoots: [UInt32]
  ) -> [UInt32] {
    if change.header.whole != 0 { return [] }
    var roots = change.roles.compactMap { row -> UInt32? in
      let hidden = row.state & ExactSceneAuthored.displayNone != 0
      return hidden != scene.displayNone(row.node) ? row.node : nil
    }
    for row in change.removals where row.table == SceneTable.authored.rawValue {
      if let id = UInt32(exactly: row.key), scene.displayNone(id) { roots.append(id) }
    }
    return roots + movedRoots
  }

  /// Moving a subtree between attached parents need not trigger didMoveToWindow.
  @MainActor func refreshNativeFrames(
    _ host: SessionView, _ whole: Bool, _ roots: [UInt32], _ moved: [UInt32]
  ) {
    if whole { return nativeViewsShown(host) }
    func update(_ id: UInt32) { (host.views[id] as? SceneNativeViewContainer)?.updateFrames() }
    for id in moved { update(id) }
    if !roots.isEmpty, let scene = host.snapshot {
      for id in scene.subtree(roots) { update(id) }
    }
  }

  @inline(__always) private func coveredArrangementRoots(_: some UIView) -> Set<UInt32>? { nil }
  private func searchCovers(_: some UIView, _: UIView) -> Bool { false }

  // A text view scrolls its own text. It can sit beside a page list when
  // a layout-only field wrapper has no UIKit view of its own.
  @MainActor func affectsNativeRootScroll(_ session: SessionView, _ view: UIView) -> Bool {
    view is SceneNativeViewContainer || (view is UIScrollView && !(view is UITextView))
  }

  #if NAV_CHROME
    @MainActor private enum NavigationViews {
      static let key = unsafeBitCast(SceneNativeViewContainer.self, to: UnsafeRawPointer.self)
      static func attached(to host: SessionView) -> NSHashTable<SceneNativeViewContainer>? {
        objc_getAssociatedObject(host, key) as? NSHashTable<SceneNativeViewContainer>
      }
      static func register(_ box: SceneNativeViewContainer, on host: SessionView) {
        if let views = attached(to: host) {
          views.add(box)
        } else {
          let views = NSHashTable<SceneNativeViewContainer>.weakObjects()
          views.add(box)
          objc_setAssociatedObject(host, key, views, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
      }
    }

    @MainActor
    func projectNativeViewItems(
      _ host: SessionView, _ controller: UIViewController, preparing route: UInt32?
    ) {
      guard let scene = host.snapshot else { return }
      if let route {
        UIView.performWithoutAnimation {
          prepareNativeNavigationItems(host, scene, route)
        }
      }
      guard let boxes = NavigationViews.attached(to: host) else { return }
      for box in boxes.allObjects {
        let id = box.nodeId
        guard host.views[id] === box, let observer = box.instance as? ExactNavigationItemObserver,
          !host.hiddenInScene(id), !isCovered(host, id)
        else { continue }
        let entry = sequence(first: id, next: { UInt32(exactly: scene.parent($0)) })
          .lazy.compactMap { host.entryByNode[$0] }.first
        guard let entry, host.controllers[entry.visit] === controller else { continue }
        observer.updateNavigationItem(for: controller)
      }
    }

    // UIKit captures the destination bar before ordinary view placement.
    @MainActor private func prepareNativeNavigationItems(
      _ host: SessionView, _ scene: Snapshot, _ route: UInt32
    ) {
      for id in scene.children(route) where host.views[id] == nil {
        guard let node = scene.node(id), node.kind == SceneKind.nativeview.rawValue,
          node.frame.size == .zero, !host.hiddenInScene(id), !isCovered(host, id)
        else { continue }
        let payload = stringBytes {
          exact_snapshot_side_text(scene.raw, SceneTable.nativeviewdata.rawValue, UInt64(id), $0)
        }
        let tag = payload.prefix { $0 != "\0" }
        guard !tag.isEmpty, let (type, declared) = exactAppModule(String(tag)),
          type.views[declared]?.firstFrame == true
        else { continue }
        host.update(id)
      }
    }

    // WebKit publishes a fitting document before the real page. Selecting it then can
    // collapse the title at the top. Wait on the mounted widget, which can move
    // between route roots, then let the live route choose its scroller again.
    @MainActor private final class PendingPage {
      static let key = unsafeBitCast(PendingPage.self, to: UnsafeRawPointer.self)
      weak var view: UIScrollView?
      weak var session: SessionView?
      private weak var container: SceneNativeViewContainer?
      private var observations: [NSKeyValueObservation] = []

      static func scrolls(_ view: UIScrollView) -> Bool {
        let inset = view.adjustedContentInset
        let height = view.bounds.height - inset.top - inset.bottom
        return view.bounds.height > 0 && height > 0 && view.contentSize.height > height
      }

      init(_ view: UIScrollView, _ container: SceneNativeViewContainer, _ session: SessionView) {
        self.view = view
        self.container = container
        self.session = session
        observations = [
          view.observe(\.contentSize) { [weak self] _, _ in self?.changed() },
          view.observe(\.contentInset) { [weak self] _, _ in self?.changed() },
          view.observe(\.safeAreaInsets, options: [.old, .new]) { [weak self] _, change in
            if change.oldValue != change.newValue { self?.changed() }
          },
          view.observe(\.contentInsetAdjustmentBehavior) { [weak self] _, _ in self?.changed() },
          view.observe(\.bounds, options: .old) { [weak self] scroll, change in
            if change.oldValue?.height != scroll.bounds.height { self?.changed() }
          },
        ]
      }

      nonisolated func changed() {
        DispatchQueue.main.async { [weak self] in
          guard let self, let container, let view, Self.scrolls(view) else { return }
          container.pendingPage = nil
          guard container.contentScrollView === view else { return }
          session?.applyNavigationChrome(changed: true, coverage: [])
        }
      }
    }
  #endif

  // Select the lone page scroller. Leave mixed layouts to UIKit or navigationScroll.
  @MainActor func nativeRootScrollView(_ session: SessionView, _ root: UIView?) -> UIScrollView? {
    guard let root, !(root is UIScrollView) else { return nil }
    var owner = root as? SceneNativeViewContainer
    var candidate = owner?.contentScrollView
    if owner == nil {
      for view in root.subviews where affectsNativeRootScroll(session, view) {
        if view is UIScrollView { return nil }
        guard let container = view as? SceneNativeViewContainer,
          let scroll = container.contentScrollView
        else { continue }
        if candidate != nil { return nil }
        owner = container
        candidate = scroll
      }
    }
    #if NAV_CHROME
      if let owner, let candidate, candidate !== owner.instance?.view {
        if !PendingPage.scrolls(candidate) {
          let pending = owner.pendingPage
          if pending?.view !== candidate || pending?.session !== session {
            owner.pendingPage = PendingPage(candidate, owner, session)
          }
          return nil
        }
        owner.pendingPage = nil
      }
    #endif
    return candidate
  }
#endif

@inline(__always) private func assignNativeSlots<T>(_: T, _: UInt32, _: SceneNativeViewContainer) {}
@inline(__always) private func retireNativeSlots<T>(_: T) {}
@inline(__always) private func acceptsSlotHeight<T>(_: T, _: CGSize, _: CGSize, _: String) -> Bool {
  true
}

@inline(__always) private func configureWidgetBack(_: some ExactNativeView) {}
@inline(__always) private func refreshWidgetBack(_: some ExactNativeView) {}
@inline(__always) private func retireWidgetBack(_: some ExactNativeView) {}
@inline(__always) private func refreshBarSpace(_: some ExactNativeView) {}
