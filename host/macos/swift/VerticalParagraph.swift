import AppKit

func drawsColumns(_ label: MacLabel) -> Bool { label.decoration & 4 != 0 }

private func columnFlush(_ label: MacLabel) -> CGFloat {
  label.alignment == .center ? 0.5 : (label.alignment == .right ? 1 : 0)
}

func columnHit(_ label: MacLabel, _ text: NSAttributedString, _ rect: CGRect, _ point: CGPoint)
  -> (CTLine, CGFloat)?
{
  guard rect.contains(point) else { return nil }
  let layout = macColumns(text, label.font, label.lineHeight, label.clips ? .infinity : rect.height)
  let distance = rect.maxX - point.x
  for (index, line) in layout.lines.enumerated() {
    let x = distance - CGFloat(index) * (layout.pitch + layout.gap)
    guard x >= 0, x < layout.pitch else { continue }
    let offset = CTLineGetPenOffsetForFlush(line, columnFlush(label), rect.height)
    return (line, point.y - rect.minY - offset)
  }
  return nil
}

func drawColumns(
  _ label: MacLabel, _ text: NSAttributedString, _ rect: CGRect, _ ctx: CGContext
) {
  let layout = macColumns(text, label.font, label.lineHeight, label.clips ? .infinity : rect.height)
  layout.draw(ctx, in: rect, flush: columnFlush(label))
}

@MainActor func orientReader(_ reader: NSTextView, _ label: MacLabel, _ rect: CGRect) {
  let vertical = drawsColumns(label)
  if (reader.layoutOrientation == .vertical) != vertical {
    reader.setLayoutOrientation(vertical ? .vertical : .horizontal)
    reader.isHorizontallyResizable = false
    reader.isVerticallyResizable = false
    reader.textContainer?.widthTracksTextView = !vertical
    reader.textContainer?.heightTracksTextView = false
    if reader.frame != rect { reader.frame = rect }
    if !vertical { reader.textContainer?.size.width = rect.width }
  }
  // AppKit rotates the bounds. Tracking the physical width would shorten each column.
  if vertical, let container = reader.textContainer, container.size.width != rect.height {
    container.size = NSSize(width: rect.height, height: .greatestFiniteMagnitude)
  }
}

// Core Text can halve a leading bracket's advance in Japanese. AppKit needs
// the font's vertical half metrics explicitly to start the column there.
@MainActor func readerPunctuation(_ source: NSAttributedString, _ reader: NSTextView)
  -> NSAttributedString
{
  #if UNIFORM_COLUMNS
    let source = reader.layoutOrientation == .vertical ? VerticalText.lettered(source) : source
  #endif
  guard reader.layoutOrientation == .vertical,
    source.string.unicodeScalars.contains(where: {
      $0.properties.generalCategory == .openPunctuation
    }),
    let font = source.attribute(.font, at: 0, effectiveRange: nil) as? NSFont,
    let container = reader.textContainer
  else { return source }
  let length = container.lineBreakMode == .byClipping ? CGFloat.infinity : container.size.width
  let layout = VerticalText(source, font, nil, 0, length)
  var result: NSMutableAttributedString?
  for line in layout.lines {
    let start = CTLineGetStringRange(line).location
    let range = (source.string as NSString).rangeOfComposedCharacterSequence(at: start)
    let prefix = source.attributedSubstring(from: range)
    guard prefix.string.unicodeScalars.first?.properties.generalCategory == .openPunctuation,
      let base = prefix.attribute(.font, at: 0, effectiveRange: nil) as? NSFont,
      let runs = CTLineGetGlyphRuns(line) as? [CTRun],
      let run = runs.first, CTRunGetGlyphCount(run) > 0,
      let face = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName] as? NSFont
    else { continue }
    var glyph = CGGlyph()
    CTRunGetGlyphs(run, CFRange(location: 0, length: 1), &glyph)
    let full = CTFontGetAdvancesForGlyphs(face, .vertical, &glyph, nil, 1)
    let advance = VerticalText(prefix, base, nil, 0, .infinity).advance
    guard abs(advance - full / 2) < 0.5 else { continue }
    let descriptor = CTFontDescriptorCreateWithAttributes(
      [
        kCTFontFeatureSettingsAttribute: [
          [kCTFontOpenTypeFeatureTag: "vhal", kCTFontOpenTypeFeatureValue: 1]
        ]
      ] as CFDictionary)
    if result == nil { result = NSMutableAttributedString(attributedString: source) }
    // Disable automatic kerning at a soft wrap so TextKit uses the half advance once.
    if prefix.attribute(.kern, at: 0, effectiveRange: nil) == nil {
      result?.addAttribute(.kern, value: 0, range: range)
    }
    result?.addAttribute(
      .font, value: CTFontCreateCopyWithAttributes(base, 0, nil, descriptor), range: range)
  }
  return result ?? source
}
