import AppKit

/// The background of an inline element, which the runs inside it carry.
struct MacInlinePill: Hashable {
  let id, light, dark: UInt32
  let radius: Float

  @MainActor init?(_ snapshot: Snapshot, _ id: UInt32) {
    guard let paint: ExactScenePaint = snapshot.row(id, .paint),
      (paint.background_light | paint.background_dark) & 255 != 0
    else { return nil }
    (self.id, light, dark) = (id, paint.background_light, paint.background_dark)
    radius = Float(MacBoxBorder(p: paint, dark: false).maxRadius)
  }
}

// Without pills this type is empty, so a run stores, compares and hashes nothing for it.
typealias MacRunPill = MacInlinePill?

@MainActor func macRunPill(_ snapshot: Snapshot, _ id: UInt32, in outer: MacRunPill) -> MacRunPill {
  MacInlinePill(snapshot, id) ?? outer
}

func macPillRun(_ pill: MacRunPill, _ font: NSFont) -> Any? { pill.map { MacPillRun($0, font) } }

/// What a run's glyphs carry to the painter. A fallback font does not change the pill's height.
final class MacPillRun: NSObject {
  static let key = NSAttributedString.Key("MacInlinePill")
  let pill: MacInlinePill
  let font: NSFont
  init(_ pill: MacInlinePill, _ font: NSFont) { (self.pill, self.font) = (pill, font) }
  // A reader keeps its text, and the selection in it, while the attributes compare equal.
  override var hash: Int { pill.hashValue }
  override func isEqual(_ other: Any?) -> Bool {
    (other as? MacPillRun).map { $0.pill == pill && $0.font == font } ?? false
  }
}

extension SceneTextView {
  /// Fills each pill around its font's ascent and descent, as CSS sizes the content area of an
  /// inline box. Leading and the white space at the end of a wrapped line stay clear.
  func drawPills(
    _ label: MacLabel, _ text: NSAttributedString, _ lines: [CTLine], _ origins: [CGPoint],
    shortened: Bool, height: CGFloat, dark: Bool, in context: CGContext
  ) {
    var parts: [(pill: MacInlinePill, line: Int, rect: CGRect, rtl: Bool)] = []
    func add(_ run: MacPillRun, _ line: Int, _ left: CGFloat, _ right: CGFloat, _ rtl: Bool) {
      let (ascent, descent) = (run.font.ascender, -run.font.descender)
      let rect = CGRect(
        x: left, y: height - origins[line].y - descent, width: right - left,
        height: ascent + descent)
      // One element has one box in a line, as tall as its tallest run. Text in the other direction
      // can stand between two parts of it.
      if let last = parts.last, last.pill.id == run.pill.id, last.line == line,
        last.rect.insetBy(dx: -0.5, dy: 0).intersects(rect)
      {
        parts[parts.count - 1].rect = last.rect.union(rect)
      } else {
        parts.append((run.pill, line, rect, rtl))
      }
    }
    // The end of the visible text.
    var visible = text.length
    if origins.count < lines.count, let last = origins.indices.last {
      let range = CTLineGetStringRange(lines[last])
      visible = range.location + range.length
    }
    for (i, origin) in origins.enumerated() {
      if shortened, i == origins.count - 1 {
        visible = shortenedRuns(text, lines, i, label, MacPillRun.key) { x, attrs, rtl in
          if let run = attrs[MacPillRun.key] as? MacPillRun {
            add(run, i, x.lowerBound, x.upperBound, rtl)
          }
        }
        continue
      }
      let end = Self.shownEnd(lines[i], text.string as NSString)
      for run in CTLineGetGlyphRuns(lines[i]) as! [CTRun] {
        guard let pill = (CTRunGetAttributes(run) as NSDictionary)[MacPillRun.key] as? MacPillRun
        else { continue }
        let count = CTRunGetGlyphCount(run)
        var indices = [CFIndex](repeating: 0, count: count)
        var positions = [CGPoint](repeating: .zero, count: count)
        var advances = [CGSize](repeating: .zero, count: count)
        CTRunGetStringIndices(run, CFRange(), &indices)
        CTRunGetPositions(run, CFRange(), &positions)
        CTRunGetAdvances(run, CFRange(), &advances)
        let shown = indices.indices.filter { indices[$0] < end }
        guard let left = shown.map({ positions[$0].x }).min(),
          let right = shown.map({ positions[$0].x + advances[$0].width }).max(), right > left
        else { continue }
        add(
          pill, i, origin.x + left, origin.x + right, CTRunGetStatus(run).contains(.rightToLeft))
      }
    }
    var ends: [UInt32: (first: Int, last: Int?)] = [:]
    for (i, part) in parts.enumerated() { ends[part.pill.id, default: (i, i)].last = i }
    // An element that goes on after the visible text has no end to show.
    text.enumerateAttribute(
      MacPillRun.key, in: NSRange(location: visible, length: text.length - visible)
    ) { run, _, _ in
      if let run = run as? MacPillRun { ends[run.pill.id]?.last = nil }
    }
    for (i, part) in parts.enumerated() {
      // Whole pixels keep the edges sharp.
      let edges = context.convertToDeviceSpace(part.rect)
      let (x, y) = (edges.minX.rounded(), edges.minY.rounded())
      let rect = context.convertToUserSpace(
        CGRect(x: x, y: y, width: edges.maxX.rounded() - x, height: edges.maxY.rounded() - y))
      // A break or an ellipsis slices the box, so only its two ends are round.
      let limit = min(CGFloat(part.pill.radius), rect.width / 2, rect.height / 2)
      let (first, last) = (ends[part.pill.id]?.first == i, ends[part.pill.id]?.last == i)
      context.setFillColor(packedCGColor(dark ? part.pill.dark : part.pill.light))
      let (left, right) = part.rtl ? (last, first) : (first, last)
      context.addPath(Self.pillPath(rect, left ? limit : 0, right ? limit : 0))
      context.fillPath()
    }
  }

  /// The end of a line without the newline, or the spaces that a wrap leaves behind.
  private static func shownEnd(_ line: CTLine, _ text: NSString) -> Int {
    let range = CTLineGetStringRange(line)
    var end = range.location + range.length
    func character(_ i: Int) -> Unicode.Scalar? {
      i >= range.location ? Unicode.Scalar(text.character(at: i)) : nil
    }
    if character(end - 1).map(CharacterSet.newlines.contains) == true { return end - 1 }
    guard end < text.length else { return end }
    while character(end - 1).map(CharacterSet.whitespaces.contains) == true { end -= 1 }
    return end
  }

  private static func pillPath(_ rect: CGRect, _ left: CGFloat, _ right: CGFloat) -> CGPath {
    let path = CGMutablePath()
    path.move(to: CGPoint(x: rect.midX, y: rect.minY))
    let corners = [
      (rect.maxX, rect.minY, right), (rect.maxX, rect.maxY, right),
      (rect.minX, rect.maxY, left), (rect.minX, rect.minY, left),
    ]
    for (i, (x, y, radius)) in corners.enumerated() {
      let next = corners[(i + 1) % 4]
      path.addArc(
        tangent1End: CGPoint(x: x, y: y), tangent2End: CGPoint(x: next.0, y: next.1),
        radius: radius)
    }
    path.closeSubpath()
    return path
  }
}
