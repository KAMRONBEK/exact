#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

struct TextLineInk: Hashable {
  struct Pair: Hashable {
    let light, dark: UInt32
  }

  private var underline: Pair?
  private var through: Pair?
  fileprivate var outline: Pair?
  private(set) var metrics = DecorationMetrics()
  fileprivate var width: Float { strokeWidth(metrics) }

  init() {}

  init(_ scene: Snapshot, _ id: UInt32) {
    if let row = exact_snapshot_text_stroke(scene.raw, id)?.pointee {
      outline = Pair(light: row.light, dark: row.dark)
      metrics = DecorationMetrics(row.width)
    }
    guard let row = exact_snapshot_text_line_ink(scene.raw, id)?.pointee else { return }
    readOffset(&metrics, row)
    if row.lines & 1 != 0 { underline = Pair(light: row.underline_light, dark: row.underline_dark) }
    if row.lines & 2 != 0 { through = Pair(light: row.through_light, dark: row.through_dark) }
  }

  @MainActor mutating func resolve(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) {
    self = TextLineInk(scene, id)
    readUnderlines(&metrics, host, scene, id)
    guard underline != nil || through != nil else { return }
    let ink = platformLines(host, scene, id)
    guard ink.count == 2 else { return }
    if let pair = ink[0] { underline = Pair(light: pair.0, dark: pair.1) }
    if let pair = ink[1] { through = Pair(light: pair.0, dark: pair.1) }
  }

  func colour(strike: Bool, dark: Bool) -> UInt32? {
    let pair = strike ? through : underline
    return dark ? pair?.dark : pair?.light
  }

  fileprivate func mark(
    _ attrs: inout [NSAttributedString.Key: Any], colour: (UInt32, UInt32) -> Any
  ) {
    markOffset(metrics, &attrs, colour: colour)
    if let underline { attrs[.underlineColor] = colour(underline.light, underline.dark) }
    if let through { attrs[.strikethroughColor] = colour(through.light, through.dark) }
  }

  #if canImport(UIKit)
    @MainActor fileprivate func markTitle(
      _ host: SessionView, _ config: inout UIButton.Configuration
    ) {
      let under = underline.map { host.dynamicColor($0.light, $0.dark) }
      let strike = through.map { host.dynamicColor($0.light, $0.dark) }
      let prior = config.titleTextAttributesTransformer
      config.titleTextAttributesTransformer = .init { incoming in
        var out = prior?(incoming) ?? incoming
        if let under { out.uiKit.underlineColor = under }
        if let strike { out.uiKit.strikethroughColor = strike }
        return out
      }
    }
  #else
    var changesWithAppearance: Bool {
      underline?.light != underline?.dark || through?.light != through?.dark
        || outline?.light != outline?.dark || adaptiveUnderline(metrics)
    }

    func mark(_ attrs: inout [NSAttributedString.Key: Any], dark: Bool) {
      mark(&attrs) { packedNSColor(dark ? $1 : $0) }
    }
  #endif
}

@inline(__always) func platformLines<T>(_: T, _: Snapshot, _: UInt32) -> [(UInt32, UInt32)?] { [] }

func initialLineInk(_: CGColor.Type) -> TextLineInk { .init() }

@MainActor func readLineInk(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) -> TextLineInk {
  var ink = TextLineInk()
  ink.resolve(host, scene, id)
  return ink
}

func withLineInks(_ nodes: [UInt32], _ revision: Revision) -> [UInt32] {
  var count = 0
  let rows = exact_revision_text_line_inks(revision.raw, &count)
  var result = nodes
  result.append(contentsOf: UnsafeBufferPointer(start: rows, count: count).lazy.map(\.node))
  let strokes = exact_revision_text_strokes(revision.raw, &count)
  result.append(contentsOf: UnsafeBufferPointer(start: strokes, count: count).lazy.map(\.node))
  return result
}

#if canImport(UIKit)
  @MainActor func hasTextStroke(_ host: SessionView, _ id: UInt32) -> Bool {
    guard let scene = host.snapshot else { return false }
    return exact_snapshot_text_stroke(scene.raw, id) != nil
  }

  @MainActor func strokeLabel(_ shown: UILabel, _ host: UILabel) -> UILabel? {
    guard shown.font.pointSize > 0, let content = shown.attributedText, content.length > 0,
      let ink = content.attribute(lineInkKey, at: 0, effectiveRange: nil) as? TextLineInk,
      let pair = ink.outline
    else { return nil }
    let dark = host.traitCollection.userInterfaceStyle == .dark
    let rgba = dark ? pair.dark : pair.light
    func channel(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
    let color = UIColor(red: channel(24), green: channel(16), blue: channel(8), alpha: channel(0))
    let stroke = NSMutableAttributedString(attributedString: content)
    let range = NSRange(location: 0, length: stroke.length)
    // Draw decorations once, with the fill. A second pass darkens translucent lines.
    stroke.removeAttribute(.underlineStyle, range: range)
    stroke.removeAttribute(.strikethroughStyle, range: range)
    stroke.addAttributes(
      [
        .strokeWidth: CGFloat(ink.width) * 100 / shown.font.pointSize, .strokeColor: color,
      ], range: range)
    let label = UILabel(frame: shown.bounds)
    label.numberOfLines = shown.numberOfLines
    label.lineBreakMode = shown.lineBreakMode
    label.attributedText = stroke
    copyTightening(shown, label)
    return label
  }

  @MainActor func markLineInk(
    _ attrs: inout [NSAttributedString.Key: Any], _ host: SessionView, _ id: UInt32
  ) {
    if let scene = host.snapshot {
      readLineInk(host, scene, id).mark(&attrs, colour: host.dynamicColor)
    }
  }

  @MainActor func buttonLines(
    _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ key: inout AnyHashable?
  )
    -> (@MainActor (SessionView, inout UIButton.Configuration) -> Void)?
  {
    let ink = readLineInk(host, scene, id)
    guard ink != TextLineInk() else { return nil }
    key = [key, ink]
    return ink.markTitle
  }

  private let lineInkKey = NSAttributedString.Key("ExactTextLineInk")

  @MainActor func markLineInk(
    _ attrs: inout [NSAttributedString.Key: Any]?, _ host: SessionView, _ id: UInt32
  ) {
    guard let scene = host.snapshot, attrs != nil else { return }
    let ink = readLineInk(host, scene, id)
    if ink != TextLineInk() {
      ink.mark(&attrs!, colour: host.dynamicColor)
      attrs?[lineInkKey] = ink
    }
  }

  @MainActor func unchangedLines(_ host: SessionView, _ id: UInt32, _ label: UILabel) -> Bool {
    keepsLineInk(host, id, label)
  }

  // A change to a line alone leaves the font, string and decoration bits unchanged.
  @MainActor func keepsLineInk(_ host: SessionView, _ id: UInt32, _ label: UILabel) -> Bool {
    guard let scene = host.snapshot else { return true }
    guard let text = label.attributedText, text.length > 0 else {
      return !hasTextStroke(host, id)
    }
    let shown = text.attribute(lineInkKey, at: 0, effectiveRange: nil) as? TextLineInk
    return (shown ?? TextLineInk()) == readLineInk(host, scene, id)
  }
#else
  func strokeRadius(_ ink: TextLineInk) -> CGFloat { CGFloat(ink.width) / 2 }

  private final class StrokeLayer: CALayer {
    override func action(forKey event: String) -> CAAction? { nil }
  }

  // Only the ink extends outside the label. Its background and hit area stay in place.
  @MainActor func strokeTarget(_ view: NSView, _ pad: CGFloat) -> CALayer? {
    guard let layer = view.layer else { return nil }
    let held = layer.sublayers?.first { $0 is StrokeLayer }
    guard pad > 0 else {
      held?.removeFromSuperlayer()
      return nil
    }
    if let held { return held }
    let target = StrokeLayer()
    layer.contents = nil
    layer.addSublayer(target)
    return target
  }

  // CTLineDraw takes the colour of each run. Stroke its positioned glyphs with
  // the outline colour first, then let Core Text draw the original line.
  func strokeLine(
    _ ink: TextLineInk, _ line: CTLine, _ origin: CGPoint, _ dark: Bool, _ ctx: CGContext
  ) {
    guard let pair = ink.outline else { return }
    ctx.saveGState()
    defer { ctx.restoreGState() }
    ctx.translateBy(x: origin.x, y: origin.y)
    ctx.setTextDrawingMode(.stroke)
    ctx.setLineWidth(CGFloat(ink.width))
    ctx.setLineJoin(.round)
    ctx.setStrokeColor(packedNSColor(dark ? pair.dark : pair.light).cgColor)
    for run in CTLineGetGlyphRuns(line) as! [CTRun] {
      let count = CTRunGetGlyphCount(run)
      guard count > 0, let font = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName]
      else {
        continue
      }
      var glyphs = [CGGlyph](repeating: 0, count: count)
      var positions = [CGPoint](repeating: .zero, count: count)
      CTRunGetGlyphs(run, CFRange(), &glyphs)
      CTRunGetPositions(run, CFRange(), &positions)
      CTFontDrawGlyphs(font as! CTFont, glyphs, positions, count, ctx)
    }
  }
#endif
