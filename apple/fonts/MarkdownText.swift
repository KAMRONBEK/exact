import UIKit

@MainActor
func markdownText(
  _ host: SessionView, _ id: UInt32, _ text: String, _ label: UILabel, _ height: CGFloat?,
  _ direction: NSWritingDirection, _ hyphenate: Bool, _ spacing: CGFloat,
  _ attributes: [NSAttributedString.Key: Any]
) -> NSAttributedString? {
  guard let snapshot = host.snapshot else { return nil }
  var content: NSMutableAttributedString?
  lazy var decoration = (host.textStyle(id)?.decoration ?? 0) & 3
  let valid = readMarkdownRuns(snapshot, id, text, host.refuse) { range, span in
    if content == nil {
      // Resolve the paragraph’s lines once. Only Markdown can add a strike to a single span.
      var base = attributes
      base.merge(textDecoration(decoration)) { _, line in line }
      markLineInk(&base, host, id)
      content = NSMutableAttributedString(string: text, attributes: base)
    }
    let font = markdownFont(span)
    let line = lineAttributes(
      font, height, label.textAlignment, label.lineBreakMode, spacing, direction,
      hyphenate: hyphenate,
      tightening: label.allowsDefaultTighteningForTruncation)
    content?.addAttributes(line, range: range)
    if span.decoration & 2 != 0 && decoration & 2 == 0 {
      content?.addAttributes(textDecoration(2), range: range)
    }
  }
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
  lazy var decoration = (host.textStyle(id)?.decoration ?? 0) & 3
  let valid = readMarkdownRuns(snapshot, id, text, host.refuse) { range, span in
    if content == nil {
      content = NSMutableAttributedString(string: text, attributes: attributes)
    }
    // TextKit keeps one paragraph style across runs, including its wrapping mode.
    content?.addAttribute(.font, value: markdownFont(span), range: range)
    if span.decoration & 2 != 0 && decoration & 2 == 0 {
      content?.addAttributes(textDecoration(2), range: range)
    }
  }
  return valid ? content : nil
}

// A text with inline atoms links the concrete overload.
@inline(__always) private func placeAtoms<T>(_: some UIView, _: UInt32, _: T, _: UIView) {}
@inline(__always) private func markLineInk<T, U>(_: inout T, _: U, _: UInt32) {}
