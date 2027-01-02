import CoreText
import Foundation
import QuartzCore

// Visual order can differ from source order. Keep the original UTF-8 cluster
// bounds even when the advance is negative.
struct GlyphSpan {
  let left, right: CGFloat
  let start, end: Int
}

extension ExglWire.DecodedLine {
  func visitSpans(_ visit: (GlyphSpan) -> Void) {
    for run in runs {
      let count = min(
        run.positions.count, run.advances.count, run.sourceStarts.count, run.sourceEnds.count)
      for i in 0..<count {
        let x = run.positions[i].x
        let end = x + run.advances[i]
        guard x != end else { continue }
        visit(
          GlyphSpan(
            left: min(x, end), right: max(x, end),
            start: run.sourceStarts[i], end: run.sourceEnds[i]))
      }
    }
  }
}

extension ExglWire.DecodedDocument {
  static let empty = Self(version: 0, lines: [], sourceText: "", isRTL: false)

  func hitTestCharacter(at point: CGPoint, clampVertical: Bool = true, cluster: Bool = false)
    -> Int?
  {
    guard !sourceText.isEmpty, let first = lines.first else { return nil }
    let inside = lines.first { point.y >= $0.originY && point.y <= $0.originY + $0.height }
    let outside = point.y < first.originY ? first : lines.last
    guard let line = inside ?? (clampVertical ? outside : nil) else { return nil }
    var spans: [GlyphSpan] = []
    line.visitSpans { if $0.end > $0.start { spans.append($0) } }
    spans.sort { $0.left < $1.left }
    guard let last = spans.last else { return nil }

    func edge(_ i: Int, right: Bool) -> Int {
      let span = spans[i]
      if cluster { return span.start }
      let rtl: Bool
      if i + 1 < spans.count && spans[i + 1].start != span.start {
        rtl = spans[i + 1].start < span.start
      } else if i > 0 && spans[i - 1].start != span.start {
        rtl = spans[i - 1].start > span.start
      } else {
        rtl = isRTL
      }
      return right == rtl ? span.start : span.end
    }

    if point.x <= spans[0].left { return edge(0, right: false) }
    if point.x >= last.right { return edge(spans.count - 1, right: true) }
    var best = 0
    var distance = CGFloat.greatestFiniteMagnitude
    for (i, span) in spans.enumerated() {
      let gap = max(span.left - point.x, point.x - span.right)
      if gap < distance {
        distance = gap
        best = i
        if gap <= 0 { break }
      }
    }
    return edge(best, right: point.x >= (spans[best].left + spans[best].right) * 0.5)
  }

  func selectionRects(for range: Range<Int>) -> [CGRect] {
    guard !range.isEmpty else { return [] }
    var rects: [CGRect] = []
    for line in lines {
      var spans: [(CGFloat, CGFloat)] = []
      line.visitSpans { span in
        if span.end > range.lowerBound && span.start < range.upperBound {
          spans.append((span.left, span.right))
        }
      }
      spans.sort { $0.0 < $1.0 }
      guard var (left, right) = spans.first else { continue }
      for (lo, hi) in spans.dropFirst() {
        if lo > right + 1 {
          rects.append(CGRect(x: left, y: line.originY, width: right - left, height: line.height))
          left = lo
        }
        right = max(right, hi)
      }
      rects.append(CGRect(x: left, y: line.originY, width: right - left, height: line.height))
    }
    return rects
  }

  func text(in selection: Range<Int>?) -> String? {
    guard let selection, !selection.isEmpty else { return nil }
    let bytes = sourceText.utf8
    let range = selection.clamped(to: 0..<bytes.count)
    let lo = bytes.index(bytes.startIndex, offsetBy: range.lowerBound)
    let hi = bytes.index(lo, offsetBy: range.count)
    guard !range.isEmpty, let start = String.Index(lo, within: sourceText),
      let end = String.Index(hi, within: sourceText)
    else { return nil }
    return String(sourceText[start..<end])
  }
}

// Products without coloured lines keep no line colours in their glyph runs.
struct PlainLineInk: Equatable {
  mutating func resolve<T, U>(_: T, _: U, _: UInt32) {}
  func colour(strike: Bool, dark: Bool) -> UInt32? { nil }
}
private func initialLineInk<T>(_: T.Type) -> PlainLineInk { .init() }

@inline(__always) @discardableResult
func resetGlyphStrikeEdges<T>(_: @autoclosure () -> T?) -> CALayer? { nil }

@inline(__always) private func drawGlyphStrikes<T>(
  _: T?, _: CGContext, _: CGFloat, _: CGFloat, _: CGFloat, _: Bool, _: (UInt32) -> CGColor,
  _: CALayer?
) -> Bool { false }

@inline(__always) private func drawGlyphUnderlines<T>(
  _: T?, _: CGContext, _: CTFont, _: [CGGlyph], _: [CGPoint], _: Range<Int>, _: CGFloat,
  _: CGFloat, _: Bool, _: CGColor, _: (UInt32) -> CGColor
) -> Bool { false }

extension ExglWire {
  /// The colours of a part of the text, by its UTF-8 range. A run in the wire has only the light one.
  struct Ink: Equatable {
    var bytes: Range<Int>
    let light: UInt32
    let dark: UInt32
    /// The lines that it has besides those of its run.
    var decorations: UInt8 = 0
    var lines = initialLineInk(CGColor.self)
    var inheritsInk = false
  }

  /// The glyphs of a run by their ink. The wire joins neighbours that differ only in the dark colour.
  private static func parts(_ run: GlyphRun, _ inks: [Ink]) -> [(glyphs: Range<Int>, ink: Ink?)] {
    guard !inks.isEmpty, run.sourceStarts.count == run.glyphs.count else {
      return [(0..<run.glyphs.count, nil)]
    }
    var parts: [(glyphs: Range<Int>, ink: Ink?)] = []
    func find(_ i: Int) -> Ink? {
      let (start, end) = (run.sourceStarts[i], run.sourceEnds[i])
      // An ellipsis stands for no text and takes the ink beside it.
      if start == end { return parts.last?.ink ?? (i + 1 < run.glyphs.count ? find(i + 1) : nil) }
      if let last = parts.last?.ink, last.bytes.contains(start) { return last }
      return inks.first { $0.bytes.contains(start) }
    }
    for i in run.glyphs.indices {
      let ink = find(i)
      if let last = parts.last, last.ink == ink {
        parts[parts.count - 1].glyphs = last.glyphs.lowerBound..<i + 1
      } else {
        parts.append((i..<i + 1, ink))
      }
    }
    return parts
  }

  static func draw(
    _ lines: [DecodedLine], in ctx: CGContext, origin: CGPoint, height: CGFloat,
    font: (UInt32, UInt32) -> UnsafeRawPointer?, ink: CGColor, inks: [Ink], dark: Bool,
    color: (UInt32) -> CGColor, strikeLayer: CALayer? = nil
  ) {
    ctx.saveGState()
    ctx.translateBy(x: 0, y: height)
    ctx.scaleBy(x: 1, y: -1)
    ctx.textMatrix = .identity
    var positions: [CGPoint] = []
    for line in lines {
      for run in line.runs where !run.glyphs.isEmpty {
        guard let ref = font(run.faceIndex, run.sizeBits) else { continue }
        let face = Unmanaged<CTFont>.fromOpaque(ref).takeUnretainedValue()
        positions.removeAll(keepingCapacity: true)
        positions.reserveCapacity(run.positions.count)
        for p in run.positions {
          positions.append(CGPoint(x: origin.x + p.x, y: height - (origin.y + p.y)))
        }
        for part in parts(run, inks) {
          let foreground =
            part.ink.flatMap { $0.inheritsInk ? nil : color(dark ? $0.dark : $0.light) }
            ?? (run.colorRgba == 0 ? ink : color(run.colorRgba))
          ctx.setFillColor(foreground)
          run.glyphs.withUnsafeBufferPointer { glyphs in
            positions.withUnsafeBufferPointer {
              CTFontDrawGlyphs(
                face, glyphs.baseAddress! + part.glyphs.lowerBound,
                $0.baseAddress! + part.glyphs.lowerBound, part.glyphs.count, ctx)
            }
          }
          let decorations = run.decorations | (part.ink?.decorations ?? 0)
          guard decorations != 0 else { continue }
          var left = CGFloat.greatestFiniteMagnitude
          var right = -CGFloat.greatestFiniteMagnitude
          for i in part.glyphs {
            let p = positions[i]
            let end = p.x + (i < run.advances.count ? run.advances[i] : 0)
            left = min(left, p.x, end)
            right = max(right, p.x, end)
          }
          guard right > left else { continue }
          let size = CGFloat(Float(bitPattern: run.sizeBits))
          let thickness = max(1, (size / 16).rounded())
          let baseline = height - (origin.y + line.originY + line.baseline)
          func rule(_ y: CGFloat, strike: Bool) {
            let line = part.ink?.lines.colour(strike: strike, dark: dark)
            ctx.setFillColor(line.map(color) ?? foreground)
            ctx.fill(
              CGRect(x: left, y: y - thickness * 0.5, width: right - left, height: thickness))
          }
          if decorations & decoUnderline != 0,
            !drawGlyphUnderlines(
              part.ink?.lines, ctx, face, run.glyphs, positions, part.glyphs, baseline,
              right - left, dark, foreground, color)
          {
            rule(baseline - max(1.8, size * 0.12), strike: false)
          }
          if decorations & decoLineThrough != 0,
            !drawGlyphStrikes(
              part.ink?.lines, ctx, left, right - left, baseline, dark, color, strikeLayer)
          {
            rule(baseline + size * 0.30, strike: true)
          }
        }
      }
    }
    ctx.restoreGState()
  }
}
