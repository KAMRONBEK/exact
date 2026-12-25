import AppKit
import CoreText
import Foundation

/// AppKit gestures, ink and accessibility for Tier-2 glyphs (LLP 1186.003 D4).
final class MacGlyphTextView: SceneBitmapView, MacTextRaster, MacBorderSurface, MacAccessibilityLeaf
{
  var edgeLayers: MacBorderLayers?
  private var boxPaint: SceneTextView.LabelPaint?

  // A box can change while the glyphs and their ink stay the same.
  private func setBoxPaint(_ paint: ExactScenePaint?) {
    guard !macPaintMatches(boxPaint?.row, paint) else { return }
    boxPaint = paint.map(SceneTextView.LabelPaint.init)
    if paint == nil {
      applySurfacePaint(nil, dark: false)
    } else {
      needsDisplay = true
    }
  }

  weak var host: SessionView?
  private var wireString: String = "", ink: (UInt32, UInt32)?
  private(set) var document = ExglWire.DecodedDocument.empty
  var decodedLines: [ExglWire.DecodedLine] { document.lines }
  var sourceText: String { document.sourceText }
  private(set) var selectedRange: Range<Int>? {
    didSet { if oldValue != selectedRange { invalidateDisplay() } }
  }
  private var selectionAnchor: Int?
  private var cachedGlyphBounds: (session: UnsafeMutableRawPointer, end: CGFloat, right: CGFloat)?
  var axHidden: Bool = false
  var pointerEventsNone = false

  /// Static text never enters the Tab key-view loop (`LLP 1252` D3.1).
  override var acceptsFirstResponder: Bool { false }

  override func hitTest(_ point: NSPoint) -> NSView? {
    guard !pointerEventsNone, !isHidden, let hit = super.hitTest(point), !sourceText.isEmpty
    else { return nil }
    let isInsidePressableControl = sequence(first: self as NSView, next: \.superview).contains {
      guard let box = $0 as? SceneBoxView else { return false }
      return box.isPressable && !box.isDisabled
    }
    return isInsidePressableControl ? nil : hit
  }

  func resetForRecycle(keeping wire: String? = nil) {
    setBoxPaint(nil)
    (selectedRange, selectionAnchor) = (nil, nil)
    if wire == nil { (host, ink, cachedGlyphBounds) = (nil, nil, nil) }
    // The wire includes font, positions and run paint. Only the selection belongs to the old row.
    if wire.map({ macSameUTF8($0, wireString) }) != true {
      (wireString, document, cachedGlyphBounds) = ("", .empty, nil)
      clearDisplay()
      if window != nil && !isHiddenOrHasHiddenAncestor { needsDisplay = true }
    }
    axHidden = false
    pointerEventsNone = false
    if !axIdentifier.isEmpty { setAccessibilityIdentifier("") }
    if appearance != nil { appearance = nil }
  }

  func apply(
    wire: String, lightInk: UInt32, darkInk: UInt32, hasInk: Bool, host: SessionView,
    paint: ExactScenePaint? = nil
  ) {
    setBoxPaint(paint)
    let nextInk = hasInk ? (lightInk, darkInk) : nil
    let sameGlyphs = macSameUTF8(wire, wireString)
    if sameGlyphs && ink?.0 == nextInk?.0 && ink?.1 == nextInk?.1 && self.host === host { return }
    if self.host !== host { cachedGlyphBounds = nil }
    (self.host, ink) = (host, nextInk)
    if !sameGlyphs {
      let old = sourceText
      (wireString, document, cachedGlyphBounds) = (wire, ExglWire.decodeWire(wire) ?? .empty, nil)
      if selectedRange != nil || selectionAnchor != nil, !macSameUTF8(old, sourceText) {
        (selectedRange, selectionAnchor) = (nil, nil)
      }
    }
    invalidateDisplay()
  }

  override func mouseDown(with event: NSEvent) {
    if event.modifierFlags.contains(.control) {
      selectionAnchor = nil
      return super.rightMouseDown(with: event)
    }
    guard let offset = document.hitTestCharacter(at: convert(event.locationInWindow, from: nil))
    else {
      selectedRange = nil
      return
    }
    window?.makeFirstResponder(self)
    if event.clickCount >= 2 {
      (selectedRange, selectionAnchor) = (0..<sourceText.utf8.count, nil)
      return
    }
    (selectionAnchor, selectedRange) = (offset, nil)
  }

  override func mouseDragged(with event: NSEvent) {
    guard let anchor = selectionAnchor,
      let cur = document.hitTestCharacter(at: convert(event.locationInWindow, from: nil))
    else { return }
    selectedRange = anchor == cur ? nil : min(anchor, cur)..<max(anchor, cur)
  }

  @objc func copy(_ sender: Any?) {
    guard let text = document.text(in: selectedRange), !text.isEmpty else { return }
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
  }

  override func selectAll(_ sender: Any?) {
    if !sourceText.isEmpty { selectedRange = 0..<sourceText.utf8.count }
  }

  private func renderGlyphs(in ctx: CGContext, drawing: NSAppearance) {
    guard !decodedLines.isEmpty, let session = host?.session else { return }
    if let sel = selectedRange {
      ctx.saveGState()
      drawing.performAsCurrentDrawingAppearance {
        ctx.setFillColor(NSColor.selectedTextBackgroundColor.cgColor)
      }
      for rect in document.selectionRects(for: sel) { ctx.fill(rect) }
      ctx.restoreGState()
    }
    let dark = macAppearanceIsDark(drawing)
    let inkCG = ink.map { packedCGColor(dark ? $0.1 : $0.0) } ?? macLabelInk(drawing)
    // Keep the same stroke weight in the backing bitmap and direct drawing.
    ctx.saveGState()
    defer { ctx.restoreGState() }
    ctx.setShouldSmoothFonts(false)
    ExglWire.draw(
      decodedLines, in: ctx, origin: .zero, height: bounds.height,
      font: { macTier2FontRef(session, $0, $1) },
      ink: { $0 == 0 ? inkCG : packedCGColor($0) })
  }

  private func glyphEdge(_ session: UnsafeMutableRawPointer) -> CGFloat {
    let full = bounds.width
    guard selectedRange == nil else { return full }
    if let cached = cachedGlyphBounds, cached.session == session {
      return cached.end >= full ? full : cached.right
    }
    var maxLineEnd: CGFloat = 0
    for line in decodedLines {
      maxLineEnd = max(maxLineEnd, line.originX + line.used)
      if maxLineEnd >= full { return full }
    }
    var right: CGFloat = 0
    for line in decodedLines {
      for run in line.runs where !run.glyphs.isEmpty {
        guard run.decorations == 0, let ref = macTier2FontRef(session, run.faceIndex, run.sizeBits)
        else { return full }
        // A glyph can overhang its advance. Bound the ink at the rightmost origin in each run.
        let face = Unmanaged<CTFont>.fromOpaque(ref).takeUnretainedValue()
        let ink = CTFontGetBoundingRectsForGlyphs(
          face, .horizontal, run.glyphs, nil, run.glyphs.count)
        var origin: CGFloat = 0
        for pt in run.positions where pt.x > origin { origin = pt.x }
        right = max(right, origin + ink.maxX)
      }
    }
    cachedGlyphBounds = (session, maxLineEnd, right)
    return right
  }

  override func updateLayer() { updateLayer(allowDefer: true) }

  func updateLayer(allowDefer: Bool) {
    let drawing = macViewAppearance(self)
    if let boxPaint {
      applySurfacePaint(boxPaint.row, dark: macAppearanceIsDark(drawing), clampRadius: true)
    }
    guard !decodedLines.isEmpty, let session = host?.session else { return clearDisplay() }
    paintBitmap(drawing) { scale, space in
      if allowDefer, deferMacScrollText(self) { return nil }
      return autoreleasepool {
        guard let ctx = textBitmap(glyphEdge(session), scale, space) else { return nil }
        ctx.translateBy(x: 0, y: CGFloat(ctx.height) / scale)
        ctx.scaleBy(x: 1, y: -1)
        renderGlyphs(in: ctx, drawing: drawing)
        return ctx.makeImage()
      }
    }
  }

  override func draw(_ dirtyRect: NSRect) {
    guard let ctx = NSGraphicsContext.current?.cgContext else { return }
    renderGlyphs(in: ctx, drawing: macViewAppearance(self))
  }

  override func isAccessibilityElement() -> Bool { !axHidden }
  override func accessibilityRole() -> NSAccessibility.Role? { .staticText }

  // AppKit uses UTF-16 offsets and screen coordinates. The wire indexes UTF-8 bytes.
  override func accessibilityFrame(for range: NSRange) -> NSRect {
    guard let window, range.location >= 0, range.length > 0,
      range.location <= sourceText.utf16.count,
      range.length <= sourceText.utf16.count - range.location,
      let span = Range(range, in: sourceText)
    else { return .zero }
    let bytes = sourceText.utf8
    let lower = bytes.distance(from: bytes.startIndex, to: span.lowerBound)
    let upper = bytes.distance(from: bytes.startIndex, to: span.upperBound)
    let rect = document.selectionRects(for: lower..<upper).reduce(CGRect.null) { $0.union($1) }
    guard !rect.isEmpty else { return .zero }
    return window.convertToScreen(convert(rect, to: nil))
  }

  override func accessibilityRange(for point: NSPoint) -> NSRange {
    let missing = NSRange(location: NSNotFound, length: 0)
    guard let window else { return missing }
    let local = convert(window.convertPoint(fromScreen: point), from: nil)
    guard
      let line = decodedLines.first(where: {
        local.y >= $0.originY && local.y < $0.originY + $0.height
      })
    else { return missing }
    var hit: GlyphSpan?
    line.visitSpans { span in
      if local.x >= span.left && local.x < span.right { hit = span }
    }
    let bytes = sourceText.utf8
    guard let hit, hit.start >= 0, hit.end > hit.start, hit.end <= bytes.count else {
      return missing
    }
    // A cluster can end inside a Swift character.
    func offset(_ byte: Int) -> Int {
      bytes.index(bytes.startIndex, offsetBy: byte).utf16Offset(in: sourceText)
    }
    let start = offset(hit.start)
    return NSRange(location: start, length: offset(hit.end) - start)
  }

  override func accessibilityValue() -> Any? { sourceText }
  override func accessibilityLabel() -> String? { sourceText }
}

extension MacGlyphTextView: MacReadingText {
  func readingLine(at point: CGPoint) -> (() -> CGFloat?) {
    guard point.y > 0, let offset = document.hitTestCharacter(at: point), !sourceText.isEmpty
    else { return { 0 } }
    // The far half of a cluster reports its end, which can start the next line.
    let index =
      [offset, offset - 1].first { index in
        document.selectionRects(for: index..<(index + 1)).contains {
          $0.minY <= point.y && point.y <= $0.maxY
        }
      } ?? min(offset, sourceText.utf8.count - 1)
    return { self.document.selectionRects(for: index..<(index + 1)).first?.minY }
  }
}
