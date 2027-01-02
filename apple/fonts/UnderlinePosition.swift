#if canImport(UIKit)
  import UIKit
  private typealias LineColor = UIColor
  private typealias LineFont = UIFont
#else
  import AppKit
  private typealias LineColor = NSColor
  private typealias LineFont = NSFont
#endif

private let underlineBands = NSAttributedString.Key("ExactUnderlines")

private let strikeBands = NSAttributedString.Key("ExactStrikes")

private struct OuterLine: Hashable {
  let distance, thickness: CGFloat
  let colour: TextLineInk.Pair?
}

private struct Band {
  let distance: CGFloat?
  let thickness: CGFloat
  let ink: LineColor?
}

struct DecorationMetrics: Hashable {
  fileprivate let width: Float
  fileprivate var distance: CGFloat?
  fileprivate var around: [OuterLine] = []
  fileprivate var inherited = false
  fileprivate var strikes: [OuterLine] = []
  fileprivate var inheritsStrike = false

  fileprivate var positioned: Bool { distance != nil || !around.isEmpty }

  init(_ width: Float = 0) { self.width = width }
}

func adaptiveUnderline(_ metrics: DecorationMetrics) -> Bool {
  (metrics.around + metrics.strikes).contains { line in
    guard let pair = line.colour else { return true }
    return pair.light != pair.dark
  }
}

func strokeWidth(_ metrics: DecorationMetrics) -> Float { metrics.width }

func readOffset(_ metrics: inout DecorationMetrics, _ row: ExactTextLineInk) {
  if row.lines & 4 != 0 { metrics.distance = CGFloat(row.underline_offset) }
}

private func decorated(_ scene: Snapshot, _ id: UInt32, _ mask: UInt32 = 3) -> ExactSceneTextStyle?
{
  guard let style: ExactSceneTextStyle = scene.row(id, .textstyle), style.decoration & mask != 0
  else { return nil }
  return style
}

// The inner row need not change when an outer line changes colour or moves.
func includeUnderlinedText(_ changed: inout Set<UInt32>, _ scene: Snapshot) {
  var pending = Array(changed)
  while let id = pending.popLast() {
    guard decorated(scene, id) != nil else { continue }
    for child in scene.children(id) where !changed.contains(child) {
      guard decorated(scene, child) != nil,
        (exact_snapshot_text_line_ink(scene.raw, child)?.pointee.lines ?? 0) & 80 == 0
      else { continue }
      changed.insert(child)
      pending.append(child)
    }
  }
}

#if !canImport(UIKit)
  // A text that only moved keeps its drawing, unless the line of a box around it changed too.
  func includeUnderlinedText(
    _ changed: inout Set<UInt32>, moved: inout Set<UInt32>, _ scene: Snapshot
  ) {
    var drawn = changed.subtracting(moved)
    includeUnderlinedText(&drawn, scene)
    moved.subtract(drawn)
    changed.formUnion(drawn)
  }
#endif

// A run can continue the line of its parent or start one over it. An out-of-flow
// box starts a new chain even when its parent also underlines.
@MainActor func readUnderlines(
  _ metrics: inout DecorationMetrics, _ host: SessionView, _ scene: Snapshot, _ id: UInt32
) {
  for mask: UInt32 in [1, 2] {
    guard var style = decorated(scene, id, mask) else { continue }
    let strike = mask == 2
    var at = id
    while true {
      let row = exact_snapshot_text_line_ink(scene.raw, at)?.pointee
      let flags = row?.lines ?? 0
      let start = flags >> (strike ? 5 : 3)
      let parent = start & 2 == 0 ? UInt32(exactly: scene.parent(at)) : nil
      let above = parent.flatMap { decorated(scene, $0, mask) }
      if start & 1 != 0 || above == nil {
        if at != id {
          #if canImport(UIKit)
            let font = host.platformFont(at)
          #else
            var fonts = MacUpdateFonts()
            let font = fonts.textFont(host, scene, at, style, snapshotTextStyleExtra(style))
          #endif
          let color: (UInt32, UInt32)?
          if let row, flags & mask != 0 {
            let named = platformLines(host, scene, at)
            let fallback =
              strike
              ? (row.through_light, row.through_dark) : (row.underline_light, row.underline_dark)
            color = named.count == 2 ? named[strike ? 1 : 0] ?? fallback : fallback
          } else {
            let letters: ExactSceneTextColour? = scene.row(at, .textcolour)
            color = platformPair(host, scene, at, true) ?? letters.map { ($0.light, $0.dark) }
          }
          let colour = color.map { TextLineInk.Pair(light: $0.0, dark: $0.1) }
          let thickness = max(1, CTFontGetUnderlineThickness(font))
          if strike {
            metrics.strikes.append(
              OuterLine(
                distance: -(CTFontGetXHeight(font) + thickness) / 2, thickness: thickness,
                colour: colour))
          } else {
            let distance =
              flags & 4 != 0 ? CGFloat(row!.underline_offset) : -CTFontGetUnderlinePosition(font)
            metrics.around.append(
              OuterLine(distance: distance, thickness: thickness, colour: colour))
          }
        }
      } else if at == id {
        if strike { metrics.inheritsStrike = true } else { metrics.inherited = true }
      }
      guard let parent, let above else { break }
      at = parent
      style = above
    }
  }
}

private func bands(
  _ metrics: DecorationMetrics, strike: Bool = false, colour: (UInt32, UInt32) -> LineColor?
) -> [Band] {
  var result = (strike ? metrics.strikes : metrics.around).reversed().map { line in
    #if canImport(UIKit)
      let label = UIColor.label
    #else
      let label = NSColor.labelColor
    #endif
    let ink = line.colour.flatMap { colour($0.light, $0.dark) } ?? label
    return Band(distance: line.distance, thickness: line.thickness, ink: ink)
  }
  if !strike && !metrics.inherited {
    result.append(Band(distance: metrics.distance, thickness: 0, ink: nil))
  }
  return result
}

func markOffset(
  _ metrics: DecorationMetrics, _ attrs: inout [NSAttributedString.Key: Any],
  colour: (UInt32, UInt32) -> Any
) {
  if !metrics.strikes.isEmpty, attrs[.strikethroughStyle] != nil {
    if metrics.inheritsStrike { attrs.removeValue(forKey: .strikethroughStyle) }
    attrs[strikeBands] = bands(metrics, strike: true) { colour($0, $1) as? LineColor }
  }
  guard metrics.positioned, attrs.removeValue(forKey: .underlineStyle) != nil else { return }
  attrs[underlineBands] = bands(metrics) { colour($0, $1) as? LineColor }
}

private final class StrikeEdge: CALayer {
  override func action(forKey event: String) -> CAAction? { nil }
}

@discardableResult
func resetGlyphStrikeEdges(_ layer: CALayer?) -> CALayer? {
  for case let edge as StrikeEdge in layer?.sublayers ?? [] { edge.removeFromSuperlayer() }
  return layer
}

private func strikeLines(
  _ lines: [Band], _ ctx: CGContext, _ left: CGFloat, _ width: CGFloat, _ baseline: CGFloat,
  _ layer: CALayer? = nil
) {
  for line in lines {
    guard let distance = line.distance, let ink = line.ink else { continue }
    let top = baseline - distance
    ctx.setFillColor(ink.cgColor)
    ctx.fill(CGRect(x: left, y: top - line.thickness, width: width, height: line.thickness))
    // A shaped run has no label to extend its bitmap above the first baseline.
    guard let layer, top > layer.bounds.height else { continue }
    let y = layer.bounds.height - top
    let edge = StrikeEdge()
    edge.frame = CGRect(x: left, y: y, width: width, height: min(-y, line.thickness))
    edge.backgroundColor = ink.cgColor
    layer.addSublayer(edge)
  }
}

func drawGlyphStrikes(
  _ ink: TextLineInk?, _ ctx: CGContext, _ left: CGFloat, _ width: CGFloat, _ baseline: CGFloat,
  _ dark: Bool, _ color: (UInt32) -> CGColor, _ layer: CALayer?
) -> Bool {
  guard let ink, !ink.metrics.strikes.isEmpty else { return false }
  let lines = bands(ink.metrics, strike: true) { LineColor(cgColor: color(dark ? $1 : $0)) }
  withGlyphAppearance(dark) { strikeLines(lines, ctx, left, width, baseline, layer) }
  return ink.metrics.inheritsStrike
}

// Shaped text already has its glyphs and advances. Use the same stripes as a label.
func drawGlyphUnderlines(
  _ ink: TextLineInk?, _ ctx: CGContext, _ font: CTFont, _ glyphs: [CGGlyph],
  _ positions: [CGPoint], _ part: Range<Int>, _ baseline: CGFloat, _ width: CGFloat,
  _ dark: Bool, _ foreground: CGColor, _ color: (UInt32) -> CGColor
) -> Bool {
  guard let ink, ink.metrics.positioned else { return false }
  let lines = bands(ink.metrics) { LineColor(cgColor: color(dark ? $1 : $0)) }
  let own = ink.colour(strike: false, dark: dark).map(color) ?? foreground
  let points = positions[part].map { CGPoint(x: $0.x, y: $0.y - baseline) }
  ctx.saveGState()
  defer { ctx.restoreGState() }
  ctx.translateBy(x: 0, y: baseline)
  withGlyphAppearance(dark) {
    glyphs.withUnsafeBufferPointer { buffer in
      for line in lines {
        ctx.setFillColor(line.ink?.cgColor ?? own)
        drawStripe(ctx, font, line, buffer.baseAddress! + part.lowerBound, points, width: width)
      }
    }
  }
  return true
}

private func withGlyphAppearance(_ dark: Bool, _ draw: () -> Void) {
  #if canImport(UIKit)
    draw()
  #else
    // A picture of a window is drawn in the appearance of the system. The label colour needs the text's.
    let current = NSAppearance.currentDrawing()
    let drawing =
      macAppearanceIsDark(current) == dark
      ? current : NSAppearance(named: dark ? .darkAqua : .aqua)!
    drawing.performAsCurrentDrawingAppearance(draw)
  #endif
}

extension Band {
  fileprivate func offset(_ font: CTFont) -> CGFloat {
    distance ?? -CTFontGetUnderlinePosition(font)
  }

  fileprivate func width(_ font: CTFont) -> CGFloat {
    thickness > 0 ? thickness : max(1, CTFontGetUnderlineThickness(font))
  }
}

// Work in Core Text coordinates, where the baseline is zero and y increases upwards.
@discardableResult
func drawUnderlines(_ line: CTLine, _ ctx: CGContext, strikes: Bool = false) -> Bool {
  var hasStrikes = false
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
    if strikes {
      guard attrs[NSAttributedString.Key.attachment] == nil,
        let lines = attrs[strikeBands] as? [Band], CTRunGetGlyphCount(run) > 0
      else { continue }
      // A combining mark can come first in visual order. Its offset belongs to the
      // glyph, while the strike starts at the run’s origin on the baseline.
      let first = CFRange(location: 0, length: 1)
      var point = CGPoint.zero
      var offset = CGPoint.zero
      CTRunGetPositions(run, first, &point)
      CTRunGetBaseAdvancesAndOrigins(run, first, nil, &offset)
      let width = CTRunGetTypographicBounds(run, CFRange(), nil, nil, nil)
      strikeLines(lines, ctx, point.x - offset.x, CGFloat(width), point.y - offset.y)
      continue
    }
    if attrs[strikeBands] != nil { hasStrikes = true }
    guard attrs[NSAttributedString.Key.attachment] == nil,
      let bands = attrs[underlineBands] as? [Band],
      let face = attrs[kCTFontAttributeName],
      let value = attrs[NSAttributedString.Key.underlineColor] ?? attrs[
        NSAttributedString.Key.foregroundColor] ?? attrs[kCTForegroundColorAttributeName]
    else { continue }
    let font = face as! CTFont
    let color = (value as? LineColor)?.cgColor ?? (value as! CGColor)
    let count = CTRunGetGlyphCount(run)
    guard count > 0 else { continue }
    var glyphs = [CGGlyph](repeating: 0, count: count)
    var positions = [CGPoint](repeating: .zero, count: count)
    CTRunGetGlyphs(run, CFRange(), &glyphs)
    CTRunGetPositions(run, CFRange(), &positions)
    for band in bands {
      ctx.setFillColor(band.ink?.cgColor ?? color)
      drawStripe(
        ctx, font, band, glyphs, positions,
        width: CGFloat(CTRunGetTypographicBounds(run, CFRange(), nil, nil, nil)))
    }
  }
  return hasStrikes
}

// The top of the stripe is measured down from the baseline. Glyph paths use a y-up axis.
private func drawStripe(
  _ ctx: CGContext, _ font: CTFont, _ band: Band, _ glyphs: UnsafePointer<CGGlyph>,
  _ positions: [CGPoint], width: CGFloat? = nil
) {
  guard let left = positions.lazy.map(\.x).min() else { return }
  let thickness = band.width(font)
  let right: CGFloat
  if let width {
    right = left + width
  } else {
    let last = positions.indices.max { positions[$0].x < positions[$1].x }!
    var glyph = glyphs[last]
    right =
      positions[last].x + CGFloat(CTFontGetAdvancesForGlyphs(font, .horizontal, &glyph, nil, 1))
  }
  let stripe = CGRect(
    x: left, y: -band.offset(font) - thickness, width: right - left, height: thickness)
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
      let bands = attributes[underlineBands] as? [Band],
      let ink = (attributes[.underlineColor] ?? attributes[.foregroundColor]) as? LineColor
    {
      let baseline = positions[0].y
      let points = UnsafeBufferPointer(start: positions, count: count).map {
        CGPoint(x: $0.x, y: baseline - $0.y)
      }
      ctx.saveGState()
      ctx.translateBy(x: 0, y: baseline)
      ctx.scaleBy(x: 1, y: -1)
      for band in bands {
        ctx.setFillColor((band.ink ?? ink).cgColor)
        drawStripe(ctx, font as CTFont, band, glyphs, points)
      }
      ctx.restoreGState()
    }
    super.showCGGlyphs(
      glyphs, positions: positions, count: count, font: font, textMatrix: textMatrix,
      attributes: attributes, in: ctx)
    if count > 0, attributes[.attachment] == nil, let lines = attributes[strikeBands] as? [Band] {
      let points = UnsafeBufferPointer(start: positions, count: count)
      let last = points.indices.max { points[$0].x < points[$1].x }!
      var glyph = glyphs[last]
      let right =
        points[last].x
        + CGFloat(CTFontGetAdvancesForGlyphs(font as CTFont, .horizontal, &glyph, nil, 1))
      let left = points.lazy.map(\.x).min()!
      ctx.saveGState()
      ctx.scaleBy(x: 1, y: -1)
      strikeLines(lines, ctx, left, right - left, -positions[0].y)
      ctx.restoreGState()
    }
  }
}

func hasOffset(_ source: NSAttributedString, strikes: Bool? = nil) -> Bool {
  var found = false
  source.enumerateAttributes(in: NSRange(location: 0, length: source.length)) {
    value, _, stop in
    if strikes != true && value[underlineBands] != nil
      || strikes != false && value[strikeBands] != nil
    {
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
        guard let font = attrs[.font] as? UIFont else { return }
        for key in [underlineBands, strikeBands] {
          guard let bands = attrs[key] as? [Band] else { continue }
          for band in bands {
            let top = base + band.offset(font)
            includeEdge(&result, bounds, top, top + band.width(font), margin: 1)
          }
        }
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
    let metrics = label.lineInk.metrics
    return label.decoration & 1 != 0 && metrics.positioned
      || label.decoration & 2 != 0 && !metrics.strikes.isEmpty
  }

  @MainActor func drawWithUnderlineEdges(
    _ view: SceneTextView, _ line: CTLine, _ baseline: CGFloat, _ ctx: CGContext,
    _ scale: CGFloat, _ space: CGColorSpace, _ paint: (CGContext) -> Void
  ) {
    let drawing = macViewAppearance(view)
    func draw(_ ctx: CGContext) {
      drawing.performAsCurrentDrawingAppearance { paint(ctx) }
    }
    draw(ctx)
    let clip = ctx.boundingBoxOfClipPath
    var strips = [CGRect]()
    for run in CTLineGetGlyphRuns(line) as! [CTRun] {
      let attrs = CTRunGetAttributes(run) as NSDictionary
      guard let face = attrs[kCTFontAttributeName] else { continue }
      let font = face as! CTFont
      for key in [underlineBands, strikeBands] {
        guard let bands = attrs[key] as? [Band] else { continue }
        for band in bands {
          let top = baseline - band.offset(font)
          includeEdge(&strips, clip, top - band.width(font), top)
        }
      }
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
func readerDecoration(
  _ text: NSAttributedString, _ box: CGRect, _ baseline: CGFloat, _ mode: NSLineBreakMode,
  _ ctx: CGContext, _ strikes: Bool
) {
  guard hasOffset(text, strikes: strikes), box.width > 0 else { return }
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
  drawUnderlines(line, ctx, strikes: strikes)
}

@MainActor func drawOffsetLines(
  _ layout: NSLayoutManager, _ glyphs: NSRange, _ origin: CGPoint, _ ctx: CGContext,
  _ strikes: Bool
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
    readerDecoration(text, used, baseline, container.lineBreakMode, ctx, strikes)
  }
}
