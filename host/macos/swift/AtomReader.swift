import AppKit

extension MacParagraph {
  fileprivate var atoms: NSAttributedString? {
    guard let text = textStorage, text.containsAttachments else { return nil }
    return text
  }

  /// Text with pills is copied, dragged and sent to services as its source.
  override func writeSelection(to board: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool
  {
    let ranges = selectedRanges.map(\.rangeValue)
    guard let atoms, ranges.contains(where: { atoms.containsAttachments(in: $0) }) else {
      return super.writeSelection(to: board, types: types)
    }
    board.clearContents()
    return board.setString(ranges.map { atomSource(atoms, $0) }.joined(), forType: .string)
  }

  override func accessibilityValue() -> String? {
    guard atoms != nil, let view = superview as? SceneTextView, let label = view.label else {
      return super.accessibilityValue()
    }
    return atomSpeech(view) ?? label.text
  }

  override func accessibilityString(for range: NSRange) -> String? {
    guard let atoms, range.location >= 0, NSMaxRange(range) <= atoms.length else {
      return super.accessibilityString(for: range)
    }
    return atomSource(atoms, range) { $0.paint.name.isEmpty ? $0.label : $0.paint.name }
  }
}

@MainActor private func readAtoms(_ owner: NSView) -> NSAttributedString? {
  (owner as? SceneTextView).flatMap { MacParagraph.reader($0) }?.atoms
}

/// The offsets that `selectionchange` gives for a range, which count the words of each pill.
@MainActor func atomOffsets(_ owner: NSView, _ range: NSRange) -> NSRange {
  guard let atoms = readAtoms(owner) else { return range }
  let before = atomSource(atoms, NSRange(location: 0, length: range.location), \.label)
  let shown = atomSource(atoms, range, \.label)
  return NSRange(location: before.utf16.count, length: shown.utf16.count)
}

/// The selected text, with each pill's words in its place.
@MainActor func atomWords(_ owner: NSView, _ range: NSRange, _ text: String) -> String {
  readAtoms(owner).map { atomSource($0, range, \.label) } ?? text
}
