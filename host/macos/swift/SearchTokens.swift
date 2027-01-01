func projectsSearchTokens(_ scene: Snapshot, _ id: UInt32) -> Bool {
  scene.node(id)?.kind == SceneKind.select.rawValue && scene.hasSearchTokens(id)
}

extension Snapshot {
  func tokenOwner(_ field: UInt32) -> UInt32? {
    guard let hints: ExactSceneFieldHints = row(field, .fieldhints), hints.search != 0,
      let parent = UInt32(exactly: parent(field))
    else { return nil }
    return children(parent).first(where: hasSearchTokens)
  }

  func tokenField(_ id: UInt32) -> UInt32? {
    guard projectsSearchTokens(self, id), let parent = UInt32(exactly: parent(id)) else {
      return nil
    }
    return children(parent).first {
      node($0)?.kind == SceneKind.field.rawValue && tokenOwner($0) == id
    }
  }
}

// The select owns option changes, but its sibling owns the AppKit view.
func macTokenFields(_ scene: Snapshot, _ ids: some Sequence<UInt32>) -> [UInt32] {
  ids.compactMap(scene.tokenField)
}

@MainActor func matchesMacSearch(_ field: MacHeaderSearch, _ scene: Snapshot, _ id: UInt32) -> Bool
{
  (field is MacTokenSearch) == (scene.tokenOwner(id) != nil)
}

@MainActor func makeMacSearch(_ host: SessionView, _ node: ExactSceneNode, _ scene: Snapshot)
  -> MacHeaderSearch
{
  scene.tokenOwner(node.node) == nil ? MacHeaderSearch(host, node) : MacTokenSearch(host, node)
}

private final class MacTokenCell: MacTokenCellBase {
  override func accessibilityChildren() -> [Any]? {
    let controls = super.accessibilityChildren() ?? []
    guard let field = controlView as? MacTokenSearch else { return controls }
    return controls + (field.strip.accessibilityChildren() ?? [])
  }

  func room(_ bounds: NSRect) -> NSRect { super.searchTextRect(forBounds: bounds) }

  override func searchTextRect(forBounds bounds: NSRect) -> NSRect {
    let rect = room(bounds)
    guard let field = controlView as? MacTokenSearch else { return rect }
    return rect.divided(atDistance: field.tokenWidth(rect), from: field.rtl ? .maxXEdge : .minXEdge)
      .remainder
  }
}

final class MacTokenSearch: MacHeaderSearch, MacBorderSurface, MacDropLine {
  override class var cellClass: AnyClass? {
    get { MacTokenCell.self }
    set {}
  }

  var edgeLayers: MacBorderLayers?
  fileprivate typealias Binding = (id: UInt32, generation: UInt32)
  private var binding: Binding?
  private var shown = [SearchFilter]()
  private final class Edit {
    let key: [UInt8]
    let selected: Bool
    weak var manager: UndoManager?

    init(_ key: [UInt8], _ selected: Bool) {
      self.key = key
      self.selected = selected
    }
  }

  private var pending = [Edit]()
  fileprivate let strip = NSScrollView()
  fileprivate var rtl = false

  override var host: SessionView? {
    guard let owner, owner.views[nodeId] === self else { return super.host }
    if owner.fieldFocus?.ending == true { owner.flushPendingFocusOut() }
    guard owner.views[nodeId] === self, isEnabled, !owner.retired, !owner.routeSheets.transitioning,
      owner.snapshot?.acceptsTarget(nodeId, generation: generation) == true
    else { return nil }
    return owner
  }

  override func becomeFirstResponder() -> Bool {
    guard super.becomeFirstResponder() else { return false }
    spaceMacEditor(self)
    _ = alignSearchHint(self as NSTextField)
    return true
  }

  fileprivate func tokenWidth(_ room: NSRect) -> CGFloat {
    min(strip.documentView?.frame.width ?? 0, max(room.width / 2, room.width - 40, 0))
  }

  override func layout() {
    super.layout()
    edgeLayers?.layout(self)
    guard let cell = cell as? MacTokenCell else { return }
    let room = cell.room(bounds)
    let width = tokenWidth(room)
    let x = rtl ? room.maxX - width : room.minX
    let resized = strip.frame.width != width
    strip.frame = NSRect(x: x, y: bounds.midY - 10, width: width, height: 20)
    if rtl && resized { scrollToStart() }
    fitMacHints(self)
    if !alignSearchHint(self as NSTextField),
      let clip = currentEditor()?.superview as? NSClipView, clip.superview === self
    {
      let rect = cell.searchTextRect(forBounds: bounds)
      if clip.frame != rect { clip.frame = rect }
    }
  }

  private func scrollToStart() {
    guard let row = strip.documentView else { return }
    row.scroll(NSPoint(x: rtl ? max(0, row.frame.width - strip.contentSize.width) : 0, y: 0))
  }

  func applyTokens(_ scene: Snapshot) {
    guard let id = scene.tokenOwner(nodeId), let node = scene.node(id), !scene.displayNone(id)
    else {
      guard binding != nil else { return }
      settleTokens(scene, true)
      binding = nil
      shown.removeAll()
      strip.documentView = nil
      strip.removeFromSuperview()
      needsLayout = true
      needsDisplay = true
      return
    }
    let next = scene.searchFilters(id).filter(\.selected)
    let enabled = isEnabled && isEditable && scene.acceptsTarget(id, generation: node.generation)
    let right = ((scene.node(nodeId)?.flags ?? 0) & SceneFlag.layoutRtl) != 0
    let same = binding.map { $0 == (id, node.generation) } == true
    if same, rtl == right,
      shown.elementsEqual(next, by: { $0.key == $1.key && macSameUTF8($0.title, $1.title) }),
      let buttons = strip.documentView?.subviews as? [NSButton]
    {
      for button in buttons where button.isEnabled != enabled { button.isEnabled = enabled }
      return
    }
    if !same { settleTokens(scene, true) }
    binding = (id, node.generation)
    rtl = right
    shown = next
    let row = NSView()
    var x: CGFloat = 0
    for (index, filter) in next.enumerated() {
      let button = NSButton(
        title: filter.title + " ×", target: self, action: #selector(removeToken))
      button.tag = index
      button.bezelStyle = .roundRect
      button.controlSize = .small
      button.refusesFirstResponder = true
      button.isEnabled = enabled
      button.cell?.setAccessibilityLabel("Remove " + filter.title)
      button.sizeToFit()
      button.frame.origin = NSPoint(x: x, y: (20 - button.frame.height) / 2)
      x = button.frame.maxX + 2
      row.addSubview(button)
    }
    row.frame.size = NSSize(width: x, height: 20)
    if rtl {
      for button in row.subviews { button.frame.origin.x = x - button.frame.maxX }
    }
    strip.drawsBackground = false
    strip.scrollerStyle = .overlay
    strip.hasHorizontalScroller = true
    strip.autohidesScrollers = true
    strip.documentView = row
    if strip.superview == nil { addSubview(strip) }
    scrollToStart()
    needsLayout = true
    needsDisplay = true
  }

  override func control(_ control: NSControl, textView: NSTextView, doCommandBy sel: Selector)
    -> Bool
  {
    if sel == #selector(NSResponder.deleteBackward(_:)), textView.isEditable,
      textView === activeEditor, !textView.hasMarkedText(),
      textView.selectedRange() == NSRange(location: 0, length: 0),
      let binding, let last = shown.last(where: selected)
    {
      return change(last.key, selected: false, binding: binding)
    }
    return super.control(control, textView: textView, doCommandBy: sel)
  }

  @objc private func removeToken(_ button: NSButton) {
    guard host != nil, button.isEnabled, let row = strip.documentView, button.superview === row,
      shown.indices.contains(button.tag), let binding, let window, isEditable
    else { return }
    let key = shown[button.tag].key
    if currentEditor() == nil, !window.makeFirstResponder(self) { return }
    guard button.superview === strip.documentView, activeEditor?.isEditable == true else { return }
    change(key, selected: false, binding: binding)
  }

  // A worker can still be applying the previous deletion.
  private func selected(_ option: SearchFilter) -> Bool {
    pending.last { $0.key == option.key }?.selected ?? option.selected
  }

  @discardableResult
  fileprivate func change(_ key: [UInt8], selected: Bool, binding: Binding) -> Bool {
    guard let host, let current = self.binding, current == binding, isEditable, isEnabled,
      let window, window === macInputWindow(host), let scene = host.snapshot,
      scene.acceptsTarget(nodeId, generation: generation),
      scene.tokenOwner(nodeId) == binding.id,
      scene.acceptsTarget(binding.id, generation: binding.generation)
    else { return false }
    let options = scene.searchFilters(binding.id)
    guard let option = options.first(where: { $0.key == key }), self.selected(option) != selected
    else { return false }
    let wire = options.filter { $0.key == key ? selected : self.selected($0) }
      .map { $0.value + "\0" }.joined()
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: binding.id, generation: binding.generation)
    guard postAppText(host, target, wire, scene) else { return false }
    let edit = Edit(key, selected)
    pending.append(edit)
    // AppKit chooses the opposite stack only inside undo or redo. Remove the
    // reciprocal action if the app declines the edit.
    if let manager = activeEditor?.undoManager, manager.isUndoing || manager.isRedoing {
      record(edit, binding, manager)
    }
    host.selectPicks.insert(binding.id)
    activateNativeModules(host)
    host.take()
    return true
  }

  private func record(_ edit: Edit, _ binding: Binding, _ manager: UndoManager) {
    edit.manager = manager
    manager.registerUndo(withTarget: edit) { [weak self] _ in
      self?.change(edit.key, selected: !edit.selected, binding: binding)
    }
  }

  // A successful post can still leave the app's selection unchanged.
  func settleTokens(_ scene: Snapshot, _ refused: Bool) {
    guard !pending.isEmpty else { return }
    defer { pending.removeAll() }
    let options = binding.map { scene.searchFilters($0.id) } ?? []
    for edit in pending {
      guard !refused, let binding, scene.node(binding.id)?.generation == binding.generation,
        options.contains(where: { $0.key == edit.key && $0.selected == edit.selected })
      else {
        edit.manager?.removeAllActions(withTarget: edit)
        continue
      }
      if edit.manager == nil, let manager = activeEditor?.undoManager {
        record(edit, binding, manager)
      }
    }
  }
}

@MainActor func addMacSearchToken(
  _ field: any MacSingleLine, _ id: UInt32, _ generation: UInt32, _ key: [UInt8]
) -> Bool {
  (field as? MacTokenSearch)?.change(key, selected: true, binding: (id, generation)) == true
}
