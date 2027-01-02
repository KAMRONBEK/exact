import AppKit

// A text that the uniform renderer draws gets a view only for what asks for one: assistive
// technology that reads the window, a press that can start a selection, a list that keeps its
// reading position, or a command with that text (LLP 1172.023.007 D11). An image without a view is in
// DrawnImages.swift.

/// The tables that say how a text looks and what it says. What offers details, actions or a language
/// to assistive technology is offered again with the views.
private let plainTables: UInt64 = [
  SceneTable.text, .label, .authored, .font, .site, .paint, .paintorder, .textcolour, .cliprect,
  .heading, .textstyle, .glyphlines, .lineargradient, .borderpattern, .fieldinsets, .textselection,
].reduce(0) { $0 | macTableBit($1) }

/// The bit of a table in a node's mask. The last bit stands for every table from 63 on, so none of them
/// has one here.
func macTableBit(_ table: SceneTable) -> UInt64 { table.rawValue < 63 ? 1 << table.rawValue : 0 }

extension Snapshot {
  func pathUp(_ id: UInt32) -> some Sequence<UInt32> {
    sequence(first: id) { UInt32(exactly: self.parent($0)) }
  }
}

extension Snapshot {
  /// The text that has the lines in which a text stands: itself, or the one that it is a span of.
  fileprivate func paragraph(_ id: UInt32) -> UInt32 {
    var id = id
    while let up = UInt32(exactly: parent(id)), node(up)?.kind == SceneKind.text.rawValue {
      id = up
    }
    return id
  }

  /// Whether a text has only its look and its words, with links in it if `links` is not nil.
  /// Sets `links` when it has one.
  fileprivate func isPlainText(_ id: UInt32, isSpan: Bool = false, links: inout Bool?) -> Bool {
    guard let node = node(id), node.kind == SceneKind.text.rawValue,
      exact_snapshot_node_table_mask(raw, id, ~plainTables) == 0
    else { return false }
    let active = node.flags & (SceneFlag.pressable | SceneFlag.focusable)
    if active != 0 {
      guard isSpan, links != nil, role(id) == .link else { return false }
      links = true
    }
    guard node.flags & ~(SceneFlag.layoutRtl | SceneFlag.authoredInert | active) == 0
    else { return false }
    return withChildren(id) {
      for child in $0 where !isPlainText(child, isSpan: true, links: &links) { return false }
      return true
    }
  }
}

/// Whether the renderer draws a text and nothing has asked for its view. A text and its spans have
/// views together or not at all.
@MainActor func macDrawsTextAlone(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> Bool {
  guard node.kind == SceneKind.text.rawValue, !host.textMounts.all else { return false }
  let id = scene.paragraph(node.node)
  guard !host.textMounts.nodes.contains(id) else { return false }
  if let known = host.textMounts.alone[id] { return known }
  var links: Bool? = host.textMounts.stops ? nil : false
  let alone =
    hasGlyphLinesRow(scene, id) && scene.isPlainText(id, links: &links) && !isInMacDialog(scene, id)
  host.textMounts.alone[id] = alone
  if alone, links == true {
    host.textMounts.linked.insert(id)
  } else {
    host.textMounts.linked.remove(id)
  }
  return alone
}

@MainActor func isInMacDialog(_ scene: Snapshot, _ id: UInt32) -> Bool {
  // AppKit asks the window of a dialog or a sheet for its elements without asking the app's window.
  let modal = scene.entries.filter { $0.presentation != ScenePresentation.push.rawValue }
  guard !modal.isEmpty || scene.hasTable(.dialog) else { return false }
  return scene.pathUp(id).contains { above in
    modal.contains { $0.node == above } || scene.row(above, .dialog) as ExactSceneDialog? != nil
  }
}

/// The views in `parent` of the elements in `owner`, in the order of the scene. With this renderer most
/// elements have none, so this looks at the views and not at every element.
@MainActor func macChildViews(
  _ host: SessionView, _ scene: Snapshot, _ owner: UInt32, in parent: NSView
) -> [(UInt32, NSView)]? {
  guard uniformIsOpen(host) else { return nil }
  guard parent.subviews.count > 1 else { return [] }
  let inside = host.views.compactMap { id, view -> (Int, UInt32, NSView)? in
    guard view.superview === parent, let place = scene.place(id) else { return nil }
    let above = scene.pathUp(id).dropFirst().first { $0 == owner || host.views[$0] != nil }
    return above == owner ? (place, id, view) : nil
  }
  return inside.sorted { $0.0 < $1.0 }.map { ($0.1, $0.2) }
}

/// The tables that say only how a box looks.
private let plainBoxTables: UInt64 = [
  SceneTable.node, .site, .paint, .borderpattern, .lineargradient,
].reduce(0) { $0 | macTableBit($1) }

/// Whether a box in a scroller has only its look, which the renderer draws. AppKit moves each view of
/// the document at every step of a scroll. What the scroller itself holds keeps its view: it is the
/// column, the row that swipes or the header that stays.
@MainActor func macDrawsBoxAlone(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> Bool {
  guard node.kind == SceneKind.box.rawValue, node.flags & ~SceneFlag.layoutRtl == 0,
    exact_snapshot_node_table_mask(scene.raw, node.node, ~plainBoxTables) == 0,
    uniformIsOpen(host)
  else { return false }
  return scene.isInMacColumn(node.node)
}

extension Snapshot {
  /// Whether an element is in a scroller, and not held by the scroller itself.
  func isInMacColumn(_ id: UInt32) -> Bool {
    guard let parent = UInt32(exactly: parent(id)),
      node(parent)?.kind != SceneKind.scroll.rawValue
    else { return false }
    return pathUp(parent).contains { node($0)?.kind == SceneKind.scroll.rawValue }
  }
}

/// Whether the renderer draws a text or an image and nothing has asked for its view.
@MainActor private func isDrawnAlone(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> Bool {
  macDrawsTextAlone(host, scene, node) || macDrawsImageAlone(host, scene, node)
}

/// Adds the texts whose views come or go because one of their spans changed.
@MainActor func addMacParagraphs(
  _ host: SessionView, _ scene: Snapshot, _ changed: inout Set<UInt32>
) {
  for id in Array(changed) {
    guard let node = scene.node(id), node.kind == SceneKind.text.rawValue else { continue }
    let text = scene.paragraph(id)
    guard text != id || scene.firstChild(id) != nil,
      macDrawsTextAlone(host, scene, node) == (host.views[text] != nil)
    else { continue }
    func add(_ id: UInt32) {
      changed.insert(id)
      scene.withChildren(id) { $0.forEach(add) }
    }
    add(text)
  }
}

extension SessionView {
  /// Gives views to images, to texts and to all that stands in their lines, each after what holds it.
  fileprivate func mountParagraphs(_ ids: [UInt32]) {
    guard let scene = snapshot else { return }
    var texts: [UInt32] = []
    var seen = Set<UInt32>()
    func add(_ id: UInt32) {
      guard seen.insert(id).inserted else { return }
      if views[id] == nil { texts.append(id) }
      scene.withChildren(id) { $0.forEach(add) }
    }
    for id in ids { add(scene.paragraph(id)) }
    mountTexts(texts)
  }
}

/// The view of an element, which a text or an image without one gets now.
@MainActor func mountedMacView(_ host: SessionView, _ id: UInt32) -> NSView? {
  if let scene = host.snapshot, host.views[id] == nil, let node = scene.node(id),
    isDrawnAlone(host, scene, node)
  {
    host.mountParagraphs([id])
  }
  return host.views[id]
}

/// The view of a text that shows in a part of `clip`.
@MainActor func mountedMacText(
  _ host: SessionView, _ id: UInt32, in clip: NSView, _ port: CGRect
) -> NSView? {
  guard let scene = host.snapshot, let node = scene.node(id), macDrawsTextAlone(host, scene, node)
  else { return nil }
  let place = host.placement(id, in: scene)
  return place.parent.convert(place.frame, to: clip).intersects(port)
    ? mountedMacView(host, id) : nil
}

/// Gives views to the texts under a press. Those of a control leave the press to it.
@MainActor func mountMacTexts(_ host: SessionView, under event: NSEvent) {
  guard let scene = host.snapshot, !host.textMounts.all else { return }
  let under = scene.all.filter { id in
    guard host.views[id] == nil, let node = scene.node(id), macDrawsTextAlone(host, scene, node)
    else { return false }
    let place = host.placement(id, in: scene)
    let at = place.parent.convert(event.locationInWindow, from: nil)
    guard place.frame.contains(at), let window = place.parent.window, event.belongs(to: window),
      !place.parent.isHiddenOrHasHiddenAncestor
    else { return false }
    return !scene.pathUp(id).contains {
      (scene.node($0)?.flags ?? 0) & (SceneFlag.pressable | SceneFlag.disabled)
        == SceneFlag.pressable
    }
  }
  host.mountParagraphs(under)
}

/// Gives views to a text with links when the pointer reaches it. They have the cursor, the drag and
/// the menu of a link. Returns whether it gave any.
@MainActor func mountMacLinks(
  _ host: SessionView, at point: NSPoint, in window: NSWindow?
) -> Bool {
  guard let scene = host.snapshot, !host.textMounts.linked.isEmpty else { return false }
  let texts = drawnLinkTexts(host, scene)
  host.textMounts.linked = Set(texts)
  let under = texts.filter { id in
    let place = host.placement(id, in: scene)
    return place.parent.window === window && !place.parent.isHiddenOrHasHiddenAncestor
      && place.frame.contains(place.parent.convert(point, from: nil))
  }
  host.mountParagraphs(under)
  return !under.isEmpty
}

/// Gives views to all texts with links, from the first use of Tab on.
@MainActor func mountMacStops(_ host: SessionView) {
  guard let scene = host.snapshot, !host.textMounts.stops else { return }
  let texts = drawnLinkTexts(host, scene)
  host.textMounts.stops = true
  host.textMounts.alone = [:]
  host.textMounts.linked = []
  host.mountParagraphs(texts)
}

@MainActor private func drawnLinkTexts(_ host: SessionView, _ scene: Snapshot) -> [UInt32] {
  // Each look can take a text out that has lost its link.
  let texts = host.textMounts.linked
  return texts.filter { id in
    host.views[id] == nil && scene.node(id).map { macDrawsTextAlone(host, scene, $0) } == true
      && host.textMounts.linked.contains(id)
  }
}

/// Gives every text and image a view, from the first question of assistive technology on.
@MainActor func hearMacReader(_ host: SessionView?) {
  guard let host, let scene = host.snapshot, !host.textMounts.all else { return }
  let drawn = scene.all.filter { id in
    host.views[id] == nil && scene.node(id).map { isDrawnAlone(host, scene, $0) } == true
  }
  host.mountParagraphs(drawn)
  host.textMounts = MacTextMounts(all: true)
}

extension ExactWindow {
  override func accessibilityChildren() -> [Any]? {
    hearMacReader(sessionView)
    return super.accessibilityChildren()
  }

  override func accessibilityHitTest(_ point: NSPoint) -> Any? {
    hearMacReader(sessionView)
    return super.accessibilityHitTest(point)
  }
}

// An app can put the session in a window of its own.
extension SessionView {
  override func accessibilityChildren() -> [Any]? {
    hearMacReader(self)
    return super.accessibilityChildren()
  }

  override func accessibilityHitTest(_ point: NSPoint) -> Any? {
    hearMacReader(self)
    return super.accessibilityHitTest(point)
  }
}
