import AppKit

typealias MacMarkdownSpan = (length: Int, font: NSFont, decoration: UInt32)

// Child views can still show the preceding revision. Resolve the runs once
// from the paragraph's snapshot and carry their ranges with its bitmap key.
struct MacInlineRuns: Hashable {
  static let enabled = true
  private struct Run: Hashable {
    var length = 0
    let font: NSFont
    let spacing: Float
    let decoration: UInt32
    let light, dark, link: UInt32?
    let pill: MacRunPill
  }

  private var runs: [Run] = []
  private(set) var joined: MacJoinedText?

  init() {}

  @MainActor init(
    _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String,
    _ fonts: inout MacUpdateFonts
  ) {
    let standalone = !text.isEmpty
    let direct = standalone ? macMarkdownRuns(host, snapshot, id, text, &fonts) : []
    if standalone && direct.isEmpty { return }
    let children = standalone ? [id] : snapshot.children(id)
    guard !children.isEmpty else { return }
    var content = ""
    var atoms: MacAtoms = MacAtoms()
    var separator: Int?
    var afterCR = false
    var atStart = true
    var stack: [(UInt32, UInt32?, MacRunPill)] = children.reversed().map { ($0, nil, .none) }
    while let (child, parentLink, parentPill) = stack.popLast() {
      guard let node = snapshot.node(child), node.kind == SceneKind.text.rawValue,
        standalone || !snapshot.displayNone(child)
      else { continue }
      let link = snapshot.role(child) == .link ? child : parentLink
      // The paragraph paints its own background as a box.
      let pill = standalone ? .none : macRunPill(snapshot, child, in: parentPill)
      let nested = standalone ? [] : snapshot.children(child)
      if !nested.isEmpty {
        for key in nested.reversed() { stack.append((key, link, pill)) }
        continue
      }
      let source = standalone ? text : snapshot.text(child)
      guard !source.isEmpty else { continue }
      let row: ExactSceneTextStyle? = snapshot.row(child, .textstyle)
      let style = row.map(snapshotTextStyleExtra)
      let ink: ExactSceneTextColour? = snapshot.row(child, .textcolour)
      let spacing = style?.spacing ?? 0
      let markdown = standalone ? direct : macMarkdownRuns(host, snapshot, child, source, &fonts)
      var spans = markdown.makeIterator()
      openAtoms(&atoms, host, snapshot, child, source, content)
      var remaining = 0
      var current = runs.count
      let mode = style?.whitespace ?? 0
      let preserve = macWhitespaceIsPre(mode)
      let keepLines = preserve || macWhitespaceIsPreLine(mode)
      // Keep a collapsed space with the run that supplied it, even when
      // the next non-space character belongs to another run.
      for scalar in source.unicodeScalars {
        if remaining == 0 {
          let span = spans.next()
          remaining = span?.length ?? Int.max
          current = runs.count
          let font = span?.font ?? fonts.textFont(host, snapshot, child, row, style)
          nextAtom(&atoms, remaining, current)
          runs.append(
            Run(
              font: font, spacing: spacing, decoration: span?.decoration ?? style?.decoration ?? 0,
              light: ink?.light ?? (link == nil ? nil : 0x0066_CCFF),
              dark: ink?.dark ?? (link == nil ? nil : 0x409C_FFFF), link: link,
              pill: pill))
        }
        remaining -= scalar.utf16.count
        let byte = scalar.value
        let pair = afterCR && byte == 10
        afterCR = byte == 13
        if pair { continue }
        if keepLines && (byte == 10 || byte == 13) {
          separator = nil
          content.append("\n")
          runs[current].length += 1
          atStart = true
          continue
        }
        if !preserve && (byte == 32 || byte == 9 || byte == 10 || byte == 12 || byte == 13) {
          if !atStart && separator == nil { separator = current }
          continue
        }
        if let prior = separator {
          content.append(" ")
          runs[prior].length += 1
          separator = nil
        }
        content.unicodeScalars.append(scalar)
        runs[current].length += scalar.utf16.count
        atStart = false
      }
      closeAtoms(&atoms, content)
    }
    joined = joinAtoms(content, atoms) { runs.map(\.length) }
  }

  func attributed(_ style: NSParagraphStyle, _ fallback: Any, _ dark: Bool) -> NSAttributedString? {
    guard let joined else { return nil }
    let result = NSMutableAttributedString(string: shownText(joined))
    var start = 0
    for run in runs where run.length > 0 {
      var attrs = macTextDecoration(run.decoration)
      attrs[.paragraphStyle] = style
      attrs[.font] = run.font
      if run.spacing != 0 { attrs[.kern] = CGFloat(run.spacing) }
      attrs[.foregroundColor] = (dark ? run.dark : run.light).map(packedNSColor) ?? fallback
      if macosHasHrefs, let link = run.link { attrs[Self.linkKey] = link }
      if let pill = macPillRun(run.pill, run.font) { attrs[MacPillRun.key] = pill }
      result.setAttributes(attrs, range: NSRange(location: start, length: run.length))
      start += run.length
    }
    markAtoms(result, joined)
    return result
  }

  var hasLinks: Bool { runs.contains { $0.link != nil } }
  var hasPills: Bool { macosHasInlinePills && runs.contains { $0.length > 0 && $0.pill != .none } }
  static let linkKey = NSAttributedString.Key("MacInlineLink")
}

// A paragraph with inline atoms links the concrete overloads.
@inline(__always) private func openAtoms<T>(
  _: inout T, _: SessionView, _: Snapshot, _: UInt32, _: String, _: String
) {}
@inline(__always) private func nextAtom<T>(_: inout T, _: Int, _: Int) {}
@inline(__always) private func closeAtoms<T>(_: inout T, _: String) {}
@inline(__always) private func joinAtoms<T, U>(_ text: T, _: U, _: () -> [Int]) -> T { text }
@inline(__always) private func shownText<T>(_ text: T) -> T { text }
@inline(__always) private func markAtoms<T>(_: NSMutableAttributedString, _: T) {}

extension SceneTextView {
  /// The places of the runs with `key` in a shortened line. A pill also needs to know whether each
  /// reads from right to left, and the end of the visible text, which is returned. AppKit tightens a line before it shortens it, and
  /// its layout manager places the same glyphs.
  @discardableResult func shortenedRuns(
    _ text: NSAttributedString, _ lines: [CTLine], _ i: Int, _ label: MacLabel,
    _ key: NSAttributedString.Key,
    _ add: (ClosedRange<CGFloat>, [NSAttributedString.Key: Any], Bool) -> Void
  ) -> Int {
    let content = label.contentRect(bounds)
    let start = CTLineGetStringRange(lines[i]).location
    guard start < text.length, content.width > 0 else { return start }
    let end = macTruncationEnd(lines, from: i, width: content.width, text: text.string as NSString)
    let (storage, manager) = (
      NSTextStorage(attributedString: shortenedLine(text, from: start, to: end, label).text),
      NSLayoutManager()
    )
    let line = NSTextContainer(
      size: CGSize(width: content.width, height: .greatestFiniteMagnitude))
    (line.lineFragmentPadding, line.maximumNumberOfLines, line.lineBreakMode) = (
      0, 1, .byTruncatingTail
    )
    manager.addTextContainer(line)
    storage.addLayoutManager(manager)
    var shown = manager.glyphRange(for: line)
    let hidden = shown.length > 0 ? manager.truncatedGlyphRange(inLineFragmentForGlyphAt: 0) : shown
    if hidden.location != NSNotFound { shown.length = hidden.location - shown.location }
    // The glyph of a hard break reaches to the end of the container.
    let used =
      shown.length > 0 ? manager.lineFragmentUsedRect(forGlyphAt: 0, effectiveRange: nil) : .zero
    storage.enumerateAttributes(in: NSRange(location: 0, length: storage.length)) {
      attrs, range, _ in
      guard attrs[key] != nil else { return }
      let glyphs = NSIntersectionRange(
        manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil), shown)
      guard glyphs.length > 0 else { return }
      var level: UInt8 = 0
      if macosHasInlinePills {
        _ = manager.getGlyphs(
          in: NSRange(location: glyphs.location, length: 1), glyphs: nil, properties: nil,
          characterIndexes: nil, bidiLevels: &level)
      }
      // Text in the other direction can stand between two parts of a run.
      var places: [CGRect] = []
      manager.enumerateEnclosingRects(
        forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0),
        in: line
      ) { place, _ in places.append(place.intersection(used)) }
      for place in places where !place.isEmpty {
        add(content.minX + place.minX...content.minX + place.maxX, attrs, level & 1 == 1)
      }
    }
    guard macosHasInlinePills else { return end }
    return start + NSMaxRange(manager.characterRange(forGlyphRange: shown, actualGlyphRange: nil))
  }
}
