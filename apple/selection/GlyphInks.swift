import CoreGraphics

extension Snapshot {
  /// Visits the texts that a shaped paragraph shows, each with its UTF-8 range in the paragraph.
  func visitGlyphTexts(_ id: UInt32, _ visit: (UInt32, Range<Int>) -> Void) {
    var offset = 0
    var stack = Array(children(id).reversed())
    while let child = stack.popLast() {
      guard node(child)?.kind == SceneKind.text.rawValue, !displayNone(child) else { continue }
      let length = text(child).utf8.count
      // A live time shows its own text and keeps the children that it falls back to.
      if length == 0 {
        stack.append(contentsOf: children(child).reversed())
      } else {
        visit(child, offset..<offset + length)
        offset += length
      }
    }
  }

  // A shaped run has the bytes of a leaf. Its nearest painted wrapper can supply the fill.
  @MainActor func glyphBackground(
    _ host: SessionView, _ child: UInt32, in paragraph: UInt32,
    literal: (UInt32, UInt32) -> (UInt32, UInt32) = { ($0, $1) }
  ) -> (UInt32, UInt32)? {
    var node = child
    while node != paragraph {
      if let paint: ExactScenePaint = row(node, .paint) {
        if let pair = platformPair(host, self, node, false) {
          if (pair.0 | pair.1) & 255 != 0 { return pair }
        } else if (paint.background_light | paint.background_dark) & 255 != 0 {
          return literal(paint.background_light, paint.background_dark)
        }
      }
      guard let parent = UInt32(exactly: parent(node)) else { break }
      node = parent
    }
    return nil
  }

  @MainActor func glyphInks(
    _ host: SessionView, _ id: UInt32, _ pair: (UInt32, Range<Int>) -> (UInt32, UInt32)?
  ) -> [ExglWire.Ink] {
    var inks: [ExglWire.Ink] = []
    visitGlyphTexts(id) { child, bytes in
      inks.add(bytes, pair(child, bytes), host, self, child)
    }
    if inks.isEmpty { inks.add(0..<Int.max, nil, host, self, id) }
    return inks
  }

  /// Where a shaped paragraph draws the words of each control inside it.
  func glyphControls(_ id: UInt32, _ document: ExglWire.DecodedDocument) -> [(CGRect, UInt32)] {
    var words: [(CGRect, UInt32)] = []
    visitGlyphTexts(id) { child, bytes in
      // The words can be in a styled element inside the control.
      let owners = sequence(first: child) { UInt32(exactly: self.parent($0)) }.prefix { $0 != id }
      let presses = owners.first { (node($0)?.flags ?? 0) & SceneFlag.pressable != 0 }
      guard let control = presses else { return }
      words += document.selectionRects(for: bytes).map { ($0, control) }
    }
    return words
  }
}

extension [ExglWire.Ink] {
  @MainActor mutating func add(
    _ bytes: Range<Int>, _ pair: (UInt32, UInt32)?, _ host: SessionView, _ scene: Snapshot,
    _ id: UInt32
  ) {
    var ink = ExglWire.Ink(bytes: bytes, light: pair?.0 ?? 0, dark: pair?.1 ?? 0)
    ink.lines.resolve(host, scene, id)
    ink.inheritsInk = pair == nil
    guard pair != nil || ink.lines != .init() else { return }
    add(ink)
  }

  mutating func add(_ bytes: Range<Int>, _ light: UInt32, _ dark: UInt32) {
    add(.init(bytes: bytes, light: light, dark: dark))
  }

  /// Neighbours in the same colours stay one part, so an underline runs through them.
  private mutating func add(_ run: ExglWire.Ink) {
    var ink = run
    if let last, last.bytes.upperBound == ink.bytes.lowerBound,
      last.light == ink.light, last.dark == ink.dark, last.lines == ink.lines,
      last.inheritsInk == ink.inheritsInk
    {
      ink.bytes = last.bytes.lowerBound..<ink.bytes.upperBound
      removeLast()
    }
    append(ink)
  }
}
