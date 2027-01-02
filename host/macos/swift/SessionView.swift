import AppKit
import Foundation

@inline(__always) private func previewFont(_: some NSView) -> Float? { nil }

@MainActor private func readyForClicks(_: some NSView) {}

@inline(__always) private func refreshSelectionColours<T>(_: T) {}

@inline(__always) func refreshNavigationInsets<T: NSView>(_: T, route: UInt32? = nil) {}

func macSchemeAppearance(_ scheme: UInt32) -> NSAppearance? {
  switch scheme {
  case 1: return NSAppearance(named: .aqua)
  case 2: return NSAppearance(named: .darkAqua)
  default: return nil
  }
}

func macFieldAllowsEditing(_ flags: UInt32) -> Bool {
  // A computed value with no reader is display-only (LLP 1172.011.000 D5).
  return flags & SceneFlag.fieldReadonly == 0
    && (macFieldHasReader(flags) || flags & SceneFlag.fieldEditable != 0
      || flags & SceneFlag.fieldComputed == 0)
}

func macFieldHasReader(_ flags: UInt32) -> Bool {
  flags & SceneFlag.fieldPolicy == 0
    || flags & (SceneFlag.fieldInput | SceneFlag.fieldChange) != 0
}

// The scene reads a field without a value as empty. Its text belongs to the editor, so writing
// that back would erase it. A constant or computed value is the page's.
func macFieldHasValue(_ flags: UInt32) -> Bool {
  flags & SceneFlag.fieldPolicy == 0
    || flags & (SceneFlag.fieldLiteral | SceneFlag.fieldComputed) != 0
}

/// One session owns the window's page and its single tracking area (LLP 1252 D3).
final class SessionView: SessionViewBase {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  lazy var buttonBezels = MacButtonBezels()
  var views: [UInt32: NSView] = [:]
  var retiredViews = MacRetiredViews()
  var idleTrim: Timer?
  var updateFonts = MacUpdateFonts()
  var batchRecycleAllowed: Bool?
  let assistance = MacAssistance()
  var testIdSlots: [UInt32: UInt32] = [:]
  var testIds: [UInt32: String] = [:]
  var identifierCursor: OpaquePointer?
  var keyViewLoopDirty = true
  var nativeKeyViews = MacNativeKeyViews()
  var keyGroups = MacKeyGroups()
  weak var firstContentStop: NSView?
  weak var lastContentStop: NSView?
  var fieldFocus: (node: UInt32, generation: UInt32, ending: Bool)?
  let interest = MacInterest()
  let blockHover = MacBlockHover()
  var liveRegions = MacLiveRegions()
  var defaultFocus = MacDefaultFocus()
  var accessActions = MacAccessActions()
  var comboboxes = MacComboboxes()
  var accessDetails = MacAccessDetails()
  var spokenText = MacSpokenText()
  var press = MacPress()
  var hoverPath = MacHoverPath()
  var currentCursor: NSCursor = .arrow
  let restingCursor = MacRestingCursor()
  let pointerInput = AppPointerInput()
  var scrollReportsStorage, fieldStorage, transportStorage, callsStorage: AnyObject?
  private(set) var retired = false
  var wakeStorage, imageLoaderStorage, vectorStoreStorage, fontRegistryStorage: AnyObject?
  var originStartupStorage, toolbarHostStorage, controlServerStorage: AnyObject?
  var menuHostStorage, dialogHostStorage, dragDropHostStorage: AnyObject?
  var workspaceStorage, boxShadowHostStorage: AnyObject?
  var glassBackdrops = MacGlassBackdrops()
  var fieldMaterials = MacFieldMaterials()
  let fileDrops = MacFileDrops()
  let importedFiles = MacImportedFiles()
  let routeRoots = AppRouteRoots()
  var routeOwners = AppRouteOwners()
  let routeDividers = AppRouteDividers()
  let paneChoice = AppPaneChoice()
  let sidebarLists = MacSidebarLists()
  let scrollGeometry = MacScrollGeometry()
  var deferredWrites = MacDeferredWrites()
  var swipePresentation = MacSwipe.Presentation()
  let routeSheets = AppRouteSheets()
  var selectPicks = MacSelectPicks()
  var windowUpdates = AppWindowUpdates()
  var pendingCompletions = MacPendingCompletions()
  var fieldReturn = MacFieldReturn()
  let protocolOpens = AppProtocolOpens()
  var openingKeys = AppOpeningKeys()
  var shortcutInput = AppShortcutInput()
  let heldKeys = MacHeldKeys()
  let readerPreparation = AppReaderPreparation()
  var externalLinks = AppExternalLinks()
  var installedColourScopes: Set<UInt32> = []
  var hiddenByScene: Set<UInt32> = []
  var textMounts = MacTextMounts()
  var pendingContextMenu: (request: UInt64, retry: (() -> Void)?)?
  var lastContextMenuItems: [MacMenuRow] = []
  let appHandle: UnsafeMutableRawPointer?
  let sessionId: UInt64
  let isPrimaryWindow, rootedWindow: Bool
  var keyListeners = MacKeyListeners()
  var editorData = MacEditorData()
  /// The last key that nothing on the page took.
  weak var passedKey: NSEvent?
  var editorIdle = AppEditorIdle()
  var isWindowKey = false {
    didSet {
      if !isWindowKey {
        pendingContextMenu = nil
        editorIdle = AppEditorIdle()
        interest.update(self, nil, keyboard: true)
        openingKeys.cancel()
        cancelQueuedKeys()
        if pointerRoot === self {
          pointerInput.end(self)
          // A popover that takes the keyboard on a click keeps the pointer it holds.
          if appPointedPopover(self) == nil { leavePointer() }
        }
      }
      if isWindowKey && !oldValue { prepareMacShortcutEditor(self) }
      if oldValue != isWindowKey {
        sidebarLists.windowFocusChanged(self)
        refreshSelectionColours(self)
        publishWindowPage(self)
      }
      defaultFocus.offer(self)
    }
  }

  // Runtime work-law counters (`W10`).
  var keyLoopRebuildCount = 0, createdViewCount = 0, recycledViewCount = 0
  var lastApplyPlacementCount = 0, lastApplyReorderParentCount = 0
  var firstFrameTime: Double?
  private var localEventMonitor: Any?
  private var rootTrackingArea: NSTrackingArea?
  let windowPage = MacWindowPage()
  var pageZoom = MacPageZoom()
  var videoSeek = MacVideoSeek()
  var frameCommands = MacFrameCommands()
  private(set) var viewport = AppViewport()
  private enum ViewportLayout { case ready, applying, pending }
  private var viewportLayout = ViewportLayout.ready
  let planData: Data
  let startURL: String

  init(
    planData: Data, startURL: String, frame: NSRect,
    appHandle: UnsafeMutableRawPointer? = nil, sessionId: UInt64 = 1,
    isPrimary: Bool = true, rooted: Bool = false
  ) {
    self.planData = planData
    self.startURL = startURL
    self.appHandle = appHandle
    self.sessionId = sessionId
    self.isPrimaryWindow = isPrimary
    self.rootedWindow = rooted
    super.init(frame: frame)
    observePlatformPaint(self)
    wantsLayer = true
    layerContentsRedrawPolicy = .onSetNeedsDisplay
    initMacOptionalHosts(self)
    rootTrackingArea = trackPointer(in: self, activity: .activeInKeyWindow)
    installInputMonitor()
  }

  required init?(coder: NSCoder) { preconditionFailure("create SessionView programmatically") }
  deinit { teardownForTermination() }

  private func retirePointerAndSheets() {
    retireMacUnload(self)
    windowPage.stop()
    stopMacURLQueries(self)
    viewport.stop()
    retireAppPresentations(self)
    retireMacShares(self)
    closeFilePreview(self)
    interest.dismiss(self)
    if let area = rootTrackingArea {
      pointerRoot.removeTrackingArea(area)
      rootTrackingArea = nil
    }
    selectPicks = MacSelectPicks()
    routeSheets.retire()
  }

  // A close intent can arrive inside take(). Finish that borrow before freeing the engine.
  func retireWindow() {
    guard !retired else { return }
    retired = true
    stopMacUpdates(self)
    closeMacWakelock(self)
    closeSounds(self)
    closeEventStreams(self)
    retirePointerAndSheets()
    retireMacStatusItems(self)
    // An embedded provider may be in a nested take. Close it in the queued teardown.
    retireMacCalls(self)
    let app = NSApp.delegate as? ExactMacAppDelegate
    let id = ObjectIdentifier(self)
    app?.retiringSessions[id] = self
    DispatchQueue.main.async { [self] in
      if let app, app.retiringSessions.removeValue(forKey: id) == nil { return }
      teardownForTermination()
    }
  }

  func teardownForTermination() {
    retired = true
    sidebarLists.clear()
    fileDrops.close()
    importedFiles.close()
    closeMacWakelock(self)
    closeSounds(self)
    closeEventStreams(self)
    retirePointerAndSheets()
    openingKeys.stop()
    shortcutInput.cancel()
    pointerInput.cancel()
    retireMacStatusItems(self)
    scrollReports.cancel()
    closeMacScrollTimelines(self)
    fieldStorage = nil
    boxShadowHostStorage = nil
    idleTrim?.invalidate()
    idleTrim = nil
    retiredViews = MacRetiredViews()
    closeMacGlassUnions(self)
    glassBackdrops = MacGlassBackdrops()
    fieldMaterials = MacFieldMaterials()
    closeMacUniform(self)
    closeClipboardWriter(self)
    cancelAppClock(self)
    closeMacServices(self)
    callsStorage = nil
    closeAppTransport(self)
    stopMacControlServer(self)
    if let mon = localEventMonitor { NSEvent.removeMonitor(mon) }
    localEventMonitor = nil
    freeTestIdentifierCursor(identifierCursor)
    identifierCursor = nil
    if session != nil {
      closeMacAudio(self)
      closeMacVideos(self)
      closeMacReaders(self)
    }
    // The primary view takes the launch modules before the session opens.
    disposeAllNativeViews()
    if let s = session {
      MacImageResults.detach(from: self)
      closeMacWorldViews(self)
      exact_session_free(s)
      session = nil
    }
  }

  private func installInputMonitor() {
    localEventMonitor = NSEvent.addLocalMonitorForEvents(
      matching: macInputEvents
    ) { [weak self] event in
      guard let self else { return event }
      return monitorInput(event)
    }
  }

  /// Returns the event for AppKit to dispatch, or nil if the page has taken it.
  func monitorInput(_ event: NSEvent) -> NSEvent? {
    if monitorMacScrollDrag(self, event) { return event }
    if event.type == .keyUp {
      heldKeys.release(event, self)
      return event
    }
    if event.type == .flagsChanged {
      hearModifier(event)
      return event
    }
    pendingContextMenu = nil
    macPointerLook(self, event)
    if event.type == .leftMouseDown || event.type == .rightMouseDown {
      mountMacTexts(self, under: event)
    }
    if event.type == .leftMouseDown { cueMacPress(self, event) }
    if event.window === window { editorIdle.activity() }
    // Dispatch the pending blur before a keystroke can reach the next responder.
    flushPendingFocusOut()
    prepareMacNativeTab(self, event)
    guard let owner = event.window, owner !== window, macHearsKeys(self, owner) else {
      return event
    }
    // The menu bar would hear a chord before the window of a sheet does.
    if event.type == .keyDown && macEditorFind(self, event) { return nil }
    if dispatchAppChord(self, event) { return nil }
    // Only AppKit-supplied windows lack our sendEvent override.
    if owner !== routeSheets.front, owner === macInputWindow(self),
      shortcutInput.hold(event, self) || routeAppEditorKey(self, owner, event)
    {
      return nil
    }
    return event
  }

  override var isFlipped: Bool { true }
  override var acceptsFirstResponder: Bool { !macRetainsPress(self) }

  /// AppKit propagates the window's appearance on the next display pass.
  var isDarkAppearance: Bool {
    macAppearanceIsDark(window?.appearance ?? appearance ?? effectiveAppearance)
  }

  override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
    draggingUpdated(sender)
  }
  override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
    localLinkDrop(sender, commit: false) ?? validateAppDrag(self, sender)
  }
  override func draggingExited(_ sender: NSDraggingInfo?) {
    exitLocalDrag(sender)
    super.draggingExited(sender)
  }
  override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
    if let operation = localLinkDrop(sender, commit: true) { return !operation.isEmpty }
    return performAppDrop(self, sender)
  }

  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    editorIdle.activity()
    flushPendingFocusOut()
    if macEditorFind(self, event) || dispatchAppMenuKeyEquivalent(self, event) { return true }
    // Standard macOS Back shortcut `⌘[` when router is active.
    if macosHasRouter,
      event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
      event.charactersIgnoringModifiers == "[", appMenuAllowsBack(self)
    {
      if performNavigationBack() { return true }
    }
    return super.performKeyEquivalent(with: event)
  }

  @discardableResult
  func trackPointer(
    in root: NSView, activity: NSTrackingArea.Options,
    events: NSTrackingArea.Options = [.mouseMoved, .mouseEnteredAndExited, .cursorUpdate],
    for owner: NSResponder? = nil
  ) -> NSTrackingArea {
    let area = NSTrackingArea(
      rect: .zero, options: [events, activity, .inVisibleRect], owner: owner ?? self)
    root.addTrackingArea(area)
    return area
  }

  var pointerRoot: NSView { interest.sheet ?? routeSheets.front?.contentView ?? self }

  func activePointerRoot(in window: NSWindow?) -> NSView? {
    guard let window, !retired, !routeSheets.transitioning,
      macInputWindow(self) === window
    else { return nil }
    let root = pointerRoot
    return root.window === window ? root : nil
  }

  func movePointerTracking(from previous: NSView) {
    let root = pointerRoot
    guard root !== previous else { return }
    pointerInput.cancel()
    leavePointer()
    guard let area = rootTrackingArea else { return }
    previous.removeTrackingArea(area)
    root.addTrackingArea(area)
  }

  func bootIfNeeded() {
    guard !retired, session == nil else { return }
    if let error = macProbeSettingsError(self) { return presentRefusal(error) }
    if macosUsesOrigin {
      if originStartupStorage == nil { startAppOriginSession(self) }
      return
    }
    let w = Float(max(1, bounds.width))
    let h = Float(max(1, bounds.height))
    let font = previewFont(self) ?? Float(NSFont.systemFontSize)
    let raw: UnsafeMutableRawPointer? =
      if let appHandle {
        createAppSessionInApp(
          self, appHandle, sessionId, isPrimaryWindow, rootedWindow, w, h, font, startURL)
      } else {
        withDecodedPlanBytes(planData) { buf in
          createAppSession(buf.baseAddress, buf.count, sessionId, w, h, font, false)
        }
      }
    guard let raw else { return presentRefusal("exact_session_create returned null") }
    mountSession(raw, origin: false)
  }

  func finishBoot(_ raw: UnsafeMutableRawPointer) {
    // Opening can arm mount timers. Anchor them to the live host clock.
    installAppClock(self, raw)
    attachAppTransport(self, raw)
    if appHandle == nil || !macWindowOpensAtCreation {
      guard openAppSession(self, raw, startURL) else { return presentRefusal(sessionError()) }
    } else {
      _ = exact_session_run(raw)
    }
    restoreMacValues(self, raw)
    sessionOpened(startControl: isPrimaryWindow)
  }

  func mountPreparedOriginSession(_ raw: UnsafeMutableRawPointer) {
    mountSession(raw, origin: true)
  }

  private func mountSession(_ raw: UnsafeMutableRawPointer, origin: Bool) {
    session = raw
    attachNativeDestination(self, raw)
    attachRangeReader(self, raw)
    if !origin { updateWindowTextScale() }
    enableAppListPlacement(self, raw)
    guard startMacCalls(self, planData) else { return }
    prepareMacDevelopment(self, raw)
    if !origin && !installAppInputs(raw) { return presentRefusal(sessionError()) }
    viewport.start(self, raw)
    if viewport.opening { resizeViewport(raw) } else { finishBoot(raw) }
  }

  private func sessionOpened(startControl: Bool) {
    observeMacUpdates(self)
    paneChoice.restore(self)
    publishWindowPage(self)
    if startControl { startMacControlServerIfRequested(self) }
    take()
    readyForClicks(self)
  }

  override func layout() {
    super.layout()
    guard let session else { return bootIfNeeded() }
    resizeViewport(session)
    showMacUniform(self)
  }

  private func resizeViewport(_ session: UnsafeMutableRawPointer) {
    // Installing a toolbar can lay out the content view inside apply().
    // A direct session cannot take the new frame until this one is acknowledged.
    guard viewportLayout == .ready else {
      viewportLayout = .pending
      return
    }
    refreshNativeDestination(self)
    let result = viewport.resize(self, session)
    if result < 0 { presentRefusal(sessionError()) }
    if result > 0 { take() }
  }

  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    refreshAllAppearances()
    if measuresNativeViews { needsLayout = true }
    showMacUniform(self)
  }

  private(set) var textScale: CGFloat = 1
  let sharing = MacShare()
  let fades = MacFades()
  var layoutViewport = MacLayoutViewport()
  var placementScale: CGFloat = 1

  func updateWindowTextScale() {
    guard let window, let macSetTextScale else { return }
    let scale = window.backingScaleFactor * pageZoom.factor
    guard let session, !retired, scale.isFinite, scale > 0, scale != textScale else { return }
    switch macSetTextScale(session, Float(scale)) {
    case 1:
      textScale = scale
      if snapshot != nil { take() }
    case -1:
      DispatchQueue.main.async { [weak self] in self?.updateWindowTextScale() }
    default:
      presentRefusal(sessionError())
    }
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    updateWindowTextScale()
  }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    windowPage.observe(self)
    syncMacWakelock(self)
    updateWindowTextScale()
    if session != nil { rearmAppClock(self) }
  }

  func sessionError() -> String {
    guard let session else { return "" }
    return stringBytes { exact_session_error(session, $0) }
  }

  func take() {
    guard !retired, let session, !routeSheets.deferTake() else { return }
    guard !waitingForRecords(self, session) else { return }
    guard windowUpdates.drain(self, session) else { return }
    pumpMacCalls(self)
    defer {
      syncMacDeparture(self)
      syncMacWakelock(self)
      protocolOpens.finish(self)
      if macCoreOffMain {
        if !retired, self.session == session {
          pendingCompletions.retry(self)
          routeOwners.retry(self)
          retryNativeSlotOffers(self)
          routeDividers.retry()
          paneChoice.retry(self)
          routeSheets.retry(self)
          scrollGeometry.retry(self)
        }
        pumpAppTransport(self)
        openingKeys.resume(self)
      }
    }
    // A repeating timer needs its next wake even when this tick produced no scene.
    rearmAppClock(self)
    // Host commands wait for acknowledgement only when their turn has a new scene.
    // A window intent can retire this session before either path (LLP 1258.001 D2/D3).
    drainMacWorldCommands(self)
    drainAppWindowIntents(self)
    guard !retired else { return }
    // A turn can change a desktop widget without changing the window.
    saveWidgetValues(session)
    guard let raw = protocolOpens.take(session) else {
      drainAppHostCommands(self, session)
      if macosChecksForUpdates { drainDeliveryChecks(self) }
      drainClipboardWrites(self)
      drainSounds(self)
      drainEventStreams(self)
      drainHapticCommands(self)
      let err = sessionError()
      completeMacModuleCommands(self, err.isEmpty)
      if err.isEmpty {
        finishSelectPicks()
        if macCoreOffMain && !retired { flushAppScrollReports(self) }
        refreshNavigationInsets(self)
        reconcileMacServices(self, session)
      } else {
        presentRefusal(err)
      }
      return
    }
    // A timer may publish even when the following input refuses. Acknowledging clears the error.
    if macTimedInputs {
      let error = sessionError()
      if !error.isEmpty { presentRefusal(error) }
    }
    // Capture calls published between the first pump and this mailbox drain
    // while the previous scene still owns its views.
    captureMacViewCommands(self)
    let revision = Revision(raw)
    var ack = ExactSceneAcknowledgement(
      session: revision.header.session,
      revision: revision.header.revision,
      generation: revision.header.generation)
    do {
      // Caption measurements and hover can take another scene synchronously
      // after acknowledgement. Only the outer call owns the pending layout.
      let outermost = viewportLayout == .ready
      if outermost { viewportLayout = .applying }
      defer {
        if outermost {
          let pending = viewportLayout == .pending
          viewportLayout = .ready
          if pending && !retired { needsLayout = true }
        }
      }
      MacImageResults.begin(self)
      // Commit the selected row and its immediate scroll in the same frame.
      do {
        joinRunLoopTransaction()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        try apply(revision)
        let accepted = acknowledgeAppRevision(self, session, &ack)
        if accepted {
          invalidateMacValues(self)
          finishSelectPicks()
        }
        geometryObservers.applied(self, revision, accepted)
        MacImageResults.finish(self, accepted)
        completeMacModuleCommands(self, accepted)
        settleMacAccessory(self)
        viewport.applied(self, session, revision)
        let fit = routeSheets.settle(self, beforeCommit: outermost && accepted)
        fieldReturn.applied()
        pointerInput.revalidate(self)
        if accepted {
          liveRegions.applied(self, revision)
          accessActions.applied(self, revision)
          comboboxes.applied(self, revision)
          accessDetails.applied(self, revision)
          spokenText.applied(self, revision)
          defaultFocus.offer(self)
          scrollGeometry.schedule(self)
          drainAppHostCommands(self, session, ack)
          reconcileMacServices(self, session)
          pendingContextMenu?.retry?()
          // Apply the first measured split in this transaction. Nested takes cannot repeat it.
          if routeDividers.restore() || fit { take() }
        }
      }
      if macosChecksForUpdates { drainDeliveryChecks(self) }
      drainClipboardWrites(self)
      drainSounds(self)
      drainEventStreams(self)
      drainHapticCommands(self)
      drainAppWindowIntents(self)
      guard !retired else { return }
      rearmAppClock(self)
      // A measured list can publish a larger window once this revision is acknowledged.
      flushMacButtonSizes(self)
      flushAppScrollReports(self)
      // Hover can reenter take() once the revision is acknowledged.
      refreshPointerTarget()
      if firstFrameTime == nil {
        macDeliveryFirstFrame()
        firstFrameTime = CFAbsoluteTimeGetCurrent() + kCFAbsoluteTimeIntervalSince1970
        openingKeys.ready(self)
        prepareMacShortcutEditor(self)
        readerPreparation.start()
        // Let take() unwind before delivering any probe events.
        let delay = max(0, probeArgument("--exact-probe-wait-ms").flatMap(Int.init) ?? 0)
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(delay)) { [weak self] in
          self?.emitProbeIfRequested()
        }
      }
      // The window shows the updates of one turn together.
      if outermost { traceMacCommit(self) }
    } catch {
      geometryObservers.applied(self, revision, false)
      MacImageResults.finish(self, false)
      completeMacModuleCommands(self, false)
      // Other factories in this revision may already have queued events.
      for view in views.values { retireMacNativeView(view) }
      let refused = exact_session_refuse(session, &ack)
      if revision.header.whole == 0 && refused {
        take()
        return
      }
      presentRefusal(String(describing: error))
    }
  }

  func applyWindowScheme(_ scheme: UInt32) {
    let next = macSchemeAppearance(scheme) ?? macLaunchAppearance
    window?.appearance = next
    appearance = next
    refreshAllAppearances()
    applyEmbeddedScheme(self, scheme)
  }

  /// Apply host commands in action order after their scene is accepted (LLP 1258.001 D3).
  func applyMacHostCommands(_ commands: [(UInt32, UInt32)]) {
    if restartWindow(self, commands) { return }
    var reveal = MacReveal()
    var url = MacURLCommand()
    var export = MacExportCommand()
    var field = MacFieldCommand()
    var replacement = MacTextReplacement(self, commands.compactMap { $0.0 == 61 ? $0.1 : nil })
    var picker = MacPickerCommand()
    var fade = MacWindowFade()
    var ranges = MacRangeCommits()
    for (kind, arg) in commands {
      if fade.consume(self, kind, arg) { continue }
      let saving = export.consume(self, kind, arg)
      let selection = field.consume(self, kind, arg, replacement)
      if replacement.consume(self, kind, arg) || selection || ranges.consume(self, kind, arg) {
        continue
      }
      if !picker.consume(self, kind, arg) && !url.consume(self, kind, arg) && !saving {
        applyMacHostCommand(kind, arg, &reveal)
      }
    }
  }

  func applyMacHostCommand(_ kind: UInt32, _ arg: UInt32, _ reveal: inout MacReveal) {
    guard !retired else { return }
    switch kind {
    case 1:
      let scheme = UInt8(truncatingIfNeeded: arg)
      if let appDel = NSApp.delegate as? ExactMacAppDelegate,
        applyAppSchemeToRegistry(appDel, scheme)
      {
        break
      }
      applyWindowScheme(UInt32(scheme))
    case 10...15, 53, 83, 105, 110, 111, 132, 133: sharing.apply(self, kind, arg)
    case 112, 113: motionCommand(self, kind, arg)
    case 122...129: canvasCommand(self, kind, arg)
    case 106: flashIndicators(self, arg)
    case 16...52, 54...56, 100...101, Float.leastNormalMagnitude.bitPattern...:
      reveal.apply(self, arg, kind)
    case 2, 60:
      if routeSheets.holdFocus(self, arg, kind: kind) { return }
      if kind == 60 {
        selectMacFieldText(self, arg)
      } else {
        focusMacNodeById(arg, notifyEngine: true)
      }
    case 136: focusMacChoice(self, arg)
    case 66: clearMacDocumentSelection(self)
    case 80...85: videoSeek.apply(self, kind, arg)
    case 103 where macOpenEditorFind(self, arg): return
    case 86...89, 103: frameCommands.apply(self, kind, arg)
    case 3: blurMacNode(activeFocusedMacNodeId())
    default:
      if !applyFilePreview(self, kind, arg) { applyMacWindowCommand(self, kind, arg) }
    }
  }

  func activeFocusedMacNodeId() -> UInt32? {
    var cur = macInputWindow(self)?.firstResponder as? NSView
    while let v = cur {
      if let fid = macFieldNodeId(v) { return fid }
      if let cid = macFormControlNodeId(v) { return cid }
      if let tab = macTabFocusNode(v) { return tab }
      if let box = v as? SceneBoxView { return box.nodeId }
      if macNativeKeyView(v) != nil { return views.first { $0.value === v }?.key }
      cur = v.superview
    }
    return nil
  }

  func acceptsMacEditor(_ node: ExactSceneNode, _ scene: Snapshot) -> Bool {
    guard node.flags & SceneFlag.disabled == 0 else { return false }
    if !scene.inert(node.node) { return true }
    return node.kind == SceneKind.field.rawValue && appSearchField(self, node.node) != nil
  }

  @discardableResult func focusMacNodeById(_ nodeId: UInt32, notifyEngine: Bool) -> Bool {
    if let focused = focusAppSearchField(self, nodeId, notifyEngine) { return focused }
    guard let snapshot, let node = snapshot.node(nodeId),
      acceptsMacEditor(node, snapshot), let v = mountedMacView(self, nodeId)
    else { return false }
    let responderView =
      macTabKeyView(v.superview) ?? macNativeKeyView(v) ?? macFocusTargetView(v)
    guard responderView.acceptsFirstResponder, !responderView.isHiddenOrHasHiddenAncestor,
      let owner = responderView.window, owner === macInputWindow(self)
    else { return false }
    if node.kind == SceneKind.field.rawValue, activeFocusedMacNodeId() == nodeId { return true }
    // AppKit can return true and focus the window after a refusal. A field can use its editor.
    guard owner.makeFirstResponder(responderView), let focused = owner.firstResponder as? NSView,
      focused.isDescendant(of: responderView)
    else { return false }
    if owner !== window && owner.initialFirstResponder == nil {
      owner.initialFirstResponder = responderView
    }
    if node.kind == SceneKind.field.rawValue { revealMacKeyView(self, expecting: v) }
    // AppKit sheets and popovers can use a window without our responder callback.
    if notifyEngine { deliverMacNodeFocus(nodeId, focused: true) }
    return true
  }

  // AppKit may substitute a field editor, refuse the target or nest a second
  // responder change. Observe the final owner, including a return to the window.
  func responderChanged(in owner: NSWindow) {
    guard macInputWindow(self) === owner else { return }
    let next = activeFocusedMacNodeId()
    // Toolbar search can install its editor directly, without calling the field's focus delegate.
    if macFocusPairs, let next, let search = appSearchField(self, next) {
      let left = flushPendingFocusOut(to: next)
      // The blur handler can move the search field back into the page.
      guard appSearchField(self, next) === search else { return }
      deliverMacNodeFocus(next, focused: true, other: left)
      return
    }
    // AppKit can focus the window on its way to the toolbar editor. Keep the visit until
    // the gain or the end of the turn, just as for a field that ends editing.
    if let previous = fieldFocus, previous.node != next,
      snapshot?.node(previous.node)?.kind != SceneKind.field.rawValue
    {
      if macFocusPairs {
        if next == nil { noteFieldBlur(previous.node) }
      } else {
        fieldFocus?.ending = true
        flushPendingFocusOut()
      }
    }
    // A button without a listener can still be the origin of the next move.
    guard let next, let node = snapshot?.node(next), node.kind != SceneKind.field.rawValue,
      macFocusPairs || node.flags & (SceneFlag.fieldFocus | SceneFlag.fieldBlur) != 0,
      ownsMacFocus(next)
    else { return }
    // A covered route keeps its logical visit. Resume tracking its eventual exit.
    if routeRoots.restores(node) {
      fieldFocus = (next, node.generation, false)
    } else {
      deliverMacNodeFocus(next, focused: true)
    }
  }

  func deliverMacNodeFocus(_ nodeId: UInt32, focused: Bool, other: String = "") {
    var other = other
    // A field may call back inside makeFirstResponder, before the window returns.
    if macFocusEvents && focused, let previous = fieldFocus, previous.node != nodeId {
      fieldFocus?.ending = true
      other = flushPendingFocusOut(to: nodeId)
    }
    guard let session, let snapshot, let node = snapshot.node(nodeId) else { return }
    let allowed = acceptsMacEditor(node, snapshot)
    if macFocusEvents || node.kind == SceneKind.field.rawValue {
      // A host command, first responder change and first keystroke can all
      // report the same visit to the shared AppKit editor.
      let same = fieldFocus?.node == nodeId && fieldFocus?.generation == node.generation
      if focused {
        guard allowed, !same else { return }
        if !macFocusPairs && (macFocusEvents || node.flags & SceneFlag.fieldPolicy != 0)
          && node.flags & (SceneFlag.fieldFocus | SceneFlag.fieldBlur) == 0
        {
          return
        }
        fieldFocus = (nodeId, node.generation, false)
      } else {
        guard same else { return }
        fieldFocus = nil
      }
    }
    // A disabled or inert control can still owe its pane the exit for this visit.
    guard allowed || (macFocusEvents && !focused && node.kind != SceneKind.field.rawValue) else {
      return
    }
    if macFocusEvents || (node.flags & SceneFlag.fieldPolicy) != 0 {
      let wanted = focused ? SceneFlag.fieldFocus : SceneFlag.fieldBlur
      if (node.flags & wanted) == 0 { return }
    }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: nodeId, generation: node.generation)
    let wire: UInt32 = focused ? 4 : 5
    if macFocusPairs, !focused, other.isEmpty, let next = activeFocusedMacNodeId(), next != nodeId {
      other = focusWire(next)
    }
    let posted =
      macFocusEvents && macOrderedKeys
      ? shortcutInput.postFocus(session, target, snapshot, wire, other)
      : postAppNativeEvent(session, target, wire, other, snapshot)
    if posted || !macCoreOffMain { take() }
  }

  private func ownsMacFocus(_ nodeId: UInt32) -> Bool {
    guard let first = macInputWindow(self)?.firstResponder as? NSView else { return false }
    if let selected = macTabFocusNode(first) { return selected == nodeId }
    guard let target = views[nodeId] ?? appSearchField(self, nodeId) else { return false }
    // A native control owns its editor. Scene containers can have independently focused children.
    if target is SceneBoxView || isMacScrollView(target) || isMacWorldView(target) {
      return first === target
    }
    return first.isDescendant(of: target)
  }

  @discardableResult func blurMacNode(_ nodeId: UInt32?) -> Bool {
    let owner = macInputWindow(self)
    guard owner?.makeFirstResponder(owner === window ? self : nil) == true else { return false }
    if let nodeId { deliverMacNodeFocus(nodeId, focused: false) }
    return true
  }

  func presentRefusal(_ message: String) {
    finishSelectPicks(refused: true)
    routeSheets.retire()
    openingKeys.stop()
    shortcutInput.cancel()
    fputs("exact-macos refusal: \(message)\n", stderr)
    // Without a window or the report it was asked for, the app would run on unseen.
    let unseen = ExactWindow.headless && isPrimaryWindow && firstFrameTime == nil
    let fatal = unseen || probeArgument("--exact-probe") != nil
    if fatal, session == nil, let app = NSApp.delegate as? ExactMacAppDelegate {
      app.refuseLaunch(view: self)
    }
    if isPrimaryWindow, firstFrameTime == nil { macDeliveryRefused() }
    if fatal {
      stopMacControlServer(self)
      exit(1)
    }
  }

  private func probeArgument(_ flag: String) -> String? {
    let args = ProcessInfo.processInfo.arguments
    return args.firstIndex(of: flag).flatMap { args.dropFirst($0 + 1).first }
  }

  private func emitProbeIfRequested() {
    func destination(_ flag: String) -> URL? {
      guard let path = probeArgument(flag), !path.isEmpty, !path.hasPrefix("--") else { return nil }
      return URL(fileURLWithPath: path)
    }
    guard isPrimaryWindow, let report = destination("--exact-probe") else { return }
    let png = destination("--exact-snapshot-png")
    if ProcessInfo.processInfo.arguments.contains("--exact-snapshot-png") {
      guard let png else { return presentRefusal("provide --exact-snapshot-png <image.png>") }
      let volume = try? report.deletingLastPathComponent().resourceValues(
        forKeys: [.volumeSupportsCaseSensitiveNamesKey])
      func outputPath(_ url: URL) -> String {
        url.deletingLastPathComponent().resolvingSymlinksInPath()
          .appendingPathComponent(url.lastPathComponent).path
      }
      let reportPath = outputPath(report)
      let imagePath = outputPath(png)
      if reportPath == imagePath
        || (volume?.volumeSupportsCaseSensitiveNames != true
          && reportPath.caseInsensitiveCompare(imagePath) == .orderedSame)
      {
        return presentRefusal("provide distinct --exact-probe and --exact-snapshot-png paths")
      }
    }
    if let error = macProbeSettingsError(self) { return presentRefusal(error) }
    let script = probeArgument("--exact-script")
    // The last observation can still be on the worker after the main queue drains.
    if script != nil || routeSheets.front != nil || routeSheets.transitioning
      || nativeViewWorkPending || geometryObservers.hasListeners
    {
      runProbeScriptAsync(script ?? "") { [weak self] scriptMetrics in
        self?.finishProbeEmission(
          report: report, png: png, scriptMetrics: script == nil ? [:] : scriptMetrics)
      }
    } else {
      finishProbeEmission(report: report, png: png, scriptMetrics: [:])
    }
  }

  private func finishProbeEmission(
    report: URL, png: URL?, scriptMetrics: [String: Any], deadline: DispatchTime = .now() + 1.5
  ) {
    // Image completions need the main queue. A nested run loop cannot drain it.
    if png != nil, DispatchTime.now() < deadline,
      macImagesPending(self) || macWorldsPendingSnapshot(self)
    {
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { [weak self] in
        self?.finishProbeEmission(
          report: report, png: png, scriptMetrics: scriptMetrics, deadline: deadline)
      }
      return
    }
    if let error = macProbeSettingsError(self) { return presentRefusal(error) }
    withNativePictures(for: png) {
      self.writeProbe(report: report, png: png, scriptMetrics: scriptMetrics)
    }
  }

  private func writeProbe(report: URL, png: URL?, scriptMetrics: [String: Any]) {
    var payload = probeMetrics()
    if !scriptMetrics.isEmpty { payload["script"] = scriptMetrics }
    if let png {
      let worldCaptured: Bool
      do {
        worldCaptured = try captureSnapshotPNG(to: png)
      } catch {
        return presentRefusal("could not save --exact-snapshot-png, choose a writable PNG path")
      }
      if macWorldsMounted(self) {
        payload["world_snapshot_captured"] = worldCaptured
        if !worldCaptured {
          fputs(
            "exact-macos: Metal world framebuffer snapshot unavailable in this build flavor (build without --release for GPU readback)\n",
            stderr)
        }
      }
    }
    // Write the report last so readers can use it as the signal that the PNG is ready.
    do {
      try JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]).write(
        to: report, options: .atomic)
    } catch {
      return presentRefusal("could not save --exact-probe, choose a writable JSON path")
    }
    let missed = scriptMetrics["reasons"] as? [[String: String]] ?? []
    for miss in missed {
      fputs("exact-macos: missed \(miss["step"] ?? ""): \(miss["reason"] ?? "")\n", stderr)
    }
    if ProcessInfo.processInfo.arguments.contains("--exact-exit-after-probe") {
      // Ending the app as usual saves its state first. AppKit then exits with 0.
      if !missed.isEmpty {
        atexit {
          fflush(nil)
          _exit(1)
        }
      }
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
        // Dismiss any active foreground modal sheet before terminating so NSApp.terminate cannot stall.
        if let win = self.window { for sheet in win.sheets { win.endSheet(sheet) } }
        NSApp.terminate(nil)
      }
    }
  }

  func probeMetrics() -> [String: Any] {
    let start = exact_process_start()
    let now = firstFrameTime ?? (CFAbsoluteTimeGetCurrent() + kCFAbsoluteTimeIntervalSince1970)
    let launchMs = start > 0 ? max(0, (now - start) * 1000.0) : -1
    var trackingAreas = 0
    var appOwnedTrackingAreas = 0
    func countTracking(_ v: NSView) {
      trackingAreas += v.trackingAreas.count
      for area in v.trackingAreas {
        let owner = area.owner
        if owner is SessionView || owner is SceneBoxView || owner is SceneTextView {
          appOwnedTrackingAreas += 1
        }
      }
      for c in v.subviews { countTracking(c) }
    }
    countTracking(pointerRoot)
    var payload: [String: Any] = [
      "launch_ms": launchMs, "node_count": snapshot?.all.count ?? 0, "view_count": views.count,
      "created_views": createdViewCount, "recycled_views": recycledViewCount,
      "scroll_quiet_hits": scrollReports.quietHitCount, "scroll_posted": scrollReports.postedCount,
      "dialogs_presented": appDialogsPresentedCount(self),
      "dialogs_open": appOpenDialogsCount(self),
      "tracking_areas": appOwnedTrackingAreas, "total_tracking_areas": trackingAreas,
      "key_loop_rebuilds": keyLoopRebuildCount, "last_apply_placements": lastApplyPlacementCount,
      "last_apply_reorder_parents": lastApplyReorderParentCount,
      "window_width": bounds.width, "window_height": bounds.height,
      "window_count": appLiveWindowCount(NSApp.delegate as? ExactMacAppDelegate),
      "is_dark": isDarkAppearance,
      "focused_test_id": testIds.first { ownsMacFocus($0.key) }?.value ?? "",
      "last_context_menu": lastContextMenuItems.map(\.title),
      "texts": (snapshot?.all ?? []).compactMap { id -> String? in
        guard let node = snapshot?.node(id), !inClosedDialog(id) else { return nil }
        if node.width <= 0 && node.height <= 0 {
          let pid = snapshot?.parent(id) ?? -1
          let parentVisible =
            pid >= 0 && (snapshot?.node(UInt32(pid)).map { $0.width > 0 || $0.height > 0 } ?? false)
          if !parentVisible { return nil }
        }
        guard let t = snapshot?.text(id), !t.isEmpty else { return nil }
        return t
      },
    ]
    if let transportMetrics = appTransportProbeMetrics(self) {
      payload["transport"] = transportMetrics
    }
    return payload
  }

  /// Draws an area of laid out content over the window's background. AppKit does not bring the layers
  /// of a hidden window up to date by itself. `prepare` runs for each view before the drawing.
  func drawMacPicture(
    _ content: NSView, _ area: NSRect, _ picture: NSBitmapImageRep, allowDefer: Bool,
    prepare: (NSView) throws -> Void
  ) rethrows {
    content.displayIfNeeded()
    var materials = MacMaterialCapture()
    defer { materials.restore() }
    func flushLayers(_ v: NSView) throws {
      if let text = v as? MacTextRaster, text.layer != nil {
        text.updateLayer(allowDefer: allowDefer)
      } else if v.wantsUpdateLayer && v.layer != nil
        && (v is SceneDrawingView || v is SceneBoxView)
      {
        v.updateLayer()
      }
      materials.prepare(v)
      try prepare(v)
      for c in v.subviews { try flushLayers(c) }
    }
    try flushLayers(content)
    CATransaction.flush()
    let bare = content.layer?.backgroundColor == nil
    if bare {
      content.effectiveAppearance.performAsCurrentDrawingAppearance {
        let own = content.window.flatMap { $0.isOpaque ? $0.backgroundColor : nil }
        content.layer?.backgroundColor = (own ?? .windowBackgroundColor).cgColor
      }
    }
    let restore = stillMacUniform(self, content)
    cacheMacDisplay(self, content, area, picture)
    restore()
    if bare { content.layer?.backgroundColor = nil }
  }

  var snapshotContent: NSView {
    let front = macInputWindow(self)
    return front === window ? self : front?.contentView ?? self
  }

  struct MissingWorldFrame: Error {}

  /// Whether the picture holds the pixels of every Metal world. With `complete`, a visible world
  /// without a frame at its size throws and leaves the file alone.
  func captureSnapshotPNG(to url: URL, complete: Bool = false) throws -> Bool {
    let content = snapshotContent
    content.layoutSubtreeIfNeeded()
    guard let rep = content.bitmapImageRepForCachingDisplay(in: content.bounds) else {
      throw CocoaError(.fileWriteUnknown)
    }
    var preparedWorlds: [NSView] = []
    var anyWorldFound = false
    var allWorldsCaptured = true
    defer { for w in preparedWorlds { cleanupMacWorldSnapshot(w) } }
    try drawMacPicture(content, content.bounds, rep, allowDefer: false) { v in
      prepareMacVideoSnapshot(v)
      guard isMacWorldView(v) else { return }
      anyWorldFound = true
      if prepareMacWorldSnapshot(v) {
        preparedWorlds.append(v)
      } else {
        allWorldsCaptured = false
        if complete, !v.isHiddenOrHasHiddenAncestor { throw MissingWorldFrame() }
      }
    }
    guard let png = rep.representation(using: .png, properties: [:]) else {
      throw CocoaError(.fileWriteUnknown)
    }
    try png.write(to: url, options: .atomic)
    return anyWorldFound && allWorldsCaptured && macWorldSnapshotSupported()
  }

  /// AppKit can leave the key window empty while the person works in another app.
  var commandWindow: ExactWindow? {
    (NSApp.keyWindow ?? NSApp.mainWindow ?? window) as? ExactWindow
  }

  // A worker can accept a post and later drop the edit. Check the displayed target first.
  func postScriptText(_ nodeId: UInt32, _ value: String) -> Bool {
    guard let snapshot, let node = snapshot.node(nodeId),
      let kind = SceneKind(rawValue: node.kind),
      [.field, .date, .time, .datetimelocal].contains(kind),
      macFieldAllowsEditing(node.flags), macFieldHasReader(node.flags),
      acceptsMacEditor(node, snapshot),
      kind == .field || macPickerAccepts(node, snapshot, value)
    else { return false }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: nodeId, generation: node.generation)
    let text = limitedText(appSearchField(self, nodeId) ?? views[nodeId], value)
    guard postAppText(self, target, text, snapshot) else { return false }
    take()
    return true
  }

  func runProbeScriptAsync(
    _ spec: String, completion: @escaping ([String: Any]) -> Void
  ) {
    var steps = ArraySlice(spec.split(separator: ";").map(String.init))
    var timingsMs: [Double] = []
    var stepsRun = 0
    var missedSteps: [String] = []
    var reasons: [[String: String]] = []
    var timeouts: [[String: Any]] = []
    var burst: (step: String, sent: Int, ran: Int)?
    let targetSteps: Set = [
      "press", "bench-press", "submit", "type", "focus", "blur", "request-close", "select",
      "range", "toggle", "scroll", "scroll-settle", "contextmenu",
    ]

    func revision() -> Int { Int(snapshot?.header.revision ?? 0) }

    /// Sends the mouse events of a drag to the window. The pointer stays where it is.
    func drag(_ hit: NSView, _ window: NSWindow, _ start: NSPoint, _ by: [Double]) {
      let (release, key) = (13, window.isKeyWindow)
      let slider = sequence(first: hit, next: \.superview).first { $0 is NSSlider } as? NSSlider
      func send(_ step: Int) {
        guard step <= release else { return executeNext() }
        let part = Double(min(step, release - 1)) / Double(release - 1)
        let event = NSEvent.mouseEvent(
          with: step == 0 ? .leftMouseDown : step < release ? .leftMouseDragged : .leftMouseUp,
          location: NSPoint(x: start.x + by[0] * part, y: start.y - by[1] * part),
          modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 0, clickCount: 1, pressure: step < release ? 0.5 : 0)!
        // A control reads `NSApp.currentEvent`, which AppKit sets as it takes an event from the queue.
        NSApp.postEvent(event, atStart: false)
        _ = NSApp.nextEvent(
          matching: [.leftMouseDown, .leftMouseDragged, .leftMouseUp],
          until: Date(timeIntervalSinceNow: 0.2), inMode: .default, dequeue: true)
        if key {
          window.sendEvent(event)
        } else if routePointer(event, from: window) {
          // AppKit sends no mouse events to the views of a hidden window, so the rest is up to us.
        } else if let slider, slider.isEnabled, let cell = slider.cell {
          let at = slider.convert(event.locationInWindow, from: nil)
          _ = cell.continueTracking(last: at, current: at, in: slider)
          slider.sendAction(slider.action, to: slider.target)
        } else if !(hit is NSText || hit is NSControl) {
          // Text and controls would wait inside `mouseDown` for events that never come.
          (step == 0 ? hit.mouseDown : step < release ? hit.mouseDragged : hit.mouseUp)(event)
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0 / 60) { send(step + 1) }
      }
      send(0)
    }

    func executeNext(_ deadline: DispatchTime? = nil) {
      var localDeadline = deadline
      while true {
        // Both the next target and the final report depend on the last local turn.
        // Worker wakes and app replies need the main queue to make progress.
        if routeSheets.probePending || nativeViewWorkPending || geometryObservers.scheduled
          || !macLocalTurnsSettled(self)
        {
          let limit = localDeadline ?? (.now() + 5)
          guard !retired, DispatchTime.now() < limit else {
            return presentRefusal(
              "probe could not finish local work after step \(steps.startIndex)")
          }
          DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(2)) { executeNext(limit) }
          return
        }
        guard let rawStep = burst?.step ?? steps.popFirst() else { break }
        localDeadline = nil
        // Keep the empty value in `type:search:`.
        let parts = rawStep.split(separator: ":", maxSplits: 2, omittingEmptySubsequences: false)
          .map(String.init)
        guard let op = parts.first, !op.isEmpty else { continue }
        let value = parts.count == 3 ? parts[2] : nil
        var refusal =
          "The element cannot take this step now: check its kind and whether it is disabled."
        func miss(_ reason: String) {
          missedSteps.append(rawStep)
          reasons.append(["step": rawStep, "reason": reason])
        }
        func target() -> (id: UInt32?, refusal: String) {
          stepTarget(parts.count >= 2 ? parts[1] : "")
        }
        func timed(_ body: () -> Bool) -> Bool {
          let start = CFAbsoluteTimeGetCurrent()
          guard body() else { return false }
          timingsMs.append((CFAbsoluteTimeGetCurrent() - start) * 1000)
          return true
        }
        func performAction() -> Bool {
          if op == "shortcut" {
            refusal =
              "Write a chord that an enabled element has in aria-keyshortcuts, such as Meta+Shift+K. A field being edited keeps its own keys, such as Meta+Z."
            return parts.count >= 2 && dispatchAppShortcutSpec(self, parts[1])
          }
          guard targetSteps.contains(op) else {
            refusal = "No step has this name."
            return false
          }
          let found = target()
          guard let id = found.id else {
            refusal = found.refusal
            return false
          }
          switch op {
          case "press", "bench-press": return timed { performAccessiblePress(id) }
          case "submit": return timed { deliverAppFieldSubmit(self, id) }
          case "type": return timed { postScriptText(id, value ?? "") }
          case "focus": return focusMacNodeById(id, notifyEngine: true)
          case "blur": return ownsMacFocus(id) && blurMacNode(id)
          case "request-close": return requestCloseAppDialog(self, id)
          case "select", "range":
            guard let view = views[id], let value else { return false }
            return op == "select"
              ? scriptMacSelectControl(view, value) : scriptMacRangeControl(view, value)
          case "toggle": return views[id].map(scriptMacToggleControl) == true
          case "scroll":
            guard let value, let offset = Double(value), offset.isFinite else {
              refusal = "Give the offset in points, as in scroll:list:300."
              return false
            }
            return timed { scriptAppScroll(self, id, offset) }
          case "scroll-settle": return scriptAppScrollSettle(self, id)
          case "contextmenu":
            guard let view = mountedMacView(self, id) else { return false }
            let mid = NSPoint(x: view.bounds.midX, y: view.bounds.midY)
            return triggerContextMenu(for: id, at: view.convert(mid, to: self))
          default: return false
          }
        }
        switch op {
        case "wait":
          guard parts.count >= 2, let ms = Double(parts[1]), ms > 0 else {
            miss("Give the wait in milliseconds, as in wait:250.")
            continue
          }
          pumpAppTransport(self)
          stepsRun += 1
          let delay = DispatchTimeInterval.milliseconds(Int(ms.rounded()))
          DispatchQueue.main.asyncAfter(deadline: .now() + delay) { executeNext() }
          return
        case "wait-for", "bench-press":
          let count = value.flatMap(Int.init) ?? 0
          let most = op == "wait-for" ? 60_000 : 5000
          guard (1...most).contains(count), !parts[1].isEmpty else {
            miss("Write \(op):<testId>:<whole number from 1 to \(most)>.")
            continue
          }
          if op == "bench-press" {
            // A worker needs room for acknowledgements in its 64-input queue.
            var run = burst ?? (step: rawStep, sent: 0, ran: 0)
            let group = macRepliesOnMain ? 1 : macCoreOffMain ? 32 : count
            let end = min(count, run.sent + group)
            run.ran -= takeDroppedMacPresses(self, posting: run.sent < count)
            for _ in run.sent..<end where performAction() { run.ran += 1 }
            if macCoreOffMain || macRepliesOnMain, run.sent < count {
              run.ran -= takeDroppedMacPresses(self, posting: false)
              burst = (rawStep, end, run.ran)
              guard macRepliesOnMain else { continue }
              DispatchQueue.main.async { executeNext() }
              return
            }
            stepsRun += run.ran
            if run.ran < count { miss("\(run.ran) of \(count) presses were accepted. \(refusal)") }
            burst = nil
            continue
          }
          if target().id != nil { break }
          let start = ProcessInfo.processInfo.systemUptime
          let deadline = DispatchTime.now() + .milliseconds(count)
          func timeout() {
            let elapsed = (ProcessInfo.processInfo.systemUptime - start) * 1000
            timeouts.append(["test_id": parts[1], "waited_ms": Int(elapsed.rounded())])
            miss("No element with this testId was in sight in time.")
            executeNext()
          }
          // A plan without identifiers needs only the deadline.
          guard macosHasTestIdentifiers else {
            DispatchQueue.main.asyncAfter(deadline: deadline) { timeout() }
            return
          }
          let timer = DispatchSource.makeTimerSource(flags: .strict, queue: .main)
          let turns: CFRunLoopActivity = [.beforeSources, .beforeWaiting]
          let observer = CFRunLoopObserverCreateWithHandler(nil, turns.rawValue, true, 0) {
            observer, _ in
            guard DispatchTime.now() < deadline, target().id != nil else { return }
            CFRunLoopObserverInvalidate(observer)
            timer.cancel()
            stepsRun += 1
            executeNext()
          }
          CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
          timer.setEventHandler {
            CFRunLoopObserverInvalidate(observer)
            timeout()
          }
          timer.schedule(deadline: deadline)
          timer.activate()
          return
        case "resize":
          guard let h = value.flatMap(Double.init), let w = Double(parts[1]), w > 0, h > 0,
            let window
          else {
            miss("Write resize:<width>:<height> in points.")
            continue
          }
          let size = NSSize(width: w, height: h).atLeast(window.contentMinSize)
          window.setContentSize(size)
          layoutSubtreeIfNeeded()
          if size.width > w || size.height > h {
            miss("The window stops at its minimum, \(Int(size.width)) by \(Int(size.height)).")
            continue
          }
        case "drag":
          if let sent = burst {
            burst = nil
            if sent.ran != revision() { break }
            miss("The drag changed nothing on the page. Check which element takes it.")
            continue
          }
          let by = (value ?? "").split(separator: ",").compactMap { Double($0) }.filter(\.isFinite)
          guard by.count == 2 else {
            miss("Write drag:<testId>:<dx>,<dy> in points.")
            continue
          }
          let found = target()
          guard let view = found.id.flatMap({ mountedMacView(self, $0) }), let window = view.window
          else {
            miss(found.id == nil ? found.refusal : "The element is not in the window.")
            continue
          }
          let middle = NSPoint(x: view.bounds.midX, y: view.bounds.midY)
          let start = view.convert(middle, to: nil)
          // A menu would hold the script until a person closes it.
          guard view.visibleContentBounds.contains(middle), let hit = contentHit(at: start),
            hit.isDescendant(of: view) || view.isDescendant(of: hit), !(hit is NSPopUpButton)
          else {
            miss("The middle of this element is out of view, behind another element or a menu.")
            continue
          }
          // A game draws what it does with a drag outside the scene.
          burst = (rawStep, 0, isMacWorldView(hit) ? -1 : revision())
          drag(hit, window, start, by)
          return
        case "scheme":
          guard parts.count >= 2 else {
            miss("Write scheme:light, scheme:dark or scheme:system.")
            continue
          }
          let name = parts[1].lowercased()
          applyWindowScheme(scriptScheme(self, name == "dark" ? 2 : name == "light" ? 1 : 0))
        case "hover":
          let found = target()
          guard let v = found.id.flatMap({ mountedMacView(self, $0) }),
            v.window === pointerRoot.window
          else {
            miss(found.id == nil ? found.refusal : "The element is not in the window.")
            continue
          }
          let mid = NSPoint(x: v.bounds.midX, y: v.bounds.midY)
          updatePointerTarget(windowPoint: v.convert(mid, to: nil))
        case "key":
          if parts.count >= 2, parts[1].count > 1, parts[1].contains("+") {
            miss("A key step sends one key without modifiers. Write shortcut:\(parts[1]).")
            continue
          }
          guard parts.count >= 2 else {
            miss("Write key:<characters> or key:<characters>:<key code>.")
            continue
          }
          var took = false
          _ = timed {
            took = pressScriptKey(parts[1], value.flatMap(UInt16.init) ?? 0)
            return true
          }
          if !took {
            miss(
              "Nothing took this key: no key listener or command of the page, and no native view with the focus. In a field, a key step only types one character: write type:<testId>:<text>, submit:<testId> or tab."
            )
            continue
          }
        case "tab":
          let (owner, back) = (macInputWindow(self), parts.last == "back")
          // A field's editor leaves the field only by its own command. The window finds no next stop.
          if let editor = owner?.firstResponder as? NSTextView, editor.isFieldEditor {
            editor.doCommand(
              by: back ? #selector(insertBacktab(_:)) : #selector(insertTab(_:)))
          } else if back {
            owner?.selectPreviousKeyView(nil)
          } else {
            owner?.selectNextKeyView(nil)
          }
        case "back":
          guard routeRoots.showBack || routeSheets.front != nil, performNavigationBack() else {
            miss("The page has nothing to go back to.")
            continue
          }
        default:
          guard performAction() else {
            miss(refusal)
            continue
          }
        }
        stepsRun += 1
        if macRepliesOnMain {
          DispatchQueue.main.async { executeNext() }
          return
        }
      }

      let sorted = timingsMs.sorted()
      let median = sorted.isEmpty ? 0.0 : sorted[sorted.count / 2]
      let p95 = sorted.isEmpty ? 0.0 : sorted[min(sorted.count - 1, (sorted.count * 95) / 100)]
      var metrics: [String: Any] = [
        "steps": stepsRun, "missed": missedSteps, "median_ms": median, "p95_ms": p95,
        "max_ms": sorted.last ?? 0.0,
        "glyph_views": views.values.filter { isMacGlyphTextView($0) }.count,
        "scroll_views": views.values.filter { isMacScrollView($0) }.count,
        "field_views": views.values.filter { macFieldNodeId($0) != nil }.count,
        "image_views": views.values.filter { isMacImageView($0) }.count,
        "vector_views": views.values.filter { isMacVectorView($0) }.count,
      ]
      if !reasons.isEmpty { metrics["reasons"] = reasons }
      if !timeouts.isEmpty { metrics["timeouts"] = timeouts }
      if macCoreOffMain { metrics["timing"] = "host" }
      completion(metrics)
    }

    executeNext()
  }
}

@inline(__always) private func closeMacGlassUnions<T>(_: T) {}
@inline(__always) func settleMacGlassUnions<T>(
  _: T, _: Revision, _: Snapshot, _: Set<UInt32>, _: [UInt32]
) {}
@inline(__always) func macSharesGlass<T>(_: T, _: UInt32) -> Bool { false }

@inline(__always) private func canvasCommand(_: some NSView, _: UInt32, _: UInt32) {}
@inline(__always) private func motionCommand(_: some NSView, _: UInt32, _: UInt32) {}

@inline(__always) private func retryNativeSlotOffers<T>(_: T) {}

@inline(__always) private func restartWindow<T>(_: some NSView, _: T) -> Bool { false }

@MainActor private func macPointerLook<T>(_: T, _: NSEvent) {}

/// Opens the run loop's own transaction, which ends with this turn of it. A transaction that begins
/// now is inside it, so a frame commits once. By itself it would commit at its end, and what is
/// changed after it would be a second commit of the same frame.
@MainActor func joinRunLoopTransaction() {
  CATransaction.setValue(true, forKey: "exactJoins")
}

@inline(__always) private func observePlatformPaint<T>(_: T) {}
