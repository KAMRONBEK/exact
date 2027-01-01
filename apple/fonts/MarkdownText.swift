import UIKit

@MainActor
func markdownText(
  _ host: SessionView, _ id: UInt32, _ text: String, _ label: UILabel, _ height: CGFloat?,
  _ direction: NSWritingDirection, _ hyphenate: Bool, _ spacing: CGFloat,
  _ attributes: [NSAttributedString.Key: Any]
) -> NSAttributedString? {
  guard let snapshot = host.snapshot else { return nil }
  var content: NSMutableAttributedString?
  let valid = readMarkdownRuns(snapshot, id, text, host.refuse) { range, span in
    if content == nil {
      var base = attributes
      markLineInk(&base, host, id)
      content = NSMutableAttributedString(string: text, attributes: base)
    }
    let font = markdownFont(span)
    let line = lineAttributes(
      font, height, label.textAlignment, label.lineBreakMode, spacing, direction,
      hyphenate: hyphenate,
      tightening: label.allowsDefaultTighteningForTruncation)
    content?.addAttributes(line, range: range)
    content?.addAttributes(textDecoration(span.decoration), range: range)
  }
  positionMarkdown(content, snapshot, id)
  placeAtoms(host, id, content, label)
  return valid ? content : nil
}

@MainActor @inline(__always)
private func markdownFont(_ span: ExactSceneMarkdownRun) -> UIFont {
  var style = ExactSceneResolvedStyle()
  style.size = span.size
  style.weight = span.weight
  style.family = span.family
  style.slant = span.slant
  style.numeric = span.numeric
  return StyledTextMeasurer.shared.font(style, UnsafeBufferPointer(start: nil, count: 0))
}

@MainActor func selectableMarkdown(
  _ host: SessionView, _ id: UInt32, _ text: String, _ attributes: [NSAttributedString.Key: Any]
) -> NSAttributedString? {
  guard let snapshot = host.snapshot else { return nil }
  var content: NSMutableAttributedString?
  let valid = readMarkdownRuns(snapshot, id, text, host.refuse) { range, span in
    if content == nil {
      content = NSMutableAttributedString(string: text, attributes: attributes)
    }
    // TextKit keeps one paragraph style across runs, including its wrapping mode.
    content?.addAttribute(.font, value: markdownFont(span), range: range)
    content?.addAttributes(textDecoration(span.decoration), range: range)
  }
  positionMarkdown(content, snapshot, id)
  return valid ? content : nil
}

// A text with inline atoms links the concrete overload.
@inline(__always) private func placeAtoms<T>(_: some UIView, _: UInt32, _: T, _: UIView) {}
@inline(__always) private func markLineInk<T, U>(_: inout T, _: U, _: UInt32) {}
@inline(__always) private func positionMarkdown<T>(_: T, _: Snapshot, _: UInt32) {}
