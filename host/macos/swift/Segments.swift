import AppKit

// AppKit manages segment identifiers only when the control owns its child
// lookup. Stop traversal at the hidden cell before AppKit flattens its children.
private final class MacSegmentCell: NSSegmentedCell {
  override func accessibilityChildren() -> [Any]? {
    isAccessibilityElement() ? super.accessibilityChildren() : []
  }
}

/// A row of the app's tabs or radios as one control. The app publishes the selection.
class MacSegments: NSSegmentedControl {
  var selection = -1
  private var named: [(tab: Bool, id: String)] = []

  func prepare() {
    cell = MacSegmentCell()
    trackingMode = .selectOne
    target = self
    action = #selector(choose)
  }

  /// Press the button behind an enabled segment.
  func press(_ index: Int) {}

  // AppKit keeps a segment's identifier by index even when the item changes.
  func identify(_ ids: [String], tabs: Bool) {
    let unchanged = named.elementsEqual(ids) {
      $0.tab == tabs && $0.id.utf8.elementsEqual($1.utf8)
    }
    guard !unchanged,
      let items = cell?.accessibilityChildren() as? [NSAccessibilityProtocol],
      items.count == ids.count
    else { return }
    for (item, id) in zip(items, ids) {
      item.setAccessibilitySubrole(tabs ? .tabButtonSubrole : nil)
      item.setAccessibilityIdentifier(id)
    }
    named = ids.map { (tabs, $0) }
  }

  override func keyDown(with event: NSEvent) {
    guard isEnabled, (0..<segmentCount).contains(selection),
      event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty,
      event.keyCode == 49 || event.keyCode == 123 || event.keyCode == 124
    else {
      super.keyDown(with: event)
      return
    }
    if event.keyCode == 49 {
      if !event.isARepeat && isEnabled(forSegment: selection) { press(selection) }
      return
    }
    let leftward = userInterfaceLayoutDirection == .rightToLeft
    let step = (event.keyCode == 123) == leftward ? 1 : -1
    var next = selection
    for _ in 1..<segmentCount {
      next = (next + step + segmentCount) % segmentCount
      if isEnabled(forSegment: next) {
        selectedSegment = next
        choose()
        return
      }
    }
  }

  @objc func choose() {
    let index = selectedSegment
    if isEnabled, (0..<segmentCount).contains(index), isEnabled(forSegment: index) { press(index) }
    // The app can decline or defer a change. Only a published selection sticks.
    if selectedSegment != selection { selectedSegment = selection }
  }
}
