import CoreText
import Foundation

// Intrinsic advances round up to one core layout unit. A whole-point
// ceiling here can shift a trailing label by three device pixels.
func layoutAdvance(_ value: CGFloat) -> Float {
  let width = ceil(value * 64) / 64
  let answer = Float(width)
  return CGFloat(answer) < width ? answer.nextUp : answer
}

/// The width a measurer lays text out at. An offer of -0 asks for the narrowest width, which
/// is the longest piece that cannot break. Every Apple measurer resolves the offer here and
/// answers it with this width. The lines laid out at it can be narrower, because a clamp can
/// hide the longest piece and TextKit can hyphenate it.
///
/// Joined runs keep a font change within a word from introducing a break. Foundation and
/// Core Text use UTF-16 offsets.
func fittingWidth(
  _ offer: Float, _ content: NSAttributedString, _ wrap: UInt32,
  _ breaks: inout CFStringTokenizer?
) -> Float {
  guard offer == 0 && offer.sign == .minus else { return offer }
  let text = content.string as NSString
  guard text.length > 0 else { return 0 }
  let setter = CTTypesetterCreateWithAttributedString(content)
  var widest: Double = 0
  func measure(_ range: CFRange) {
    let line = CTTypesetterCreateLine(setter, range)
    let width = CTLineGetTypographicBounds(line, nil, nil, nil)
    widest = max(widest, width - CTLineGetTrailingWhitespaceWidth(line))
  }
  if wrap == 2 {  // overflow-wrap: anywhere
    var offset = 0
    while offset < text.length {
      let range = text.rangeOfComposedCharacterSequence(at: offset)
      measure(CFRange(location: range.location, length: range.length))
      offset = NSMaxRange(range)
    }
  } else if (0..<text.length).allSatisfy({ offset in
    let unit = text.character(at: offset)
    return unit == 32 || (48...57).contains(unit) || (97...122).contains(unit | 32)
      || (unit == 46 && offset + 1 == text.length && offset > 0
        && text.character(at: offset - 1) != 32)
  }) {
    // ASCII words with an optional final period break after complete runs of spaces.
    var start = 0
    for end in 1..<text.length
    where text.character(at: end - 1) == 32 && text.character(at: end) != 32 {
      measure(CFRange(location: start, length: end - start))
      start = end
    }
    measure(CFRange(location: start, length: text.length - start))
  } else {
    let range = CFRange(location: 0, length: text.length)
    let tokens: CFStringTokenizer
    if let held = breaks {
      CFStringTokenizerSetString(held, text, range)
      tokens = held
    } else {
      guard
        let made = CFStringTokenizerCreate(nil, text, range, kCFStringTokenizerUnitLineBreak, nil)
      else {
        measure(range)
        return layoutAdvance(widest)
      }
      breaks = made
      tokens = made
    }
    // Keep the native line breaker without retaining the measured paragraph.
    defer { CFStringTokenizerSetString(tokens, "" as CFString, CFRange()) }
    while !CFStringTokenizerAdvanceToNextToken(tokens).isEmpty {
      measure(CFStringTokenizerGetCurrentTokenRange(tokens))
    }
  }
  return layoutAdvance(widest)
}
