import AppKit
import CoreText
import Foundation
import QuartzCore

enum SceneKernelTextBoxTrim: UInt32 { case none, trimstart, trimend, trimboth }
enum SceneKernelTextBoxEdge: UInt32 {
  case auto, text, cap, ex, textalphabetic, capalphabetic, exalphabetic
}

struct ExactSceneMetrics {
  var width: Float = 0
  var height: Float = 0
  var baseline: Float = 0
}

struct ExactSceneTextStyle {
  var decoration: UInt32 = 0
  var whitespace: UInt32 = 2
  var trim: UInt32 = 0
  var edge: UInt32 = 0
  var weight: UInt32 = 0
  var size: Float = 14
  var spacing: Float = 0
  var alignment: UInt32 = 0
  var family: UInt32 = 0
  var slant: UInt32 = 0
  var numeric: UInt32 = 0
  var line_height_set: UInt32 = 0
  var line_height: Float = 0
}

struct ExactSceneMeasureRun {
  var style = ExactSceneTextStyle()
  var text_offset: UInt32 = 0
  var text_count: UInt32 = 0
}

typealias ExactSceneResolvedStyle = ExactSceneTextStyle

struct ExactSceneMeasureParagraph {
  var direction: UInt32 = 0
  var trim: UInt32 = 0
  var edge: UInt32 = 0
  var strut = ExactSceneTextStyle()
  var whitespace: UInt32 = 0
  var clamp: UInt32 = 0
  var wrap: UInt32 = 0
  var field: UInt32 = 0
}

struct ExactSceneClipRect {
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
}

struct ExactSceneTextColour {
  var light: UInt32 = 0
  var dark: UInt32 = 0
}

struct ExactSceneNode {
  var flags: UInt32 = 0
  var node: UInt32 = 0
  var kind: UInt32 = 0
}

enum SceneKind: UInt32 {
  case box = 0
  case text = 1
  case pressable = 2
  case button = 3
}

struct MacBackground {
  var active = false
  mutating func detach() {}
  mutating func reset() {}
  func painted(_ layer: CALayer) {}
}

struct MacHeaderFace: Equatable {
  var pinned = false
  func ground(_ dark: Bool) -> CGColor? { nil }
}

struct MacGroupedLines {
  var active: Bool { false }
  mutating func clear() {}
  func paint(_ layer: CALayer, _ fill: CALayer?, _ dark: Bool) {}
}

struct MacPointerTarget {
  var stopsPan: Bool { false }
  var takesDrag = false
  var hits = false
}

struct ExactSceneGradientStop {
  var rgba: UInt32 = 0
  var at: Float = 0
}
struct ExactSceneGradientRamp {
  var stops = (
    ExactSceneGradientStop(rgba: 0xff00_00ff), ExactSceneGradientStop(rgba: 0x0000_ffff, at: 1)
  )
  var count: UInt32 = 2
}
struct ExactSceneLinearGradient {
  var start_x: Float = 0
  var start_y: Float = 0
  var end_x: Float = 1
  var end_y: Float = 0
  var light = ExactSceneGradientRamp()
  var dark = ExactSceneGradientRamp()
}

struct MacSmoothing: Hashable { func apply(to _: CGContext?) {} }
struct ExactTextStroke {
  let node: UInt32
  let width: Float
  let light, dark: UInt32
}
func exact_revision_text_strokes(
  _: UnsafePointer<ExactTextLineInk>, _ count: inout Int
) -> UnsafePointer<ExactTextStroke>? {
  count = 0
  return nil
}
func exact_snapshot_text_stroke(
  _: UnsafePointer<ExactTextLineInk>?, _: UInt32
) -> UnsafePointer<ExactTextStroke>? { nil }
struct ExactTextLineInk {
  var node: UInt32 = 1
  var lines: UInt32 = 3
  var underline_offset: Float = 0
  var underline_light: UInt32 = 0x00ff_00ff
  var underline_dark: UInt32 = 0x0000_ffff
  var through_light: UInt32 = 0xff00_00ff
  var through_dark: UInt32 = 0xff00_00ff
}

struct Revision { let raw: UnsafePointer<ExactTextLineInk> }
func exact_revision_text_line_inks(
  _ raw: UnsafePointer<ExactTextLineInk>, _ count: inout Int
) -> UnsafePointer<ExactTextLineInk> {
  count = 1
  return raw
}

func exact_snapshot_text_line_ink(
  _ raw: UnsafePointer<ExactTextLineInk>?, _ node: UInt32
) -> UnsafePointer<ExactTextLineInk>? {
  if let raw, raw.pointee.lines & 8 != 0, node == 0 { return raw.advanced(by: 1) }
  return raw?.pointee.node == node ? raw : nil
}
struct TextLanguage: Hashable {}
extension SceneTextView {
  func drawPills(
    _: MacLabel, _: NSAttributedString, _: [CTLine], _: [CGPoint], shortened: Bool, height: CGFloat,
    dark: Bool, in: CGContext
  ) {}
}
struct MacInlineToolTips {
  func textChanged(_ view: SceneTextView) {}
  func sync(_ view: SceneTextView) {}
}
struct MacInlineHits {
  mutating func link(in view: SceneTextView, at point: NSPoint) -> SceneLinkTextView? { nil }
}

struct MacPaintedSelection {}
extension SceneTextView {
  var paintsSelection: Bool { false }
  func withdrawSelection() {}
  func takesSelection(_: NSPoint) -> Bool { false }
  func fillSelection(in _: CGContext) {}
}
class MacParagraph: NSTextView {
  static func reader(_ view: SceneTextView) -> NSTextView? { nil }
  static func display(_ reader: NSTextView, _ text: NSAttributedString) {}
}

protocol MacAccessibilityLeaf: AnyObject {
  var axHidden: Bool { get set }
}

typealias MacLinkControl = SceneControlView
typealias MacInterestControl = SceneBoxView

let macHasTabRanks = false
let macosHasTypography = true
let macosIsUniform = false
let macosHasMiddleEllipsis = true
let macosHasInlinePills = false
let macosHasScroll = false
typealias MacTextBase = SceneBitmapView
extension SceneTextView {
  var acceptsWheel: Bool { false }
}

func macTabRank(_ snapshot: Snapshot, _ id: UInt32) -> Int? { nil }
struct MacKeyGroups {
  func asked(_: UInt32, _: Snapshot) -> Bool? { nil }
  static func move(_: NSEvent, _: SessionView?, in _: NSWindow?) -> Bool { false }
}
func macRetainsFocus(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
func focusMacList(_ row: SceneControlView) {}
func forwardBoxWheelToScrollOwner(_ view: NSView, _ event: NSEvent) -> Bool { false }
func isAppBackdropSubview(_ view: NSView) -> Bool {
  if #available(macOS 26, *) { return view is NSGlassEffectContainerView }
  return false
}
func removeAppMaterialFromBox(_ view: SceneBoxView) {
  if let group = view.subviews.first, isAppBackdropSubview(group) {
    group.removeFromSuperview()
    view.childContainer = nil
  }
}
func macBackdropRadius(_ box: SceneBoxView) -> CGFloat? { nil }
func appContextClick(_ box: SceneBoxView) -> Bool { false }
func appContextTextHit(_ text: SceneTextView, _ point: NSPoint) -> Bool { false }
func isLocalDropHit(_ box: SceneBoxView) -> Bool { false }
func macHitsEveryBox() -> Bool { false }
enum MacWindowRegion {
  case around
  var hits: Bool { false }
}
func clearMacAccessValue(_ box: SceneBoxView) {}
func hasMacButtonSpinner(_ face: MacButtonFace?) -> Bool { false }
func macMovesWindow(_ hit: NSView?, unless taker: NSView? = nil) -> Bool? { nil }
func paintMacChoice(_ view: SceneControlView, _ layer: CALayer, _ pressed: Bool) {}
func macButtonBezel(_ style: UInt32) -> MacButtonFaceSpec.Bezel { .push }
func newMacButtonCell() -> NSButtonCell { NSButtonCell(textCell: "") }
func fitMacStack(_ cell: NSButtonCell) -> Bool { false }
func macApplyButtonAccent(_ face: MacButtonFace, _ accent: Bool, _ disabled: Bool) {}
func macReturnPresses(_ view: SceneControlView) -> Bool { false }
func drawMacPress(_ control: SceneControlView, _ pressed: Bool) {}
func forgetMacPress(_ control: SceneControlView) {}
func bindDragLink(_ view: SceneControlView, _ a: Any?, _ b: Any?) {}
func macWhitespaceIsNowrap(_ w: UInt32) -> Bool { w == 1 }
func macWhitespaceWraps(_ w: UInt32) -> Bool { w != 1 }
func macWhitespaceIsPre(_ w: UInt32) -> Bool { w == 2 }
func macWhitespaceIsPreLine(_ w: UInt32) -> Bool { w == 3 }
func macTextDecoration(_ d: UInt32) -> [NSAttributedString.Key: Any] {
  if d == 0 { return [:] }
  precondition(d == 3)
  return [.underlineStyle: 1, .strikethroughStyle: 1]
}
@MainActor func deferMacScrollText(_ view: NSView) -> Bool { false }
let macCoreOffMain = false
final class SceneScrollView: NSScrollView {
  var rowImages: MacRowImages?
  var isLiveScrolling = false
}

struct ExactSceneText { var selectable: UInt32 }
enum SceneTable { case text, lineargradient, textstyle, textcolour }
final class Snapshot {
  var raw: UnsafePointer<ExactTextLineInk>?
  var selectable: UInt32 = 1
  var runs: [(text: String, font: NSFont)] = []
  func node(_ id: UInt32) -> ExactSceneNode? {
    if id > 0 && id <= runs.count { return ExactSceneNode(node: id, kind: SceneKind.text.rawValue) }
    return id == 17 ? ExactSceneNode(node: id) : nil
  }
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneText? {
    ExactSceneText(selectable: selectable)
  }
  func row(_ id: UInt32, _ table: SceneTable) -> ExactSceneLinearGradient? { .init() }
}

final class SessionView: NSView {
  var editorData: SessionView { self }
  var scrollReports: SessionView { self }
  var textImages: MacRowImages?
  weak var glyphAnchor: MacGlyphTextView?
  var snapshot: Snapshot? = Snapshot()
  var keyGroups = MacKeyGroups()
  var views: [UInt32: NSView] = [:]
  var blocked = false
  func acceptsMacEditor(_ node: ExactSceneNode, _ scene: Snapshot) -> Bool { !blocked }
  var font = NSFont.systemFont(ofSize: 13)
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(font).toOpaque() }
  override var isFlipped: Bool { true }
  func flushPendingFocusOut() {}
  func performAccessiblePress(_ id: UInt32) -> Bool { true }
}

extension NSView { func acceptsPointerPress(at pt: NSPoint) -> Bool { true } }

func macTier2FontRef(_ session: UnsafeMutableRawPointer, _: UInt32, _: UInt32) -> UnsafeRawPointer?
{
  UnsafeRawPointer(session)
}

private final class ParityWindow: NSWindow {
  var scale: CGFloat = 2
  override var backingScaleFactor: CGFloat { scale }
}

extension MacVectorStore {
  func installParityIcon() {
    let path = CGPath(ellipseIn: CGRect(x: 2, y: 2, width: 12, height: 12), transform: nil)
    let shape = VectorShape(path: path, fill: .current)
    let rec = VectorRecord(
      viewBox: CGRect(x: 0, y: 0, width: 16, height: 16), align: (1, 1), slice: false,
      nodes: [VectorNode(opacity: 1, shape: shape)], rows: [])
    records[1] = (1, rec)
  }
}

private func makeWire(_ text: String, font: CTFont) -> String {
  let utf16 = Array(text.utf16)
  var glyphs = [CGGlyph](repeating: 0, count: utf16.count)
  CTFontGetGlyphsForCharacters(font, utf16, &glyphs, utf16.count)
  var advances = [CGSize](repeating: .zero, count: utf16.count)
  CTFontGetAdvancesForGlyphs(font, .horizontal, glyphs, &advances, utf16.count)
  let utf8 = Array(text.utf8)
  let offsets =
    text.unicodeScalars.indices.map { text.utf8.distance(from: text.startIndex, to: $0) }
    + [utf8.count]
  precondition(offsets.count == glyphs.count + 1)
  var data = Data("EXGL".utf8)
  func put<T>(_ v: T) { withUnsafeBytes(of: v) { data.append(contentsOf: $0) } }
  put(UInt16(2))
  put(UInt16(0))
  put(UInt32(1))
  put(UInt32(utf8.count))
  data.append(contentsOf: utf8)
  let asc = Float(CTFontGetAscent(font))
  let totalW = advances.reduce(Float(0)) { $0 + Float($1.width) }
  for v: Float in [0, 0, asc, totalW, 22] { put(v) }
  put(UInt32(1))
  put(UInt32(0))
  put(Float(CTFontGetSize(font)))
  put(UInt32(glyphs.count))
  var x: Float = 0
  for i in 0..<glyphs.count {
    put(glyphs[i])
    let adv = Float(advances[i].width)
    put(x)
    put(asc)
    put(adv)
    put(UInt32(offsets[i]))
    put(UInt32(offsets[i + 1]))
    x += adv
  }
  return data.base64EncodedString()
}

private func fullBitmap(_ bounds: CGRect, scale: CGFloat, space: CGColorSpace) -> CGContext {
  let w = Int(ceil(bounds.width * scale))
  let h = Int(ceil(bounds.height * scale))
  return CGContext(
    data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: space,
    bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
      | CGBitmapInfo.byteOrder32Little.rawValue
  )!
}

private func pixels(_ view: NSView, scale: CGFloat, space: CGColorSpace, direct: Bool = false)
  -> Data
{
  let ctx = fullBitmap(view.bounds, scale: scale, space: space)
  ctx.translateBy(x: 0, y: CGFloat(ctx.height))
  ctx.scaleBy(x: scale, y: -scale)
  if direct {
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
    view.effectiveAppearance.performAsCurrentDrawingAppearance { view.draw(view.bounds) }
    NSGraphicsContext.restoreGraphicsState()
  } else {
    view.layer!.render(in: ctx)
  }
  return Data(bytes: ctx.data!, count: ctx.bytesPerRow * ctx.height)
}

private func renderUncroppedTextRGBA(
  _ text: String, font: NSFont, ink: UInt32, lineHeight: CGFloat, bounds: CGRect, scale: CGFloat,
  space: CGColorSpace, expectedLines: Int
) -> Data {
  let ctx = fullBitmap(bounds, scale: scale, space: space)
  ctx.scaleBy(x: scale, y: scale)
  ctx.textMatrix = .identity
  let style = NSMutableParagraphStyle()
  style.minimumLineHeight = lineHeight
  style.maximumLineHeight = lineHeight
  let attr = NSAttributedString(
    string: text,
    attributes: [.font: font, .foregroundColor: packedCGColor(ink), .paragraphStyle: style])
  let (frame, _) = macTextFrame(attr, width: max(1, bounds.width), clamp: 2)
  let lines = CTFrameGetLines(frame) as! [CTLine]
  precondition(lines.count == expectedLines, "unexpected number of reference lines")
  var origins = [CGPoint](repeating: .zero, count: lines.count)
  CTFrameGetLineOrigins(frame, CFRange(location: 0, length: lines.count), &origins)
  for i in lines.indices {
    var asc: CGFloat = 0
    var desc: CGFloat = 0
    var lead: CGFloat = 0
    _ = CTLineGetTypographicBounds(lines[i], &asc, &desc, &lead)
    let yFromTop = CGFloat(i) * lineHeight + macLineBaseline(asc, desc, lineHeight)
    ctx.textPosition = CGPoint(x: origins[i].x, y: bounds.height - yFromTop)
    CTLineDraw(lines[i], ctx)
  }
  return Data(bytes: ctx.data!, count: ctx.bytesPerRow * ctx.height)
}

@MainActor
private func checkAlphabeticEnd() {
  var paragraph = ExactSceneMeasureParagraph()
  paragraph.trim = SceneKernelTextBoxTrim.trimend.rawValue
  paragraph.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
  let rule: CGFloat = 160
  for (text, size, width, count) in [
    ("Daily goal", 28, 320 - 2 * 112, 2), ("74", 28, 96, 1),
    ("", 40, 160, 0), ("Daily goal", 40, 160, 2), ("Daily goal", 40, 240, 1),
    ("Daily မြန်မာ", 40, 130, 2),
  ] {
    paragraph.strut.size = Float(size)
    let bytes = Array(text.utf8)
    var run = ExactSceneMeasureRun()
    run.text_count = UInt32(bytes.count)
    run.style.size = paragraph.strut.size
    let view = SceneTextView(frame: NSRect(x: 0, y: 0, width: width, height: 140))
    view.wantsLayer = true
    for height: CGFloat? in [nil, 56] {
      paragraph.strut.line_height_set = height == nil ? 0 : 1
      paragraph.strut.line_height = Float(height ?? 0)
      var result = ExactSceneMetrics(width: -1, height: -1, baseline: -1)
      measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, Float(width), &result)
      if text.isEmpty {
        precondition(result.width == 0 && result.height == 0 && result.baseline == 0)
        continue
      }
      view.configure(
        text: text, font: .systemFont(ofSize: CGFloat(size)), lightInk: 0, darkInk: 0,
        hasInk: false,
        alignment: .center, decoration: 0, spacing: 0, lineHeight: height, clamp: 0,
        ellipsis: false, whitespace: 0)
      let label = view.label!
      view.setFrameSize(NSSize(width: CGFloat(width), height: CGFloat(result.height)))
      let (lines, origins) = view.textLines(label, view.readerText(label))
      precondition(origins.count == count)
      let top = 180 - 20 - CGFloat(result.height)
      let last = top + origins.last!.y
      precondition(abs(last - rule) < 0.01, "\(text) ends at \(last), rule at \(rule)")
      precondition(abs(CGFloat(result.baseline) - origins.first!.y) < 0.01)
      view.applyTextBox(ExactSceneTextStyle(trim: paragraph.trim, edge: paragraph.edge))
      view.updateLayer()
      let ink = view.trimInk!
      let depth = -CTLineGetImageBounds(lines[count - 1], nil).minY
      precondition(ink.contents != nil && ink.frame.height >= view.bounds.height + depth)
      view.applyTextBox(nil)
      view.updateLayer()
      precondition(ink.superlayer == nil && view.layer?.contents != nil)
    }
  }
}

/// Room goes between lines only, and every line keeps the height that it has without the room.
@MainActor
private func checkLineRoom() {
  let room: CGFloat = 4
  for (text, size, count) in [
    ("山", 13, 1), ("山\n川\n海", 13, 3), ("山\n川\n海", 28, 3), ("Daily goal", 40, 2),
  ] {
    let bytes = Array(text.utf8)
    var run = ExactSceneMeasureRun()
    run.text_count = UInt32(bytes.count)
    run.style.size = Float(size)
    let view = SceneTextView(frame: NSRect(x: 0, y: 0, width: 160, height: 300))
    view.wantsLayer = true
    let texts: [(Int, Bool, CGFloat?)] = [
      (0, false, nil), (2, false, nil), (0, true, nil), (0, false, 50), (2, false, 50),
      (0, true, 50),
    ]
    for (clamp, trim, line) in texts {
      func lines(_ height: CGFloat?) -> (ExactSceneMetrics, [CGFloat]) {
        var paragraph = ExactSceneMeasureParagraph()
        (paragraph.strut.size, paragraph.clamp, paragraph.whitespace) = (
          Float(size), UInt32(clamp), 3
        )
        paragraph.strut.line_height_set = height == nil ? 0 : 1
        paragraph.strut.line_height = Float(height ?? 0)
        if trim {
          paragraph.trim = SceneKernelTextBoxTrim.trimend.rawValue
          paragraph.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
        }
        var result = ExactSceneMetrics()
        measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, 160, &result)
        view.configure(
          text: text, font: .systemFont(ofSize: CGFloat(size)), lightInk: 0, darkInk: 0,
          hasInk: false,
          alignment: .left, decoration: 0, spacing: 0, lineHeight: height, clamp: clamp,
          ellipsis: false, whitespace: 3)
        view.setFrameSize(NSSize(width: 160, height: CGFloat(result.height)))
        let label = view.label!
        return (result, view.textLines(label, view.readerText(label)).1.map(\.y))
      }
      let bits = UInt32((line ?? 0) * 64) << 15 | UInt32(room * 64)
      let ((own, closed), (open, opened)) = (
        lines(line), lines(CGFloat(-Float(bitPattern: bits)))
      )
      let shown = clamp == 0 ? count : min(count, clamp)
      precondition(closed.count == shown && opened.count == shown, "\(text) has \(shown) lines")
      precondition(
        abs(CGFloat(open.height - own.height) - room * CGFloat(shown - 1)) < 0.01
          && open.baseline == own.baseline,
        "\(text) of \(size) is \(open.height) high with room, \(own.height) without")
      for i in 0..<shown {
        precondition(
          abs(opened[i] - closed[i] - room * CGFloat(i)) < 0.01,
          "line \(i) of \(text) is at \(opened[i]), without room at \(closed[i])")
      }
    }
  }
}

private final class BorderBox: SceneBoxView {
  private(set) var updates = 0

  override func updateLayer() {
    updates += 1
    super.updateLayer()
  }

  func displayBorder() {
    displayIfNeeded()
    // Complete the previous display before testing the next invalidation.
    CATransaction.flush()
  }
}

private func roundedBorder(_ width: Float, color: UInt32 = .max, radius: Float = 8)
  -> ExactScenePaint
{
  ExactScenePaint(
    top: width, right: width, bottom: width, left: width,
    top_light: color, right_light: color, bottom_light: color, left_light: color,
    top_dark: color, right_dark: color, bottom_dark: color, left_dark: color,
    top_left_x: radius, top_left_y: radius, top_right_x: radius, top_right_y: radius,
    bottom_right_x: radius, bottom_right_y: radius, bottom_left_x: radius, bottom_left_y: radius)
}

@MainActor
private func checkGlyphSelection(_ host: SessionView) {
  let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 220, height: 40))
  host.addSubview(scroll)
  defer { scroll.removeFromSuperview() }
  let label = MacGlyphTextView(frame: NSRect(x: 0, y: 0, width: 540, height: 160))
  scroll.documentView = label
  func show(_ text: String, in view: MacGlyphTextView) {
    view.apply(
      wire: makeWire(text, font: host.font), lightInk: 0x1111_11ff, darkInk: 0x1111_11ff,
      hasInk: true, host: host)
  }
  let sample = "Select this word"
  show(sample, in: label)
  func point(
    _ offset: Int, clicks: Int = 1, shift: Bool = false, drag: Bool = false,
    in view: MacGlyphTextView? = nil, y: CGFloat = 8
  ) {
    let target = view ?? label
    var x: CGFloat?
    target.decodedLines[0].visitSpans { span in
      if span.start == offset { x = clicks > 1 ? span.right - 0.1 : span.left + 0.1 }
    }
    let event = NSEvent.mouseEvent(
      with: drag ? .leftMouseDragged : .leftMouseDown,
      location: target.convert(NSPoint(x: x!, y: y), to: nil),
      modifierFlags: shift ? [.shift] : [], timestamp: 0,
      windowNumber: host.window!.windowNumber, context: nil, eventNumber: 1,
      clickCount: clicks, pressure: 0.5)!
    if drag { target.mouseDragged(with: event) } else { target.mouseDown(with: event) }
  }
  let storage = NSMutableAttributedString(string: sample)
  let selected = NSRange(location: 7, length: 4)
  let longer = NSAttributedString(string: sample + " now")
  precondition(
    replaceParagraph(longer, in: storage, keeping: selected, keepOnAppend: true) == selected)
  point(10, clicks: 2)
  point(4, shift: true)
  precondition(label.selectedRange == 4..<11, "a Shift-click dropped the selected word")
  point(10, clicks: 2)
  precondition(label.selectedRange == 7..<11, "double click selected the whole label")
  point(14, drag: true)
  precondition(label.selectedRange == 7..<16)
  point(2, drag: true)
  precondition(label.selectedRange == 0..<11)
  point(4, shift: true)
  precondition(label.selectedRange == 4..<11)
  point(14, shift: true)
  precondition(label.selectedRange == 11..<14)
  show(sample + " now", in: label)
  precondition(label.selectedRange == 11..<14)
  point(15, shift: true)
  precondition(label.selectedRange == 11..<15)
  show("Change this word", in: label)
  precondition(label.selectedRange == nil)

  for parts in [
    ["don't", "  ", "stop", "!"], ["file_name.txt", " ", "3.14"],
    ["Cafe\u{301}", " ", "naïve", " ", "한국어"],
  ] {
    show(parts.joined(), in: label)
    var start = 0
    for part in parts {
      let end = start + part.utf8.count
      point(start, clicks: 2)
      precondition(label.selectedRange == start..<end, part)
      start = end
    }
  }

  show("Cafe", in: label)
  point(2, clicks: 2)
  show("Cafe\u{301}", in: label)
  precondition(label.selectedRange == nil, "selection split a composed character")

  show("one\ntwo words\nthree", in: label)
  point(9, clicks: 3)
  precondition(label.selectedRange == 4..<13)
  point(1, drag: true)
  precondition(label.selectedRange == 0..<13)
  point(16, drag: true)
  precondition(label.selectedRange == 4..<19)

  let other = MacGlyphTextView(frame: label.frame)
  host.addSubview(other)
  defer { other.removeFromSuperview() }
  show(sample, in: other)
  point(1, in: other)
  point(5, shift: true)
  precondition(label.selectedRange == nil, "another label took the anchor")
  let before = scroll.contentView.bounds.minY
  point(8, drag: true, y: 70)
  precondition(scroll.contentView.bounds.minY > before, "drag did not scroll")
}

@MainActor
private func checkGlyphHits(_ host: SessionView, _ wire: String) {
  let row = SceneBoxView(nodeId: 2, frame: NSRect(x: 0, y: 0, width: 300, height: 24))
  host.addSubview(row)
  defer { row.removeFromSuperview() }
  let button = SceneBoxView(nodeId: 3, frame: row.bounds)
  button.isPressable = true
  row.addSubview(button)
  let overlay = SceneBoxView(nodeId: 4, frame: row.bounds)
  overlay.pointerEventsNone = true
  row.addSubview(overlay)
  let label = MacGlyphTextView(frame: NSRect(x: 0, y: 0, width: 200, height: 24))
  label.pointerEventsNone = true
  label.apply(wire: wire, lightInk: 0, darkInk: 0, hasInk: false, host: host)
  overlay.addSubview(label)
  let toggle = SceneBoxView(nodeId: 5, frame: NSRect(x: 276, y: 0, width: 24, height: 24))
  toggle.isPressable = true
  overlay.addSubview(toggle)

  let text = NSPoint(x: 6, y: 12)
  precondition(row.hitTest(NSPoint(x: 240, y: 12)) === button, "overlay intercepted blank space")
  precondition(row.hitTest(NSPoint(x: 288, y: 12)) === toggle, "overlay blocked its toggle")
  precondition(row.hitTest(text) === button, "glyph label intercepted the row press")
  label.pointerEventsNone = false
  precondition(row.hitTest(text) === label, "explicit auto blocked text selection")
  label.pointerEventsNone = true
  label.resetForRecycle(keeping: wire)
  precondition(row.hitTest(text) === label, "reused label kept pointer-events: none")
  overlay.pointerEventsNone = false
  overlay.isPressable = true
  precondition(row.hitTest(text) === overlay, "label intercepted its own control's press")
}

@available(macOS 26, *)
@MainActor private func checkChart(_ root: NSView) {
  let rect = NSMakeRect(20, 110, 310, 100)
  let chart = SceneBoxView(nodeId: 7, frame: rect)
  applyBoxEdges(chart, 10)
  root.addSubview(chart)
  let mirror = chart.subviews.first as! NSBackgroundExtensionView
  let content = chart.childContainer!
  let bar = NSButton(frame: NSMakeRect(0, 0, 90, 20))
  bar.setAccessibilityElement(true)
  content.addSubview(bar)
  for inset: CGFloat in [40, 15, 0] {
    bar.title = "\(Int(inset)) days"
    bar.setFrameSize(NSSize(width: 90 + inset, height: 20))
    root.additionalSafeAreaInsets = NSEdgeInsets(top: 0, left: inset, bottom: 0, right: 0)
    applyBoxEdges(chart, 10)
    root.layoutSubtreeIfNeeded()
    precondition(
      chart.frame == rect && chart.convert(content.bounds, from: content) == chart.bounds)
    precondition(mirror.frame == NSMakeRect(-inset, 0, rect.width + inset, rect.height))
    precondition(mirror.contentView === content.superview && content.subviews == [bar])
    precondition(!mirror.isAccessibilityElement() && !content.isAccessibilityElement())
    precondition(bar.isAccessibilityElement() && bar.hitTest(NSPoint(x: 89 + inset, y: 8)) === bar)
    precondition(boxEdgeFace(chart as NSView) === content.superview)
    let y = rect.minY + 8
    precondition(chart.hitTest(NSPoint(x: rect.minX + 89 + inset, y: y)) === bar)
    precondition(chart.hitTest(NSPoint(x: rect.minX - 5, y: y)) == nil, "the band took a hit")
  }
  chart.applyClip(ExactSceneClipRect(width: 310, height: 100))
  let clipped =
    chart.layer?.masksToBounds == false && chart.layer?.mask == nil
    && content.layer?.mask != nil
  chart.applyClip(nil)
  precondition(content.layer?.mask == nil)
  applyBoxEdges(chart, 0)
  precondition(mirror.superview == nil && bar.superview === chart && chart.childContainer == nil)
  precondition(!chart.translatesAutoresizingMaskIntoConstraints)
  bar.removeFromSuperview()
  let group = NSGlassEffectContainerView(frame: chart.bounds)
  let cards = chart.makeContent()
  cards.translatesAutoresizingMaskIntoConstraints = true
  group.contentView = cards
  chart.addSubview(group)
  chart.translatesAutoresizingMaskIntoConstraints = true
  applyBoxEdges(chart, 10)
  let second = chart.subviews.compactMap { $0 as? NSBackgroundExtensionView }.first!
  precondition(cards.isDescendant(of: group) && group.isDescendant(of: second), "group escaped")
  chart.resetForRecycle(newId: 8)
  let reset = second.superview == nil && chart.childContainer == nil
  applyBoxEdges(chart, 0)
  let sizing = chart.translatesAutoresizingMaskIntoConstraints
  chart.removeFromSuperview()
  precondition(
    clipped && reset && sizing, "inner clip \(clipped), reuse \(reset), sizing \(sizing)")
}

/// The paint of a box follows its extended face, and moves whole when the extension comes or goes.
@available(macOS 26, *)
@MainActor private func checkExtendedPaint(_ root: NSView) {
  var fill = ExactScenePaint()
  (fill.background_light, fill.background_dark) = (0xff00_00ff, 0xff00_00ff)
  var line = ExactScenePaint(bottom: 2)
  (line.bottom_light, line.bottom_dark) = (0x0000_ffff, 0x0000_ffff)
  let round = roundedBorder(2, color: 0x0000_ffff)
  func own(_ layer: CALayer) -> [CALayer] {
    (layer.sublayers ?? []).filter { !($0.delegate is NSView) }
  }
  for (name, paint) in [("fill", fill), ("line", line), ("round", round), ("gradient", nil)] {
    let chart = SceneBoxView(nodeId: 9)
    // AppKit draws only what is on screen, so take its part here.
    func draw() {
      guard chart.needsDisplay else { return }
      chart.needsDisplay = false
      chart.updateLayer()
    }
    func check(_ size: NSSize, _ step: String) {
      chart.setFrameSize(size)
      // A drawing can come before the constraints size the face.
      chart.updateLayer()
      root.layoutSubtreeIfNeeded()
      draw()
      let layer = chart.paintSurface.layer!
      let drawn = own(layer).first ?? layer
      let shown: Bool
      switch name {
      case "fill": shown = layer.backgroundColor != nil
      case "line":
        shown = own(layer).map(\.frame) == [NSMakeRect(0, size.height - 2, size.width, 2)]
      case "round":
        shown =
          drawn.bounds.size == size && drawn.borderWidth == 2 && drawn.cornerRadius == 8
          && drawn.cornerCurve == .continuous
      default:
        shown = own(layer).map(\.frame.size) == [size] && own(layer)[0] is CAGradientLayer
      }
      precondition(shown, "\(name) \(step): \(own(layer).map(\.frame)) for \(size)")
      if let content = chart.childContainer {
        precondition(content.frame == chart.bounds, "\(name) \(step): \(content.frame)")
      }
      if layer !== chart.layer {
        let left = chart.layer!
        precondition(
          own(left).isEmpty && left.backgroundColor == nil && left.borderWidth == 0
            && left.cornerRadius == 0, "\(name) \(step): the box kept its paint")
      }
    }
    chart.paint = paint
    if paint == nil { NativeGradient.configure(chart, Snapshot(), 9) }
    applyBoxEdges(chart, 8)
    root.addSubview(chart)
    draw()
    check(NSSize(width: 150, height: 40), "mount")
    check(NSSize(width: 210, height: 60), "resize")
    applyBoxEdges(chart, 0)
    check(NSSize(width: 210, height: 60), "stop")
    applyBoxEdges(chart, 8)
    check(NSSize(width: 210, height: 60), "start")
    chart.removeFromSuperview()
  }
}

@available(macOS 26, *)
@MainActor private func checkExtendedMoves(_ root: NSView) {
  let pages = [CGFloat(40), 15].map { inset in
    let page = NSViewController()
    page.view = NSView(frame: root.bounds)
    page.view.additionalSafeAreaInsets.left = inset
    root.addSubview(page.view)
    return page
  }
  let row = NSView(frame: root.bounds)
  let chart = SceneBoxView(nodeId: 9, frame: NSMakeRect(0, 0, 200, 60))
  let field = NSTextView(frame: NSMakeRect(0, 0, 90, 20))
  chart.addSubview(field)
  root.window!.makeFirstResponder(field)
  pages[0].view.addSubview(chart)
  root.window!.makeFirstResponder(field)
  precondition(root.window!.firstResponder === field)
  applyBoxEdges(chart, 8)
  precondition(root.window!.firstResponder === field, "starting the extension took the focus")
  func check(_ inset: CGFloat, _ step: String) {
    root.layoutSubtreeIfNeeded()
    let mirror = chart.subviews.first!
    precondition(
      mirror.frame == NSMakeRect(-inset, 0, 200 + inset, 60), "\(step): \(mirror.frame)")
  }
  check(40, "mount")
  pages[1].view.addSubview(chart)
  check(15, "box moved")
  pages[0].view.addSubview(row)
  row.addSubview(chart)
  check(40, "box moved into a row")
  pages[0].view.addSubview(chart)
  row.addSubview(chart)
  check(40, "box moved within the page")
  pages[1].view.addSubview(row)
  check(15, "row moved")
  // The old owner stays an ancestor.
  pages[1].view.addSubview(pages[0].view)
  pages[0].view.addSubview(row)
  check(55, "row moved into a nested page")
  pages[1].view.addSubview(row)
  check(15, "row moved out of a nested page")
  root.addSubview(pages[0].view)
  pages[0].view.additionalSafeAreaInsets.left = 15
  pages[0].view.addSubview(row)
  check(15, "row moved to a page with the same inset")
  pages[0].view.additionalSafeAreaInsets.left = 30
  check(30, "the new page changed its inset")
  let scroll = NSScrollView(frame: root.bounds)
  scroll.automaticallyAdjustsContentInsets = false
  scroll.additionalSafeAreaInsets.left = 25
  let page = NSView(frame: root.bounds)
  scroll.documentView = page
  pages[1].view.addSubview(scroll)
  page.addSubview(row)
  check(scroll.safeAreaInsets.left, "row moved into a scroller")
  root.window!.makeFirstResponder(field)
  chart.resetForRecycle(newId: 10)
  precondition(field.superview === chart)
  precondition(root.window!.firstResponder === field, "recycling took the focus")
  applyBoxEdges(chart, 8)
  precondition(root.window!.firstResponder === field, "the next row took the focus")
  for page in pages { page.view.removeFromSuperview() }
}

@MainActor
private func checkIdleLayerParity() {
  _ = NSApplication.shared
  checkAlphabeticEnd()
  checkLineRoom()
  checkMixedLines()
  let rect = NSRect(x: 0, y: 0, width: 640, height: 240)
  let window = ParityWindow(
    contentRect: rect, styleMask: .borderless, backing: .buffered, defer: false)
  window.colorSpace = .sRGB
  let host = SessionView(frame: rect)
  host.wantsLayer = true
  window.contentView = host
  checkLineInk(host)
  if #available(macOS 26, *) {
    checkChart(host)
    host.additionalSafeAreaInsets = NSEdgeInsets()
    checkExtendedPaint(host)
    checkExtendedMoves(host)
  }

  let swatch = SceneBoxView(nodeId: 10, frame: rect)
  let drawing = SceneVectorView(frame: NSRect(x: 0, y: 0, width: 80, height: 80))
  host.addSubview(swatch)
  host.addSubview(drawing)
  let colourStore = MacVectorStore(data: systemDrawing)
  drawing.configure(
    site: systemDrawing.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 4, as: UInt32.self) },
    store: colourStore, currentLight: 0, currentDark: 0, hasCurrent: true, label: ""
  ) { _, _, _ in nil }
  func shape(_ layer: CALayer) -> CAShapeLayer? {
    if let ink = layer as? CAShapeLayer { return ink }
    return layer.sublayers?.compactMap(shape).first
  }
  for name: NSAppearance.Name in [
    .aqua, .accessibilityHighContrastAqua, .darkAqua, .accessibilityHighContrastDarkAqua,
  ] {
    let appearance = NSAppearance(named: name)!
    host.appearance = appearance
    swatch.paint = ExactScenePaint(background_light: 25 << 8)
    swatch.updateLayer()
    drawing.drawLayers()
    appearance.performAsCurrentDrawingAppearance {
      precondition(swatch.layer?.backgroundColor == NSColor.underPageBackgroundColor.cgColor)
      precondition(shape(drawing.layer!)?.fillColor == NSColor.secondaryLabelColor.cgColor)
    }
    swatch.paint = ExactScenePaint(background_light: 0xffff_ffff, background_dark: 0x1c1c_1eff)
    swatch.updateLayer()
    let literal: UInt32 = macAppearanceIsDark(appearance) ? 0x1c1c_1eff : 0xffff_ffff
    precondition(swatch.layer?.backgroundColor == packedCGColor(literal))
  }
  host.appearance = nil
  drawing.removeFromSuperview()
  swatch.removeFromSuperview()

  let panel = SceneBoxView(nodeId: 1, frame: rect)
  panel.isFocusableNode = true
  host.addSubview(panel)
  host.views[1] = panel

  let font = host.font
  let label = SceneTextView(frame: NSRect(x: 0, y: 0, width: 520, height: 24))
  label.configure(
    text: "Inbox #42", font: font, lightInk: 0x1122_33ff, darkInk: 0xeeff_ddff, hasInk: true,
    alignment: .natural, decoration: 0, spacing: 0, lineHeight: 24, clamp: 1, ellipsis: true,
    whitespace: 0)
  panel.addSubview(label)

  let unicodeLabel = SceneTextView(frame: NSRect(x: 0, y: 28, width: 520, height: 24))
  unicodeLabel.configure(
    text: "Status ✓", font: font, lightInk: 0x1122_33ff, darkInk: 0xeeff_ddff, hasInk: true,
    alignment: .natural, decoration: 0, spacing: 0, lineHeight: 24, clamp: 1, ellipsis: false,
    whitespace: 0)
  panel.addSubview(unicodeLabel)

  let wrapped = "Incoming Correspondence"
  let wrappedLabel = SceneTextView(frame: NSRect(x: 0, y: 156, width: 140, height: 40))
  wrappedLabel.configure(
    text: wrapped, font: font, lightInk: 0x1122_33ff,
    darkInk: 0xeeff_ddff, hasInk: true, alignment: .natural, decoration: 0, spacing: 0,
    lineHeight: 20, clamp: 2, ellipsis: true, whitespace: 0)
  panel.addSubview(wrappedLabel)

  let padded = SceneTextView(frame: NSRect(x: 0, y: 0, width: 240, height: 64))
  func origins(_ insets: NSEdgeInsets, painted: Bool) -> [CGPoint] {
    padded.configure(
      text: wrapped, font: font, lightInk: 0, darkInk: 0, hasInk: false,
      alignment: .left, decoration: 0, spacing: 0, lineHeight: 20, clamp: 0, ellipsis: false,
      whitespace: 0, paint: painted ? ExactScenePaint() : nil, insets: insets)
    let value = padded.label!
    return padded.textLines(value, padded.readerText(value)).1
  }
  let plain = origins(NSEdgeInsets(), painted: false)
  let edges = NSEdgeInsets(top: 7, left: 16, bottom: 3, right: 84)
  let reference = wrappedLabel.label!
  let expected = wrappedLabel.textLines(reference, wrappedLabel.readerText(reference)).1.map {
    CGPoint(x: $0.x + edges.left, y: $0.y + edges.top)
  }
  precondition(plain.count == 1 && expected.count == 2)
  precondition(origins(edges, painted: false) == expected, "text ignored its content box")
  precondition(origins(edges, painted: true) == expected, "paint moved padded text")
  precondition(origins(NSEdgeInsets(), painted: false) == plain, "text kept stale insets")

  let shaped = MacGlyphTextView(frame: .zero)
  shaped.wantsLayer = true
  let stroke = shaped.layer!
  stroke.contentsScale = 2
  let hairline = roundedBorder(0.5, radius: 3)
  shaped.applySurfacePaint(hairline, dark: false, clampRadius: true)
  precondition(stroke.borderWidth == 0.5, "lost paint before layout")
  shaped.setFrameSize(NSSize(width: 24, height: 20))
  window.scale = 1
  panel.addSubview(shaped)
  precondition(
    stroke.borderWidth == 1 && stroke.cornerRadius == 3 && stroke.cornerCurve == .continuous)
  window.scale = 2
  shaped.viewDidChangeBackingProperties()
  precondition(stroke.borderWidth == 0.5)
  var side = roundedBorder(0, radius: 0)
  side.top = 0.5
  shaped.applySurfacePaint(side, dark: false)
  shaped.setFrameSize(NSSize(width: 32, height: 20))
  shaped.layoutSubtreeIfNeeded()
  precondition(stroke.sublayers?.last?.frame.width == 32, "stale glyph border after resize")
  shaped.removeFromSuperview()

  let reused = SceneTextView(frame: NSMakeRect(0, 0, 10, 10))
  reused.wantsLayer = true
  reused.applySurfacePaint(roundedBorder(6, radius: 0), dark: false)
  precondition(reused.layer?.borderWidth == 6, "shrank a wide authored border")
  reused.setFrameSize(.zero)
  reused.applySurfacePaint(hairline, dark: false)
  precondition(reused.layer?.borderWidth == 0.5, "kept the previous width")
  reused.setFrameSize(NSSize(width: 24, height: 20))
  reused.layoutSubtreeIfNeeded()
  precondition(reused.layer?.cornerCurve == .continuous, "kept the curve of the empty bounds")

  let glyph = MacGlyphTextView(frame: NSRect(x: 0, y: 56, width: 520, height: 24))
  let wire = makeWire("Cafe\u{301} — shaped label", font: font)
  checkGlyphHits(host, wire)
  checkGlyphSelection(host)
  glyph.apply(wire: wire, lightInk: 0x1122_33ff, darkInk: 0xeeff_ddff, hasInk: true, host: host)
  panel.addSubview(glyph)
  precondition(glyph.wantsUpdateLayer, "MacGlyphTextView must use wantsUpdateLayer")

  let first = glyph.accessibilityFrame(for: NSRange(location: 0, length: 1))
  let last = glyph.accessibilityFrame(for: NSRange(location: 15, length: 5))
  precondition(first.width > 0 && first.maxX < last.minX && last.width > first.width)
  precondition(glyph.accessibilityFrame(for: NSRange(location: 20, length: 1)).isEmpty)
  // The letter and its accent are separate clusters of one character.
  let letter = NSRange(location: 3, length: 1)
  let letterRect = glyph.accessibilityFrame(for: letter)
  precondition(
    glyph.accessibilityRange(for: NSPoint(x: letterRect.minX + 0.5, y: letterRect.midY)) == letter)
  let dash = NSRange(location: 6, length: 1)
  let dashRect = glyph.accessibilityFrame(for: dash)
  for x in [dashRect.minX + 0.1, dashRect.maxX - 0.1] {
    precondition(glyph.accessibilityRange(for: NSPoint(x: x, y: dashRect.midY)) == dash)
  }
  precondition(
    glyph.accessibilityRange(for: NSPoint(x: dashRect.midX, y: dashRect.maxY + 1)).location
      == NSNotFound)

  let store = MacVectorStore(data: Data())
  store.installParityIcon()
  let icon = SceneVectorView(frame: NSRect(x: 0, y: 88, width: 20, height: 20))
  icon.configure(
    site: 1, store: store, currentLight: 0x2244_88ff, currentDark: 0x88aa_ffff, hasCurrent: false,
    label: "Status icon"
  ) { _, _, _ in nil }
  panel.addSubview(icon)

  let box = BorderBox(nodeId: 3, frame: NSRect(x: 0, y: 120, width: 120, height: 32))
  let emptyRounded = roundedBorder(0, color: 0)
  box.paint = emptyRounded
  panel.addSubview(box)
  let backing = box.layer!
  box.updateLayer()
  precondition(
    backing.sublayers?.isEmpty != false && backing.borderWidth == 0,
    "paintless rounded box acquired a fill or border")

  // The last glyph can extend past its advance even when no text follows it.
  var slant = CGAffineTransform(a: 1, b: 0, c: 1.3, d: 1, tx: 0, ty: 0)
  host.font = CTFontCreateCopyWithAttributes(font, 48, &slant, nil)
  let overhang = MacGlyphTextView(frame: NSMakeRect(0, 0, 240, 100))
  panel.addSubview(overhang)
  overhang.apply(
    wire: makeWire("K", font: host.font), lightInk: 0, darkInk: 0, hasInk: false, host: host)
  let srgb = NSColorSpace.sRGB.cgColorSpace!
  final class FocusMask: SceneControlView {
    override func draw(_ dirtyRect: NSRect) { drawFocusRingMask() }
  }
  let mask = FocusMask(nodeId: 4, frame: NSMakeRect(0, 0, 16, 16))
  mask.paint = emptyRounded
  let rgba = pixels(mask, scale: 2, space: srgb, direct: true)
  func alpha(_ x: Int, _ y: Int) -> UInt8 { rgba[(y * 32 + x) * 4 + 3] }
  precondition(alpha(3, 3) == 0 && alpha(16, 3) == 255, "expected a circular focus mask")
  for scale: CGFloat in [1, 2] {
    window.scale = scale
    overhang.updateLayer()
    let full = pixels(overhang, scale: scale, space: srgb, direct: true)
    precondition(full.contains { $0 != 0 })
    precondition(pixels(overhang, scale: scale, space: srgb) == full, "clipped overhang")
  }
  overhang.removeFromSuperview()
  host.font = font

  box.paint = roundedBorder(0.5)
  for clipped in [true, false] {
    box.applyClip(clipped ? ExactSceneClipRect(width: 120, height: 32) : nil)
    box.needsDisplay = true
    for scale: CGFloat in [2, 1, 2] {
      window.scale = scale
      box.viewDidChangeBackingProperties()
      box.displayBorder()
      let stroke = clipped ? backing : box.fillLayer
      precondition(stroke?.borderWidth == 1 / scale, "stale border at \(scale)×, clip \(clipped)")
    }
  }

  for paint in [roundedBorder(1), roundedBorder(0.5, color: 0x1122_3300)] {
    window.scale = 2
    box.paint = paint
    box.needsDisplay = true
    box.displayBorder()
    let updates = box.updates
    window.scale = 1
    box.viewDidChangeBackingProperties()
    box.displayBorder()
    precondition(box.updates == updates, "repainted unchanged \(paint.top)pt border")
  }

  // A full pixel on each side would leave no stroke path in a one-pixel box.
  let size = box.frame.size
  window.scale = 2
  box.paint = roundedBorder(0.5, radius: 0.5)
  box.needsDisplay = true
  box.displayBorder()
  box.setFrameSize(NSSize(width: 1, height: 1))
  box.layoutSubtreeIfNeeded()
  box.displayBorder()
  window.scale = 1
  box.viewDidChangeBackingProperties()
  box.displayBorder()
  precondition(pixels(box, scale: 1, space: srgb)[3] > 0, "lost one-pixel box")
  box.setFrameSize(NSSize(width: 0.5, height: 0.5))
  window.scale = 0.25
  box.viewDidChangeBackingProperties()
  box.layoutSubtreeIfNeeded()
  box.displayBorder()
  precondition(box.fillLayer?.borderWidth == 0.25, "border exceeds half the zoomed box")
  window.scale = 1
  box.viewDidChangeBackingProperties()
  box.setFrameSize(size)
  box.layoutSubtreeIfNeeded()
  box.displayBorder()
  precondition(box.fillLayer?.borderWidth == 1, "stale width after growing")

  box.paint = roundedBorder(0.5)
  box.needsDisplay = true
  for profile: NSColorSpace in [.sRGB, .displayP3] {
    window.colorSpace = profile
    let space = profile.cgColorSpace!
    for scale: CGFloat in [1, 2] {
      window.scale = scale
      for v: NSView in [box, label, unicodeLabel, wrappedLabel, glyph, icon] {
        v.viewDidChangeBackingProperties()
      }
      for name: NSAppearance.Name in [.aqua, .darkAqua] {
        host.appearance = NSAppearance(named: name)
        label.updateLayer()
        unicodeLabel.updateLayer()
        wrappedLabel.updateLayer()
        glyph.updateLayer()
        icon.repaint()

        box.displayBorder()
        let stroke = pixels(box, scale: scale, space: space)
        let w = Int(box.bounds.width * scale)
        let h = Int(box.bounds.height * scale)
        for (x, y) in [(w / 2, 0), (w / 2, h - 1), (0, h / 2), (w - 1, h / 2)] {
          precondition(stroke[(y * w + x) * 4 + 3] == 255, "faint edge at (\(x), \(y)), \(scale)×")
        }
        precondition(box.fillLayer?.borderWidth == 1 / scale, "wrong rounded border width")

        let fullW = Int(ceil(520 * scale))
        let labelImg = label.layer!.contents as! CGImage
        let unicodeImg = unicodeLabel.layer!.contents as! CGImage
        let wrappedImg = wrappedLabel.layer!.contents as! CGImage
        let glyphImg = glyph.layer!.contents as! CGImage

        precondition(labelImg.colorSpace == space, "SceneTextView missed window colorSpace")
        precondition(glyphImg.colorSpace == space, "MacGlyphTextView missed window colorSpace")
        precondition(labelImg.width < fullW / 2, "short ASCII SceneTextView was not width-cropped")
        precondition(unicodeImg.width == fullW, "non-ASCII SceneTextView must preserve full width")
        precondition(
          wrappedImg.width < Int(ceil(wrappedLabel.bounds.width * scale)),
          "wrapped ASCII was not cropped")
        precondition(glyphImg.width < fullW / 2, "short MacGlyphTextView was not width-cropped")

        let inkHex: UInt32 = name == .darkAqua ? 0xeeff_ddff : 0x1122_33ff
        let labelLayerRGBA = pixels(label, scale: scale, space: space)
        let labelRefRGBA = renderUncroppedTextRGBA(
          "Inbox #42", font: font, ink: inkHex, lineHeight: 24, bounds: label.bounds, scale: scale,
          space: space, expectedLines: 1)
        precondition(labelLayerRGBA.contains { $0 != 0 }, "empty SceneTextView render")
        precondition(labelLayerRGBA == labelRefRGBA, "cropped SceneTextView RGBA mismatch")

        let wrappedLayerRGBA = pixels(wrappedLabel, scale: scale, space: space)
        let wrappedRefRGBA = renderUncroppedTextRGBA(
          wrapped, font: font, ink: inkHex, lineHeight: 20,
          bounds: wrappedLabel.bounds, scale: scale, space: space, expectedLines: 2)
        precondition(wrappedLayerRGBA == wrappedRefRGBA, "wrapped SceneTextView RGBA mismatch")

        let layerPixels = pixels(glyph, scale: scale, space: space)
        let directPixels = pixels(glyph, scale: scale, space: space, direct: true)
        precondition(layerPixels.contains { $0 != 0 }, "empty MacGlyphTextView render")
        precondition(layerPixels == directPixels, "MacGlyphTextView layer/draw RGBA mismatch")

        var chip = emptyRounded
        chip.background_light = 0x1818_1b1a
        chip.background_dark = 0xf5f5_f51a
        (chip.bottom, chip.bottom_light, chip.bottom_dark) = (2, 0x1122_33ff, 0xeeff_ddff)
        glyph.apply(
          wire: wire, lightInk: 0x1122_33ff, darkInk: 0xeeff_ddff, hasInk: true, host: host,
          paint: chip)
        glyph.updateLayer()
        let fill = name == .darkAqua ? chip.background_dark : chip.background_light
        precondition(macCGColorMatchesRGBA(glyph.layer!.backgroundColor, fill))
        precondition(glyph.layer!.cornerRadius == 8 && glyph.edgeLayers != nil)
        precondition((glyph.layer!.contents as! CGImage) === glyphImg)
        glyph.resetForRecycle(keeping: wire)
        precondition(
          glyph.layer!.backgroundColor == nil && glyph.layer!.cornerRadius == 0
            && glyph.edgeLayers == nil)
        glyph.selectAll(nil)
        glyph.updateLayer()
        precondition((glyph.layer!.contents as! CGImage).width == fullW)
        let selLayer = pixels(glyph, scale: scale, space: space)
        let selDirect = pixels(glyph, scale: scale, space: space, direct: true)
        precondition(selLayer != layerPixels, "selection highlight missing")
        precondition(selLayer == selDirect, "selected MacGlyphTextView layer/draw RGBA mismatch")
        // Look at the ground between glyphs. Opaque ink must stay opaque.
        let background = stride(from: 3, to: selLayer.count, by: 4).filter {
          layerPixels[$0] == 0 && selLayer[$0] != 0
        }
        precondition(
          !background.isEmpty && background.allSatisfy { selLayer[$0] < 255 },
          "the selection hid the background")
        if profile == .sRGB {
          let pixel = background.max { selLayer[$0] < selLayer[$1] }!
          let alpha = Int(selLayer[pixel])
          precondition(name == .darkAqua ? alpha == 204 : (153...204).contains(alpha))
          host.appearance!.performAsCurrentDrawingAppearance {
            let tint = NSColor.selectedTextBackgroundColor.usingColorSpace(.sRGB)!
            for (i, component) in [tint.blueComponent, tint.greenComponent, tint.redComponent]
              .enumerated()
            {
              let expected =
                name == .darkAqua ? component * 204 : max(0, component * 255 - CGFloat(255 - alpha))
              precondition(abs(Int(selLayer[pixel - 3 + i]) - Int(expected.rounded())) <= 1)
            }
          }
        }
        for byte in stride(from: 3, to: selLayer.count, by: 4) where layerPixels[byte] == 255 {
          precondition(selLayer[(byte - 3)...byte] == layerPixels[(byte - 3)...byte])
        }
        host.views[17] = glyph
        glyph.textMark.bind(17)
        let marking: any ExactTextMark = glyph
        let all = NSRange(location: 0, length: glyph.sourceText.utf16.count)
        marking.markText(all)
        glyph.updateLayer()
        precondition(
          glyph.selectedRange != nil && pixels(glyph, scale: scale, space: space) == selLayer)
        marking.markText((glyph.sourceText as NSString).range(of: "label"))
        glyph.updateLayer()
        precondition(
          pixels(glyph, scale: scale, space: space) == selLayer, "an overlap was filled twice")
        marking.markText(NSRange())
        precondition(glyph.selectedRange != nil)
        glyph.resetForRecycle(keeping: wire)
        glyph.textMark.bind(17)
        host.snapshot!.selectable = 0
        marking.markText(all)
        precondition(glyph.textMark.range == nil)
        host.snapshot!.selectable = 1
        marking.markText(all)
        glyph.updateLayer()
        precondition(
          glyph.selectedRange == nil && pixels(glyph, scale: scale, space: space) == selLayer)
        marking.markText(NSRange(location: NSNotFound, length: 1))
        glyph.updateLayer()
        precondition(pixels(glyph, scale: scale, space: space) == selLayer)
        let suffix = (glyph.sourceText as NSString).range(of: "label")
        marking.markText(suffix)
        glyph.updateLayer()
        let partial = pixels(glyph, scale: scale, space: space)
        precondition(partial != layerPixels && partial != selLayer)
        host.blocked = true
        marking.markText(all)
        precondition(glyph.document.text(in: glyph.textMark.range) == "label")
        marking.markText(NSRange())
        host.blocked = false
        glyph.updateLayer()
        precondition(pixels(glyph, scale: scale, space: space) == layerPixels)
        marking.markText(all)
        glyph.apply(
          wire: makeWire("Next", font: font), lightInk: 0, darkInk: 0, hasInk: false, host: host)
        precondition(glyph.textMark.range == nil)
        glyph.apply(
          wire: wire, lightInk: 0x1122_33ff, darkInk: 0xeeff_ddff, hasInk: true, host: host)
        glyph.textMark.bind(17)
        marking.markText(all)
        glyph.resetForRecycle(keeping: wire)
        glyph.updateLayer()
        precondition(pixels(glyph, scale: scale, space: space) == layerPixels)
      }
    }
  }

  window.colorSpace = .sRGB
  window.scale = 2
  host.appearance = NSAppearance(named: .aqua)
  for v: NSView in [label, unicodeLabel, glyph, icon] { v.viewDidChangeBackingProperties() }
  label.updateLayer()
  glyph.updateLayer()
  icon.repaint()

  let button = MacButtonFace(frame: NSMakeRect(0, 180, 96, 32))
  button.cell.title = "Show"
  panel.addSubview(button)
  button.updateLayer()
  let buttonBefore = pixels(button, scale: 2, space: srgb)
  precondition(buttonBefore.contains { $0 != 0 })
  let labelBefore = pixels(label, scale: 2, space: srgb)
  let glyphBefore = pixels(glyph, scale: 2, space: srgb)
  let iconBefore = pixels(icon, scale: 2, space: srgb)
  precondition(labelBefore.contains { $0 != 0 } && glyphBefore.contains { $0 != 0 })
  precondition(iconBefore.contains { $0 != 0 })
  precondition(panel.canBecomeKeyView && window.makeFirstResponder(panel))

  panel.isHidden = true
  precondition(label.layer?.contents == nil && glyph.layer?.contents == nil)
  // Snapshot capture can request layer updates under a hidden panel.
  button.updateLayer()
  precondition(button.layer?.contents == nil && button.bitmap == nil, "hidden button kept bitmap")
  label.updateLayer()
  glyph.updateLayer()
  icon.repaint()
  precondition(label.layer?.contents == nil && label.bitmap == nil, "hidden label kept bitmap")
  precondition(glyph.layer?.contents == nil && glyph.bitmap == nil, "hidden glyph kept bitmap")
  precondition(
    icon.layer?.contents == nil && icon.layer?.sublayers?.isEmpty != false,
    "hidden vector kept backing")
  precondition(!panel.canBecomeKeyView, "hidden box remained focusable")
  precondition(
    label.accessibilityLabel() == "Inbox #42" && label.accessibilityRole() == .staticText)
  precondition(
    glyph.accessibilityLabel() == "Cafe\u{301} — shaped label" && !glyph.decodedLines.isEmpty)
  precondition(!label.acceptsFirstResponder && !glyph.acceptsFirstResponder)

  let lateLabel = SceneTextView(frame: NSRect(x: 0, y: 160, width: 300, height: 22))
  lateLabel.configure(
    text: "Born hidden", font: font, lightInk: 0x1111_11ff, darkInk: 0xeeee_eeff, hasInk: true,
    alignment: .natural, decoration: 0, spacing: 0, lineHeight: 22, clamp: 1, ellipsis: false,
    whitespace: 0)
  panel.addSubview(lateLabel)
  lateLabel.updateLayer()
  precondition(lateLabel.layer?.contents == nil, "view inside hidden panel allocated bitmap")

  panel.isHidden = false
  precondition(label.layer!.needsDisplay() && glyph.layer!.needsDisplay())
  precondition(lateLabel.layer!.needsDisplay())
  label.updateLayer()
  glyph.updateLayer()
  lateLabel.updateLayer()
  button.updateLayer()
  precondition(pixels(button, scale: 2, space: srgb) == buttonBefore, "button hide/show diff")
  precondition(pixels(label, scale: 2, space: srgb) == labelBefore, "label hide/show diff")
  precondition(pixels(glyph, scale: 2, space: srgb) == glyphBefore, "glyph hide/show diff")
  precondition(pixels(icon, scale: 2, space: srgb) == iconBefore, "vector hide/show diff")
  precondition(lateLabel.layer?.contents != nil, "late hidden label failed to draw on unhide")
  precondition(panel.canBecomeKeyView && window.makeFirstResponder(panel))

  // A zero-sized view can miss the display pass entirely.
  for view: NSView in [label, glyph, icon] {
    let size = view.frame.size
    view.setFrameSize(.zero)
    view.layout()
    if let text = view as? SceneBitmapView {
      precondition(
        text.layer?.contents == nil && text.bitmap == nil, "collapsed text kept bitmap")
    } else {
      precondition(
        icon.layer?.contents == nil && icon.layer?.sublayers?.isEmpty != false,
        "collapsed vector kept shapes")
    }
    view.setFrameSize(size)
    view.layout()
    view.displayIfNeeded()
  }
  CATransaction.flush()
  precondition(pixels(label, scale: 2, space: srgb) == labelBefore)
  precondition(pixels(glyph, scale: 2, space: srgb) == glyphBefore)
  precondition(pixels(icon, scale: 2, space: srgb) == iconBefore)
}

@MainActor private func checkContrastChange() {
  _ = NSApplication.shared
  let rect = NSRect(x: 0, y: 0, width: 80, height: 40)
  let box = SceneBoxView(nodeId: 1, frame: rect)
  let label = SceneTextView(frame: rect)
  let paint = ExactScenePaint(background_light: 25 << 8)
  for view in [box as NSView, label] {
    view.wantsLayer = true
    view.appearance = NSAppearance(named: .aqua)
  }
  box.paint = paint
  box.updateLayer()
  label.applySurfacePaint(paint, dark: false)
  // Some palettes return identical swatches at both contrasts. Mark the old pixels.
  for view in [box as NSView, label] {
    view.layer!.backgroundColor = NSColor.red.cgColor
    view.appearance = NSAppearance(named: .accessibilityHighContrastAqua)
    if view === box { box.updateLayer() }
    view.appearance!.performAsCurrentDrawingAppearance {
      precondition(view.layer?.backgroundColor == NSColor.underPageBackgroundColor.cgColor)
    }
  }
  label.applySurfacePaint(ExactScenePaint(background_light: 0xff00_00ff), dark: false)
  label.appearance = NSAppearance(named: .aqua)
  precondition(label.layer?.backgroundColor == packedCGColor(0xff00_00ff))
}

@MainActor private func checkLineInk(_ host: SessionView) {
  // Admit the whole paragraph on the first draw.
  host.textImages = MacRowImages(small: 512 << 10, maxCost: 512 << 10)
  defer { host.textImages = nil }
  let scene = Snapshot()
  let label = SceneTextView(frame: NSRect(x: 0, y: 0, width: 150, height: 120))
  host.addSubview(label)
  defer { label.removeFromSuperview() }
  checkOffsets(host, scene, label)
  let underline = ExactTextLineInk()
  let strike = ExactTextLineInk(
    underline_light: underline.through_light, underline_dark: underline.through_dark,
    through_light: underline.underline_light, through_dark: underline.underline_dark)
  for lines in [underline, strike] {
    withUnsafePointer(to: lines) { row in
      scene.raw = row
      precondition(withLineInks([], Revision(raw: row)) == [1])
      scene.runs = [("Sale ", .systemFont(ofSize: 20)), ("today", .systemFont(ofSize: 20))]
      var fonts = MacUpdateFonts()
      let inline = MacInlineRuns(host, scene, 0, "", &fonts)
      for dark in [false, true] {
        let paragraph = inline.attributed(.default, NSColor.black, dark)!
        let first = paragraph.attributes(at: 0, effectiveRange: nil)
        let last = paragraph.attributes(at: 5, effectiveRange: nil)
        let under = dark ? lines.underline_dark : lines.underline_light
        let through = dark ? lines.through_dark : lines.through_light
        precondition(first[.underlineColor] as? NSColor == packedNSColor(under))
        precondition(first[.strikethroughColor] as? NSColor == packedNSColor(through))
        precondition(last[.underlineColor] == nil && last[.strikethroughColor] == nil)
      }
      for (dark, coloured) in [(false, true), (true, true), (true, false)] {
        label.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        let ink = TextLineInk(scene, coloured ? 1 : 2)
        label.configure(
          text: "One two three four five six seven eight", font: .systemFont(ofSize: 20),
          lightInk: 255, darkInk: 255, hasInk: true, alignment: .natural, decoration: 3,
          spacing: 0, lineHeight: 26, clamp: 0, ellipsis: false, whitespace: 0, lineInk: ink)
        label.updateLayer()
        let image = label.layer!.contents as! CGImage
        label.clearDisplay()
        label.updateLayer()
        precondition(
          label.layer!.contents as! CGImage === image, "the second draw must hit the cache")
        let data = pixels(label, scale: 2, space: CGColorSpace(name: CGColorSpace.sRGB)!)
        var red = 0
        var green = 0
        var blue = 0
        var black = 0
        for i in stride(from: 0, to: data.count, by: 4) {
          let (b, g, r) = (Int(data[i]), Int(data[i + 1]), Int(data[i + 2]))
          if r > max(b, g) + 60 { red += 1 }
          if g > max(r, b) + 60 { green += 1 }
          if b > max(r, g) + 60 { blue += 1 }
          if data[i + 3] > 128 && max(r, g, b) < 100 { black += 1 }
        }
        precondition(black > 0 && (red > 0) == coloured)
        precondition(
          (green > 0) == (coloured && !dark) && (blue > 0) == (coloured && dark),
          "dark=\(dark) coloured=\(coloured) green=\(green) blue=\(blue)")
      }
    }
  }
}
