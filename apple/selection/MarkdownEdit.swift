import Foundation

typealias MarkdownEdit = (span: NSRange, text: NSAttributedString, selections: [NSRange])

// Rust and NSTextStorage both address UTF-16 offsets.
func markdownOffsets(_ ranges: [NSRange]) -> [UInt32]? {
  var offsets: [UInt32] = []
  for range in ranges {
    guard let start = UInt32(exactly: range.location), let length = UInt32(exactly: range.length),
      length < UInt32.max - start
    else { return nil }
    offsets += [start, start + length]
  }
  return offsets
}

func runMarkdown(
  _ source: String, _ ranges: [NSRange], _ command: String = "", _ argument: String = ""
) -> [String: Any]? {
  guard let offsets = markdownOffsets(ranges) else { return nil }
  let bytes = source.utf8.count
  return readMarkdown(
    source.withCString { exact_mac_markdown($0, bytes, offsets, ranges.count, command, argument) })
}

func readMarkdown(_ json: UnsafeMutablePointer<CChar>?) -> [String: Any]? {
  guard let json else { return nil }
  defer { exact_mac_markdown_free(json) }
  let data = Data(bytesNoCopy: json, count: strlen(json), deallocator: .none)
  return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
}

func markdownFormats(_ source: String, _ ranges: [NSRange]) -> [(String, String, Bool)] {
  guard let status = runMarkdown(source, ranges, "selection"),
    let active = (status["formats"] as? String)?.split(separator: " "),
    let blocked = (status["unavailable"] as? String)?.split(separator: " ")
  else { return [] }
  return [
    ("Bold", "bold"), ("Italic", "italic"), ("Strikethrough", "strike"),
    ("Inline Code", "code"), ("Toggle Link", "link"), ("Bulleted List", "bullet"),
    ("Numbered List", "ordered"), ("Checklist", "task"), ("Quote", "quote"),
    ("Code Block", "codeblock"),
  ].compactMap { title, key in
    let name = Substring(key)
    return blocked.contains(name) ? nil : (title, key, active.contains(name))
  }
}

// A key or menu item has no argument. Only a key leaves a plain newline to the text system.
func markdownEdit(
  _ storage: NSAttributedString, _ selected: [NSRange], _ command: String,
  _ argument: String? = nil
) -> MarkdownEdit? {
  let value = argument ?? (command == "heading" ? "1" : "")
  guard let result = runMarkdown(storage.string, selected, command, value),
    let edit = markdownEdit(storage, result)
  else { return nil }
  let plain = [edit.span] == selected && edit.text.string == "\n"
  let newline = command == "paragraph" || command == "newline"
  return plain && newline && argument == nil ? nil : edit
}

// Keep untouched runs, including AppKit attachments, in a single undoable edit.
func markdownEdit(_ storage: NSAttributedString, _ result: [String: Any]) -> MarkdownEdit? {
  guard let edits = result["replacements"] as? [[Any]], let start = edits.first?.first as? Int,
    start >= 0, let after = result["selections"] as? [[Int]], !after.isEmpty
  else { return nil }
  let text = NSMutableAttributedString(string: "")
  var end = start
  for edit in edits {
    guard edit.count == 3, let lo = edit[0] as? Int, let hi = edit[1] as? Int,
      let value = edit[2] as? String, end <= lo, lo <= hi, hi <= storage.length
    else { return nil }
    if end < lo { text.append(storage.attributedSubstring(from: NSRange(end..<lo))) }
    text.append(NSAttributedString(string: value))
    end = hi
  }
  let span = NSRange(start..<end)
  let length = storage.length - span.length + text.length
  guard after.allSatisfy({ $0.count == 2 && 0 <= $0[0] && $0[0] <= $0[1] && $0[1] <= length })
  else { return nil }
  return (span, text, after.map { NSRange($0[0]..<$0[1]) })
}

// Text undo selects one range. Restore every range of the command on Undo and Redo.
@MainActor func undoMarkdown<View: AnyObject>(
  _ manager: UndoManager?, _ view: View, _ before: [NSRange], _ after: [NSRange],
  _ select: @escaping @MainActor (View, [NSRange]) -> Void, edit: () -> Void
) {
  manager?.beginUndoGrouping()
  // Undo and Redo replay a group from its end, so select after the text on each side.
  restoreMarkdown(manager, view, before, undoing: true, select)
  edit()
  restoreMarkdown(manager, view, after, undoing: false, select)
  manager?.endUndoGrouping()
}

@MainActor private func restoreMarkdown<View: AnyObject>(
  _ manager: UndoManager?, _ view: View, _ ranges: [NSRange], undoing: Bool,
  _ select: @escaping @MainActor (View, [NSRange]) -> Void
) {
  manager?.registerUndo(withTarget: view) { [weak manager] view in
    MainActor.assumeIsolated {
      if manager?.isUndoing == undoing { select(view, ranges) }
      restoreMarkdown(manager, view, ranges, undoing: undoing, select)
    }
  }
}
