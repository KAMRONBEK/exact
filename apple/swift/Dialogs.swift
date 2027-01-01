import UIKit

@MainActor private func barPopoverSource(_ item: some UIBarButtonItem)
  -> UIPopoverPresentationControllerSourceItem
{ item }

// UIKit owns the live presentation. The scene owns its words, actions and invoker targets.
enum AlertClose {
  case immediate, afterPostedTurn
}
typealias AlertDelivery = (NativeTarget, @escaping (AlertClose) -> Void) -> Bool

// A replacement node cannot supply the revision for the original presentation's Close.
@MainActor func dialogTarget(_ held: NativeTarget, in host: SessionView) -> NativeTarget? {
  guard let scene = host.snapshot else { return nil }
  #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
    guard scene.authority?.same(as: held.authority) == true else { return nil }
  #endif
  guard scene.node(held.target.node)?.generation == held.target.generation else { return held }
  var current = held
  current.target.revision = scene.header.revision
  return current
}

// A host without the rectangle reader keeps the original command stride.
private enum DialogRect {
  init?(_ pointer: UnsafePointer<Double>?) { return nil }
}

final class DialogHost: NSObject, UIPopoverPresentationControllerDelegate {
  weak var host: SessionView?
  let storage = UIView()
  var controllers: [UInt32: UIViewController] = [:]
  #if DEVELOPMENT || ACCEPTANCE
    var handlerPresentations: [Bool] = []
  #endif
  var handlers: [UInt32: (AlertDelivery) -> Void] = [:]
  #if TEST_IDENTIFIERS
    private var identifierActions: [UInt32: UIAlertAction] = [:]
    func setTestIdentifier(_ node: UInt32, _ identifier: String?) {
      identifierActions[node]?.accessibilityIdentifier = identifier
      guard identifierActions[node] != nil,
        let part: ExactSceneDialogPart = host?.snapshot?.row(node, .dialogpart),
        let alert = controllers[part.owner] as? UIAlertController
      else { return }
      DialogHost.scheduleAlertActionDeduplication(alert)
    }
    func identifierAction(_ id: UInt32, _ action: UIAlertAction?) {
      identifierActions[id] = action
      if action != nil { setTestIdentifier(id, host?.testIdentifier(id)) }
    }
    private func clearIdentifierActions() { identifierActions.removeAll() }
  #else
    @inline(__always) func identifierAction(_: UInt32, _: UIAlertAction?) {}
    @inline(__always) private func clearIdentifierActions() {}
  #endif
  var actionShapes: [UInt32: [String]] = [:]
  // An alert that is shown again with other actions stays presented for the app.
  var replacing: Set<UInt32> = [], waiting: Set<UInt32> = []
  // An open action sheet that is shown again starts at the same button.
  private var actionSheetOpeners: [UInt32: SheetOpener] = [:]
  var pending: (UInt64, UInt32)?, request: UInt64 = 0
  private var pendingCascaded: UInt64?, deferredRetirements: [(UInt64, NativeTarget)] = []
  // The row can change or retire before UIKit finishes dismissing this opening.
  typealias Presentation = (seq: UInt64, shown: NativeTarget, popover: Bool)
  private(set) var presented: [UInt32: Presentation] = [:]
  private(set) var nextSeq: UInt64 = 0
  private var nextTransition: UInt64 = 0
  private typealias PendingShow = (
    opener: SheetOpener?, generation: UInt32, animated: Bool, seq: UInt64, modal: Bool
  )
  private typealias DismissEntry = (
    epoch: UInt64, controller: () -> UIViewController?, ownsCloseTargets: Bool, maxSeq: UInt64
  )
  private(set) var controllerIDs: [ObjectIdentifier: UInt32] = [:]
  private var dismissEpochs: [ObjectIdentifier: DismissEntry] = [:]
  private var deferredCloseTargets: [ObjectIdentifier: (epoch: UInt64, target: Presentation)] = [:]
  private var pendingPostedCloses: [UInt64: [Presentation]] = [:]
  private var pendingShows: [UInt32: PendingShow] = [:], pendingShowOrder: [UInt32] = []
  var hasPendingShow: Bool { !pendingShows.isEmpty }
  private var drainingPendingShows = false
  private func removePendingShow(_ id: UInt32) {
    pendingShowOrder.removeAll { $0 == id }
    if pendingShows.removeValue(forKey: id) != nil, let host { listDialogChanged(host) }
    replacing.remove(id)
  }
  private func setController(_ id: UInt32, _ vc: UIViewController?) {
    if let old = controllers[id] { controllerIDs.removeValue(forKey: ObjectIdentifier(old)) }
    controllers[id] = vc
    if let vc { controllerIDs[ObjectIdentifier(vc)] = id }
  }
  private func clearDismissEpoch(for key: ObjectIdentifier) {
    guard let old = dismissEpochs.removeValue(forKey: key), old.ownsCloseTargets else { return }
    releaseCloseTargets(old.epoch)
  }
  private func releaseCloseTargets(_ epoch: UInt64) {
    deferredCloseTargets = deferredCloseTargets.filter { $0.value.epoch != epoch }
    flushRetirements()
  }
  private func dismissBarrierSeq() -> UInt64 {
    dismissEpochs.values.reduce(0) { best, entry in
      entry.ownsCloseTargets && entry.controller() != nil ? max(best, entry.maxSeq) : best
    }
  }
  private func closeBarrierSeq() -> UInt64 {
    max(dismissBarrierSeq(), pendingPostedCloses.keys.max() ?? 0)
  }
  @discardableResult private func removeController(_ id: UInt32) -> UIViewController? {
    guard let old = controllers.removeValue(forKey: id) else { return nil }
    cancelSheetLayout(host, old)
    let key = ObjectIdentifier(old)
    controllerIDs.removeValue(forKey: key)
    if !(old.isBeingDismissed && dismissEpochs[key]?.controller() === old) {
      clearDismissEpoch(for: key)
    }
    return old
  }
  @discardableResult private func detach(_ id: UInt32, retiring: Bool = false) -> Presentation? {
    guard let item = presented.removeValue(forKey: id) else { return nil }
    cancelSheetLayout(host, controllers[id])
    endPanel(id)
    let opener = actionSheetOpeners.removeValue(forKey: id)
    if !retiring { restoreBarFocus(opener, item.seq) }
    dialogMenuChanged(self)
    (controllers[id] as? ContentController)?.opener = nil
    if retiring { noteRetiredPresentation() }
    return item
  }
  func reconcilePresented(report: Bool = false) {
    guard !presented.isEmpty else { return }
    let live = Set(rawChain().map(\.0))
    let detached = presented.filter { id, _ in
      if let banner = controllers[id]?.viewIfLoaded as? Banner {
        return banner.superview !== host && bannerOwner(banner, starting: false) == nil
      }
      return !live.contains(id) && pending?.1 != id && !replacing.contains(id)
        && controllers[id]?.isBeingPresented != true
    }
    guard !detached.isEmpty else { return }
    for id in detached.keys {
      (controllers[id]?.viewIfLoaded as? Banner)?.removeFromSuperview()
      detach(id)
    }
    for item in detached.values.sorted(by: { $0.seq > $1.seq }) { retire(item) }
    if report { reportStack() } else { noteRetiredPresentation() }
  }
  #if DIALOG_COMMANDS
    private var retiredPresentation = false
    #if DEVELOPMENT
      private var commandReadings: [[String: Any]] = []
      private var stackReadings: [[Double]] = []
      private var stackReports: [Int]?

      private func writeReadings(_ readings: [Any], _ witness: String) {
        do {
          let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
          let bytes = try JSONSerialization.data(withJSONObject: readings)
          try bytes.write(to: documents.appendingPathComponent(witness), options: .atomic)
        } catch { host?.refuse("dialog command witness could not write its readings: \(error)") }
      }

      func readCommandWork(
        _ witness: String, _ revision: UInt64, calls: Int, commands: Int = 0,
        checks: Int = 0, reports: [Int] = [], micros: Double = 0
      ) {
        commandReadings.append([
          "applied": host?.snapshot?.header.revision == revision,
          "commands": commands, "acknowledgements": calls, "checks": checks, "reports": reports,
          "micros": micros,
          "back_deliveries": host?.operationWork["back-deliveries"] ?? 0,
          "guard_checks": host?.revisionWork["back-guard-check"]?.count ?? 0,
          "guard_updates": host?.revisionWork["back-guard-update"]?.count ?? 0,
          "guard_rows": host?.operationWork["back-guard-rows"] ?? 0,
          "guard_stack": host?.revisionWork["back-guard-stack"]?.count ?? 0,
          "guard_retained": host?.snapshot?.entries.count ?? 0,
          "guard_micros": Double(host?.operationWork["back-guard-ns"] ?? 0) / 1000,
          "pop_visits": host?.revisionWork["back-pop-visit"]?.count ?? 0,
          "pop_staged": host?.revisionWork["back-pop-staged"]?.count ?? 0,
          "pop_attachments": host?.revisionWork["back-pop-attachment"]?.count ?? 0,
          "pop_removed_attachments": host?.revisionWork["back-pop-removed-attachment"]?.count ?? 0,
          "pop_layer_reads": host?.revisionWork["back-pop-layer-read"]?.count ?? 0,
          "pop_retire_micros": Double(
            host?.revisionWork["back-pop-retire-ns"]?.reduce(0) { $0 + Int($1) } ?? 0) / 1000,
          "guard_pop_ms": host?.revisionWork["back-pop-ms"]?.first ?? 0,
        ])
        writeReadings(commandReadings, witness)
      }
    #endif

    func acknowledge(
      _ session: UnsafeMutableRawPointer, _ ack: inout ExactSceneAcknowledgement,
      beforeModal: (UInt32) -> Bool = { _ in true }
    ) -> Bool {
      #if DEVELOPMENT
        let witness = argument("--dialog-command-witness")
        let start = CACurrentMediaTime()
        var checks = 0
        if witness != nil { stackReports = [] }
      #endif
      typealias Command = (UInt32, UInt32, UInt32, UInt32, UInt32, DialogRect?)
      var commands: [Command] = []
      let accepted = withUnsafeMutablePointer(to: &commands) { buffer in
        takeDialogCommands(session, &ack, buffer) {
          context, node, code, generation, source, mount, rect in
          context!.assumingMemoryBound(to: [Command].self).pointee.append(
            (node, code, generation, source, mount, DialogRect(rect)))
        }
      }
      guard accepted else { return false }
      #if DEVELOPMENT
        defer {
          if let witness, let reports = stackReports {
            readCommandWork(
              witness, ack.revision, calls: 1, commands: commands.count, checks: checks,
              reports: reports, micros: (CACurrentMediaTime() - start) * 1_000_000)
            stackReports = nil
          }
        }
      #endif
      reconcilePresented()
      publishRetiredStack()
      for (node, code, generation, source, mount, rect) in commands {
        #if DEVELOPMENT
          checks += 1
        #endif
        guard let dialog = declaredDialog(node) else {
          if code == 2, let host, closeHeaderSearch(host, node) { continue }
          #if DEVELOPMENT
            host?.refuse("Command target \(node) is not a dialog in the applied revision")
          #endif
          continue
        }
        if code == 4 || code == 5 || code == 6 {
          guard dialog.kind == 3, host?.snapshot?.node(node)?.generation == generation,
            source == 0 || host?.snapshot?.node(source)?.generation == mount
          else { continue }
        }
        guard accepts(code, for: node) else { continue }
        if code == 1 || code == 4 || code == 6 && pendingShows[node] == nil && !stands(node) {
          if let rect {
            if let target = host?.snapshot?.nativeTarget(source)?.target {
              show(node, fromRect: rectOpener(target, rect))
            }
            continue
          }
          if stands(node) { continue }
          if code == 1 && !beforeModal(node) { return true }
          show(node, invoker: source == 0 ? nil : source, invokerGen: mount, modal: code == 1)
        } else {
          removePendingShow(node)
          if stands(node) { close(node, timing: .afterPostedTurn) }
        }
      }
      return true
    }

    private func noteRetiredPresentation() { retiredPresentation = true }

    func publishRetiredStack() {
      if retiredPresentation { reportStack() }
    }

    private func reportStack() {
      retiredPresentation = false
      if let host {
        listDialogChanged(host)
        refreshComboboxes(host)
      }
      guard let session = host?.session else { return }
      #if DEVELOPMENT
        let witness = argument("--dialog-stack-witness")
        let started = CACurrentMediaTime()
      #endif
      let open = presentedChain()
      open.withUnsafeBufferPointer { publishDialogStack(session, $0.baseAddress, $0.count) }
      #if DEVELOPMENT
        stackReports?.append(open.count)
        if let witness {
          stackReadings.append([
            Double(open.count), Double(open.count),
            (CACurrentMediaTime() - started) * 1_000_000,
          ])
          writeReadings(stackReadings, witness)
        }
      #endif
    }
  #else
    @inline(__always) private func noteRetiredPresentation() {}
    @inline(__always) func publishRetiredStack() {}
    private func reportStack() {
      if let host {
        listDialogChanged(host)
        refreshComboboxes(host)
      }
    }
  #endif
  /// The dialog is open, and is not one that an earlier close is taking away.
  func stands(_ id: UInt32) -> Bool {
    presented[id] != nil && controllers[id].map(isRetiring) != true
  }
  private func accepts(_ command: UInt32, for id: UInt32) -> Bool {
    guard declaredDialog(id)?.kind == 3 else { return true }
    let popover = command == 4 || command == 5 || command == 6
    if let queued = pendingShows[id] { return queued.modal != popover }
    return !stands(id) || presented[id]?.popover == popover
  }
  var waitingForRow: SheetOpener?
  var moving: Bool { controllers.values.contains { $0.isBeingPresented || $0.isBeingDismissed } }
  /// No dialog is opening, closing or waiting to do so.
  var settled: Bool {
    !moving && pendingShowOrder.isEmpty && replacing.isEmpty
      && dismissEpochs.values.allSatisfy { $0.controller()?.presentingViewController == nil }
  }
  init(_ host: SessionView) { self.host = host }
  private func hasActiveDismiss(_ controller: UIViewController) -> Bool {
    sequence(first: controller, next: \.presentingViewController).contains {
      dismissEpochs[ObjectIdentifier($0)]?.controller() === $0
    }
  }
  func isRetiring(_ controller: UIViewController) -> Bool {
    sequence(first: controller, next: \.presentingViewController).contains {
      $0.isBeingDismissed || dismissEpochs[ObjectIdentifier($0)]?.controller() === $0
    }
  }
  func owner() -> UIViewController? {
    var owner = hostController()
    while let next = owner?.presentedViewController, !isRetiring(next) {
      #if NAVIGATION
        if host?.modals.isRetiring(next) == true { break }
      #endif
      owner = next
    }
    return owner
  }

  class ContentController: UIViewController, UIGestureRecognizerDelegate {
    var modalPanel = false
    var opener: SheetOpener?
    enum FirstLayout { case idle, opening, waiting }
    var firstLayout = FirstLayout.idle
    var lastLayout: (CGSize, UIEdgeInsets)?
    var report: ((ContentController, Bool) -> Void)?
    private var pending = false

    var needsFirstLayout: Bool {
      firstLayout != .idle && isBeingPresented && !isBeingDismissed
    }

    // Coalesce callbacks from the same layout. A scene application may start the next one.
    func scheduleReport() {
      guard report != nil, !pending else { return }
      pending = true
      DispatchQueue.main.async { [weak self] in
        guard let self, self.pending else { return }
        self.pending = false
        self.report?(self, false)
      }
    }

    override func viewDidLayoutSubviews() {
      super.viewDidLayoutSubviews()
      if let content = viewIfLoaded as? SceneContent, let host = content.host {
        paintFitSheet(host, UInt32(content.tag))
      }
      if needsFirstLayout {
        pending = false
        report?(self, false)
        if lastLayout == nil { scheduleReport() }
        return
      }
      guard let lastLayout, !isBeingPresented, presentedViewController == nil,
        lastLayout != (view.bounds.size, view.safeAreaInsets)
      else { return scheduleReport() }
      pending = false
      report?(self, true)
    }

    override func viewSafeAreaInsetsDidChange() {
      super.viewSafeAreaInsetsDidChange()
      scheduleReport()
    }

    override func viewDidDisappear(_ animated: Bool) {
      super.viewDidDisappear(animated)
      scheduleReport()
    }

    weak var configuredSheet: UISheetPresentationController?
    var heights: String?
    private(set) var fitHeight: CGFloat?

    // UIKit reports refused swipes but handles taps with the dimming view’s own recognizer.
    private weak var outsideTap: UITapGestureRecognizer?
    func watchOutside(_ enabled: Bool) {
      let backdrop =
        modalPresentationStyle == .overFullScreen ? viewIfLoaded : configuredSheet?.containerView
      let container = enabled ? backdrop : nil
      guard outsideTap?.view !== container else { return }
      if let tap = outsideTap { tap.view?.removeGestureRecognizer(tap) }
      guard let container else { return }
      let tap = UITapGestureRecognizer(target: self, action: #selector(tappedOutside))
      tap.delegate = self
      container.addGestureRecognizer(tap)
      outsideTap = tap
    }
    @objc private func tappedOutside(_ tap: UITapGestureRecognizer) {
      guard tap === outsideTap, let dialogs = presentationController?.delegate as? DialogHost,
        let id = dialogs.controllerIDs[ObjectIdentifier(self)], dialogs.row(id)?.closedby == 2
      else { return }
      dialogs.requestClose(id)
    }
    func gestureRecognizer(_ tap: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      guard tap === outsideTap, presentedViewController == nil else { return false }
      if modalPresentationStyle == .overFullScreen {
        guard let content = view as? SceneContent,
          let card = content.host?.views[UInt32(content.tag)]
        else { return false }
        return touch.view === content && !card.bounds.contains(touch.location(in: card))
      }
      guard let sheet = configuredSheet?.presentedView, let touched = touch.view else {
        return false
      }
      return !touched.isDescendant(of: sheet)
        && !sequence(first: touched, next: \.superview).contains { $0 is Banner }
    }
    func gestureRecognizer(
      _ tap: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
      guard tap === outsideTap, let container = tap.view else { return false }
      return (other as? UITapGestureRecognizer)?.numberOfTapsRequired == 1
        && other.view?.isDescendant(of: container) == true
    }

    func updateFitHeight(_ content: Float?, invalidate: Bool = true) {
      guard let content, heights?.contains("fit-content") == true else { return }
      // UIKit adds the system bottom band to an edge-attached detent.
      let extra = additionalSafeAreaInsets
      let height = (CGFloat(content) + extra.top + extra.bottom).rounded(.up)
      guard height != fitHeight else { return }
      fitHeight = height
      if invalidate, presentingViewController != nil, !isBeingDismissed {
        configuredSheet?.invalidateDetents()
      }
    }
  }

  /// The view UIKit shows as the sheet of a modal dialog.
  func sheetContent(_ id: UInt32) -> SceneContent? {
    guard let panel = controllers[id] as? ContentController,
      panel.modalPresentationStyle == .pageSheet
    else { return nil }
    return panel.viewIfLoaded as? SceneContent
  }

  private func configure(
    _ controller: ContentController, _ row: ExactSceneDialog, resized: Bool
  ) {
    let id = row.node
    updatePopover(controller, row, in: self)
    if row.kind == 3 && row.has_detents == 0 {
      guard resized, !controller.isBeingDismissed else { return }
      let size = host?.snapshot?.node(id)?.frame.size ?? .zero
      if controller.preferredContentSize != size { controller.preferredContentSize = size }
      return
    }
    let adaptive = controller.popoverPresentationController?.adaptiveSheetPresentationController
    guard let sheet = adaptive ?? controller.sheetPresentationController else { return }
    let heights = row.has_detents == 0 ? "fit-content" : text(id)
    // Replacing detents on an unrelated revision can reset the user's selected height.
    let install = controller.configuredSheet !== sheet || controller.heights != heights
    if install || resized {
      controller.heights = heights
      controller.updateFitHeight(host?.snapshot?.node(id)?.height, invalidate: !install)
    }
    if install && heights != "auto" {
      var detents: [UISheetPresentationController.Detent] = []
      for word in heights.split(separator: " ") {
        switch word {
        case "medium": detents.append(.medium())
        case "large": detents.append(.large())
        case "fit-content":
          detents.append(
            .custom(identifier: .init("exact.dialog")) { [weak controller] context in
              let height = controller?.fitHeight ?? context.maximumDetentValue
              return min(max(1, height), context.maximumDetentValue)
            })
        default:
          let percent = word.hasSuffix("%")
          guard let value = Double(percent ? word.dropLast() : word), value.isFinite,
            value > 0, !percent || value <= 100
          else {
            host?.refuse("invalid sheet height; publish the admitted navigationDetent")
            return
          }
          detents.append(
            .custom(identifier: .init("exact.dialog.\(word)")) { context in
              let maximum = context.maximumDetentValue
              return percent
                ? max(1, maximum * CGFloat(value / 100)) : min(max(1, CGFloat(value)), maximum)
            })
        }
      }
      sheet.detents = detents
    }
    if install { controller.configuredSheet = sheet }
    controller.watchOutside(row.closedby == 2)
    let visible = row.grabber == 1 || (row.grabber == 0 && sheet.detents.count > 1)
    if sheet.prefersGrabberVisible != visible { sheet.prefersGrabberVisible = visible }
  }

  func make(_ id: UInt32) -> UIViewController? {
    guard let host = host, let s = host.snapshot, let r = row(id) else { return nil }
    if r.kind == 0 || r.kind == 2 {
      let alert = UIAlertController(
        title: nil, message: nil, preferredStyle: r.kind == 0 ? .alert : .actionSheet)
      setWords(id, alert, in: s)
      #if FIELD
        let fieldID = s.subtree([id]).first { s.node($0)?.kind == SceneKind.field.rawValue }
        if let fieldID {
          alert.addTextField { host.adoptPromptField(fieldID, $0) }
        }
      #endif
      for part in alertActions(id) where !add(part, to: alert, in: s) { return nil }
      let closes = alert.actions.contains { r.kind == 0 || $0.style == .cancel }
      if !closes { addCancel(id, to: alert) }
      if r.kind == 2 {
        configurePopoverAnchor(for: alert, in: host, container: host)
      }
      return alert
    }
    let controller = dialogController(r)
    controller.modalPanel = r.kind == 1 && declaredDialog(id)?.kind == 3
    // Only a surface on the box itself selects document placement.
    let paint: ExactScenePaint? = s.row(id, .paint)
    let painted =
      r.has_detents == 0 && r.grabber == 0
      && paint.map { ($0.background_light | $0.background_dark) & 255 != 0 } == true
    if painted && r.kind == 3 && r.closedby == 0 {
      controller.modalPresentationStyle = .overFullScreen
      controller.view = Banner()
      return controller
    }
    let content = SceneContent()
    content.host = host
    content.tag = Int(id)
    content.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    if r.kind != 3 { content.backgroundColor = .systemBackground }
    content.accessibilityViewIsModal = r.kind == 1
    if r.kind == 1 { content.accessibilityLabel = s.name(id) }
    controller.view = content
    if painted && r.kind == 1 {
      controller.modalPresentationStyle = .overFullScreen
      content.backgroundColor = UIColor.black.withAlphaComponent(0.2)
      paintDialogBackdrop(controller, r, host)
      return controller
    }
    controller.modalPresentationStyle = r.kind == 3 ? .popover : .pageSheet
    bindDialogOwner(host, controller, id)
    if r.kind == 1 {
      controller.preferredContentSize = s.node(id)?.frame.size ?? .zero
    } else {
      controller.popoverPresentationController?.delegate = self
      configurePopoverAnchor(for: controller, in: host, container: host)
    }
    configure(controller, r, resized: true)
    return controller
  }
  // UIKit tracks a live source item. A clipped control needs its visible rect instead.
  static func attachPopover(
    _ popover: UIPopoverPresentationController, to anchor: UIView, in container: UIView
  ) -> Bool {
    if attachSourceRect(popover, anchor, container) { return true }
    if attachNamedBox(popover, in: container) { return true }
    guard let (rect, whole) = visibleRect(anchor.bounds, of: anchor, in: container) else {
      return false
    }
    if whole {
      popover.sourceView = nil
      popover.sourceRect = .null
      popover.sourceItem = anchor
    } else {
      popover.sourceItem = nil
      popover.sourceView = container
      popover.sourceRect = rect
    }
    return true
  }
  /// The part of `box` that shows in `container`, and whether that is all of it. A scroll view
  /// clips even if its content may show outside it, except when `scrolls` is false.
  static func visibleRect(
    _ box: CGRect, of anchor: UIView, in container: UIView, scrolls: Bool = true
  ) -> (CGRect, Bool)? {
    guard anchor.window === (container as? UIWindow ?? container.window) else { return nil }
    var visible = box
    var wasClipped = false
    for view in sequence(first: anchor, next: \.superview) {
      if view.isHidden || view.alpha <= 0 || visible.isEmpty { break }
      if view.clipsToBounds || scrolls && view is UIScrollView {
        let next = visible.intersection(view.bounds)
        if next != visible { wasClipped = true }
        visible = next
      }
      if view === container || view.superview == nil {
        let rect = view.convert(visible, to: container)
        let clipped = rect.intersection(container.bounds)
        if clipped.isEmpty { break }
        return (clipped, !wasClipped && clipped == rect)
      }
      visible = view.convert(visible, to: view.superview)
    }
    return nil
  }
  private func configurePopoverAnchor(
    for controller: UIViewController, opener: SheetOpener? = nil,
    in host: SessionView,
    container: UIView
  ) {
    guard let popover = controller.popoverPresentationController else { return }
    if let item = opener?.barItem(in: host) {
      popover.sourceItem = barPopoverSource(item)
      return
    }
    if let anchor = popoverAnchor(self, controller, opener, container) ?? opener?.view(in: host),
      Self.attachPopover(popover, to: anchor, in: container)
    {
      placePopover(popover, anchor, container)
      return
    }
    Self.centerPopover(popover, in: container)
  }
  static func centerPopover(_ popover: UIPopoverPresentationController, in container: UIView) {
    stopFollowingAnchor(popover.presentedViewController)
    popover.sourceItem = nil
    popover.sourceRect = CGRect(
      x: container.bounds.midX, y: container.bounds.midY, width: 1, height: 1)
    popover.permittedArrowDirections = []
    // An open popover moves when its source is attached again.
    popover.sourceView = nil
    popover.sourceView = container
  }
  func deliverAlert(_ target: NativeTarget, then close: @escaping (AlertClose) -> Void) -> Bool {
    guard let host else { return false }
    // UIKit dismisses before it invokes the alert action. Report that dismissal
    // after the activation in the input queue, including when its commit aborts.
    defer { close(.afterPostedTurn) }
    return host.nativeInput(target, .activate)
  }
  private func activeDialogIDs(in s: Snapshot) -> [UInt32] {
    #if NAVIGATION
      return s.all.filter { row($0) != nil && !s.inert($0) }
    #else
      return s.all.filter { row($0) != nil }
    #endif
  }
  func retainDepartingLayers(replaced: [UInt32], animated: Bool) {
    guard let host = host, let s = host.snapshot, !controllers.isEmpty else { return }
    let active = Set(activeDialogIDs(in: s)).subtracting(replaced)
    for (id, controller) in controllers where !active.contains(id) {
      guard let view = controller.viewIfLoaded, view is SceneContent,
        controller.presentingViewController != nil, view.window != nil,
        controller.isBeingDismissed || shouldAnimateTransition(animated, in: view)
      else { continue }
      host.departingLayers.insert(view.layer)
    }
  }
  func refresh(replaced: Set<UInt32>, reframed: Set<UInt32> = [], animated: Bool? = nil) {
    guard let host = host, let s = host.snapshot else { return }
    let ids = activeDialogIDs(in: s)
    handlers = handlers.filter { key, _ in
      let part: ExactSceneDialogPart? = s.row(key, .dialogpart)
      let live = part?.part == 4
      if !live { identifierAction(key, nil) }
      return live
    }
    reconcilePresented()
    placeBanners(host)
    let active = Set(ids).subtracting(replaced)
    let retired = Set(controllers.keys).subtracting(active)
    let order = retired.isEmpty ? [] : rawChain().map(\.0)
    let cascade = Array(order.drop(while: { !retired.contains($0) }).reversed())
    func attached(_ id: UInt32) -> Bool {
      guard let vc = controllers[id], vc.presentingViewController != nil else { return false }
      // A swipe can still cancel. Only a dismissal we own will retry it.
      return !vc.isBeingDismissed || !hasActiveDismiss(vc)
    }
    let closing = Set(cascade.filter { presented[$0] != nil && attached($0) })
    let lowestDismissed = cascade.last { retired.contains($0) && attached($0) }
    let clearRetiredContent: ([UIViewController]) -> Void = { list in
      for vc in list where vc.presentingViewController == nil {
        for subview in vc.viewIfLoaded?.subviews ?? [] { subview.removeFromSuperview() }
        for sublayer in vc.viewIfLoaded?.layer.sublayers ?? [] { sublayer.removeFromSuperlayer() }
      }
    }
    let inFlightDismissEpoch: (UIViewController) -> UInt64? = { vc in
      for ancestor in sequence(first: vc, next: \.presentingViewController)
      where ancestor.isBeingDismissed {
        if let entry = self.dismissEpochs[ObjectIdentifier(ancestor)],
          entry.ownsCloseTargets, entry.controller() === ancestor
        {
          return entry.epoch
        }
      }
      return nil
    }
    func removeRetired(_ id: UInt32, cascade: Bool) -> (UIViewController, Presentation?, UInt64?) {
      if pending?.1 == id {
        let seq = presented[id]?.seq ?? 0
        (pending, pendingCascaded) = (nil, nil)
        if seq > 0 { self.flushRetirements(above: seq) }
      }
      let epoch = cascade ? controllers[id].flatMap(inFlightDismissEpoch) : nil
      let controller = removeController(id)!
      removePendingShow(id)
      let target = detach(id, retiring: true)
      host.worked("dialog-retirement", id)
      return (controller, target, epoch)
    }
    var retiredContent: [UIViewController] = []
    var skippedDismissingChild = false
    for id in cascade {
      if !retired.contains(id) {
        if controllers[id].flatMap(inFlightDismissEpoch) != nil {
          skippedDismissingChild = true
          continue
        }
        if let pending, pending.1 == id {
          pendingCascaded = pending.0
          continue
        }
        retire(detach(id, retiring: true))
        continue
      }
      let (controller, target, epoch) = removeRetired(id, cascade: true)
      if closing.contains(id) { auditDialogDetached(host) }
      if controller.viewIfLoaded is SceneContent { retiredContent.append(controller) }
      if id == lowestDismissed {
        let toClear = retiredContent
        retiredContent.removeAll()
        retire(target)
        dismiss(id, controller, animated: animated) { _ in clearRetiredContent(toClear) }
      } else if let target, let epoch, skippedDismissingChild || id == cascade.first {
        deferredCloseTargets[ObjectIdentifier(controller)] = (epoch, target)
      } else {
        retire(target)
      }
      actionShapes[id] = nil
    }
    clearRetiredContent(retiredContent)
    for vc in retiredContent where vc.presentingViewController != nil {
      vc.transitionCoordinator?.animate(alongsideTransition: nil) { _ in
        DispatchQueue.main.async { clearRetiredContent([vc]) }
      }
    }
    for id in retired.subtracting(cascade).sorted(by: {
      (presented[$0]?.seq ?? 0) > (presented[$1]?.seq ?? 0)
    }) {
      let (controller, dropped, _) = removeRetired(id, cascade: false)
      let toClear = controller.viewIfLoaded is SceneContent ? [controller] : []
      dismiss(id, controller, animated: animated) { _ in clearRetiredContent(toClear) }
      retire(dropped)
      actionShapes[id] = nil
    }
    flushRetirements()
    for id in ids {
      let isAlert = row(id)?.kind == 0 || row(id)?.kind == 2
      let actionParts = isAlert ? alertActions(id) : []
      let shape = alertShape(actionParts, in: s)
      if let old = actionShapes[id], old != shape {
        if let alert = controllers[id] as? UIAlertController, alert.presentingViewController != nil
        {
          guard updateActions(id, alert, from: old, to: shape, in: s) else { return }
        } else {
          removeController(id)
        }
      }
      let fresh = controllers[id] == nil
      if fresh {
        setController(id, make(id))
        actionShapes[id] = shape
      }
      if let held = presented[id]?.shown, let target = dialogTarget(held, in: host) {
        presented[id]?.shown = target
      }
      if let root = host.views[id], let parent = parent(id), root.superview !== parent {
        #if NAVIGATION
          for (outlet, nav) in host.navigation where nav.view.isDescendant(of: root) {
            if let target = nav.view.superview, let owner = controllers[id], nav.parent !== owner {
              host.worked("navigation-insert", outlet)
              host.attachStack(nav, to: target, owner: owner)
            }
          }
        #endif
        root.removeFromSuperview()
        parent.addSubview(root)
        root.frame.origin = dialogOrigin(id, s.node(id)?.frame ?? root.frame)
      }
      if let alert = controllers[id] as? UIAlertController {
        setWords(id, alert, in: s)
        // The host's own Cancel comes after the authored actions.
        if actionShapes[id] == shape {
          for (action, part) in zip(alert.actions, actionParts) {
            let enabled = actionEnabled(part.node, in: s, host: host)
            if action.isEnabled != enabled {
              action.isEnabled = enabled
              installDefault(part, action, on: alert)
            }
          }
        }
        DialogHost.scheduleAlertActionDeduplication(alert)
      } else if !fresh, let panel = controllers[id] as? ContentController, let r = row(id) {
        if r.kind == 1 { panel.viewIfLoaded?.accessibilityLabel = s.name(id) }
        if panel.modalPresentationStyle == .overFullScreen {
          paintDialogBackdrop(panel, r, host)
          panel.watchOutside(r.closedby == 2)
        } else {
          configure(panel, r, resized: reframed.contains(id))
        }
      }
      paintFitSheet(host, id)
    }
  }
  func retryPendingShows() {
    guard !drainingPendingShows else { return }
    drainingPendingShows = true
    defer { drainingPendingShows = false }
    while let id = pendingShowOrder.first {
      if let queued = pendingShows[id], host?.snapshot?.node(id)?.generation == queued.generation {
        show(id, animated: queued.animated, fromQueue: true)
        if pendingShowOrder.first == id { break }
      } else {
        removePendingShow(id)
      }
    }
  }
  func show(
    _ id: UInt32, invoker: UInt32? = nil, invokerGen: UInt32? = nil, animated: Bool? = nil,
    fromQueue: Bool = false, modal: Bool = false, fromRect: SheetOpener? = nil
  ) {
    reconcilePresented()
    if let fromRect, stands(id), let host {
      if !pointAtRect(controllers[id], fromRect, in: host), retiresAnchor(fromRect) { close(id) }
      return
    }
    let asSheet = fromQueue ? pendingShows[id]?.modal == true : modal
    let panel = !stands(id) && declaredDialog(id)?.kind == 3
    let existing = controllers[id]
    let requestedAnimated = animated ?? UIView.areAnimationsEnabled
    guard existing != nil || (panel && asSheet),
      !(existing?.viewIfLoaded is Banner && stands(id)),
      existing?.presentingViewController == nil || existing.map(isRetiring) == true
        || presented[id] == nil,
      let host, let presentedTarget = host.snapshot?.nativeTarget(id)
    else {
      removePendingShow(id)
      return publishRetiredStack()
    }
    guard let owner = owner() else {
      if replacing.contains(id) { removePendingShow(id) }
      return publishRetiredStack()
    }
    let opener: SheetOpener? = {
      if let fromRect { return fromRect }
      if fromQueue { return pendingShows[id]?.opener }
      if replacing.contains(id) { return actionSheetOpeners[id] }
      guard let invoker, let target = host.snapshot?.nativeTarget(invoker)?.target,
        invokerGen == nil || invokerGen == target.generation
      else { return nil }
      let sheet = panel ? asSheet : row(id)?.kind == 1
      return sheet ? sheetOpener(host, target) : SheetOpener(target)
    }()
    func queueShow() {
      let generation = presentedTarget.target.generation
      if !fromQueue, let queued = pendingShows[id], queued.generation == generation {
        pendingShows[id] = (opener, generation, requestedAnimated, queued.seq, asSheet)
        return
      }
      nextTransition += 1
      let seq = nextTransition
      if pendingShows[id] == nil { pendingShowOrder.append(id) }
      pendingShows[id] = (opener, generation, requestedAnimated, seq, asSheet)
      retryPresentation(controllers[id] ?? owner, from: owner) { [weak self] in
        if self?.pendingShows[id]?.seq == seq { self?.retryPendingShows() }
      }
    }
    let ready =
      owner.viewIfLoaded?.window != nil && !owner.isBeingPresented && !owner.isBeingDismissed
      && owner.presentedViewController == nil && existing?.presentingViewController == nil
    // Finish reporting the old mode even if UIKit can present the new one immediately.
    if panel {
      func sameMount(_ shown: NativeTarget) -> Bool {
        shown.target.node == id && shown.target.generation == presentedTarget.target.generation
      }
      if pendingPostedCloses.values.contains(where: { batch in
        batch.contains { $0.popover == asSheet && sameMount($0.shown) }
      }) || (!asSheet && deferredRetirements.contains { sameMount($0.1) }) {
        return queueShow()
      }
    }
    let blockedByQueue = !fromQueue && !pendingShowOrder.isEmpty && pendingShowOrder.first != id
    guard !blockedByQueue, ready else {
      queueShow()
      if ready { retryPendingShows() }
      return
    }
    if panel {
      guard beginPanel(id, modal: asSheet) else { return removePendingShow(id) }
      if (controllers[id] as? ContentController)?.modalPanel != asSheet {
        removeController(id)
        refresh(replaced: [])
      }
    }
    defer {
      if asSheet && presented[id] == nil { endPanel(id) }
    }
    guard var controller = controllers[id] else { return removePendingShow(id) }
    if controller is UIAlertController, let s = host.snapshot, let replacement = make(id) {
      setController(id, replacement)
      actionShapes[id] = alertShape(alertActions(id), in: s)
      controller = replacement
    }
    waitingForRow = nil
    let dialog = row(id)
    // Dismissal can clear the modal flag and replace the presentation controller.
    if let panel = controller as? ContentController, let dialog {
      if dialog.kind == 1 {
        panel.opener = opener
        panel.view.accessibilityViewIsModal = true
      }
      panel.presentationController?.delegate = self
      if panel.modalPresentationStyle != .overFullScreen {
        configure(panel, dialog, resized: dialog.kind == 3)
      }
    }
    guard pointAtRect(controller, opener, in: host) else { return removePendingShow(id) }
    if !hasSourceRect(controller)
      && (dialog?.kind == 2 || controller.modalPresentationStyle == .popover)
    {
      // A panel can present another panel whose button is still on the page.
      let onPage =
        owner.modalPresentationStyle == .popover
        && opener?.view(in: host)?.isDescendant(of: host) == true
      configurePopoverAnchor(
        for: controller, opener: opener, in: host,
        container: onPage ? host : owner.viewIfLoaded ?? host)
    }
    // A nonzero scene tag sends hit testing around the banner’s pass-through override.
    if !(controller.viewIfLoaded is Banner) { controller.view.tag = Int(id) }
    clearDismissEpoch(for: ObjectIdentifier(controller))
    let animate = shouldAnimateTransition(requestedAnimated, in: owner.viewIfLoaded)
    if !(controller.viewIfLoaded is Banner) { interruptPointer(host) }
    sheetComesHook(host)
    if let banner = controller.viewIfLoaded as? Banner {
      guard let (container, frame) = bannerPlacement(id, in: host, on: owner) else {
        removePendingShow(id)
        return publishRetiredStack()
      }
      banner.frame = frame
      // A page and its controls can rank as high as twice a signed 32-bit z-index.
      banner.layer.zPosition = CGFloat(1 << 34)
      banner.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      container.addSubview(banner)
      announceBanner(host, id)
    } else if let controller = controller as? ContentController {
      withAnimationsEnabled(animate) {
        if controller.report != nil, controller.lastLayout == nil,
          controller.modalPresentationStyle == .pageSheet
        {
          controller.firstLayout = .opening
        }
        owner.present(controller, animated: animate) { [weak self, weak controller, weak owner] in
          guard let self, let controller else { return }
          defer {
            if let host = self.host { finishSheetLayout(host, controller) }
          }
          guard self.controllers[id] === controller,
            controller.presentingViewController != nil, !controller.isBeingDismissed
          else { return }
          controller.watchOutside(self.row(id)?.closedby == 2)
          guard self.row(id)?.kind == 1 else { return }
          self.focusSheet("show", controller.view)
          if let content = owner?.viewIfLoaded as? SceneContent {
            self.auditDialogInnerCover(content)
          }
        }
      }
    } else if let alert = controller as? UIAlertController {
      withAnimationsEnabled(animate) {
        owner.present(alert, animated: animate) { [weak alert] in
          if let alert { DialogHost.scheduleAlertActionDeduplication(alert) }
        }
      }
      DialogHost.scheduleAlertActionDeduplication(alert)
    }
    if controller.presentingViewController != nil || controller.viewIfLoaded is Banner {
      removePendingShow(id)
      if pending?.1 == id { pendingCascaded = nil }
      nextSeq += 1
      presented[id] = (nextSeq, presentedTarget, dialog?.kind == 3)
      if dialog?.kind == 2 { actionSheetOpeners[id] = opener }
      // This presentation can close again before the previous Close reaches the main queue.
      for seq in pendingPostedCloses.keys {
        pendingPostedCloses[seq]?.removeAll(where: reopened)
      }
      dialogMenuChanged(self)
      reportStack()
      if panel { reportPopover(self, presentedTarget, open: true) }
      if !fromQueue && !pendingShowOrder.isEmpty { retryPendingShows() }
    } else {
      cancelSheetLayout(host, controller)
      stopFollowingAnchor(controller)
      queueShow()
    }
  }
  private func restoreBarFocus(_ opener: SheetOpener?, _ seq: UInt64) {
    guard let opener, let host, opener.barItem(in: host) != nil else { return }
    // Give a dialog requested by the same action the first chance to take focus.
    DispatchQueue.main.async { [weak self, weak host] in
      guard let self, let host, self.host === host, seq == self.nextSeq,
        self.pendingShows.isEmpty, let item = opener.barItem(in: host)
      else { return }
      self.returnFocus(item)
    }
  }
  func returnFocus(_ element: NSObject?) { focusSheet("close", element) }
  private func focusSheet(_ phase: String, _ target: NSObject?) {
    UIAccessibility.post(notification: .screenChanged, argument: target)
    auditDialogFocus(phase, target?.accessibilityLabel.map { [$0] } ?? [])
  }
  private func dismiss(
    _ id: UInt32, _ controller: UIViewController, throughPresenter: Bool = true,
    animated: Bool? = nil, closeMaxSeq: UInt64? = nil,
    attemptsLeft: Int = modalRetryLimit, epoch: UInt64? = nil,
    completed: ((UInt64) -> Void)? = nil
  ) {
    let controllerId = ObjectIdentifier(controller)
    if let epoch, dismissEpochs[controllerId]?.epoch != epoch { return }
    (controller.viewIfLoaded as? Banner)?.removeFromSuperview()
    stopFollowingAnchor(controller)
    let sheet =
      controller.modalPresentationStyle == .popover ? nil : controller as? ContentController
    func beginDismissal() -> UInt64 {
      clearDismissEpoch(for: controllerId)
      nextTransition &+= 1
      let epoch = nextTransition
      dismissEpochs[controllerId] = (
        epoch, { [weak controller] in controller }, closeMaxSeq != nil, closeMaxSeq ?? 0
      )
      return epoch
    }
    let activeEpoch = epoch ?? beginDismissal()
    closeBanners(over: controller)
    var finished = false
    let finishOnce: @MainActor () -> Void = { [weak self, weak sheet] in
      guard !finished else { return }
      finished = true
      if self?.dismissEpochs[controllerId]?.epoch == activeEpoch {
        sheet?.opener = nil
        self?.dismissEpochs.removeValue(forKey: controllerId)
      }
      completed?(activeEpoch)
      if closeMaxSeq != nil { self?.releaseCloseTargets(activeEpoch) }
      self?.retryPendingShows()
      #if NAVIGATION
        self?.host?.presentWaitingModals()
      #endif
    }
    let requestedAnimated = animated ?? UIView.areAnimationsEnabled
    let dismisser = throughPresenter ? controller.presentingViewController : controller
    let isPresented: () -> Bool = {
      controller.presentingViewController != nil
        || (!throughPresenter && controller.presentedViewController != nil)
    }
    guard let dismisser, isPresented() else { return finishOnce() }
    if epoch == nil, let sheet { sheet.opener?.dismissing(sheet.view) }
    let chain = Array(sequence(first: controller, next: \.presentedViewController))
    let dismissing = chain.first(where: \.isBeingDismissed)
    func waitAndRetry(_ coordinator: UIViewControllerTransitionCoordinator?) {
      waitForTransitionRetry(
        coordinator: coordinator,
        attemptsLeft: attemptsLeft, operation: "dialog dismissal transition",
        onExhausted: {
          guard dismissEpochs[controllerId]?.epoch == activeEpoch else { return }
          guard isPresented() else { return finishOnce() }
          dismisser.dismiss(animated: false, completion: finishOnce)
          if isPresented() { finishOnce() }
        },
        retry: { [weak self, weak controller] in
          guard let self, self.dismissEpochs[controllerId]?.epoch == activeEpoch else { return }
          guard let controller else { return finishOnce() }
          self.dismiss(
            id, controller, throughPresenter: throughPresenter, animated: requestedAnimated,
            closeMaxSeq: closeMaxSeq, attemptsLeft: attemptsLeft - 1, epoch: activeEpoch,
            completed: completed)
        })
    }
    if dismisser.isBeingPresented || chain.contains(where: \.isBeingPresented)
      || dismissing != nil
    {
      let coordinator =
        dismissing?.transitionCoordinator ?? chain.compactMap(\.transitionCoordinator).first
        ?? dismisser.transitionCoordinator
      return waitAndRetry(coordinator)
    }
    let visibleView =
      chain.last(where: { $0.viewIfLoaded?.window != nil })?.viewIfLoaded ?? controller.viewIfLoaded
    let animate = shouldAnimateTransition(requestedAnimated, in: visibleView)
    if throughPresenter, let child = dismissCovers(chain, animated: animate) {
      return waitAndRetry(child.transitionCoordinator ?? controller.transitionCoordinator)
    }
    let presentation = nextSeq
    withAnimationsEnabled(animate) {
      dismisser.dismiss(animated: animate) { [weak self] in
        defer { finishOnce() }
        guard let self, let sheet, sheet.presentingViewController == nil,
          self.dismissEpochs[controllerId]?.epoch == activeEpoch
        else { return }
        guard let opener = sheet.opener else { return self.returnFocus(nil) }
        opener.restore(self, superseded: self.nextSeq != presentation || !self.pendingShows.isEmpty)
      }
    }
    if isPresented() && !controller.isBeingDismissed {
      waitAndRetry(controller.transitionCoordinator ?? dismisser.transitionCoordinator)
    }
  }
  func close(_ id: UInt32, timing: AlertClose = .immediate) {
    removePendingShow(id)
    guard let controller = controllers[id], !hasActiveDismiss(controller) else { return }
    let raw = rawChain()
    let start = raw.last?.0 == id ? raw.count - 1 : raw.firstIndex { $0.0 == id }
    if let start, raw.count > 1 || controller.presentedViewController != nil,
      controller.presentingViewController != nil, !controller.isBeingDismissed
    {
      let closing = raw[start...].reversed().map { ($0.0, $0.1, presented[$0.0]?.seq ?? 0) }
      let closeMaxSeq = closing.map(\.2).max() ?? 0
      return dismiss(id, controller, closeMaxSeq: closeMaxSeq) { [weak self] activeEpoch in
        guard let self else { return }
        // UIKit can retain a child's presenter after detaching both controllers.
        // Only the live presentation chain can still own that child's Close.
        let live = self.rawChain()
        let closed = closing.compactMap { node, controller, seq -> Presentation? in
          guard !live.contains(where: { $0.1 === controller }) else { return nil }
          let key = ObjectIdentifier(controller)
          if let deferred = self.deferredCloseTargets[key], deferred.epoch == activeEpoch {
            self.deferredCloseTargets.removeValue(forKey: key)
            return deferred.target
          }
          return self.presented[node]?.seq == seq ? self.detach(node) : nil
        }
        guard !closed.isEmpty else { return }
        self.reportStack()
        self.postClosedTargets(closed, timing: timing, barrierSeq: closeMaxSeq)
      }
    }
    let target = presented.removeValue(forKey: id)
    cancelSheetLayout(host, controller)
    let opener = actionSheetOpeners.removeValue(forKey: id)
    dismiss(id, controller, throughPresenter: controller.presentedViewController != nil) {
      [weak self] _ in
      if let target { self?.restoreBarFocus(opener, target.seq) }
    }
    if let target {
      endPanel(id)
      dialogMenuChanged(self)
      reportStack()
      postClosedTargets([target], timing: timing, barrierSeq: target.seq)
    }
  }

  /// The same mount can switch between a modal and a popover in one action.
  private func reopened(_ item: Presentation) -> Bool {
    guard let current = presented[item.shown.target.node] else { return false }
    return current.shown.target.generation == item.shown.target.generation
      && current.popover == item.popover
  }
  private func postClosedTargets(
    _ targets: [Presentation], timing: AlertClose, barrierSeq: UInt64 = 0
  ) {
    guard let host else { return }
    if timing == .afterPostedTurn {
      let dialogs = targets.filter { !reopened($0) }
      guard !dialogs.isEmpty else { return }
      pendingPostedCloses[barrierSeq] = dialogs
      // The posted turn frees queue room before Close delivers the dismissed dialog's target.
      DispatchQueue.main.async { [weak self] in
        guard let self else { return }
        defer {
          self.pendingPostedCloses[barrierSeq] = nil
          self.flushRetirements()
          if self.hasPendingShow { self.retryPendingShows() }
        }
        guard let host = self.host else { return }
        for held in self.pendingPostedCloses[barrierSeq] ?? [] {
          if !held.popover, let target = dialogTarget(held.shown, in: host) {
            host.nativeInput(target, .close)
          }
          reportPopover(self, held.shown, open: false)
        }
      }
    } else {
      let barrier = closeBarrierSeq()
      for item in targets where !reopened(item) {
        let (seq, target, popover) = item
        if popover {
          reportPopover(self, target, open: false)
          continue
        }
        if barrier > seq {
          deferredRetirements.append((seq, target))
        } else if let current = dialogTarget(target, in: host) {
          host.nativeInput(current, .close)
          reportPopover(self, current, open: false)
        }
      }
    }
  }
  /// `opener` replaces a menu item as the place of the dialog. UIKit shows no view for the item.
  @discardableResult func activate(
    _ id: UInt32, value: String = "", from opener: UInt32? = nil
  ) -> Bool {
    guard let host = host, let s = host.snapshot else { return false }
    let part: ExactSceneDialogPart? = s.row(id, .dialogpart)
    let invocation: ExactSceneInvocation? = s.row(id, .invocation)
    if let part, part.part == 4, let owner = row(part.owner), owner.kind == 0 || owner.kind == 2 {
      handlers[id]? { [weak self] target, close in self?.deliverAlert(target, then: close) == true }
      return true
    }
    // Ordinary sheet buttons keep their captured press and its user activation.
    guard let i = invocation else { return false }
    guard let captured = s.nativeTarget(id) else { return false }
    host.nativeInput(captured, .activate, value: value)
    guard accepts(i.command, for: i.target) else { return true }
    switch i.command {
    case 1, 4: show(i.target, invoker: opener ?? id, modal: i.command == 1)
    case 2, 5:
      removePendingShow(i.target)
      if controllers[i.target].map(isRetiring) != true { close(i.target) }
    case 3: requestClose(i.target)
    case 6:
      if pendingShows[i.target] != nil {
        removePendingShow(i.target)
      } else if stands(i.target) {
        close(i.target)
      } else {
        show(i.target, invoker: id)
      }
    default: host.refuse("unknown invoker command; regenerate scene")
    }
    return true
  }
  func requestClose(_ node: UInt32) {
    reconcilePresented(report: true)
    guard let target = presented[node]?.shown, pending == nil else { return }
    let id = target.target.node
    guard row(id)?.closedby != 0, controllers[id].map(isRetiring) != true else { return }
    if presented[id]?.popover == true { return close(id) }
    let next = request + 1
    guard host?.nativeInput(target, .requestclose, request: next) == true else { return }
    request = next
    pending = (next, id)
    pendingCascaded = nil
    DispatchQueue.main.async { [weak self] in self?.completeRequest(next) }
  }
  private func retire(_ item: Presentation?) {
    guard let item else { return }
    let (seq, target, popover) = item
    if popover {
      if !reopened(item) { reportPopover(self, target, open: false) }
      return
    }
    let barrier = closeBarrierSeq()
    guard pending != nil || (barrier > 0 && seq <= barrier) else { return postRetirement(target) }
    host?.worked("dialog-retirement-deferred", target.target.node)
    deferredRetirements.append((seq, target))
  }
  private func postRetirement(_ captured: NativeTarget) {
    guard let host else { return }
    host.worked("dialog-retirement-post", captured.target.node)
    #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
      // A retained generation can still receive Close after the publication advances.
      let address = captured.target
      guard host.snapshot?.node(address.node)?.generation == address.generation,
        host.snapshot?.inert(address.node) == false
      else { return }
    #endif
    guard let target = dialogTarget(captured, in: host) else { return }
    host.nativeInput(target, .close, reportError: false)
    reportPopover(self, target, open: false)
  }
  private func flushRetirements(above minSeq: UInt64 = 0) {
    guard pending == nil, !deferredRetirements.isEmpty else { return }
    let floor = max(minSeq, closeBarrierSeq())
    let ready = floor == 0 ? deferredRetirements : deferredRetirements.filter { $0.0 > floor }
    deferredRetirements.removeAll { floor == 0 || $0.0 > floor }
    for (seq, target) in ready.sorted(by: { $0.0 > $1.0 })
    where !reopened((seq, target, false)) {
      postRetirement(target)
    }
  }
  func resetRequests() {
    waitingForRow = nil
    (pending, pendingCascaded) = (nil, nil)
    (pendingShows, pendingShowOrder, replacing, deferredRetirements) = ([:], [], [], [])
    deferredCloseTargets.removeAll()
    pendingPostedCloses.removeAll()
    #if DIALOG_COMMANDS
      retiredPresentation = false
    #endif
  }
  func dispose() {
    resetRequests()
    (handlers, actionShapes, presented, actionSheetOpeners) = ([:], [:], [:], [:])
    clearIdentifierActions()
    let active = Array(controllers.values) + dismissEpochs.values.compactMap { $0.controller() }
    (controllers, controllerIDs, dismissEpochs) = ([:], [:], [:])
    for case let banner as Banner in active.compactMap(\.viewIfLoaded) {
      banner.removeFromSuperview()
    }
    dismissDetached(active)
  }
  private func completeRequest(_ completed: UInt64) {
    guard let (request, id) = pending, request == completed else { return }
    let answer = decision(request, id)
    let cascaded = pendingCascaded == completed
    let pendingSeq = presented[id]?.seq ?? 0
    (pending, pendingCascaded) = (nil, nil)
    defer {
      flushRetirements()
      if hasPendingShow { retryPendingShows() }
    }
    guard host != nil else { return }
    if cascaded
      || controllers[id].map({ $0.presentingViewController == nil && !$0.isBeingDismissed }) == true
    {
      if pendingSeq > 0 { flushRetirements(above: pendingSeq) }
      guard let target = detach(id) else { return }
      let held = pendingSeq <= closeBarrierSeq()
      let waitsForDismissal = held && dismissBarrierSeq() >= pendingSeq
      if waitsForDismissal { noteRetiredPresentation() } else { reportStack() }
      if held { return retire(target) }
      return postClosedTargets([target], timing: .immediate, barrierSeq: pendingSeq)
    }
    if pendingSeq > 0 { flushRetirements(above: pendingSeq) }
    guard let answer, answer.generation == presented[id]?.shown.target.generation else { return }
    if answer.allowed != 0 { close(id) }
  }
  private func decision(_ request: UInt64, _ node: UInt32) -> ExactSceneNativeDecision? {
    var answer = ExactSceneNativeDecision()
    guard let raw = host?.session, exact_session_native_decision(raw, &answer) else { return nil }
    return answer.request == request && answer.node == node ? answer : nil
  }
  func adaptivePresentationStyle(
    for controller: UIPresentationController, traitCollection: UITraitCollection
  ) -> UIModalPresentationStyle {
    let key = ObjectIdentifier(controller.presentedViewController)
    guard let id = controllerIDs[key], let panel = row(id), panel.kind == 3 else { return .none }
    return panel.has_detents == 0 && !hasSourceRect(controller.presentedViewController)
      ? .none : .automatic
  }

  func presentationControllerShouldDismiss(_ presentation: UIPresentationController) -> Bool {
    guard presentation is UIPopoverPresentationController else { return false }
    let vc = presentation.presentedViewController
    guard let id = controllerIDs[ObjectIdentifier(vc)], let dialog = row(id) else { return true }
    return dialog.kind == 3 && dialog.closedby == 2 && !hasActiveDismiss(vc)
  }
  func presentationControllerWillDismiss(_ presentation: UIPresentationController) {
    let vc = presentation.presentedViewController
    guard presentation is UIPopoverPresentationController, !hasActiveDismiss(vc),
      vc.transitionCoordinator?.isInteractive != true,
      let id = controllerIDs[ObjectIdentifier(vc)], actionSheetOpeners[id] == nil,
      pending?.1 != id, let target = detach(id)
    else { return }
    reportStack()
    retire(target)
  }
  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    reconcilePresented(report: true)
    retryPendingShows()
    #if NAVIGATION
      host?.presentWaitingModals()
    #endif
  }
  func presentationControllerDidAttemptToDismiss(_ presentation: UIPresentationController) {
    let key = ObjectIdentifier(presentation.presentedViewController)
    if let id = controllerIDs[key] { requestClose(id) }
  }
  #if DEVELOPMENT || ACCEPTANCE
    func press(_ id: UInt32, deliver: AlertDelivery? = nil, finished: @escaping () -> Void = {})
      throws -> Bool
    {
      guard let host = host, let part: ExactSceneDialogPart = host.snapshot?.row(id, .dialogpart),
        part.part == 4,
        let controller = controllers[part.owner], controller.presentingViewController != nil,
        owner() === controller
      else { return false }
      guard controller is UIAlertController else { return false }
      guard host.snapshot?.node(id).map({ $0.flags & SceneFlag.disabled == 0 }) == true,
        let handler = handlers[id]
      else {
        throw NSError(
          domain: "alert action is disabled or retired; inspect the presented action", code: 1)
      }
      let action = { [weak self] in
        handler(deliver ?? { target, close in self?.deliverAlert(target, then: close) == true })
        finished()
      }
      controller.dismiss(animated: false, completion: action)
      return true
    }
  #endif
}
@MainActor @inline(__always)
func retainDepartingDialogLayers(_ view: SessionView, replaced: [UInt32], animated: Bool) {
  view.dialogues.retainDepartingLayers(replaced: replaced, animated: animated)
}

@MainActor @inline(__always) private func paintDialogBackdrop(
  _: some UIViewController, _: ExactSceneDialog, _: SessionView
) {}
@MainActor private func reportPopover(_: some AnyObject, _: NativeTarget, open _: Bool) {}
@MainActor private func dialogMenuChanged(_: some AnyObject) {}
@MainActor private func announceBanner(_: some UIView, _: UInt32) {}

@MainActor private func finishSheetLayout(_: some UIView, _: DialogHost.ContentController) {}
@MainActor private func cancelSheetLayout(_: (some UIView)?, _: UIViewController?) {}

@MainActor private func bindDialogOwner(
  _: some UIView, _: DialogHost.ContentController, _: UInt32
) {}

extension SessionView {
  @inline(__always) fileprivate func sharingBarItem<T>(_: T, in _: UIWindow) -> (
    UIViewController, UIBarButtonItem
  )? { nil }
}

@MainActor class SheetOpener {
  let mount: ExactSceneTarget
  init(_ mount: ExactSceneTarget) { self.mount = mount }
  // A projected button has no page view. Resolve its current item after menu dismissal.
  func barItem(in host: SessionView) -> UIBarButtonItem? {
    guard let window = host.window, host.snapshot?.node(mount.node)?.generation == mount.generation
    else { return nil }
    return host.sharingBarItem(mount.node, in: window)?.1
  }
  func view(in host: SessionView) -> UIView? {
    guard host.snapshot?.node(mount.node)?.generation == mount.generation else { return nil }
    guard let view = host.views[mount.node], view.window != nil else { return nil }
    return view
  }
  func dismissing(_: UIView) {}
  func restore(_ dialogs: DialogHost, superseded: Bool = false) {
    dialogs.returnFocus(dialogs.host.flatMap(barItem) ?? dialogs.host.flatMap(view))
  }
}

@MainActor private func sheetOpener(_: some UIView, _ target: ExactSceneTarget) -> SheetOpener {
  SheetOpener(target)
}

@MainActor private func dialogController(_: some Any) -> DialogHost.ContentController {
  DialogHost.ContentController()
}

@MainActor private func updatePopover(
  _: some UIViewController, _: ExactSceneDialog, in _: DialogHost
) {}
@MainActor private func stopFollowingAnchor(_: some UIViewController) {}
@MainActor private func paintFitSheet(_: some UIView, _: UInt32) {}
@MainActor private func placePopover(
  _ popover: UIPopoverPresentationController, _: some UIView, _: UIView
) {
  popover.permittedArrowDirections = .any
}
@MainActor @inline(__always) private func popoverAnchor(
  _: DialogHost, _: some UIViewController, _: SheetOpener?, _: UIView
) -> UIView? { nil }
@MainActor @inline(__always) private func attachNamedBox(
  _: some UIPopoverPresentationController, in _: UIView
) -> Bool { false }

@MainActor @inline(__always) private func rectOpener(_ target: ExactSceneTarget, _: some Any)
  -> SheetOpener
{ SheetOpener(target) }
@MainActor @inline(__always) private func hasSourceRect(_: some UIViewController) -> Bool { false }
@MainActor @inline(__always) private func pointAtRect(
  _: UIViewController?, _: SheetOpener?, in _: some UIView
) -> Bool { true }
@MainActor @inline(__always) private func attachSourceRect(
  _: some UIPopoverPresentationController, _: UIView, _: UIView
) -> Bool { false }

@MainActor private func interruptPointer(_: some AnyObject) {}

@MainActor @inline(__always) private func retiresAnchor(_: some Any) -> Bool { false }

private func listDialogChanged(_: some UIView) {}
private func refreshComboboxes(_: some UIView) {}

@MainActor private func sheetComesHook(_: some UIView) {}
