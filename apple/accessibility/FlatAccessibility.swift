import UIKit

extension SessionView {
  @inline(__always)
  func baseAccessibility(_ root: UInt32?, forAutomation: Bool, inside: Bool) -> [Any] {
    guard let snapshot else { return [] }
    // Viewless identifiers must not intercept their controls in the flat list either.
    var markers = [UIAccessibilityElement]()
    let content = snapshot.order.compactMap { id -> Any? in
      if inside && id == root { return nil }
      let top = root.map(Int64.init) ?? -1
      var at = Int64(id)
      while at >= 0 && at != top {
        at = snapshot.parent(at)
        if !forAutomation, !(inside && at == top), let above = UInt32(exactly: at),
          scroller(above) != nil
        {
          return nil
        }
      }
      if at != top { return nil }
      if !forAutomation, let port = scroller(id) {
        listScroller(port, id)
        return port
      }
      if hiddenPicker(snapshot, id) { return nil }
      if spokenByParagraph(self, id, forAutomation) { return nil }
      let role = snapshot.role(id)
      // The button already speaks its caption, even through layout-only wrappers.
      if hasButtonCaptions(snapshot) && !forAutomation && (role == .text || role == .heading) {
        var parent = snapshot.parent(id)
        while let ancestor = UInt32(exactly: parent) {
          if snapshot.role(ancestor) == .button { return nil }
          parent = snapshot.parent(ancestor)
        }
      }
      if role == .none {
        if let view = views[id],
          isNativeViewHook(self, view) || isSystemPicker(self, view)
            || isSpokenSurface(self, view) || isSpokenGrip(self, view)
        {
          return view
        }
        let entry = identifiedContainer(id, forAutomation: forAutomation, children: { [] })?
          .first
        if let marker = entry as? UIAccessibilityElement {
          markers.append(marker)
          return nil
        }
        return entry
      }
      if !forAutomation, isStructure(id) { return nil }
      if let view = views[id] { return view }
      guard let node = snapshot.node(id), let (parent, frame) = placement(id) else {
        return nil
      }
      #if NOTES && DEVELOPMENT && !RESIDENT
        let element = ComparedAccessibilityElement(id, parent: parent)
      #else
        let element = rowAccessElement(self, node, parent)
      #endif
      let name = snapshot.name(id)
      element.isAccessibilityElement = !name.isEmpty || (role != .list && role != .listitem)
      element.accessibilityIdentifier = testIdentifier(id) ?? String(id)
      element.accessibilityLabel = name
      element.accessibilityTraits = role.traits(for: node.kind)
      element.accessibilityFrameInContainerSpace =
        frame.origin.x.isFinite && frame.origin.y.isFinite && frame.size.width.isFinite
          && frame.size.height.isFinite ? frame : .zero
      applyControlHint(element, node, snapshot)
      return element
    }
    let spoken = withTaskBoxes(inlineSearchList(self, content))
    if !markers.isEmpty { return spoken + markers }
    return spoken
  }
}

@MainActor
private func rowAccessElement<T: UIView, N>(_: T, _: N, _ parent: UIView) -> UIAccessibilityElement
{
  UIAccessibilityElement(accessibilityContainer: parent)
}
private func inlineSearchList(_: some UIView, _ content: [Any]) -> [Any] { content }
private func hasButtonCaptions<T>(_: T) -> Bool { false }
private func isNativeViewHook(_: some UIView, _: UIView) -> Bool { false }
private func spokenByParagraph(_: some UIView, _: UInt32, _: Bool) -> Bool { false }
private func isSystemPicker(_: some UIView, _: UIView) -> Bool { false }
private func isSpokenGrip(_: some UIView, _: UIView) -> Bool { false }
private func isSpokenSurface(_: some UIView, _: UIView) -> Bool { false }

@inline(__always) private func withTaskBoxes<T>(_ content: T) -> T { content }

private func hiddenPicker<T>(_: T, _: UInt32) -> Bool { false }
