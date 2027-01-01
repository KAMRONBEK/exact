NSApplication.shared.setActivationPolicy(.prohibited)
let frame = NSRect(x: 0, y: 0, width: 160, height: 40)
let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: true)
let host = SessionView()
let field = SceneTextField(nodeId: 7, frame: frame)
field.host = host
window.contentView!.addSubview(field)
field.setAccessibilityLabel("Catalog")
field.applyMacFont(.systemFont(ofSize: 14))
let english = "Search orders\nSearch"
let german = "Bestellungen und Kunden durchsuchen\nSuchen"

@MainActor func catalogue(_ text: String) {
  installMacHints(field, text, colour: nil)
  field.layoutSubtreeIfNeeded()
}

@MainActor func expect(_ value: String) {
  field.layoutSubtreeIfNeeded()
  let shown = field.placeholderAttributedString?.string ?? field.placeholderString ?? ""
  precondition(shown == value, "expected \(value), saw \(shown)")
}

catalogue(english)
expect("Search orders")
precondition(window.makeFirstResponder(field))
let editor = field.currentEditor() as! NSTextView
field.applyMacFont(.systemFont(ofSize: 16))
field.applyMacAlignment(.right)
catalogue(english)
let rendered = field.placeholderAttributedString!
let style = rendered.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
let face = rendered.attribute(.font, at: 0, effectiveRange: nil) as? NSFont
catalogue(english)
precondition(field.placeholderAttributedString === rendered)
precondition(style?.alignment == .right && face == field.font)
let tall = "ปู่ฎุ๋ ที่นี้"
editor.insertText(tall, replacementRange: NSRange())
editor.insertText("", replacementRange: NSRange(0..<editor.string.utf16.count))
installMacHints(field, tall + "\nSearch", colour: nil)
precondition(editor.textContainerInset.height > 0)
let words = String(repeating: "H", count: 20) + "\nx"
installMacHints(field, words, colour: .black, size: 36)
let room = editor.textContainerInset.height
field.alignMacEditor()
precondition(room > 0 && room == editor.textContainerInset.height, "stale clip for the fitted hint")
installMacHints(field, english, colour: .black, spacing: 8)
expect("Search")
installMacHints(field, english, colour: .black)
expect("Search orders")
precondition(editor.textContainerInset.height == 0)
field.applyMacFont(.systemFont(ofSize: 14))
let cell = field.cell as! SceneTextFieldCell
cell.edges.left = 80
catalogue(english)
expect("Search")
cell.edges.left = 0
catalogue(english)
expect("Search orders")
field.setFrameSize(NSSize(width: 75, height: 40))
expect("Search")
field.setFrameSize(frame.size)
expect("Search orders")
field.applyMacFont(.systemFont(ofSize: 26))
catalogue(english)
expect("Search")
field.applyMacFont(.systemFont(ofSize: 14))
catalogue(english)
expect("Search orders")
catalogue(german)
expect("Suchen")
catalogue(english)
expect("Search orders")
editor.setMarkedText("かな", selectedRange: NSRange(1..<1), replacementRange: NSRange(0..<0))
let selection = editor.selectedRange()
let mark = editor.markedRange()
catalogue(german)
precondition(field.currentEditor() === editor && editor.hasMarkedText())
precondition(editor.selectedRange() == selection && editor.markedRange() == mark)
precondition(editor.string == "かな" && field.accessibilityLabel() == "Catalog")
editor.insertText("", replacementRange: mark)
precondition(editor.string.isEmpty)
expect("Suchen")
installMacHints(field, english, colour: .black, size: 28)
expect("Search")
catalogue("\nSearch")
expect("Search")
catalogue("\n")
expect("")
