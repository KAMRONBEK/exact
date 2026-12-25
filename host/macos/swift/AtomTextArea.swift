import AppKit

/// A field draws and edits each atom as one pill (LLP 1045.000 D5).
extension MacMarkdownArea {
  private static let token = NSObject()

  private var atoms: FieldAtoms {
    let owner = UnsafeRawPointer(Unmanaged.passUnretained(Self.token).toOpaque())
    if let held = objc_getAssociatedObject(self, owner) as? FieldAtoms { return held }
    let made = FieldAtoms()
    objc_setAssociatedObject(self, owner, made, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return made
  }

  /// Reads the faces of the scene that is applied now.
  func applyAtoms(_ snapshot: Snapshot) {
    atoms.attach(host, self, textContentStorage)
    atoms.read(snapshot, nodeId)
    markAtoms()
  }

  fileprivate func markAtoms() {
    guard !hasMarkedText(), let textStorage else { return }
    atoms.mark(textStorage, plain: formatting == nil)
    // A new face can make a pill around the caret.
    let live = selectedRanges
    if placed(live) != live {
      setSelectedRanges(live, affinity: selectionAffinity, stillSelecting: false)
    }
  }

  // A composition can end without an edit.
  override func unmarkText() {
    super.unmarkText()
    markAtoms()
  }

  /// Moves each end of these selections off the inside of a pill.
  private func placed(_ ranges: [NSValue]) -> [NSValue] {
    guard let textStorage, !hasMarkedText() else { return ranges }
    var result: [NSRange] = []
    for range in ranges.map(\.rangeValue) {
      let old = ranges.count == 1 ? selectedRange() : range
      let next = FieldAtoms.place(range, from: old, textStorage)
      if let last = result.last, next.location < NSMaxRange(last) || next == last {
        result[result.count - 1] = NSUnionRange(last, next)
      } else {
        result.append(next)
      }
    }
    return result.map { NSValue(range: $0) }
  }

  override func setSelectedRanges(
    _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
  ) {
    super.setSelectedRanges(placed(ranges), affinity: affinity, stillSelecting: stillSelecting)
  }

  private func selectPill(forward: Bool) -> Bool {
    guard isEditable, !hasMarkedText(), selectedRanges.count == 1, let textStorage,
      let pill = FieldAtoms.beside(selectedRange(), forward: forward, textStorage)
    else { return false }
    setSelectedRange(pill)
    return true
  }

  override func deleteBackward(_ sender: Any?) {
    if !selectPill(forward: false) { super.deleteBackward(sender) }
  }

  override func deleteForward(_ sender: Any?) {
    if !selectPill(forward: true) { super.deleteForward(sender) }
  }

  /// Replaces all of a pill that AppKit would edit in part. Several selections hold whole pills.
  override func shouldChangeText(
    inRanges ranges: [NSValue], replacementStrings strings: [String]?
  ) -> Bool {
    if ranges.count == 1, let text = strings?.first, let textStorage, !hasMarkedText(),
      !writingValue
    {
      let range = ranges[0].rangeValue
      let whole = FieldAtoms.whole(range, textStorage)
      if whole != range {
        insertText(text, replacementRange: whole)
        return false
      }
    }
    return super.shouldChangeText(inRanges: ranges, replacementStrings: strings)
  }

  override func accessibilityValue() -> String? {
    guard let textStorage else { return super.accessibilityValue() }
    return FieldAtoms.spoken(textStorage, NSRange(location: 0, length: textStorage.length))
  }

  override func accessibilityString(for range: NSRange) -> String? {
    guard let textStorage, range.location >= 0, NSMaxRange(range) <= textStorage.length else {
      return super.accessibilityString(for: range)
    }
    return FieldAtoms.spoken(textStorage, range)
  }
}

extension MacMarkdownEditor {
  fileprivate func markPills() { (area as? MacMarkdownArea)?.markAtoms() }
}

@MainActor func markAtoms(_ editor: MacMarkdownEditor) { editor.markPills() }

@MainActor func markAtoms(_ area: SceneTextAreaView) { (area as? MacMarkdownArea)?.markAtoms() }
