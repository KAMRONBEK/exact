import Foundation

// Keep a selection through a repaint or an append that leaves its characters intact.
@MainActor func replaceParagraph(
  _ text: NSAttributedString, in storage: NSMutableAttributedString,
  keeping selection: @autoclosure () -> NSRange, keepOnAppend: Bool = false
) -> NSRange? {
  let sameText = storage.string.utf8.elementsEqual(text.string.utf8)
  if sameText && storage.isEqual(to: text) { return nil }
  var range = NSRange()
  if sameText {
    range = selection()
  } else if keepOnAppend && text.string.utf8.starts(with: storage.string.utf8) {
    let old = selection()
    if old.length > 0, Range(old, in: text.string) != nil { range = old }
  }
  storage.setAttributedString(text)
  return range
}
