import UIKit

// The probe changes only a line's colour. Neither its text nor its typography changes.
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

extension Snapshot {
  var raw: Snapshot { self }
}

extension Revision {
  var raw: Revision { self }
}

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
  let lines: UInt32 = 3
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
      node: id, underline_light: pair.underline.light, underline_dark: pair.underline.dark,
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
  visit(NSRange(location: 0, length: text.utf16.count), span)
  return true
}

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
