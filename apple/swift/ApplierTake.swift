import UIKit

private func fixedTextRoot(_: some UIView) -> Bool { false }
private func holdTap(_: some UIView, _: UIControl) -> ((Int) -> Void)? { nil }
private func tapPosition(_: some UIView) -> Int { 0 }
private func tapPosted(_: some UIView) {}
private func tapRan(_: some UIView) -> Bool { false }
private func tapFrame(_: some UIView, _: UnsafeMutableRawPointer) -> Int { 0 }
private func tapApplied(_: some UIView, _: Int) {}
private func finishSelectPicks(_: some UIView) {}
@inline(__always) private func settleLeavingField(_: some UIView, through: UInt64, next: Bool) {}
private struct NoControlRecovery {
  @inline(__always) func restore(_: SessionView) -> Bool { false }
}
private func holdControlFocus(_: some UIView, _: Revision) -> NoControlRecovery {
  NoControlRecovery()
}
private func offerDefaultFocus(_: some UIView) {}
@inline(__always) private func settleFocusLoss(_: some UIView) {}
private func watchAccessFocus(_: some UIView) {}
private func refreshPageTurn(_: some UIView) {}
private func pagePressCompletion(_: some UIView, _: ExactSceneTarget) -> ((Bool) -> Void)? { nil }
private func settlePageTurn(_: some UIView, _: Bool) {}
private func settleControlKeys(_: some UIView, _: Bool) {}
private func refreshListActions(_: some UIView, _: Revision?) {}
private func settleListAction(_: some UIView, _: Bool) {}
private func refreshAccessActions(_: some UIView, _: Revision) {}
private func refreshAccessDetails(_: some UIView, _: Revision) {}
private func refreshComboboxes(_: some UIView, _: Revision) {}
private func refreshSpokenText(_: some UIView, _: Revision?) {}
private func deferForSheetLayout(_: some UIView) -> Bool { false }
private func settlingRotor(_: some UIView) -> Bool { false }
private func flushOwnerLayout(_: some UIView, _: Revision) -> Bool { false }
private func refreshUnpublishedPadding(_: some UIView) {}

#if RESIDENT
  final class OpenPresentation {
    enum End {
      case presented
      case refused(String)
    }
    private(set) var end: End?
    var attempts = 0
    func finish(_ result: End) {
      if end == nil { end = result }
    }
  }
#endif

extension SessionView {
  @inline(__always)
  func rearmWakeIfClock() {
    #if CLOCK
      wake.rearm(self)
    #endif
  }
  private func clearFailure() {
    if let error = publication.failure {
      publication.failure = nil
      // A repair can replace the rows without resolving another refusal.
      guard failure?.text == error else { return }
    }
    failure = nil
  }
  private func drainImmediateCommands() {
    drainLinkedCommands(self)
    syncDeparture(self)
  }
  @discardableResult
  private func applyFieldCommands<T>(_ session: T, _ ack: ExactSceneAcknowledgement?) -> Bool {
    false
  }
  @inline(__always) private func finishFieldCommands<T>(
    _ session: T, _ ack: ExactSceneAcknowledgement, pending: ArraySlice<(UInt32, UInt32)>?,
    blur: inout UInt32?
  ) -> Bool { false }
  @inline(__always) private func applyFocusCommand<T>(_ kind: UInt32, _ argument: T) {}
  private func applyAutofocus<T>(_ ids: T, owner: UnsafeMutableRawPointer) {}
  func fieldCompletionAcknowledged<T>(_ accepted: T) {}
  func fieldCompletionDidRun<T>(_ session: T, reported: Bool? = nil) {}
  func fieldCompletionInputsDrained<T>(_ remaining: T) {}

  #if RESIDENT
    func takeOpening(_ attempt: OpenPresentation) {
      guard acknowledgement == nil, !publication.unapplied, nextOpenFrame == nil else {
        return attempt.finish(.refused("present the previous frame before opening a URL"))
      }
      let earlierError = sessionError()
      if !earlierError.isEmpty { refuse(earlierError) }
      nextOpenFrame = attempt
      take()
    }
  #endif

  func take(resizingDialog: Bool = false) {
    // The acknowledgement of the revision being applied takes what changes meanwhile.
    guard !applyingRevision else { return drainImmediateCommands() }
    #if VIEWPORT && DEVELOPMENT
      operationWork["viewport-takes", default: 0] += 1
    #endif
    #if FIELD && DEVELOPMENT
      worked("publication-attempt", 0)
    #endif
    attachAcceptanceSuites()
    #if RESIDENT
      guard hostStarted else { return }
      // A closed session refuses the opening; a take held by an acknowledgement keeps it.
      if acknowledgement == nil, session == nil {
        nextOpenFrame?.finish(.refused(sessionError()))
        nextOpenFrame = nil
      }
    #endif
    // Taking a reply before UIKit measures the sheet would hold the window width
    // until the presentation ends and we can acknowledge that revision.
    guard acknowledgement == nil, let session, !deferForSheetLayout(self) else {
      drainImmediateCommands()
      rearmWakeIfClock()
      return
    }
    beginHatchBorrow(self)
    defer { endHatchBorrow(self) }
    fieldCompletionDidRun(session)
    _ = pumpIbexCarrier(self)
    rearmWakeIfClock()
    #if CANVAS
      let taken = exact_canvas_take(session)
    #else
      let taken = exact_session_take(session)
    #endif
    #if FIELD
      let queuedEdits = fieldEditsQueued(session)
    #endif
    let error = taken == nil ? sessionError() : ""
    // A nested take can see no rows while the engine still owns a refused or applying frame.
    if taken == nil && publication.unapplied {
      if !error.isEmpty { NSLog("Exact blocked take: %@", error) }
      return drainImmediateCommands()
    }
    let tapped = tapFrame(self, session)
    defer { tapApplied(self, tapped) }
    if taken != nil { publication.unapplied = true }
    #if RESIDENT
      // An empty take leaves the opening for any synchronous successor.
      let opening = nextOpenFrame
      if taken != nil { nextOpenFrame = nil }
      opening?.attempts += 1
    #endif
    publication.sequence &+= 1
    let sequence = publication.sequence
    drainImmediateCommands()
    syncScreenRequests(self)
    saveWidgetValues(self)
    sendActivities(self)
    #if VIEWPORT
      let priorPlaced = placedViewport
      if error.isEmpty { placedViewport = viewport }
    #endif
    guard let raw = taken else {
      if error.isEmpty, sequence == publication.sequence { finishSelectPicks(self) }
      if sequence == publication.sequence { settleSheetReturn(self, error.isEmpty) }
      if sequence == publication.sequence { completeModuleCommands(self, error.isEmpty) }
      if sequence == publication.sequence { settleRestoration(self) }
      guard hatchSessionAlive(self, session) else { return }
      guard sequence == publication.sequence else { return }
      #if RESIDENT && CANVAS && IMAGES
        if opening != nil, error.isEmpty, exact_canvas_waiting_on_mount(session) {
          return exerciseDeferredCanvasOpen()
        }
      #endif
      if !error.isEmpty {
        publication.failure = error
        refuse(error)
      } else {
        if publication.failure != nil { clearFailure() }
        finishListRestHook(self)
        settleFoldDisplay(self)
        syncTestIdentifiers(session)
        guard hatchSessionAlive(self, session), sequence == publication.sequence else { return }
        // Equal padding can change which safe edge it pays for without moving a row.
        refreshUnpublishedPadding(self)
        drainWorldCommands()
        guard sequence == publication.sequence else { return }
        // An answer or a timer can open or close a window and change nothing on the screen.
        drainWindowIntents()
        guard hatchSessionAlive(self, session), sequence == publication.sequence else { return }
      }
      #if FIELD
        settleFields(queuedEdits)
        if error.isEmpty { fieldCompletionInputsDrained(postedRuns) }
      #endif
      if error.isEmpty { applyFieldCommands(session, nil) }
      if acknowledgement == nil { settleControlKeys(self, error.isEmpty) }
      #if RESIDENT
        if let opening, sequence == publication.sequence {
          nextOpenFrame = nil
          opening.finish(error.isEmpty ? .presented : .refused(error))
        }
      #endif
      return
    }
    let autofocus: [UInt32]
    #if CANVAS
      let canvasFrame = CanvasFrame(raw)
      var revision = Revision(canvasFrame)
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      defer { CATransaction.commit() }
    #else
      var revision = Revision(raw)
      // This opens the run loop's own transaction. Without it, the first nested transaction to
      // commit would show its part of the frame before the rest (LLP 1250.000 D2).
      CATransaction.setDisableActions(CATransaction.disableActions())
    #endif
    seedCanvasRevision(&revision)
    let recovery = holdControlFocus(self, revision)
    let intersections = pendingIntersections(self, revision)
    let applyStops = pendingSheetStops(self, revision)
    do {
      // The frame can refuse a part of itself, so only an earlier refusal ends here.
      clearFailure()
      try loadVectorsIfNeeded()
      #if CANVAS
        if canvasFrame.drawingOnly, let snapshot {
          guard exact_canvas_apply_drawing(session, snapshot.raw, revision.raw) else {
            throw NSError(domain: stringBytes { exact_snapshot_error(snapshot.raw, $0) }, code: 1)
          }
          publishShownInputs(snapshot, session)
          autofocus = []
        } else {
          autofocus = try withHatchApply(self) { try apply(revision) }
        }
        guard hatchSessionAlive(self, session) else { return }
        canvasFrame.present(self, revision: revision.header.revision)
        notifyCanvasPublished()
      #else
        autofocus = try withHatchApply(self) { try apply(revision) }
        guard hatchSessionAlive(self, session) else { return }
        #if CAPTURED_SHOWN && !ALERTS && !HREFS && !FIELD_KEYS && !HOVER
          if let raw = exact_session_shown_identity(session) {
            snapshot?.authority = ShownAuthority(raw)
          }
        #endif
      #endif
      #if FIELD
        settleFields(queuedEdits)
      #endif
      guard hatchSessionAlive(self, session) else { return }
    } catch {
      #if VIEWPORT
        placedViewport = priorPlaced
      #endif
      guard hatchSessionAlive(self, session) else { return }
      intersections.apply(self, false)
      notifyCanvasRefused(error)
      var ack = ExactSceneAcknowledgement(
        session: revision.header.session, revision: revision.header.revision,
        generation: revision.header.generation)
      #if DEVELOPMENT
        refusedChanges += 1
      #endif
      let whole = revision.header.whole != 0
      #if RESIDENT
        let isOpening = opening != nil
      #else
        let isOpening = false
      #endif
      #if CANVAS
        let finishCommands = !isOpening && !whole
      #else
        let finishCommands = !isOpening
      #endif
      if finishCommands {
        settleSheetReturn(self, false)
        settlePageTurn(self, false)
        settleControlKeys(self, false)
        completeModuleCommands(self, false)
        guard hatchSessionAlive(self, session) else { return }
      }
      #if CANVAS
        let accepted = settleCanvasPublication(session, &ack, refused: true)
      #else
        let accepted = exact_session_refuse(session, &ack)
      #endif
      publication.unapplied = !accepted
      let detail = accepted ? "" : sessionError()
      let message = String(describing: error) + (detail.isEmpty ? "" : "; " + detail)
      publication.failure = message
      settleLeavingField(self, through: sequence, next: false)
      let retry = accepted && !whole
      #if RESIDENT
        if let opening {
          if retry {
            nextOpenFrame = opening
            return take()
          }
          opening.finish(.refused(message))
        }
      #endif
      refuse(message)
      if retry {
        take()
      } else {
        settleRestoration(self)
      }
      return
    }
    // A separate capture for recovery grows the acknowledgement even when the app has no controls.
    let focus = (recovery: recovery, autofocus: autofocus)
    observeLaunchCommit(self, revision.header.revision)
    markDeliveryFirstPixel(self)
    syncTestIdentifiers(session)
    refreshAccessActions(self, revision)
    refreshListActions(self, revision)
    refreshPageTurn(self)
    refreshAccessDetails(self, revision)
    refreshSpokenText(self, revision)
    refreshComboboxes(self, revision)
    guard hatchSessionAlive(self, session) else { return }
    renewNearbyImagesHook(self)
    takeLaterRowsHook(self, revision)
    captureViewportFrame(revision.header.revision)
    // The acknowledgement is after this turn's layout and before another input turn.
    // Back waits for the outgoing bar items to disappear, even after didShow.
    let acknowledge = { [weak self] (observer: CFRunLoopObserver?, _: CFRunLoopActivity) in
      guard let self, let session = self.session, let snapshot = self.snapshot else {
        return CFRunLoopObserverInvalidate(observer)
      }
      beginHatchBorrow(self)
      defer { endHatchBorrow(self) }
      self.layoutIfNeeded()
      // That layout can settle this revision and take the next.
      guard self.acknowledgement === observer else { return }
      self.notifyLateScrollFrame()
      #if ALERTS
        if self.dialogues.moving { return }
      #endif
      #if NAVIGATION
        if self.barsMoving(ignoringPushes: true) { return }
        let takePushLayout = self.isPushing(self.pendingPushOwner)
        self.pendingPushOwner = nil
      #else
        let takePushLayout = false
      #endif
      CFRunLoopObserverInvalidate(observer)
      guard hatchObserverAlive(self, session, snapshot, observer) else { return }
      var fields = modalFields(self)
      let h = snapshot.header
      var ack = ExactSceneAcknowledgement(
        session: h.session, revision: h.revision, generation: h.generation)
      #if CANVAS
        let accepted = settleCanvasPublication(session, &ack, refused: false)
      #elseif DIALOG_COMMANDS
        let receipt = ack
        @MainActor func beforeModal(_ id: UInt32) -> Bool {
          fields.beforeModal(id, self, session, receipt) {
            self.session == session && hatchObserverAlive(self, session, snapshot, observer)
          }
        }
        #if RESIDENT
          let unselectedStart =
            self.dialogWitness != nil && !self.usesDialogCommands ? CACurrentMediaTime() : 0
          let accepted =
            self.usesDialogCommands
            ? self.dialogues.acknowledge(session, &ack, beforeModal: beforeModal)
            : exact_session_acknowledge(session, &ack)
          if accepted, !self.usesDialogCommands {
            if self.usesNativeDialogInvokers { self.dialogues.publishRetiredStack() }
            if let witness = self.dialogWitness {
              self.dialogues.readCommandWork(
                witness, ack.revision, calls: 0,
                micros: (CACurrentMediaTime() - unselectedStart) * 1_000_000)
            }
          }
        #else
          let accepted = self.dialogues.acknowledge(session, &ack, beforeModal: beforeModal)
        #endif
      #else
        let accepted = exact_session_acknowledge(session, &ack)
      #endif
      let error = accepted ? "" : self.sessionError()
      #if RESIDENT
        opening?.finish(accepted ? .presented : .refused(error))
      #endif
      if !accepted { self.refuse(error) }
      // Placement precedes the turn's reveals, which supersede it (LLP 1172.002.001).
      if accepted && !fields.placed { applyListPlacementsHook(self) }
      guard hatchObserverAlive(self, session, snapshot, observer) else { return }
      var blur: UInt32?
      if accepted, !self.finishFieldCommands(session, ack, pending: fields.pending, blur: &blur),
        !fields.placed
      {
        if focus.recovery.restore(self) {
          guard hatchObserverAlive(self, session, snapshot, observer) else { return }
        }
        self.applyAutofocus(focus.autofocus, owner: session)
      }
      guard hatchObserverAlive(self, session, snapshot, observer) else { return }
      intersections.apply(self, accepted)
      if blur != nil, self.session != session || self.acknowledgement !== observer { return }
      self.acknowledgement = nil
      setViewportAck(self, nil)
      settleSheetReturn(self, accepted)
      settlePageTurn(self, accepted)
      settleListAction(self, accepted)
      if accepted {
        // UIKit can ask for the resized page inside animateChanges. Its measured
        // layout needs the previous revision's acknowledgement to be clear.
        applyStops?(self)
        settleBarSelection(self, true)
        self.drainWorldCommands()
        sampleScrollGeometry(self)
        _ = sampleViewGeometry(self)
      }
      completeModuleCommands(self, accepted)
      self.fieldCompletionAcknowledged(accepted)
      #if DIALOG_COMMANDS
        let held = self.heldDialogPresses
        self.heldDialogPresses = []
        held.forEach { $0(accepted) }
      #endif
      // Finish this frame's commands first. Resigning can take the keyboard layout synchronously.
      if let blur {
        guard self.session == session, self.snapshot?.header.revision == h.revision else { return }
        self.applyFocusCommand(3, blur)
        guard self.session == session else { return }
      }
      if accepted { self.notifyCanvasImageMountAcknowledged() }
      if accepted { offerDefaultFocus(self) }
      if accepted { watchAccessFocus(self) }
      let tookOwnerLayout = takePushLayout && accepted
      if tookOwnerLayout { self.take() }
      #if IMAGES
        let flushedButtonFaces =
          accepted && !tookOwnerLayout && self.acknowledgement == nil && self.flushButtonFaceSizes()
      #else
        let flushedButtonFaces = false
      #endif
      DispatchQueue.main.async { [weak self] in
        guard let self else { return }
        #if CANVAS && IMAGES
          if accepted { self.flushCanvasImageSizes() }
        #endif
        if !tookOwnerLayout && !flushedButtonFaces {
          self.take()
        } else if self.acknowledgement == nil {
          settleRestoration(self)
        }
        settleLeavingField(self, through: sequence, next: self.acknowledgement != nil)
        resumeImageLoadHost(self)
        reconcileRefreshHost(self, 0)
        #if DEVELOPMENT
          if self.presentationIsSettled { self.afterPresentation?() }
        #endif
      }
    }
    acknowledgement = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 1_500_000, acknowledge)
    CFRunLoopAddObserver(CFRunLoopGetMain(), acknowledgement, .commonModes)
    publication.unapplied = false
    setViewportAck(self, acknowledge)
    #if CLOCK && CAPTURED_CLOCK
      let observer = acknowledgement
      wake.applied { acknowledge(observer, .beforeWaiting) }
    #endif
    // UIKit can commit a push or deliver another drag position before the
    // run loop waits. Finish the measured layout while the scene is held.
    // A rotor can seek again before UIKit returns to the run loop.
    if flushOwnerLayout(self, revision) || resizingDialog || settlingRotor(self) {
      acknowledge(acknowledgement, .beforeWaiting)
    }
  }

  @inline(__always) private func scanText<T>(_: T) -> Bool { false }
  private func pointerPress<T>(_ target: T, value: String) -> Bool { false }
  // A plan with selection actions links the concrete overload.
  @inline(__always) private func addPressRange<T>(_: T, to value: inout String) {}

  func controlPress(_ control: UIControl, value: String) {
    if fixedTextRoot(self) { return }
    guard let snapshot = snapshot,
      views[UInt32(clamping: control.tag)] === control,
      let n = snapshot.node(UInt32(control.tag)), !snapshot.inert(n.node),
      n.flags & SceneFlag.disabled == 0
    else { return }
    #if DIALOG_COMMANDS
      #if RESIDENT
        let waitsForDialogCommands = usesDialogCommands
      #else
        let waitsForDialogCommands = true
      #endif
      if waitsForDialogCommands && acknowledgement != nil {
        guard heldDialogPresses.count < 64 else {
          return refuse("finish presenting the dialog before pressing again")
        }
        let target = pressTarget(n.node, n.generation, in: snapshot)
        #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
          guard let shown = snapshot.shown(target) else { return }
          let captured = shown.target
        #else
          let shown: CapturedPress? = nil
          let captured = target
        #endif
        let finish = holdTap(self, control)
        return heldDialogPresses.append { [weak self, weak control] accepted in
          let before = self.map { tapPosition($0) } ?? 0
          defer { finish?(before) }
          guard accepted else { return }
          guard let self, let control, control.window != nil else { return }
          if let front = self.dialogues.owner(), front !== self.dialogues.hostController() {
            guard let view = front.viewIfLoaded, control.isDescendant(of: view) else { return }
          }
          let node = self.snapshot.flatMap { snapshot -> UInt32? in
            guard let node = snapshot.node(captured.node), node.generation == captured.generation,
              !snapshot.inert(node.node), node.flags & SceneFlag.disabled == 0
            else { return nil }
            return node.node
          }
          self.dispatchPress(node, target: captured, shown: shown, value: value)
        }
      }
    #endif
    let finish = holdTap(self, control)
    let before = tapPosition(self)
    dispatchPress(n.node, generation: n.generation, snapshot: snapshot, value: value)
    finish?(before)
  }

  private func pressTarget(_ node: UInt32, _ generation: UInt32, in snapshot: Snapshot)
    -> ExactSceneTarget
  {
    ExactSceneTarget(revision: snapshot.header.revision, node: node, generation: generation)
  }

  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot, value: String = "") {
    let target = pressTarget(node, generation, in: snapshot)
    dispatchPress(node, target: target, snapshot: snapshot, value: value)
  }

  private func dispatchPress(
    _ node: UInt32?, target: ExactSceneTarget, snapshot: Snapshot? = nil,
    shown: CapturedPress? = nil, value: String
  ) {
    settleFocusLoss(self)
    var value = value
    if let node {
      if scanText(node) || followHref(node) { return }
      addPressRange(node, to: &value)
      #if ALERTS
        if dialogues.activate(node, value: value) { return }
      #endif
    }
    #if DEVELOPMENT
      pressSink?(target)
      #if RESIDENT
        hostWitness.delivered()
      #endif
    #endif
    #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
      if let input = shown ?? snapshot?.shown(target), !pointerPress(input, value: value) {
        deliverPress(input)
      }
    #elseif !CAPTURED_SESSION
      guard let session = session else { return }
      if pointerPress(target, value: value) { return }
      var press = target
      guard exact_session_press(session, &press) else { return refuse(sessionError()) }
      runPosted(activation: true, completion: pagePressCompletion(self, target))
    #endif
  }

  #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
    typealias CapturedPress = ShownTarget

    func deliverPress(_ shown: ShownTarget) {
      guard let session else { return }
      var target = shown.target
      var queued = false
      if !exact_session_press(session, &target, shown.authority.raw, &queued) {
        refuse(sessionError())
      }
      if queued {
        runPosted(shown: true, activation: true, completion: pagePressCompletion(self, target))
      }
    }
  #else
    typealias CapturedPress = Never
  #endif

  func runPosted(
    shown: Bool = false, activation: Bool = false, immediately: Bool = false,
    completion: ((Bool) -> Void)? = nil
  ) {
    #if FIELD || (CAPTURED_SHOWN && CAPTURED_CLOCK)
      postedRuns += 1
    #endif
    let observeClose = listPostsClose()
    tapPosted(self)
    let refreshTurn = beginRefreshPostedTurnHook(self)
    let run = { @MainActor [weak self] in
      guard let self = self, let session = self.session else {
        completion?(false)
        return
      }
      let ready =
        self.acknowledgement == nil && !self.publication.unapplied && !self.applyingRevision
      // A timer can publish a revision that removes the target of the queued input.
      var publish = true
      #if CAPTURED_SHOWN && CAPTURED_CLOCK
        var delivered = false
        let accepted: Bool
        // A wake or layout report can drain earlier inputs before their callbacks run.
        if !exact_session_has_posted_run(session, self.postedRuns) {
          accepted = true
          publish = false
        } else if shown {
          accepted = exact_session_run_shown_with_delivery(session, &publish, &delivered)
        } else {
          accepted = exact_session_run(session)
          delivered = accepted
        }
      #elseif CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
        let accepted =
          shown ? exact_session_run_shown(session, &publish) : exact_session_run(session)
        let delivered = accepted && publish
      #else
        let accepted = exact_session_run(session)
        let delivered = accepted
      #endif
      let tapNeedsTake = tapRan(self)
      if !accepted { self.refuse(self.sessionError()) }
      if delivered && activation { activateNativeModules(self) }
      let ibexDelivered = pumpIbexCarrier(self)
      #if FIELD && DEVELOPMENT
        self.worked("input-turn", 0)
      #endif
      #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
        self.fieldCompletionDidRun(session, reported: delivered)
        var needsTake = publish || ibexDelivered || tapNeedsTake
        #if FIELD
          // A layout report can drain an edit without taking its revision.
          if !self.dirtyFields.isEmpty { needsTake = true }
        #endif
        if needsTake {
          self.take()
        } else {
          let sequence = self.publication.sequence
          let settled = ready && accepted && self.publication.failure == nil
          if ready { settleSheetReturn(self, settled) }
          self.drainImmediateCommands()
          if settled && sequence == self.publication.sequence { self.drainWorldCommands() }
        }
      #else
        self.take()
      #endif
      if delivered && observeClose { self.recordListCloseWake() }
      self.drainWindowIntents()
      reconcileRefreshHost(self, refreshTurn)
      completion?(
        ready && delivered && self.session == session && !self.publication.unapplied
          && self.publication.failure == nil)
      #if FIELD || (CAPTURED_SHOWN && CAPTURED_CLOCK)
        self.postedRuns -= 1
        self.fieldCompletionInputsDrained(self.postedRuns)
      #endif
      #if DEVELOPMENT
        if self.presentationIsSettled { self.afterPresentation?() }
      #endif
    }
    if immediately { return run() }
    DispatchQueue.main.async(execute: run)
  }
}

// Without `delivery.json` there is no first-pixel hook; `Links.swift`'s outranks this one.
private func markDeliveryFirstPixel(_: some UIView) {}
private func pumpIbexCarrier(_: some UIView) -> Bool { false }
private func drainLinkedCommands(_: some UIView) {}
@MainActor private func resumeImageLoadHost(_: some UIView) {}
@MainActor private func takeLaterRowsHook(_: some UIView, _: Revision) {}
@MainActor private func beginRefreshPostedTurnHook(_: some UIView) -> UInt64 { 0 }
@MainActor private func reconcileRefreshHost(_: some UIView, _: UInt64) {}
private struct NoIntersections {
  @inline(__always) func apply(_: SessionView, _: Bool) {}
}
@inline(__always) private func pendingIntersections(_: some UIView, _: Revision) -> NoIntersections
{
  NoIntersections()
}
private func sampleScrollGeometry(_: some UIView) {}
private func renewNearbyImagesHook(_: some UIView) {}
func applyListPlacementsHook(_: some UIView) {}
@MainActor private func finishListRestHook(_: some UIView) {}

private func completeModuleCommands(_: some UIView, _: Bool) {}

private func activateNativeModules(_: some UIView) {}

@MainActor private func syncScreenRequests(_: some UIView) {}
@MainActor private func saveWidgetValues(_: some UIView) {}
@MainActor private func sendActivities(_: some UIView) {}
private func sampleViewGeometry(_: some UIView) -> Bool { false }
@MainActor @inline(__always) func settleFoldDisplay<T: UIView>(_: T) {}
@inline(__always) private func beginHatchBorrow<T: UIView>(_: T) {}
@inline(__always) private func endHatchBorrow<T: UIView>(_: T) {}
@inline(__always) private func withHatchApply<T: UIView, R>(
  _: T, _ body: () throws -> R
) rethrows -> R { try body() }
@inline(__always) private func hatchSessionAlive<T: UIView>(
  _: T, _: UnsafeMutableRawPointer
) -> Bool { true }
@inline(__always) private func hatchObserverAlive<T: UIView>(
  _: T, _: UnsafeMutableRawPointer, _: Snapshot, _: CFRunLoopObserver?
) -> Bool { true }

private func pendingSheetStops(_: some UIView, _: Revision) -> ((SessionView) -> Void)? { nil }

@MainActor private func settleRestoration(_: some UIView) {}
@MainActor private func settleSheetReturn(_: some UIView, _: Bool) {}

private struct NoModalFields {
  let placed = false
  @inline(__always) func beforeModal(
    _: UInt32, _: SessionView, _: UnsafeMutableRawPointer, _: ExactSceneAcknowledgement,
    _: () -> Bool
  ) -> Bool { true }
  var pending: ArraySlice<(UInt32, UInt32)>? { nil }
}

@inline(__always) private func modalFields(_: some UIView) -> NoModalFields { .init() }
