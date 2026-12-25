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
  var textMark = MacGlyphMark() {
    didSet { if oldValue.range != textMark.range { invalidateDisplay() } }
  }
  private enum Unit { case character, word, paragraph }
  private var anchor: (range: Range<Int>, unit: Unit)?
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
    textMark = MacGlyphMark()
    clearSelection()
    if wire == nil { (host, ink, cachedGlyphBounds) = (nil, nil, nil) }
    // The wire includes font, positions and run paint. The old row owns both highlights.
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
      // An append keeps the selection. A mark ends with the text it was made for.
      if textMark.range != nil, !macSameUTF8(old, sourceText) { textMark = MacGlyphMark() }
      if anchor != nil || selectedRange != nil {
        let bytes = sourceText.utf8
        let end = max(anchor?.range.upperBound ?? 0, selectedRange?.upperBound ?? 0)
        // A combining mark can extend the last character even if the old bytes are intact.
        if !bytes.starts(with: old.utf8) || end > bytes.count
          || String.Index(bytes.index(bytes.startIndex, offsetBy: end), within: sourceText) == nil
        {
          clearSelection()
        }
      }
    }
    invalidateDisplay()
  }

  func clearSelection() {
    anchor = nil
    selectedRange = nil
  }

  private func takeAnchor() {
    guard let host, host.editorData.glyphAnchor !== self else { return }
    host.editorData.glyphAnchor?.clearSelection()
    host.editorData.glyphAnchor = self
  }

  private func unitRange(at point: CGPoint, _ unit: Unit) -> Range<Int>? {
    guard let offset = document.hitTestCharacter(at: point, cluster: unit != .character) else {
      return nil
    }
    if unit == .character { return offset..<offset }
    let text = sourceText
    let bytes = text.utf8
    guard offset >= 0, offset < bytes.count else { return nil }
    let index = bytes.index(bytes.startIndex, offsetBy: offset)
    let character = text.rangeOfComposedCharacterSequence(at: index)
    let range: Range<String.Index>
    if unit == .paragraph {
      var start = text.startIndex
      var end = text.endIndex
      var contents = text.endIndex
      text.getParagraphStart(&start, end: &end, contentsEnd: &contents, for: character)
      range = start..<(start == contents ? end : contents)
    } else {
      // The word that a native paragraph selects.
      let word = NSAttributedString(string: text).doubleClick(at: index.utf16Offset(in: text))
      range = Range(word, in: text) ?? character
    }
    return bytes.distance(
      from: bytes.startIndex, to: range.lowerBound)..<bytes.distance(
        from: bytes.startIndex, to: range.upperBound)
  }

  private func extend(to range: Range<Int>) {
    guard let base = anchor?.range else { return }
    let start = min(base.lowerBound, range.lowerBound)
    let end = max(base.upperBound, range.upperBound)
    selectedRange = start == end ? nil : start..<end
  }

  override func mouseDown(with event: NSEvent) {
    if event.modifierFlags.contains(.control) {
      anchor = nil
      return super.rightMouseDown(with: event)
    }
    let unit: Unit = event.clickCount >= 3 ? .paragraph : event.clickCount == 2 ? .word : .character
    guard let range = unitRange(at: convert(event.locationInWindow, from: nil), unit) else {
      return clearSelection()
    }
    window?.makeFirstResponder(self)
    takeAnchor()
    if unit == .character, event.modifierFlags.contains(.shift), let base = anchor?.range {
      // A click before the selected word keeps that word.
      let start = min(selectedRange?.lowerBound ?? base.lowerBound, range.lowerBound)
      let fixed = start < base.lowerBound ? base.upperBound : base.lowerBound
      anchor = (fixed..<fixed, .character)
    } else {
      anchor = (range, unit)
    }
    extend(to: range)
  }

  override func mouseDragged(with event: NSEvent) {
    guard let unit = anchor?.unit else { return }
    var point = convert(event.locationInWindow, from: nil)
    if !visibleRect.contains(point), autoscroll(with: event) {
      point = convert(event.locationInWindow, from: nil)
    }
    if let range = unitRange(at: point, unit) { extend(to: range) }
  }

  @objc func copy(_ sender: Any?) {
    guard let text = document.text(in: selectedRange), !text.isEmpty else { return }
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
  }

  override func selectAll(_ sender: Any?) {
    guard !sourceText.isEmpty else { return }
    takeAnchor()
    anchor = (0..<0, .character)
    selectedRange = 0..<sourceText.utf8.count
  }

  // Preserve the system tint over white while letting a coloured surface show through.
  // A strong custom tint turns paler, because the surface must stay visible.
  private func selectionColor(dark: Bool) -> CGColor {
    let system = NSColor.selectedTextBackgroundColor
    guard !dark, let rgb = system.usingColorSpace(.sRGB) else {
      return system.withAlphaComponent(0.8).cgColor
    }
    let lowest = min(rgb.redComponent, rgb.greenComponent, rgb.blueComponent)
    // Round up to the first four-bit alpha that can reproduce the darkest channel.
    let alpha = min(0.8, max(0.6, ceil((1 - lowest) * 15) / 15))
    func channel(_ value: CGFloat) -> CGFloat { max(0, (value + alpha - 1) / alpha) }
    return CGColor(
      srgbRed: channel(rgb.redComponent), green: channel(rgb.greenComponent),
      blue: channel(rgb.blueComponent), alpha: alpha)
  }

  private func renderGlyphs(in ctx: CGContext, drawing: NSAppearance) {
    guard !decodedLines.isEmpty, let session = host?.session else { return }
    let dark = macAppearanceIsDark(drawing)
    if selectedRange != nil || textMark.range != nil {
      ctx.saveGState()
      drawing.performAsCurrentDrawingAppearance {
        ctx.setFillColor(selectionColor(dark: dark))
      }
      // Fill the union once so an overlap keeps the same opacity.
      if let sel = selectedRange, let mark = textMark.range, sel.overlaps(mark) {
        let both = min(sel.lowerBound, mark.lowerBound)..<max(sel.upperBound, mark.upperBound)
        ctx.addRects(document.selectionRects(for: both))
      } else {
        if let sel = selectedRange { ctx.addRects(document.selectionRects(for: sel)) }
        if let mark = textMark.range { ctx.addRects(document.selectionRects(for: mark)) }
      }
      ctx.fillPath()
      ctx.restoreGState()
    }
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
    guard selectedRange == nil, textMark.range == nil else { return full }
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
  func glyphRange(_ range: NSRange) -> Range<Int>? {
    let count = sourceText.utf16.count
    guard range.location >= 0, range.length > 0,
      range.location <= count, range.length <= count - range.location,
      let span = Range(range, in: sourceText)
    else { return nil }
    let bytes = sourceText.utf8
    let lower = bytes.distance(from: bytes.startIndex, to: span.lowerBound)
    let upper = bytes.distance(from: bytes.startIndex, to: span.upperBound)
    return lower..<upper
  }

  override func accessibilityFrame(for range: NSRange) -> NSRect {
    guard let window, let bytes = glyphRange(range) else { return .zero }
    let rect = document.selectionRects(for: bytes).reduce(CGRect.null) { $0.union($1) }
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
