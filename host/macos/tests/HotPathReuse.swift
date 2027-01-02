import Metal

func macButtonFaceSpec(_ snapshot: Snapshot, _ id: UInt32) -> MacButtonFaceSpec? {
  id == snapshot.accentButton ? MacButtonFaceSpec(style: .max) : nil
}

extension MacParagraph {
  static func isReader(_ view: NSView) -> Bool { false }
}

func macButtonBezel(_ style: UInt32) -> MacButtonFaceSpec.Bezel {
  style == .max ? .accent : .push
}

func newMacButtonCell() -> NSButtonCell { NSButtonCell(textCell: "") }
func fitMacStack(_ cell: NSButtonCell) -> Bool { false }
@MainActor func macApplyButtonAccent(_ face: MacButtonFace, _ accent: Bool, _ disabled: Bool) {
  face.applyAccent(accent, disabled: disabled)
}

struct MacFades {
  func compact(floor: Int) {}
  func retire(_ h: SessionView, _ s: Snapshot, _ r: [UInt32], _ w: Bool, _ c: (UInt32) -> Bool) {}
  func apply(_ h: SessionView, _ s: Snapshot, _ u: [UInt32]) {}
}

func syncMacSubtitles(_ host: SessionView, _ snapshot: Snapshot) {}
func refreshMacPageSelection(_ host: SessionView) {}
func trimMacDialogCaches(_ host: SessionView) {}
func trimMacWorkspaceCaches(_ host: SessionView) {}
func trimMacFontCaches(_ host: SessionView) {}
func trimMacImageCaches(_ host: SessionView) {}
func trimMacMaterialCaches(_ host: SessionView) {}

struct MacFieldMaterials {
  func compact(floor: Int) {}
  subscript(_ id: UInt32) -> NSView? { nil }
  func place(_ v: NSView, _ n: ExactSceneNode, _ s: Snapshot) {}
  func remove(_ id: UInt32) {}
}

@MainActor
private func checkLiveRecycleAndRetiredSubtreeLeaves() {
  let win = NSWindow(
    contentRect: NSRect(x: 0, y: 0, width: 320, height: 240),
    styleMask: [.titled], backing: .buffered, defer: false)
  win.appearance = NSAppearance(named: .aqua)
  let host = SessionView(frame: NSRect(x: 0, y: 0, width: 320, height: 240))
  host.wantsLayer = true
  win.contentView = host
  win.orderBack(nil)
  host.session = Unmanaged.passUnretained(host).toOpaque()

  let rowPaint = ExactScenePaint(
    background_light: 0xFFFF_FFFF, background_dark: 0x1E29_3BFF,
    bottom: 1, bottom_light: 0xE2E8_F0FF, bottom_dark: 0x3341_55FF)
  let box = SceneBoxView(nodeId: 10, frame: NSRect(x: 0, y: 0, width: 120, height: 40))
  box.paint = rowPaint
  box.needsDisplay = true
  host.addSubview(box)
  let beforeSame = captureRGBA(box)
  let borderLayerBefore = box.layer?.sublayers?.first
  precondition(borderLayerBefore != nil)
  box.setAccessibilityIdentifier("old-row")
  box.isDisabled = true
  box.listensHover = true
  box.autoresizingMask = [.minXMargin]
  box.resetForRecycle(newId: 11)
  precondition(box.nodeId == 11 && !box.isDisabled && !box.listensHover && box.axIdentifier.isEmpty)
  let row = box.frame
  box.resize(withOldSuperviewSize: NSSize(width: 280, height: host.bounds.height))
  precondition(box.frame == row, "recycled row followed its former pane's trailing edge")
  box.paint = rowPaint
  box.needsDisplay = true
  let afterSame = captureRGBA(box)
  precondition(beforeSame == afterSame, "live recycle changed pixels for identical paint")
  precondition(
    box.layer?.sublayers?.first === borderLayerBefore, "live recycle rebuilt unchanged border")
  box.resetForRecycle(newId: 12)
  box.paint = uniformRounded
  box.needsDisplay = true
  let afterChanged = captureRGBA(box)
  precondition(afterChanged != beforeSame, "live recycle failed to repaint changed paint")
  let snap = Snapshot()
  snap.shadows.insert(12)
  snap.wire = layeredWire
  let face = box.fillLayer!
  let child = CALayer()
  box.layer!.addSublayer(child)
  host.shadows.sync(box, 12, snap, host)
  let layers = box.layer!.sublayers!
  precondition(layers.count == 4 && layers.first === face && layers.last === child)
  // Only the inset that is offset to the right covers the left edge of the box.
  func covers(_ index: Int) -> Bool {
    let shape = layers[index] as! CAShapeLayer
    return shape.path!.contains(
      CGPoint(x: 2 - shape.shadowOffset.width, y: 20), using: .evenOdd)
  }
  precondition(!covers(1) && covers(2), "inset shadow order")
  let carrier = host.shadows.outerCarriers(for: 12)[0]
  carrier.removeFromSuperview()
  host.shadows.sync(box, 12, snap, host)
  precondition(carrier.superview === host, "a detached sibling must be reattached")
  snap.wire = shadowWire
  host.shadows.sync(box, 12, snap, host)
  precondition(box.layer!.sublayers!.elementsEqual([face, child], by: ===))
  host.shadows.retire(12)
  precondition(carrier.superview == nil)
  box.removeFromSuperview()

  let ctrl = SceneControlView(nodeId: 20, frame: NSRect(x: 0, y: 0, width: 80, height: 30))
  ctrl.paint = uniformRounded
  host.addSubview(ctrl)
  _ = captureRGBA(ctrl)
  ctrl.setPressed(true)
  ctrl.onPress = { _ in }
  ctrl.setAccessibilitySelected(true)
  ctrl.resetForRecycle(newId: 21)
  precondition(
    ctrl.nodeId == 21 && ctrl.onPress == nil && !ctrl.choiceSelected && ctrl.isPressable
      && ctrl.isFocusableNode)
  precondition(!ctrl.isAccessibilitySelected())
  ctrl.removeFromSuperview()

  // A reused card leaves its children where they are. A borderless one takes them back.
  let card = SceneBoxView(nodeId: 30, frame: NSRect(x: 0, y: 0, width: 80, height: 30))
  let clip = ExactSceneClipRect(node: 30, x: 1, y: 1, width: 78, height: 28)
  card.paint = uniformRounded
  card.applyClip(clip)
  let content = card.childContainer!
  let label = NSView(frame: NSRect(x: 2, y: 2, width: 20, height: 10))
  content.addSubview(label)
  let leaf = SceneIdentifiedView(frame: label.frame)
  let pad = SceneBoxView(nodeId: 33, frame: label.bounds)
  leaf.addSubview(pad)
  leaf.pad = pad
  content.addSubview(leaf)
  precondition(pad.enclosingBox === card, "a text's pad lost the clipped card around it")
  card.resetForRecycle(newId: 31)
  precondition(label.superview === content && content.layer?.mask == nil)
  card.paint = uniformRounded
  card.applyClip(clip)
  precondition(card.childContainer === content && content.layer?.mask != nil)
  card.frame.size = NSSize(width: 40, height: 15)
  card.setBoundsSize(NSSize(width: 80, height: 30))
  card.layoutSubtreeIfNeeded()
  precondition(content.frame.size == card.bounds.size, "a scaled card shrank its content")
  card.resetForRecycle(newId: 32)
  card.applyClip(nil)
  precondition(label.superview === card && card.childContainer == nil)

  // The app's window is a split view, which engages Auto Layout.
  let split = NSSplitViewController()
  let controller = NSViewController()
  controller.view = NSView()
  split.addSplitViewItem(NSSplitViewItem(viewController: controller))
  let pane = NSWindow(contentViewController: split)
  pane.setContentSize(NSSize(width: 200, height: 100))
  let page = NSView(frame: controller.view.bounds)
  controller.view.addSubview(page)
  let framed = SceneBoxView(nodeId: 34, frame: NSRect(x: 10, y: 10, width: 80, height: 30))
  framed.paint = uniformRounded
  framed.applyClip(clip)
  page.addSubview(framed)
  pane.layoutIfNeeded()
  precondition(framed.frame.size == NSSize(width: 80, height: 30), "Auto Layout emptied a card")
  precondition(framed.childContainer?.frame == framed.bounds)

  // A glass group holds the content. Without a border the clip covers the whole box.
  let glass = NSView(frame: card.bounds)
  glass.addSubview(card.makeContent())
  card.addSubview(glass)
  card.applyClip(clip)
  precondition(card.layer?.mask != nil && card.childContainer?.layer?.mask == nil)
  card.isPressable = true
  func hit(_ x: CGFloat, _ y: CGFloat) -> NSView? {
    card.hitTest(card.convert(NSPoint(x: x, y: y), to: card.superview))
  }
  precondition(hit(0.5, 15) == nil, "a clipped edge took a click")
  card.paint = uniformRounded
  card.applyClip(clip)
  precondition(card.layer?.mask == nil && card.childContainer?.layer?.mask != nil)
  precondition(card.childContainer?.superview === glass)
  precondition(hit(0.5, 15) === card, "the border missed a click")
  precondition(hit(0.2, 0.2) == nil, "a transparent corner took a click")

  var revNum: UInt64 = 0
  // Keep the style row when a visible child takes over from the native caption.
  // Contract refuses an explicit button style with an arbitrary child box.
  host.snapshot = Snapshot()
  host.snapshot?.accentButton = 1
  for boxed in [false, true, false] {
    try! host.apply(
      makeRevision(&revNum, whole: true, roots: [1]) { rev, add in
        add(1, .button, SceneFlag.disabled, 0, 0, 120, 40, [2])
        add(2, .box, 0, 0, 0, boxed ? 20 : 0, boxed ? 20 : 0, [])
        rev.paints[2] = rowPaint
      })
    let button = host.views[1] as! SceneControlView
    let cell = button.subviews.compactMap { $0 as? MacButtonFace }.first?.cell
    let appKit = NSButton()
    if let cell { appKit.cell = cell }
    precondition(boxed ? cell == nil : cell?.isEnabled == false && appKit.bezelColor == nil)
    precondition(button.alphaValue == (boxed ? 0.45 : 1), "Dim a disabled button exactly once")
  }
  host.snapshot?.accentButton = nil

  func mountDrawer(
    open: Bool, gen: UInt32, whole: Bool, labelWidth: Float = 100, collapsed: Bool = false
  ) {
    let base: UInt32 = 500 + gen * 20
    try! host.apply(
      makeRevision(&revNum, whole: whole, roots: [1]) { rev, add in
        add(1, .box, 0, 0, 0, 320, 240, open ? [2] : [])
        if open {
          add(2, .box, 0, 10, 12, 300, 200, [3])
          add(3, .box, 0, 8, 6, 280, 180, [4])
          add(4, .box, SceneFlag.nativeHover, 4, 2, 260, 160, [base, base + 1, base + 2])
          rev.paints[4] = uniformRounded
          add(base, .box, 0, 0, 0, 100, 24, [])
          rev.paints[base] = rowPaint
          if collapsed { rev.transforms = [.init(node: base + 1, scale: 0)] }
          let visible = labelWidth > 0
          add(base + 1, .text, 0, 0, visible ? 30 : 0, labelWidth, visible ? 20 : 0, [])
          add(base + 2, .box, SceneFlag.focusable, 0, 60, 100, 24, [])
          rev.paints[base + 2] = rowPaint
        } else {
          let prevBase: UInt32 = 500 + (gen - 1) * 20
          for id in [2, 3, 4, prevBase, prevBase + 1, prevBase + 2] {
            rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: UInt64(id)))
          }
        }
      })
  }
  mountDrawer(open: true, gen: 1, whole: true)
  // The two layout-only ancestors contribute (10, 12) and (8, 6).
  let drawerView = host.views[4]!
  precondition(drawerView.frame.origin == CGPoint(x: 22, y: 20), "recursive cachedPlacement drift")
  let leafBox = host.views[520]!
  let leafText = host.views[521]!
  let oldFrame = leafText.frame
  let focusableLeaf = host.views[522]!
  // A child starts on the border. The padding clip delimits both paint and clicks.
  let edge = NSPoint(x: 22.5, y: 92)
  precondition(drawerView.hitTest(edge) === focusableLeaf)
  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
      rev.presented = [4]
      rev.clips = [.init(node: 4, x: 1, y: 1, width: 258, height: 158)]
    })
  drawerView.updateLayer()
  guard drawerView.layer?.mask == nil, drawerView.layer?.borderWidth == 1,
    let mask = leafBox.superview?.layer?.mask as? CAShapeLayer, mask.frame == drawerView.bounds,
    let path = mask.path, path.boundingBox == drawerView.bounds.insetBy(dx: 1, dy: 1),
    !path.contains(CGPoint(x: 2, y: 2)), path.contains(CGPoint(x: 2, y: 72))
  else { fatalError("padding clip lost the border or exposed child paint") }
  precondition(drawerView.hitTest(edge) === drawerView)
  precondition(drawerView.hitTest(NSPoint(x: 24, y: 92)) === focusableLeaf)
  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
      rev.removals.append(.init(table: SceneTable.cliprect.rawValue, key: 4))
    })
  precondition(drawerView.hitTest(edge) === focusableLeaf)
  mountDrawer(open: false, gen: 2, whole: false)
  precondition(!host.retiredViews.isEmpty, "clean nested drawer leaves must enter retiredViews")
  precondition(
    leafText.superview == nil && !oldFrame.isEmpty && leafText.frame == oldFrame,
    "a detached label took an intermediate frame")
  mountDrawer(open: true, gen: 2, whole: false, labelWidth: 120)
  let reopenedBoxes = [host.views[4], host.views[540], host.views[542]]
  precondition(
    reopenedBoxes.contains { $0 === leafBox },
    "clean retired leaf box must be reused on drawer reopen")
  precondition(
    host.views[541] === leafText, "clean retired leaf text must be reused on drawer reopen")
  precondition(leafText.frame.size == CGSize(width: 120, height: 20))
  precondition(
    !reopenedBoxes.contains { $0 === focusableLeaf }, "focusable leaf must never be pooled")
  mountDrawer(open: false, gen: 3, whole: false)
  mountDrawer(open: true, gen: 3, whole: false, collapsed: true)
  precondition(host.views[561] === leafText && leafText.isHidden)
  precondition(leafText.frame == .zero, "singular placement inherited the old frame")
  mountDrawer(open: false, gen: 4, whole: false)
  mountDrawer(open: true, gen: 4, whole: false)
  precondition(host.views[581] === leafText && !leafText.isHidden && leafText.frame.width == 100)
  mountDrawer(open: false, gen: 5, whole: false)
  mountDrawer(open: true, gen: 5, whole: false, labelWidth: 0)
  precondition(host.views[601] === leafText && leafText.frame == .zero && leafText.bounds == .zero)
}

final class ScaledWindow: NSWindow {
  var forcedScale: CGFloat = 2.0
  override var backingScaleFactor: CGFloat { forcedScale }
}

final class ReferenceDrawShadowView: NSView {
  let color: CGColor
  let offset: CGSize
  let blur, corner: CGFloat
  let rect: CGRect
  let box: (CGRect, CGFloat)
  init(
    frame: NSRect, color: CGColor, offset: CGSize, blur: CGFloat, rect: CGRect, corner: CGFloat,
    box: (CGRect, CGFloat)
  ) {
    self.box = box
    self.color = color
    self.offset = offset
    self.blur = blur
    self.rect = rect
    self.corner = corner
    super.init(frame: frame)
    wantsLayer = true
    layer?.masksToBounds = false
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  override func draw(_ dirtyRect: NSRect) {
    guard let ctx = NSGraphicsContext.current?.cgContext else { return }
    ctx.saveGState()
    let down = superview!.isFlipped ? offset.height : -offset.height
    ctx.setShadow(
      offset: CGSize(width: offset.width + bounds.width, height: down),
      blur: blur, color: color)
    let path = CGPath(roundedRect: rect, cornerWidth: corner, cornerHeight: corner, transform: nil)
    ctx.addRect(bounds)
    ctx.addPath(CGPath(roundedRect: box.0, cornerWidth: box.1, cornerHeight: box.1, transform: nil))
    ctx.clip(using: .evenOdd)
    ctx.translateBy(x: -bounds.width, y: 0)
    ctx.addPath(path)
    ctx.setFillColor(CGColor(gray: 0, alpha: 1))
    ctx.fillPath()
    ctx.restoreGState()
  }
}

@MainActor private func checkSharpInsets() {
  let win = ScaledWindow(
    contentRect: NSRect(x: 0, y: 0, width: 80, height: 60), styleMask: [.titled],
    backing: .buffered, defer: false)
  win.forcedScale = 1
  let host = SessionView(frame: win.contentView!.bounds)
  host.wantsLayer = true
  win.contentView = host
  for (wire, ring) in [(lineWire, false), (ringWire, true)] {
    let snap = Snapshot()
    (snap.wire, snap.shadows) = (wire, [1])
    snap.paints[1] = ExactScenePaint()
    let box = SceneBoxView(nodeId: 1, frame: NSRect(x: 10, y: 10, width: 40, height: 20))
    host.addSubview(box)
    let shadows = MacBoxShadowHost()
    shadows.sync(box, 1, snap, host)
    let edge = box.layer!.sublayers!.last as! CAShapeLayer
    precondition(edge.shadowOpacity == 0, "a sharp inset shadow draws offscreen")
    let rep = box.bitmapImageRepForCachingDisplay(in: box.bounds)!
    box.cacheDisplay(in: box.bounds, to: rep)
    let scale = rep.pixelsWide / 40
    func alpha(_ x: Int, _ y: Int) -> CGFloat {
      rep.colorAt(x: x * scale, y: y * scale)!.alphaComponent
    }
    let half = { (value: CGFloat) in abs(value - 0.5) < 0.02 }
    precondition(half(alpha(20, 0)) && half(alpha(20, 1)), "the top edge has another ink")
    precondition(alpha(20, 2) == 0 && alpha(20, 10) == 0, "the inside of the box is painted")
    for (x, y) in [(20, 19), (0, 10), (39, 10)] {
      precondition(ring ? half(alpha(x, y)) : alpha(x, y) == 0, "wrong edge at \(x), \(y)")
    }
    shadows.retire(1)
    box.removeFromSuperview()
  }
}

/// A soft inset falls from the top edge in a cached picture, whichever way the parent counts.
@MainActor private func checkSoftInsets() {
  for flip in [true, false] {
    let host = SessionView(frame: NSRect(x: 0, y: 0, width: 80, height: 60))
    host.wantsLayer = true
    host.flip = flip
    let snap = Snapshot()
    (snap.wire, snap.shadows) = (softWire, [1])
    snap.paints[1] = ExactScenePaint()
    let box = SceneBoxView(nodeId: 1, frame: host.bounds)
    host.addSubview(box)
    let shadows = MacBoxShadowHost()
    shadows.sync(box, 1, snap, host)
    let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
    host.cacheDisplay(in: host.bounds, to: rep)
    let scale = rep.pixelsWide / 80
    let ink = (0..<60).map { rep.colorAt(x: 40 * scale, y: $0 * scale)!.alphaComponent }
    precondition(ink[2] > 0.4 && ink[57] < 0.2, "soft inset upside down, flipped \(flip): \(ink)")
    precondition(ink.max()! < 0.52, "the spread of a soft inset is opaque: \(ink)")
    // Core Animation and cacheDisplay disagree on the sign of this height.
    let shape = box.layer!.sublayers!.last as! CAShapeLayer
    precondition(shape.shadowOffset.height == 0, "a soft inset has two directions")
    shadows.retire(1)
  }
}

/// The shadows of a card that rounds only its top corners are square at the bottom.
@MainActor private func checkUnevenCorners() {
  let host = SessionView(frame: NSRect(x: 0, y: 0, width: 80, height: 60))
  host.wantsLayer = true
  let box = SceneBoxView(nodeId: 1, frame: NSRect(x: 10, y: 10, width: 60, height: 40))
  host.addSubview(box)
  let snap = Snapshot()
  let shadows = MacBoxShadowHost()
  snap.shadows = [1]
  // The ink at a point of the box.
  func ink(_ wire: String) -> (Int, Int) -> CGFloat {
    snap.wire = wire
    shadows.sync(box, 1, snap, host)
    let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
    host.cacheDisplay(in: host.bounds, to: rep)
    let scale = rep.pixelsWide / 80
    return { rep.colorAt(x: ($0 + 10) * scale, y: ($1 + 10) * scale)!.alphaComponent }
  }
  // The top left radius is the whole height, more than half of the box.
  snap.paints[1] = ExactScenePaint(
    top_left_x: 40, top_left_y: 40, top_right_x: 12, top_right_y: 12)
  for (name, wire, out) in [("ring", haloWire, 4), ("line", ringWire, 0), ("soft", softWire, 0)] {
    let at = ink(wire)
    let (right, bottom) = (59 + out, 39 + out)
    precondition(at(-out, -out) == 0 && at(right, -out) == 0, "\(name): ink past a round corner")
    precondition(
      at(-out, bottom) > 0.3 && at(right, bottom) > 0.3, "\(name): a square corner is cut")
    precondition(out == 0 || at(34, -3) > 0.4, "\(name): the stretched middle bends the corner")
  }
  // A transform changes the frame of a view, not the box that its insets are drawn in.
  func outline() -> CGPath { (box.layer!.sublayers!.last as! CAShapeLayer).path! }
  let whole = outline()
  box.setFrameSize(NSSize(width: 30, height: 20))
  box.setBoundsSize(NSSize(width: 60, height: 40))
  shadows.sync(box, 1, snap, host)
  precondition(outline() == whole, "a scaled box has other corners")
  box.setFrameSize(NSSize(width: 60, height: 40))
  box.setBoundsSize(NSSize(width: 60, height: 40))
  snap.paints[1] = ExactScenePaint(
    top_left_x: 40, top_left_y: 40, top_right_x: 40, top_right_y: 40, bottom_right_x: 40,
    bottom_right_y: 40, bottom_left_x: 40, bottom_left_y: 40)
  precondition(ink(ringWire)(0, 39) == 0, "the bottom corners stayed square")
  precondition(box.layer!.sublayers!.last!.mask == nil, "equal corners pay for a mask")
  shadows.retire(1)
}

/// A shadow larger than one bitmap can be keeps its memory small and its edge at the box sharp.
@MainActor private func checkLargeShadows() {
  for flip in [true, false] {
    let host = SessionView(frame: NSRect(x: 0, y: 0, width: 80, height: 60))
    host.wantsLayer = true
    host.flip = flip
    let box = SceneBoxView(nodeId: 1, frame: NSRect(x: 10, y: 10, width: 60, height: 40))
    host.addSubview(box)
    let (snap, shadows) = (Snapshot(), MacBoxShadowHost())
    snap.shadows = [1]
    snap.paints[1] = ExactScenePaint(
      top_left_x: 12, top_left_y: 12, top_right_x: 12, top_right_y: 12)
    for (name, wire) in [("hard", dimWire), ("soft", glowWire), ("moved", movedWire)] {
      snap.wire = wire
      shadows.sync(box, 1, snap, host)
      let carrier = shadows.outerCarriers(for: 1)[0]
      carrier.updateLayer()
      let shape = carrier.layer!.sublayers![0]
      precondition(
        [shape, shape.mask ?? shape].allSatisfy { $0.contentsScale == 2 },
        "\(name): a path drawn at the scale of points")
      let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
      host.cacheDisplay(in: host.bounds, to: rep)
      let scale = rep.pixelsWide / 80
      let shown = renderedRGBA(host)
      // The ink at a point of the box, in a cached picture and on screen. Only a flipped host
      // renders from the bottom row up.
      func ink(_ x: Int, _ y: Int) -> [CGFloat] {
        let (x, y) = (x + 10, y + 10)
        return [
          rep.colorAt(x: x * scale, y: y * scale)!.alphaComponent,
          CGFloat(shown[((flip ? 59 - y : y) * 80 + x) * 4 + 3]) / 255,
        ]
      }
      // The shadow that moved down starts at the top edge of the box.
      let above = ink(30, -3)
      precondition(name != "moved" || above.allSatisfy { $0 < 0.3 }, "\(name) above: \(above)")
      for (x, y) in [(30, -3), (0, 0), (59, 0), (-3, 30), (62, 30), (30, 42)]
      where name != "moved" || y > 20 {
        precondition(ink(x, y).allSatisfy { abs($0 - 0.5) < 0.03 }, "\(name): \(ink(x, y))")
      }
      for (x, y) in [(30, 1), (1, 20), (58, 20), (30, 38), (1, 38), (58, 38)] {
        precondition(ink(x, y).allSatisfy { $0 == 0 }, "\(name) under the box: \(ink(x, y))")
      }
      func bytes(_ layer: CALayer) -> Int {
        let image = layer.contents.map { $0 as! CGImage }
        return (layer.sublayers ?? []).map(bytes).reduce(
          (image?.bytesPerRow ?? 0) * (image?.height ?? 0), +)
      }
      let size = bytes(carrier.layer!)
      precondition(size <= 32 << 20, "\(name): a shadow of \(size) bytes")
    }
    shadows.retire(1)
  }
}

/// The picture that Core Animation shows, from the bottom row up.
@MainActor private func renderedRGBA(_ view: NSView) -> [UInt8] {
  let (w, h) = (Int(view.bounds.width), Int(view.bounds.height))
  let device = MTLCreateSystemDefaultDevice()!
  let format = MTLTextureDescriptor.texture2DDescriptor(
    pixelFormat: .rgba8Unorm, width: w, height: h, mipmapped: false)
  (format.usage, format.storageMode) = ([.renderTarget, .shaderRead], .shared)
  let texture = device.makeTexture(descriptor: format)!
  let queue = device.makeCommandQueue()!
  let renderer = CARenderer(
    mtlTexture: texture, options: [kCARendererMetalCommandQueue: queue])
  (renderer.layer, renderer.bounds) = (view.layer, view.bounds)
  CATransaction.flush()
  renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
  renderer.addUpdate(renderer.bounds)
  renderer.render()
  renderer.endFrame()
  let fence = queue.makeCommandBuffer()!
  fence.commit()
  fence.waitUntilCompleted()
  var bytes = [UInt8](repeating: 0, count: w * h * 4)
  texture.getBytes(
    &bytes, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
  return bytes
}

/// An inset shadow starts inside the border of its box. The letters are Chromium's pixels from the
/// top, bottom and left edges and at two points of the top left corner's diagonal: blue border, red
/// shadow at half opacity, white box.
@MainActor private func checkInsetsInsideBorders() {
  let blue: UInt32 = 0x0000_ffff
  func paint(_ edge: Float, _ top: Float, _ low: Float) -> ExactScenePaint {
    ExactScenePaint(
      background_light: 0xffff_ffff, top: edge, right: edge, bottom: 3, left: edge,
      top_light: blue, right_light: blue, bottom_light: blue, left_light: blue,
      top_left_x: top, top_left_y: top, top_right_x: top, top_right_y: top,
      bottom_right_x: low, bottom_right_y: low, bottom_left_x: low, bottom_left_y: low)
  }
  let line = ["BBBrwww", "BBBwwww", "BBBwwww", "ww"]
  let ring = ["BBBrrww", "BBBrrww", "BBBrrww"]
  let open = (["rwwwwww", "BBBwwww", "wwwwwww", "ww"], ["rrwwwww", "BBBrrww", "rrwwwww", "ww"])
  let boxes = [
    ("square", paint(3, 0, 0), line, ring + ["ww"]),
    ("half round", paint(3, 8, 0), line, ring + ["rw"]),
    ("round", paint(3, 8, 8), line, ring + ["rw"]),
    ("underlined", paint(0, 8, 8), open.0, open.1),
  ]
  let host = SessionView(frame: NSRect(x: 0, y: 0, width: 80, height: 60))
  // The paints below have light colors only, and the Mac may be in dark mode.
  host.appearance = NSAppearance(named: .aqua)
  host.wantsLayer = true
  host.layer!.backgroundColor = packedCGColor(0xffff_ffff)
  let box = SceneBoxView(nodeId: 1, frame: NSRect(x: 10, y: 10, width: 60, height: 40))
  host.addSubview(box)
  let (snap, shadows) = (Snapshot(), MacBoxShadowHost())
  snap.shadows = [1]
  func check(_ name: String, _ paint: ExactScenePaint, _ wire: String, _ want: [String]) {
    box.paint = paint
    (snap.wire, snap.paints[1]) = (wire, paint)
    shadows.sync(box, 1, snap, host)
    box.updateLayer()
    let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
    host.cacheDisplay(in: host.bounds, to: rep)
    let scale = rep.pixelsWide / 80
    let screen = renderedRGBA(host)
    func cached(_ x: Int, _ y: Int) -> [Int] {
      let ink = rep.colorAt(x: x * scale, y: y * scale)!
      return [ink.redComponent, ink.greenComponent, ink.blueComponent].map { Int($0 * 255) }
    }
    func shown(_ x: Int, _ y: Int) -> [Int] {
      (0..<3).map { Int(screen[((59 - y) * 80 + x) * 4 + $0]) }
    }
    for (way, at) in [("picture", cached), ("screen", shown)] {
      func letters(_ steps: Range<Int>, _ point: (Int) -> (Int, Int)) -> String {
        steps.map { step in
          let (x, y) = point(step)
          let c = at(x + 10, y + 10)
          if c[2] > 200 && max(c[0], c[1]) < 60 { return "B" }
          if c.min()! > 230 { return "w" }
          return c[0] > 200 && abs(c[1] - 127) < 24 && abs(c[2] - 127) < 24 ? "r" : "?"
        }.joined()
      }
      let got = [
        letters(0..<7) { (30, $0) }, letters(0..<7) { (30, 39 - $0) },
        letters(0..<7) { ($0, 20) }, letters(5..<7) { ($0, $0) },
      ]
      precondition(got == want, "\(way) of a \(name): \(got), not \(want)")
    }
  }
  // A box that clips draws its border on another layer. Only the edges differ between the last two.
  for clips in [false, true] {
    box.layer!.masksToBounds = clips
    let kind = clips ? "box that clips" : "box"
    for (name, paint, line, _) in boxes { check("\(name) \(kind)", paint, hairWire, line) }
    for (name, paint, _, ring) in boxes { check("\(name) \(kind)", paint, ringWire, ring) }
  }
  shadows.retire(1)
}

@MainActor private func checkOuterShadows() {
  checkSharpInsets()
  checkSoftInsets()
  checkUnevenCorners()
  checkInsetsInsideBorders()
  checkLargeShadows()
  func pixels(_ x: CGFloat, _ y: CGFloat) -> Data {
    let image = MacOuterShadowView.Raster(
      color: 20, offset: CGSize(width: x, height: y), blur: 2, corner: 6, inset: 12, spread: 0,
      size: CGSize(width: 64, height: 48), scale: 2
    ).draw()!
    return image.dataProvider!.data! as Data
  }
  let expected = pixels(-2, 1.5)
  precondition(
    expected.contains { $0 != 0 } && pixels(-1.75, 1.25) == expected,
    "shadow shifted at a half pixel")

  let drop = MacOuterShadowView.Raster(
    color: 0xff, offset: CGSize(width: 0, height: 6), blur: 4, corner: 6, inset: 16,
    spread: -2, size: CGSize(width: 80, height: 64)
  ).draw()!
  let bytes = drop.dataProvider!.data! as Data
  func alpha(_ y: Int) -> UInt8 { bytes[y * drop.bytesPerRow + 40 * 4 + 3] }
  precondition(alpha(14) == 0 && alpha(49) > 0, "positive offsets fall below the box")
  precondition((16..<48).allSatisfy { alpha($0) == 0 }, "negative spread exposed the shadow")

  let parsed = ShadowWire.decode(shadowWire)!
  let outerSpec = parsed.first(where: { !$0.inset })!
  let sizes: [(String, CGSize, CGFloat, Bool)] = [
    ("row", CGSize(width: 480, height: 68), 0, false),
    ("drawer", CGSize(width: 240, height: 340), 8, true),
    ("small", CGSize(width: 60, height: 40), 6, false),
    ("pill", CGSize(width: 480, height: 40), 999, false),
  ]
  let shadowHost = MacBoxShadowHost()
  for scale: CGFloat in [1, 2] {
    for flip in [true, false] {
      for (name, sz, cr, dark) in sizes {
        let pad = ceil(
          CGFloat(outerSpec.blur) * 2 + max(0, CGFloat(outerSpec.spread))
            + max(abs(CGFloat(outerSpec.offsetX)), abs(CGFloat(outerSpec.offsetY))) + 4)
        let win = ScaledWindow(
          contentRect: NSRect(
            x: 0, y: 0, width: sz.width + 2 * pad + 40, height: sz.height + 2 * pad + 40),
          styleMask: [.titled], backing: .buffered, defer: false)
        win.forcedScale = scale
        let host = SessionView(frame: win.contentView!.bounds)
        host.wantsLayer = true
        host.isDarkAppearance = dark
        host.flip = flip
        win.contentView = host
        let snap = Snapshot()
        let paint = ExactScenePaint(
          top_left_x: Float(cr), top_left_y: Float(cr), top_right_x: Float(cr),
          top_right_y: Float(cr), bottom_right_x: Float(cr), bottom_right_y: Float(cr),
          bottom_left_x: Float(cr), bottom_left_y: Float(cr))
        snap.paints[1] = paint
        snap.shadows.insert(1)
        let target = NSView(
          frame: NSRect(x: pad + 10, y: pad + 10, width: sz.width, height: sz.height))
        target.wantsLayer = true
        host.addSubview(target)
        shadowHost.sync(target, 1, snap, host)
        let carrier = shadowHost.outerCarriers(for: 1)[0]
        let got = captureRGBA(host)

        let bitmap = carrier.layer!.contents as! CGImage
        let rgba = dark ? outerSpec.darkRgba : outerSpec.lightRgba
        let bytes = bitmap.dataProvider!.data! as Data
        var peak: UInt8 = 0
        for y in 0..<bitmap.height {
          let row = y * bitmap.bytesPerRow
          for x in 0..<bitmap.width {
            peak = max(peak, bytes[row + 4 * x + 3])
          }
        }
        precondition(peak <= UInt8(rgba & 255), "shadow alpha \(peak) exceeded \(rgba & 255)")
        if name != "small" {
          precondition(bitmap.width < Int(carrier.bounds.width * scale), "full-width shadow image")
        }
        target.setFrameOrigin(NSPoint(x: target.frame.minX + 6, y: target.frame.minY + 4))
        shadowHost.sync(target, 1, snap, host)
        precondition(
          carrier.frame.origin == NSPoint(x: 16, y: 14), "origin-only shadow shift mismatch")
        precondition(
          (carrier.layer?.contents as AnyObject?) === bitmap, "origin-only shift redrew shadow")
        target.isHidden = true
        shadowHost.sync(target, 1, snap, host)
        precondition(shadowHost.outerCarriers(for: 1).isEmpty && carrier.superview == nil)
        target.isHidden = false
        shadowHost.sync(target, 1, snap, host)
        let restored = shadowHost.outerCarriers(for: 1)[0]
        restored.updateLayer()
        precondition(restored.layer?.contents as AnyObject? === bitmap, "lost cached shadow")
        shadowHost.retire(1)
        target.removeFromSuperview()

        let sRect = CGRect(x: pad, y: pad, width: sz.width, height: sz.height).insetBy(
          dx: -CGFloat(outerSpec.spread), dy: -CGFloat(outerSpec.spread))
        let clampedCr =
          cr <= 0
          ? 0 : min(max(0, cr + CGFloat(outerSpec.spread)), min(sRect.width, sRect.height) * 0.5)
        let refView = ReferenceDrawShadowView(
          frame: NSRect(x: 10, y: 10, width: sz.width + 2 * pad, height: sz.height + 2 * pad),
          color: packedCGColor(rgba),
          offset: CGSize(width: CGFloat(outerSpec.offsetX), height: CGFloat(outerSpec.offsetY)),
          blur: CGFloat(outerSpec.blur), rect: sRect, corner: clampedCr,
          box: (
            CGRect(x: pad, y: pad, width: sz.width, height: sz.height),
            min(cr, min(sz.width, sz.height) / 2)
          ))
        host.addSubview(refView)
        let ref = captureRGBA(host)
        precondition(
          ref.contains { $0 != 0 } && got == ref, "shadow \(name), \(scale)x, flipped \(flip)")
      }
    }
  }
}

@MainActor private func checkIdleTrim() {
  let host = SessionView(frame: NSMakeRect(0, 0, 320, 240))
  host.session = Unmanaged.passUnretained(host).toOpaque()
  var revision: UInt64 = 0
  let ids = Array(UInt32(2)..<258)
  func apply(_ mounted: [UInt32]) {
    try! host.apply(
      makeRevision(&revision, whole: true, roots: [1]) { _, add in
        add(1, .box, 0, 0, 0, 320, 240, mounted)
        for id in mounted { add(id, .button, 0, 0, 0, 40, 20, []) }
      })
  }
  apply(ids)
  let peak = host.views.capacity
  precondition(host.views[2] is SceneControlView)
  apply([])
  precondition(host.views.capacity < peak && host.retiredViews.isEmpty)
  host.scrollReports.textImages = MacRowImages()
  let trim = host.idleTrim!
  let before = Date()
  trim.fireDate = .distantPast
  apply([])
  precondition(host.idleTrim === trim && trim.fireDate > before, "a commit lost the pending trim")

  let list = SceneScrollView(nodeId: 3, frame: host.bounds)
  host.views[3] = list
  list.host = host
  list.isLiveScrolling = true
  trim.fire()
  precondition(host.scrollReports.textImages != nil, "trim ran during a live gesture")
  list.isLiveScrolling = false
  host.idleTrim!.fire()
  precondition(host.scrollReports.textImages == nil && host.idleTrim == nil)
  apply([])
  precondition(host.idleTrim == nil, "an ordinary commit armed an idle timer")

  list.updateExtent(CGSize(width: 320, height: 2000))
  autoreleasepool {
    for _ in 0..<20 {
      let label = SceneIdentifiedView(frame: NSMakeRect(0, 1500, 80, 20))
      list.flippedDoc.addSubview(label)
      precondition(deferMacScrollText(label))
      label.removeFromSuperview()
    }
  }
  precondition(list.deferredDisplays != nil && list.deferredDisplays!.allObjects.isEmpty)
  list.flushDeferredDisplays()
  precondition(list.deferredDisplays == nil, "dead weak entries kept the display table alive")

  var dict = Dictionary(uniqueKeysWithValues: (0..<2000).map { ($0, $0) })
  var set = Set(dict.keys)
  var array = Array(0..<2000)
  let keep = Array(0..<50)
  for i in 50..<2000 {
    dict.removeValue(forKey: i)
    set.remove(i)
  }
  array.removeLast(1950)
  compactMacDict(&dict, floor: 64)
  compactMacSet(&set, floor: 64)
  compactMacArray(&array, floor: 64)
  precondition(dict.capacity < 200 && dict.count == 50 && keep.allSatisfy { dict[$0] == $0 })
  precondition(set.capacity < 200 && set == Set(keep))
  precondition(array.capacity < 200 && array == keep)
  dict.removeAll(keepingCapacity: true)
  compactMacDict(&dict, floor: 0)
  precondition(dict.capacity == 0)
}

func addMacEditorKeepers(_ set: inout Set<UInt32>, _ revision: Revision) {}
