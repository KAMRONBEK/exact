import AppKit
import CoreText
import Foundation

// A plan with a link among the words links the concrete overload.
@inline(__always) private func glyphLink<T: NSView>(_: T, at _: NSPoint) -> NSView? { nil }

/// AppKit gestures, ink and accessibility for Tier-2 glyphs (LLP 1186.003 D4).
final class MacGlyphTextView: SceneBitmapView, MacTextRaster, MacBorderSurface, MacAccessibilityLeaf
{
  var edgeLayers: MacBorderLayers?
  private var boxPaint: SceneTextView.LabelPaint?

  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    edgeLayers?.layout(self)
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    edgeLayers?.layout(self)
  }

  override func layout() {
    super.layout()
    edgeLayers?.layout(self)
  }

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
  var paragraphId: UInt32 = 0
  private var wireString: String = "", ink: (UInt32, UInt32)?, inks: [ExglWire.Ink] = []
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
  /// `user-select` asks for the selection that every glyph text offers.
  var keepsPress = false

  /// Static text never enters the Tab key-view loop (`LLP 1252` D3.1).
  override var acceptsFirstResponder: Bool { false }

  override func hitTest(_ point: NSPoint) -> NSView? {
    guard !pointerEventsNone, !isHidden, let hit = super.hitTest(point), !sourceText.isEmpty
    else { return nil }
    if let link = glyphLink(self, at: convert(point, from: superview)) { return link }
    let isInsidePressableControl = sequence(first: self as NSView, next: \.superview).contains {
      guard let box = $0 as? SceneBoxView else { return false }
      return box.isPressable && !box.isDisabled
    }
    return isInsidePressableControl || !keepsPress && macMovesWindow(self) == true ? nil : hit
  }

  func resetForRecycle(keeping wire: String? = nil) {
    removeMacTextShadow(self)
    bindMacNumber(self, 0)
    setBoxPaint(nil)
    setGlyphBackgrounds(self, [])
    textMark = MacGlyphMark()
    clearSelection()
    if wire == nil { (host, ink, inks, cachedGlyphBounds) = (nil, nil, [], nil) }
    // The wire includes font, positions and run paint. The old row owns both highlights.
    if wire.map({ macSameUTF8($0, wireString) }) != true {
      (wireString, document, cachedGlyphBounds) = ("", .empty, nil)
      clearDisplay()
      if window != nil && !isHiddenOrHasHiddenAncestor { needsDisplay = true }
    }
    axHidden = false
    pointerEventsNone = false
    keepsPress = false
    if !axIdentifier.isEmpty { setAccessibilityIdentifier("") }
    if appearance != nil { appearance = nil }
  }

  func apply(
    wire: String, lightInk: UInt32, darkInk: UInt32, hasInk: Bool, host: SessionView,
    paint: ExactScenePaint? = nil, inks: [ExglWire.Ink] = []
  ) {
    setBoxPaint(paint)
    let nextInk = hasInk ? (lightInk, darkInk) : nil
    let sameGlyphs = macSameUTF8(wire, wireString)
    if sameGlyphs && ink?.0 == nextInk?.0 && ink?.1 == nextInk?.1 && self.inks == inks
      && self.host === host
    {
      return
    }
    if self.host !== host { cachedGlyphBounds = nil }
    (self.host, ink, self.inks) = (host, nextInk, inks)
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

  // Over the uniform renderer's drawing, only what covers its glyphs is drawn, with new ones.
  private var draws: Bool { !macosIsUniform || selectedRange != nil || textMark.range != nil }

  /// The `CTFont` of a face and the bits of a size in the lines.
  func font(_ face: UInt32, _ size: UInt32) -> UnsafeRawPointer? {
    drawnMacFont(host, face, size) ?? host?.session.flatMap { macTier2FontRef($0, face, size) }
  }

  private func glyphInk(_ drawing: NSAppearance) -> CGColor {
    guard let ink else { return macLabelInk(drawing) }
    return macSelectionColour(self, ink.0, ink.1)
      ?? packedCGColor(macAppearanceIsDark(drawing) ? ink.1 : ink.0)
  }

  override func clearDisplay() {
    resetGlyphStrikeEdges(layer)
    super.clearDisplay()
  }

  private func renderGlyphs(in ctx: CGContext, drawing: NSAppearance, strikeLayer: CALayer? = nil) {
    guard draws, !decodedLines.isEmpty, host?.session != nil else { return }
    let dark = macAppearanceIsDark(drawing)
    drawGlyphBackgrounds(self, ctx, dark)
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
    let inkCG = glyphInk(drawing)
    // Keep the same stroke weight in the backing bitmap and direct drawing.
    ctx.saveGState()
    defer { ctx.restoreGState() }
    ctx.setShouldSmoothFonts(false)
    if macosIsUniform {
      let covered = [selectedRange, textMark.range].compactMap { $0 }
      ctx.clip(to: covered.flatMap { document.selectionRects(for: $0) })
    }
    ExglWire.draw(
      decodedLines, in: ctx, origin: .zero, height: bounds.height,
      font: { font($0, $1) }, ink: inkCG, inks: inks, dark: dark,
      color: packedCGColor, strikeLayer: strikeLayer)
  }

  private func glyphEdge(_ session: UnsafeMutableRawPointer) -> CGFloat {
    let full = bounds.width
    // Highlights cover the character advance, which can extend past the last glyph's ink.
    guard selectedRange == nil, textMark.range == nil, !hasGlyphBackgrounds(self) else {
      return full
    }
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
        guard run.decorations == 0, let ref = font(run.faceIndex, run.sizeBits)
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
    guard draws else { return clearDisplay() }
    let drawing = macViewAppearance(self)
    if !macosIsUniform, let boxPaint {
      applySurfacePaint(boxPaint.row, dark: macAppearanceIsDark(drawing), clampRadius: true)
    }
    guard !decodedLines.isEmpty, let session = host?.session else { return clearDisplay() }
    if presentMacGlyphNumber(self, glyphInk(drawing)) { return clearDisplay() }
    paintBitmap(drawing) { scale, space in
      if allowDefer, deferMacScrollText(self) { return nil }
      return autoreleasepool {
        guard let ctx = textBitmap(glyphEdge(session), scale, space) else { return nil }
        ctx.translateBy(x: 0, y: CGFloat(ctx.height) / scale)
        ctx.scaleBy(x: 1, y: -1)
        renderGlyphs(
          in: ctx, drawing: drawing,
          strikeLayer: macosIsUniform ? nil : resetGlyphStrikeEdges(layer))
        return ctx.makeImage()
      }
    }
  }

  override func draw(_ dirtyRect: NSRect) {
    guard let ctx = NSGraphicsContext.current?.cgContext else { return }
    renderGlyphs(in: ctx, drawing: macViewAppearance(self))
  }

  override func isAccessibilityElement() -> Bool { !axHidden }
  private var headingLevel: Int? { macHeadingLevel(super.accessibilityValue()) }
  override func accessibilityRole() -> NSAccessibility.Role? {
    headingLevel == nil ? .staticText : headingRole(.staticText)
  }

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
    guard valueName == nil, let window, let bytes = glyphRange(range) else { return .zero }
    let rect = document.selectionRects(for: bytes).reduce(CGRect.null) { $0.union($1) }
    guard !rect.isEmpty else { return .zero }
    return window.convertToScreen(convert(rect, to: nil))
  }

  override func accessibilityRange(for point: NSPoint) -> NSRange {
    let missing = NSRange(location: NSNotFound, length: 0)
    guard valueName == nil, let window else { return missing }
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

  // A name replaces the value, so no range can count in it.
  private var valueName: String? { macName(super.accessibilityValue() as? String) }
  override func accessibilityValue() -> Any? { headingLevel ?? valueName ?? sourceText }
  override func accessibilityLabel() -> String? {
    headingLevel == nil ? macName(super.accessibilityLabel()) ?? sourceText : nil
  }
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

@inline(__always) private func presentMacGlyphNumber<T>(_: T, _: @autoclosure () -> CGColor)
  -> Bool
{ false }

// A text that the uniform renderer draws links the concrete overload.
@inline(__always) private func drawnMacFont<T>(_: T, _: UInt32, _: UInt32) -> UnsafeRawPointer? {
  nil
}

@inline(__always) func syncGlyphBackgrounds<T, S>(_: T, _: SessionView, _: S, _: UInt32) {}
@inline(__always) private func drawGlyphBackgrounds<T>(_: T, _: CGContext, _: Bool) {}
@inline(__always) private func hasGlyphBackgrounds<T>(_: T) -> Bool { false }
@inline(__always) private func setGlyphBackgrounds<T>(_: T, _: [ExglWire.Ink]) {}
