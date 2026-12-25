import Foundation

#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

/// What a field's pill of one kind or face draws, with its room in text of size 0 and of size 1.
private struct FieldLook: Equatable {
  let none, one: AtomRoom, paint: AtomPaint

  init?(_ row: [Any]) {
    guard row.count == 14, let none = (row[2] as? String).flatMap({ AtomRoom($0) }),
      let one = (row[13] as? String).flatMap({ AtomRoom($0) })
    else { return nil }
    (self.none, self.one, paint) = (none, one, AtomPaint(row[3..<13]))
  }

  func room(_ font: AtomFont) -> AtomRoom { none.scaled(one, font.pointSize) }
}

/// A pill of a field. It marks the whole of its source in the field's storage. Equal
/// pills side by side stay two runs, because two marks are equal only if they are one object.
private final class FieldAtom: NSObject {
  static let key = NSAttributedString.Key("ExactFieldAtom")
  let source, label, name: String
  let look: FieldLook
  var length: Int { source.utf16.count }

  init(_ source: String, _ label: String, _ name: String, _ look: FieldLook) {
    (self.source, self.label, self.name, self.look) = (source, label, name, look)
  }

  func draws(_ other: FieldAtom) -> Bool {
    source == other.source && label == other.label && name == other.name && look == other.look
  }
}

/// The pills of a Markdown or a plain field (LLP 1045.000 D5). Its storage keeps the source, so its value,
/// offsets, Undo and copied text need no translation. TextKit lays out each paragraph from a copy
/// in which an attachment and word joiners, which take no room, stand for a pill's source.
@MainActor final class FieldAtoms: NSObject, @preconcurrency NSTextContentStorageDelegate {
  private weak var host: SessionView?
  private weak var view: AtomTextView?
  private var wire = "", table = ""
  private var looks: [FieldLook] = []
  // A pill keeps its picture while its paragraph is laid out again.
  private var pills: [AtomPill] = []

  func attach(_ host: SessionView?, _ view: AtomTextView, _ content: NSTextContentStorage?) {
    (self.host, self.view) = (host, view)
    if content?.delegate !== self { content?.delegate = self }
  }

  /// Reads the field's kinds and faces, and what each draws.
  func read(_ snapshot: Snapshot, _ id: UInt32) {
    let next = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.markdownruns.rawValue, UInt64(id), $0)
    }
    // Two equal strings can have different bytes, and a face is found by its bytes.
    guard !next.utf8.elementsEqual(wire.utf8) else { return }
    (wire, table, looks) = (next, "", [])
    guard !next.isEmpty else { return }
    let row = try? JSONSerialization.jsonObject(with: Data(next.utf8)) as? [Any]
    let rows = row?.last as? [[Any]] ?? []
    let read = rows.compactMap { FieldLook($0) }
    // A look is found by its place, so a table with one that cannot be read is refused whole.
    guard let row, row.count == 3, let kinds = row[0] as? String, let faces = row[1] as? String,
      !rows.isEmpty, read.count == rows.count
    else {
      host?.refuseAtoms()
      return
    }
    (table, looks) = ("\(kinds)\n\(faces)", read)
  }

  /// Marks each pill's source. A pill that is still the same keeps its mark, so its paragraph is
  /// not laid out again.
  func mark(_ storage: NSTextStorage, plain: Bool) {
    var found = looks.isEmpty ? [] : recognized(storage.string, plain)
    var stale: [NSRange] = []
    Self.marks(storage, NSRange(location: 0, length: storage.length)) { range, atom in
      if let at = found.firstIndex(where: { $0.0 == range && $0.1.draws(atom) }) {
        found.remove(at: at)
      } else {
        stale.append(range)
      }
    }
    guard !stale.isEmpty || !found.isEmpty else { return }
    storage.beginEditing()
    for range in stale { storage.removeAttribute(FieldAtom.key, range: range) }
    for (range, atom) in found { storage.addAttribute(FieldAtom.key, value: atom, range: range) }
    storage.endEditing()
    var live: [FieldAtom] = []
    Self.marks(storage, NSRange(location: 0, length: storage.length)) { live.append($1) }
    pills.removeAll { pill in
      !live.contains {
        $0.label == pill.label && $0.look.paint == pill.paint
          && $0.look.room(pill.font) == pill.room
      }
    }
  }

  private func recognized(_ source: String, _ plain: Bool) -> [(NSRange, FieldAtom)] {
    let text = source as NSString
    return readAtoms(source, table, plain).compactMap { row in
      guard row.count == 5, let start = row[0] as? Int, let end = row[1] as? Int,
        let look = row[2] as? Int, looks.indices.contains(look), let label = row[3] as? String,
        let name = row[4] as? String, start < end, end <= text.length
      else { return nil }
      let range = NSRange(start..<end)
      // TextKit lays out each paragraph alone, so a source across two of them stays visible.
      guard end <= NSMaxRange(text.paragraphRange(for: NSRange(location: start, length: 0))) else {
        return nil
      }
      return (range, FieldAtom(text.substring(with: range), label, name, looks[look]))
    }
  }

  /// Each mark's range. Text typed after a pill can take on its mark until the next reading.
  private static func marks(
    _ text: NSAttributedString, _ range: NSRange, _ visit: (NSRange, FieldAtom) -> Void
  ) {
    text.enumerateAttribute(FieldAtom.key, in: range) { value, run, _ in
      if let atom = value as? FieldAtom { visit(run, atom) }
    }
  }

  /// The pill whose source holds this character.
  private static func pill(_ at: Int, _ text: NSAttributedString) -> NSRange? {
    guard at >= 0, at < text.length else { return nil }
    var run = NSRange()
    let all = NSRange(location: 0, length: text.length)
    let value = text.attribute(FieldAtom.key, at: at, longestEffectiveRange: &run, in: all)
    guard let atom = value as? FieldAtom, run.length >= atom.length else { return nil }
    let range = NSRange(location: run.location, length: atom.length)
    guard at < NSMaxRange(range), (text.string as NSString).substring(with: range) == atom.source
    else { return nil }
    return range
  }

  /// The pill with this offset between its ends.
  private static func around(_ at: Int, _ text: NSAttributedString) -> NSRange? {
    pill(at, text).flatMap { $0.location < at ? $0 : nil }
  }

  /// The pill beside a caret, which Backspace or Delete selects before the next one deletes it.
  static func beside(_ caret: NSRange, forward: Bool, _ text: NSAttributedString) -> NSRange? {
    guard caret.length == 0, let pill = pill(caret.location - (forward ? 0 : 1), text) else {
      return nil
    }
    return caret.location == (forward ? pill.location : NSMaxRange(pill)) ? pill : nil
  }

  /// A range that takes all of each pill it touches.
  static func whole(_ range: NSRange, _ text: NSAttributedString) -> NSRange {
    guard range.length > 0 else { return range }
    let start = around(range.location, text)?.location ?? range.location
    let end = around(NSMaxRange(range), text).map(NSMaxRange) ?? NSMaxRange(range)
    return NSRange(start..<end)
  }

  /// Where a new selection lands. A caret stops only at a pill's ends, and a selection holds a
  /// pill or leaves it out. An end that steps back from a pill's edge leaves the pill.
  static func place(_ new: NSRange, from old: NSRange, _ text: NSAttributedString) -> NSRange {
    if new.length == 0 {
      guard let pill = around(new.location, text) else { return new }
      let back = old.length == 0 && old.location == NSMaxRange(pill)
      return NSRange(location: back ? pill.location : NSMaxRange(pill), length: 0)
    }
    var (start, end) = (new.location, NSMaxRange(new))
    let grown = whole(new, text)
    let kept = (start: old.location == start, end: NSMaxRange(old) == end)
    if let pill = around(end, text) {
      let back = kept.start && old.length > 0 && NSMaxRange(old) == NSMaxRange(pill)
      end = back ? pill.location : NSMaxRange(grown)
    }
    if let pill = around(start, text) {
      let back = kept.end && old.length > 0 && old.location == pill.location
      start = back ? NSMaxRange(pill) : grown.location
    }
    return NSRange(start..<max(start, end))
  }

  /// The field's text with each pill's accessible name in the place of its source. A range that
  /// starts inside a pill leaves its name out.
  static func spoken(_ text: NSAttributedString, _ range: NSRange) -> String {
    let result = NSMutableString(string: (text.string as NSString).substring(with: range))
    var names: [(NSRange, String)] = []
    marks(text, range) { run, atom in
      guard let pill = pill(run.location, text) else { return }
      let name = pill.location == run.location ? atom.name : ""
      names.append((NSIntersectionRange(pill, range), name))
    }
    for (run, name) in names.reversed() {
      let place = NSRange(location: run.location - range.location, length: run.length)
      result.replaceCharacters(in: place, with: name)
    }
    return result as String
  }

  /// The attributes of the largest text in a range. Hidden syntax has a tiny font, and a source
  /// without a label is all syntax.
  private static func visible(
    _ text: NSAttributedString, _ range: NSRange
  ) -> [NSAttributedString.Key: Any]? {
    var largest: (size: CGFloat, attributes: [NSAttributedString.Key: Any]) = (1, [:])
    text.enumerateAttributes(in: range) { found, _, _ in
      if let font = found[.font] as? AtomFont, font.pointSize > largest.size {
        largest = (font.pointSize, found)
      }
    }
    return largest.size > 1 ? largest.attributes : nil
  }

  func textContentStorage(
    _ content: NSTextContentStorage, textParagraphWith range: NSRange
  ) -> NSTextParagraph? {
    guard let storage = content.textStorage, let view else { return nil }
    var found: [(NSRange, FieldAtom)] = []
    Self.marks(storage, range) { run, atom in
      if Self.pill(run.location, storage)?.location == run.location {
        found.append((NSRange(location: run.location - range.location, length: atom.length), atom))
      }
    }
    guard !found.isEmpty else { return nil }
    let shown = NSMutableAttributedString(
      attributedString: storage.attributedSubstring(from: range))
    let all = NSRange(location: 0, length: shown.length)
    let places = found.compactMap { run, atom -> AtomPlace? in
      var attributes = Self.visible(shown, run) ?? Self.visible(shown, all) ?? view.typingAttributes
      guard let font = attributes[.font] as? AtomFont else { return nil }
      for key in [FieldAtom.key, .link, .underlineStyle] { attributes[key] = nil }
      let pill = AtomPill(atom.label, font, atom.look.room(font), atom.look.paint, in: host, view)
      return (run, pill, attributes)
    }
    for (run, _, attributes) in places {
      let rest = NSRange(location: run.location + 1, length: run.length - 1)
      let joiners = String(repeating: "\u{2060}", count: rest.length)
      shown.replaceCharacters(
        in: rest, with: NSAttributedString(string: joiners, attributes: attributes))
    }
    let first = places.map { run, pill, attributes -> AtomPlace in
      (NSRange(location: run.location, length: 1), pill, attributes)
    }
    for pill in shown.place(first, view, keeping: pills)
    where !pills.contains(where: { $0 === pill }) { pills.append(pill) }
    return NSTextParagraph(attributedString: shown)
  }
}

/// Each atom of a field's source, in rows of its range, its look, its label and its name.
private func readAtoms(_ source: String, _ table: String, _ plain: Bool) -> [[Any]] {
  let bytes = source.utf8.count
  let json = source.withCString {
    exact_mac_markdown($0, bytes, nil, 0, plain ? "tokens" : "atoms", table)
  }
  guard let json else { return [] }
  defer { exact_mac_markdown_free(json) }
  let data = Data(bytesNoCopy: json, count: strlen(json), deallocator: .none)
  return (try? JSONSerialization.jsonObject(with: data) as? [[Any]]) ?? []
}
