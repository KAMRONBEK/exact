import UIKit

/// The software keyboard types into this canvas, which has no text of its own.
final class KeyCanvas: SceneCanvas, KeySurface, UITextInput {
  private(set) lazy var keys = SurfaceKeys(self)
  private var composed = ""
  private let noKeyboard = UIView()
  weak var inputDelegate: (any UITextInputDelegate)?
  private(set) lazy var tokenizer: any UITextInputTokenizer = UITextInputStringTokenizer(
    textInput: self)

  var autocapitalizationType = UITextAutocapitalizationType.none
  var autocorrectionType = UITextAutocorrectionType.no
  var spellCheckingType = UITextSpellCheckingType.no
  var smartQuotesType = UITextSmartQuotesType.no
  var smartDashesType = UITextSmartDashesType.no
  var smartInsertDeleteType = UITextSmartInsertDeleteType.no

  override var canBecomeFirstResponder: Bool { keys.enabled }
  override var inputView: UIView? { keys.opensKeyboard ? nil : noKeyboard }

  override func becomeFirstResponder() -> Bool {
    inputAssistantItem.leadingBarButtonGroups = []
    inputAssistantItem.trailingBarButtonGroups = []
    guard super.becomeFirstResponder() else { return false }
    keys.focus(true)
    return true
  }

  override func resignFirstResponder() -> Bool {
    keys.focus(false)
    keys.release()
    return super.resignFirstResponder()
  }

  var hasText: Bool { true }

  func insertText(_ text: String) {
    composed = ""
    for character in text {
      keys.type(character.isNewline ? "Enter" : character == "\t" ? "Tab" : String(character))
    }
  }

  func deleteBackward() { keys.type("Backspace") }

  // The key window has sent the press to the app. UIKit would insert its text as well.
  // A Command chord goes on to the system.
  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.began(presses)
    let rest = presses.filter { $0.key?.modifierFlags.contains(.command) != false }
    if !rest.isEmpty { super.pressesBegan(rest, with: event) }
  }

  override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.ended(presses)
    super.pressesEnded(presses, with: event)
  }

  override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    keys.ended(presses)
    super.pressesCancelled(presses, with: event)
  }
}

private final class KeyPosition: UITextPosition {
  let offset: Int
  init(_ offset: Int) { self.offset = offset }
}

private final class KeyRange: UITextRange {
  let from: Int
  let to: Int
  init(_ from: Int, _ to: Int) { (self.from, self.to) = (min(from, to), max(from, to)) }
  override var start: UITextPosition { KeyPosition(from) }
  override var end: UITextPosition { KeyPosition(to) }
  override var isEmpty: Bool { from == to }
}

private func caret(_ position: UITextPosition) -> Int { (position as? KeyPosition)?.offset ?? 0 }

// UIKit repeats a held Backspace only while it reads text before the caret. This text is
// always one letter, with the caret after it. A page hears composed text when it is complete.
extension KeyCanvas {
  func text(in range: UITextRange) -> String? { range.isEmpty ? "" : "a" }
  func replace(_: UITextRange, withText text: String) { insertText(text) }
  var selectedTextRange: UITextRange? {
    get { KeyRange(1, 1) }
    set {}
  }

  var markedTextRange: UITextRange? { nil }
  var markedTextStyle: [NSAttributedString.Key: Any]? {
    get { nil }
    set {}
  }
  func setMarkedText(_ text: String?, selectedRange _: NSRange) { composed = text ?? "" }
  func unmarkText() { insertText(composed) }

  var beginningOfDocument: UITextPosition { KeyPosition(0) }
  var endOfDocument: UITextPosition { KeyPosition(1) }
  func textRange(from: UITextPosition, to: UITextPosition) -> UITextRange? {
    KeyRange(caret(from), caret(to))
  }
  func position(from: UITextPosition, offset distance: Int) -> UITextPosition? {
    let place = caret(from) + distance
    return (0...1).contains(place) ? KeyPosition(place) : nil
  }
  func position(
    from: UITextPosition, in direction: UITextLayoutDirection, offset: Int
  ) -> UITextPosition? {
    position(from: from, offset: direction == .left || direction == .up ? -offset : offset)
  }
  func compare(_ position: UITextPosition, to other: UITextPosition) -> ComparisonResult {
    let distance = offset(from: other, to: position)
    return distance == 0 ? .orderedSame : distance < 0 ? .orderedAscending : .orderedDescending
  }
  func offset(from: UITextPosition, to: UITextPosition) -> Int { caret(to) - caret(from) }

  func position(within range: UITextRange, farthestIn _: UITextLayoutDirection) -> UITextPosition? {
    range.end
  }
  func characterRange(byExtending _: UITextPosition, in _: UITextLayoutDirection) -> UITextRange? {
    nil
  }
  func baseWritingDirection(for _: UITextPosition, in _: UITextStorageDirection)
    -> NSWritingDirection
  { .natural }
  func setBaseWritingDirection(_: NSWritingDirection, for _: UITextRange) {}
  func firstRect(for _: UITextRange) -> CGRect { bounds }
  func caretRect(for _: UITextPosition) -> CGRect { bounds }
  func selectionRects(for _: UITextRange) -> [UITextSelectionRect] { [] }
  func closestPosition(to _: CGPoint) -> UITextPosition? { endOfDocument }
  func closestPosition(to _: CGPoint, within range: UITextRange) -> UITextPosition? { range.end }
  func characterRange(at _: CGPoint) -> UITextRange? { nil }
}

func keyCanvasType(_ type: UIView.Type) -> UIView.Type? {
  type == SceneCanvas.self ? KeyCanvas.self : nil
}
