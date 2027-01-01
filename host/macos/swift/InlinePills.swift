import AppKit

/// The background and the border of an inline element, which the runs inside it carry.
struct MacInlinePill: Hashable {
  let id, light, dark: UInt32
  let radius: Float
  /// The bottom, right, top and left edges, because Core Text counts upwards.
  fileprivate let widths: [Float], lightEdges: [UInt32], darkEdges: [UInt32]

  @MainActor init?(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) {
    guard let p = platformFill(host, snapshot, id, snapshot.row(id, .paint)) else { return nil }
    widths = [p.bottom, p.right, p.top, p.left].map { max(0, $0) }
    lightEdges = [p.bottom_light, p.right_light, p.top_light, p.left_light]
    darkEdges = [p.bottom_dark, p.right_dark, p.top_dark, p.left_dark]
    guard (p.background_light | p.background_dark) & 255 != 0 || widths.contains(where: { $0 > 0 })
    else { return nil }
    (self.id, light, dark) = (id, p.background_light, p.background_dark)
    radius = Float(MacBoxBorder(p: p, dark: false).maxRadius)
  }
}

// Without pills this type is empty, so a run stores, compares and hashes nothing for it.
typealias MacRunPill = MacInlinePill?

@MainActor func macRunPill(
  _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, in outer: MacRunPill
) -> MacRunPill {
  MacInlinePill(host, snapshot, id) ?? outer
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
      var rect = context.convertToUserSpace(
        CGRect(x: x, y: y, width: edges.maxX.rounded() - x, height: edges.maxY.rounded() - y))
      // A break or an ellipsis slices the box, so only its two ends are round and have an edge.
      let (first, last) = (ends[part.pill.id]?.first == i, ends[part.pill.id]?.last == i)
      let (left, right) = part.rtl ? (last, first) : (first, last)
      var widths = part.pill.widths.map { CGFloat($0) }
      if !left { widths[3] = 0 }
      if !right { widths[1] = 0 }
      // The border stands above and below the text, and beside its room.
      (rect.origin.y, rect.size.height) = (
        rect.minY - widths[0], rect.height + widths[0] + widths[2]
      )
      let limit = min(CGFloat(part.pill.radius), rect.width / 2, rect.height / 2)
      PillShape(
        rect: rect, left: left ? limit : 0, right: right ? limit : 0, widths: widths,
        colors: (dark ? part.pill.darkEdges : part.pill.lightEdges).map(packedCGColor)
      ).draw(packedCGColor(dark ? part.pill.dark : part.pill.light), in: context)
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
}
