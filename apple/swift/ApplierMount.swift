import UIKit

extension SessionView {
  #if APPEARANCE
    private func finishMount(_ id: UInt32, ordering: Bool, framing: Bool) {
      // Updates may precede their parent. At mount all view boundaries
      // are known, including a wrapper that just changed tier or rank.
      if ordering, let snapshot { applyPaintOrder(id, snapshot) }
      mountBoxShadowHook(self, id)
      if framing { mountLeafClip(self, id) }
      if framing { syncTransformHook(self, id) }
    }
  #else
    func paintChildren(_ id: UInt32, in snapshot: Snapshot) -> [UInt32] { snapshot.children(id) }
    private func finishMount(_: UInt32, ordering: Bool, framing: Bool) {}
  #endif
  func remove(_ id: UInt32, pool: Bool = true) {
    retireAccess(id)
    removePresentation(id, pool: pool)
  }
  func detachView(_ id: UInt32, _ view: UIView, pool: Bool = true) {
    let reusable = pool && !insideTabList(snapshot, id)
    if !reusable || chromeOwnsReadoutView(self, id, view) || !poolRemovedView(id, view) {
      view.removeFromSuperview()
    }
  }
  private func removePresentation(
    _ id: UInt32, pool: Bool = true, hold: (UIView) -> Bool = { _ in false }
  ) {
    prepareExitMotionHook(self, id)
    #if IMAGES
      #if !(NAVIGATION || ALERTS)
        (views[id] as? SceneImageView)?.cancelImage()
      #endif
      pendingImageSizes.removeValue(forKey: id)
    #endif
    #if FIELD
      #if ALERTS
        adoptedPromptFields.remove(id)
      #endif
      if let input = views[id] as? TextInputView { retireField(id, input) }
    #endif
    accessCustom.remove(id)
    #if NAVIGATION || ALERTS
      let departing = views[id].map { retireNavigationView($0) } ?? false
    #else
      let departing = false
    #endif
    var detach = false
    if let view = views[id] {
      let removable = !departing && !nativeSearchField(view)
      let held = removable && (keepsLeavingField(self, view) || hold(view))
      detach = removable && !held
      containerAccess.remove(ObjectIdentifier(view))
      bindSpringLink(self, view, nil)
      bindDragLink(self, view, nil)
      bindLinkMenu(self, view, nil)
      bindButtonMenu(self, view, nil)
      detachGestureBridge(id)
      retireTextSelection(self, view)
      retireStatusBarPort(self, view)
      retireLinkedView(self, id, view, departing: departing, held: held)
      worked("removed", id)
    }
    retireMotionHook(self, id)
    let view = views.removeValue(forKey: id)
    #if REPORTS
      if view is UIScrollView { reports.retire(id) }
    #endif
    if let view { retireRefreshHook(self, id, view, departing) }
    #if SCROLL && VIEWPORT
      retireScrollInset(id, view, keepingDisplay: departing)
    #endif
    retireScrollEdgeHook(self, id, view, departing)
    if let view, detach { detachView(id, view, pool: pool) }
    if let view { retireHatch(self, view) }
    #if APPEARANCE
      groupedLines.retire(id, departing)
      if let layer = layers.removeValue(forKey: id) {
        paintCache.removeValue(forKey: ObjectIdentifier(layer))
        if !keepsDepartingAttachment(layer) { poolRemovedLayer(layer) }
      }
      retireBoxShadowHook(self, id)
    #endif
  }
  // UILabel derives its own name only from directly rendered text. A text
  // container can instead take its name from descendants in the scene.
  private func namesItself(_ node: ExactSceneNode, _ snapshot: Snapshot) -> Bool {
    guard node.children_count == 0 else { return false }
    var count = 0
    _ = exact_snapshot_text(snapshot.raw, node.node, &count)
    return count > 0
  }
  func syncAccess(
    _ view: UIView, _ id: UInt32, _ n: ExactSceneNode, _ s: Snapshot, inert: Bool? = nil
  ) {
    let role = s.role(id)
    let disabled = n.flags & SceneFlag.disabled != 0 || scanDisabled(self, id, view)
    let hasLabel = exact_snapshot_row(s.raw, SceneTable.label.rawValue, UInt64(id)) != nil
    if !accessCustom.contains(id) && !disabled && !(inert ?? s.inert(id)) && !hasLabel
      && exact_snapshot_row(s.raw, SceneTable.authored.rawValue, UInt64(id)) == nil
      && ((role == .text && view is UILabel && namesItself(n, s))
        || (role == .none && !(view is UILabel) && !(view is UIImageView)
          && !(view is UIProgressView) && !(view is UIActivityIndicatorView)))
    {
      return
    }
    accessCustom.insert(id)
    if hasLabel || !paragraphOwner(self, id) || role == .none {
      view.accessibilityLabel =
        (role == .none || role == .list || role == .listitem) && !hasLabel ? "" : s.name(id)
    } else if view is UIControl {
      nameInlineControl(self, id)
    }
    setSceneTraits(self, view, role.traits(for: n.kind).union(disabled ? .notEnabled : []))
    if !(view is UIImageView) && !isVideoViewHook(self, view) && !isNativeViewHook(self, view) {
      view.isAccessibilityElement = role != .none && role != .list && role != .listitem
    }
    if n.kind != SceneKind.field.rawValue { applyControlHint(view, n, s) }
    presentAccess(view, id, inert: inert)
    applySidebarSelection(self, view)
    if isSystemPicker(self, view) {
      view.isAccessibilityElement = true
      view.accessibilityTraits.insert(.button)
    }
  }
  func presentationTier(_ n: ExactSceneNode, _ snapshot: Snapshot) -> SceneTier {
    if templateScale(snapshot, n.node) != nil { return .view }
    if boxEdges(snapshot, n.node) != 0 || zoomChild(snapshot, n.node) { return .view }
    if needsTitleView(snapshot, n.node) || pointerView(snapshot, n.node) { return .view }
    if hasHoverLook(snapshot, n.node) { return .view }
    if contextView(self, n) || keySurfaceView(self, n) || sharesElement(self, n) { return .view }
    #if APPEARANCE && HOVER
      return n.flags & SceneFlag.nativeHover != 0 ? SceneTier.view : snapshot.tier(n)
    #elseif APPEARANCE
      return snapshot.tier(n)
    #else
      if hasControlLabel(self, n) { return .view }
      #if ALERTS
        return n.tier { $0 == .dialog && dialogues.row(n.node) != nil }
      #else
        return n.tier
      #endif
    #endif
  }
  func update(
    _ id: UInt32, skipAccess: Bool = false, pool: Bool = true,
    hold: (UIView) -> Bool = { _ in false },
    onViewSwap: () -> Void = {}
  ) {
    guard let snapshot = snapshot, let n = snapshot.node(id) else { return }
    if let editor = views[id], nativeSearchField(editor) {
      editor.accessibilityLabel = snapshot.name(id)
      editor.accessibilityIdentifier = testIdentifier(id)
      controlFace(id)
      hatchFace(self, id)
      return
    }
    worked("updated", id)
    applyViewlessHint(n, snapshot)
    switch presentationTier(n, snapshot) {
    case .nothing:
      removePresentation(id, pool: pool, hold: hold)
    case .layer:
      #if APPEARANCE
        if views[id] != nil { removePresentation(id, pool: pool, hold: hold) }
        let item = layers[id] ?? returningLayer(self, id) ?? takePooledLayer() ?? CALayer()
        suppressLayerActions(item)
        layers[id] = item
      #else
        preconditionFailure("UIKit layer tier needs its generated platform projection")
      #endif
    case .view:
      var type: UIView.Type =
        n.flags & SceneFlag.pressable != 0
        ? PlatformControl.self
        : n.flags & SceneFlag.scrolls != 0
          ? PlatformScroll.self
          : (n.kind == SceneKind.box.rawValue ? PlatformBox.self : PlatformLabel.self)
      if n.kind == SceneKind.canvas.rawValue { type = canvasViewType(id) ?? type }
      if n.kind == SceneKind.video.rawValue { type = videoViewType(self, id) ?? type }
      if n.kind == SceneKind.nativeview.rawValue { type = nativeViewType(self) ?? type }
      if n.kind == SceneKind.text.rawValue { type = tier2TextViewType(id) ?? type }
      type = selectedViewType(self, n) ?? type
      #if ACCESSIBILITY
        type = separatorViewType(self, id, type)
        type = progressType(n) ?? type
        if recreatesOnState(id) { remove(id, pool: pool) }
      #endif
      type = keySurfaceType(self, n, type)
      #if TYPOGRAPHY
        if n.kind == SceneKind.text.rawValue && type == PlatformLabel.self
          && !needsTypographyDraw(id) && !paragraphOwner(self, id)
        {
          type = PlainTypographyLabel.self
        }
        type = inlineTextType(self, n, type)
        type = textBoxType(self, id, type)
      #endif
      if n.kind == SceneKind.text.rawValue { type = selectableParagraphType(self, id, type) }
      type = foregroundTextType(self, id, type)
      if let held = views[id], Swift.type(of: held) != type || hatchBindingLost(self, id, held) {
        // A side row can change the view class without changing the node or its frame.
        onViewSwap()
        remove(id, pool: pool)
      }
      #if APPEARANCE
        if layers[id] != nil && views[id] == nil { removePresentation(id) }
      #endif
      let view: UIView
      if let held = views[id] {
        view = held
      } else {
        let returning = returningView(self, id, type)
        if returning == nil, !insideTabList(snapshot, id), let pooled = takePooledView(type) {
          (view, views[id], pooled.tag) = (pooled, pooled, Int(id))
          worked("created", id)
          if let identifier = testIdentifier(id) { view.accessibilityIdentifier = identifier }
        } else {
          view = returning ?? makeControlView(self, type) ?? type.init()
          if n.flags & SceneFlag.pressable != 0 && !isSystemPicker(self, view) {
            (view as? UIControl)?.addTarget(self, action: #selector(press), for: .touchUpInside)
          }
          installEditor(self, view)
          #if APPEARANCE
            (view as? SceneScroll)?.host = self
            (view as? SceneBox)?.host = self
            view.isOpaque = false
            if !(view is UILabel) && !(view is UIImageView) && !(view is SceneBox)
              && !(view is SceneScroll)
            {
              view.contentMode = .redraw
            }
          #endif
          #if REPORTS || SNAP
            if !(view is UITextView) { (view as? UIScrollView)?.delegate = self }
          #endif
          if let label = view as? UILabel { (label.numberOfLines, label.textColor) = (0, .label) }
          worked("created", id)
          if let identifier = testIdentifier(id) { view.accessibilityIdentifier = identifier }
          (views[id], view.tag) = (view, Int(id))
        }
      }
      registerStatusBarPort(self, view)
      applyBoxEdges(view, boxEdges(snapshot, id))
      applyViewMargins(self, view, id)
      bindFocusEffect(self, view, id)
      updateHover(view, n)
      bindSpringLink(self, view, n)
      bindDragLink(self, view, n)
      bindLinkMenu(self, view, n)
      if !fixedTextRoot(self) && !skipAccess { syncAccess(view, id, n, snapshot) }
    }
    style(id)
    if let label = views[id] as? UILabel { applyLabel(label, id) }
    applyForegroundBlur(self, id)
    controlFace(id)
    applyControlFace(self, id, n.kind)
    bindPressFeedback(self, id)
    #if !UNIFORM
      vectorFace(id)
    #endif
    hrefFace(id)
    gestureFace(id)
    imageFace(id)
    worldFace(id)
    glyphTextFace(id)
    syncLinkedFaces(self, id)
    if let view = views[id] { bindButtonMenu(self, view, n) }
    hatchFace(self, id)
    #if APPEARANCE
      if let layer = layers[id], views[id] == nil && layer.superlayer == nil { mount(id) }
    #endif
  }
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    guard let snapshot = snapshot, let n = snapshot.node(id) else { return nil }
    var (at, frame, parent) = (snapshot.parent(id), n.frame, Optional<UIView>.none)
    #if ALERTS
      if let target = dialogues.parent(id) {
        parent = target
        frame.origin = dialogues.dialogOrigin(id, frame)
      }
    #endif
    #if NAVIGATION
      func entryPlacement(_ node: UInt32) {
        guard let entry = entryByNode[node], let c = controllers[entry.visit] else { return }
        // The reported root already carries the controller's offset.
        let reported = acceptsOwner(self, entry.route)
        let rect: CGRect = reported ? .zero : entryContent(entry)
        if !reported && entry.column == 0 && entry.modal_group == 0 && node != entry.outlet {
          var ancestor = snapshot.parent(node)
          var origin = frame.origin
          while ancestor != Int64(entry.outlet), let box = snapshot.node(ancestor) {
            origin.x += CGFloat(box.x)
            origin.y += CGFloat(box.y)
            ancestor = snapshot.parent(ancestor)
          }
          if ancestor == Int64(entry.outlet) { frame.origin = origin }
        }
        (parent, frame.origin.x) = (c.view, frame.origin.x + rect.minX)
        frame.origin.y += rect.minY
      }
      // A navigation bar takes its height from the viewport. The app lays out what stands beside
      // the pages in what is left, so it starts there too.
      func besidePage(_ node: UInt32) {
        guard let outlet = viewportOutlet, snapshot.parent(node) == Int64(outlet),
          entryByNode[node] == nil
        else { return }
        let content = contentRect
        frame.origin.x += content.minX
        frame.origin.y += content.minY
      }
      if parent == nil { parent = arrangedParent(self, id) ?? resultParent(self, id) }
      if parent == nil { entryPlacement(id) }
      if parent == nil { besidePage(id) }
    #endif
    if parent == nil, let pane = sidebarParent(self, id) {
      parent = pane
      frame.origin = .zero
    }
    var anchor: Int64 = -1
    while !fixedTextRoot(self) && parent == nil && at >= 0 {
      if let view = views[UInt32(at)] {
        parent = view
        anchor = at
      } else if let pane = sidebarParent(self, UInt32(at)) {
        parent = pane
      } else {
        if let node = snapshot.node(at) {
          frame.origin = CGPoint(
            x: frame.origin.x + CGFloat(node.x), y: frame.origin.y + CGFloat(node.y))
        }
        #if NAVIGATION
          parent = arrangedParent(self, UInt32(at)) ?? resultParent(self, UInt32(at))
          if parent == nil { entryPlacement(UInt32(at)) }
          if parent == nil { besidePage(UInt32(at)) }
        #endif
      }
      at = snapshot.parent(at)
    }
    let resolved = glassUnionMount(
      self, id, parent.map { nativeSlot(self, id, $0, &frame) ?? mountTarget($0) } ?? self)
    var drawn = snapshot.pixelRect(frame, in: anchor)
    // Keep the paragraph offer intact. Rounding a label's width or height
    // down can wrap a word or hide a line that fit during measurement.
    if n.kind == SceneKind.text.rawValue { drawn.size = frame.size }
    let border = scrollBorder(parent)
    if border != 0 { drawn = drawn.offsetBy(dx: -border, dy: -border) }
    return (resolved, drawn)
  }
  @_transparent func mountTarget(_ parent: UIView) -> UIView {
    boxEdgeContent(materialMountTargetHook(self, parent))
  }
  func joining<T>(_ enabled: Bool, _ body: () -> T) -> T {
    let previous = joinsLayout
    joinsLayout = enabled
    defer { joinsLayout = previous }
    return body()
  }
  func mount(_ id: UInt32, ordering: Bool = true, framing: Bool = true) {
    var (lv, ll) = ([ObjectIdentifier: UIView](), [ObjectIdentifier: CALayer]())
    _ = mount(
      id, ordering: ordering, tail: false, framing: framing,
      lastView: &lv, lastLayer: &ll)
  }
  @discardableResult func mount(
    _ id: UInt32, ordering: Bool, tail: Bool, framing: Bool,
    lastView: inout [ObjectIdentifier: UIView], lastLayer: inout [ObjectIdentifier: CALayer]
  ) -> UIView? {
    if detachTemplate(self, id) {
      finishMount(id, ordering: true, framing: framing)
      return nil
    }
    let wasJoining = joinsLayout
    defer { joinsLayout = wasJoining }
    guard !skipSidebarMount(self, id), var (target, frame) = placement(id) else { return nil }
    if target.window == nil { joinsLayout = false }
    #if NAVIGATION
      // The app lays out its root without the bar. Its background still reaches the end.
      if id == viewportOutlet, entryByNode[id] == nil {
        let content = contentRect
        frame.size.width += bounds.width - content.width
        frame.size.height += bounds.height - content.height
      }
    #endif
    let key = ObjectIdentifier(target)
    var moved = false
    let view = views[id]
    if let view, view.superview !== target,
      target.isDescendant(of: view) || wouldCycle(view.layer, under: target.layer)
    {
      NSLog("Refusing to mount node \(id) inside itself")
      return nil
    }
    if framing { rememberPlacement(self, id, target.layer) }
    // Styling can precede placement on a new or recycled view.
    defer { if framing, let view { refreshGradient(view) } }
    if let object = view {
      #if ALERTS && FIELD
        if adoptedPromptFields.contains(id) { return target }
      #endif
      if nativeSearchField(object) { return target }
      if let snapshot, chromeOwnsReadoutView(self, id, object),
        chromeReadoutRoute(self, id, snapshot) != nil
      {
        return target
      }
      if mountTabBarAccessoryHook(self, id, object, frame, framing) { return target }
      let instantFrame = foldInstantFrame(self, id, object, target)
      if object.superview !== target { joinsLayout = false }
      // Insertion can call the native child's didMoveToWindow synchronously.
      var placed = false
      if framing {
        if instantFrame {
          UIView.performWithoutAnimation { placed = frameNewNativeView(self, object, frame) }
        } else {
          placed = frameNewNativeView(self, object, frame)
        }
      }
      // Frame the carried subtree, but let the inspector return it once
      // UIKit has attached the destination page to the window.
      #if NAVIGATION
        let held = object.superview === self && modals.holdsEditor(object, under: target)
      #else
        let held = false
      #endif
      if !held && ordering && !tail && !fixedTextRoot(self) {
        let (prev, prevL) = (previousView(lastView[key], in: target), lastLayer[key])
        let keeps = object.superview === target && orderIndex != nil ? keeping(target) : []
        if !keeps.contains(ObjectIdentifier(object.layer))
          && (!keeps.isEmpty || object.superview !== target
            || behind(object, prev, in: target, target.subviews)
            || (prevL != nil
              && behind(object.layer, prevL, in: target.layer, target.layer.sublayers ?? [])))
        {
          worked("parented", id)
          if let prev {
            target.insertSubview(object, aboveSubview: prev)
          } else {
            target.insertSubview(object, at: 0)
            refreshGradient(target)
          }
          if let prevL, prevL !== prev?.layer, prevL.superlayer === target.layer {
            target.layer.insertSublayer(object.layer, above: prevL)
          }
          reordered(target)
          moved = true
        }
        (lastView[key], lastLayer[key]) = (object, object.layer)
      } else if !held && (tail || object.superview !== target) {
        worked("parented", id)
        target.addSubview(object)
        reordered(target)
        moved = true
      }
      if framing {
        worked("framed", id)
        hideWithoutBox(self, object, id)
      }
      if framing && !placed {
        var backing = runFrame(object, labelFrame(self, id, object, frame))
        let scale = traitCollection.displayScale
        if object is UILabel, scale > 0 {
          // A fractional backing height resamples the glyph raster even
          // when the label's origin is on a pixel. Never lose a final line.
          backing.size.height = ceil(backing.height * scale) / scale
        }
        var resolved = stripBacking(object, scrollBacking(object, backing))
        #if APPEARANCE && SCROLL && NAV_CHROME
          if object is SceneScroll
            || (object is SceneBox && target is SceneContent && target.tag == object.tag)
          {
            resolved = titleBacking(id, target, resolved)
            // UIKit may still host the title inside a list moving below the bar.
            if object.frame.minY != resolved.minY, target is SceneContent,
              let page = target.next as? UIViewController,
              let bar = page.navigationController?.navigationBar, bar.prefersLargeTitles,
              let list = page.contentScrollView(for: .top),
              list === object || (object is SceneBox && list.isDescendant(of: object))
            {
              bar.setNeedsLayout()
            }
          }
        #endif
        withHatchFrame(self, id, object, resolved) {
          if instantFrame {
            UIView.performWithoutAnimation {
              cancelFoldAnimations(self, object.layer, verticalOnly: false)
              self.frameView(object, resolved)
              if object is UIControl || object is UIVisualEffectView {
                (object as? UIButton)?.updateConfiguration()
                object.layoutIfNeeded()
              }
            }
          } else {
            foldFrameView(self, id, object) {
              joinLayout(self) { self.frameView(object, resolved) }
            }
          }
        }
      }
      if object is UIScrollView { locateScrollInset(id, under: target) }
    }
    #if APPEARANCE
      if let layer = layers[id], !groupedPaint(self, id) {
        if wouldCycle(layer, under: target.layer) {
          NSLog("Refusing to mount paint for node \(id) inside itself")
          if view == nil { return nil }
        } else {
          if layer.superlayer !== target.layer { joinsLayout = false }
          stackLayer(
            layer, for: view, in: target, ordering: ordering, tail: tail,
            previous: &lastLayer[key], moved: &moved)
          frameLayer(layer, frame)
        }
      }
    #endif
    finishMount(id, ordering: ordering || tail || moved, framing: framing)
    return target
  }

  private func previousView<T>(_ view: UIView?, in _: T) -> UIView? { view }
}

func wouldCycle(_ layer: CALayer, under parent: CALayer) -> Bool {
  if layer.superlayer === parent { return false }
  var ancestor: CALayer? = parent
  while let current = ancestor {
    if current === layer { return true }
    ancestor = current.superlayer
  }
  return false
}

@inline(__always) private func needsTitleView<T>(_: T, _: UInt32) -> Bool { false }
@inline(__always) private func pointerView<T>(_: T, _: UInt32) -> Bool { false }
/// `ContextClick` replaces this for an app that handles `contextmenu`.
@inline(__always) private func contextView(_: some UIView, _: ExactSceneNode) -> Bool { false }
// Opt-in multiline textarea hooks (`LLP 1245.000` S2, `P9`); concrete `Links.swift`
// overloads outrank these only when the plan contains a `textarea`.
private func installEditor(_: some UIView, _: UIView) {}
private func videoViewType(_: some UIView, _: UInt32) -> UIView.Type? { nil }
private func syncLinkedFaces(_: some UIView, _: UInt32) {}
@inline(__always) private func keepsLeavingField(_: some UIView, _: UIView) -> Bool { false }
private func retireLinkedView(_: some UIView, _: UInt32, _: UIView, departing: Bool, held: Bool) {}
private func isVideoViewHook(_: some UIView, _: UIView) -> Bool { false }
private func hatchFace(_: some UIView, _: UInt32, replacing _: UIView? = nil) {}
private func withHatchFrame(
  _: some UIView, _: UInt32, _: UIView, _: CGRect, _ body: () -> Void
) { body() }
private func retireHatch(_: some UIView, _: UIView) {}
private func frameNewNativeView(_: some UIView, _: UIView, _: CGRect) -> Bool { false }
private func isNativeViewHook(_: some UIView, _: UIView) -> Bool { false }
private func materialMountTargetHook(_: some UIView, _ view: UIView) -> UIView { view }
private func boxEdges<T>(_: T, _: UInt32) -> UInt32 { 0 }
private func applyBoxEdges(_: some UIView, _: UInt32) {}
private func boxEdgeContent(_ view: some UIView) -> UIView { view }
private func mountTabBarAccessoryHook(_: some UIView, _: UInt32, _: UIView, _: CGRect, _: Bool)
  -> Bool
{ false }
private func nameInlineControl(_: some UIView, _: UInt32) {}
private func inlineTextType(_: some UIView, _: ExactSceneNode, _ type: UIView.Type) -> UIView.Type {
  type
}
private func chromeOwnsReadoutView<T>(_: T, _: UInt32, _: UIView) -> Bool {
  false
}
private func textBoxType(_: some UIView, _: UInt32, _ type: UIView.Type) -> UIView.Type { type }
private func labelFrame(_: some UIView, _: UInt32, _: UIView, _ f: CGRect) -> CGRect { f }
private func runFrame<T: UIView>(_: T, _ box: CGRect) -> CGRect { box }
private func retireBoxShadowHook(_: some UIView, _: UInt32) {}
private func mountBoxShadowHook(_: some UIView, _: UInt32) {}
private func hasControlLabel<T>(_: T, _: ExactSceneNode) -> Bool { false }
private func selectedViewType<T>(_: T, _: ExactSceneNode) -> UIView.Type? { nil }
private func applyControlFace<T>(_: T, _: UInt32, _: UInt32) {}
func refreshGradient(_: some UIView) {}
private func makeControlView(_: some UIView, _: UIView.Type) -> UIView? { nil }
private func bindPressFeedback(_: some UIView, _: UInt32) {}
private func sharesElement(_: some UIView, _: ExactSceneNode) -> Bool { false }
private func rememberPlacement(_: some UIView, _: UInt32, _: CALayer) {}
private func syncTransformHook(_: some UIView, _: UInt32) {}
private func retireScrollEdgeHook(_: some UIView, _: UInt32, _: UIView?, _: Bool) {}
private func retireRefreshHook(_: some UIView, _: UInt32, _: UIView, _: Bool) {}
private func prepareExitMotionHook(_: some UIView, _: UInt32) {}
private func retireMotionHook(_: some UIView, _: UInt32) {}
private func acceptsOwner(_: some UIView, _: UInt32) -> Bool { false }
private func separatorViewType(_: some UIView, _: UInt32, _ type: UIView.Type) -> UIView.Type {
  type
}
@inline(__always) private func keySurfaceView(_: some UIView, _: ExactSceneNode) -> Bool { false }
private func keySurfaceType(_: some UIView, _: ExactSceneNode, _ type: UIView.Type) -> UIView.Type {
  type
}
private func selectableParagraphType(_: some UIView, _: UInt32, _ type: UIView.Type) -> UIView.Type
{ type }
private func foregroundTextType(_: some UIView, _: UInt32, _ type: UIView.Type) -> UIView.Type {
  type
}
private func applyForegroundBlur(_: some UIView, _: UInt32) {}
private func retireTextSelection(_: some UIView, _: UIView) {}
@inline(__always) private func scanDisabled(_: some UIView, _: UInt32, _: UIView) -> Bool { false }
private func isSystemPicker(_: some UIView, _: UIView) -> Bool { false }
@MainActor @inline(__always)
private func setSceneTraits<T: UIView>(_: T, _ view: UIView, _ traits: UIAccessibilityTraits) {
  view.accessibilityTraits = traits
}
private func scrollBacking(_: some UIView, _ frame: CGRect) -> CGRect { frame }
private func stripBacking(_: some UIView, _ frame: CGRect) -> CGRect { frame }
private func arrangedParent(_: some UIView, _: UInt32) -> UIView? { nil }
@inline(__always) private func skipSidebarMount(_: some UIView, _: UInt32) -> Bool { false }
@inline(__always) private func applySidebarSelection(_: some UIView, _: UIView) {}
@inline(__always) private func sidebarParent(_: some UIView, _: UInt32) -> UIView? { nil }
private func applyViewMargins(_: some UIView, _: UIView, _: UInt32) {}
private func hideWithoutBox(_: some UIView, _: UIView, _: UInt32) {}
@MainActor @inline(__always)
private func foldFrameView<T: UIView>(_: T, _: UInt32, _: UIView, _ f: () -> Void) { f() }
@MainActor private func cancelFoldAnimations(_: some UIView, _: CALayer, verticalOnly: Bool) {}
@MainActor private func foldInstantFrame(_: some UIView, _: UInt32, _: UIView, _: UIView) -> Bool {
  false
}
private func joinLayout(_: some UIView, _ change: () -> Void) { change() }
private func fixedTextRoot(_: some UIView) -> Bool { false }
private func chromeReadoutRoute<T>(_: T, _: UInt32, _: Snapshot) -> UInt32? {
  nil
}
private func paragraphOwner(_: some UIView, _: UInt32) -> Bool { false }
private func scrollBorder<T>(_: T?) -> CGFloat { 0 }

@inline(__always) private func mountLeafClip(_: some UIView, _: UInt32) {}
@inline(__always) private func registerStatusBarPort(_: some UIView, _: UIView) {}
@inline(__always) private func retireStatusBarPort(_: some UIView, _: UIView) {}

private func zoomChild<T>(_: T, _: UInt32) -> Bool { false }

private func hasHoverLook<T>(_: T, _: UInt32) -> Bool { false }
@inline(__always) private func nativeSlot<T>(_: T, _: UInt32, _: UIView, _: inout CGRect) -> UIView?
{ nil }
@inline(__always) private func glassUnionMount<T>(_: T, _: UInt32, _ view: UIView) -> UIView {
  view
}

@inline(__always) private func templateScale<T>(_: T, _: UInt32) -> CGFloat? { nil }
@inline(__always) private func detachTemplate<T>(_: T, _: UInt32) -> Bool { false }

@MainActor private func bindFocusEffect<T>(_: T, _: UIView, _: UInt32) {}

@inline(__always) private func returningView(_: some UIView, _: UInt32, _: UIView.Type) -> UIView? {
  nil
}

@inline(__always) private func returningLayer(_: some UIView, _: UInt32) -> CALayer? { nil }

@inline(__always) private func insideTabList<T>(_: T?, _: UInt32) -> Bool { false }
