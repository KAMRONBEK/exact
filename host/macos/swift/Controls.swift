import AppKit
import QuartzCore

// FormControls supplies the overload for native group members.
@inline(__always) private func macGroupTabStop<T>(_: T) -> Bool { false }

extension NSControl {
  func setMacInert(_ inert: Bool) {
    if refusesFirstResponder != inert { refusesFirstResponder = inert }
    if inert, let window, window.firstResponder === self { window.makeFirstResponder(nil) }
  }

  /// AppKit leaves each control without text to the system's Keyboard Navigation setting.
  var isMacTabStop: Bool {
    (macKeyboardNavigation || macGroupTabStop(self)) && isEnabled && !refusesFirstResponder
      && window != nil
      && !isHiddenOrHasHiddenAncestor
  }
}

@MainActor private func forgetKeyboardLook<T>(_: T) {}
@MainActor private func resetHoverPaint<T>(_: T) {}
@MainActor private func moveHoverFill<T>(_: T, _: CALayer?, _: CALayer?) {}
private func clearMacSidebarLink<T>(_: T) {}
private func clearMacMeter<T>(_: T) {}
private func applyBoxEdges(_: some NSView, _: UInt32) {}
private func boxEdgeFace(_ view: some NSView) -> NSView { view }

extension NSView {
  func enclosingSessionView(_ nodeId: UInt32) -> SessionView? {
    for v in sequence(first: self as NSView, next: \.superview).dropFirst() {
      if let s = v as? SessionView { return s }
    }
    if let first = window?.sheetParent ?? window?.parent {
      for w in sequence(first: first, next: \.sheetParent) {
        if let s = w.contentView as? SessionView ?? pageBesideSidebar(w) ?? previewPage(w) {
          return s
        }
      }
    }
    return NSApp?.windows.lazy
      .compactMap { $0.contentView as? SessionView ?? pageBesideSidebar($0) ?? previewPage($0) }
      .first { $0.views[nodeId] === self }
  }
}

final class MacBoxContent: SceneIdentifiedView {
  weak var owner: SceneBoxView?

  override func setFrameSize(_ size: NSSize) {
    // AppKit fits glass content in window points even when the box is scaled.
    if let owner, owner.paintSurface === owner, superview !== owner {
      super.setFrameSize(owner.bounds.size)
    } else {
      super.setFrameSize(size)
    }
  }
}

@MainActor func configureGradient<T>(_: T, _ view: AnyObject, _ scene: Snapshot, _ id: UInt32) {
  NativeGradient.configure(view, scene, id)
}

@inline(__always) func refreshKeyframeFills<T>(
  _: T, _: Snapshot, _: some Collection<UInt32>
) {}

@inline(__always) private func macKeyframeFill<T>(_: T) -> Bool { false }

/// Layer-backed box view (`wantsUpdateLayer = true` for uniform backgrounds, borders, and continuous
/// corner radii so AppKit allocates zero backing bitmaps on ordinary boxes; `LLP 1252` D3.4).
class SceneBoxView: SceneLayerNode {
  var backgroundTransition = MacBackground()
  var paint: ExactScenePaint?
  var paintSurface: NSView { boxEdgeFace(self as NSView) }
  var hasAuthoredPaint: Bool { paint != nil }

  private var hasLayerExtras: Bool {
    NativeGradient.current(self) != nil || backgroundTransition.active || groupedLines.active
  }
  var canReusePaint: Bool { painted != nil && !headerFace.pinned && !hasLayerExtras }
  func invalidateLayer() { painted = nil }
  /// Takes the paint off `paintSurface` before the box draws on another layer.
  final func clearSurface() {
    resetHoverPaint(self)
    if let layer = paintSurface.layer { MacBoxBorder.paintUniform(layer) }
    MacBoxBorder.clear(&borderLayers)
    backgroundTransition.detach()
    (fillLayer, painted, needsDisplay) = (nil, nil, true)
  }

  var headerFace = MacHeaderFace()
  var groupedLines = MacGroupedLines()
  var pointerEventsNone = false, isInert = false, isDisabled = false
  var isPressable = false, isFocusableNode = false
  private(set) var axRole: NSAccessibility.Role? = .group
  private var assignedSubrole: NSAccessibility.Subrole?
  var axLabel = ""
  private var axEnabled = true
  var axHidden = false
  private var borderLayers: [CALayer] = []
  private(set) var fillLayer: CALayer? {
    willSet {
      guard newValue !== fillLayer else { return }
      moveHoverFill(self, fillLayer, newValue)
      if fillLayer != nil { backgroundTransition.detach() }
      fillLayer?.removeFromSuperlayer()
      // A fill layer is a sibling of the children and needs the same depth as NativeGradient.
      newValue?.zPosition = -CGFloat(1 << 34)
    }
  }
  private typealias BoxPaint = (
    dark: Bool, scale: CGFloat, clips: Bool, radius: CGFloat, paint: ExactScenePaint?,
    header: MacHeaderFace
  )
  private var painted: BoxPaint?
  private var clipMaskLayer: CAShapeLayer?
  var childContainer: MacBoxContent?
  private var paintedBounds = CGRect.null
  var isHoveringNode = false, listensHover = false, listensKey = false, listensContextMenu = false
  var pointerTarget = MacPointerTarget()
  var windowRegion = MacWindowRegion.around
  var hitSlop = NSEdgeInsets()

  var enclosingBox: SceneBoxView? {
    let parent = superview as? SceneIdentifiedView
    let holder = parent?.pad === self ? parent?.superview : parent
    return holder as? SceneBoxView ?? (holder as? MacBoxContent)?.owner
  }

  override var acceptsFirstResponder: Bool { isFocusableNode && !isDisabled }

  // A click on a button leaves the editor alone, even when Tab can reach it.
  override var needsPanelToBecomeKey: Bool {
    guard acceptsFirstResponder, let snapshot = enclosingSessionView()?.snapshot else {
      return false
    }
    if isPressable {
      guard snapshot.node(nodeId)?.kind != SceneKind.button.rawValue,
        listensKey || macTabRank(snapshot, nodeId) != nil
      else { return false }
    }
    return !macRetainsFocus(snapshot, nodeId)
  }

  override var canBecomeKeyView: Bool {
    guard acceptsFirstResponder, window != nil, !isHiddenOrHasHiddenAncestor else { return false }
    if macHasTabRanks, let host = enclosingSessionView(), let snapshot = host.snapshot {
      if let asked = host.keyGroups.asked(nodeId, snapshot) {
        if asked { return true }
      } else if let rank = macTabRank(snapshot, nodeId) {
        return rank >= 0
      }
    }
    guard isPressable, !listensKey else { return listensKey || super.canBecomeKeyView }
    return macKeyboardNavigation || NSApp.isFullKeyboardAccessEnabled
  }

  override func keyDown(with event: NSEvent) {
    // A popover's window does not hand its keys to the session first.
    if MacKeyGroups.move(event, enclosingSessionView(), in: window) { return }
    // A native control hands on a Tab it does not use.
    let control = window?.firstResponder as? NSControl
    let origin = control?.isMacTabStop == true ? control : acceptsFirstResponder ? self : nil
    guard event.keyCode == 48, let window, let origin, window.firstResponder === origin,
      event.modifierFlags.isDisjoint(with: [.command, .control, .option])
    else {
      super.keyDown(with: event)
      return
    }
    window.moveFocus(
      from: origin, backward: event.modifierFlags.contains(.shift), enclosingSessionView())
  }

  /// A press on the box is its own and does not move the window.
  var keepsPress: Bool {
    isPressable || (!isDisabled && (isFocusableNode || pointerTarget.takesDrag))
  }

  // A click on a control in the title bar must reach it without dragging the window.
  override var mouseDownCanMoveWindow: Bool {
    if let moves = macMovesWindow(self) { return moves }
    return !sequence(first: self, next: \.enclosingBox).contains { $0.keepsPress }
  }

  /// Bypass AppKit's sibling-searching `super.scrollWheel` inside scroll documents (`Exact2 Trap 1`).
  override func scrollWheel(with event: NSEvent) {
    if forwardBoxWheelToScrollOwner(self, event) { return }
    super.scrollWheel(with: event)
  }

  func resetForRecycle(newId: UInt32) {
    forgetKeyboardLook(self)
    resetHoverPaint(self)
    clearMacSidebarLink(self)
    clearMacCollection()
    applyBoxEdges(self, 0)
    // The old view's resize rule must not move or stretch the next row.
    autoresizingMask = []
    // Only a live row can keep paint. A detached leaf returns to the pool empty.
    let keep =
      superview != nil && canReusePaint && appearance == nil && clipMaskLayer == nil
      && (type(of: self) == SceneBoxView.self || type(of: self) == MacLinkControl.self)
    NativeGradient.clear(self)
    backgroundTransition.reset()
    (nodeId, headerFace) = (newId, MacHeaderFace())
    incarnation &+= 1
    groupedLines.clear()
    (pointerEventsNone, isInert, isDisabled) = (false, false, false)
    (isPressable, isFocusableNode) = (false, false)
    (isHoveringNode, listensHover, listensKey, listensContextMenu) = (false, false, false, false)
    (pointerTarget, windowRegion, hitSlop) = (MacPointerTarget(), .around, NSEdgeInsets())
    clearMacAccessValue(self)
    clearMacMeter(self)
    syncAccessibility(role: .group, label: "", identifier: "", enabled: true)
    if appearance != nil { appearance = nil }
    removeAppMaterialFromBox(self)
    // The next row usually clips too, so its children stay in place until `applyClip` decides.
    clipMaskLayer = Self.paddingMask(childContainer ?? self, nil, nil)
    if let layer {
      if layer.zPosition != 0 { layer.zPosition = 0 }
      if layer.shadowOpacity != 0 { layer.shadowOpacity = 0 }
      if layer.shadowPath != nil { layer.shadowPath = nil }
      if keep && layer.mask == nil && !layer.masksToBounds { return }
      layer.mask = nil
      layer.masksToBounds = false
    }
    MacBoxBorder.clear(&borderLayers)
    (paint, fillLayer, painted, paintedBounds) = (nil, nil, nil, .null)
    needsDisplay = true
  }

  private func attachFill<T: CALayer>(_ fill: T, in layer: CALayer, scale: CGFloat) -> T {
    if fill.frame != bounds { fill.frame = bounds }
    if fill.contentsScale != scale { fill.contentsScale = scale }
    if fill.superlayer !== layer { layer.insertSublayer(fill, at: 0) }
    fillLayer = fill
    return fill
  }

  private func plainFill(in layer: CALayer, scale: CGFloat) -> CALayer {
    attachFill(
      (fillLayer != nil && !(fillLayer is CAShapeLayer))
        ? fillLayer! : MacBoxBorder.suppress(CALayer()), in: layer, scale: scale)
  }

  private func uniformWidth(_ p: ExactScenePaint, _ dark: Bool, _ scale: CGFloat, in rect: CGRect)
    -> CGFloat
  {
    MacBoxBorder.rasterWidth(
      max(0, CGFloat(p.top)), dark ? p.top_dark : p.top_light, scale,
      min(rect.width, rect.height))
  }

  private func widthChanges(_ prev: BoxPaint, at scale: CGFloat, in rect: CGRect) -> Bool {
    guard let p = prev.paint else { return false }
    if prev.radius < 0 {
      let border = MacBoxBorder(p: p, dark: prev.dark)
      return border.rasterWidths(in: rect, scale: scale)
        != border.rasterWidths(in: paintedBounds, scale: prev.scale)
    }
    guard p.top > 0 else { return false }
    return uniformWidth(p, prev.dark, scale, in: rect)
      != uniformWidth(p, prev.dark, prev.scale, in: paintedBounds)
  }

  private func resizeUniformLayer(_ prev: BoxPaint) -> Bool {
    guard prev.radius >= 0, borderLayers.isEmpty,
      min(prev.radius, min(bounds.width, bounds.height) * 0.5)
        == min(prev.radius, min(paintedBounds.width, paintedBounds.height) * 0.5),
      !widthChanges(prev, at: prev.scale, in: bounds)
    else { return false }
    if let fill = fillLayer {
      guard !(fill is CAShapeLayer) else { return false }
      if fill.frame != bounds { fill.frame = bounds }
    }
    if let target = fillLayer ?? layer { MacBoxBorder.fitCurve(target) }
    paintedBounds = bounds
    return true
  }

  override func updateLayer() {
    updateLayer(animatingFill: macKeyframeFill(self))
  }

  func updateLayer(animatingFill: @autoclosure () -> Bool) {
    guard !macosIsUniform, let layer = paintSurface.layer else { return }
    let dark = macViewIsDark(self)
    let scale = macRasterScale(
      self, window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0)
    let clips = layer.masksToBounds || clipMaskLayer != nil
    if !hasLayerExtras, let prev = painted, prev.dark == dark, prev.clips == clips,
      prev.scale == scale, prev.header == headerFace, macPaintMatches(prev.paint, paint),
      paintedBounds == bounds || resizeUniformLayer(prev)
    {
      return
    }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    paintedBounds = bounds
    #if MAC_SYSTEM_BACKGROUNDS
      watchBackground(self, paint)
    #endif
    defer {
      NativeGradient.current(self)?.paint(fillLayer ?? layer, dark: dark)
      backgroundTransition.painted(fillLayer ?? layer)
      groupedLines.paint(layer, fillLayer, dark)
      CATransaction.commit()
    }
    guard let p = paint else {
      MacBoxBorder.paintUniform(layer, bg: headerFace.ground(dark))
      fillLayer = nil
      MacBoxBorder.clear(&borderLayers)
      painted = (dark, scale, clips, 0, nil, headerFace)
      return
    }
    let bgColor = macBackground(self, p, dark: dark)
    let border = MacBoxBorder(p: p, dark: dark)
    let patterns = macBorderPatterns(self as NSView)
    if border.uniform && patterns == 0 {
      MacBoxBorder.clear(&borderLayers)
      let clampedR = min(border.maxRadius, min(bounds.width, bounds.height) * 0.5)
      let width = uniformWidth(p, dark, scale, in: bounds)
      let bColor = width > 0 ? packedCGColor(border.colors[0]) : nil
      let draws = clampedR > 0 && (bgColor != nil || bColor != nil || hasLayerExtras)
      if !clips && border.maxRadius > 0 && (draws || animatingFill()) {
        MacBoxBorder.paintUniform(layer)
        _ = plainFill(in: layer, scale: scale)
      } else {
        fillLayer = nil
      }
      MacBoxBorder.paintUniform(
        fillLayer ?? layer, bg: bgColor, radius: clampedR, width: width, border: bColor)
      painted = (dark, scale, clips, border.maxRadius, p, headerFace)
      return
    }
    MacBoxBorder.paintUniform(layer)
    let draws = bgColor != nil || backgroundTransition.active || NativeGradient.current(self) != nil
    // A collapsed box still owns its running animation and its clock.
    if (draws && !bounds.isEmpty) || animatingFill() {
      if border.anyRadius {
        let shape = attachFill(
          (fillLayer as? CAShapeLayer) ?? MacBoxBorder.suppress(CAShapeLayer()), in: layer,
          scale: scale)
        shape.path = border.path(in: CGRect(origin: .zero, size: bounds.size))
        shape.fillColor = bgColor
        shape.strokeColor = nil
      } else {
        MacBoxBorder.paintUniform(plainFill(in: layer, scale: scale), bg: bgColor)
      }
    } else {
      fillLayer = nil
    }
    border.draw(on: layer, bounds: bounds, scale: scale, layers: &borderLayers, patterns: patterns)
    painted = (dark, scale, clips, -1, p, headerFace)
  }

  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    if canReusePaint, painted?.dark == macViewIsDark(self) {
      #if MAC_SYSTEM_BACKGROUNDS
        guard let paint, paint.background_dark == 0, paint.background_light != 0,
          paint.background_light & 255 == 0
        else { return }
      #else
        return
      #endif
    }
    painted = nil
    needsDisplay = true
  }

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    if painted != nil { refreshBorderScale() }
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    refreshBorderScale()
  }

  private func refreshBorderScale() {
    if let window {
      let scale = macRasterScale(self, window.backingScaleFactor)
      if let prev = painted, prev.scale != scale {
        if widthChanges(prev, at: scale, in: paintedBounds) {
          needsDisplay = true
        } else if prev.radius >= 0 {
          painted?.scale = scale
        }
      }
      layer?.contentsScale = scale
      fillLayer?.contentsScale = scale
      let patterned = !borderLayers.isEmpty && macBorderPatterns(self as NSView) != 0
      for sub in borderLayers {
        sub.contentsScale = scale
        if patterned {
          sub.mask?.contentsScale = scale
          if let stroke = sub.sublayers?.first {
            stroke.contentsScale = scale
            stroke.mask?.contentsScale = scale
          }
        }
      }
      clipMaskLayer?.contentsScale = scale
    }
  }

  func makeContent() -> MacBoxContent {
    if let childContainer { return childContainer }
    // Translated, its mask would size this box to nothing in a window with Auto Layout.
    let content = MacBoxContent(frame: bounds)
    content.owner = self
    content.autoresizingMask = [.width, .height]
    childContainer = content
    return content
  }

  static func clipPath(_ c: ExactSceneClipRect, paint: ExactScenePaint?) -> CGPath {
    let rect = CGRect(
      x: CGFloat(c.x), y: CGFloat(c.y), width: CGFloat(c.width), height: CGFloat(c.height))
    guard let p = paint,
      p.top_left_x > 0 || p.top_right_x > 0 || p.bottom_right_x > 0 || p.bottom_left_x > 0
    else { return CGPath(rect: rect, transform: nil) }
    return MacBoxBorder(p: p, dark: false).path(in: rect, inner: true)
  }

  private var clipsInsideBorder: Bool {
    paint.map { max($0.top, $0.right, $0.bottom, $0.left) > 0 } ?? false
  }

  // An effect or edge extension can share the padding clip's container.
  // Keep that view (and its mask) when only its native parent changes.
  @discardableResult
  func syncContent(
    clipped: Bool? = nil, mount: ((MacBoxContent) -> Void)? = nil
  ) -> NSView {
    let surface = paintSurface
    if clipped != nil, let childContainer, childContainer.superview !== surface {
      return childContainer
    }
    let innerClip = (clipped ?? (clipMaskLayer != nil)) && clipsInsideBorder
    let previous = childContainer
    let parent: NSView
    if let mount {
      let content = makeContent()
      content.translatesAutoresizingMaskIntoConstraints = true
      mount(content)
      parent = content
    } else if surface !== self || innerClip {
      let content = makeContent()
      content.translatesAutoresizingMaskIntoConstraints = surface !== self
      if content.superview !== surface { surface.addSubview(content) }
      parent = content
    } else {
      parent = self
      childContainer = nil
    }
    if previous !== childContainer {
      let source: NSView = previous ?? self
      for child in source.subviews where child !== parent && !isAppBackdropSubview(child) {
        parent.addSubview(child)
      }
      previous?.removeFromSuperview()
    }
    return parent
  }

  func applyClip(_ clip: ExactSceneClipRect?) {
    guard clip != nil || clipMaskLayer != nil || childContainer != nil else { return }
    let face = paintSurface
    guard let layer = face.layer else { return }
    let parent = syncContent(clipped: clip != nil)
    let masked = face !== self || clipsInsideBorder ? parent : self
    if layer.masksToBounds != (clip != nil) {
      layer.masksToBounds = clip != nil
      painted = nil
    }
    let other = masked === self ? childContainer?.layer : layer
    if other?.mask != nil { other?.mask = nil }
    clipMaskLayer = Self.paddingMask(masked, clip, paint)
  }

  static func paddingMask(_ view: NSView, _ clip: ExactSceneClipRect?, _ paint: ExactScenePaint?)
    -> CAShapeLayer?
  {
    guard let layer = view.layer else { return nil }
    guard let c = clip else {
      if layer.mask != nil { layer.mask = nil }
      return nil
    }
    let mask = layer.mask as? CAShapeLayer ?? MacBoxBorder.suppress(CAShapeLayer())
    if mask.frame != view.bounds { mask.frame = view.bounds }
    mask.path = clipPath(c, paint: paint)
    if let window = view.window {
      let scale = macRasterScale(view, window.backingScaleFactor)
      if mask.contentsScale != scale { mask.contentsScale = scale }
    }
    if layer.mask !== mask { layer.mask = mask }
    return mask
  }

  // Serve role, subrole, label and enabled state directly without AppKit attribute storage.
  override func accessibilityRole() -> NSAccessibility.Role? { axRole }
  override func accessibilitySubrole() -> NSAccessibility.Subrole? { assignedSubrole }
  override func accessibilityLabel() -> String? {
    axLabel.isEmpty || isMacHeading(axRole) ? nil : axLabel
  }
  override func isAccessibilityEnabled() -> Bool { axEnabled }
  override func setAccessibilityRole(_ value: NSAccessibility.Role?) { axRole = value }
  override func setAccessibilitySubrole(_ value: NSAccessibility.Subrole?) {
    assignedSubrole = value
  }
  override func setAccessibilityLabel(_ value: String?) { axLabel = value ?? "" }
  override func setAccessibilityEnabled(_ value: Bool) { axEnabled = value }

  func syncAccessibility(
    role: NSAccessibility.Role, subrole: NSAccessibility.Subrole? = nil, label: String,
    identifier: String, enabled: Bool, hidden: Bool = false
  ) {
    axRole = role
    assignedSubrole = subrole
    axLabel = label
    syncMacIdentifier(identifier)
    syncAccessibilityState(enabled: enabled, hidden: hidden)
  }

  func syncAccessibilityState(enabled: Bool, hidden: Bool) {
    axHidden = hidden
    axEnabled = enabled
  }

  override func isAccessibilityElement() -> Bool {
    guard !axHidden else { return false }
    return isPressable || macCollectionElement(axRole) || axRole == .list || axRole == .button
      || axRole == .checkBox
      || axRole == .radioButton || isMacHeading(axRole)
      || !axLabel.isEmpty
  }

  /// A name has said a button's texts (WAI-ARIA, "Presentational Children") and a heading's plain ones. A
  /// link or a button in a heading stays a stop of its own.
  override func accessibilityChildren() -> [Any]? {
    let children = super.accessibilityChildren()
    let isButton = isPressable && [.button, .checkBox, .radioButton].contains(axRole)
    guard isButton || isMacHeading(axRole) else { return children }
    return children?.filter {
      let role = ($0 as? any NSAccessibilityProtocol)?.accessibilityRole()
      return role != .staticText && (isButton || role != .textArea)
    }
  }

  override func accessibilityPerformPress() -> Bool {
    guard isPressable && !isDisabled else { return false }
    return enclosingSessionView()?.performAccessiblePress(nodeId) ?? false
  }

  func enclosingSessionView() -> SessionView? { enclosingSessionView(nodeId) }

  override func layout() {
    super.layout()
    // Autoresizing follows the frame. A scaled box has bounds of another size.
    if let content = childContainer, paintSurface === self {
      if content.superview !== self, let backdrop = subviews.first, backdrop.frame != bounds {
        backdrop.frame = bounds
      }
      if content.frame.size != bounds.size { content.setFrameSize(bounds.size) }
    }
    if let mask = clipMaskLayer, mask.frame != bounds { mask.frame = bounds }
    guard paintedBounds != bounds else { return }
    if !hasLayerExtras, let prev = painted, resizeUniformLayer(prev) { return }
    if hasAuthoredPaint || NativeGradient.current(self) != nil { needsDisplay = true }
  }

  var expandedHitBounds: CGRect {
    CGRect(
      x: bounds.minX - hitSlop.left, y: bounds.minY - hitSlop.top,
      width: bounds.width + hitSlop.left + hitSlop.right,
      height: bounds.height + hitSlop.top + hitSlop.bottom)
  }

  override func hitTest(_ point: NSPoint) -> NSView? {
    // An inert subtree skips native children too. Zero opacity still permits hits.
    guard !isHidden, !isInert else { return nil }
    guard let local = listHit(self as NSView, convert(point, from: superview)) else { return nil }
    let inside = clipMaskLayer?.path?.contains(local) ?? true
    if !inside {
      // With the mask on the content, the visible border around it still takes a hit.
      guard layer?.mask == nil, let paint,
        MacBoxBorder(p: paint, dark: false).path(in: bounds).contains(local)
      else { return nil }
    }
    // A child can opt back in to pointer events. Reverse stable paint order for hits.
    if inside && (layer?.masksToBounds != true || bounds.contains(local)) {
      var kids = childContainer?.subviews ?? subviews
      if kids.count > 1, kids.contains(where: { ($0.layer?.zPosition ?? 0) != 0 }) {
        kids.sort { ($0.layer?.zPosition ?? 0) < ($1.layer?.zPosition ?? 0) }
      }
      for child in kids.reversed() { if let hit = child.hitTest(local) { return hit } }
    }
    guard !pointerEventsNone, expandedHitBounds.contains(local) else { return nil }
    if macHitsEveryBox(), bounds.contains(local) { return self }
    // A disabled button or pan boundary must still shield the view behind it.
    if isPressable || pointerTarget.stopsPan { return self }
    if isDisabled { return nil }
    if isFocusableNode || listensHover || pointerTarget.hits || windowRegion.hits
      || headerFace.pinned
    {
      return self
    }
    return (listensContextMenu && appContextClick(self)) || isLocalDropHit(self) ? self : nil
  }
}

@MainActor
final class MacButtonBezels {
  private typealias Context = (NSAppearance, NSAppearance, NSAppearance?, CGFloat)
  private var recent:
    [(title: String, font: NSFont, context: Context, style: NSButton.BezelStyle)] = []

  func bezel(
    _ title: String, _ font: NSFont, in view: NSView, measure: () -> NSButton.BezelStyle
  ) -> NSButton.BezelStyle {
    guard title.utf8.count <= 256 else { return measure() }
    let window = view.window
    // A window appearance can change before the view inherits it.
    let context = (
      view.effectiveAppearance, NSAppearance.currentDrawing(), window?.appearance,
      window?.backingScaleFactor ?? 0
    )
    if let i = recent.firstIndex(where: {
      $0.font === font && $0.context == context && $0.title.utf8.elementsEqual(title.utf8)
    }) {
      if i > 0 { recent.insert(recent.remove(at: i), at: 0) }
      return recent[0].style
    }
    let style = measure()
    if recent.count == 8 { recent.removeLast() }
    recent.insert((title, font, context, style), at: 0)
    return style
  }
}

struct MacButtonFaceSpec: Equatable {
  enum Bezel { case push, borderless, accent }
  var style: UInt32 = 0
  var bezel: Bezel { macButtonBezel(style) }
  var controlSize: UInt32 = 0
  var circlePaddingDifference: Float?
  var circle: Bool { circlePaddingDifference != nil }
  var imagePlacement: UInt32 = 0
  var textAlign: UInt32 = 0
  var lineBreak: UInt32 = 0
}

func macControlSize(_ raw: UInt32) -> NSControl.ControlSize {
  switch raw {
  case 1: return .mini
  case 2: return .small
  case 5:
    if #available(macOS 26, *) { return .extraLarge }
    fallthrough
  case 4: return .large
  default: return .regular
  }
}

struct MacControlSample {
  let inset, height, font: CGFloat

  func write(
    _ x: UnsafeMutablePointer<Float>, _ y: UnsafeMutablePointer<Float>,
    _ points: UnsafeMutablePointer<Float>
  ) {
    x.pointee = Float(inset)
    y.pointee = Float(height)
    points.pointee = Float(font)
  }
}

// Only numbers cross to the worker. Subtract the rounded title advance to isolate the bezel.
let macButtonSamples = MainActor.assumeIsolated {
  (UInt32(1)...5).map { raw in
    let cell = NSButtonCell(textCell: "Sample")
    cell.isBordered = true
    cell.bezelStyle = .push
    cell.controlSize = macControlSize(raw)
    let font = NSFont.systemFont(ofSize: NSFont.systemFontSize(for: cell.controlSize))
    cell.font = font
    let label = (cell.title as NSString).size(withAttributes: [.font: font])
    let fit = cell.cellSize
    return MacControlSample(
      inset: fit.width - ceil(label.width), height: fit.height, font: font.pointSize)
  }
}

/// AppKit owns caption layout and highlighting. The enclosing control stays
/// the only hit target, responder and accessibility element.
final class MacButtonFace: SceneBitmapView {
  var control: SceneControlView? {
    (superview as? MacBoxContent)?.owner as? SceneControlView ?? superview as? SceneControlView
  }

  let cell = newMacButtonCell()
  var reported: (UInt32, UInt32, String, NSSize)?
  var selectedBezel = false
  var titleInk: ExactSceneTextColour?
  var faceSpec = MacButtonFaceSpec()
  var isRtl = false
  override var isFlipped: Bool { false }

  func alignCaption() {
    switch faceSpec.textAlign {
    case 1: cell.alignment = isRtl ? .right : .left
    case 2: cell.alignment = isRtl ? .left : .right
    case 3: cell.alignment = .left
    case 4: cell.alignment = .right
    default: cell.alignment = .center
    }
  }

  func applyAccent(_ accent: Bool, disabled: Bool) {
    let wasAccented = faceSpec.bezel == .accent && cell.isBordered
    guard accent || wasAccented else { return }
    let enabled = !accent || !disabled
    guard accent != wasAccented || cell.isEnabled != enabled else { return }
    // Only NSButton exposes bezelColor. Configure the cell off the view tree
    // so the owning control keeps its action, focus and key equivalents.
    let button = NSButton()
    button.cell = cell
    // AppKit's disabled default button has no tint. On one, the dark caption is unreadable.
    button.bezelColor = accent && enabled ? .controlAccentColor : nil
    cell.isEnabled = enabled
    invalidateDisplay()
  }

  // The push bezel has a fixed height even when the button has ample space.
  // Use the cell's own metrics so a later smaller caption can restore it.
  func fitBezel() {
    guard cell.isBordered, !fitMacStack(cell) else { return }
    if cell.bezelStyle != .push { cell.bezelStyle = .push }
    let bezel = NSRect(origin: .zero, size: cell.cellSize)
    func reachesEdge(_ rect: NSRect) -> Bool {
      !rect.isEmpty && (rect.minY <= 0 || rect.maxY >= bezel.maxY)
    }
    if reachesEdge(cell.titleRect(forBounds: bezel))
      || reachesEdge(cell.imageRect(forBounds: bezel))
    {
      cell.bezelStyle = .flexiblePush
    }
  }

  override func updateLayer() {
    let appearance = macViewAppearance(self)
    paintBitmap(appearance, space: macDeviceRGB) { scale, space in
      macDrawBitmap(bounds.size, scale, space) { _ in
        appearance.performAsCurrentDrawingAppearance { self.draw(self.bounds) }
      }
    }
  }

  override func draw(_ dirtyRect: NSRect) { drawMacButtonCell(self) }

  override func hitTest(_ point: NSPoint) -> NSView? { nil }
  override func isAccessibilityElement() -> Bool { false }
}

@inline(__always) func macButtonDrawsDisabled<T>(_: T, _: UInt32) -> Bool { false }
@inline(__always) func macButtonShape<T>(_: T, _: Snapshot, _: UInt32) {}
@inline(__always) func macButtonRole<T>(_: T, _: Snapshot, _: UInt32) {}
@inline(__always) func macButtonEnable<T>(_: T, _: Bool, _: inout Bool) {}

@inline(__always) private func macButtonFocus<T>(_: T) -> Bool { false }

@MainActor @inline(__always) private func drawMacButtonCell<T: SceneBitmapView>(_ face: T) {
  guard let face = face as? MacButtonFace else { return }
  face.cell.draw(withFrame: face.bounds, in: face)
}

@MainActor @inline(__always) func macButtonInk<T>(_ face: T, _ ink: ExactSceneTextColour) -> NSColor
{
  macCaptionColor(ink.light, ink.dark)
}

func macCaptionColor(_ light: UInt32, _ dark: UInt32) -> NSColor {
  // AppKit finds two dynamic colors equal by their name.
  NSColor(name: "\(light) \(dark)") { appearance in
    packedNSColor(macAppearanceIsDark(appearance) ? dark : light)
  }
}

/// Interactive pressable control (`Kind::Pressable` / `Kind::Button`). Never installs per-node
/// tracking areas or cursor rects; hover/cursor come from `SessionView`'s single root tracker.
class SceneControlView: MacInterestControl {
  var onPress: ((NSEvent?) -> Void)?
  private(set) var pressed = false
  private(set) var face: MacButtonFace?
  var showsSpinner: Bool { hasMacButtonSpinner(face) }
  private(set) var choiceSelected = false
  var symbol: NSImage? { face?.cell.image }

  // Native selection also affects the bezel of an ordinary button.
  override func setAccessibilitySelected(_ value: Bool) {
    choiceSelected = value
    super.setAccessibilitySelected(value)
  }

  override init(nodeId: UInt32, frame: NSRect = .zero) {
    super.init(nodeId: nodeId, frame: frame)
    isPressable = true
    isFocusableNode = true
    focusRingType = .exterior
  }

  override var focusRingMaskBounds: NSRect { bounds }

  override func drawFocusRingMask() {
    if let face, macButtonFocus(face) { return }
    if face?.faceSpec.circle == true {
      NSBezierPath(ovalIn: bounds).fill()
      return
    }
    let border = paint.map { MacBoxBorder(p: $0, dark: macViewIsDark(self)) }
    let glass = macBackdropRadius(self)
    // Fill the shape the way updateLayer paints it, so the corners have the same curve.
    let shape = CAShapeLayer()
    shape.frame = bounds
    if glass == nil, let border, !border.uniform {
      shape.path = border.path(in: CGRect(origin: .zero, size: bounds.size))
    } else {
      let styled = glass ?? border?.maxRadius
      let radius = min(styled ?? 5, min(bounds.width, bounds.height) * 0.5)
      let curve: CALayerCornerCurve = styled == nil ? .circular : .continuous
      MacBoxBorder.paintUniform(
        shape, bg: .black, radius: radius, width: border?.top ?? 0, curve: curve)
      if glass != nil { shape.cornerCurve = curve }
    }
    if let context = NSGraphicsContext.current?.cgContext { shape.render(in: context) }
  }

  func applyNativeButton(
    title: String, font: NSFont, ink: ExactSceneTextColour?, drawBezel: Bool,
    bezels: MacButtonBezels, spec: MacButtonFaceSpec? = nil, isRtl: Bool = false,
    disabled: Bool = false
  ) -> MacButtonFace {
    let view = face ?? MacButtonFace(frame: bounds)
    let resolvedSpec = spec ?? MacButtonFaceSpec()
    let accent = drawBezel && resolvedSpec.bezel == .accent
    macApplyButtonAccent(view, accent, disabled)
    let selected = drawBezel && choiceSelected
    let bordered = drawBezel && (!selected || accent)
    if let face, face.selectedBezel == selected, face.cell.isBordered == bordered,
      face.cell.isHighlighted == pressed, face.cell.font == font,
      face.cell.title?.utf8.elementsEqual(title.utf8) == true,
      face.titleInk?.light == ink?.light, face.titleInk?.dark == ink?.dark,
      face.faceSpec == resolvedSpec, face.isRtl == isRtl
    {
      return face
    }
    if face == nil {
      (childContainer ?? self).addSubview(view)
      face = view
    }
    let cell = view.cell
    cell.bezelStyle = .push
    cell.controlSize = macControlSize(resolvedSpec.controlSize)
    view.selectedBezel = selected
    view.titleInk = ink
    view.faceSpec = resolvedSpec
    view.isRtl = isRtl
    view.userInterfaceLayoutDirection = isRtl ? .rightToLeft : .leftToRight
    cell.userInterfaceLayoutDirection = view.userInterfaceLayoutDirection
    cell.isBordered = bordered
    view.alignCaption()
    if resolvedSpec.lineBreak == 2 {
      cell.wraps = true
      cell.usesSingleLineMode = false
      cell.lineBreakMode = .byWordWrapping
    } else {
      cell.wraps = false
      cell.usesSingleLineMode = true
      cell.lineBreakMode = .byTruncatingTail
    }
    cell.font = font
    if let ink {
      let paragraph = NSMutableParagraphStyle()
      paragraph.alignment = cell.alignment
      paragraph.lineBreakMode = cell.lineBreakMode
      cell.attributedTitle = NSAttributedString(
        string: title,
        attributes: [
          .font: font, .foregroundColor: macButtonInk(view, ink),
          .paragraphStyle: paragraph,
        ])
    } else {
      cell.title = title
    }
    cell.isHighlighted = pressed
    if bordered, cell.image == nil {
      if ink != nil || pressed || resolvedSpec.lineBreak == 2 || resolvedSpec.controlSize != 0 {
        view.fitBezel()
      } else if font.pointSize > 14 || font.ascender - font.descender > 18
        || !title.utf8.allSatisfy({ (32...126).contains($0) })
      {
        cell.bezelStyle = bezels.bezel(title, font, in: view) {
          view.fitBezel()
          return cell.bezelStyle
        }
      }
    }
    view.invalidateDisplay()
    return view
  }

  func clearNativeButton() {
    if showsSpinner { setAccessibilityValue(nil) }
    face?.removeFromSuperview()
    face = nil
  }

  override var canReusePaint: Bool { super.canReusePaint && face == nil && !choiceSelected }

  override func layout() {
    super.layout()
    if let face {
      if face.frame != bounds { face.frame = bounds }
      face.needsDisplay = true
    }
  }

  override func updateLayer() {
    super.updateLayer()
    guard let face else { return }
    if face.cell.isHighlighted != pressed {
      face.cell.isHighlighted = pressed
      face.invalidateDisplay()
    }
    if face.selectedBezel, !hasAuthoredPaint, let layer {
      invalidateLayer()
      layer.cornerRadius = min(6, min(bounds.width, bounds.height) * 0.5)
      paintMacChoice(self, layer, pressed)
    }
  }

  func setPressed(_ value: Bool) {
    if value != pressed { drawMacPress(self, value) }
    pressed = value
    needsDisplay = true
  }

  override func mouseDown(with event: NSEvent) {
    guard !isDisabled && !pointerEventsNone else { return }
    enclosingSessionView()?.flushPendingFocusOut()
    focusMacList(self)
    setPressed(true)
  }

  override func mouseUp(with event: NSEvent) {
    let wasPressed = pressed
    setPressed(false)
    if wasPressed && acceptsPointerPress(at: event.locationInWindow) {
      onPress?(event)
    }
  }

  override func keyDown(with event: NSEvent) {
    guard !isDisabled else {
      super.keyDown(with: event)
      return
    }
    let modifiers = event.modifierFlags.intersection([.command, .shift, .control, .option])
    let enter = event.keyCode == 36 || event.keyCode == 76
    if modifiers.isEmpty
      && (event.keyCode == 49 || (enter && (axRole == .link || macReturnPresses(self))))
    {
      enclosingSessionView()?.flushPendingFocusOut()
      onPress?(nil)
      return
    }
    super.keyDown(with: event)
  }
  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    bindDragLink(self, nil, nil)
    if pressed { forgetMacPress(self) }
    (onPress, pressed) = (nil, false)
    if choiceSelected { setAccessibilitySelected(false) }
    clearNativeButton()
    (isPressable, isFocusableNode) = (true, true)
  }
}

/// The box owns one accessible element for both the painted bar and the native spinner.
final class SceneProgressView: SceneBoxView {
  private let indicator = NSProgressIndicator(frame: .zero)
  private let trackLayer = CALayer()
  private let fillLayerBar = CALayer()
  private var progressFraction: Double?
  private var fillsFromRight = false
  private var ink: ExactSceneTextColour?

  override init(nodeId: UInt32, frame: NSRect = .zero) {
    super.init(nodeId: nodeId, frame: frame)
    indicator.style = .spinning
    indicator.isIndeterminate = true
    indicator.setAccessibilityElement(false)
    addSubview(indicator)
  }

  override var canReusePaint: Bool { false }

  override func isAccessibilityElement() -> Bool { !axHidden }
  override func accessibilityMinValue() -> Any? { progressFraction == nil ? nil : 0.0 }
  override func accessibilityMaxValue() -> Any? { progressFraction == nil ? nil : 1.0 }

  func configureProgress(_ fraction: Double?, rtl: Bool, ink: ExactSceneTextColour?) {
    fillsFromRight = rtl
    self.ink = ink
    let next = fraction.map { max(0, min(1, $0)) }
    if progressFraction != next {
      progressFraction = next
      setAccessibilityValue(next)
    }
    indicator.isHidden = next != nil
    if next == nil { indicator.startAnimation(nil) } else { indicator.stopAnimation(nil) }
    layoutIndicator()
    needsDisplay = true
  }

  private func layoutIndicator() {
    if let progressFraction {
      let h = max(4, min(bounds.height, 8))
      let r = h * 0.5
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      trackLayer.frame = NSRect(
        x: 0, y: max(0, floor((bounds.height - h) * 0.5)), width: bounds.width, height: h)
      trackLayer.cornerRadius = r
      let filled = max(0, bounds.width * CGFloat(progressFraction))
      fillLayerBar.frame = NSRect(
        x: fillsFromRight ? bounds.width - filled : 0, y: 0, width: filled, height: h)
      fillLayerBar.cornerRadius = r
      CATransaction.commit()
    } else {
      let side = max(16, min(bounds.width, bounds.height))
      let target = NSRect(
        x: max(0, floor((bounds.width - side) * 0.5)),
        y: max(0, floor((bounds.height - side) * 0.5)), width: side, height: side)
      if indicator.frame != target { indicator.frame = target }
    }
  }

  /// AppKit has a dark spinner and a light one, and takes no other colour.
  private func inkAppearance() -> NSAppearance? {
    guard let ink else { return nil }
    let colour = macViewIsDark(self) ? ink.dark : ink.light
    let light = [24, 16, 8].reduce(0) { $0 + colour >> $1 & 255 } > 3 * 127
    return NSAppearance(named: light ? .darkAqua : .aqua)
  }

  override func updateLayer() {
    super.updateLayer()
    guard let layer else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    guard progressFraction != nil else {
      trackLayer.removeFromSuperlayer()
      indicator.appearance = inkAppearance()
      return
    }
    if trackLayer.superlayer !== layer { layer.addSublayer(trackLayer) }
    if fillLayerBar.superlayer !== trackLayer { trackLayer.addSublayer(fillLayerBar) }
    trackLayer.masksToBounds = true
    trackLayer.backgroundColor =
      hasAuthoredPaint
      ? NSColor.clear.cgColor
      : NSColor(white: macViewIsDark(self) ? 1 : 0, alpha: macViewIsDark(self) ? 0.16 : 0.10)
        .cgColor
    fillLayerBar.backgroundColor = NSColor.controlAccentColor.cgColor
    layoutIndicator()
  }

  override func layout() {
    super.layout()
    layoutIndicator()
  }

  override func resetForRecycle(newId: UInt32) {
    super.resetForRecycle(newId: newId)
    indicator.stopAnimation(nil)
    trackLayer.removeFromSuperlayer()
    progressFraction = nil
    setAccessibilityValue(nil)
  }
}

// An app whose tabs can be a sidebar links the concrete overload.
@inline(__always) private func pageBesideSidebar<T>(_: T) -> SessionView? { nil }
@inline(__always) private func previewPage<T>(_: T) -> SessionView? { nil }

// An app with a heading links the concrete overload.
@inline(__always) private func isMacHeading<T>(_: T) -> Bool { false }

@inline(__always) private func macCollectionElement<T>(_: T) -> Bool { false }

@MainActor private func listHit<T: NSView>(_ v: T, _ p: CGPoint) -> CGPoint? { p }

@inline(__always) func withPlatformPaint<T>(_ nodes: [UInt32], _: T) -> [UInt32] { nodes }
@inline(__always) func platformFill<T>(_: T, _: Snapshot, _: UInt32, _ paint: ExactScenePaint?)
  -> ExactScenePaint?
{ paint }
@inline(__always) func refreshPlatformFill<T>(_: T, _: Snapshot, _: UInt32, _: SceneBoxView) {}

@inline(__always) func platformPair<T>(_: T, _: Snapshot, _: UInt32, _: Bool) -> (UInt32, UInt32)? {
  nil
}

@inline(__always) func platformCaption<T>(_: SessionView, _: Snapshot, _ ink: T?) -> T? { ink }
@inline(__always) func needsCaptionRefresh<T>(_: T, _: Snapshot) -> Bool { false }
