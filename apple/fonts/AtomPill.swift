import CoreText

#if canImport(UIKit)
  import UIKit
  typealias AtomColor = UIColor
  typealias AtomFont = UIFont
  typealias AtomImage = UIImage
  typealias AtomTextView = UITextView
  typealias AtomView = UIView
#else
  import AppKit
  typealias AtomColor = NSColor
  typealias AtomFont = NSFont
  typealias AtomImage = NSImage
  typealias AtomTextView = NSTextView
  typealias AtomView = NSView
#endif

/// The room beside a pill's label, in points. An icon of -1 is as tall as the capitals.
struct AtomRoom: Hashable {
  private(set) var inset, icon, gap: CGFloat
  let label: String

  /// Reads "inset icon gap label".
  init?(_ text: some StringProtocol) {
    let parts = text.split(separator: " ", maxSplits: 3, omittingEmptySubsequences: false)
    // An endless length would not fit the pixels of a picture.
    let room = parts.prefix(3).compactMap { Double($0).map { min($0, 10_000) } }
    guard parts.count == 4, room.count == 3 else { return nil }
    (inset, icon, gap, label) = (room[0], room[1], room[2], String(parts[3]))
  }

  /// The room in text of this size, where `self` is the room at size 0 and `one` that at size 1.
  func scaled(_ one: AtomRoom, _ size: CGFloat) -> AtomRoom {
    var room = self
    for length in [\AtomRoom.inset, \.icon, \.gap] {
      room[keyPath: length] += (one[keyPath: length] - self[keyPath: length]) * size
    }
    return room
  }
}

struct AtomPaint: Hashable {
  /// 0 is a URL, 1 a bundled file, 2 a symbol and 3 no icon, as an image's source has it.
  var icon = 3, picture = ""
  /// The pill's Markdown. Two equal strings can have different bytes.
  var source: [UInt8] = []
  var border: CGFloat = 0, radius: CGFloat = -1
  var ink, fill, edge: [UInt32]?
  var underline = false, direction = 0
  /// What assistive technology reads in the place of the label. It can be empty.
  var name = ""

  init() {}

  /// Reads a row after its range and its room. A field's row has no name.
  init(_ row: ArraySlice<Any>) {
    let row = Array(row)
    let number = { (at: Int) in (row[at] as? NSNumber)?.doubleValue ?? 0 }
    let colour = { (at: Int) in
      (row[at] as? [NSNumber]).flatMap { $0.count == 2 ? $0.map(\.uint32Value) : nil }
    }
    (icon, picture) = (Int(number(0)), row[1] as? String ?? "")
    source = Array((row[2] as? String ?? "").utf8)
    (border, radius) = (number(3), number(4))
    (ink, fill, edge) = (colour(5), colour(6), colour(7))
    (underline, direction) = (number(8) != 0, Int(number(9)))
    if row.count > 10 { name = row[10] as? String ?? "" }
  }
}

/// Whether a pill without a direction of its own reads from the right at this place of a text.
@MainActor func readsFromRight(_ text: NSAttributedString, _ at: Int, _ view: AtomView?) -> Bool {
  let style = text.attribute(.paragraphStyle, at: at, effectiveRange: nil) as? NSParagraphStyle
  return switch style?.baseWritingDirection ?? .natural {
  case .rightToLeft: true
  case .leftToRight: false
  default: startsFromRight(text.string as NSString, at) ?? view.map(readsRightToLeft) ?? false
  }
}

/// Whether the first letter of the paragraph at this place, outside its pills, reads from the
/// right. The answer is nil without such a letter.
private func startsFromRight(_ text: NSString, _ at: Int) -> Bool? {
  var found: Bool?
  let paragraph = text.paragraphRange(for: NSRange(location: at, length: 0))
  text.enumerateSubstrings(in: paragraph, options: .byComposedCharacterSequences) {
    character, _, _, stop in
    guard let character, character.unicodeScalars.first?.properties.isAlphabetic == true else {
      return
    }
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: character))
    found = (CTLineGetGlyphRuns(line) as! [CTRun]).contains {
      CTRunGetStatus($0).contains(.rightToLeft)
    }
    stop.pointee = true
  }
  return found
}

/// One pill of a text: the place of its label in UTF-16 units, its room and its paint.
struct AtomRow {
  let range: NSRange, room: AtomRoom, paint: AtomPaint
}

/// The pills of a text of this length. The answer is nil when a row cannot be read.
@MainActor func atomRows(_ snapshot: Snapshot, _ id: UInt32, _ length: Int) -> [AtomRow]? {
  let wire = stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.markdownruns.rawValue, UInt64(id), $0)
  }
  guard let start = wire.firstIndex(of: "\n") else { return [] }
  let json = try? JSONSerialization.jsonObject(with: Data(wire[start...].utf8))
  let rows = (json as? [[Any]])?.map { row -> AtomRow? in
    guard row.count == 14, let start = row[0] as? Int, let count = row[1] as? Int,
      let room = (row[2] as? String).flatMap({ AtomRoom($0) }), start >= 0, count > 0,
      count <= length - start
    else { return nil }
    let range = NSRange(location: start, length: count)
    return AtomRow(range: range, room: room, paint: AtomPaint(row[3...]))
  }
  return rows.flatMap { $0.contains { $0 == nil } ? nil : $0.compactMap { $0 } }
}

/// The Markdown runs alone, without the pills' rows after them.
func markdownRunText(_ wire: String) -> String {
  String(wire.prefix { $0 != "\n" })
}

/// An icon and a label that take one place in a line of text (LLP 1045.000 D4).
final class AtomPill: NSTextAttachment {
  let label: String, font: AtomFont, room: AtomRoom, paint: AtomPaint, rtl: Bool
  private(set) weak var host: SessionView?
  private(set) weak var view: AtomView?
  private var picture: AtomImage?
  private var loading = false

  init(
    _ label: String, _ font: AtomFont, _ room: AtomRoom, _ paint: AtomPaint = AtomPaint(),
    in host: SessionView? = nil, _ view: AtomView? = nil, rtl: Bool = false
  ) {
    (self.label, self.font, self.room, self.paint) = (label, font, room, paint)
    self.rtl = rtl || paint.direction == 2
    (self.host, self.view) = (host, view)
    super.init(data: nil, ofType: nil)
  }

  required init?(coder: NSCoder) { nil }

  // A mounted pill keeps its picture when the same text is applied again. Foundation shares equal
  // attributes between strings, and each view has to redraw its own pills.
  override func isEqual(_ object: Any?) -> Bool {
    guard let other = object as? AtomPill, view === other.view else { return false }
    return label == other.label && font == other.font && room == other.room
      && paint == other.paint && rtl == other.rtl
  }

  override var hash: Int { label.hashValue }

  func turned(_ rtl: Bool) -> AtomPill {
    AtomPill(label, font, room, paint, in: host, view, rtl: rtl)
  }

  private var side: CGFloat { room.icon < 0 ? font.capHeight : room.icon }

  /// The whole pill's width.
  var width: CGFloat {
    let text = (label as NSString).size(withAttributes: [.font: font]).width
    return CGFloat(layoutAdvance(text + 2 * room.inset + side + room.gap))
  }

  /// The pill is no wider than its line. Its height, a point less than the font's, leaves the
  /// line as tall as it is without the pill.
  func place(_ line: CGFloat) -> CGRect {
    CGRect(
      x: 0, y: font.descender, width: max(1, min(width, line > 0 ? line : width)),
      height: font.ascender - font.descender - 1)
  }

  override func attachmentBounds(
    for _: NSTextContainer?, proposedLineFragment line: CGRect, glyphPosition _: CGPoint,
    characterIndex _: Int
  ) -> CGRect { place(line.width) }

  override func attachmentBounds(
    for _: [NSAttributedString.Key: Any], location _: any NSTextLocation,
    textContainer _: NSTextContainer?, proposedLineFragment line: CGRect, position _: CGPoint
  ) -> CGRect { place(line.width) }

  override func image(
    forBounds bounds: CGRect, textContainer: NSTextContainer?, characterIndex at: Int
  ) -> AtomImage? {
    let text = textContainer?.layoutManager?.textStorage
    let ink = text.flatMap {
      at < $0.length ? $0.attribute(.foregroundColor, at: at, effectiveRange: nil) : nil
    }
    return image(bounds.size, ink as? AtomColor)
  }

  override func image(
    for bounds: CGRect, attributes: [NSAttributedString.Key: Any],
    location _: any NSTextLocation, textContainer _: NSTextContainer?
  ) -> AtomImage? { image(bounds.size, attributes[.foregroundColor] as? AtomColor) }

  override func viewProvider(
    for _: AtomView?, location _: any NSTextLocation, textContainer _: NSTextContainer?
  ) -> NSTextAttachmentViewProvider? { nil }

  /// Draws the pill in a context whose y grows downward. `text` is the colour of the text
  /// around it.
  @MainActor func draw(
    _ box: CGRect, in context: CGContext, _ host: SessionView, _ text: AtomColor, dark: Bool,
    _ scale: CGFloat
  ) {
    let colour = { (pair: [UInt32]?) in pair.map { atomColour(dark ? $0[1] : $0[0]) } }
    let ink = colour(paint.ink) ?? text
    let corner = paint.radius < 0 ? font.pointSize * 0.3 : paint.radius
    let radius = max(0, min(box.height / 2, box.width / 2, corner))
    let rounded = { (inset: CGFloat) in
      let rect = box.insetBy(dx: inset, dy: inset)
      let corner = max(0, min(radius - inset, rect.width / 2, rect.height / 2))
      return CGPath(roundedRect: rect, cornerWidth: corner, cornerHeight: corner, transform: nil)
    }
    context.setFillColor((colour(paint.fill) ?? .tertiarySystemFill).cgColor)
    context.addPath(rounded(0))
    context.fillPath()
    if paint.border > 0, box.width > paint.border, box.height > paint.border {
      context.setStrokeColor((colour(paint.edge) ?? ink).cgColor)
      context.setLineWidth(paint.border)
      context.addPath(rounded(paint.border / 2))
      context.strokePath()
    }
    var line = box.insetBy(dx: room.inset, dy: 0)
    line.origin.y = box.maxY - (font.ascender - font.descender)
    line.size.height = font.ascender - font.descender
    if side > 0 {
      // An icon as tall as the capitals stands on the baseline. None is taller than its line.
      let tall = min(side, box.height)
      let top = line.minY + font.ascender - (font.capHeight + tall) / 2
      let place = CGRect(
        x: rtl ? line.maxX - side : line.minX, y: max(box.minY, min(top, box.maxY - tall)),
        width: side, height: tall)
      if let icon = icon(host, ink, scale) {
        let (width, height) = (max(icon.size.width, 1), max(icon.size.height, 1))
        let fit = min(side / width, tall / height)
        icon.paint(place.insetBy(dx: (side - width * fit) / 2, dy: (tall - height * fit) / 2))
      }
      if !rtl { line.origin.x += side + room.gap }
      line.size.width -= side + room.gap
    }
    guard line.width > 0 else { return }
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    style.baseWritingDirection = rtl ? .rightToLeft : .leftToRight
    var attributes: [NSAttributedString.Key: Any] = [
      .font: font, .foregroundColor: ink, .paragraphStyle: style,
    ]
    if paint.underline { attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue }
    // The rounded width can be a fraction of a unit less than the label's own.
    line.size.width += 1
    (label as NSString).draw(
      with: line, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
      attributes: attributes, context: nil)
  }

  @MainActor private func icon(_ host: SessionView, _ ink: AtomColor, _ scale: CGFloat)
    -> AtomImage?
  {
    if paint.icon == 2 { return host.atomSymbol(paint.picture, side, font, ink) }
    guard picture == nil, !loading else { return picture }
    loading = true
    var drawing = true
    defer { drawing = false }
    host.loadAtomPicture(paint, side, scale) { [weak self] loaded in
      guard let self else { return }
      loading = false
      // The next drawing asks again after a failure.
      guard let loaded else { return }
      picture = loaded
      // A picture at hand arrives at once and is in this drawing.
      if !drawing { redraw() }
    }
    return picture
  }

  @MainActor private func redraw() {
    let storage: NSTextStorage? = (view as? AtomTextView)?.textStorage
    storage?.drawAtomsAgain()
    view.map(redrawAtoms)
  }
}

extension NSTextStorage {
  /// Asks for each pill's image again. AppKit draws nothing after an edit outside a transaction.
  func drawAtomsAgain() {
    beginEditing()
    edited(.editedAttributes, range: NSRange(location: 0, length: length), changeInLength: 0)
    endEditing()
  }
}

private let pillText = "\u{FFFC}"

/// Whether a pill's room and label are all there is to measure.
func holdsAtom(
  _ runs: UnsafeBufferPointer<ExactSceneMeasureRun>, _ bytes: UnsafeBufferPointer<UInt8>
) -> Bool {
  runs.count == 1 && bytes.dropFirst(Int(runs[0].text_offset)).starts(with: pillText.utf8)
}

/// A pill's run as the one item it takes in its line.
func atomRun(_ run: NSAttributedString) -> NSAttributedString {
  guard run.string.hasPrefix(pillText), let room = AtomRoom(run.string.dropFirst()),
    let font = run.attribute(.font, at: 0, effectiveRange: nil) as? AtomFont
  else { return run }
  var attributes = run.attributes(at: 0, effectiveRange: nil)
  attributes[.attachment] = AtomPill(room.label, font, room)
  return NSAttributedString(string: pillText, attributes: attributes)
}

/// A pill for a range of a text, with the attributes of the text there.
typealias AtomPlace = (
  range: NSRange, pill: AtomPill, attributes: [NSAttributedString.Key: Any]
)

extension NSMutableAttributedString {
  /// Puts each pill in the place of its label, and turns it to the direction of its paragraph. A
  /// pill that equals a held one is that one, with the picture it has. The answer is the pills in
  /// their order.
  @discardableResult
  @MainActor func place(
    _ places: [AtomPlace], _ view: AtomView?, keeping held: [AtomPill] = []
  ) -> [AtomPill] {
    // A pill is shorter than its label, so the last goes first.
    for place in places.reversed() {
      var attributes = place.attributes
      attributes[.underlineStyle] = nil
      replaceCharacters(
        in: place.range, with: NSAttributedString(string: pillText, attributes: attributes))
    }
    var removed = 0
    // Foundation shares equal attributes between strings. A text that once has an equal pill
    // keeps it, so the held one goes in first and alone.
    return places.map { range, pill, _ in
      let place = NSRange(location: range.location - removed, length: 1)
      removed += range.length - 1
      var pill = pill
      if pill.paint.direction == 0, readsFromRight(self, place.location, view) != pill.rtl {
        pill = pill.turned(!pill.rtl)
      }
      pill = held.first { $0.isEqual(pill) } ?? pill
      addAttribute(.attachment, value: pill, range: place)
      return pill
    }
  }
}

/// The paragraph as Core Text measures it, which reads no attachment's width.
func atomAdvances(_ paragraph: NSAttributedString) -> NSAttributedString {
  atomAdvances(paragraph, within: .infinity)
}

private final class AtomAdvance {
  let font: AtomFont, width: CGFloat
  init(_ pill: AtomPill, _ line: CGFloat) {
    (font, width) = (pill.font, pill.place(line).width)
  }
}

/// The same for lines of a known width, which no pill exceeds.
func atomAdvances(_ paragraph: NSAttributedString, within line: CGFloat) -> NSAttributedString {
  let result = NSMutableAttributedString(attributedString: paragraph)
  let all = NSRange(location: 0, length: paragraph.length)
  paragraph.enumerateAttribute(.attachment, in: all) { value, range, _ in
    guard let pill = value as? AtomPill else { return }
    var calls = CTRunDelegateCallbacks(
      version: kCTRunDelegateCurrentVersion,
      dealloc: { Unmanaged<AtomAdvance>.fromOpaque($0).release() },
      getAscent: { Unmanaged<AtomAdvance>.fromOpaque($0).takeUnretainedValue().font.ascender },
      getDescent: { -Unmanaged<AtomAdvance>.fromOpaque($0).takeUnretainedValue().font.descender },
      getWidth: { Unmanaged<AtomAdvance>.fromOpaque($0).takeUnretainedValue().width })
    let held = Unmanaged.passRetained(AtomAdvance(pill, line))
    guard let advance = CTRunDelegateCreate(&calls, held.toOpaque()) else { return held.release() }
    result.addAttribute(
      NSAttributedString.Key(kCTRunDelegateAttributeName as String), value: advance, range: range)
  }
  return result
}

/// The text of a range with each pill's Markdown source, or other words for it, in its place.
func atomSource(
  _ text: NSAttributedString, _ range: NSRange,
  _ words: (AtomPill) -> String = { String(decoding: $0.paint.source, as: UTF8.self) }
) -> String {
  let result = NSMutableString(string: (text.string as NSString).substring(with: range))
  // Two equal pills side by side share one run of attributes, so each character is read alone.
  for at in (0..<range.length).reversed() {
    let pill = text.attribute(.attachment, at: range.location + at, effectiveRange: nil)
    guard let pill = pill as? AtomPill else { continue }
    result.replaceCharacters(in: NSRange(location: at, length: 1), with: words(pill))
  }
  return result as String
}
