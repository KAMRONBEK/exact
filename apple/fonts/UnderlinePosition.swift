#if canImport(UIKit)
  import UIKit
  private typealias LineColor = UIColor
  private typealias LineFont = UIFont
#else
  import AppKit
  private typealias LineColor = NSColor
  private typealias LineFont = NSFont
#endif

private let underlineDistance = NSAttributedString.Key("ExactUnderlineDistance")

struct DecorationMetrics: Hashable {
  fileprivate let width: Float
  fileprivate var distance: CGFloat?

  init(_ width: Float = 0) { self.width = width }
}

func strokeWidth(_ metrics: DecorationMetrics) -> Float { metrics.width }

func readOffset(_ metrics: inout DecorationMetrics, _ row: ExactTextLineInk) {
  if row.lines & 4 != 0 { metrics.distance = CGFloat(row.underline_offset) }
}

func markOffset(_ metrics: DecorationMetrics, _ attrs: inout [NSAttributedString.Key: Any]) {
  guard let distance = metrics.distance, attrs.removeValue(forKey: .underlineStyle) != nil else {
    return
  }
  attrs[underlineDistance] = distance
}

// Work in Core Text coordinates, where the baseline is zero and y increases upwards.
func drawUnderlines(_ line: CTLine, _ ctx: CGContext) {
  let origin = ctx.textPosition
  ctx.saveGState()
  defer { ctx.restoreGState() }
  ctx.translateBy(x: origin.x, y: origin.y)
  let runs = CTLineGetGlyphRuns(line) as! [CTRun]
  let space = CTLineGetTrailingWhitespaceWidth(line)
  if space > 0, let first = runs.first {
    let width = CTLineGetTypographicBounds(line, nil, nil, nil) - space
    let rtl = CTRunGetStatus(first).contains(.rightToLeft)
    clipUnderline(ctx, CGRect(x: rtl ? space : 0, y: 0, width: max(0, width), height: 0))
  }
  for run in runs {
    let attrs = CTRunGetAttributes(run) as NSDictionary
    guard attrs[NSAttributedString.Key.attachment] == nil,
      let offset = attrs[underlineDistance] as? CGFloat,
      let face = attrs[kCTFontAttributeName],
      let value = attrs[NSAttributedString.Key.underlineColor] ?? attrs[
        NSAttributedString.Key.foregroundColor] ?? attrs[kCTForegroundColorAttributeName]
    else { continue }
    let font = face as! CTFont
    let color = (value as? LineColor)?.cgColor ?? (value as! CGColor)
    ctx.setFillColor(color)
    let count = CTRunGetGlyphCount(run)
    guard count > 0 else { continue }
    var glyphs = [CGGlyph](repeating: 0, count: count)
    var positions = [CGPoint](repeating: .zero, count: count)
    CTRunGetGlyphs(run, CFRange(), &glyphs)
    CTRunGetPositions(run, CFRange(), &positions)
    drawStripe(
      ctx, font, offset, glyphs, positions,
      width: CGFloat(CTRunGetTypographicBounds(run, CFRange(), nil, nil, nil)))
  }
}

// The top of the stripe is measured down from the baseline. Glyph paths use a y-up axis.
private func drawStripe(
  _ ctx: CGContext, _ font: CTFont, _ offset: CGFloat, _ glyphs: UnsafePointer<CGGlyph>,
  _ positions: [CGPoint], width: CGFloat? = nil
) {
  guard let left = positions.lazy.map(\.x).min() else { return }
  let thickness = max(1, CTFontGetUnderlineThickness(font))
  let right: CGFloat
  if let width {
    right = left + width
  } else {
    let last = positions.indices.max { positions[$0].x < positions[$1].x }!
    var glyph = glyphs[last]
    right =
      positions[last].x + CGFloat(CTFontGetAdvancesForGlyphs(font, .horizontal, &glyph, nil, 1))
  }
  let stripe = CGRect(x: left, y: -offset - thickness, width: right - left, height: thickness)
  var gaps: [ClosedRange<CGFloat>] = []
  // Only cut out ink that crosses the stripe. The bowl of a descender
  // can be much wider than the part below the baseline.
  for (i, point) in positions.enumerated() {
    let local = stripe.offsetBy(dx: -point.x, dy: -point.y)
    var glyph = glyphs[i]
    guard CTFontGetBoundingRectsForGlyphs(font, .horizontal, &glyph, nil, 1).intersects(local),
      let path = CTFontCreatePathForGlyph(font, glyph, nil)
    else { continue }
    let hit = path.intersection(CGPath(rect: local, transform: nil)).boundingBoxOfPath
    guard !hit.isNull else { continue }
    gaps.append((point.x + hit.minX - thickness)...(point.x + hit.maxX + thickness))
  }
  // TextKit can supply a mixture of left-to-right and right-to-left glyphs in one call.
  var start = left
  gaps.sort { $0.lowerBound < $1.lowerBound }
  for gap in gaps {
    if gap.lowerBound > start {
      ctx.fill(CGRect(x: start, y: stripe.minY, width: gap.lowerBound - start, height: thickness))
    }
    start = max(start, gap.upperBound)
  }
  if start < right {
    ctx.fill(CGRect(x: start, y: stripe.minY, width: right - start, height: thickness))
  }
}

// Use the final positions, including tightening and the ellipsis replacing the hidden glyphs.
private final class OffsetLayout: NSLayoutManager {
  override func showCGGlyphs(
    _ glyphs: UnsafePointer<CGGlyph>, positions: UnsafePointer<CGPoint>, count: Int,
    font: LineFont, textMatrix: CGAffineTransform, attributes: [NSAttributedString.Key: Any],
    in ctx: CGContext
  ) {
    if count > 0, attributes[.attachment] == nil,
      let offset = attributes[underlineDistance] as? CGFloat,
      let ink = (attributes[.underlineColor] ?? attributes[.foregroundColor]) as? LineColor
    {
      let baseline = positions[0].y
      let points = UnsafeBufferPointer(start: positions, count: count).map {
        CGPoint(x: $0.x, y: baseline - $0.y)
      }
      ctx.saveGState()
      ctx.translateBy(x: 0, y: baseline)
      ctx.scaleBy(x: 1, y: -1)
      ctx.setFillColor(ink.cgColor)
      drawStripe(ctx, font as CTFont, offset, glyphs, points)
      ctx.restoreGState()
    }
    super.showCGGlyphs(
      glyphs, positions: positions, count: count, font: font, textMatrix: textMatrix,
      attributes: attributes, in: ctx)
  }
}

private func hasOffset(_ source: NSAttributedString) -> Bool {
  var found = false
  source.enumerateAttribute(underlineDistance, in: NSRange(location: 0, length: source.length)) {
    value, _, stop in
    if value != nil {
      found = true
      stop.pointee = true
    }
  }
  return found
}

// Keep only the ink beyond the label. A large offset needs no bitmap
// for the space between the letters and the underline.
private func includeEdge(
  _ strips: inout [CGRect], _ clip: CGRect, _ low: CGFloat, _ high: CGFloat, margin: CGFloat = 0
) {
  guard low < clip.minY || high > clip.maxY else { return }
  let start = floor(low) - margin
  let end = ceil(high) + margin
  let from = low < clip.minY ? start : max(clip.maxY, start)
  let to = low < clip.minY ? min(clip.minY, end) : end
  var edge = CGRect(x: clip.minX, y: from, width: clip.width, height: to - from)
  guard !edge.isEmpty else { return }
  strips.removeAll { other in
    guard other.intersects(edge) else { return false }
    edge = edge.union(other)
    return true
  }
  strips.append(edge)
}

#if canImport(UIKit)
  // Markdown supplies decoration bits on each span, after the paragraph's own attributes.
  @MainActor func positionMarkdown(
    _ text: NSMutableAttributedString?, _ scene: Snapshot, _ id: UInt32
  ) {
    guard let text, let row = exact_snapshot_text_line_ink(scene.raw, id)?.pointee else { return }
    var metrics = DecorationMetrics()
    readOffset(&metrics, row)
    guard let distance = metrics.distance else { return }
    text.enumerateAttribute(.underlineStyle, in: NSRange(location: 0, length: text.length)) {
      style, range, _ in
      guard style != nil else { return }
      text.removeAttribute(.underlineStyle, range: range)
      text.addAttribute(underlineDistance, value: distance, range: range)
    }
  }

  func labelLayout(_: SelectionLayout.Type) -> NSLayoutManager { OffsetLayout() }

  @MainActor func underlineEdges(_ label: PlainTypographyLabel, _ strips: [CGRect]) -> [CGRect] {
    guard let text = label.attributedText, hasOffset(text), !label.textContentBounds.isEmpty else {
      return strips
    }
    let lines = SelectionLayout(label, text)
    let layout = lines.layout
    let bounds = label.bounds
    var result = strips
    layout.enumerateLineFragments(forGlyphRange: layout.glyphRange(for: lines.container)) {
      box, _, _, row, _ in
      guard row.length > 0 else { return }
      let base =
        label.textContentBounds.minY + box.minY + layout.location(forGlyphAt: row.location).y
      let range = layout.characterRange(forGlyphRange: row, actualGlyphRange: nil)
      lines.storage.enumerateAttributes(in: range) { attrs, _, _ in
        guard let distance = attrs[underlineDistance] as? CGFloat,
          let font = attrs[.font] as? UIFont
        else { return }
        let top = base + distance
        let bottom = top + max(1, CTFontGetUnderlineThickness(font))
        includeEdge(&result, bounds, top, bottom, margin: 1)
      }
    }
    return result
  }

  @MainActor func drawOffsetLabel(_ label: UILabel, _ rect: CGRect) -> Bool {
    guard let source = label.attributedText, hasOffset(source),
      let ctx = UIGraphicsGetCurrentContext()
    else { return false }
    let lines = SelectionLayout(label, source)
    let displayed = NSRange(location: 0, length: lines.storage.length)
    lines.storage.enumerateAttribute(.foregroundColor, in: displayed) { color, range, _ in
      if color == nil, let ink = label.textColor {
        lines.storage.addAttribute(.foregroundColor, value: ink, range: range)
      }
    }
    let layout = lines.layout
    let glyphs = layout.glyphRange(for: lines.container)
    ctx.saveGState()
    defer { ctx.restoreGState() }
    clipUnderline(ctx, rect)
    label.traitCollection.performAsCurrent {
      layout.drawBackground(forGlyphRange: glyphs, at: rect.origin)
      layout.drawGlyphs(forGlyphRange: glyphs, at: rect.origin)
    }
    return true
  }
#else
  private final class UnderlineEdge: CALayer {
    override func action(forKey event: String) -> CAAction? { nil }
  }

  @MainActor func clearUnderlineEdges(_ view: SceneTextView) {
    for case let edge as UnderlineEdge in view.layer?.sublayers ?? [] {
      edge.removeFromSuperlayer()
    }
  }

  // A cached row image covers only the label. Keep any overhanging ink with the view.
  @MainActor func needsUnderlineEdges(_ view: SceneTextView, _ label: MacLabel) -> Bool {
    clearUnderlineEdges(view)
    if label.runs.joined != nil { return hasOffset(view.readerText(label)) }
    return label.decoration & 1 != 0 && label.lineInk.metrics.distance != nil
  }

  @MainActor func drawWithUnderlineEdges(
    _ view: SceneTextView, _ line: CTLine, _ baseline: CGFloat, _ ctx: CGContext,
    _ scale: CGFloat, _ space: CGColorSpace, _ draw: (CGContext) -> Void
  ) {
    draw(ctx)
    let clip = ctx.boundingBoxOfClipPath
    var strips = [CGRect]()
    for run in CTLineGetGlyphRuns(line) as! [CTRun] {
      let attrs = CTRunGetAttributes(run) as NSDictionary
      guard let offset = attrs[underlineDistance] as? CGFloat,
        let face = attrs[kCTFontAttributeName]
      else { continue }
      let top = baseline - offset
      let bottom = top - max(1, CTFontGetUnderlineThickness(face as! CTFont))
      includeEdge(&strips, clip, bottom, top)
    }
    for rect in strips {
      let edge = UnderlineEdge()
      edge.frame = CGRect(
        x: rect.minX, y: view.bitmapHeight - rect.maxY, width: rect.width, height: rect.height)
      edge.contentsScale = scale
      edge.contents = macDrawBitmap(rect.size, scale, space) { extra in
        extra.translateBy(x: -rect.minX, y: -rect.minY)
        extra.textMatrix = .identity
        draw(extra)
      }
      view.layer?.addSublayer(edge)
    }
  }

  @MainActor func drawOffsetTail(
    _ text: NSAttributedString, _ baseline: CGFloat, _ rect: CGRect, _ ctx: CGContext
  ) -> Bool {
    guard hasOffset(text) else { return false }
    let storage = NSTextStorage(attributedString: text)
    let layout = OffsetLayout()
    let container = NSTextContainer(
      size: CGSize(width: rect.width, height: .greatestFiniteMagnitude))
    container.lineFragmentPadding = 0
    container.maximumNumberOfLines = 1
    let style = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    container.lineBreakMode = style?.lineBreakMode ?? .byTruncatingTail
    layout.addTextContainer(container)
    storage.addLayoutManager(layout)
    let glyphs = layout.glyphRange(for: container)
    guard glyphs.length > 0 else { return false }
    ctx.saveGState()
    defer { ctx.restoreGState() }
    clipUnderline(ctx, rect)
    ctx.translateBy(x: rect.minX, y: baseline + layout.location(forGlyphAt: 0).y)
    ctx.scaleBy(x: 1, y: -1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
    withExtendedLifetime(storage) {
      layout.drawBackground(forGlyphRange: glyphs, at: .zero)
      layout.drawGlyphs(forGlyphRange: glyphs, at: .zero)
    }
    return true
  }
#endif

// A shortened line can retain the hidden characters in its layout range.
private func clipUnderline(_ ctx: CGContext, _ used: CGRect) {
  let clip = ctx.boundingBoxOfClipPath
  ctx.clip(to: CGRect(x: used.minX, y: clip.minY, width: used.width, height: clip.height))
}

// TextKit reports the width of the displayed line, but its range can include
// the characters replaced by an ellipsis. They must not cut gaps in the line.
func readerUnderline(
  _ text: NSAttributedString, _ box: CGRect, _ baseline: CGFloat, _ mode: NSLineBreakMode,
  _ ctx: CGContext
) {
  guard hasOffset(text), box.width > 0 else { return }
  var line = CTLineCreateWithAttributedString(text)
  if mode == .byTruncatingTail || mode == .byTruncatingMiddle,
    CTLineGetTypographicBounds(line, nil, nil, nil) > box.width + 0.5
  {
    let attrs = text.attributes(at: 0, effectiveRange: nil)
    let token = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: attrs))
    let cut: CTLineTruncationType = mode == .byTruncatingMiddle ? .middle : .end
    guard let visible = CTLineCreateTruncatedLine(line, box.width + 0.5, cut, token) else { return }
    line = visible
  }
  ctx.saveGState()
  defer { ctx.restoreGState() }
  clipUnderline(ctx, box)
  ctx.textPosition = CGPoint(x: box.minX, y: -baseline)
  drawUnderlines(line, ctx)
}

@MainActor func drawOffsetLines(
  _ layout: NSLayoutManager, _ glyphs: NSRange, _ origin: CGPoint, _ ctx: CGContext
) {
  guard let storage = layout.textStorage else { return }
  ctx.saveGState()
  defer { ctx.restoreGState() }
  ctx.translateBy(x: origin.x, y: origin.y)
  ctx.scaleBy(x: 1, y: -1)
  layout.enumerateLineFragments(forGlyphRange: glyphs) { box, used, container, row, _ in
    guard row.length > 0 else { return }
    let range = layout.characterRange(forGlyphRange: row, actualGlyphRange: nil)
    let text = storage.attributedSubstring(from: range)
    let baseline = box.minY + layout.location(forGlyphAt: row.location).y
    readerUnderline(text, used, baseline, container.lineBreakMode, ctx)
  }
}
