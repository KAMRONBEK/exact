import AppKit

struct MacGlyphMark {
  var id: UInt32?
  var range: Range<Int>?

  mutating func bind(_ node: UInt32) {
    if id != node { self = MacGlyphMark(id: node) }
  }
}

extension MacGlyphTextView: ExactTextMark {
  func markText(_ range: NSRange) {
    // A dialog can block a new mark, but the module can still remove the old one.
    if range.length == 0 {
      textMark.range = nil
      return
    }
    guard let id = textMark.id, let host, host.views[id] === self,
      let scene = host.snapshot, let node = scene.node(id), host.acceptsMacEditor(node, scene),
      let text: ExactSceneText = scene.row(id, .text), text.selectable != 0,
      let bytes = glyphRange(range)
    else { return }
    textMark.range = bytes
  }
}
