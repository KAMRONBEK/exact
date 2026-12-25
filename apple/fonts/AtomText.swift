import CoreText
import UIKit

/// The room beside a pill's label, in points. An icon of -1 is as tall as the capitals.
struct AtomRoom: Equatable {
  let inset, icon, gap: CGFloat
  let label: String

  /// Reads "inset icon gap label".
  init?(_ text: some StringProtocol) {
    let parts = text.split(separator: " ", maxSplits: 3, omittingEmptySubsequences: false)
    // An endless length would not fit the pixels of a picture.
    let room = parts.prefix(3).compactMap { Double($0).map { min($0, 10_000) } }
    guard parts.count == 4, room.count == 3 else { return nil }
    (inset, icon, gap, label) = (room[0], room[1], room[2], String(parts[3]))
  }
}

struct AtomPaint: Equatable {
  /// 0 is a URL, 1 a bundled file, 2 a symbol and 3 no icon, as an image's source has it.
  var icon = 3, picture = ""
  /// The pill's Markdown. Two equal strings can have different bytes.
  var source: [UInt8] = []
  var border: CGFloat = 0, radius: CGFloat = -1
  var ink, fill, edge: [UInt32]?
  var underline = false, direction = 0

  init() {}

  /// Reads a row after its range and its room.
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
  }
}

/// Turns each pill without a direction of its own to that of its paragraph.
@MainActor func directAtoms(_ text: NSMutableAttributedString, _ view: UIView?) {
  let all = NSRange(location: 0, length: text.length)
  text.enumerateAttribute(.attachment, in: all) { value, range, _ in
    guard let pill = value as? AtomPill, pill.paint.direction == 0 else { return }
    let at = range.location
    let style = text.attribute(.paragraphStyle, at: at, effectiveRange: nil) as? NSParagraphStyle
    let rtl =
      switch style?.baseWritingDirection ?? .natural {
      case .rightToLeft: true
      case .leftToRight: false
      default:
        startsFromRight(text.string as NSString, at)
          ?? (view?.effectiveUserInterfaceLayoutDirection == .rightToLeft)
      }
    if rtl != pill.rtl { text.addAttribute(.attachment, value: pill.turned(rtl), range: range) }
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
@MainActor private func atomRows(_ snapshot: Snapshot, _ id: UInt32, _ length: Int) -> [AtomRow]? {
  let wire = stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.markdownruns.rawValue, UInt64(id), $0)
  }
  guard let start = wire.firstIndex(of: "\n") else { return [] }
  let json = try? JSONSerialization.jsonObject(with: Data(wire[start...].utf8))
  let rows = (json as? [[Any]])?.map { row -> AtomRow? in
    guard row.count == 13, let start = row[0] as? Int, let count = row[1] as? Int,
      let room = (row[2] as? String).flatMap({ AtomRoom($0) }), start >= 0, count > 0,
      count <= length - start
    else { return nil }
    let range = NSRange(location: start, length: count)
    return AtomRow(range: range, room: room, paint: AtomPaint(row[3...]))
  }
  return rows.flatMap { $0.contains { $0 == nil } ? nil : $0.compactMap { $0 } }
}

/// An icon and a label that take one place in a line of text (LLP 1045.000 D4).
final class AtomPill: NSTextAttachment {
  let label: String, font: UIFont, room: AtomRoom, paint: AtomPaint, rtl: Bool
  private weak var host: SessionView?
  private weak var view: UIView?
  private var picture: UIImage?
  private var loading = false

  init(
    _ label: String, _ font: UIFont, _ room: AtomRoom, _ paint: AtomPaint = AtomPaint(),
    in host: SessionView? = nil, _ view: UIView? = nil, rtl: Bool = false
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

  fileprivate func turned(_ rtl: Bool) -> AtomPill {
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
  private func place(_ line: CGFloat) -> CGRect {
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
  ) -> UIImage? {
    let text = textContainer?.layoutManager?.textStorage
    let ink = text.flatMap {
      at < $0.length ? $0.attribute(.foregroundColor, at: at, effectiveRange: nil) : nil
    }
    return image(bounds.size, ink as? UIColor)
  }

  override func image(
    for bounds: CGRect, attributes: [NSAttributedString.Key: Any],
    location _: any NSTextLocation, textContainer _: NSTextContainer?
  ) -> UIImage? { image(bounds.size, attributes[.foregroundColor] as? UIColor) }

  override func viewProvider(
    for _: UIView?, location _: any NSTextLocation, textContainer _: NSTextContainer?
  ) -> NSTextAttachmentViewProvider? { nil }

  /// The pill's picture. `ink` is the colour of the text around it.
  private func image(_ size: CGSize, _ ink: UIColor?) -> UIImage? {
    // Measurement asks for the bounds alone.
    guard let host, let view, size.width > 0, size.height > 0 else { return UIImage() }
    let ink = ink ?? (view as? UILabel)?.textColor ?? .label
    let format = UIGraphicsImageRendererFormat(for: view.traitCollection)
    return UIGraphicsImageRenderer(size: size, format: format).image { _ in
      view.traitCollection.performAsCurrent {
        draw(CGRect(origin: .zero, size: size), host, ink, format.scale)
      }
    }
  }

  private func draw(_ box: CGRect, _ host: SessionView, _ text: UIColor, _ scale: CGFloat) {
    let dark = UITraitCollection.current.userInterfaceStyle == .dark
    let colour = { (pair: [UInt32]?) in pair.map { UIColor(packed: dark ? $0[1] : $0[0]) } }
    let ink = colour(paint.ink) ?? text
    let radius = max(0, min(box.height / 2, paint.radius < 0 ? font.pointSize * 0.3 : paint.radius))
    (colour(paint.fill) ?? .tertiarySystemFill).setFill()
    UIBezierPath(roundedRect: box, cornerRadius: radius).fill()
    if paint.border > 0, box.width > paint.border, box.height > paint.border {
      let inset = paint.border / 2
      let path = UIBezierPath(
        roundedRect: box.insetBy(dx: inset, dy: inset), cornerRadius: max(0, radius - inset))
      path.lineWidth = paint.border
      (colour(paint.edge) ?? ink).setStroke()
      path.stroke()
    }
    var line = box.insetBy(dx: room.inset, dy: 0)
    line.origin.y = box.maxY - (font.ascender - font.descender)
    line.size.height = font.ascender - font.descender
    if side > 0 {
      // An icon as tall as the capitals stands on the baseline.
      let square = CGRect(
        x: rtl ? line.maxX - side : line.minX,
        y: line.minY + font.ascender - (font.capHeight + side) / 2, width: side, height: side)
      icon(host, scale)?.fitted(square, ink, symbol: paint.icon == 2)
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

  private func icon(_ host: SessionView, _ scale: CGFloat) -> UIImage? {
    if paint.icon == 2 {
      // An app's own icon is a picture without a symbol's weights.
      let symbol = host.symbolImage(paint.picture, points: side)
      return symbol?.applyingSymbolConfiguration(.init(font: font.withSize(side))) ?? symbol
    }
    guard picture == nil, !loading else { return picture }
    loading = true
    var drawing = true
    defer { drawing = false }
    let done = { [weak self] (result: Result<LoadedImage, Error>) in
      guard let self else { return }
      loading = false
      // The next drawing asks again after a failure.
      guard case .success(let loaded) = result else { return }
      picture = loaded.image
      // A picture at hand arrives at once and is in this drawing.
      if !drawing { redraw() }
    }
    let pixels = CGSize(width: side * scale, height: side * scale)
    if paint.icon == 1 {
      host.imageLoader.loadAsset(paint.picture, pixels: pixels, done: done)
    } else if let url = URL(string: paint.picture) {
      host.imageLoader.load(url, pixels: pixels, fit: 0, scale: scale, done: done)
    }
    return picture
  }

  private func redraw() {
    if let storage = (view as? UITextView)?.textStorage {
      storage.beginEditing()
      storage.edited(
        .editedAttributes, range: NSRange(location: 0, length: storage.length), changeInLength: 0)
      storage.endEditing()
    }
    view?.setNeedsDisplay()
  }
}

extension UIColor {
  fileprivate convenience init(packed: UInt32) {
    let part = { (shift: UInt32) in CGFloat(packed >> shift & 255) / 255 }
    self.init(red: part(24), green: part(16), blue: part(8), alpha: part(0))
  }
}

extension UIImage {
  /// Draws the image inside the square, in its own proportions. A symbol takes the ink.
  fileprivate func fitted(_ square: CGRect, _ ink: UIColor, symbol: Bool) {
    let scale = min(square.width / max(size.width, 1), square.height / max(size.height, 1))
    let (width, height) = (size.width * scale, size.height * scale)
    let frame = CGRect(
      x: square.midX - width / 2, y: square.midY - height / 2, width: width, height: height)
    let tinted = symbol || renderingMode == .alwaysTemplate
    (tinted ? withTintColor(ink, renderingMode: .alwaysOriginal) : self).draw(in: frame)
  }
}

private let pillText = "\u{FFFC}"

/// Whether a pill's room and label are all there is to measure.
func holdsAtom(
  _ runs: UnsafeBufferPointer<ExactSceneMeasureRun>, _ bytes: UnsafeBufferPointer<UInt8>
) -> Bool {
  runs.count == 1 && measurementText(runs[0], bytes).hasPrefix(pillText)
}

/// A pill's run as the one item it takes in its line.
func atomRun(_ run: NSAttributedString) -> NSAttributedString {
  guard run.string.hasPrefix(pillText), let room = AtomRoom(run.string.dropFirst()),
    let font = run.attribute(.font, at: 0, effectiveRange: nil) as? UIFont
  else { return run }
  var attributes = run.attributes(at: 0, effectiveRange: nil)
  attributes[.attachment] = AtomPill(room.label, font, room)
  return NSAttributedString(string: pillText, attributes: attributes)
}

/// The paragraph as Core Text measures it, which reads no attachment's width.
func atomAdvances(_ paragraph: NSAttributedString) -> NSAttributedString {
  let result = NSMutableAttributedString(attributedString: paragraph)
  let all = NSRange(location: 0, length: paragraph.length)
  paragraph.enumerateAttribute(.attachment, in: all) { value, range, _ in
    guard let pill = value as? AtomPill else { return }
    var calls = CTRunDelegateCallbacks(
      version: kCTRunDelegateCurrentVersion,
      dealloc: { Unmanaged<AtomPill>.fromOpaque($0).release() }, getAscent: { _ in 0 },
      getDescent: { _ in 0 },
      getWidth: { Unmanaged<AtomPill>.fromOpaque($0).takeUnretainedValue().width })
    let held = Unmanaged.passRetained(pill)
    guard let advance = CTRunDelegateCreate(&calls, held.toOpaque()) else { return held.release() }
    result.addAttribute(
      NSAttributedString.Key(kCTRunDelegateAttributeName as String), value: advance, range: range)
  }
  return result
}

/// The text of a range with the Markdown source of each pill in its place.
func atomSource(_ text: NSAttributedString, _ range: NSRange) -> String {
  let result = NSMutableString(string: (text.string as NSString).substring(with: range))
  // Two equal pills side by side share one run of attributes, so each character is read alone.
  for at in (0..<range.length).reversed() {
    let pill = text.attribute(.attachment, at: range.location + at, effectiveRange: nil)
    guard let pill = pill as? AtomPill else { continue }
    result.replaceCharacters(
      in: NSRange(location: at, length: 1), with: String(decoding: pill.paint.source, as: UTF8.self)
    )
  }
  return result as String
}

/// The selected text of a group, whose range is in its document. Each paragraph comes with its
/// place there.
func copiedText(
  _ text: String, _ range: NSRange, _ paragraphs: () -> [(NSAttributedString, Int)]
) -> String {
  let result = NSMutableString(string: text)
  for (text, start) in paragraphs().reversed() {
    let cut = NSIntersectionRange(range, NSRange(location: start, length: text.length))
    guard cut.length > 0 else { continue }
    let source = atomSource(text, NSRange(location: cut.location - start, length: cut.length))
    let place = NSRange(location: cut.location - range.location, length: cut.length)
    result.replaceCharacters(in: place, with: source)
  }
  return result as String
}

/// The Markdown runs alone, without the pills' rows after them.
func markdownRunText(_ wire: String) -> String {
  String(wire.prefix { $0 != "\n" })
}

/// Puts each pill in the place of its label.
@MainActor func atomText(
  _ host: SessionView, _ id: UInt32, _ content: NSAttributedString, _ view: UIView
) -> NSAttributedString {
  guard let snapshot = host.snapshot else { return content }
  guard let rows = atomRows(snapshot, id, content.length) else {
    host.refuse("Invalid Markdown atom data")
    return content
  }
  let result = NSMutableAttributedString(attributedString: content)
  // A pill is shorter than its label, so the last goes first.
  for row in rows.reversed() {
    let range = row.range
    var attributes = result.attributes(at: range.location, effectiveRange: nil)
    guard let font = attributes[.font] as? UIFont else { continue }
    let label = result.attributedSubstring(from: range).string
    attributes[.underlineStyle] = nil
    attributes[.attachment] = AtomPill(label, font, row.room, row.paint, in: host, view)
    result.replaceCharacters(
      in: range, with: NSAttributedString(string: pillText, attributes: attributes))
  }
  directAtoms(result, view)
  return result
}

@MainActor func placeAtoms(
  _ host: SessionView, _ id: UInt32, _ content: NSMutableAttributedString?, _ view: UIView
) {
  if let content { content.setAttributedString(atomText(host, id, content, view)) }
}
