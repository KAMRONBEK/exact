import CoreText
import UIKit

private func retainedPlan(_: some NSObject) -> Data? { nil }

@inline(never)
func loadBundledPlan() throws -> Data {
  let bundle = Bundle.main
  if let plan = retainedPlan(bundle) { return plan }
  guard let url = bundle.url(forResource: "hello", withExtension: "plan") else {
    throw NSError(domain: "embed a compiled plan; rebuild the bundle", code: 1)
  }
  return try Data(contentsOf: url, options: .mappedIfSafe)
}
func clampBaseline(_ baseline: CGFloat, height: Float) -> Float {
  let b = Float(baseline)
  guard b.isFinite, height.isFinite, height > 0 else { return 0 }
  return min(max(0, b), height)
}
@inline(__always)
func measureSingleLineCoreText(
  _ raw: UnsafeBufferPointer<UInt8>, _ font: UIFont, _ width: Float
) -> ExactSceneMetrics? {
  guard !raw.isEmpty, width > 0, !raw.contains(where: { $0 < 0x20 })
  else { return nil }
  let line = CTLineCreateWithAttributedString(
    NSAttributedString(string: String(decoding: raw, as: UTF8.self), attributes: [.font: font]))
  let w = ceil(CTLineGetTypographicBounds(line, nil, nil, nil))
  guard w + 1 <= CGFloat(width) else { return nil }
  let scale = max(1, UITraitCollection.current.displayScale)
  let h = Float(ceil(font.lineHeight * scale) / scale)
  return ExactSceneMetrics(
    width: Float(w), height: h, baseline: clampBaseline(font.ascender, height: h))
}
func measureText(
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ size: Float, _ width: Float,
  _ output: UnsafeMutablePointer<ExactSceneMetrics>?
) {
  guard let bytes, let output else { return }
  let raw = UnsafeBufferPointer(start: bytes, count: count)
  // Account apps use this callback even when TextStyle supplies the displayed body face.
  let (font, breaks) = bodyTextStyle(SessionView.self, size)
  if let fast = measureSingleLineCoreText(raw, font, width) {
    output.pointee = fast
    return
  }
  let label = UILabel()
  if let breaks { label.lineBreakStrategy = breaks }
  (label.font, label.numberOfLines, label.text) = (font, 0, String(decoding: raw, as: UTF8.self))
  let m = label.sizeThatFits(CGSize(width: CGFloat(width), height: .greatestFiniteMagnitude))
  let h = Float(m.height)
  output.pointee = ExactSceneMetrics(
    width: Float(ceil(m.width)), height: h, baseline: clampBaseline(font.ascender, height: h))
}
#if NAVIGATION || ALERTS
  /// How long a presentation or dismissal blocked by a transition with no coordinator waits before
  /// it is tried again, so the wait does not spin the main queue.
  let modalRetryDelay: TimeInterval = 0.05
  /// Maximum deferred retry attempts before forcing dismissal cleanup.
  let modalRetryLimit = 40
  @MainActor func withAnimationsEnabled(_ enabled: Bool = true, _ body: () -> Void) {
    guard enabled else { return body() }
    let prior = UIView.areAnimationsEnabled
    UIView.setAnimationsEnabled(true)
    defer { UIView.setAnimationsEnabled(prior) }
    body()
  }
  @MainActor func shouldAnimateTransition(
    _ requested: Bool, in view: UIView?, wholeOrInitial: Bool = false
  ) -> Bool {
    requested && !wholeOrInitial && !UIAccessibility.isReduceMotionEnabled
      && view?.window != nil && view?.isHidden == false
  }
  @MainActor func waitForTransitionRetry(
    coordinator: UIViewControllerTransitionCoordinator?,
    attemptsLeft: Int,
    operation: @autoclosure () -> String,
    onExhausted: @MainActor () -> Void,
    retry: @escaping @MainActor () -> Void
  ) {
    guard attemptsLeft > 0 else {
      #if DEVELOPMENT
        NSLog(
          "Exact refused: %@ did not settle after %ld retries; inspect stuck presentation",
          operation(), modalRetryLimit)
      #endif
      return onExhausted()
    }
    retryAfterTransition(coordinator, retry)
  }

  @MainActor func retryPresentation(
    _ controller: UIViewController, from owner: UIViewController,
    retry: @escaping @MainActor () -> Void
  ) {
    let chain = Array(sequence(first: owner, next: \.presentedViewController))
    let coordinator =
      chain.lazy.compactMap(\.transitionCoordinator).first
      ?? controller.transitionCoordinator
    if coordinator != nil || controller.isBeingPresented || controller.isBeingDismissed
      || chain.contains(where: { $0.isBeingPresented || $0.isBeingDismissed })
    {
      retryAfterTransition(coordinator, retry)
    }
  }

  @MainActor private func retryAfterTransition(
    _ coordinator: UIViewControllerTransitionCoordinator?,
    _ retry: @escaping @MainActor () -> Void
  ) {
    if coordinator?.animate(
      alongsideTransition: nil, completion: { _ in DispatchQueue.main.async { retry() } })
      != true
    {
      DispatchQueue.main.asyncAfter(deadline: .now() + modalRetryDelay) { retry() }
    }
  }

  /// Each full-screen child must restore its presenter before the sheet can disappear.
  @MainActor func dismissCovers(_ chain: [UIViewController], animated: Bool) -> UIViewController? {
    for vc in chain.dropFirst().reversed() where vc.modalPresentationStyle == .fullScreen {
      withAnimationsEnabled(animated) { vc.presentingViewController?.dismiss(animated: animated) }
      if vc.presentingViewController != nil { return vc }
    }
    return nil
  }

  @MainActor func dismissDetached(_ active: [UIViewController]) {
    func dismiss(_ vc: UIViewController, _ left: Int) {
      let nav = vc as? UINavigationController
      func clear() { nav?.setViewControllers([], animated: false) }
      guard let presenter = vc.presentingViewController else { return clear() }
      let chain = Array(sequence(first: vc, next: \.presentedViewController))
      if !presenter.isBeingPresented,
        !chain.contains(where: { $0.isBeingPresented || $0.isBeingDismissed }),
        dismissCovers(chain, animated: false) == nil
      {
        presenter.dismiss(animated: false, completion: clear)
        if vc.presentingViewController == nil { return clear() }
        if vc.isBeingDismissed { return }
      }
      waitForTransitionRetry(
        coordinator: chain.lazy.compactMap(\.transitionCoordinator).first
          ?? presenter.transitionCoordinator,
        attemptsLeft: left,
        operation: nav == nil ? "disposed dialog dismissal" : "disposed modal dismissal",
        onExhausted: {
          clear()
          vc.presentingViewController?.dismiss(animated: false)
        },
        retry: { [weak vc] in
          if let vc { dismiss(vc, left - 1) }
        })
    }
    func depth(_ vc: UIViewController) -> Int {
      sequence(first: vc, next: \.presentingViewController).reduce(0) { n, _ in n + 1 }
    }
    var seen = Set<ObjectIdentifier>()
    for vc in active.sorted(by: { depth($0) > depth($1) })
    where seen.insert(ObjectIdentifier(vc)).inserted {
      dismiss(vc, modalRetryLimit)
    }
  }
#endif
final class SessionView: UIView {
  let identity: UInt64
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  let radioGroups = RadioGroups()
  var selectPicks = initialSelectPicks(SessionView.self)
  #if TEST_IDENTIFIERS
    var testIdentifiers = TestIdentifiers()
  #endif
  #if APPEARANCE
    var layers: [UInt32: CALayer] = [:]
    let groupedLines = GroupedLines()
    var paintCache: [ObjectIdentifier: LayerPaint] = [:]
    var needsAppearanceRefresh = false
    var objectIDs: Set<UInt32> { Set(views.keys).union(layers.keys) }
    func mountedLayer(_ id: UInt32) -> CALayer? { views[id]?.layer ?? layers[id] }
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
      sceneHit(self, point, event)
    }
  #else
    private var needsAppearanceRefresh: Bool { false }
    var objectIDs: Set<UInt32> { Set(views.keys) }
    func mountedLayer(_ id: UInt32) -> CALayer? { views[id]?.layer }
  #endif
  #if COLOUR_SCOPES
    var installedColourScopes = Set<UInt32>()
    func scheduleAppearanceRefresh() {
      needsAppearanceRefresh = true
      scheduleHatchAppearanceRefresh(self)
      setNeedsLayout()
    }
  #endif
  // Share delivery and publication recovery need the refusal even without a visible label.
  final class Refusal {
    let text: String?
    var label: UILabel?
    init(_ message: String) { text = message }
  }
  var failure: Refusal? {
    didSet { oldValue?.label?.removeFromSuperview() }
  }
  var orderIndex: [ObjectIdentifier: [ObjectIdentifier: Int]]?
  var orderKeeps: [ObjectIdentifier: Set<ObjectIdentifier>] = [:]
  #if CANVAS
    let canvasBudget = CanvasBackingBudget()
  #endif
  #if CANVAS_DEVELOPMENT
    var canvasVisits = 0, canvasRootVisits = 0, canvasViewUpdates = 0,
      canvasWork = CanvasView.Work()
  #endif
  #if NAVIGATION
    weak var pendingPushOwner: UIViewController?
    var navigation: [UInt32: UINavigationController] = [:],
      controllers: [UInt64: UIViewController] = [:]
    let modals = ModalChain()
    var routeDetents: [UInt32: [UISheetPresentationController.Detent]] = [:]
    var windowHost: AnyObject?
    var splitHost: AnyObject?
    var installing = false
    var pendingPops: [UInt32: UIViewController] = [:],
      pendingModalPops: Set<UInt32> = [], pendingBarHidden: [UInt32: Bool] = [:],
      pendingModalBarHidden: [UInt32: Bool] = [:],
      postedPops: [ObjectIdentifier: ObjectIdentifier] = [:],
      historyPops = HistoryPops(),
      interactiveReconcileOutlets: [UInt32: ObjectIdentifier] = [:],
      interactiveReconcileModals: [UInt32: ObjectIdentifier] = [:],
      interactiveDivergedNavs: [ObjectIdentifier: ObjectIdentifier] = [:],
      interactiveChromeCoords: [ObjectIdentifier: ObjectIdentifier] = [:]
    #if ROUTED_PAINT
      var navigationAncestors: [UInt32: Set<UInt32>] = [:]
    #endif
  #endif
  var publication = initialPublication(SessionView.self)
  var acknowledgement: CFRunLoopObserver?
  #if DIALOG_COMMANDS
    var heldDialogPresses: [(Bool) -> Void] = []
  #endif
  #if RESIDENT && (DIALOG_COMMANDS || BACK_GUARDS)
    var dialogFeatures = 0
    var usesDialogCommands: Bool { (dialogFeatures & 1) != 0 }
    var usesBackGuards: Bool { (dialogFeatures & 2) != 0 }
    var usesNativeDialogInvokers: Bool { (dialogFeatures & 4) != 0 }
    let dialogWitness = argument("--dialog-command-witness")
  #endif
  #if AUTHORED_INERT && RESIDENT && !CANVAS
    var authoredInert: Bool?
  #endif
  #if FIELD
    let textAreaSelections = TextAreaSelections()
    var leavingField: LeavingField?
    override func willMove(toWindow newWindow: UIWindow?) {
      if newWindow == nil { endLeavingField() }
      super.willMove(toWindow: newWindow)
      moveContextClick(self, to: newWindow)
    }
    var fieldValues: [UInt32: String] = [:]
    enum FieldUpdate { case input, assignment, composition }
    var dirtyFields: [UInt32: (text: String?, source: FieldUpdate)] = [:]
    #if DEVELOPMENT
      var privateFieldCaptures: Set<UInt32> = []
    #endif
    #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
      var changeDrafts: [UInt32: FieldChangeDraft] = [:]
    #endif
    var composingFields: [UInt32: FieldComposition] = [:]
  #endif
  #if FIELD || (CAPTURED_SHOWN && CAPTURED_CLOCK)
    var postedRuns = 0
  #else
    var postedRuns: Int { 0 }
  #endif
  var applyingRevision = false, joinsLayout = false
  #if FIELD_KEYS
    var heldKeys: [UIKeyboardHIDUsage: HeldKey] = [:]
  #endif
  #if REPORTS
    let reports = ScrollReports()
  #endif
  #if CLOCK
    let wake = Wake()
  #endif
  #if TRANSPORT
    var transport: TransportOwner?
  #endif
  #if ACCEPTANCE
    var acceptanceSuites: [AnyObject] = []
    func acceptanceSuite<T: AnyObject>(_: T.Type) -> T? { acceptanceSuites.first { $0 is T } as? T }
  #endif
  var viewport = CGSize.zero, font = Float(UIFont.preferredFont(forTextStyle: .body).pointSize)
  var bodyFont: UIFont?, typographyCache: AnyObject?, recyclePool: AnyObject?,
    inkCache: [UInt64: UIColor] = [:]
  var mountedRoots: [UInt32] = [], entryByNode: [UInt32: ExactSceneEntry] = [:],
    paintOrderNodes = Set<UInt32>()
  var accessCustom = Set<UInt32>(), containerAccess = Set<ObjectIdentifier>()
  #if NAVIGATION || ALERTS
    var departingLayers = Set<CALayer>()
    func clearDepartingLayers() {
      if !departingLayers.isEmpty { departingLayers.removeAll() }
    }
    func retireNavigationView(_ view: UIView) -> Bool {
      let departing = keepsDepartingAttachment(view.layer)
      #if IMAGES
        (view as? SceneImageView)?.retireImage(keepingDisplay: departing)
      #endif
      return departing
    }

    // Called once for each attachment removed from the session's dictionaries.
    func keepsDepartingAttachment(_ layer: CALayer) -> Bool {
      #if DEVELOPMENT
        if !departingLayers.isEmpty { worked("back-pop-removed-attachment", 0) }
      #endif
      return leavesWithPop(layer)
    }

    // UIKit releases the outgoing hierarchy after the pop or dismissal.
    private func leavesWithPop(_ layer: CALayer) -> Bool {
      guard !departingLayers.isEmpty else { return false }
      #if DEVELOPMENT
        let started = CACurrentMediaTime()
        worked("back-pop-attachment", 0)
        defer {
          worked(
            "back-pop-retire-ns",
            UInt32(clamping: Int((CACurrentMediaTime() - started) * 1_000_000_000)))
        }
      #endif
      func containsDeparture() -> Bool {
        sequence(first: layer, next: \.superlayer).contains { ancestor in
          #if DEVELOPMENT
            worked("back-pop-layer-read", 0)
          #endif
          return departingLayers.contains(ancestor)
        }
      }
      return containsDeparture()
    }
  #else
    @inline(__always) func clearDepartingLayers() {}
    @inline(__always) func keepsDepartingAttachment(_ layer: CALayer) -> Bool { false }
  #endif
  #if VIEWPORT
    var acknowledgeViewport: SceneAckHandler?
    var publishingLayout = false, placedViewport = CGSize.zero
    var viewportInsets = UIEdgeInsets.zero, viewportUpdatePending = false

    func applyViewportFit(cover: Bool, revision: Revision) {
      // Changing fit can leave UIKit’s bounds and safe area unchanged.
      if revision.header.whole != 0 || !revision.viewports.isEmpty
        || revision.removals.contains(where: { $0.table == SceneTable.viewportfit.rawValue })
      {
        fitViewport(cover: cover)
        refreshMountedOwners(self)
      }
    }

    // https://developer.apple.com/documentation/uikit/uiview/safeareainsetsdidchange()
    override func safeAreaInsetsDidChange() {
      super.safeAreaInsetsDidChange()
      scheduleViewportUpdate()
    }
  #endif
  #if SCROLL && VIEWPORT
    var scrollInsets = ViewportScrollInsets()
  #endif
  #if DEVELOPMENT
    /// The screen shows the description. An NSError adds its domain and code to it.
    struct EngineRefusal: Error, CustomStringConvertible {
      let description: String
    }
  #endif
  @inline(__always) private static func requireSession(
    _ raw: UnsafeMutableRawPointer, _ accepted: Bool
  ) throws {
    if !accepted {
      let reason = stringBytes { exact_session_error(raw, $0) }
      #if DEVELOPMENT
        throw EngineRefusal(description: reason)
      #else
        throw NSError(domain: reason, code: 1)
      #endif
    }
  }
  #if DEVELOPMENT
    private static let showDiagnostics = true
    static func installDevelopmentSites(_ raw: UnsafeMutableRawPointer, table override: Data? = nil)
      throws
    {
      let sites: Data
      if let override {
        sites = override
      } else {
        guard let table = Bundle.main.url(forResource: "hello", withExtension: "sites") else {
          throw NSError(domain: "embed the development site table; rebuild the bundle", code: 1)
        }
        sites = try Data(contentsOf: table)
      }
      try requireSession(
        raw,
        sites.withUnsafeBytes {
          exact_session_development_sites(raw, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
        })
    }

    var workHistory: [[String: Any]] = [], workFailures: [String] = [], refusedChanges = 0
    var pressSink: ((ExactSceneTarget) -> Void)?, textSink: ((ExactSceneTarget) -> Void)?
    var backSink: ((UInt32) -> Void)?, revisionWork: [String: [UInt32]] = [:]
    #if COLOUR_SCOPES
      var scopeTraversals: [Int] = []
    #endif
    var operationWork: [String: Int] = [:], navigationTrace: [[String: Any]] = []
    func countCompletionVerdictReads(_ count: Int) {
      operationWork["field-verdict-reads", default: 0] += count
    }
    var afterPresentation: (() -> Void)?
    var presentationIsSettled: Bool {
      #if RESIDENT && CANVAS && IMAGES
        acknowledgement == nil && nextOpenFrame == nil
      #else
        acknowledgement == nil
      #endif
    }
  #else
    private static let showDiagnostics = false
  #endif
  #if RESIDENT
    var hostStarted = false, nextOpenFrame: OpenPresentation?, hostWitness = HostWitness()
  #endif
  #if VECTORS
    var vectorCatalogue: VectorCatalogue?
  #endif
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? {
    #if VECTORS && IMAGES
      if let image = vectorCatalogue?.templateImage(
        key, points: points, scale: max(1, traitCollection.displayScale))
      {
        return image
      }
    #endif
    if key.isEmpty { return nil }
    return symbolNamed(key) { UIImage(systemName: $0, compatibleWith: traitCollection) }
  }
  #if IMAGES
    let imageLoader = ImageLoader()
    var pendingImageSizes: [UInt32: (ExactSceneNaturalImageSize, String)] = [:],
      imageSizePosted = false, buttonFaceSizePending = false, flushingButtonFaceSizes = false
    #if RESIDENT
      var heldImageReport: (ExactSceneNaturalImageSize, String)?
    #endif
    #if DEVELOPMENT
      var imageBatch: [String: Any] = [:], configuredImages: [UInt32] = []
    #endif
  #endif
  #if ACCESSIBILITY
    var accessObjects: [UInt32: (UInt32, UIAccessibilityElement)] = [:],
      presentedStates: [UInt32: UInt32] = [:],
      liveRegionCadence: [UInt32: (TimeInterval, String)] = [:]
    #if STATUS_ANNOUNCEMENTS
      var liveRegionHeld: Set<UInt32> = []
    #endif
    var openModal: UInt32?
    #if DEVELOPMENT
      var announcements: [[String: Any]] = []
    #endif
  #endif
  #if ALERTS
    lazy var dialogues = DialogHost(self)
    #if FIELD
      var adoptedPromptFields: Set<UInt32> = []
      func adoptPromptField(_ id: UInt32, _ field: UITextField) {
        let previous = views[id]
        #if ACCESSIBILITY_HIDDEN || PROMPT_FIELDS
          field.accessibilityElementsHidden = views[id]?.accessibilityElementsHidden == true
        #endif
        if let replaced = previous as? UITextField { retireField(id, replaced) }
        previous?.removeFromSuperview()
        (views[id], field.tag) = (field, Int(id))
        adoptedPromptFields.insert(id)
        installField(field, inPrompt: true)
        fieldFace(id)
        if let node = snapshot?.node(id) { updateHover(field, node) }
        updateTestIdentifier(id)
        hatchFace(self, id, replacing: previous)
      }
    #endif
  #endif
  init(
    frame: CGRect, identity: UInt64, openAtCreation: Bool = true,
    exactApp: UnsafeMutableRawPointer? = nil, isPrimary: Bool = true, rooted: Bool = false,
    screen: UIViewController? = nil
  ) {
    self.identity = identity
    super.init(frame: frame)
    (backgroundColor, viewport) = (.systemBackground, frame.size)
    bindLinkDestination(self, self)
    #if !CANVAS
      if defersAppSession(SessionView.self) { return }
      do {
        prepareCustomFontsHook(self)
        prepareDeliveryHost(self)
        #if RESIDENT
          let identity = UInt64.random(in: 1...UInt64.max)
        #endif
        let openHere = openAtCreation && !defersNativeOpening(self)
        let openImmediately = buttonOpening(self, openHere)
        var raw = exactApp.flatMap {
          createSessionInApp(
            $0, identity, isPrimary, rooted, Float(viewport.width), Float(viewport.height), font,
            openImmediately)
        }
        if raw == nil {
          let bytes = try loadDeliveryPlan(self) ?? liveDevPlan(for: screen) ?? loadBundledPlan()
          #if RESIDENT && (DIALOG_COMMANDS || BACK_GUARDS || AUTHORED_INERT)
            let flags = bytes.withUnsafeBytes {
              exact_session_plan_flags($0.bindMemory(to: UInt8.self).baseAddress, $0.count)
            }
            #if DIALOG_COMMANDS || BACK_GUARDS
              let features = Int(flags & 7)
              dialogFeatures = features
            #endif
            #if AUTHORED_INERT
              authoredInert = flags & 8 != 0
            #endif
          #endif
          raw = bytes.withUnsafeBytes({
            createAppSession(
              $0.bindMemory(to: UInt8.self).baseAddress, $0.count, identity,
              Float(viewport.width), Float(viewport.height), font, openImmediately)
          })
        }
        guard let raw else {
          throw NSError(domain: "session creation refused; inspect the app log", code: 1)
        }
        var committed = false
        defer { if !committed { exact_session_free(raw) } }
        enableListPlacement(raw)
        try prepareButtonMetrics(self, raw, openHere)
        #if DEVELOPMENT
          // Bundled and live source locations belong to their own plans.
          if !runsDeliveredPlan(self) {
            try Self.installDevelopmentSites(raw, table: liveDevSites(for: screen))
          }
        #endif
        #if NOTES && !RESIDENT
          if !CommandLine.arguments.contains("--notes-suite") {
            guard let url = Bundle.main.url(forResource: "fixtures", withExtension: "json") else {
              throw NSError(domain: "embed fixtures.json; rebuild the bundle", code: 1)
            }
            let fixtures = try Data(contentsOf: url)
            try Self.requireSession(
              raw,
              fixtures.withUnsafeBytes {
                exact_session_fixtures(raw, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
              })
          }
        #endif
        try Self.requireSession(raw, installAppInputs(raw))
        #if CLOCK && !RESIDENT && !CANVAS
          if openAtCreation {
            try Self.requireSession(raw, exact_session_live_clock(raw, { hostNow() }))
            wake.live = true
          }
        #endif
        (session, committed) = (raw, true)
        followActivities(self)
        if openAtCreation { attachNativeDestination(self, raw, opening: !openHere) }
        attachWorkerHost(self, raw)
        attachRangeReader(self, raw)
        runTier2BenchIfNeeded(raw)
        #if !VIEWPORT
          if openHere { take() }
        #endif
      } catch { refuse(String(describing: error)) }
    #endif
  }
  #if NAVIGATION || DOCUMENT_HEAD || CANVAS
    override func didMoveToWindow() {
      super.didMoveToWindow()
      updateHapticWindow(self)
      updateScreenWindow(self)
      #if CANVAS
        if window != nil, session == nil, failure == nil {
          do {
            prepareDeliveryHost(self)
            let raw = try makeMountedCanvasSession()
            var committed = false
            defer { if !committed { exact_session_free(raw) } }
            try Self.requireSession(raw, installAppInputs(raw))
            session = raw
            committed = true
            followActivities(self)
            attachRangeReader(self, raw)
            enableListPlacement(raw)
            resumeCanvasLaunch(self)
            #if !VIEWPORT
              take()
            #endif
          } catch { refuse(String(describing: error)) }
        }
      #endif
      if snapshot?.header.revision != 0 { presentDocumentTitle() }
      #if NAVIGATION
        if let owner = hostViewController() {
          for nav in navigation.values where nav.parent == nil {
            owner.addChild(nav)
            nav.didMove(toParent: owner)
          }
          attachTabBarControllerHook(self, owner)
        }
        publishWindowActivity()
        if window != nil {
          presentWaitingModals()
          syncDeparture(self)
        }
      #endif
    }
  #endif
  #if DEVELOPMENT || ACCEPTANCE
    init(frame: CGRect, holding: Snapshot) {
      (identity, snapshot, mountedRoots) = (
        1, holding, holding.all.filter { holding.parent($0) < 0 }
      )
      super.init(frame: frame)
    }
  #endif
  required init?(coder: NSCoder) { preconditionFailure("create a session with a viewport") }
  deinit { dispose() }
  var contentRect: CGRect {
    #if VIEWPORT
      if viewportCover || usesOwnerViewport(self) { return bounds }
    #endif
    #if NAV_CHROME
      if let rect = nativeContentRect { return rect }
    #endif
    #if NAVIGATION
      if let c = viewportOutlet.flatMap({ navigation[$0] })?.topViewController {
        let content = c.view.safeAreaLayoutGuide.layoutFrame
        let whole = c.view.bounds
        return bounds.inset(
          by: UIEdgeInsets(
            top: content.minY - whole.minY, left: content.minX - whole.minX,
            bottom: whole.maxY - content.maxY, right: whole.maxX - content.maxX))
      }
    #endif
    return bounds
  }
  @inline(__always) func refreshBodyFonts() {
    (bodyFont, typographyCache) = (previewBody(self), nil)
    for (id, view) in views {
      if let label = view as? UILabel {
        label.font = platformFont(id)
        #if TYPOGRAPHY
          styleText(label, id, text: snapshot?.text(id))
        #endif
      }
      controlFace(id)
    }
  }
  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    refreshBodyFonts()
    let colourChanged = traitCollection.hasDifferentColorAppearance(comparedTo: previous)
    if colourChanged { scheduleHatchAppearanceRefresh(self) }
    if colourChanged || traitCollection.displayScale != previous?.displayScale {
      refreshButtonMenus(self)
    }
    #if APPEARANCE
      // UIKit updates descendants after this callback. Resolve their layer colours at layout.
      if colourChanged { needsAppearanceRefresh = true }
    #endif
    setNeedsLayout()
    #if CANVAS
      if colourChanged, let session,
        exact_canvas_appearance(session, traitCollection.userInterfaceStyle == .dark)
      {
        take()
      }
    #endif
    refreshImages()
    #if NAVIGATION
      // UIKit keeps a bar's old height at a new text size. The page would then lie under the taller
      // bar of the next transition, and UIKit lays the two out against each other forever.
      for nav in Array(navigation.values) + modals.navigation.values {
        nav.navigationBar.setNeedsLayout()
        nav.view.setNeedsLayout()
      }
    #endif
    #if NAV_CHROME
      if !needsAppearanceRefresh { refreshChromeBadges(self, nil, nil) }
      if previous?.preferredContentSizeCategory != traitCollection.preferredContentSizeCategory {
        refreshChromeTitles(nil)
      }
    #endif
    refreshButtonMetrics(self)
    refreshRowRasterTraits(self)
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    installPointerTips(self)
    #if APPEARANCE
      if needsAppearanceRefresh {
        needsAppearanceRefresh = false
        refreshAppearance()
      }
    #endif
    refreshNativeDestination(self)
    flushHatchAppearanceRefresh(self)
    moveIntersections(self, nil)
    _ = resize(frame)
    #if UNIFORM
      UniformPages.of(self)?.show()
    #endif
  }
  func resize(_ frame: CGRect) -> Bool {
    let changed = frame != self.frame
    if changed {
      self.frame = frame
      #if APPEARANCE
        updateViewportGround()
      #endif
    }
    #if NAVIGATION
      #if ROUTED_PAINT
        if changed { navigationAncestors.removeAll() }
      #endif
      // Covered routes use the full bounds. UIKit adjusts their scroll insets, and
      // scheduleViewportUpdate still updates any layout that reads the changed edges.
      if !navigation.isEmpty {
        layoutEntries(containersOnly: !changed && isFixedCoverViewport(self))
      }
    #endif
    #if RESIDENT
      // The listener sized the first scene.
      guard hostStarted && (snapshot?.header.revision ?? 0) > 0 else { return changed }
    #endif
    #if VIEWPORT
      scheduleViewportUpdate()
      if contentRect.size != viewport || safeAreaInsets != viewportInsets { publishLayout() }
      return changed
    #else
      let font = Float(
        UIFont.preferredFont(forTextStyle: .body, compatibleWith: traitCollection).pointSize)
      let size = contentRect.size
      guard size.width > 0 && size.height > 0, size != viewport || font != self.font, let session
      else {
        return changed
      }
      #if FIELD && DEVELOPMENT
        if size.height != viewport.height { worked("field-viewport-resize", 0) }
      #endif
      (viewport, self.font) = (size, font)
      if exact_session_resize(session, Float(size.width), Float(size.height), font) {
        take(resizingDialog: changed && hasMeasuredDialog(self))
      } else {
        refuse(sessionError())
      }
      return true
    #endif
  }
  func sessionError() -> String {
    guard let session = session else { return "session closed; recreate it" }
    return stringBytes { exact_session_error(session, $0) }
  }
  func worked(_ kind: String, _ id: UInt32) {
    #if CANVAS_DEVELOPMENT
      if kind == "updated" { canvasViewUpdates += 1 }
    #endif
    #if DEVELOPMENT
      revisionWork[kind, default: []].append(id)
      if argument("--navigation-walk") != nil {
        operationWork[kind, default: 0] += 1
        if kind == "field-completion", acknowledgement == nil, let snapshot {
          operationWork["field-acknowledged-revision"] = Int(clamping: snapshot.header.revision)
        }
        if kind == "navigation-insert" { operationWork["navigation-insert-\(id)", default: 0] += 1 }
      }
    #endif
  }
  override var accessibilityElements: [Any]? {
    get { rootAccessibility { accessibleContent(nil) } }
    set { super.accessibilityElements = newValue }
  }
  #if TEST_IDENTIFIERS
    @available(iOS 17.0, *)
    override var automationElements: [Any]? {
      get {
        rootAutomationList(
          rootAccessibility {
            inspectorAutomation(
              self, accessibleContent(nil, forAutomation: true),
              container: accessibilityContainerView)
          })
      }
      set { super.automationElements = newValue }
    }
  #endif
  func open(
    _ location: String, launching: Bool = false, restoring record: NSUserActivity? = nil,
    staging: Bool = false
  ) {
    guard let session else { return }
    #if CLOCK && !RESIDENT
      if !wake.live {
        guard exact_session_live_clock(session, { hostNow() }) else {
          return refuse(sessionError())
        }
        wake.live = true
      }
    #endif
    #if VIEWPORT
      let sampled = (launching || staging) && samplesBeforeOpen
      if sampled, let error = prepareOpeningViewport() { return refuse(error) }
    #endif
    attachNativeDestination(self, session)
    let opened = openAppSession(self, session, location, launching: launching)
    let refusal = opened ? nil : sessionError()
    if let refusal, staging {
      removeFromSuperview()
      return refuse(refusal)
    }
    if let refusal, launching {
      let root: StaticString = "/"
      guard exact_session_open(session, root.utf8Start, root.utf8CodeUnitCount)
      else { return refuse(refusal) }
    } else if let refusal {
      #if VIEWPORT
        if snapshot?.header.revision != 0 { return refuse(refusal) }
      #else
        return refuse(refusal)
      #endif
    }
    if launching || staging { pumpAppTransport(self) }
    _ = pumpIbexCarrier(self)
    #if VIEWPORT
      if !sampled, let error = prepareOpeningViewport() { return refuse(refusal ?? error) }
    #endif
    failure = nil
    // Measure in the window, then keep the first frame off the previous session's presenter.
    if staging { removeFromSuperview() }
    // A successful restore takes the first revision itself.
    if record.map(restoreWindowActivity) != true { take() }
    if let refusal { refuse(refusal) }
  }
  func refuse(_ message: String) {
    settleBarSelection(self, false)
    NSLog("Exact refused: %@", message)
    let refusal = Refusal(message)
    failure = refusal
    guard Self.showDiagnostics || snapshot?.header.revision == 0 else { return }
    // A sheet covers this view, but not the window.
    let page: UIView = Self.showDiagnostics ? window ?? self : self
    let label = UILabel(frame: page.bounds)
    label.text = Self.showDiagnostics ? message : "Please try opening the app again."
    label.textColor = .label
    label.backgroundColor = .systemBackground.withAlphaComponent(0.9)
    label.font = .preferredFont(forTextStyle: .body)
    label.numberOfLines = 0
    label.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    page.addSubview(label)
    refusal.label = label
  }
  func dispose() {
    guard beginHatchDispose(self) else { return }
    disposeNativeDestination(self)
    disposeSuggestions(self)
    #if UNIFORM
      UniformPages.close(self)
    #endif
    closeActivities(self)
    closeIntersections(self)
    radioGroups.dispose()
    acknowledgement.map(CFRunLoopObserverInvalidate)
    (acknowledgement, snapshot) = (nil, nil)
    publication.unapplied = false
    publication.failure = nil
    failure?.label?.removeFromSuperview()
    setViewportAck(self, nil)
    selectPicks = initialSelectPicks(SessionView.self)
    settleBarSelection(self, false)
    fieldCompletionAcknowledged(false)
    #if DIALOG_COMMANDS
      heldDialogPresses.removeAll()
    #endif
    #if TEST_IDENTIFIERS
      exact_identifier_cursor_free(testIdentifiers.cursor)
      testIdentifiers = TestIdentifiers()
    #endif
    #if CLOCK
      wake.dispose()
    #endif
    #if REPORTS
      reports.cancel()
    #endif
    #if TRANSPORT
      transport?.close()
      transport = nil
    #endif
    #if RESIDENT
      nextOpenFrame?.finish(.refused("session closed; recreate it"))
      nextOpenFrame = nil
    #endif
    #if IMAGES
      for view in views.values { (view as? SceneImageView)?.cancelImage() }
      pendingImageSizes.removeAll()
      imageSizePosted = false
      buttonFaceSizePending = false
      flushingButtonFaceSizes = false
    #endif
    #if ALERTS
      dialogues.dispose()
    #endif
    // The open sign-in sheet ends while the session it answers still exists.
    closeAuthHost(self)
    if let session {
      self.session = nil
      releaseHatchSession(self, session)
    }
    finishHatchDispose(self) { $0.disposeTail() }
  }
  private func disposeTail() {
    disposeStatusBarPorts(self)
    closeLinkedHosts(self)
    #if FIELD
      endLeavingField()
      for case (let id, let input as TextInputView) in views {
        input.textInputRetireDelegate()
        retireField(id, input)
      }
      fieldValues.removeAll()
      dirtyFields.removeAll()
      composingFields.removeAll()
    #endif
    #if FIELD || (CAPTURED_SHOWN && CAPTURED_CLOCK)
      postedRuns = 0
    #endif
    detachAllGestureBridges()
    disposeAccess(self)
    views.values.forEach { $0.removeFromSuperview() }
    (views, bodyFont, typographyCache, recyclePool, inkCache) = ([:], nil, nil, nil, [:])
    (mountedRoots, entryByNode, accessCustom, containerAccess, paintOrderNodes) = (
      [], [:], [], [], []
    )
    (orderIndex, orderKeeps) = (nil, [:])
    clearDepartingLayers()
    #if SCROLL && VIEWPORT
      scrollInsets = ViewportScrollInsets()
    #endif
    #if COLOUR_SCOPES
      installedColourScopes.removeAll()
    #endif
    #if APPEARANCE
      layers.values.forEach { $0.removeFromSuperlayer() }
      (layers, paintCache) = ([:], [:])
      needsAppearanceRefresh = false
    #endif
    #if NAVIGATION
      disposeSplitHost()
      modals.dispose()
      routeDetents.removeAll()
      disposeWindowHost()
      windowHost = nil
      navigation.values.forEach {
        $0.delegate = nil
        detachStack($0)
      }
      (navigation, controllers, pendingPops, pendingModalPops) = ([:], [:], [:], [])
      (pendingBarHidden, pendingModalBarHidden) = ([:], [:])
      postedPops.removeAll()
      historyPops.removeAll()
      (interactiveReconcileOutlets, interactiveReconcileModals) = ([:], [:])
      (interactiveDivergedNavs, interactiveChromeCoords) = ([:], [:])
    #endif
  }
  /// A list, or another box or scroller whose role adds no stop. UIKit looks inside a view that is
  /// no element, so VoiceOver would read the rows once in the view and once after it.
  func isStructure(_ id: UInt32) -> Bool {
    guard let view = views[id], !view.isAccessibilityElement, let node = snapshot?.node(id) else {
      return false
    }
    return node.kind == SceneKind.box.rawValue || node.kind == SceneKind.scroll.rawValue
  }
  /// A scroller that lists its own content. VoiceOver moves past the edge of the screen only inside
  /// a list that a scroll view gives. UI tests read one flat list.
  func scroller(_ id: UInt32) -> UIScrollView? {
    guard #available(iOS 17.0, *), isStructure(id) else { return nil }
    return views[id] as? UIScrollView
  }
  func listScroller(_ view: UIScrollView, _ id: UInt32) {
    guard #available(iOS 17.0, *) else { return }
    containerAccess.insert(ObjectIdentifier(view))
    // Rows come and go while VoiceOver stays inside, so UIKit asks each time.
    view.accessibilityElementsBlock = { [weak self] in self?.accessibleContent(id, inside: true) }
    listForTests(view, id)
  }
  /// The elements in `root`, or only those below it when it is a scroller that gives its own list.
  func accessibleContent(_ root: UInt32?, forAutomation: Bool = false, inside: Bool = false)
    -> [Any]
  {
    #if ACCESSIBILITY
      return accessibleTree(root, forAutomation: forAutomation, inside: inside)
    #else
      return baseAccessibility(root, forAutomation: forAutomation, inside: inside)
    #endif
  }
  func platformFont(_ id: UInt32) -> UIFont {
    if let heading = headingFont(id) {
      return resolveFontFamilyHook(self, id, styledFont(id, heading))
    }
    let body = bodyFont ?? .preferredFont(forTextStyle: .body, compatibleWith: traitCollection)
    bodyFont = body
    let limited = limitedBody(self, id, body)
    let base = bodyTextFont(self, limited, snapshot?.font(id) ?? Float(limited.pointSize))
    return resolveFontFamilyHook(self, id, styledFont(id, base))
  }
  func placeLayer(_ layer: CALayer, below upper: CALayer, in parent: CALayer) {
    guard
      layer.superlayer !== parent
        || parent.sublayers.flatMap({ s in
          s.firstIndex(of: upper).map { $0 > 0 && s[$0 - 1] === layer }
        }) != true
    else { return }
    guard !wouldCycle(layer, under: parent) else {
      NSLog("Refusing to mount a layer inside itself")
      return
    }
    parent.insertSublayer(layer, below: upper)
  }
  private func childPositions<T: AnyObject>(_ children: [T]) -> [ObjectIdentifier: Int] {
    var index = [ObjectIdentifier: Int]()
    for (i, child) in children.enumerated() { index[ObjectIdentifier(child)] = i }
    return index
  }
  func behind(
    _ item: AnyObject, _ previous: AnyObject?, in container: AnyObject,
    _ children: @autoclosure () -> [AnyObject]
  ) -> Bool {
    let key = ObjectIdentifier(container)
    if orderIndex?[key] == nil { orderIndex?[key] = childPositions(children()) }
    let positions = orderIndex?[key]
    func position(_ child: AnyObject) -> Int? {
      if let positions { return positions[ObjectIdentifier(child)] }
      return children().firstIndex { $0 === child }
    }
    guard let i = position(item) else { return true }
    guard let previous else { return i != 0 }
    return position(previous).map { i <= $0 } ?? true
  }
  func reordered(_ view: UIView) {
    orderIndex?[ObjectIdentifier(view)] = nil
    orderIndex?[ObjectIdentifier(view.layer)] = nil
  }
  func keeping(_ target: UIView) -> Set<ObjectIdentifier> {
    let key = ObjectIdentifier(target)
    if let held = orderKeeps[key] { return held }
    let roots = target === self ? mountedRoots : (snapshot?.children(UInt32(target.tag)) ?? [])
    let at = childPositions(target.layer.sublayers ?? [])
    var placed: [(ObjectIdentifier, Int)] = []
    var pending = Array(roots.reversed())
    while let id = pending.popLast() {
      let view = views[id]
      #if APPEARANCE
        if paintOrderNodes.contains(id) {
          orderKeeps[key] = []
          return []
        }
      #endif
      let layer = mountedLayer(id)
      if view == nil { pending.append(contentsOf: (snapshot?.children(id) ?? []).reversed()) }
      if let layer, let i = at[ObjectIdentifier(layer)] {
        placed.append((ObjectIdentifier(layer), i))
      }
    }
    // ends[i] indexes the smallest final position for a subsequence of length i + 1.
    var ends = [Int]()
    var before = [Int](repeating: -1, count: placed.count)
    for (k, (_, p)) in placed.enumerated() {
      var (lo, hi) = (0, ends.count)
      while lo < hi {
        let mid = (lo + hi) / 2
        if placed[ends[mid]].1 < p { lo = mid + 1 } else { hi = mid }
      }
      if lo > 0 { before[k] = ends[lo - 1] }
      if lo == ends.count {
        ends.append(k)
      } else {
        ends[lo] = k
      }
    }
    var keep = Set<ObjectIdentifier>()
    var k = ends.last ?? -1
    while k >= 0 {
      keep.insert(placed[k].0)
      k = before[k]
    }
    orderKeeps[key] = keep
    return keep
  }
}

@MainActor func applyKeyboardDismissal(
  _ scroll: UIScrollView, _ row: ExactSceneScrollExtent?, refresh: @autoclosure () -> Bool = false
) {
  let mode = UIScrollView.KeyboardDismissMode(rawValue: Int(row?.keyboard_dismissal ?? 0)) ?? .none
  guard scroll.keyboardDismissMode != mode else { return }
  scroll.keyboardDismissMode = mode
  // UIKit needs a drag even when the content fits.
  let bounce = mode != .none || refresh()
  if scroll.alwaysBounceVertical != bounce { scroll.alwaysBounceVertical = bounce }
  followKeyboardDrag(scroll)
}
private func followKeyboardDrag<T: UIScrollView>(_: T) {}

struct NoSelectPicks {}
private func initialSelectPicks<T: UIView>(_: T.Type) -> NoSelectPicks { .init() }
private func initialPublication<T: UIView>(_: T.Type)
  -> (sequence: UInt64, unapplied: Bool, failure: String?)
{
  (0, false, nil)
}
private func defersAppSession<T: UIView>(_: T.Type) -> Bool { false }

// Concrete hooks in Links.swift outrank these fallbacks. Only selected hosts need storage.
@inline(__always) func syncDeparture(_: some UIView) {}
private func prepareDeliveryHost(_: some UIView) {}

private func loadDeliveryPlan(_: some UIView) -> Data? { nil }
private func runsDeliveredPlan(_: some UIView) -> Bool { false }
@MainActor private func liveDevPlan<T: UIViewController>(for _: T?) -> Data? { nil }
@MainActor private func liveDevSites<T: UIViewController>(for _: T?) -> Data? { nil }

/// `Moments.swift` has the functions of this kind for what an app links.
private func closeLinkedHosts(_: some UIView) {}
@inline(__always) private func installPointerTips(_: some UIView) {}

private func closeAuthHost(_: some UIView) {}

private func closeIntersections(_: some UIView) {}
private func buttonOpening(_: some UIView, _ open: Bool) -> Bool { open }
private func prepareButtonMetrics(_: some UIView, _: UnsafeMutableRawPointer, _: Bool) throws {}
private func refreshButtonMenus(_: some UIView) {}
private func refreshButtonMetrics(_: some UIView) {}
private func refreshRowRasterTraits(_: some UIView) {}
private func defersNativeOpening(_: some UIView) -> Bool { false }
private func disposeNativeDestination(_: some UIView) {}
private func attachNativeDestination(
  _: some UIView, _: UnsafeMutableRawPointer, opening: Bool = false
) {}
private func refreshNativeDestination(_: some UIView) {}
private func attachWorkerHost(_: some UIView, _: UnsafeMutableRawPointer) {}
func attachRangeReader(_: some UIView, _: UnsafeMutableRawPointer) {}
private func updateHapticWindow(_: some UIView) {}
private func hasMeasuredDialog(_: some UIView) -> Bool { false }
typealias SceneAckHandler = (CFRunLoopObserver?, CFRunLoopActivity) -> Void
func setViewportAck(_: some UIView, _: SceneAckHandler?) {}
private func disposeAccess(_: some UIView) {}
private func beginHatchDispose(_: some UIView) -> Bool { true }
private func releaseHatchSession(_: some UIView, _ raw: UnsafeMutableRawPointer) {
  exact_session_free(raw)
}
private func finishHatchDispose<T: UIView>(_ v: T, _ tail: (T) -> Void) { tail(v) }
private func hatchFace(_: some UIView, _: UInt32, replacing _: UIView? = nil) {}
private func scheduleHatchAppearanceRefresh(_: some UIView) {}
private func flushHatchAppearanceRefresh(_: some UIView) {}
#if ALERTS && FIELD
  @MainActor func isAdoptedPromptFieldHook(_ host: SessionView, _ id: UInt32, _ view: UIView)
    -> Bool
  {
    host.adoptedPromptFields.contains(id) && host.views[id] === view
      && host.dialogues.controllers.values.contains {
        ($0 as? UIAlertController)?.textFields?.contains(where: { $0 === view }) == true
      }
  }
  @MainActor func restorePromptFieldAfterHatchEnd(
    _ host: SessionView, _ id: UInt32, _ field: UITextField
  ) {
    guard isAdoptedPromptFieldHook(host, id, field),
      let scene = host.snapshot, let node = scene.node(id)
    else { return }
    let inert = scene.inert(id)
    let enabled = !inert && node.flags & SceneFlag.disabled == 0
    field.isEnabled = enabled
    field.isUserInteractionEnabled = enabled && node.flags & SceneFlag.editable != 0
    #if ACCESSIBILITY
      field.accessibilityElementsHidden =
        inert || host.accessPathHidden(id, in: scene, covered: nil)
    #else
      field.accessibilityElementsHidden = inert
    #endif
    field.accessibilityLabel = scene.name(id)
    field.accessibilityIdentifier = host.testIdentifier(id)
    host.fieldFace(id)
    host.updateHover(field, node)
  }
#endif
@inline(__always) func syncBoxShadowTransformHook<T: UIView>(
  _: T, _: UInt32, _: CATransform3D
) {}
private func inspectorAutomation(
  _: some UIView, _ content: [Any], container _: @MainActor (NSObject) -> UIView?
) -> [Any] { content }
func enableListPlacement<T>(_: T) {}
@inline(__always) func settleBarSelection<T: UIView>(_: T, _: Bool) {}
private func attachTabBarControllerHook(_: some UIView, _: UIViewController) {}
private func prepareCustomFontsHook(_: some UIView) {}
private func pumpIbexCarrier(_: some UIView) -> Bool { false }
private func usesOwnerViewport(_: some UIView) -> Bool { false }

@MainActor private func updateScreenWindow(_: some UIView) {}
private func refreshMountedOwners(_: some UIView) {}
@MainActor private func isFixedCoverViewport(_: some UIView) -> Bool { false }
private func resolveFontFamilyHook(_: some UIView, _: UInt32, _ f: UIFont) -> UIFont { f }
/// `ContextClick` replaces this for an app that handles `contextmenu`.
@inline(__always) private func moveContextClick(_: some UIView, to _: UIWindow?) {}
@inline(__always) private func previewBody(_: some UIView) -> UIFont? { nil }
@inline(__always) private func bodyTextFont<T: UIView>(_: T, _ body: UIFont, _ size: Float)
  -> UIFont
{
  size == Float(body.pointSize) ? body : body.withSize(CGFloat(size))
}
@inline(__always) private func bodyTextStyle<T: UIView>(_: T.Type, _ size: Float)
  -> (UIFont, NSParagraphStyle.LineBreakStrategy?)
{
  (.preferredFont(forTextStyle: .body).withSize(CGFloat(size)), nil)
}

@MainActor private func followActivities(_: some UIView) {}
@MainActor private func closeActivities(_: some UIView) {}
private func moveIntersections(_: some UIView, _: UInt32?) {}

@inline(__always) private func disposeStatusBarPorts(_: some UIView) {}
@inline(__always) private func disposeSuggestions<T>(_: T) {}

@MainActor private func resumeCanvasLaunch(_: some UIView) {}
