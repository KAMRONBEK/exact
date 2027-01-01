import CoreText
import UIKit

// Size a line in CSS pixels. Round the two font metrics separately,
// then put the smaller half of the leading above the baseline. The line itself
// keeps its fractional height, including when the leading is negative.
func typographyBaseline(_ font: UIFont, _ height: CGFloat?) -> CGFloat {
  guard let height else { return font.ascender }
  return floor((height + font.ascender.rounded() + font.descender.rounded()) / 2)
}

// The system fonts have no line gap. Apps with other fonts link the concrete overloads.
@inline(__always) private func isSectionLabel<T>(_: T) -> Bool { false }
@inline(__always) func normalLineHeight(_: @autoclosure () -> some UIFont) -> CGFloat? { nil }
@inline(__always) func normalLineHeight(_: some UIFont, _: String?) -> CGFloat? { nil }
@inline(__always) func normalLineHeight(
  _: some NSAttributedString, _: @autoclosure () -> UIFont
) -> CGFloat? { nil }
@inline(__always) func strutted<T: NSAttributedString>(
  _ text: T, _: @autoclosure () -> UIFont, _: UInt32
) -> T { text }
@inline(__always) func normalLines(
  _: some UILabel, _: UILabel, _: CGFloat
) -> (size: CGSize, baseline: CGFloat, draw: (CGPoint) -> Void)? { nil }
@inline(__always) func placesNormalLines(
  _: some UITextView, _: UIFont, _: [NSAttributedString.Key: Any]
) -> Bool { false }

@inline(__always) func editorFallback<T>(_: T, _: @autoclosure () -> Bool) {}

// An app that puts room between its lines links the concrete overloads.
@inline(__always) func lineRoom<T>(_: T) -> CGFloat { 0 }
@inline(__always) func fixedLine<T>(_ height: T) -> T { height }
@inline(__always) func spaceLines<T: NSAttributedString>(_ text: T, _: CGFloat) -> T { text }

/// The height of the whole lines in `total`, with `gap` between them.
func wholeLines(_ total: CGFloat, _ line: CGFloat, _ gap: CGFloat) -> CGFloat {
  max(1, ((total + gap) / (line + gap)).rounded()) * (line + gap) - gap
}

@inline(__always) func fontLine<T>(_ height: T, _: @autoclosure () -> CTFont)
  -> (pitch: CGFloat, first: CGFloat, height: CGFloat)?
{ nil }

func lineAttributes(
  _ font: UIFont, _ height: CGFloat?, _ alignment: NSTextAlignment,
  _ mode: NSLineBreakMode = .byWordWrapping, _ spacing: CGFloat = 0,
  _ direction: NSWritingDirection = .natural, hyphenate: Bool = false, tightening: Bool = false,
  section: Bool = false
) -> [NSAttributedString.Key: Any] {
  let (p, tab) = (NSMutableParagraphStyle(), (" " as NSString).size(withAttributes: [.font: font]))
  (p.alignment, p.lineBreakMode, p.baseWritingDirection, p.tabStops, p.defaultTabInterval) = (
    alignment, mode, direction, [], 8 * tab.width
  )
  var attributes: [NSAttributedString.Key: Any] = [
    .font: font, .paragraphStyle: p, .baselineOffset: 0,
  ]
  p.allowsDefaultTighteningForTruncation = tightening
  p.lineSpacing = lineRoom(height)
  let leading = fontLine(height, font)
  if let height = leading?.pitch ?? fixedLine(height) {
    let line = min(height, leading?.height ?? height)
    if let leading { p.lineSpacing = leading.pitch - line }
    (p.minimumLineHeight, p.maximumLineHeight) = (line, line)
    // UIKit places the baseline one unrounded descent above the line bottom.
    attributes[.baselineOffset] =
      line + font.descender - (leading?.first ?? typographyBaseline(font, height))
  }
  p.lineBreakStrategy = section ? .standard : []
  if hyphenate { p.hyphenationFactor = 1 }
  // A zero kern disables the font's own kerning; normal leaves that attribute absent.
  if spacing != 0 { attributes[.kern] = spacing }
  return attributes
}

/// The attributes of an editor's lines. They have one height, so room alone keeps the font's own.
func editorLineAttributes(
  _ font: UIFont, _ height: CGFloat?, _ alignment: NSTextAlignment, _ spacing: CGFloat
) -> [NSAttributedString.Key: Any] {
  guard lineRoom(height) > 0, fixedLine(height) == nil, let line = normalLineHeight(font)
  else { return lineAttributes(font, height, alignment, .byWordWrapping, spacing) }
  let attributes = lineAttributes(font, line, alignment, .byWordWrapping, spacing)
  (attributes[.paragraphStyle] as? NSMutableParagraphStyle)?.lineSpacing = lineRoom(height)
  return attributes
}

@MainActor
func applyEditorLineMetrics(
  _ editor: UITextView, _ font: UIFont, _ height: CGFloat?, _ spacing: CGFloat
) {
  let attributes = editorLineAttributes(font, height, editor.textAlignment, spacing)
  let range = NSRange(location: 0, length: editor.textStorage.length)
  if let paragraph = attributes[.paragraphStyle] {
    editor.textStorage.addAttribute(.paragraphStyle, value: paragraph, range: range)
    editor.typingAttributes[.paragraphStyle] = paragraph
  }
  if let kern = attributes[.kern] {
    editor.textStorage.addAttribute(.kern, value: kern, range: range)
  } else {
    editor.textStorage.removeAttribute(.kern, range: range)
  }
  editor.typingAttributes[.kern] = attributes[.kern]
  if placesNormalLines(editor, font, attributes) { return }
  // A baseline offset shortens TextKit's editor line fragment even with a fixed paragraph height.
  editor.textStorage.removeAttribute(.baselineOffset, range: range)
  editor.typingAttributes.removeValue(forKey: .baselineOffset)
}

func prewrapJoins(_ previous: UInt16, _ unit: UInt16) -> Bool {
  (0x21...0x7E).contains(unit) && (previous == 0x2F || (previous == 0x3A && unit == 0x2B))
}

// Keep soft break hints in the layout copy. The published string still owns
// accessibility, inline attributes, selection and copy offsets.
func prewrappedLayout(
  _ text: NSAttributedString, insertedAt: (Int) -> Void = { _ in }
) -> NSAttributedString {
  var result: NSMutableAttributedString?
  var start = 0
  var previous: UInt16 = 0
  var before: UInt16 = 0
  for (offset, unit) in text.string.utf16.enumerated() {
    defer { (before, previous) = (previous, unit) }
    let hint: String
    if prewrapJoins(previous, unit) {
      // Keep ASCII path segments and option pairs such as :+ together.
      hint = "\u{2060}"
    } else if previous == 0x2D {
      // Permit a break in release-123, but leave a negative number whole.
      func letter(_ value: UInt16) -> Bool { (0x61...0x7A).contains(value | 0x20) }
      func digit(_ value: UInt16) -> Bool { (0x30...0x39).contains(value) }
      guard letter(unit) || (digit(unit) && (letter(before) || digit(before))) else { continue }
      hint = "\u{200B}"
    } else {
      continue
    }
    if result == nil { result = NSMutableAttributedString() }
    result?.append(text.attributedSubstring(from: NSRange(start..<offset)))
    let attributes = text.attributes(at: offset - 1, effectiveRange: nil)
    result?.append(NSAttributedString(string: hint, attributes: attributes))
    insertedAt(offset)
    start = offset
  }
  guard let result else { return text }
  result.append(text.attributedSubstring(from: NSRange(start..<text.length)))
  return result
}

func needsPrewrapHints(_ text: String, includeHyphens: Bool = true) -> Bool {
  text.utf8.contains { $0 == 0x2F || $0 == 0x3A || (includeHyphens && $0 == 0x2D) }
}

extension SessionView {
  func textInsets(_ id: UInt32) -> UIEdgeInsets {
    #if NATIVE_HINTS
      if let row: ExactSceneFieldInsets = snapshot?.row(id, .fieldinsets) {
        return UIEdgeInsets(
          top: CGFloat(row.top), left: CGFloat(row.left),
          bottom: CGFloat(row.bottom), right: CGFloat(row.right))
      }
    #endif
    return .zero
  }
}

@MainActor private func firstParagraph(_ label: UILabel) -> NSParagraphStyle? {
  guard let text = label.attributedText, text.length > 0 else { return nil }
  return text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
}

@MainActor private func alignTail(_ label: UILabel, _ content: inout CGRect) {
  // UIKit centres the shortened string. Keep the original line’s leading edge.
  if content.width > 0, label.numberOfLines == 1, label.lineBreakMode == .byTruncatingTail,
    label.textAlignment == .center, label.intrinsicContentSize.width > content.width
  {
    let shown = label.textRect(forBounds: content, limitedToNumberOfLines: 1)
    let direction = firstParagraph(label)?.baseWritingDirection ?? .natural
    let rtl =
      direction == .rightToLeft
      || (direction == .natural && label.effectiveUserInterfaceLayoutDirection == .rightToLeft)
    content.origin.x += rtl ? content.maxX - shown.maxX : content.minX - shown.minX
  }
}

// UIKit centers a label's text in extra block height. Keep the original
// hit area but draw from the top of the content box, like a CSS paragraph.
// A fitted single line does not need another text layout.
@MainActor private func fitParagraph(
  _ label: UILabel, _ content: inout CGRect
) -> CGFloat? {
  let scale = label.traitCollection.displayScale
  guard scale > 0, content.width > 0 else { return nil }
  let paragraph = firstParagraph(label)
  let line = paragraph?.maximumLineHeight ?? 0
  let gap = paragraph.map { lineRoom($0) } ?? 0
  let tolerance = 1 / scale + 1.0 / 64
  if content.height > (line > 0 ? line : label.font.lineHeight) + tolerance {
    let fit = label.textRect(forBounds: content, limitedToNumberOfLines: label.numberOfLines).height
    if fit > 0, content.height - fit > tolerance {
      let height = line > 0 ? wholeLines(fit, line, gap) : fit
      content.size.height = min(content.height, ceil(height * scale) / scale)
    }
  }
  // UIKit rounds the last line's descent on the display grid, then rounds
  // each baseline up. Undo the first rounding and move the second threshold
  // from the next pixel to the nearest one. Keep ties on the next pixel by
  // stopping half a layout unit short of the halfway point.
  guard line > 0, paragraph?.minimumLineHeight == line else { return nil }
  let height = ((content.height + gap) / (line + gap)).rounded() * (line + gap) - gap
  guard height > 0, abs(content.height - height) <= tolerance else { return nil }
  let bottom = (height + label.font.descender) * scale
  return (bottom - bottom.rounded() - (0.5 - 1.0 / 128)) / scale
}

// A plan with a background on a run links `InlinePill.swift`, whose function takes precedence.
@MainActor @inline(__always) private func drawInlinePills<T: PlainTypographyLabel>(
  _: T, _: CGFloat
) {}

@MainActor @inline(__always) private func setColumns<T>(_: T, _: UInt32, _: CGFloat?) {}
@MainActor @inline(__always) private func drawColumns<T>(_: T) -> Bool { false }

@inline(__always) func labelHighlights<T>(_: T, _: UInt32)
  -> ((NSAttributedString) -> NSAttributedString)?
{ nil }

@inline(__always) private func drawOffsetLabel<T>(_: T, _: CGRect) -> Bool { false }
@inline(__always) private func strokeLabel<T>(_: T, _: UILabel) -> UILabel? { nil }
@inline(__always) private func hasTextStroke<T>(_: T, _: UInt32) -> Bool { false }

class PlainTypographyLabel: UILabel {
  fileprivate var applied: ((ObjectIdentifier, TypographyAttrKey, UInt32), String)?
  var textContentBounds: CGRect { bounds }
  func selectionBounds(for display: UILabel) -> CGRect {
    var content = textContentBounds
    alignTail(display, &content)
    _ = fitParagraph(display, &content)
    return content
  }
  override func drawText(in rect: CGRect) {
    drawParagraph(nil, in: rect)
  }
  fileprivate func drawParagraph(_ projected: UILabel?, in rect: CGRect) {
    var rect = rect
    if drawColumns(self) { return }
    let shown = projected ?? self
    alignTail(shown, &rect)
    if let lines = normalLines(self, shown, rect.width) {
      drawInlinePills(self, 0)
      if let stroke = strokeLabel(shown, self) {
        normalLines(self, stroke, rect.width)?.draw(rect.origin)
      }
      if drawOffsetLabel(self, rect) { return }
      return lines.draw(rect.origin)
    }
    let offset = fitParagraph(shown, &rect)
    drawInlinePills(self, offset ?? 0)
    let context = offset == nil ? nil : UIGraphicsGetCurrentContext()
    if let offset, let context {
      context.saveGState()
      context.translateBy(x: 0, y: offset)
    }
    defer { context?.restoreGState() }
    strokeLabel(shown, self)?.drawText(in: rect)
    if drawOffsetLabel(self, rect) { return }
    if let projected {
      projected.drawText(in: rect)
    } else {
      super.drawText(in: rect)
    }
  }
}
class TypographyLabel: PlainTypographyLabel {
  fileprivate var hadTracking = false, suppressedDraw = false, skipKernScan = false
  var wrapHints = false {
    didSet { if wrapHints != oldValue { setNeedsDisplay() } }
  }
  func layoutText(_ source: NSAttributedString, insertedAt: (Int) -> Void) -> NSAttributedString {
    wrapHints ? prewrappedLayout(source, insertedAt: insertedAt) : source
  }
  override var textContentBounds: CGRect { bounds.inset(by: contentInsets) }
  var projectsText: Bool { hadTracking || wrapHints }
  fileprivate var contentInsets = UIEdgeInsets.zero {
    didSet {
      if oldValue != contentInsets { setNeedsDisplay() }
    }
  }
  private var inSelfDrawingControl = false
  override var attributedText: NSAttributedString? {
    willSet {
      guard !hadTracking && !skipKernScan, let t = newValue, t.length > 0 else { return }
      t.enumerateAttribute(.kern, in: NSRange(location: 0, length: t.length)) { v, _, stop in
        if v != nil { (hadTracking, stop.pointee) = (true, true) }
      }
    }
  }
  // UIKit retains private tracking after removing its public attribute. A projection
  // of the whole current string has no history and keeps the mounted view's identity.
  private func projection(_ label: UILabel, paint: Bool = false) -> UILabel {
    if paint { label.textColor = textColor.resolvedColor(with: traitCollection) }
    let content = wrapHints ? attributedText.map { prewrappedLayout($0) } : attributedText
    (label.attributedText, label.numberOfLines) = (content, numberOfLines)
    copyTightening(self, label)
    return label
  }
  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    #if BUTTON || FIELD || SELECT_CONTROL
      var at = superview
      while let view = at, !drawsItsOwnText(view) {
        at = view.superview
      }
      inSelfDrawingControl = at != nil
    #endif
    if suppressedDraw && !inSelfDrawingControl {
      suppressedDraw = false
      setNeedsDisplay()
    }
  }
  override func drawText(in rect: CGRect) {
    if inSelfDrawingControl {
      suppressedDraw = true
      return
    }
    let content = projectsText ? textContentBounds : rect.inset(by: contentInsets)
    guard !content.isEmpty else { return }
    drawParagraph(projectsText ? projection(UILabel(frame: bounds), paint: true) : nil, in: content)
  }
  var lineHeight: CGFloat? {
    guard let h = firstParagraph(self)?.maximumLineHeight, h > 0 else { return nil }
    return h
  }
  override func sizeThatFits(_ size: CGSize) -> CGSize {
    sizeThatFits(size, projection: UILabel(frame: bounds))
  }
  func sizeThatFits(_ size: CGSize, projection label: UILabel) -> CGSize {
    let shown = projection(label)
    if let lines = normalLines(self, shown, size.width) { return lines.size }
    let s = shown.sizeThatFits(size)
    guard let h = lineHeight, s.height > 0 else { return s }
    let gap = firstParagraph(self).map { lineRoom($0) } ?? 0
    return CGSize(width: s.width, height: wholeLines(s.height, h, gap))
  }
}
private struct TypographyFontKey: Hashable {
  let base: UIFont
  let weight, slant, numeric: UInt32
}
private struct TypographyAttrKey: Hashable {
  let font: UIFont
  var height: UInt64
  let spacing, packed: UInt64
}
private final class TypographyCache {
  var fonts: [TypographyFontKey: UIFont] = [:],
    attrs: [TypographyAttrKey: [NSAttributedString.Key: Any]] = [:]
}
extension SessionView {
  private var typoCache: TypographyCache {
    if let held = typographyCache as? TypographyCache { return held }
    let created = TypographyCache()
    typographyCache = created
    return created
  }
  func cachedTypographyFont(_ base: UIFont, _ weight: UInt32, _ slant: UInt32, _ numeric: UInt32)
    -> UIFont
  {
    let numeric = numeric & 7
    guard weight != 0 || slant != 0 || numeric != 0 else { return base }
    let (cache, key) = (
      typoCache, TypographyFontKey(base: base, weight: weight, slant: slant, numeric: numeric)
    )
    if let held = cache.fonts[key] { return held }
    let resolved = typographyFont(
      weight == 0 ? base : .systemFont(ofSize: base.pointSize, weight: textWeight(weight)), slant,
      numeric)
    if cache.fonts.count == 64 { cache.fonts.removeAll(keepingCapacity: true) }
    cache.fonts[key] = resolved
    return resolved
  }
  func writingDirection(_ id: UInt32) -> NSWritingDirection {
    guard let raw = textStyle(id)?.direction, raw != 0 else { return .natural }
    return raw - 1 == SceneKernelDirection.rtl.rawValue ? .rightToLeft : .leftToRight
  }
  func needsTypographyDraw(_ id: UInt32) -> Bool {
    let style = textStyle(id)
    if style?.whitespace == SceneKernelWhiteSpace.prewrap.rawValue || (style?.spacing ?? 0) != 0 {
      return true
    }
    if views[id] is TypographyLabel || textInsets(id) != .zero { return true }
    guard let snapshot else { return false }
    var at = snapshot.parent(id)
    while let node = snapshot.node(at) {
      switch SceneKind(rawValue: node.kind) {
      case .button, .field, .select: return true
      default: at = snapshot.parent(at)
      }
    }
    return false
  }
  func clearAttributedWithoutKernScan(_ label: UILabel) {
    // Reading attributedText can make UIKit construct it from plain text.
    label.attributedText = nil
    (label as? PlainTypographyLabel)?.applied = nil
  }
  func applyTypography(_ label: UILabel, _ id: UInt32, text rawText: String? = nil) {
    // Insets can change while the attributes and outer frame stay the same.
    let typo = label as? TypographyLabel
    let cached = label as? PlainTypographyLabel
    typo?.contentInsets = textInsets(id)
    let row = textStyle(id)
    applyTightening(label, row?.numeric ?? 0)
    let authored = row.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) }
    let gap = lineRoom(authored)
    let height = gap > 0 ? fixedLine(authored) : authored
    let (text, white) = (rawText ?? label.text ?? "", row?.whitespace ?? 0)
    let (lines, mode) = paragraphSettings(row?.clamp ?? 0, row?.overflow ?? 0, white)
    if label.numberOfLines != lines { label.numberOfLines = lines }
    if label.lineBreakMode != mode {
      clearAttributedWithoutKernScan(label)
      label.lineBreakMode = mode
    }
    let (spacing, dir, dec) = (
      CGFloat(row?.spacing ?? 0), writingDirection(id), row?.decoration ?? 0
    )
    setColumns(label, dec, authored)
    defer { presentNumber(label, (row?.numeric ?? 0) >> 6) }
    let hyphenate = row?.hyphens == SceneKernelHyphens.auto.rawValue
    let prewrap = white == SceneKernelWhiteSpace.prewrap.rawValue
    let highlight = labelHighlights(self, id)
    func styled(_ height: CGFloat?) -> NSAttributedString? {
      inlineParagraph(self, id, label, height, dir, hyphenate, white)
        ?? markdownText(
          self, id, text, label, height, dir, hyphenate, spacing, languageAttributes(self, id)
        )
        .map { paragraphText(highlight?($0) ?? $0, white) }
    }
    if var paragraph = styled(height) {
      if height == nil {
        let line = normalLineHeight(paragraph, platformFont(id))
        paragraph = line.flatMap { styled($0) } ?? strutted(paragraph, platformFont(id), white)
      }
      paragraph = spaceLines(paragraph, gap)
      typo?.wrapHints = prewrap && needsPrewrapHints(paragraph.string)
      cached?.applied = nil
      if label.attributedText?.isEqual(to: paragraph) != true { label.attributedText = paragraph }
      return
    }
    let tightening = tightens(row?.numeric ?? 0) ?? false
    let section = isSectionLabel(row)
    let packed =
      UInt64(label.textAlignment.rawValue & 0xff) | (UInt64(mode.rawValue & 0xff) << 8)
      | (UInt64(dir.rawValue & 0xff) << 16) | (UInt64(dec) << 24)
      | (height != nil ? 1 << 56 : 0) | (hyphenate ? 1 << 57 : 0)
      | (section ? 1 << 58 : 0) | (tightening ? 1 << 59 : 0)
    let cache = typoCache
    var key = TypographyAttrKey(
      font: label.font, height: Double(authored ?? 0).bitPattern,
      spacing: Double(spacing).bitPattern, packed: packed)
    let next = (ObjectIdentifier(cache), key, white)
    if highlight == nil, let (key, old) = cached?.applied, key == next,
      old.utf8.elementsEqual(text.utf8),
      keepsLineInk(self, id, label), keepsLanguage(self, id, label)
    {
      return
    }
    cached?.applied = (next, text)
    typo?.wrapHints = prewrap && needsPrewrapHints(text)
    // Uniform runs already tell us whether they use tracking. Inline runs still need the scan.
    if spacing != 0 { typo?.hadTracking = true }
    typo?.skipKernScan = true
    defer { typo?.skipKernScan = false }
    let line = height ?? (section ? nil : normalLineHeight(label.font, text))
    let platform =
      highlight == nil && line == nil && (section || normalLineHeight(label.font) == nil)
      && !hasTextStroke(self, id)
    if !hyphenate && platform && gap == 0 && spacing == 0 && dec == 0 && dir == .natural
      && typo?.projectsText != true && !hasLanguage(self, id) && !text.contains("\t")
      && isCleanParagraph(text, SceneKernelWhiteSpace(rawValue: white)!)
    {
      if label.attributedText != nil { label.attributedText = nil }
      label.text = text
      return
    }
    // A glyph from another font can take a text's fixed line away.
    if authored == nil, let line { key.height = Double(line).bitPattern }
    var attributes = cache.attrs[key]
    if attributes == nil {
      attributes = lineAttributes(
        label.font, line, label.textAlignment, mode, spacing, dir, hyphenate: hyphenate,
        tightening: tightening, section: section)
      let dec = dec & 3
      attributes?.merge(textDecoration(dec)) { _, new in new }
      if cache.attrs.count == 128 { cache.attrs.removeAll(keepingCapacity: true) }
      cache.attrs[key] = attributes
    }
    markLineInk(&attributes, self, id)
    markLanguage(&attributes, self, id)
    var content = NSAttributedString(string: text, attributes: attributes)
    if line == nil && !section { content = strutted(content, label.font, white) }
    if let highlight {
      cached?.applied = nil
      content = highlight(content)
    }
    label.attributedText = spaceLines(paragraphText(content, white), gap)
  }
  func resetRecycledTypography(_ view: UIView) {
    guard let label = view as? UILabel else { return }
    setColumns(label, 0, nil)
    presentNumber(label, 0)
    applyTightening(label, 0)
    if let typo = label as? TypographyLabel {
      typo.contentInsets = .zero
      typo.wrapHints = false
    }
    clearAttributedWithoutKernScan(label)
  }
}
func markdownText(
  _: some UIView, _: UInt32, _: String, _: UILabel, _: CGFloat?, _: NSWritingDirection, _: Bool,
  _: CGFloat,
  _: [NSAttributedString.Key: Any]
) -> NSAttributedString? { nil }
// An app with `lang` links the concrete overloads.
@inline(__always) private func hasLanguage<T: UIView>(_: T, _: UInt32) -> Bool { false }
@inline(__always) private func keepsLanguage<T: UIView>(_: T, _: UInt32, _: UILabel) -> Bool {
  true
}
@inline(__always) private func markLanguage<T>(_: inout T, _: some UIView, _: UInt32) {}
@inline(__always) private func languageAttributes<T: UIView>(_: T, _: UInt32)
  -> [NSAttributedString.Key: Any]
{ [:] }

private func inlineParagraph(
  _: some UIView, _: UInt32, _: UILabel?, _: CGFloat?, _: NSWritingDirection, _: Bool, _: UInt32
) -> NSAttributedString? { nil }
/// A plan that cuts a line in its middle links the function that takes this one's place.
private func cutsMiddle(_: some BinaryInteger) -> Bool { false }
func paragraphSettings(_ clamp: UInt32, _ overflow: UInt32, _ whitespace: UInt32) -> (
  Int, NSLineBreakMode
) {
  let white = SceneKernelWhiteSpace(rawValue: whitespace)!
  let lines = white == .nowrap ? 1 : Int(clamp)
  let wrap: NSLineBreakMode = white == .nowrap || white == .pre ? .byClipping : .byWordWrapping
  guard lines > 0 && overflow != SceneKernelTextOverflow.clip.rawValue else { return (lines, wrap) }
  return (lines, cutsMiddle(overflow) ? .byTruncatingMiddle : .byTruncatingTail)
}
func isCleanParagraph(_ text: String, _ white: SceneKernelWhiteSpace) -> Bool {
  let utf16 = text.utf16
  if white == .pre || white == .prewrap { return !utf16.contains(0x0D) }
  var prev: UInt16 = 0x0A
  for u in utf16 {
    let bad =
      u == 0x20
      ? (prev == 0x20 || prev == 0x0A)
      : u == 0x0A ? (white != .preline || prev == 0x20) : (u == 0x09 || u == 0x0C || u == 0x0D)
    if bad { return false }
    prev = u
  }
  return prev != 0x20
}
func paragraphText(_ source: NSAttributedString, _ whitespace: UInt32) -> NSAttributedString {
  let white = SceneKernelWhiteSpace(rawValue: whitespace)!
  if isCleanParagraph(source.string, white) { return source }
  let result = NSMutableAttributedString(attributedString: source)
  func replace(_ pattern: String, _ text: String, _ options: NSRegularExpression.Options = []) {
    let re = try! NSRegularExpression(pattern: pattern, options: options)
    for m in re.matches(in: result.string, range: NSRange(location: 0, length: result.length))
      .reversed()
    {
      result.replaceCharacters(in: m.range, with: text)
    }
  }
  replace("\\r\\n?", "\n")
  if white == .normal || white == .nowrap {
    replace("[ \\t\\n\\r\\f]+", " ")
    replace("^ | $", "")
  } else if white == .preline {
    replace("[ \\t\\f]+", " ")
    replace("^ | $", "", .anchorsMatchLines)
  }
  return result
}
func typographyFont(_ base: UIFont, _ slant: UInt32, _ numeric: UInt32) -> UIFont {
  guard slant != 0 || numeric & 7 != 0 else { return base }
  let traits = base.fontDescriptor.symbolicTraits.union(
    slant == SceneKernelFontStyle.italic.rawValue ? .traitItalic : [])
  guard var descriptor = base.fontDescriptor.withSymbolicTraits(traits) else {
    preconditionFailure("platform font has no requested traits; provide a matching descriptor")
  }
  if numeric & 7 != 0 {
    descriptor = descriptor.addingAttributes([.featureSettings: fontFeatures(numeric)])
  }
  return UIFont(descriptor: descriptor, size: base.pointSize)
}

private func presentNumber(_: some UIView, _: UInt32) {}

@inline(__always) private func markLineInk<T, U>(_: inout T, _: U, _: UInt32) {}
@inline(__always) private func keepsLineInk<T>(_: T, _: UInt32, _: UILabel) -> Bool { true }
