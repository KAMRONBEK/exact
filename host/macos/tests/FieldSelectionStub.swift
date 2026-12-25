let macKeyboardNavigation = false
func macPostEdit(_: any MacTextDraft, _: SessionView, _: String) -> Bool? { nil }

final class MacFieldSelection {
  var onChange: (() -> Void)?
  func selectionChanged() { onChange?() }
  func focus(_ host: SessionView?, _ id: UInt32, _ field: NSView, _ editor: NSTextView?) {}
  func edited() { selectionChanged() }
  func refresh() {}
  func reset() {}
}

func macPromptReturn(_ host: SessionView?, _ id: UInt32, _ editor: NSTextView) -> Bool { false }
func confirmFromField(_: SessionView?, _: UInt32, _: NSTextView) -> Bool { false }
