import UIKit

// Keep the same glyphs while the line changes colour or moves.
extension SessionView {
  func dynamicColor(_ light: UInt32, _ dark: UInt32) -> UIColor {
    UIColor { traits in
      switch traits.userInterfaceStyle == .dark ? dark : light {
      case 0x00ff_00ff: return .green
      case 0xff00_00ff: return .red
      case 0x0000_ffff: return .blue
      default: return .black
      }
    }
  }
}

func platformPair(_: SessionView, _: Snapshot, _: UInt32, _: Bool) -> (UInt32, UInt32)? { nil }

extension Snapshot {
  var raw: Snapshot { self }
}

extension Revision {
  var raw: Revision { self }
}

struct ExactSceneClipRect {}
struct ExactScenePaint { let top, bottom: Float }

struct ExactTextStroke {
  let node: UInt32
  let width: Float
  let light, dark: UInt32
}
func exact_revision_text_strokes(
  _: Revision, _ count: inout Int
) -> UnsafePointer<ExactTextStroke>? {
  count = 0
  return nil
}
struct StrokeRow { let pointee: ExactTextStroke }
func exact_snapshot_text_stroke(_ scene: Snapshot, _ id: UInt32) -> StrokeRow? {
  guard id == 7, scene.texts[id] != nil else { return nil }
  return StrokeRow(
    pointee: ExactTextStroke(node: id, width: 12, light: 0xff00_00ff, dark: 0x0000_ffff))
}
struct ExactTextLineInk {
  let node: UInt32
  let lines: UInt32
  let underline_offset: Float
  let underline_light, underline_dark, through_light, through_dark: UInt32
}

func exact_revision_text_line_inks(
  _: Revision, _: inout Int
) -> UnsafePointer<ExactTextLineInk>? { nil }

struct LineRow { let pointee: ExactTextLineInk }

func exact_snapshot_text_line_ink(_ scene: Snapshot, _ id: UInt32) -> LineRow? {
  precondition(!isRunSymbol(scene.node(id) ?? ExactSceneNode()), "symbol read line ink")
  guard let pair = scene.lines[id] else { return nil }
  return LineRow(
    pointee: ExactTextLineInk(
      node: id,
      lines: (scene.parents[id] == 9 || id == 60 ? 9 : 3) | (scene.offsets[id] == nil ? 0 : 4),
      underline_offset: scene.offsets[id] ?? 0,
      underline_light: pair.underline.light, underline_dark: pair.underline.dark,
      through_light: pair.strike.light, through_dark: pair.strike.dark))
}

extension SceneFlag {
  static let editable: UInt32 = 8
  static let scrolls: UInt32 = 16
  static let pressable: UInt32 = 1
  static let authoredInert: UInt32 = 4
}
enum Role { case none, text }
extension Snapshot {
  func inert(_: UInt32) -> Bool { false }
  func displayNone(_: UInt32) -> Bool { false }
  func role(_: UInt32) -> Role { .text }
  func name(_: UInt32) -> String { "" }
}
func exact_snapshot_row(_: Snapshot, _: UInt32, _: UInt64) -> Int? { nil }
func isRunSymbol(_ node: ExactSceneNode) -> Bool { node.kind == SceneKind.image.rawValue }
func symbolText(_: UInt32) -> String { "\u{2060}" }

extension SessionView {
  func testIdentifier(_: UInt32) -> String? { nil }
  func refuse(_ message: String) { fatalError(message) }
}
typealias ExactSceneResolvedStyle = ExactSceneTextStyle
typealias ExactSceneMarkdownRun = ExactSceneTextStyle
struct StyledTextMeasurer {
  static let shared = StyledTextMeasurer()
  func font(_ style: ExactSceneResolvedStyle, _: UnsafeBufferPointer<UInt8>) -> UIFont {
    .systemFont(ofSize: CGFloat(style.size))
  }
}

func readMarkdownRuns(
  _ snapshot: Snapshot, _ id: UInt32, _ text: String, _: (String) -> Void,
  _ visit: (NSRange, ExactSceneMarkdownRun) -> Void
) -> Bool {
  guard id == 2 else { return false }
  var span = snapshot.styles[id]!
  span.size = 22
  if text == "was" { span.decoration |= 2 }
  visit(NSRange(location: 0, length: text.utf16.count), span)
  return true
}

struct ExactSceneText { var selectable: UInt32 = 1 }

@main struct LineInkProbe {
  @MainActor static func main() {
    let host = SessionView()
    let scene = Snapshot()
    host.snapshot = scene
    let caption = TypographyLabel(frame: CGRect(x: 0, y: 0, width: 130, height: 70))
    scene.nodesMap[7] = ExactSceneNode(node: 7)
    scene.styles[7] = ExactSceneTextStyle(size: 42, spacing: -5)
    caption.font = host.platformFont(7)
    caption.textColor = .green
    func pixels(_ outlined: Bool, dark: Bool = false) -> Set<Int> {
      scene.texts[7] = outlined ? "AVA" : nil
      if #available(iOS 17, *) {
        caption.traitOverrides.userInterfaceStyle = dark ? .dark : .light
        caption.updateTraitsIfNeeded()
      } else {
        caption.overrideUserInterfaceStyle = dark ? .dark : .light
      }
      host.applyTypography(caption, 7, text: "AVA")
      let ctx = CGContext(
        data: nil, width: 130, height: 70, bitsPerComponent: 8,
        bytesPerRow: 520, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      ctx.translateBy(x: 0, y: 70)
      ctx.scaleBy(x: 1, y: -1)
      UIGraphicsPushContext(ctx)
      caption.drawText(in: caption.bounds)
      UIGraphicsPopContext()
      let bytes = ctx.data!.assumingMemoryBound(to: UInt8.self)
      let fill = Set((0..<9100).filter { bytes[$0 * 4 + 1] > 245 })
      let edge = (0..<9100).filter { bytes[$0 * 4 + (dark ? 2 : 0)] > 220 }.count
      print("caption", dark, caption.traitCollection.userInterfaceStyle.rawValue, fill.count, edge)
      precondition(fill.count > 200 && (outlined ? edge > 400 : edge == 0))
      return fill
    }
    let plain = pixels(false)
    precondition(plain == pixels(true))
    precondition(plain == pixels(true, dark: true))
    precondition(plain == pixels(false))
    scene.texts[7] = "AVA"
    for size: Float in [42, 0, 24] {
      scene.styles[7] = ExactSceneTextStyle(size: size, decoration: 3)
      caption.font = host.platformFont(7)
      host.applyTypography(caption, 7, text: "AVA")
      let stroke = strokeLabel(caption, caption)
      if size == 0 {
        precondition(stroke == nil)
        continue
      }
      let attributes = stroke!.attributedText!.attributes(at: 0, effectiveRange: nil)
      let percent = attributes[.strokeWidth] as! CGFloat
      precondition(abs(percent * CGFloat(size) / 100 - 12) < 0.001)
      for key in [NSAttributedString.Key.underlineStyle, .strikethroughStyle] {
        precondition(caption.attributedText!.attribute(key, at: 0, effectiveRange: nil) != nil)
        precondition(attributes[key] == nil, "only the fill draws the decoration")
      }
    }
    let paragraph = InlineLabel(frame: CGRect(x: 0, y: 0, width: 250, height: 44))
    paragraph.isUserInteractionEnabled = true
    let target = InlineControl()
    target.tag = 60
    paragraph.addSubview(target)
    host.addSubview(paragraph)
    host.views[10] = paragraph
    scene.nodesMap[10] = ExactSceneNode(node: 10)
    scene.subtrees[10] = [11, 12, 60]
    for (id, word, size) in [(UInt32(11), "Read ", Float(14)), (12, "the ", 18), (60, "terms", 16)]
    {
      scene.nodesMap[id] = ExactSceneNode(node: id, flags: id == 60 ? SceneFlag.pressable : 0)
      scene.parents[id] = 10
      scene.texts[id] = word
      scene.styles[id] = ExactSceneTextStyle(size: size)
    }
    host.applyTypography(paragraph, 10, text: "Read ")
    guard let runs = paragraph.attributedText, runs.string == "Read the terms" else {
      print("Expected three runs, got", paragraph.text ?? "nil")
      exit(1)
    }
    for (at, size) in [(0, CGFloat(14)), (5, 18), (9, 16)] {
      precondition(
        (runs.attribute(.font, at: at, effectiveRange: nil) as? UIFont)?.pointSize == size)
    }
    let link = runs.attributes(at: 9, effectiveRange: nil)
    precondition(link[NSAttributedString.Key("ExactInlineTarget")] as? NSNumber == 60)
    precondition(link[.foregroundColor] as? UIColor == .link)
    #if SELECT_RUNS
      scene.selected = 10
      applyTextSelection(host, 10, paragraph, true)
      precondition(showsSelection(paragraph))
    #endif
    paragraph.layoutIfNeeded()
    precondition(!target.frame.isEmpty)
    let point = CGPoint(x: target.frame.midX, y: target.frame.midY)
    precondition(paragraph.hitTest(point, with: nil) === target)
    #if SELECT_RUNS
      retireTextSelection(host, paragraph)
    #endif
    let label = PlainTypographyLabel()
    let button = SceneButton()
    host.views[4] = button
    scene.subtrees[4] = [4, 1]
    scene.subtrees[3] = [1, 5]
    scene.texts[1] = "Sale"
    for id: UInt32 in [1, 2, 3] {
      scene.nodesMap[id] = ExactSceneNode(node: id)
      scene.styles[id] = ExactSceneTextStyle(decoration: 3)
    }
    scene.nodesMap[5] = ExactSceneNode(node: 5, kind: SceneKind.image.rawValue)
    scene.parents[5] = 3
    let light = UITraitCollection(userInterfaceStyle: .light)
    let dark = UITraitCollection(userInterfaceStyle: .dark)
    let adaptive = ExactSceneTextColour(light: 0x00ff_00ff, dark: 0x0000_ffff)
    let red = ExactSceneTextColour(light: 0xff00_00ff, dark: 0xff00_00ff)
    let sample = TypographyLabel(frame: CGRect(x: 0, y: 0, width: 140, height: 100))
    sample.font = UIFont(name: "ArialMT", size: 30)!
    sample.textColor = .black
    sample.overrideUserInterfaceStyle = .light
    scene.lines[8] = (adaptive, red)
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 1)
    scene.nodesMap[8] = ExactSceneNode(node: 8)
    let reader = SelectableParagraph(frame: sample.bounds, textContainer: nil)

    func offsetPixels(selectable: Bool = false, blue: Bool = false, label: UILabel? = nil)
      -> (letters: [Range<Int>], tops: [Int], columns: IndexSet)
    {
      let ctx = CGContext(
        data: nil, width: 140, height: 100, bitsPerComponent: 8, bytesPerRow: 560,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      ctx.translateBy(x: 0, y: 100)
      ctx.scaleBy(x: 1, y: -1)
      UIGraphicsPushContext(ctx)
      if selectable {
        let layout = reader.textLayoutManager!
        layout.ensureLayout(for: layout.documentRange)
        reader.layoutIfNeeded()
        reader.layer.render(in: ctx)
      } else {
        (label ?? sample).drawText(in: sample.bounds)
      }
      UIGraphicsPopContext()
      let bytes = ctx.data!.assumingMemoryBound(to: UInt8.self)
      var ink = IndexSet()
      var rows = IndexSet()
      var columns = IndexSet()
      for i in 0..<14000 where bytes[4 * i + 3] > 100 {
        if bytes[4 * i + (blue ? 2 : 1)] > 90 && bytes[4 * i + (blue ? 1 : 2)] < 50 {
          rows.insert(i / 140)
          columns.insert(i % 140)
        } else {
          ink.insert(i / 140)
        }
      }
      return (ink.rangeView.filter { $0.count > 10 }, rows.rangeView.map(\.lowerBound), columns)
    }

    let blue = ExactSceneTextColour(light: 0x0000_ffff, dark: 0x0000_ffff)
    scene.lines[8] = (blue, red)
    scene.parents[8] = 9
    scene.subtrees[9] = [8]
    scene.lines[9] = (adaptive, red)
    scene.styles[9] = ExactSceneTextStyle(size: 48, decoration: 1)
    var changed: Set<UInt32> = [9]
    includeUnderlinedText(&changed, scene)
    precondition(changed.contains(8), "the outer line refreshes its text")
    scene.offsets[8] = 10
    for (kind, distance) in [(SceneKind.box, Float(4)), (.box, 2), (.button, 4)] {
      scene.nodesMap[9] = ExactSceneNode(node: 9, kind: kind.rawValue)
      scene.offsets[9] = distance
      host.applyTypography(sample, 8, text: "H H H")
      for selectable in [false, true] {
        if selectable { reader.display(sample.attributedText!) }
        let outer = offsetPixels(selectable: selectable).tops
        let inner = offsetPixels(selectable: selectable, blue: true).tops
        precondition(
          outer.count == 1 && inner.count == 1 && inner[0] - outer[0] == 10 - Int(distance),
          "nested underlines at green \(outer), blue \(inner)")
      }
    }
    scene.parents[8] = nil
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 2)
    scene.lines[8] = (red, adaptive)
    scene.offsets[8] = nil
    host.applyTypography(sample, 8, text: "H H H")
    precondition(offsetPixels().tops.count == 1, "standalone strike")
    scene.parents[8] = 9
    scene.lines[8] = nil
    scene.styles[9] = ExactSceneTextStyle(size: 48, decoration: 2)
    scene.lines[9] = (red, adaptive)
    scene.offsets[9] = nil
    host.applyTypography(sample, 8, text: "H H H")
    let nestedStrike = offsetPixels().tops
    reader.display(sample.attributedText!)
    let across = offsetPixels(selectable: true)
    precondition(
      across.columns.rangeView.count == 1 && across.columns.count > 60,
      "strike behind selectable letters: \(across.columns.rangeView)")
    reader.display(NSAttributedString(string: "H H H", attributes: [.font: sample.font!]))
    precondition(offsetPixels(selectable: true).columns.isEmpty, "stale selectable strike")

    let markdownLabel = TypographyLabel(frame: sample.bounds)
    markdownLabel.textColor = .black
    markdownLabel.overrideUserInterfaceStyle = .light
    scene.parents[2] = 9
    scene.styles[2] = ExactSceneTextStyle(size: 22, decoration: 2)
    host.applyTypography(markdownLabel, 2, text: "HHH")
    let markdownStrike = offsetPixels(label: markdownLabel)
    precondition(markdownStrike.tops.count == 1, "Markdown strike \(markdownStrike.tops)")
    var strikeAttributes = textDecoration(2)
    markLineInk(&strikeAttributes, host, 2)
    let selectable = selectableMarkdown(host, 2, "HHH", strikeAttributes)!
    reader.display(selectable)
    precondition(
      selectable.attribute(.strikethroughStyle, at: 0, effectiveRange: nil) == nil
        && offsetPixels(selectable: true).tops.count == 1, "one selectable Markdown strike")
    scene.parents[2] = nil
    scene.styles[2] = ExactSceneTextStyle(size: 22)
    host.applyTypography(markdownLabel, 2, text: "was")
    let local = selectableMarkdown(host, 2, "was", [:])!
    for content in [markdownLabel.attributedText!, local] {
      precondition(content.attribute(.strikethroughStyle, at: 0, effectiveRange: nil) != nil)
    }
    scene.styles[2] = ExactSceneTextStyle(decoration: 3)

    let tiny = PlainTypographyLabel(frame: CGRect(x: 0, y: 0, width: 80, height: 16))
    tiny.font = .systemFont(ofSize: 12)
    tiny.textColor = .black
    tiny.overrideUserInterfaceStyle = .light
    scene.styles[8] = ExactSceneTextStyle(size: 12, decoration: 2)
    scene.styles[9] = ExactSceneTextStyle(size: 96, decoration: 2)
    host.applyTypography(tiny, 8, text: "HHHH")
    tiny.layoutIfNeeded()
    func hasOverhang(_ layer: CALayer) -> Bool {
      let bitmap = CGContext(
        data: nil, width: 80, height: 46, bitsPerComponent: 8, bytesPerRow: 320,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      bitmap.translateBy(x: 0, y: 16)
      bitmap.scaleBy(x: 1, y: -1)
      layer.render(in: bitmap)
      let bytes = bitmap.data!.assumingMemoryBound(to: UInt8.self)
      return (0..<30).contains { y in
        (0..<30).allSatisfy { x in bytes[(y * 80 + x) * 4 + 1] > 150 }
      }
    }
    precondition(hasOverhang(tiny.layer), "strike above a short label")
    let glyphs = UIView(frame: tiny.bounds)
    let context = CGContext(
      data: nil, width: 80, height: 16, bitsPerComponent: 8, bytesPerRow: 320,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let owner = readLineInk(host, scene, 8)
    _ = drawGlyphStrikes(
      owner, context, 0, 40, 4, false, { _ in UIColor.green.cgColor },
      resetGlyphStrikeEdges(glyphs.layer))
    precondition(hasOverhang(glyphs.layer), "strike above small glyphs")
    resetGlyphStrikeEdges(glyphs.layer)
    precondition(!hasOverhang(glyphs.layer), "stale strike above small glyphs")
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 2)
    scene.styles[9] = ExactSceneTextStyle(size: 48, decoration: 2)
    host.applyTypography(sample, 8, text: "H H H H H H H H")
    let wrappedStrikes = offsetPixels().tops
    precondition(wrappedStrikes.count == 2, "strike on both rows: \(wrappedStrikes)")
    scene.lines[8] = (blue, red)
    scene.offsets[8] = 10
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 3)
    host.applyTypography(sample, 8, text: "H H H")
    let strike = offsetPixels().tops
    let under = offsetPixels(blue: true).tops
    precondition(
      strike == nestedStrike && strike.count == 1 && under.count == 1 && under[0] - strike[0] > 20,
      "outer strike at \(strike) and inner underline at \(under)")
    scene.styles[9] = ExactSceneTextStyle(size: 24, decoration: 2)
    host.applyTypography(sample, 8, text: "H H H")
    let smaller = offsetPixels().tops
    precondition(smaller.count == 1 && smaller[0] > strike[0], "strike follows the owner’s font")
    scene.styles[8] = ExactSceneTextStyle(size: 30)
    scene.lines[8] = nil
    host.applyTypography(sample, 8, text: "H H H")
    precondition(offsetPixels().tops.isEmpty, "an absolute child has no line")
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 1)
    scene.lines[8] = (adaptive, red)
    scene.parents[8] = nil
    scene.subtrees[9] = nil
    scene.styles[10] = ExactSceneTextStyle(size: 30, decoration: 1)
    scene.styles[60] = ExactSceneTextStyle(size: 16, decoration: 1)
    scene.lines[10] = (adaptive, red)
    scene.lines[60] = (red, red)
    scene.offsets[10] = 4
    scene.offsets[60] = 10
    host.applyTypography(paragraph, 10, text: "Read ")
    let linkColumns = offsetPixels(label: paragraph).columns
    precondition((linkColumns.first ?? 0) > 40 && linkColumns.count > 20, "link \(linkColumns)")
    let wrapped = "H H H H H H H H"
    for words in ["H H H", wrapped, "inner", "reader", "שלום"] {
      for distance: Float in [0, 4, 3, -3] {
        scene.offsets[8] = distance
        host.applyTypography(
          sample, 8, text: words == "reader" || words == "inner" ? "H H H" : words)
        if words == "inner" {
          let part = NSMutableAttributedString(attributedString: sample.attributedText!)
          part.setAttributes(
            [.font: sample.font!, .foregroundColor: UIColor.black], range: NSRange(0..<2))
          sample.attributedText = part
        }
        if words == "reader" { reader.display(sample.attributedText!) }
        let (letters, tops, _) = offsetPixels(selectable: words == "reader")
        precondition(
          letters.count == (words == wrapped ? 2 : 1) && tops.count == letters.count,
          "\(words) at \(distance), letters \(letters), underline \(tops)")
        for (row, top) in zip(letters, tops) {
          precondition(
            abs(top - row.upperBound - Int(distance)) <= 1,
            "offset \(distance) baseline \(row.upperBound) top \(top)")
        }
      }
    }
    scene.offsets[8] = 4
    for alignment in [NSTextAlignment.center, .right, .left] {
      let cut = alignment == .left
      let words = cut ? "H pppppppppppp HH" : "H H"
      sample.textAlignment = alignment
      scene.styles[8] = ExactSceneTextStyle(
        size: 30, decoration: 1, clamp: 1, overflow: 1)
      host.applyTypography(sample, 8, text: words)
      reader.textContainer.maximumNumberOfLines = 1
      reader.textContainer.lineBreakMode = .byTruncatingTail
      reader.display(sample.attributedText!)
      let green = offsetPixels(selectable: true).columns
      if cut {
        // TextKit replaces all but the first four descenders with an ellipsis.
        precondition(
          green.rangeView.count == 5 && abs(green.last! - 126) <= 1,
          "reader tail \(green.rangeView)")
      } else {
        let start = alignment == .center ? 44 : 88
        precondition(abs(green.first! - start) <= 1 && abs(green.count - 52) <= 1)
      }
    }
    sample.textAlignment = .natural
    scene.styles[8] = ExactSceneTextStyle(size: 30, decoration: 1)
    for words in ["שלום עולם", "H שלום H"] {
      host.applyTypography(sample, 8, text: words)
      let columns = offsetPixels().columns
      let width = (words as NSString).size(withAttributes: [.font: sample.font!]).width
      precondition(
        columns.first == 0 && abs(CGFloat(columns.count) - width) <= 2, "RTL span \(columns)")
    }
    host.applyTypography(sample, 8, text: "H p H")
    let spans = Array(offsetPixels().columns.rangeView)
    precondition(
      spans.count == 2 && spans[1].lowerBound - spans[0].upperBound >= 5, "descender \(spans)")

    scene.styles[8] = ExactSceneTextStyle(
      size: 20, line_height: 32, line_height_set: 1, decoration: 1)
    sample.font = UIFont(name: "ArialMT", size: 20)!
    host.applyTypography(sample, 8, text: "H H H")
    let fixed = offsetPixels()
    precondition(
      fixed.tops.count == 1 && abs(fixed.tops[0] - fixed.letters[0].upperBound - 4) <= 1,
      "fixed line height \(fixed)")

    scene.lines[2] = (adaptive, red)
    scene.offsets[2] = 4
    host.applyTypography(sample, 2, text: "H H H")
    let markdownPixels = offsetPixels()
    precondition(
      markdownPixels.tops.count == 1
        && abs(markdownPixels.tops[0] - markdownPixels.letters[0].upperBound - 4) <= 1,
      "Markdown \(markdownPixels)")
    var base = textDecoration(3)
    markLineInk(&base, host, 2)
    let selected = selectableMarkdown(host, 2, "H H H", base)!
    let attrs = selected.attributes(at: 0, effectiveRange: nil)
    precondition(
      attrs[.underlineStyle] == nil && attrs[.strikethroughStyle] != nil, "duplicate underline")
    reader.display(selected)
    precondition(offsetPixels(selectable: true).tops.count == 1)
    scene.offsets[2] = nil
    scene.parents[2] = 9
    scene.offsets[9] = nil
    scene.styles[9] = ExactSceneTextStyle(size: 96, decoration: 1)
    scene.lines[9] = (adaptive, red)
    for own in [false, true] {
      scene.lines[2] = own ? (blue, red) : nil
      scene.styles[2] = ExactSceneTextStyle(size: 20, decoration: 1)
      host.applyTypography(sample, 2, text: "H H H")
      var base = textDecoration(1)
      base[.foregroundColor] = UIColor.black
      markLineInk(&base, host, 2)
      reader.display(selectableMarkdown(host, 2, "H H H", base)!)
      for selectable in [false, true] {
        let outer = offsetPixels(selectable: selectable).tops
        let inner = offsetPixels(selectable: selectable, blue: true).tops
        precondition(
          outer.count == 1 && inner.count == (own ? 1 : 0),
          "Markdown without offsets, selectable \(selectable), green \(outer), blue \(inner)")
      }
    }
    scene.parents[2] = nil
    scene.styles[2] = ExactSceneTextStyle(decoration: 3)

    scene.insets[8] = ExactSceneFieldInsets(top: 0, right: 30, bottom: 0, left: 20)
    sample.font = UIFont(name: "ArialMT", size: 30)!
    for white: UInt32 in [0, 3, 2] {
      scene.styles[8] = ExactSceneTextStyle(size: 30, spacing: 1, decoration: 1, whitespace: white)
      host.applyTypography(sample, 8, text: white == 3 ? "H-H H H" : "H H H H")
      let tracked = offsetPixels()
      precondition(tracked.tops.count == (white == 2 ? 1 : 2), "projected breaks \(tracked)")
      precondition(tracked.columns.first == 20 && tracked.columns.last! < 110, "insets \(tracked)")
    }
    if #available(iOS 17, *) {
      for view in [sample as UIView, reader] {
        view.traitOverrides.userInterfaceStyle = .dark
        view.updateTraitsIfNeeded()
      }
      light.performAsCurrent {
        precondition(!offsetPixels(blue: true).columns.isEmpty, "dark label")
        precondition(!offsetPixels(selectable: true, blue: true).columns.isEmpty, "dark reader")
      }
    }
    let sale = PlainTypographyLabel(frame: CGRect(x: 0, y: 0, width: 100, height: 20))
    sale.font = .systemFont(ofSize: 17)
    sale.textColor = .black
    scene.lines[9] = (adaptive, red)
    scene.nodesMap[9] = ExactSceneNode(node: 9)
    scene.styles[9] = ExactSceneTextStyle(size: 17, decoration: 1)
    for offset: Float in [0, 4, 0] {
      scene.offsets[9] = offset
      host.applyTypography(sale, 9, text: "Sale")
      sale.layoutIfNeeded()
      let ctx = CGContext(
        data: nil, width: 300, height: 90, bitsPerComponent: 8, bytesPerRow: 1200,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      ctx.translateBy(x: 0, y: 90)
      ctx.scaleBy(x: 3, y: -3)
      sale.layer.render(in: ctx)
      let bytes = ctx.data!.assumingMemoryBound(to: UInt8.self)
      let outside = (18000..<27000).filter { bytes[$0 * 4 + 1] > 150 }.count
      precondition(
        offset == 4 ? outside > 50 : outside == 0,
        "caption offset \(offset) painted \(outside) pixels below the label")
    }
    typealias Expected = (
      under: UIColor?, darkUnder: UIColor?, strike: UIColor?, darkStrike: UIColor?
    )
    let samples: [((ExactSceneTextColour, ExactSceneTextColour)?, Expected)] = [
      ((adaptive, red), (.green, .blue, .red, .red)),
      ((red, red), (.red, .red, .red, .red)),
      ((red, adaptive), (.red, .red, .green, .blue)),
      (nil, (nil, nil, nil, nil)),
    ]
    func check(_ under: UIColor?, _ strike: UIColor?, _ expected: Expected) {
      precondition(under?.resolvedColor(with: light) == expected.under)
      precondition(under?.resolvedColor(with: dark) == expected.darkUnder)
      precondition(strike?.resolvedColor(with: light) == expected.strike)
      precondition(strike?.resolvedColor(with: dark) == expected.darkStrike)
    }
    let markdown = PlainTypographyLabel()
    let inline = PlainTypographyLabel()
    for (pair, expected) in samples {
      scene.lines[1] = pair
      scene.lines[2] = pair
      for (id, view) in [(UInt32(1), label), (2, markdown), (3, inline)] {
        host.applyTypography(view, id, text: "Sale")
        let content = view.attributedText!
        if id == 3 { precondition(content.string == "Sale\u{2060}") }
        let attributes = content.attributes(at: 0, effectiveRange: nil)
        if id == 2 { precondition((attributes[.font] as? UIFont)?.pointSize == 22) }
        precondition(attributes[.underlineStyle] != nil && attributes[.strikethroughStyle] != nil)
        check(
          attributes[.underlineColor] as? UIColor,
          attributes[.strikethroughColor] as? UIColor, expected)
      }
      let previous = button.faceSignature
      host.buttonFace(4)
      precondition(previous != button.faceSignature)
      let title = button.configuration!.titleTextAttributesTransformer!(AttributeContainer())
      precondition(
        title.uiKit.underlineStyle == .single && title.uiKit.strikethroughStyle == .single)
      check(
        title.uiKit.underlineColor, title.uiKit.strikethroughColor, expected)
    }
  }
}
