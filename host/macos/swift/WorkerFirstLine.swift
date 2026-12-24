import CoreText

// The painter puts the same runs on a first line that ends at a break or with the text. A wrapped
// line can end at another word there, so its paragraph keeps the baseline of its largest font.
func workerFirstBaseline(
  _: WorkerCoreTextMeasurer, _ text: CFAttributedString, _ lineHeight: CGFloat?,
  _ firstLine: () -> CTLine?
) -> CGFloat? {
  guard let line = firstLine() else { return nil }
  let end = CTLineGetStringRange(line).length
  let string = CFAttributedStringGetString(text)!
  let breaks: [UniChar] = [0x0A, 0x2028, 0x2029]
  guard end > 0,
    end == CFStringGetLength(string)
      || breaks.contains(CFStringGetCharacterAtIndex(string, end - 1))
  else { return nil }
  var (ascent, descent): (CGFloat, CGFloat) = (0, 0)
  CTLineGetTypographicBounds(line, &ascent, &descent, nil)
  return macLineBaseline(ascent, descent, lineHeight)
}
