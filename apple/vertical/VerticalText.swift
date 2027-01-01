import CoreText
import Foundation

#if UNIFORM_COLUMNS
  #if canImport(UIKit)
    import UIKit
    private typealias SystemFont = UIFont
  #else
    import AppKit
    private typealias SystemFont = NSFont
  #endif
#endif

/// All coordinates except the drawing rectangle are in line order. The first line
/// occupies the rightmost column when the context turns clockwise.
struct VerticalText {
  let lines: [CTLine]
  private let minimum: Float?
  let pitch: CGFloat
  let gap: CGFloat

  init(
    _ source: NSAttributedString, _ font: CTFont, _ height: CGFloat?, _ gap: CGFloat,
    _ length: CGFloat, wrap: UInt32 = 0
  ) {
    pitch = height ?? ceil(CTFontGetAscent(font) + CTFontGetDescent(font) + CTFontGetLeading(font))
    self.gap = gap
    #if UNIFORM_COLUMNS
      let source = Self.lettered(source)
    #endif
    let text = NSMutableAttributedString(attributedString: source)
    var start = 0
    for cluster in source.string {
      let count = cluster.utf16.count
      let range = NSRange(location: start, length: count)
      if Self.upright(cluster.unicodeScalars.first!.value) {
        text.addAttribute(.init(kCTVerticalFormsAttributeName as String), value: true, range: range)
      } else {
        let face =
          text.attribute(.init(kCTFontAttributeName as String), at: start, effectiveRange: nil)
          as! CTFont
        let offset = (CTFontGetDescent(face) - CTFontGetAscent(face)) / 2
        text.addAttribute(
          .init(kCTBaselineOffsetAttributeName as String), value: offset, range: range)
      }
      start += count
    }
    var breaks: CFStringTokenizer?
    minimum =
      length == 0 && length.sign == .minus
      ? fittingWidth(-0.0, text, wrap, &breaks) : nil
    let limit = minimum.map { CGFloat($0) } ?? min(length, 1e12)
    let setter = CTTypesetterCreateWithAttributedString(text)
    var result: [CTLine] = []
    start = 0
    while start < text.length {
      var count = CTTypesetterSuggestLineBreak(setter, start, limit)
      if count == 0 {
        count = (source.string as NSString).rangeOfComposedCharacterSequence(at: start).length
      }
      result.append(CTTypesetterCreateLine(setter, CFRange(location: start, length: count)))
      start += count
    }
    lines = result
  }

  var extent: CGFloat { CGFloat(lines.count) * pitch + CGFloat(max(0, lines.count - 1)) * gap }
  var advance: CGFloat {
    if let minimum { return CGFloat(minimum) }
    return lines.reduce(0) { max($0, CTLineGetTypographicBounds($1, nil, nil, nil)) }
  }

  func draw(_ ctx: CGContext, in rect: CGRect, flush: CGFloat) {
    ctx.saveGState()
    defer { ctx.restoreGState() }
    // Quantizing the rotated baseline shifts sideways capitals by a device pixel.
    ctx.setAllowsFontSubpixelPositioning(true)
    ctx.setShouldSubpixelPositionFonts(true)
    ctx.setAllowsFontSubpixelQuantization(false)
    ctx.setShouldSubpixelQuantizeFonts(false)
    ctx.textMatrix = .identity
    ctx.translateBy(x: rect.maxX - pitch / 2, y: rect.maxY)
    ctx.rotate(by: -.pi / 2)
    for (index, line) in lines.enumerated() {
      let offset = CTLineGetPenOffsetForFlush(line, flush, rect.height)
      ctx.textPosition = CGPoint(x: offset, y: -CGFloat(index) * (pitch + gap))
      CTLineDraw(line, ctx)
    }
  }

  #if UNIFORM_COLUMNS
    /// The letters that lie on their side are in the renderer's font where the app names none, as on a
    /// level line. That font has none of the upright ones.
    static func lettered(_ source: NSAttributedString) -> NSAttributedString {
      let text = NSMutableAttributedString(attributedString: source)
      let name = NSAttributedString.Key(kCTFontAttributeName as String)
      let all = NSRange(location: 0, length: text.length)
      source.enumerateAttribute(name, in: all) { face, run, _ in
        guard let face, let own = ownFont(like: face as! CTFont) else { return }
        var start = run.location
        for cluster in (source.string as NSString).substring(with: run) {
          let range = NSRange(location: start, length: cluster.utf16.count)
          if !upright(cluster.unicodeScalars.first!.value) {
            text.addAttribute(name, value: own, range: range)
          }
          start += range.length
        }
      }
      return text
    }

    /// The renderer's font for one of the system's. None for a font that the app names.
    private static func ownFont(like face: CTFont) -> CTFont? {
      let (size, family) = (CTFontGetSize(face), CTFontCopyFamilyName(face))
      let isFamily = { (font: CTFont?) in font.map(CTFontCopyFamilyName) == family }
      // An iOS worker measures in the first of these. All else is in the second.
      let fixed =
        isFamily(CTFontCreateUIFontForLanguage(.userFixedPitch, size, nil))
        || isFamily(SystemFont.monospacedSystemFont(ofSize: size, weight: .regular))
      guard fixed || isFamily(CTFontCreateUIFontForLanguage(.system, size, nil)) else { return nil }
      let traits = CTFontCopyTraits(face) as NSDictionary
      let weight = traits[kCTFontWeightTrait] as? CGFloat ?? 0
      // The system's weights from 100 to 900.
      let weights: [CGFloat] = [-0.8, -0.6, -0.4, 0, 0.23, 0.3, 0.4, 0.56, 0.62]
      let nearest = weights.indices.min { abs(weights[$0] - weight) < abs(weights[$1] - weight) }!
      let italic = CTFontGetSymbolicTraits(face).contains(.traitItalic)
      let own = exact_uniform_system_font(
        UInt32(nearest + 1) * 100, italic, fixed, Float(size).bitPattern)
      return own.map { Unmanaged<CTFont>.fromOpaque($0).takeRetainedValue() }
    }
  #endif

  // Unicode 18.0.0 VerticalOrientation.txt, joined U, Tu and Tr ranges.
  // https://www.unicode.org/license.txt
  private static func upright(_ scalar: UInt32) -> Bool {
    switch scalar {
    case 0xa7, 0xa9, 0xae, 0xb1: return true
    case 0xbc...0xbe, 0xd7, 0xf7, 0x2ea...0x2eb: return true
    case 0x1100...0x11ff, 0x1401...0x167f, 0x18b0...0x18ff, 0x2016: return true
    case 0x2018...0x2019, 0x201c...0x201d, 0x2020...0x2021, 0x2030...0x2031: return true
    case 0x203b...0x203c, 0x2042, 0x2047...0x2049, 0x2051: return true
    case 0x2065, 0x20dd...0x20e0, 0x20e2...0x20e4, 0x2100...0x2101: return true
    case 0x2103...0x2109, 0x210f, 0x2113...0x2114, 0x2116...0x2117: return true
    case 0x211e...0x2123, 0x2125, 0x2127, 0x2129: return true
    case 0x212e, 0x2135...0x213f, 0x2145...0x214a, 0x214c...0x214d: return true
    case 0x214f...0x2189, 0x218c...0x218f, 0x221e, 0x2234...0x2235: return true
    case 0x2300...0x2307, 0x230c...0x231f, 0x2324...0x232b, 0x237d...0x239a: return true
    case 0x23be...0x23cd, 0x23cf, 0x23d1...0x23db, 0x23e2...0x2422: return true
    case 0x2424...0x24ff, 0x25a0...0x2619, 0x2620...0x2767, 0x2776...0x2793: return true
    case 0x2b12...0x2b2f, 0x2b50...0x2b59, 0x2b97, 0x2bb8...0x2bd1: return true
    case 0x2bd3...0x2beb, 0x2bf0...0x2bff, 0x2e50...0x2e51, 0x2e80...0xa4cf: return true
    case 0xa960...0xa97f, 0xac00...0xd7ff, 0xe000...0xfaff, 0xfe10...0xfe1f: return true
    case 0xfe30...0xfe48, 0xfe50...0xfe57, 0xfe59...0xfe62, 0xfe67...0xfe6f: return true
    case 0xff01...0xff0c, 0xff0e...0xff1b, 0xff1f...0xff60, 0xffe0...0xffe7: return true
    case 0xfff0...0xfff8, 0xfffc...0xfffd, 0x10980...0x1099f, 0x11580...0x115ff: return true
    case 0x11a00...0x11abf, 0x13000...0x1467f, 0x16fe0...0x191df, 0x1aff0...0x1b2ff: return true
    case 0x1cec0...0x1cedc, 0x1cee0...0x1cef0, 0x1cefe...0x1cfcf, 0x1d000...0x1d1ff: return true
    case 0x1d250...0x1d281, 0x1d2e0...0x1d37f, 0x1d800...0x1daaf, 0x1f000...0x1f7ff: return true
    case 0x1f900...0x1faff, 0x20000...0x2fffd, 0x30000...0x3fffd, 0xf0000...0xffffd: return true
    case 0x100000...0x10fffd: return true
    default: return false
    }
  }
}
