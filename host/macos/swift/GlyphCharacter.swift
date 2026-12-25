@MainActor func macGlyphCharacter(_ view: NSView, _ point: CGPoint) -> NSRange? {
  guard let glyphs = view as? MacGlyphTextView else { return nil }
  let text = glyphs.sourceText
  let bytes = text.utf8
  for line in glyphs.decodedLines
  where point.y >= line.originY && point.y < line.originY + line.height {
    for run in line.runs {
      for (i, advance) in run.advances.enumerated() where advance != 0 {
        // From right to left the advance is negative, so the part counts in reading order.
        let part = (point.x - run.positions[i].x) / advance
        guard part >= 0, part < 1 else { continue }
        let start = bytes.index(bytes.startIndex, offsetBy: run.sourceStarts[i])
        let end = bytes.index(bytes.startIndex, offsetBy: run.sourceEnds[i])
        // One glyph can stand for several characters. Each has an equal share of its advance.
        let characters = text[start..<end].count
        guard characters > 0 else { return nil }
        let at = text.index(start, offsetBy: Int(part * CGFloat(characters)))
        return (text as NSString).rangeOfComposedCharacterSequence(at: at.utf16Offset(in: text))
      }
    }
  }
  return nil
}
