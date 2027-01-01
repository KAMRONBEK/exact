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
    let room: RunRoom
    let lineInk: TextLineInk
    let language: TextLanguage
    let hover, symbol: UInt32?
  }

  private var runs: [Run] = []
  private(set) var highlights = MacHighlights()
  private(set) var joined: MacJoinedText?

  init() {}

  @MainActor init(
    _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String,
    _ fonts: inout MacUpdateFonts
  ) {
    let standalone = !text.isEmpty
    let direct = standalone ? macMarkdownRuns(host, snapshot, id, text, &fonts) : []
    if standalone {
      highlights = MacHighlights(host, snapshot, id)
      if direct.isEmpty && highlights.isEmpty { return }
    }
    let children = standalone ? [id] : snapshot.children(id)
    guard !children.isEmpty else { return }
    var content = ""
    var atoms: MacAtoms = MacAtoms()
    var separator: Int?
    var afterCR = false
    var atStart = true
    var stack: [(UInt32, UInt32?, MacRunPill)] = children.reversed().map { ($0, nil, .none) }
    while let (child, parentLink, parentPill) = stack.popLast() {
      guard let node = snapshot.node(child), standalone || !snapshot.displayNone(child)
      else { continue }
      let symbol = isRunSymbol(node)
      guard symbol || node.kind == SceneKind.text.rawValue else { continue }
      let pressed = node.flags & SceneFlag.pressable != 0 || snapshot.role(child) == .link
      let link = pressed ? child : parentLink
      // The paragraph paints its own background as a box.
      let pill = standalone ? .none : macRunPill(host, snapshot, child, in: parentPill)
      let nested = standalone ? [] : snapshot.children(child)
      if !nested.isEmpty {
        for key in nested.reversed() { stack.append((key, link, pill)) }
        continue
      }
      let source = symbol ? symbolText(child) : standalone ? text : snapshot.text(child)
      guard !source.isEmpty else { continue }
      // An image has no text style. Its sign takes that of the text around it, but no underline.
      let styled = symbol ? UInt32(exactly: snapshot.parent(child)) ?? child : child
      let row: ExactSceneTextStyle? = snapshot.row(styled, .textstyle)
      let style = row.map(snapshotTextStyleExtra)
      let own: ExactSceneTextColour? = snapshot.row(child, .textcolour)
      let ink =
        platformPair(host, snapshot, child, true) ?? own.map { ($0.light, $0.dark) }
        ?? (link == nil ? nil : snapshot.textInk(child))
      let spacing = style?.spacing ?? 0
      let markdown = standalone ? direct : macMarkdownRuns(host, snapshot, child, source, &fonts)
      let lineInk = symbol ? TextLineInk() : readLineInk(host, snapshot, child)
      let room = standalone ? RunRoom() : readRoom(snapshot, child)
      let hover = standalone ? nil : hoveredElement(snapshot, child, in: id)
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
          let font = span?.font ?? fonts.textFont(host, snapshot, styled, row, style)
          nextAtom(&atoms, remaining, current)
          runs.append(
            Run(
              font: font, spacing: spacing,
              decoration: symbol ? 0 : span?.decoration ?? style?.decoration ?? 0,
              light: ink?.0, dark: ink?.1, link: link, pill: pill, room: room,
              lineInk: lineInk, language: textLanguage(snapshot, styled),
              hover: hover, symbol: symbol ? child : nil))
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
    highlights.collapse(text, to: content)
    joined = joinAtoms(content, atoms) { runs.map(\.length) }
  }

  @MainActor func attributed(_ style: NSParagraphStyle, _ fallback: Any, _ dark: Bool)
    -> NSAttributedString?
  {
    guard let joined else { return nil }
    let result = NSMutableAttributedString(string: shownText(joined))
    var start = 0
    for run in runs where run.length > 0 {
      var attrs = macTextDecoration(run.decoration & 3)
      attrs[.paragraphStyle] = style
      attrs[.font] = run.font
      if run.spacing != 0 { attrs[.kern] = CGFloat(run.spacing) }
      attrs[.foregroundColor] = (dark ? run.dark : run.light).map(packedNSColor) ?? fallback
      if macosHasLinks, let link = run.link { attrs[Self.linkKey] = link }
      if let pill = macPillRun(run.pill, run.font) { attrs[MacPillRun.key] = pill }
      markRoom(&attrs, run.room)
      run.lineInk.mark(&attrs, dark: dark)
      markLanguage(&attrs, run.language)
      markHover(&attrs, run.hover)
      markSymbol(&attrs, run.symbol)
      result.setAttributes(attrs, range: NSRange(location: start, length: run.length))
      start += run.length
    }
    highlights.apply(result, dark)
    markAtoms(result, joined)
    return placeRooms(result)
  }

  fileprivate var hasSpacing: Bool { runs.contains { $0.length > 0 && $0.spacing != 0 } }
  var hasLinks: Bool { runs.contains { $0.link != nil } }
  var hasPills: Bool { macosHasInlinePills && runs.contains { $0.length > 0 && $0.pill != .none } }
  static let linkKey = NSAttributedString.Key("MacInlineLink")
}

func hasSpacedRun(_ runs: MacInlineRuns) -> Bool { runs.hasSpacing }

// A paragraph with an element that hears the pointer links the concrete overloads.
@MainActor @inline(__always) private func hoveredElement<T>(_: T, _: UInt32, in _: UInt32)
  -> UInt32?
{ nil }
@inline(__always) private func markHover<T>(_: inout T, _: UInt32?) {}

// A paragraph with inline atoms links the concrete overloads.
@inline(__always) private func openAtoms<T>(
  _: inout T, _: SessionView, _: Snapshot, _: UInt32, _: String, _: String
) {}
@inline(__always) private func nextAtom<T>(_: inout T, _: Int, _: Int) {}
@inline(__always) private func closeAtoms<T>(_: inout T, _: String) {}
@inline(__always) private func joinAtoms<T, U>(_ text: T, _: U, _: () -> [Int]) -> T { text }
@inline(__always) private func shownText<T>(_ text: T) -> T { text }
@inline(__always) private func markAtoms<T>(_: NSMutableAttributedString, _: T) {}

// A paragraph with a symbol inside it links the concrete overloads.
@inline(__always) private func isRunSymbol<T>(_: T) -> Bool { false }
@inline(__always) private func markSymbol<T>(_: inout T, _: UInt32?) {}
@inline(__always) private func symbolText<T>(_: T) -> String { "" }

// An app with `lang` links the concrete overload.
@inline(__always) private func markLanguage<T>(_: inout T, _: TextLanguage) {}

// A paragraph with padding inside it links the concrete overloads.
@inline(__always) private func markRoom<T>(_: inout T, _: RunRoom) {}
@inline(__always) private func placeRooms<T>(_ text: T) -> T { text }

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

@inline(__always) private func readLineInk<T>(_: T, _ scene: Snapshot, _ id: UInt32) -> TextLineInk
{
  TextLineInk(scene, id)
}
