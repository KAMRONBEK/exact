import UIKit

private func fixedTextRoot(_: some UIView) -> Bool { false }

extension SessionView {
  typealias HiddenProjection = (UInt32, ((UInt32) -> Bool)?) -> Void

  @inline(__always) private func cameraCommandAvailable<T>(_: T, _: UIView) -> Bool { true }
  func applyInputGates(
    _ gates: Set<UInt32>, _ snapshot: Snapshot, _ effectiveInert: (UInt32) -> Bool,
    _ inputInert: (UInt32) -> Bool, _ projectHidden: HiddenProjection? = nil
  ) {
    for id in gates {
      guard let view = views[id], let n = snapshot.node(id) else { continue }
      if nativeSearchField(view) {
        applySearchGate(view, snapshot, n)
        continue
      }
      if gateSearchTokens(self, id, view) { continue }
      applyScrollIndicators(view, n)
      worked("gates", id)
      let available = n.flags & SceneFlag.disabled == 0 && cameraCommandAvailable(id, view)
      let enabled = available && !inputInert(id)
      applyPointer(self, snapshot, view, id, enabled)
      #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
        if !enabled { cancelFieldChange(id) }
      #endif
      #if HOVER
        let interactive = enabled && acceptsPointerInput(view, n)
      #elseif FIELD
        let editable = n.flags & SceneFlag.editable != 0
        let interactive =
          enabled && (view is UITextField ? editable : !isNonInteractiveTextView(view))
      #else
        let interactive = enabled && !isNonInteractiveTextView(view)
      #endif
      if view.isUserInteractionEnabled != interactive {
        view.isUserInteractionEnabled = interactive
      }
      if let control = view as? UIControl {
        let showEnabled = n.kind == SceneKind.field.rawValue ? enabled : available
        if control.isEnabled != showEnabled { control.isEnabled = showEnabled }
      }
      applyTextAreaGate(self, view, enabled: enabled, node: n)
      applyTextSelection(self, id, view, enabled)
      applyKeySurface(self, view, n, enabled: enabled)
      let readoutHidden = chromeReadoutInert(self, id, snapshot)
      let inertValue = readoutHidden ?? effectiveInert(id)
      #if ACCESSIBILITY_HIDDEN
        if let projectHidden {
          projectHidden(id, { _ in inertValue })
        } else {
          // A presentation can change inertness between revisions.
          view.accessibilityElementsHidden =
            inertValue || accessPathHidden(id, in: snapshot, covered: nil)
        }
      #else
        if view.accessibilityElementsHidden != inertValue {
          view.accessibilityElementsHidden = inertValue
        }
      #endif
      syncAccess(view, id, n, snapshot, inert: inertValue)
      vectorAccessibilitySeed(view)
    }
  }

  @inline(__always) private func includeScanButtons<T>(_ gates: inout T, _: Snapshot) {}
  @discardableResult
  func apply(_ revision: Revision) throws -> [UInt32] {
    #if REPORTS
      let wasApplying = reports.applying
      reports.applying = true
      defer { reports.applying = wasApplying }
    #endif
    beginMotionResults(self)
    let endMotionUpdate = beginMotionUpdate(self, revision)
    defer { endMotionUpdate() }
    applyingRevision = true
    defer { applyingRevision = false }
    defer { refreshSuggestions(self) }
    #if NAVIGATION
      defer { finishPendingPops() }
    #endif
    #if IMAGES && DEVELOPMENT
      let imageStart = CACurrentMediaTime()
      configuredImages = []
      defer {
        imageBatch = [
          "configured": configuredImages,
          "milliseconds": (CACurrentMediaTime() - imageStart) * 1000,
          "requests": imageLoader.requests,
        ]
      }
    #endif
    let prevAnim = UIView.areAnimationsEnabled
    nativeViewAnimations(self, prevAnim)
    UIView.setAnimationsEnabled(false)
    defer { UIView.setAnimationsEnabled(prevAnim) }
    defer { nativeViewAnimations(self, false) }
    #if NOTES && DEVELOPMENT && !RESIDENT
      let previous = try beginWork()
      defer {
        if snapshot?.header.revision == revision.header.revision { endWork(previous, revision) }
      }
    #endif
    #if DEVELOPMENT
      revisionWork = [:]
    #endif
    guard let snapshot = snapshot else { return [] }
    var autofocus: [UInt32] = []
    #if NAVIGATION
      guard revision.entries.allSatisfy({ ScenePresentation(rawValue: $0.presentation) != nil })
      else {
        throw NSError(
          domain: "unknown scene entry presentation; update the platform adapter", code: 1)
      }
    #else
      guard revision.entries.isEmpty else {
        throw NSError(
          domain: "entry rows need the router adapter; select navigation at build", code: 1)
      }
    #endif
    defer { refreshTextSelection(self) }
    defer { cullAfterApply(self) }
    let header = revision.header
    let whole = header.whole != 0
    #if ACCESSIBILITY_HIDDEN
      let (projectHidden, projectUnmountedHidden) = hiddenProjection(snapshot, revision)
    #else
      let projectHidden: HiddenProjection? = nil
    #endif
    guard
      revision.nodes.allSatisfy({
        SceneKind(rawValue: $0.kind) != nil
          && Int($0.children_offset) + Int($0.children_count) <= revision.children.count
      })
    else {
      throw NSError(domain: "invalid node or child range; republish valid scene records", code: 1)
    }
    // A literal label can resize, but has no siblings, controls or authored accessibility.
    if fixedTextRoot(self) {
      try snapshot.apply(revision)
      mountedRoots = Array(revision.children.prefix(Int(header.roots)))
      var frames = mountedRoots
      snapshot.updateGrid(revision, traitCollection.displayScale, &frames)
      for id in mountedRoots {
        update(id)
        mount(id)
      }
      return []
    }
    var (geometry, replaced, generations, reordered, movedChildren, viewlessReordered) = (
      [UInt32](), [UInt32](), [UInt32](), [UInt32](), [UInt32](), [UInt32]()
    )
    var (oldChildren, gates) = ([UInt32: [UInt32]](), Set<UInt32>())
    #if COLOUR_SCOPES
      let appliesScopes = needsColourScopes(revision)
      #if DEVELOPMENT
        if appliesScopes {
          scopeTraversals = [0, 0, snapshot.all.count]
          worked("scope-attempt", 0)
        }
      #endif
    #endif
    #if AUTHORED_INERT && RESIDENT && !CANVAS
      var inertRoots: [UInt32]? = authoredInert == true && !whole ? [] : nil
    #elseif AUTHORED_INERT
      var inertRoots: [UInt32]? = whole ? nil : []
    #elseif STATUS_ANNOUNCEMENTS
      let inertRoots: [UInt32]? = nil
    #endif
    #if SCROLL || NOTES || CAPTURED_CLOCK
      var translated = Set<UInt32>()
    #endif
    #if SCROLL || NOTES
      var resizedReaders: [UInt32: ReadingPosition] = [:]
    #endif
    var moving = false
    let shapeFlags = viewShapeFlags() | SceneFlag.stickyTopHeader
    for n in revision.nodes {
      let old = snapshot.node(n.node)
      collectAutofocus(n, replacing: old, into: &autofocus)
      #if AUTHORED_INERT
        if inertRoots != nil && ((old?.flags ?? 0) ^ n.flags) & SceneFlag.authoredInert != 0 {
          inertRoots?.append(n.node)
        }
      #endif
      let shape =
        old == nil || old!.tier != n.tier || old!.kind != n.kind || old!.generation != n.generation
        || ((old!.flags ^ n.flags) & shapeFlags) != 0
      if shape || old!.frame != n.frame { geometry.append(n.node) }
      if shape || old?.flags != n.flags { gates.insert(n.node) }
      if shape { replaced.append(n.node) }
      if let old, old.generation != n.generation { generations.append(n.node) }
      // Equal child lists preserve every parent link even when a frame moves.
      let oldKids = snapshot.children(n.node)
      let start = Int(n.children_offset)
      let children = revision.children[start..<(start + Int(n.children_count))]
      let sameChildren = oldKids.elementsEqual(children)
      #if SCROLL || NOTES
        // A new height alone must not hide a later scroll from a saved position.
        if !whole, !shape, n.flags & SceneFlag.scrolls != 0,
          old?.width != n.width
            || old?.height != n.height
              && scrollPort(views[n.node]).flatMap(ReadingPosition.saved) != nil
        {
          resizedReaders[n.node] = readingPosition(n.node, resizing: true)
        }
      #endif
      #if SCROLL || NOTES || CAPTURED_CLOCK
        // A move changes neither the content of a scroller's direct row nor an empty box.
        if !whole, !shape, let old, old.x != n.x || old.y != n.y,
          old.width == n.width, old.height == n.height, sameChildren, let view = views[n.node],
          emptyBox(n.node) || view.superview is UIScrollView,
          (oldKids.isEmpty && n.kind == SceneKind.text.rawValue && isScrollLabel(type(of: view)))
            || (n.kind == SceneKind.box.rawValue && type(of: view) == PlatformBox.self
              && (oldKids.isEmpty || !accessCustom.contains(n.node)))
        {
          translated.insert(n.node)
        }
      #endif
      guard !sameChildren else { continue }
      for child in children {
        let parent = snapshot.parent(child)
        guard parent != Int64(n.node) else { continue }
        noteMountMove(self, child, parent, &moving)
        geometry.append(child)
        movedChildren.append(child)
      }
      if views[n.node] != nil {
        oldChildren[n.node] = oldKids
      } else {
        viewlessReordered.append(n.node)
      }
      reordered += oldKids
      reordered += children
    }
    let newRoots = Array(revision.children.prefix(Int(header.roots)))
    let movedRoots = newRoots.filter { snapshot.parent($0) >= 0 }
    geometry += movedRoots
    #if CANVAS_DEVELOPMENT
      let oldRoots = snapshot.all.filter {
        canvasRootVisits += 1
        return snapshot.parent($0) < 0
      }
    #else
      let oldRoots = mountedRoots
    #endif
    let rootsChanged = oldRoots != newRoots
    let removals = revision.removals
    func removedNodes(_ table: SceneTable) -> [UInt32] {
      removals.compactMap {
        $0.table == table.rawValue ? UInt32(truncatingIfNeeded: $0.key) : nil
      }
    }
    func containerID(_ id: UInt32) -> Int64? {
      guard let parent = placement(id).map({ glassUnionContainer($0.0) }) else { return nil }
      return parent === self ? -1 : Int64(parent.tag)
    }
    var containers = orderMaterialMounts(self, revision, &oldChildren, &moving)
    #if NAVIGATION
      let removedEntries = Set(
        removals.filter { $0.table == SceneTable.entry.rawValue }.map(\.key))
      #if BACK_GUARDS
        let navChanged =
          whole || !removedEntries.isEmpty
          || (backGuardsActive
            ? changesNavigation(revision.entries, from: snapshot) : !revision.entries.isEmpty)
        let entryChanges = navChanged ? revision.entries : UnsafeBufferPointer(start: nil, count: 0)
      #else
        let entryChanges = revision.entries
        let navChanged = whole || !entryChanges.isEmpty || !removedEntries.isEmpty
      #endif
      let oldEntries = navChanged ? snapshot.entries : []
      let changedVisits = Set(entryChanges.map(\.visit)).union(removedEntries)
      let outlets = Set(
        entryChanges.map(\.outlet)
          + oldEntries.filter { changedVisits.contains($0.visit) }.map(\.outlet))
      #if NATIVE_HINTS
        let (oldStack, newStack) = (
          oldEntries.first { $0.presented_stack != 0 }?.presented_stack,
          entryChanges.first { $0.presented_stack != 0 }?.presented_stack
        )
        let switchesTab = !whole && oldStack != nil && newStack != nil && oldStack != newStack
        let relevantEntries = oldEntries.filter {
          oldStack == nil || $0.presented_stack != 0 || changedVisits.contains($0.visit)
        }
      #else
        let (switchesTab, relevantEntries) = (false, oldEntries)
      #endif
      let entryRoots = relevantEntries.filter {
        outlets.contains($0.outlet) || removedEntries.contains($0.visit)
      }.map(\.node)
      let entryNodes = Set(relevantEntries.map(\.node) + entryChanges.map(\.node))
      let coveredEntries = entryNodes.filter { snapshot.inert($0) }
      if !switchesTab {
        containers.formUnion(
          (entryRoots + entryChanges.map(\.node)).filter { $0 != 0 }.compactMap(containerID))
      }
      #if ROUTED_PAINT
        let fillChanges =
          revision.paints.compactMap { p -> UInt32? in
            // A page also gains or loses its fill with its corners.
            if entryByNode[p.node] != nil { return p.node }
            let old: ExactScenePaint? = snapshot.row(p.node, .paint)
            return old?.background_light == p.background_light
              && old?.background_dark == p.background_dark ? nil : p.node
          }
          + removedNodes(.paint)
      #endif
    #else
      let (entryNodes, navChanged) = (Set<UInt32>(), false)
    #endif
    let landLabels = captureLabels(self, snapshot, prevAnim && !whole && !navChanged)
    defer { landLabels?() }
    let writes = ScrollPositionWrites(revision, snapshot, replacing: replaced)
    let removed = removedNodes(.node)
    let planned = prepareRowRecycle(snapshot, revision, removed)
    let tabs = captureTabReuse(
      self, snapshot, revision, removed, generations, movedChildren, movedRoots)
    if rootsChanged { containers.insert(-1) }
    #if SCROLL || NOTES
      var leftward = LeftwardScrolls(self, snapshot, revision, replaced)
      var rests = SnapRests(self, snapshot, revision)
      let readers =
        whole
        ? []
        : revision.scroll_extents.compactMap { extent in
          resizedReaders[extent.node] == nil ? readingPosition(extent) : nil
        }
      var scrolls = Set((geometry + removed).compactMap(scrollAncestor))
    #else
      let scrolls = Set<UInt32>()
    #endif
    let trackReadouts = chromeReadoutsEnabled(self)
    #if NAV_CHROME
      // Search can restore a page during layout. Its observers need the completed revision.
      let chromeCache = ChromeBarCache.attached(to: self)
      chromeCache?.restoredBars = []
      defer {
        let bars = chromeCache?.restoredBars
        chromeCache?.restoredBars = nil
        for nav in bars ?? [] { refreshChromeTitles(nil, restored: nav) }
      }
      let nativeScrollRemoved =
        nativeViewType(self) != nil
        && removed.contains {
          views[$0].map { affectsNativeRootScroll(self, $0) }
            ?? (snapshot.node($0)?.kind == SceneKind.nativeview.rawValue)
        }
      var itemRoutes = chromeItemRoutes(removals, revision.chrome_items) { id in
        if trackReadouts { gates.insert(id) }
      }
    #else
      let itemRoutes: Set<UInt32> = []
    #endif
    #if SCROLL && VIEWPORT && NAV_CHROME
      // Navigation can retag a controller without moving its view.
      var checkScrollRoutes = navChanged && !scrollInsets.routes.isEmpty
      // Removing an inline header can briefly enlarge the list before
      // UIKit reveals the bar. Save the reader before that frame clamps it.
      var barReaders: [(UInt32, UIScrollView, ViewportScrollInsets.Position)] = []
      let insetBarChanges =
        revision.chrome.compactMap { row -> UInt32? in
          let old = chrome(row.node)
          guard ((old?.bar ?? 2) == 2) != (row.bar == 2) else { return nil }
          if row.bar != 2, row.scroll != 0,
            scrollInsets.routes[row.scroll] == .some(row.node),
            let list = views[row.scroll] as? UIScrollView
          {
            let position = ViewportScrollInsets.Position(list)
            if !position.top || scrollInsets.cover {
              barReaders.append((row.scroll, list, position))
            }
          }
          return row.node
        }
        + removedNodes(.chrome)
    #endif
    #if STATUS_ANNOUNCEMENTS
      let postStatus = statusProjection(
        snapshot, revision, moved: movedChildren + movedRoots,
        entries: navChanged ? Array(entryNodes) : [],
        inert: inertRoots ?? [])
    #endif
    #if APPEARANCE && SCROLL && NAV_CHROME
      if !whole { addTitleFrames(revision, &geometry) }
    #endif
    if !whole { addTextBoxFrames(self, revision, &geometry) }
    captureListPlacementsHook(self, revision)
    let rowMoves = captureRowMoves(self, revision, whole: whole)
    let displayChanges = nativeDisplayChanges(self, snapshot, revision, movedRoots)
    let oldGroups = groupChanges(self, revision)
    #if DEVELOPMENT && COLOUR_SCOPES
      if appliesScopes {
        try snapshot.applyMeasuring(revision, &scopeTraversals)
      } else {
        try snapshot.apply(revision)
      }
    #else
      try snapshot.apply(revision)
    #endif
    pointerGates(revision, snapshot, &gates)
    #if UNIFORM
      UniformPages.of(self)?.apply(revision, snapshot)
      defer { UniformPages.of(self)?.show() }
    #endif
    snapshot.updateGrid(revision, traitCollection.displayScale, &geometry)
    syncSharedElements(self, applying: true)
    defer { syncSharedElements(self, applying: false) }
    if applyTransformOnlyHook(self, revision, header.tables, whole || !geometry.isEmpty) {
      settleFoldDisplay(self)
      settleRoundedClips(self, [], [], [], revision)
      return []
    }
    mountedRoots = newRoots
    #if NAVIGATION
      if whole || !revision.entries.isEmpty || !removedEntries.isEmpty {
        entryByNode.removeAll(keepingCapacity: true)
        for entry in snapshot.entries where entry.node != 0 { entryByNode[entry.node] = entry }
      }
      retainDepartingLayers(
        removedEntries, replacing: whole ? oldEntries : [], with: snapshot,
        animated: prevAnim && !whole)
    #endif
    updateShortcutMenu(revision, whole, generations, rootsChanged, reordered)
    retainDepartingDialogLayers(self, replaced: generations, animated: prevAnim && !whole)
    defer { clearDepartingLayers() }
    var touched = Set(
      withTextSizeLimits(
        withLanguages(
          withLineInks(
            withImageArrivals(withPlatformPaint(revision.presented, revision), revision), revision),
          revision),
        revision))
    #if APPEARANCE
      let raised = raisedNodes(self, revision, revision.raising)
      for id in withTitleChanges(raised, revision) + movedChildren {
        let view = views[id]
        let mounted: SceneTier = view != nil ? .view : layers[id] != nil ? .layer : .nothing
        let next = snapshot.node(id).map { presentationTier($0, snapshot) } ?? .nothing
        guard mounted != next || (view.map { hatchBindingLost(self, id, $0) } ?? false) else {
          continue
        }
        if mounted == .view { noteGlassContainerMove(snapshot, id, &moving) }
        touched.insert(id)
        replaced.append(id)
        geometry.append(id)
        gates.insert(id)
      }
    #endif
    retireKeyboardLook(self, snapshot)
    let recycle = tabs.pairs(planned, in: snapshot)
    let recycled = detachRecycledViews(recycle)
    holdLeavingField(self, whole, replaced, removed)
    func retire(_ id: UInt32) { remove(id, pool: tabs.canPool(id)) }
    generations.forEach(retire)
    if whole { for id in objectIDs where snapshot.node(id) == nil { retire(id) } }
    removed.forEach(retire)
    for id in tabs.changed(in: snapshot) {
      remove(id, pool: false)
      touched.insert(id)
      replaced.append(id)
      geometry.append(id)
      gates.insert(id)
    }
    adoptRecycledViews(recycled)
    #if NAVIGATION
      if navChanged {
        try presentEntries(animatePush: prevAnim && !whole)
        // A retained scroll view can already expose its accessibility elements while still
        // blocking touches. Select gates from the change in coverage before updating views.
        if !whole {
          let changedEntries: [UInt32] = entryNodes.filter {
            snapshot.node($0) != nil && coveredEntries.contains($0) != snapshot.inert($0)
          }
          gates.formUnion(snapshot.subtree(changedEntries))
        }
      }
      applyRouteSources(self, revision)
      applyRouteMotions(self, revision)
      syncControllerMargins(self, revision, navChanged)
      #if BACK_GUARDS
        if backGuardsActive { applyBackGuards(revision.entries) }
      #endif
    #endif
    publishShownInputs(snapshot, session)
    noteListPlacementsHook(self, revision)
    addVectorTouched(&touched, revision, snapshot)
    addGlyphTextTouched(&touched, revision)
    for r in removals
    where r.table != SceneTable.node.rawValue && r.table != SceneTable.entry.rawValue {
      touched.insert(UInt32(truncatingIfNeeded: r.key))
    }
    if !whole { includeUnderlinedText(&touched, snapshot) }
    #if SCROLL || NOTES || CAPTURED_CLOCK
      let stableTree = !navChanged && !rootsChanged && movedChildren.isEmpty
      translated.subtract(touched)
    #endif
    touched.formUnion(revision.nodes.map(\.node))
    #if APPEARANCE
      if whole { paintOrderNodes.removeAll(keepingCapacity: true) }
      for s in revision.stacking { paintOrderNodes.insert(s.node) }
      let droppedStack = removedNodes(.paintorder)
      droppedStack.forEach { paintOrderNodes.remove($0) }
      removed.forEach { paintOrderNodes.remove($0) }
      reordered += revision.stacking.map(\.node) + droppedStack
    #endif
    prepareHeaderSearch(
      self, snapshot, revision, navChanged || !generations.isEmpty || !itemRoutes.isEmpty, &touched,
      &gates, &geometry)
    var ancestors = Set<UInt32>()
    for id in Array(touched) {
      var at = snapshot.parent(id)
      while at >= 0 && ancestors.insert(UInt32(at)).inserted {
        let aid = UInt32(at)
        if !touched.contains(aid), let v = views[aid] {
          #if BUTTON || SELECT_CONTROL
            if v is UIButton || isSearchSegments(v) || isWheelSelect(v) { touched.insert(aid) }
          #endif
          let role = snapshot.role(aid)
          let named = role != .none && role != .list && role != .listitem
          if paragraphOwner(self, aid) || (named && v.accessibilityLabel != snapshot.name(aid)) {
            touched.insert(aid)
          }
        }
        at = snapshot.parent(at)
      }
    }
    #if REPORTS
      let renewed = resetRenewedViews(touched)
      #if SCROLL || NOTES
        leftward.restart(renewed)
        rests.restart(renewed)
      #endif
    #endif
    #if COLOUR_SCOPES
      // Raster preparation can change the mount list after the scene moves are known.
      let reparented = appliesScopes ? movedChildren : nil
    #endif
    prepareRowRasterApply(
      self, snapshot, &touched, &gates, &geometry, &replaced, &reordered, &movedChildren, removed)
    var readoutRoutes = Set<UInt32>()
    captureFoldPaint(self, enabled: prevAnim && !whole)
    // A new, moved, or re-parented node has no starting frame to join.
    let joins =
      prevAnim && (publishesLayout(self) || joinsFieldResize(self)) && !whole && !navChanged
    var arriving = Set<UInt32>()
    if joins {
      var pending = movedChildren + replaced.flatMap { snapshot.children($0) }
      while let id = pending.popLast() {
        if arriving.insert(id).inserted && views[id] == nil { pending += snapshot.children(id) }
      }
    }
    #if COLOUR_SCOPES
      var created: [UInt32] = []
      let trackViews = appliesScopes || trackReadouts || tracksFieldSwaps(self)
    #else
      let trackViews = trackReadouts || tracksFieldSwaps(self)
    #endif
    // A lower paint rank can flatten a wrapper. Detaching it before its children
    // move within the window makes UIKit resign the first responder.
    #if APPEARANCE
      var wrappers: [(UInt32, UIView)] = []
    #endif
    for id in touched {
      let gated = gates.contains(id)
      #if SCROLL || NOTES || CAPTURED_CLOCK
        // A removal can change the name of a row, but not an empty box.
        if stableTree && !gated && translated.contains(id) && (removed.isEmpty || emptyBox(id)) {
          continue
        }
      #endif
      let prev = trackViews ? views[id] : nil
      let border = whole ? 0 : scrollBorder(views[id])
      joining(joins && !arriving.contains(id)) {
        update(id, skipAccess: gated, pool: tabs.canPool(id)) { view in
          #if APPEARANCE
            guard !view.subviews.isEmpty else { return false }
            wrappers.append((id, view))
            return true
          #else
            return false
          #endif
        } onViewSwap: {
          guard !whole else { return }
          gates.insert(id)
          geometry.append(id)
          replaced.append(id)
        }
      }
      if border != (whole ? 0 : scrollBorder(views[id])) {
        geometry.append(id)
        geometry += snapshot.children(id)
      }
      #if COLOUR_SCOPES
        // A native menu prepared during presentation is still waiting for its first placement.
        if appliesScopes, let view = views[id],
          view !== prev
            || (nativeViewType(self) != nil && view.superview == nil
              && snapshot.node(id)?.kind == SceneKind.nativeview.rawValue)
        {
          created.append(id)
        }
      #endif
      guard trackViews, views[id] !== prev else { continue }
      finishFieldSwap(self, prev, id, &gates, &geometry, &replaced)
      if trackReadouts, let route = chromeReadoutRoute(self, id, snapshot) {
        readoutRoutes.insert(route)
        gates.insert(id)
      }
    }
    #if NAVIGATION
      let activeEntries = navChanged ? presentedEntries(snapshot.entries) : []
      let entryGeometry =
        entryRoots + activeEntries.filter { whole || outlets.contains($0.outlet) }.map(\.node)
      geometry += entryGeometry
      let entryScope = switchesTab ? [] : entryGeometry
    #else
      let entryScope: [UInt32] = []
    #endif
    let replacedSet = Set(replaced)
    var frames = whole ? snapshot.all : []
    var frameSet = Set(frames)
    if !whole {
      var pending = Array(geometry.reversed())
      while let id = pending.popLast() {
        guard frameSet.insert(id).inserted else { continue }
        frames.append(id)
        #if NAVIGATION
          // Another page or another width can have another bar. What stands beside it follows.
          if let page = entryByNode[id] {
            pending += snapshot.children(page.outlet).filter { entryByNode[$0] == nil }
          }
        #endif
        // A retained view moves its children with it.
        if views[id] == nil || replacedSet.contains(id) {
          pending.append(contentsOf: snapshot.children(id).reversed())
        }
      }
      // Updating a recycled label can replace its view and break the pair.
      let pairedChildSet = recycledPairedChildren(recycle, snapshot)
      let unpaired =
        pairedChildSet.isEmpty ? replaced : replaced.filter { !pairedChildSet.contains($0) }
      containers.formUnion((unpaired + reordered + entryScope).compactMap(containerID))
    }
    var (ordered, tailOrdered) = ([UInt32](), [UInt32]())
    updateSlotHeights(self, revision)
    var stacked = Set<Int64>()
    #if APPEARANCE
      if whole || !containers.isEmpty {
        stacked = preparePaintOrder(snapshot, changed: whole ? nil : containers)
      }
    #endif
    if !whole && !containers.isEmpty {
      var dirtyDirect = [UInt32: Set<UInt32>]()
      for id in replaced + movedChildren + viewlessReordered {
        var (cur, at) = (id, snapshot.parent(id))
        while at >= 0 {
          if views[UInt32(at)] != nil {
            if containers.contains(at) { dirtyDirect[UInt32(at), default: []].insert(cur) }
            break
          }
          (cur, at) = (UInt32(at), snapshot.parent(at))
        }
      }
      func expand(_ roots: [UInt32], into out: inout [UInt32]) {
        var pending = Array(roots.reversed())
        while let id = pending.popLast() {
          out.append(id)
          if views[id] == nil { pending.append(contentsOf: snapshot.children(id).reversed()) }
        }
      }
      for c in containers {
        guard c >= 0 else {
          expand(newRoots, into: &ordered)
          continue
        }
        let cid = UInt32(c)
        noteRasterContainer(self, cid)
        let kids = paintChildren(cid, in: snapshot)
        if !stacked.contains(c), let old = oldChildren[cid], !kids.isEmpty {
          let dirty = dirtyDirect[cid] ?? []
          let pos = Dictionary(
            uniqueKeysWithValues: old.enumerated().map { ($0.element, $0.offset) })
          var (k, last, m, next) = (0, -1, kids.count, old.count)
          while k < kids.count && !dirty.contains(kids[k]), let p = pos[kids[k]], p > last {
            (k, last) = (k + 1, p)
          }
          if k == kids.count { continue }
          while m > 0 && !dirty.contains(kids[m - 1]), let p = pos[kids[m - 1]], p < next {
            (m, next) = (m - 1, p)
          }
          if k > 0 && kids.count - k <= m {
            expand(Array(kids[k...]), into: &tailOrdered)
            continue
          }
        }
        expand(kids, into: &ordered)
      }
    }
    // A full mount already visits every node through frames.
    let orderSet = whole ? frameSet : Set(ordered)
    let tailSet = Set(tailOrdered)
    #if SCROLL || NOTES
      #if VIEWPORT && SCROLL
        var positions: [UInt32: ViewportScrollInsets.Position] = [:]
        let followCaret = followVisibleCaret(in: self, framing: frameSet)
      #else
        let followCaret: (() -> Void)? = nil
      #endif
      let placeField = placeFieldAgain(in: self, framing: frameSet)
      func resizeScroll(_ scroll: UIScrollView, _ id: UInt32, _ size: CGSize) {
        // Under `display: none` a scroll view has no box. Its extent stays, and so its place.
        guard scroll.contentSize != size, scroll.bounds.size != .zero, !zoomOwnsExtent(scroll)
        else { return }
        #if VIEWPORT && SCROLL
          if positions[id] == nil, scrollInsets.cover || usesScrollPadding(self) {
            positions[id] = .init(scroll, sameChildren: oldChildren[id] == nil)
          }
        #endif
        scroll.contentSize = size
      }
      rememberPhotoZoom(self, frameSet)
      preGrowScrollExtents(
        revision.scroll_extents, frameSet: frameSet, scrolls: &scrolls, resize: resizeScroll)
    #endif
    var nativeParentChanged = false
    applyFoldLayout(self, enabled: prevAnim && !whole, frames: frames, replaced: replacedSet) {
      orderIndex = [:]
      orderKeeps.removeAll(keepingCapacity: true)
      var (lastView, lastLayer) = ([ObjectIdentifier: UIView](), [ObjectIdentifier: CALayer]())
      for id in mountOrder(
        movingMountRoots(self, ordered + tailOrdered + frames, moving, !movedRoots.isEmpty))
      where frameSet.contains(id) || orderSet.contains(id) || tailSet.contains(id) {
        let framing = frameSet.contains(id)
        #if SCROLL || NOTES
          let mounting = views[id]
          let previousParent = mounting?.superview
          let port = mounting as? UIScrollView
          #if VIEWPORT && SCROLL
            if framing, let port { recordScrollFrame(id, port, &positions) }
          #endif
          if let port, !(port is UITextView) { scrolls.insert(id) }
          if let scroll = scrollPort(previousParent) { scrolls.insert(UInt32(scroll.tag)) }
        #endif
        #if NAVIGATION && NATIVE_HINTS
          if !whole, case let at = entryByNode[id]?.outlet ?? id,
            orderSet.contains(at) || tailSet.contains(at),
            let outlet = navigation[at]?.view, let parent = outlet.superview, parent !== views[at]
          {
            worked("ordered", id)
            parent.bringSubviewToFront(outlet)
            self.reordered(parent)
            // The navigation controller owns this view. The scene's view index
            // cannot use it to decide which siblings are already in order.
            let key = ObjectIdentifier(parent)
            orderKeeps[key] = []
            lastView[key] = outlet
            lastLayer[key] = outlet.layer
          }
        #endif
        let nativeBefore = views[id].flatMap {
          affectsNativeRootScroll(self, $0) ? $0.superview : nil
        }
        let mountedTarget = self.joining(joins && !arriving.contains(id)) {
          self.mount(
            id, ordering: orderSet.contains(id), tail: tailSet.contains(id),
            framing: framing, lastView: &lastView, lastLayer: &lastLayer)
        }
        if !nativeParentChanged, let mountedView = views[id],
          affectsNativeRootScroll(self, mountedView),
          mountedView.superview !== nativeBefore
        {
          nativeParentChanged = true
        }
        #if SCROLL && VIEWPORT && NAV_CHROME
          // A reparented group carries its lists without remounting them.
          if !checkScrollRoutes, previousParent !== mountedTarget, let mounting,
            !replacedSet.contains(id), mounting.superview !== previousParent
          {
            checkScrollRoutes = true
          }
        #endif
        #if ACCESSIBILITY_HIDDEN
          worked("hidden-visit", id)
          projectHidden(id, nil)
        #endif
        #if SCROLL || NOTES
          if let owner = scrollPort(mountedTarget).map({ UInt32($0.tag) }) ?? scrollAncestor(id) {
            scrolls.insert(owner)
          }
        #endif
      }
      orderIndex = nil
      orderKeeps.removeAll(keepingCapacity: true)
    }
    #if APPEARANCE
      for (id, view) in wrappers {
        removeEmptyMaterial(from: view)
        detachView(id, view, pool: view.subviews.isEmpty && tabs.canPool(id))
      }
    #endif
    #if SCROLL || NOTES
      syncScrollExtents(&scrolls, removals: removals, snapshot: snapshot) {
        resizeScroll($0, $1, listSizeHook(self, $0, $1, $2))
      }
      joining(joins) {
        leftward.restore(self, snapshot) { id, scroll in
          #if VIEWPORT && SCROLL
            positions[id] = positions[id].map { .init(horizontal: .init(scroll), vertical: $0) }
          #endif
        }
      }
      syncListSelection(self, touched, ancestors)
    #endif
    let movedSubtrees = snapshot.subtree(movedChildren)
    #if ACCESSIBILITY_HIDDEN
      if !whole { projectUnmountedHidden() }
      gates.formUnion(movedSubtrees)
    #else
      gates.formUnion(
        movedSubtrees.filter {
          views[$0]?.accessibilityElementsHidden
            != (chromeReadoutInert(self, $0, snapshot) ?? snapshot.inert($0))
        })
    #endif
    #if AUTHORED_INERT
      let (inertNodes, effectiveInert, inputInert) = inertGateProjection(snapshot, inertRoots)
      if !inertNodes.isEmpty { gates.formUnion(inertNodes) }
    #else
      let (inertNodes, effectiveInert, inputInert) = ([UInt32](), snapshot.inert, snapshot.inert)
    #endif
    if whole { gates = Set(snapshot.all) } else { includeScanButtons(&gates, snapshot) }
    #if NAVIGATION
      if !navigation.isEmpty {
        let navContainer =
          !containers.isEmpty
          && navigation.values.contains {
            guard let p = $0.view.superview else { return true }
            return containers.contains(p === self ? -1 : Int64(p.tag))
          }
        let needsLayout = navChanged || navContainer || !frameSet.isDisjoint(with: navigation.keys)
        #if ROUTED_PAINT
          let changed = Set(geometry + removed + reordered + fillChanges)
          let affected =
            changed.isEmpty
            ? outlets
            : outlets.union(
              navigationAncestors.compactMap { $0.value.isDisjoint(with: changed) ? nil : $0.key })
          if needsLayout || !affected.isEmpty {
            if whole {
              navigationAncestors.removeAll()
            } else {
              affected.forEach { navigationAncestors[$0] = nil }
            }
            joining(joins) { layoutEntries() }
          }
        #else
          if needsLayout { joining(joins) { layoutEntries() } }
        #endif
      }
    #endif
    applyInputGates(gates, snapshot, effectiveInert, inputInert, projectHidden)
    #if NAV_CHROME
      let paneBarChanged = joining(joins) {
        syncArrangements(self, revision, moved: navChanged) {
          syncRouteBarSettings(self, revision, navChanged)
        }
      }
      let coverage =
        whole
        ? Set(views.keys)
        : Set(replaced + revision.covered.map(\.node) + removedNodes(.covered))
      let nativeScrollChanged =
        nativeScrollRemoved || nativeParentChanged
        || (nativeViewType(self) != nil
          && (touched.contains { snapshot.node($0)?.kind == SceneKind.nativeview.rawValue }
            || removals.contains { $0.table == SceneTable.nativeviewdata.rawValue }))
      let chromeChanged =
        paneBarChanged || navChanged || !replaced.isEmpty || !revision.chrome.isEmpty
        || nativeScrollChanged
        || removals.contains { $0.table == SceneTable.chrome.rawValue }
      itemRoutes.formUnion(readoutRoutes)
      // A wrapper can change groups, or the name of a tab list, without changing any button row.
      if !chromeChanged,
        !reordered.isEmpty || !revision.roles.isEmpty || !revision.labels.isEmpty
          || removals.contains(where: {
            $0.table == SceneTable.authored.rawValue || $0.table == SceneTable.label.rawValue
          })
      {
        for route in ancestors where entryByNode[route] != nil {
          if let header = chrome(route)?.header, header != 0,
            touched.contains(header) || ancestors.contains(header)
          {
            itemRoutes.insert(route)
          }
        }
      }
      applyNavigationChrome(
        changed: chromeChanged, coverage: coverage, itemRoutes: itemRoutes, gates: gates,
        nodesRemoved: !removed.isEmpty, touched: touched, ancestors: ancestors)
      syncScrollEdgeBars(self, revision, chromeChanged || !reordered.isEmpty || !removed.isEmpty)
      #if SCROLL && VIEWPORT
        for (id, list, position) in barReaders where views[id] === list {
          restoreBarReader(list, position)
        }
      #endif
      let titleCoverageChanged = chromeChanged || !coverage.isEmpty
    #else
      joining(joins) { syncArrangements(self, revision) }
      let titleCoverageChanged = false
    #endif
    // Selecting the bar's scroll view can supply both native insets. Only
    // add missing clearance after selection, then resolve explicit positions.
    #if VIEWPORT
      let cover = viewportCover
      #if SCROLL
        #if NAV_CHROME
          applyScrollInsets(
            cover: cover, barChanges: insetBarChanges, positions: positions,
            checkRoutes: checkScrollRoutes)
        #else
          applyScrollInsets(cover: cover, barChanges: [], positions: positions)
        #endif
      #endif
    #endif
    #if SCROLL || NOTES
      for reader in resizedReaders.values { reader.restore(in: self) }
      for reader in readers { reader.restore(in: self) }
      followCaret?()
      placeField?()
    #endif
    #if VIEWPORT
      applyViewportFit(cover: cover, revision: revision)
    #endif
    refreshFitDetents(self, frameSet, touched)
    applyNativeAppearances(touched, gates)
    bindGrids(self, touched, ancestors, gates, oldGroups)
    applyRadioGroups(
      self, snapshot, whole, removed,
      whole ? gates : touched.union(gates).union(frameSet).union(orderSet).union(tailSet))
    updateDocumentTitle(
      contextChanged: whole || rootsChanged || !reordered.isEmpty || !inertNodes.isEmpty
        || titleCoverageChanged,
      revision: revision)
    #if COLOUR_SCOPES
      if let reparented {
        presentColourScopes(
          revision, mounted: created + replaced + reparented + movedRoots + entryScope)
      }
    #endif
    #if APPEARANCE
      groupedLines.apply(self, snapshot, touched, ancestors, revision)
      let rootChanged =
        newRoots.first.map { touched.contains($0) || frameSet.contains($0) } ?? false
      if rootsChanged || rootChanged { updateViewportGround() }
      #if SCROLL || NOTES
        // UIKit moves the pinned range through bounds and adjusted insets on a resize.
        let frameTables: UInt64 =
          (1 << SceneTable.node.rawValue) | (1 << SceneTable.cliprect.rawValue)
        let onlyScrollFrames =
          header.tables != 0 && header.tables & ~frameTables == 0 && removals.isEmpty
          && stableTree && replaced.isEmpty && reordered.isEmpty
          && touched.isSubset(of: scrolls) && frameSet.isSubset(of: scrolls)
        if !onlyScrollFrames { applySectionHeaders(self, snapshot, scrolls, touched) }
      #endif
    #endif
    announceModal()
    resignHiddenEditor(self, snapshot, touched)
    #if ALERTS
      dialogues.refresh(
        replaced: Set(generations), reframed: frameSet, animated: prevAnim && !whole)
    #endif
    #if STATUS_ANNOUNCEMENTS
      postStatus(inertNodes)
    #endif
    #if ROUTED_PAINT && OBSERVATION && DEVELOPMENT && !RESIDENT
      observePaintCommit()
    #endif
    syncReorderScene()
    syncTabBarHostHook(self)
    settleLinkedHosts(
      self, revision, snapshot, touched.union(gates), frameSet.union(scrolls), prevAnim && !whole)
    slideRows(self, rowMoves)
    refreshNativeFrames(self, whole, displayChanges, movedSubtrees)
    #if SCROLL || NOTES
      joining(joins) { rests.restore(self, snapshot) }
    #endif
    syncStatusBarPorts(
      self,
      whole || titleCoverageChanged || !touched.isEmpty || !movedChildren.isEmpty
        || !revision.scroll_extents.isEmpty
        || frameSet.contains { views[$0] is UIScrollView })
    writes.apply(to: self)
    noteSnapStarts(self, snapshot, revision)
    #if REPORTS && SCROLL
      recordMountedScrollOrigins(scrolls)
    #endif
    refreshButtonMenus(self)
    settleRoundedClips(self, touched, ancestors, frameSet, revision)
    refreshKeyboardLook(self, frameSet)
    return autofocus
  }

  private func emptyBox(_ id: UInt32) -> Bool {
    guard let view = views[id], type(of: view) == PlatformBox.self else { return false }
    return snapshot?.children(id).isEmpty == true && !accessCustom.contains(id)
  }

  private func collectAutofocus<T>(_ node: T, replacing old: T?, into ids: inout [UInt32]) {}
}
private func orderMaterialMounts(
  _: some UIView, _: Revision, _: inout [UInt32: [UInt32]], _: inout Bool
) -> Set<Int64> { [] }
@inline(__always) private func glassUnionContainer<T: UIView>(_ view: T) -> T { view }
private func noteGlassContainerMove<T>(_: T, _: UInt32, _: inout Bool) {}
private func noteMountMove(_: some UIView, _: UInt32, _: Int64, _: inout Bool) {}
private func movingMountRoots(_: some UIView, _ ids: [UInt32], _: Bool, _: Bool) -> [UInt32] {
  ids
}
private func noteRasterContainer(_: some UIView, _: UInt32) {}
private func prepareRowRasterApply(
  _: some UIView, _: Snapshot, _: inout Set<UInt32>, _: inout Set<UInt32>, _: inout [UInt32],
  _: inout [UInt32], _: inout [UInt32], _: inout [UInt32], _: [UInt32]
) {}
private func zoomOwnsExtent(_: some UIScrollView) -> Bool { false }
private func rememberPhotoZoom(_: some UIView, _: Set<UInt32>) {}
private func settleLinkedHosts(
  _: some UIView, _: Revision, _: Snapshot, _: @autoclosure () -> Set<UInt32>,
  _: @autoclosure () -> Set<UInt32>, _: Bool
) {}
func applyTextAreaGate(_: some UIView, _: UIView, enabled: Bool, node: ExactSceneNode) {}
@inline(__always) private func holdLeavingField<T>(_: T, _: Bool, _: [UInt32], _: [UInt32]) {}
func nativeViewType(_: some UIView) -> UIView.Type? { nil }
@MainActor func liftPreview(_: some UIView, _: UInt32, _: NSObject) {}
private func nativeViewAnimations(_: some UIView, _: Bool) {}
func hatchBindingLost(_: some UIView, _: UInt32, _: UIView) -> Bool { false }
private func affectsNativeRootScroll(_: some UIView, _: UIView) -> Bool { false }
private func removeEmptyMaterial<T>(from _: T) {}
private func syncTabBarHostHook(_: some UIView) {}
private func chromeReadoutsEnabled<T>(_: T) -> Bool { false }
private func chromeReadoutRoute<T>(_: T, _: UInt32, _: Snapshot) -> UInt32? {
  nil
}
private func chromeReadoutInert<T>(_: T, _: UInt32, _: Snapshot) -> Bool? { nil }
private func addTextBoxFrames(_: some UIView, _: SceneRevision, _: inout [UInt32]) {}
private func paragraphOwner(_: some UIView, _: UInt32) -> Bool { false }
private func applyRadioGroups(
  _: some UIView, _: Snapshot, _: Bool, _: [UInt32], _: @autoclosure () -> Set<UInt32>
) {}
@inline(__always) private func beginMotionUpdate(_: some UIView, _: SceneRevision) -> () -> Void {
  {}
}

private func applyTransformOnlyHook(_: some UIView, _: SceneRevision, _: UInt64, _: Bool) -> Bool {
  false
}
private func raisedNodes<T>(_: some UIView, _: SceneRevision, _ ids: T) -> T { ids }
@inline(__always) private func withTitleChanges<T>(_ ids: T, _: Revision) -> T { ids }
private func syncSharedElements(_: some UIView, applying: Bool) {}
private func applyRouteSources(_: some UIView, _: SceneRevision) {}
private func applyRouteMotions(_: some UIView, _: Revision) {}
private func listSizeHook(_: some UIView, _: UIScrollView, _: UInt32, _ size: CGSize) -> CGSize {
  size
}
@inline(__always) private func captureRowMoves<T: UIView, R>(_: T, _: R, whole _: Bool)
  -> [Never]
{ [] }
@inline(__always) private func slideRows<T: UIView, M>(_: T, _: M) {}
private func captureListPlacementsHook<T: UIView, R>(_: T, _: R) {}
private func noteListPlacementsHook<T: UIView, R>(_: T, _: R) {}
@inline(__always) func reapplyMotionTransformsHook<T: UIView>(_: T, _: SceneRevision) {}
private func refreshFitDetents(_: some UIView, _: Set<UInt32>, _: Set<UInt32>) {}
@inline(__always) func publishShownInputs<T>(_: T, _: UnsafeMutableRawPointer?) {}
private func retainDepartingDialogLayers(_: some UIView, replaced _: [UInt32], animated _: Bool) {}
private func applyKeySurface(_: some UIView, _: UIView, _: ExactSceneNode, enabled _: Bool) {}
private func applyTextSelection(_: some UIView, _: UInt32, _: UIView, _: Bool) {}
private func refreshTextSelection(_: some UIView) {}
private func isWheelSelect(_: some UIView) -> Bool { false }
private func gateSearchTokens(_: some UIView, _: UInt32, _: UIView) -> Bool { false }
private func isSearchSegments(_: some UIView) -> Bool { false }
private func tracksFieldSwaps(_: some UIView) -> Bool { false }
private func finishFieldSwap(
  _: some UIView, _: UIView?, _: UInt32, _: inout Set<UInt32>, _: inout [UInt32], _: inout [UInt32]
) {}
private func scrollBorder<T>(_: T?) -> CGFloat { 0 }
private func syncRouteBarSettings(_: some UIView, _: Revision, _: Bool) {}
private func syncScrollEdgeBars(_: some UIView, _: Revision, _: Bool) {}
private func syncArrangements(_: some UIView, _: Revision) {}
private func syncArrangements(_: some UIView, _: Revision, moved: Bool, routeBars: () -> Void)
  -> Bool
{
  routeBars()
  return false
}
private func syncControllerMargins(_: some UIView, _: Revision, _: Bool) {}
private func followVisibleCaret(in _: some UIView, framing _: Set<UInt32>) -> (() -> Void)? { nil }
private func placeFieldAgain(in _: some UIView, framing _: Set<UInt32>) -> (() -> Void)? { nil }
@MainActor private func captureFoldPaint(_: some UIView, enabled: Bool) {}
@MainActor @inline(__always)
private func applyFoldLayout<T: UIView>(
  _: T, enabled: Bool, frames: [UInt32], replaced: Set<UInt32>, layout: () -> Void
) { layout() }

private func cullAfterApply(_: some UIView) {}
@inline(__always) private func joinsFieldResize(_: some UIView) -> Bool { false }
private func publishesLayout(_: some UIView) -> Bool { false }
private func resignHiddenEditor(_: some UIView, _: Snapshot, _: Set<UInt32>) {}
@inline(__always) private func nativeDisplayChanges(
  _: some UIView, _: Snapshot, _: Revision, _: [UInt32]
) -> [UInt32] { [] }
@inline(__always) private func refreshNativeFrames(
  _: some UIView, _: Bool, _: [UInt32], _: [UInt32]
) {}
private func syncListSelection(_: some UIView, _: Set<UInt32>, _: Set<UInt32>) {}
/// An app with `lang` links the concrete overload.
private func withLanguages<T>(_ nodes: T, _: some SceneRevision) -> T { nodes }

@inline(__always) private func refreshSuggestions<T>(_: T) {}
@inline(__always) private func syncStatusBarPorts(_: some UIView, _: @autoclosure () -> Bool) {}

@inline(__always) private func captureLabels(_: some UIView, _: Snapshot, _: Bool) -> (() -> Void)?
{
  nil
}
@inline(__always) private func noteSnapStarts<T>(_: T, _: Snapshot, _: Revision) {}

@inline(__always) private func beginMotionResults(_: some UIView) {}

@inline(__always) private func updateSlotHeights<T>(_: T, _: Revision) {}

@inline(__always) private func settleRoundedClips(
  _: some UIView, _: Set<UInt32>, _: Set<UInt32>, _: Set<UInt32>, _: Revision?
) {}

@inline(__always) private func withImageArrivals<T>(_ nodes: [UInt32], _: T) -> [UInt32] { nodes }
@inline(__always) private func includeUnderlinedText<T>(_: inout T, _: Snapshot) {}
@inline(__always) private func withLineInks<T>(_ nodes: T, _: some SceneRevision) -> T { nodes }
@inline(__always) private func withPlatformPaint<T>(_ nodes: T, _: some SceneRevision) -> T {
  nodes
}
@inline(__always) private func groupChanges<T>(_: T, _: Revision) -> Never? { nil }
@inline(__always) private func bindGrids<T, U>(_: T, _: U, _: U, _: U, _: Never?) {}

@MainActor private func retireKeyboardLook<T>(_: T, _: Snapshot) {}
@MainActor private func refreshKeyboardLook<T>(_: T, _: Set<UInt32>) {}

private struct UnrestrictedReuse {
  func pairs<T>(_ plan: T, in _: Snapshot) -> T { plan }
  func canPool(_: UInt32) -> Bool { true }
  func changed(in _: Snapshot) -> [UInt32] { [] }
}

private func captureTabReuse(
  _: some UIView, _: Snapshot, _: Revision, _: [UInt32], _: [UInt32], _: [UInt32], _: [UInt32]
) -> UnrestrictedReuse { UnrestrictedReuse() }
