import Foundation

// Where a whole Markdown block goes. The shared engine finds the block at the selection.
struct BlockMove {
  fileprivate let target: UInt32
  let title: String

  static let up = Self(target: 0, title: "Move Block Up")
  static let down = Self(target: 1, title: "Move Block Down")
  static let offered = [up, down]

  static func named(_ command: String) -> Self? {
    switch command {
    case "moveBlockUp": return up
    case "moveBlockDown": return down
    default: return nil
    }
  }

  // The edit is nil if nothing moves. A screen reader always gets the announcement.
  func run(_ storage: NSAttributedString, _ selected: [NSRange])
    -> (edit: MarkdownEdit?, announcement: String)?
  {
    guard let offsets = markdownOffsets(selected), let from = offsets.min(),
      let to = offsets.max(), let (source, pictures) = markPictures(storage.string)
    else { return nil }
    let bytes = source.utf8.count
    let json = source.withCString { exact_mac_block_move($0, bytes, from, to, target) }
    guard let result = readMarkdown(json), var said = result["announcement"] as? String
    else { return nil }
    guard var edit = markdownEdit(storage, result) else { return (nil, said) }
    let text = NSMutableAttributedString(attributedString: edit.text)
    for (mark, offset) in pictures {
      said = said.replacingOccurrences(of: mark, with: "image")
      let at = (text.string as NSString).range(of: mark, options: .literal)
      guard at.length > 0 else { continue }
      let picture = storage.attributedSubstring(from: NSRange(location: offset, length: 1))
      text.replaceCharacters(in: at, with: picture)
    }
    edit.text = text
    // A split selection keeps its ranges in the moved block.
    let shift = edit.selections[0].location - Int(from)
    edit.selections = selected.map { NSRange(location: $0.location + shift, length: $0.length) }
    return (edit, said)
  }
}

// AppKit gives every picture in the text the same character. Mark each with a private one that
// the text does not use, so that a moved block keeps its own pictures.
private func markPictures(_ text: String) -> (source: String, [(mark: String, offset: Int)])? {
  guard text.utf16.contains(0xFFFC) else { return (text, []) }
  let used = Set(text.unicodeScalars)
  var marks = (UInt32(0xE000)...0xF8FF).lazy.compactMap(Unicode.Scalar.init)
    .filter { !used.contains($0) }.makeIterator()
  var pictures: [(mark: String, offset: Int)] = []
  var source = String.UnicodeScalarView()
  var offset = 0
  for scalar in text.unicodeScalars {
    if scalar == "\u{FFFC}" {
      guard let mark = marks.next() else { return nil }
      pictures.append((String(mark), offset))
      source.append(mark)
    } else {
      source.append(scalar)
    }
    offset += UTF16.width(scalar)
  }
  return (String(source), pictures)
}
