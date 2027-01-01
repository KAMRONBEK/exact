import AppKit

/// A plain, single-selection tab or radio row owns one focus stop. Its scene buttons
/// remain the action targets and take over again if the row changes shape.
final class MacTabStrip: MacSegments {
  private var buttons: [SceneControlView] = []

  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }

  var selectedNode: UInt32? {
    buttons.indices.contains(selection) ? buttons[selection].nodeId : nil
  }

  static func inGroup(_ view: NSView?) -> MacTabStrip? {
    (view as? SceneBoxView)?.subviews.first { $0 is MacTabStrip } as? MacTabStrip
  }

  static func sync(_ host: SessionView, _ snapshot: Snapshot, _ ids: [UInt32]) {
    var groups = Set<UInt32>()
    for id in ids {
      if macTabContainer(snapshot, id) || inGroup(host.views[id]) != nil {
        groups.insert(id)
      }
      if let parent = UInt32(exactly: snapshot.parent(id)), macTabContainer(snapshot, parent) {
        groups.insert(parent)
      }
    }
    for id in groups {
      guard let group = host.views[id] as? SceneBoxView else { continue }
      let existing = inGroup(group)
      let hidden = snapshot.isAccessibilityHidden(id)
      let row = tabs(in: group, host, snapshot, hidden)
      #if DEVELOPMENT
        snapshot.reportSegments(id, joined: row != nil)
      #endif
      guard let row else {
        guard let existing else { continue }
        group.axHidden = hidden
        existing.restoreButtons(in: group)
        host.keyViewLoopDirty = true
        continue
      }
      let strip = existing ?? MacTabStrip(frame: .zero)
      if existing == nil {
        strip.prepare()
        strip.segmentStyle = .rounded
        group.addSubview(strip)
      }
      group.axHidden = true
      let enabled = strip.acceptsFirstResponder
      strip.applySize(row.size)
      strip.configure(snapshot, group, row.buttons, row.selection, hidden, radio: row.radio)
      if existing == nil || enabled != strip.acceptsFirstResponder { host.keyViewLoopDirty = true }
    }
  }

  private func applySize(_ size: NSControl.ControlSize) {
    guard controlSize != size else { return }
    controlSize = size
    // The font observer would start another sync while this one is measuring the strip.
    super.font = .systemFont(ofSize: NSFont.systemFontSize(for: size))
  }

  private func restoreButtons(in group: SceneBoxView) {
    let restored = buttons.filter { $0.superview === group }
    for button in restored { button.isHidden = false }
    if let window, window.firstResponder === self {
      let eligible = restored.filter { $0.acceptsFirstResponder && !$0.isHiddenOrHasHiddenAncestor }
      let target = eligible.first { $0.choiceSelected } ?? eligible.first
      window.makeFirstResponder(target)
    }
    removeFromSuperview()
  }

  private static func tabs(
    in group: SceneBoxView, _ host: SessionView, _ snapshot: Snapshot, _ hidden: Bool
  )
    -> (buttons: [SceneControlView], selection: Int, radio: Bool, size: NSControl.ControlSize)?
  {
    let role = snapshot.role(group.nodeId)
    let own: ExactSceneAuthored? = snapshot.row(group.nodeId, .authored)
    guard macTabContainer(role), (own?.state ?? 0) & macCustomSegmentsMask == 0,
      !group.hasAuthoredPaint, !group.isPressable, !group.pointerEventsNone
    else { return nil }
    let radio = role == .radiogroup
    let itemRole: SceneRole = radio ? .radio : .tab
    let mask = radio ? macCheckedMask : macSelectedMask
    let children = snapshot.children(group.nodeId)
    guard children.count >= 2 else { return nil }
    var tabs: [SceneControlView] = []
    var selected: Int?
    var size: UInt32?
    for child in children {
      guard let button = host.views[child] as? SceneControlView, button.superview === group,
        button.isPressable, !button.hasAuthoredPaint, !button.pointerEventsNone,
        !button.listensKey, !button.listensHover, snapshot.role(child) == itemRole,
        button.axHidden == hidden,
        button.frame.width > 0, button.frame.height > 0,
        let node = snapshot.node(child), node.kind == SceneKind.button.rawValue,
        let authored: ExactSceneAuthored = snapshot.row(child, .authored)
      else { return nil }
      if radio {
        let raw = button.face?.faceSpec.controlSize ?? 0
        let current = raw == 0 ? 3 : raw
        if let size, size != current { return nil }
        size = current
      }
      let labels = snapshot.children(child)
      // AppKit draws a segment's template in its own ink. Another picture stays a button.
      guard labels.count == 1, let label = snapshot.node(labels[0]), label.width == 0,
        !button.axLabel.isEmpty,
        label.kind == SceneKind.text.rawValue
          ? button.axLabel == snapshot.text(labels[0]) : radio && button.symbol?.isTemplate == true
      else { return nil }
      if let previous = tabs.last?.frame {
        let next = button.frame
        let leftward = next.minX < previous.minX
        guard abs(leftward ? next.maxX - previous.minX : previous.maxX - next.minX) <= 1,
          tabs.count == 1 || leftward == (previous.minX < tabs[0].frame.minX),
          previous.minY == next.minY, previous.height == next.height
        else { return nil }
      }
      if authored.state & mask != 0 {
        guard selected == nil else { return nil }
        selected = tabs.count
      }
      tabs.append(button)
    }
    return selected.map { (tabs, $0, radio, macControlSize(size ?? 0)) }
  }

  private func configure(
    _ snapshot: Snapshot, _ group: SceneBoxView, _ tabs: [SceneControlView], _ selected: Int,
    _ hidden: Bool, radio: Bool
  ) {
    func enabled(_ box: SceneBoxView) -> Bool {
      if !box.isInert { return !box.isDisabled }
      return (snapshot.node(box.nodeId)?.flags ?? 0) & SceneFlag.disabled == 0
    }
    selection = selected
    if !buttons.elementsEqual(tabs, by: ===) {
      for old in buttons where old.superview === group { old.isHidden = false }
    }
    buttons = tabs
    if segmentCount != tabs.count { segmentCount = tabs.count }
    // AppKit exposes the cell as the group in the window's accessibility tree.
    if let cell, cell.isAccessibilityElement() == hidden {
      cell.setAccessibilityElement(!hidden)
    }
    cell?.setAccessibilityLabel(group.axLabel)
    cell?.setAccessibilityIdentifier(group.axIdentifier)
    setAccessibilityLabel(group.axLabel)
    setAccessibilityIdentifier(group.axIdentifier)
    // The direction of a row can differ from that of the system.
    let leftward = tabs.last!.frame.minX < tabs.first!.frame.minX
    let direction: NSUserInterfaceLayoutDirection = leftward ? .rightToLeft : .leftToRight
    if userInterfaceLayoutDirection != direction { userInterfaceLayoutDirection = direction }
    let row = tabs.first!.frame.union(tabs.last!.frame)
    let left = leftward ? max(row.minX, group.bounds.minX) : row.minX
    let width = max(0, min(row.maxX, group.bounds.maxX) - left)
    let scale = width / row.width
    for (i, button) in tabs.enumerated() {
      let symbol = button.symbol
      // AppKit names a segment that has no label by its image.
      symbol?.accessibilityDescription = button.axLabel
      if image(forSegment: i) !== symbol { setImage(symbol, forSegment: i) }
      let title = symbol == nil ? button.axLabel : ""
      if label(forSegment: i) != title { setLabel(title, forSegment: i) }
      if toolTip(forSegment: i) != button.toolTip {
        setToolTip(button.toolTip, forSegment: i)
      }
      setEnabled(enabled(button), forSegment: i)
      setWidth(button.frame.width * scale, forSegment: i)
    }
    isEnabled = enabled(group) && tabs.contains(where: enabled)
    setMacInert(group.isInert)
    if selectedSegment != selection { selectedSegment = selection }
    let height = min(row.height, intrinsicContentSize.height)
    var box = NSRect(x: left, y: floor(row.midY - height / 2), width: width, height: height)
    #if canImport(AppKit, _version: 2700)
      if #available(macOS 27, *) {
        // AppKit can leave the selection highlight at its old width during a role change.
        NSAnimationContext.beginGrouping()
        NSAnimationContext.current.duration = 0
        defer { NSAnimationContext.endGrouping() }
        role = radio ? .valueSelection : .tabs
        if !radio {
          box = group.bounds
          // AppKit adds space outside the fixed widths, even in a narrower frame.
          let total = tabs.reduce(0) { $0 + $1.frame.width }
          layoutSubtreeIfNeeded()
          let spacing = (intrinsicContentSize.width - total * scale) / CGFloat(segmentCount)
          let fits = tabs.enumerated().allSatisfy { i, button in
            let w = button.frame.width * box.width / total - spacing
            guard let font, w > 0 else { return false }
            setWidth(w, forSegment: i)
            return (button.axLabel as NSString).size(withAttributes: [.font: font]).width <= w
          }
          layoutSubtreeIfNeeded()
          let size = intrinsicContentSize
          if !fits || size.width > box.width || size.height > box.height {
            role = .valueSelection
            for i in tabs.indices { setWidth(tabs[i].frame.width * scale, forSegment: i) }
          }
        }
        cell?.setAccessibilityRole(radio ? .radioGroup : .tabGroup)
      }
    #endif
    frame = box
    identify(buttons.map(\.axIdentifier), tabs: cell?.accessibilityRole() == .tabGroup)
    // AppKit clears the responder when its view is hidden or removed.
    if acceptsFirstResponder, let window, let focused = window.firstResponder as? SceneControlView,
      tabs.contains(where: { $0 === focused })
    {
      window.makeFirstResponder(self)
    }
    for button in tabs where !button.isHidden { button.isHidden = true }
  }

  override var font: NSFont? {
    didSet {
      guard font != oldValue, let group = superview as? SceneBoxView,
        let host = group.enclosingSessionView(), let snapshot = host.snapshot
      else { return }
      Self.sync(host, snapshot, [group.nodeId])
    }
  }

  override var acceptsFirstResponder: Bool { isEnabled && !refusesFirstResponder }

  override func press(_ index: Int) {
    guard !refusesFirstResponder, let group = superview as? SceneBoxView,
      let host = group.enclosingSessionView(),
      buttons.indices.contains(index), buttons[index].superview === group
    else { return }
    _ = host.performAccessiblePress(buttons[index].nodeId)
  }
}

// AppKit installs the glass cutout on flush. It erases even the selected label in a bitmap.
@MainActor func cacheMacDisplay(
  _ host: SessionView, _ view: NSView, _ area: NSRect, _ bitmap: NSBitmapImageRep
) {
  var cutouts: [CALayer] = []
  func visit(_ layer: CALayer) {
    if layer.compositingFilter as? String == "destOut" { cutouts.append(layer) }
    for child in layer.sublayers ?? [] where !child.isHidden { visit(child) }
  }
  for group in host.views.values {
    if let layer = MacTabStrip.inGroup(group)?.layer { visit(layer) }
  }
  for layer in cutouts { layer.isHidden = true }
  view.cacheDisplay(in: area, to: bitmap)
  for layer in cutouts { layer.isHidden = false }
}
