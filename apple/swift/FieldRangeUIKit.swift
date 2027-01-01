import UIKit

@inline(__always) private func cancelSheetSelection(_: some UIView, for _: UInt32) {}

/// The fields with typing that the engine has not answered. A selection it chose is for an older
/// text. Read before a batch of commands, whose own edits do not count.
@MainActor func unsettledFields(_ host: SessionView) -> Set<UInt32> { Set(host.dirtyFields.keys) }

extension SessionView {
  // A plan that names an action with `then=` links the concrete overload.
  @inline(__always) fileprivate func answerSelection<T, U>(_: T, _: U, _: Set<UInt32>) {}

  func selectRange(_ batch: ArraySlice<(UInt32, UInt32)>, _ unsettled: Set<UInt32>) {
    let words = batch.suffix(7)
    guard words.lazy.map({ $0.0 }).elementsEqual(67...73) else { return }
    cancelSheetSelection(self, for: words[words.startIndex].1)
    if let (kind, ticket) = batch.first, kind == 102 {
      answerSelection(ticket, words, unsettled)
    } else {
      _ = applyRange(words, unsettled)
    }
  }

  func matchesRangeRevision(_ words: ArraySlice<(UInt32, UInt32)>) -> Bool {
    let i = words.startIndex
    return snapshot?.header.revision == (UInt64(words[i + 2].1) | UInt64(words[i + 3].1) << 32)
  }

  func applyRange(
    _ words: ArraySlice<(UInt32, UInt32)>, _ unsettled: Set<UInt32>, checkedRevision: Bool = false
  ) -> String {
    let i = words.startIndex
    let id = words[i].1
    let mode = words[i + 6].1
    guard mode == 0 || mode == 3 || mode == 4, !unsettled.contains(id),
      checkedRevision || matchesRangeRevision(words),
      snapshot?.node(id)?.generation == words[i + 1].1,
      let field = views[id] as? any TextInputView, field.isFirstResponder
    else { return "unavailable" }
    guard field.markedTextRange == nil else { return "composing" }
    guard focusEditor(id) else { return "unavailable" }
    let text = field.textInputText as NSString
    func point(_ offset: UInt32) -> UITextPosition? {
      var n = min(Int(offset), text.length)
      if n > 0 && n < text.length && UTF16.isTrailSurrogate(text.character(at: n)) { n -= 1 }
      return field.position(from: field.textInputStart, offset: n)
    }
    let end = words[i + 5].1
    guard let a = point(min(words[i + 4].1, end)), let b = point(end),
      let range = field.textRange(from: a, to: b)
    else { return "unavailable" }
    if mode == 0 {
      field.selectedTextRange = range
    } else {
      guard words[i + 4].1 == end, let area = field as? UITextView,
        let layout = area.textLayoutManager,
        let position = layout.location(
          layout.documentRange.location,
          offsetBy: area.offset(from: area.beginningOfDocument, to: a))
      else { return "unavailable" }
      // UITextView does not implement the optional UITextInput affinity setter.
      // Hit-test the line TextKit chose to obtain a position with that affinity.
      let selection = NSTextSelection(position, affinity: mode == 3 ? .upstream : .downstream)
      var caret = range
      layout.enumerateTextSegments(
        in: selection.textRanges[0], type: .selection,
        options: mode == 3 ? [.upstreamAffinity] : []
      ) { _, rect, _, _ in
        let point = CGPoint(
          x: rect.midX + area.textContainerInset.left, y: rect.midY + area.textContainerInset.top)
        if let hit = area.closestPosition(to: point), area.offset(from: a, to: hit) == 0,
          let placed = area.textRange(from: hit, to: hit)
        {
          caret = placed
        }
        return false
      }
      let offset = area.offset(from: area.beginningOfDocument, to: a)
      let stays = area.selectedRange == NSRange(location: offset, length: 0)
      let typing = area.typingAttributes
      if stays {
        // UIKit ignores a new affinity when the endpoints match the old selection, so clear that.
        // The delegate would follow the cleared caret to the start of the text.
        let delegate = area.delegate
        area.delegate = nil
        area.selectedTextRange = nil
        area.delegate = delegate
      }
      area.selectedTextRange = caret
      if stays { area.typingAttributes = typing }
      // A change of line alone need not call the selection delegate.
      textAreaSelections.observe(field)
    }
    return "selected"
  }
}
