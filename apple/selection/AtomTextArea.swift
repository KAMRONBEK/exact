import UIKit

/// A field that draws and edits each atom as one pill (LLP 1045.000 D5).
class AtomTextArea: AtomTextAreaBase {
  private let atoms = FieldAtoms()
  private var placed = NSRange(location: 0, length: 0)
  private var placing = false

  override init(frame: CGRect, textContainer: NSTextContainer?) {
    super.init(frame: frame, textContainer: textContainer)
    NotificationCenter.default.addObserver(
      self, selector: #selector(textChanged), name: UITextView.textDidChangeNotification,
      object: self)
  }

  required init?(coder: NSCoder) { nil }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if traitCollection.hasDifferentColorAppearance(comparedTo: previous) {
      textStorage.drawAtomsAgain()
    }
  }

  override var text: String! { didSet { markAtoms() } }

  @objc private func textChanged() { markAtoms() }

  // A composition can end without an edit.
  override func unmarkText() {
    super.unmarkText()
    markAtoms()
  }

  /// Reads the faces of the scene that is shown now.
  func applyAtoms() {
    guard let host = textInputHost, let scene = host.snapshot, let id = UInt32(exactly: tag),
      host.views[id] === self
    else { return }
    atoms.attach(host, self, textLayoutManager?.textContentManager as? NSTextContentStorage)
    atoms.read(scene, id)
    markAtoms()
  }

  private func markAtoms() {
    guard markedTextRange == nil, let host = textInputHost, let id = UInt32(exactly: tag) else {
      return
    }
    let hints: ExactSceneFieldHints? = host.snapshot?.row(id, .fieldhints)
    atoms.mark(textStorage, plain: (hints?.markdown ?? 0) == 0)
    // A new face can make a pill around the caret.
    _ = placeSelection()
  }

  override var accessibilityValue: String? {
    get {
      FieldAtoms.spoken(textStorage, NSRange(location: 0, length: textStorage.length))
    }
    set { super.accessibilityValue = newValue }
  }

  override func deleteBackward() {
    if markedTextRange == nil,
      let pill = FieldAtoms.beside(selectedRange, forward: false, textStorage)
    {
      selectedRange = pill
      return
    }
    super.deleteBackward()
  }

  /// Moves a selection off the inside of a pill. The answer is true if UIKit reports it again.
  fileprivate func placeSelection() -> Bool {
    let live = selectedRange
    guard !placing, markedTextRange == nil else { return false }
    let next = FieldAtoms.place(live, from: placed, textStorage)
    placed = next
    guard next != live else { return false }
    placing = true
    defer { placing = false }
    selectedRange = next
    return true
  }

  /// Replaces all of a pill that UIKit would edit in part.
  fileprivate func editWhole(_ range: NSRange, _ text: String) -> Bool {
    guard markedTextRange == nil else { return false }
    let whole = FieldAtoms.whole(range, textStorage)
    guard whole != range else { return false }
    guard textInputHost?.textInputPermitsEdit(self, replacing: (whole, text)) == true else {
      return true
    }
    selectedRange = whole
    if text.isEmpty { deleteBackward() } else { insertText(text) }
    return true
  }
}

@MainActor func placeSelection(_ area: SceneTextArea) -> Bool {
  (area as? AtomTextArea)?.placeSelection() == true
}

@MainActor func editWhole(_ area: SceneTextArea, _ range: NSRange, _ text: String) -> Bool {
  (area as? AtomTextArea)?.editWhole(range, text) == true
}
